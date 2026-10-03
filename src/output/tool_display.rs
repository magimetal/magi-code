mod json_scan;
mod metadata;
mod sanitize;
mod subagents;
mod summary;
use sanitize::sanitize_read_target;
use sanitize::sanitize_tool_label;
use sanitize::sanitize_tool_params;

use sanitize::sanitize_read_metadata;

use sanitize::sanitize_detail_json;

use sanitize::sanitize_detail_output;

use json_scan::json_string_boundary_map;
use json_scan::parse_json_string_at;
use json_scan::skip_diff_prefixed_value_start;
use json_scan::skip_json_whitespace;
use sanitize::sanitize_read_block_output;

use json_scan::encode_json_string_fragment;
use json_scan::json_value_end;

use subagents::subagents_safe_output;

use metadata::append_metadata_lines;
use subagents::subagent_identity_list;

use metadata::grep_pattern_label;

use summary::append_bash_protection_detail;
pub(crate) use summary::bash_file_tracking_summary;
pub(crate) use summary::bash_protection_summary;
pub(crate) use summary::humanize_protection_summary;
pub(crate) use summary::pending_tool_summary_metadata;
pub(crate) use summary::prompt_injection_protection_summary;
pub(crate) use summary::tool_summary_metadata;

use summary::file_count_label;
use summary::string_arg;
use summary::task_count_label;

use crate::{
    output::{
        ActivityStatus, ToolActivityDetail, ToolStatus, is_credential_like_key,
        redact_sensitive_text, sanitize_display_controls, sanitize_display_text,
    },
    providers::ToolCall,
    subagents::SubagentsOutput,
    tools::{
        ToolCapability, ToolResult,
        contract::{
            REDACTED_METADATA_KEYS, arg_key, display_label as label, metadata_key as meta,
            summary_metadata_label as summary_label,
        },
    },
};
use serde_json::Value;
use std::sync::Arc;
pub(crate) fn tool_activity_detail_pending(
    call: &ToolCall,
    label: impl Into<String>,
    status: ActivityStatus,
) -> ToolActivityDetail {
    let metadata = if is_tool(&call.name, ToolCapability::HashEdit) {
        call.arguments
            .get(arg_key::INPUT)
            .and_then(Value::as_str)
            .map(|input| serde_json::json!({"input_bytes": input.len()}))
            .unwrap_or_else(|| serde_json::json!({}))
    } else {
        serde_json::json!({})
    };
    ToolActivityDetail {
        tool_name: Arc::from(sanitize_display_text(&call.name)),
        label: Arc::from(sanitize_tool_label(call, &label.into())),
        params: sanitize_tool_params(call),
        metadata,
        status,
        output: Arc::from(""),
        applied_diff: None,
    }
}

pub(crate) fn tool_activity_detail(
    call: &ToolCall,
    result: &ToolResult,
    label: impl Into<String>,
    status: ActivityStatus,
) -> ToolActivityDetail {
    let read = is_tool(&call.name, ToolCapability::Read);
    let mut metadata = if read {
        sanitize_read_metadata(&result.metadata)
    } else {
        sanitize_detail_json(&result.metadata)
    };
    if call.name == crate::code_mode::TOOL_NAME {
        // Count the outer provider projection before display sanitization. Nested
        // outputs are not model context unless the script returns them.
        let mut response = crate::protection::prompt_injection::replay_projection(
            &result.content,
            &result.metadata["prompt_injection_protection"],
        )
        .unwrap_or_else(|| result.content.clone());
        crate::code_mode::preserve_execution_evidence(result, &mut response);
        if !metadata.is_object() {
            metadata = serde_json::json!({});
        }
        metadata["code_mode_response_token_estimate"] =
            serde_json::json!(crate::context::estimate_text_tokens(&response));
    }
    ToolActivityDetail {
        tool_name: Arc::from(sanitize_display_text(&call.name)),
        label: Arc::from(sanitize_tool_label(call, &label.into())),
        params: sanitize_tool_params(call),
        metadata,
        status,
        output: Arc::from(if read && !result.success {
            sanitize_read_target(&result.content)
        } else {
            sanitize_detail_output(&result.content)
        }),
        applied_diff: result
            .display
            .edit_diff
            .as_deref()
            .map(sanitize_detail_output)
            .map(Arc::from),
    }
}
pub(crate) fn format_tool_block(call: &ToolCall, result: &ToolResult) -> String {
    format_tool_block_with_options(call, result)
}

fn format_tool_block_with_options(call: &ToolCall, result: &ToolResult) -> String {
    let tool_name = if result.tool_name.is_empty() {
        call.name.as_str()
    } else {
        result.tool_name.as_str()
    };
    let use_subagents_safe_output = is_tool(tool_name, ToolCapability::Subagents);
    let mut lines = Vec::new();
    lines.push(format!(
        "STATUS: {}",
        if result.success { "success" } else { "failure" }
    ));
    append_metadata_lines(&mut lines, call, result);
    if should_display_output(&call.name, result) {
        lines.push("OUTPUT:".to_string());
    }

    let mut block = lines.join("\n");
    block.push('\n');
    if should_display_output(&call.name, result) {
        let display_content = if use_subagents_safe_output {
            subagents_safe_output(result)
        } else if is_tool(tool_name, ToolCapability::Read) {
            sanitize_read_block_output(result)
        } else {
            redact_sensitive_text(&result.content)
        };
        block.push_str(&display_content);
        if !display_content.ends_with('\n') {
            block.push('\n');
        }
    }
    block
}

fn should_display_output(_call_name: &str, result: &ToolResult) -> bool {
    !result.content.is_empty()
}

fn is_tool(name: &str, capability: ToolCapability) -> bool {
    ToolCapability::from_dispatch_name(name) == Some(capability)
}

pub(crate) fn tool_display_label(call: &ToolCall) -> String {
    let label = tool_label(call);
    if ToolCapability::from_dispatch_name(&call.name) == Some(ToolCapability::Read) {
        sanitize_read_target(&label)
    } else {
        redact_sensitive_text(&label)
    }
}

fn tool_label(call: &ToolCall) -> String {
    match ToolCapability::from_dispatch_name(&call.name) {
        Some(ToolCapability::Bash) => string_arg(&call.arguments, arg_key::COMMAND)
            .or_else(|| string_arg(&call.arguments, arg_key::CMD))
            .map(|command| format!("{} {command}", call.name))
            .unwrap_or_else(|| call.name.clone()),
        Some(ToolCapability::HashEdit | ToolCapability::Write) => {
            string_arg(&call.arguments, arg_key::PATH)
                .map(|path| format!("{} {path}", call.name))
                .unwrap_or_else(|| call.name.clone())
        }
        Some(ToolCapability::Read | ToolCapability::ViewImage) => {
            string_arg(&call.arguments, arg_key::PATH)
                .map(|path| format!("{} {path}", call.name))
                .or_else(|| {
                    call.arguments
                        .get(arg_key::PATHS)
                        .and_then(Value::as_array)
                        .map(|paths| format!("{} {}", call.name, file_count_label(paths.len())))
                })
                .unwrap_or_else(|| call.name.clone())
        }
        Some(ToolCapability::Grep) => grep_pattern_label(call),
        Some(ToolCapability::AstGrep) => string_arg(&call.arguments, arg_key::PATTERN)
            .map(|pattern| format!("{} {pattern}", call.name))
            .unwrap_or_else(|| call.name.clone()),
        Some(ToolCapability::Find) => string_arg(&call.arguments, arg_key::QUERY)
            .map(|query| format!("{} {query}", call.name))
            .unwrap_or_else(|| call.name.clone()),
        Some(ToolCapability::ListFiles) => string_arg(&call.arguments, arg_key::PATH)
            .map(|path| format!("{} {path}", call.name))
            .unwrap_or_else(|| call.name.clone()),
        Some(ToolCapability::Subagents) => call
            .arguments
            .get(arg_key::TASKS)
            .and_then(Value::as_array)
            .map(|tasks| format!("subagents · {}", task_count_label(tasks.len())))
            .unwrap_or_else(|| call.name.clone()),
        Some(ToolCapability::Web) => string_arg(&call.arguments, arg_key::QUERY)
            .map(|query| format!("{} {query}", call.name))
            .unwrap_or_else(|| call.name.clone()),
        Some(ToolCapability::MagiControl) => string_arg(&call.arguments, arg_key::ACTION)
            .map(|action| format!("{} {action}", call.name))
            .unwrap_or_else(|| call.name.clone()),
        None => call.name.clone(),
    }
}

pub(crate) fn should_show_pending_tool(call: &ToolCall) -> bool {
    matches!(
        ToolCapability::from_dispatch_name(&call.name),
        Some(
            ToolCapability::Write
                | ToolCapability::HashEdit
                | ToolCapability::ViewImage
                | ToolCapability::Find
                | ToolCapability::Web,
        )
    )
}

pub(crate) fn pending_tool_status(call: &ToolCall) -> ToolStatus {
    if matches!(
        ToolCapability::from_dispatch_name(&call.name),
        Some(ToolCapability::Write)
    ) {
        ToolStatus::Writing
    } else {
        ToolStatus::Running
    }
}

#[cfg(test)]
mod tests;

#[test]
fn structured_detail_matrix_preserves_exact_params_metadata_and_output() {
    let names = [
        "read",
        "view_image",
        "bash",
        "shell",
        "hash_edit",
        "write",
        "grep",
        "ffgrep",
        "find",
        "fffind",
        "list_files",
        "subagents",
        "web",
        "ast_grep",
        "diagnostics",
        "references",
        "mcp__server__dynamic",
    ];
    for name in names {
        let params = serde_json::json!({"nested":{"name":name,"count":7},"enabled":true});
        let metadata = serde_json::json!({"items":[name, "final-metadata"],"count":3});
        let call = ToolCall {
            id: "matrix".to_string(),
            name: name.to_string(),
            arguments: params.clone(),
        };
        let result = ToolResult {
            tool_name: name.to_string(),
            success: true,
            content: format!("{name}-final-sentinel"),
            metadata: metadata.clone(),
            display: crate::tools::ToolResultDisplay::default(),
        };
        let detail = tool_activity_detail(&call, &result, "label", ActivityStatus::Success);
        assert_eq!(detail.params, params, "params for {name}");
        assert_eq!(detail.metadata, metadata, "metadata for {name}");
        assert_eq!(detail.output.as_ref(), format!("{name}-final-sentinel"));
        assert_eq!(detail.tool_name.as_ref(), name);
    }
}

#[test]
fn display_safety_classifies_sanitized_credential_keys() {
    let call = ToolCall {
        id: "sanitized-key".to_string(),
        name: "dynamic".to_string(),
        arguments: serde_json::json!({"api_\u{1b}[31mkey":"must-not-display"}),
    };
    let detail = tool_activity_detail_pending(&call, "dynamic", ActivityStatus::Running);

    assert_eq!(detail.params, serde_json::json!({"api_key":"<redacted>"}));
}

#[test]
fn round_four_redacts_credential_and_bearer_detail_values() {
    let call = ToolCall {
        id: "credential-detail".to_string(),
        name: "dynamic".to_string(),
        arguments: serde_json::json!({"credential":"opaque-credential"}),
    };
    let result = ToolResult {
        tool_name: "dynamic".to_string(),
        success: true,
        content: r#"{"bearer":"opaque-bearer"}"#.to_string(),
        metadata: serde_json::json!({"bearer":"metadata-bearer"}),
        display: crate::tools::ToolResultDisplay::default(),
    };

    let detail = tool_activity_detail(&call, &result, "dynamic", ActivityStatus::Success);

    assert_eq!(
        detail.params,
        serde_json::json!({"credential":"<redacted>"})
    );
    assert_eq!(detail.metadata, serde_json::json!({"bearer":"<redacted>"}));
    assert!(!detail.output.contains("opaque-bearer"));
    assert!(detail.output.contains("<redacted>"));
}

#[test]
fn round_six_structurally_redacts_nested_json_output_credentials() {
    let call = ToolCall {
        id: "nested-credential-detail".to_string(),
        name: "dynamic".to_string(),
        arguments: serde_json::json!({}),
    };
    let result = ToolResult {
        tool_name: "dynamic".to_string(),
        success: true,
        content:
            "{\n  \"credential\": {\n    \"value\": \"opaque-secret\"\n  },\n  \"visible\": true\n}"
                .to_string(),
        metadata: serde_json::json!({}),
        display: crate::tools::ToolResultDisplay::default(),
    };

    let detail = tool_activity_detail(&call, &result, "dynamic", ActivityStatus::Success);
    let output: Value = serde_json::from_str(&detail.output).unwrap();

    assert_eq!(output["credential"], "<redacted>");
    assert_eq!(output["visible"], true);
    assert!(!detail.output.contains("opaque-secret"));
}

#[test]
fn round_seven_redacts_embedded_json_in_output_and_diff() {
    let output_secret = "embedded-output-secret";
    let diff_secret = "embedded-diff-secret";
    let call = ToolCall {
        id: "embedded-credential-detail".to_string(),
        name: "hash_edit".to_string(),
        arguments: serde_json::json!({}),
    };
    let result = ToolResult {
        tool_name: "hash_edit".to_string(),
        success: true,
        content: format!(
            "Result:\n{{\"credential\": {{\n\"value\":\"{output_secret}\"}}, \"visible\": true}}\nComplete"
        ),
        metadata: serde_json::json!({}),
        display: crate::tools::ToolResultDisplay {
            edit_diff: Some(format!(
                "+config = {{\"bearer\": {{\n\"value\":\"{diff_secret}\"}}, \"enabled\": true}}"
            )),
        },
    };

    let detail = tool_activity_detail(&call, &result, "hash edit", ActivityStatus::Success);

    assert!(!detail.output.contains(output_secret));
    assert!(detail.output.contains("Result:"));
    assert!(detail.output.contains("Complete"));
    let diff = detail.applied_diff.unwrap();
    assert!(!diff.contains(diff_secret));
    assert!(diff.contains("+config ="));
    assert!(diff.contains("\"enabled\": true"));
}

#[test]
fn round_eight_redacts_prefixed_json_and_common_credential_keys() {
    let secrets = [
        ("aws_secret_access_key", "aws-secret"),
        ("aws_session_token", "aws-session"),
        ("session_token", "session-secret"),
        ("secret_key", "generic-secret"),
    ];
    let call = ToolCall {
        id: "prefixed-credentials".to_string(),
        name: "hash_edit".to_string(),
        arguments: serde_json::json!({
            "aws_secret_access_key": secrets[0].1,
            "aws_session_token": secrets[1].1,
            "session_token": secrets[2].1,
            "secret_key": secrets[3].1,
            "input_tokens": 42
        }),
    };
    let result = ToolResult {
        tool_name: "hash_edit".to_string(),
        success: true,
        content: format!("{{\"aws_secret_access_key\":\"{}\"}}", secrets[0].1),
        metadata: serde_json::json!({}),
        display: crate::tools::ToolResultDisplay {
            edit_diff: Some(
                "+{\"credential\": {\n+\"value\":\"diff-nested-secret\"\n+}}".to_string(),
            ),
        },
    };

    let detail = tool_activity_detail(&call, &result, "hash edit", ActivityStatus::Success);

    for (key, secret) in secrets {
        assert_eq!(detail.params[key], "<redacted>");
        assert!(!detail.output.contains(secret));
    }
    assert_eq!(detail.params["input_tokens"], 42);
    let diff = detail.applied_diff.unwrap();
    assert!(!diff.contains("diff-nested-secret"));
    assert!(diff.lines().all(|line| line.starts_with('+')));
}

#[test]
fn round_nine_redacts_nested_json_strings_and_property_diff_fragments() {
    let call = ToolCall {
        id: "nested-json-string".to_string(),
        name: "hash_edit".to_string(),
        arguments: serde_json::json!({
            "config": r#"{"credential":{"value":"nested-param-secret"}}"#
        }),
    };
    let result = ToolResult {
        tool_name: "hash_edit".to_string(),
        success: true,
        content: "updated config".to_string(),
        metadata: serde_json::json!({}),
        display: crate::tools::ToolResultDisplay {
            edit_diff: Some(
                "+ \"credential\": {\n+ \"value\":\"property-diff-secret\"\n+ }".to_string(),
            ),
        },
    };

    let detail = tool_activity_detail(&call, &result, "hash edit", ActivityStatus::Success);

    let nested = detail.params["config"].as_str().unwrap();
    assert!(!nested.contains("nested-param-secret"));
    assert_eq!(
        serde_json::from_str::<Value>(nested).unwrap()["credential"],
        "<redacted>"
    );
    let diff = detail.applied_diff.unwrap();
    assert!(!diff.contains("property-diff-secret"));
    assert!(diff.contains("credential"));
    assert!(diff.contains("<redacted>"));
    assert!(diff.lines().all(|line| line.starts_with('+')));
}

#[test]
fn round_ten_redacts_unprefixed_json_property_fragments() {
    let call = ToolCall {
        id: "unprefixed-json-property".to_string(),
        name: "dynamic".to_string(),
        arguments: serde_json::json!({}),
    };
    let result = ToolResult {
        tool_name: "dynamic".to_string(),
        success: true,
        content: "Config:\n\"credential\": {\n \"value\": \"unprefixed-secret\"\n}\nDone"
            .to_string(),
        metadata: serde_json::json!({}),
        display: crate::tools::ToolResultDisplay::default(),
    };

    let detail = tool_activity_detail(&call, &result, "dynamic", ActivityStatus::Success);

    assert!(!detail.output.contains("unprefixed-secret"));
    assert!(detail.output.contains("Config:"));
    assert!(detail.output.contains("credential"));
    assert!(detail.output.contains("<redacted>"));
    assert!(detail.output.contains("Done"));
}

#[test]
fn round_eleven_redacts_inline_multiline_properties_without_reformatting() {
    let exact_json = "{  \"number\": 1e+02, \"dup\": 1, \"dup\": 2 }";
    let call = ToolCall {
        id: "inline-multiline-property".to_string(),
        name: "dynamic".to_string(),
        arguments: serde_json::json!({"config": exact_json}),
    };
    let result = ToolResult {
        tool_name: "dynamic".to_string(),
        success: true,
        content: format!(
            "Config: \"credential\": {{\n\"value\":\"inline-secret\"\n}}\n{exact_json}"
        ),
        metadata: serde_json::json!({}),
        display: crate::tools::ToolResultDisplay::default(),
    };

    let detail = tool_activity_detail(&call, &result, "dynamic", ActivityStatus::Success);

    assert_eq!(detail.params["config"], exact_json);
    assert!(!detail.output.contains("inline-secret"));
    assert!(
        detail
            .output
            .contains("Config: \"credential\": \"<redacted>\"")
    );
    assert!(detail.output.ends_with(exact_json));
}

#[test]
fn round_eleven_preserves_exact_benign_json_and_invalid_property_text() {
    let exact_json = "{\n  \"number\" : 1e+02,\n  \"dup\": 1, \"dup\": 2\n}";
    let invalid_properties = "\"label\": not-json\n".repeat(4_096);
    let call = ToolCall {
        id: "exact-json-detail".to_string(),
        name: "dynamic".to_string(),
        arguments: serde_json::json!({}),
    };

    for content in [exact_json, invalid_properties.as_str()] {
        let result = ToolResult {
            tool_name: "dynamic".to_string(),
            success: true,
            content: content.to_string(),
            metadata: serde_json::json!({}),
            display: crate::tools::ToolResultDisplay::default(),
        };
        let detail = tool_activity_detail(&call, &result, "dynamic", ActivityStatus::Success);
        assert_eq!(detail.output.as_ref(), content);
    }
}

#[test]
fn round_twelve_redacts_split_diff_values_after_line_prefixes() {
    for prefix in ['+', '-'] {
        let call = ToolCall {
            id: format!("split-diff-{prefix}"),
            name: "hash_edit".to_string(),
            arguments: serde_json::json!({}),
        };
        let diff = format!(
            "{prefix}\"credential\":\n{prefix}{{\n{prefix}\"value\":\"split-diff-secret\"\n{prefix}}}"
        );
        let result = ToolResult {
            tool_name: "hash_edit".to_string(),
            success: true,
            content: "updated".to_string(),
            metadata: serde_json::json!({}),
            display: crate::tools::ToolResultDisplay {
                edit_diff: Some(diff),
            },
        };

        let detail = tool_activity_detail(&call, &result, "hash edit", ActivityStatus::Success);
        let sanitized = detail.applied_diff.unwrap();

        assert!(!sanitized.contains("split-diff-secret"));
        assert!(sanitized.contains(&format!("{prefix}\"<redacted>\"")));
        assert!(sanitized.lines().all(|line| line.starts_with(prefix)));
    }
}

#[test]
fn round_twelve_preserves_unrelated_escapes_in_nested_json_tokens() {
    let call = ToolCall {
        id: "nested-token-escapes".to_string(),
        name: "dynamic".to_string(),
        arguments: serde_json::json!({}),
    };
    let content =
        r#""{\"credential\":\"nested-token-secret\",\"path\":\"a\/b\",\"letter\":\"\u0061\"}""#;
    let expected = r#""{\"credential\":\"<redacted>\",\"path\":\"a\/b\",\"letter\":\"\u0061\"}""#;
    let result = ToolResult {
        tool_name: "dynamic".to_string(),
        success: true,
        content: content.to_string(),
        metadata: serde_json::json!({}),
        display: crate::tools::ToolResultDisplay::default(),
    };

    let detail = tool_activity_detail(&call, &result, "dynamic", ActivityStatus::Success);

    assert_eq!(detail.output.as_ref(), expected);
}

#[test]
fn round_thirteen_normalizes_sensitive_prefix_controls() {
    let call = ToolCall {
        id: "credential-prefix-controls".to_string(),
        name: "dynamic".to_string(),
        arguments: serde_json::json!({}),
    };
    let result = ToolResult {
        tool_name: "dynamic".to_string(),
        success: true,
        content: "{\"credential\":\r\"prefix-secret\"}".to_string(),
        metadata: serde_json::json!({}),
        display: crate::tools::ToolResultDisplay::default(),
    };

    let detail = tool_activity_detail(&call, &result, "dynamic", ActivityStatus::Success);

    assert!(!detail.output.contains('\r'));
    assert!(!detail.output.contains("prefix-secret"));
    assert_eq!(detail.output.as_ref(), "{\"credential\":\n\"<redacted>\"}");
}

#[test]
fn round_thirteen_preserves_values_when_sanitized_keys_collide() {
    let mut arguments = serde_json::Map::new();
    arguments.insert("field".to_string(), serde_json::json!("first"));
    arguments.insert("field\u{1}".to_string(), serde_json::json!("second"));
    let call = ToolCall {
        id: "sanitized-key-collision".to_string(),
        name: "dynamic".to_string(),
        arguments: Value::Object(arguments),
    };

    let detail = tool_activity_detail_pending(&call, "dynamic", ActivityStatus::Running);

    assert_eq!(detail.params["field"], "first");
    assert_eq!(detail.params["field [2]"], "second");
    assert_eq!(detail.params.as_object().unwrap().len(), 2);
}
