use crate::{
    output::{is_credential_like_key, redact_sensitive_text},
    providers::ToolCall,
    tools::{
        ToolCapability, ToolResult,
        contract::{REDACTED_METADATA_KEYS, arg_key, display_label as label, metadata_key as meta},
    },
};
use serde_json::Value;

pub(crate) fn format_tool_block(call: &ToolCall, result: &ToolResult) -> String {
    format_tool_block_with_options(call, result, false)
}

pub(crate) fn format_tool_activity_detail_block(call: &ToolCall, result: &ToolResult) -> String {
    format_tool_block_with_options(call, result, true)
}

fn format_tool_block_with_options(
    call: &ToolCall,
    result: &ToolResult,
    activity_detail: bool,
) -> String {
    let tool_name = if result.tool_name.is_empty() {
        call.name.as_str()
    } else {
        result.tool_name.as_str()
    };
    let use_parallel_subagents_safe_output = is_tool(tool_name, ToolCapability::ParallelSubagents);
    let mut lines = Vec::new();
    lines.push(format!(
        "STATUS: {}",
        if result.success { "success" } else { "failure" }
    ));
    append_metadata_lines(&mut lines, call, result);
    if activity_detail && result.success && is_tool(&call.name, ToolCapability::Write) {
        append_write_activity_detail_lines(&mut lines, &call.arguments);
    }
    if should_display_output(&call.name, result) {
        lines.push("OUTPUT:".to_string());
    }

    let mut block = lines.join("\n");
    block.push('\n');
    if should_display_output(&call.name, result) {
        let display_content = if use_parallel_subagents_safe_output {
            parallel_subagents_safe_output(result)
        } else {
            redact_sensitive_text(&result.content)
        };
        block.push_str(&display_content);
        if !display_content.ends_with('\n') {
            block.push('\n');
        }
    }
    if activity_detail
        && result.success
        && is_tool(&call.name, ToolCapability::Edit)
        && let Some(diff) = result.display.edit_diff.as_deref()
    {
        block.push_str("DIFF:\n");
        block.push_str(&redact_sensitive_text(diff));
        if !block.ends_with('\n') {
            block.push('\n');
        }
    }
    block
}

fn should_display_output(call_name: &str, result: &ToolResult) -> bool {
    if result.content.is_empty() {
        return false;
    }
    !matches!(
        ToolCapability::from_dispatch_name(call_name),
        Some(ToolCapability::Skill) if result.success
    )
}

fn is_tool(name: &str, capability: ToolCapability) -> bool {
    ToolCapability::from_dispatch_name(name) == Some(capability)
}

fn append_write_activity_detail_lines(lines: &mut Vec<String>, args: &Value) {
    if let Some(path) = args.get(arg_key::PATH).and_then(Value::as_str) {
        lines.push(format!("DESTINATION_FILE: {}", redact_sensitive_text(path)));
    }
    if let Some(content) = args.get(arg_key::CONTENT).and_then(Value::as_str) {
        lines.push("WRITTEN_DATA:".to_string());
        lines.push(redact_sensitive_text(content));
    }
}

fn parallel_subagents_safe_output(result: &ToolResult) -> String {
    let Some(summary) = result.metadata.get(meta::SUMMARY) else {
        return "summary unavailable".to_string();
    };
    let total = summary
        .get(meta::TOTAL)
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let completed = summary
        .get(meta::COMPLETED)
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let failed = summary
        .get(meta::FAILED)
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let mut parts = vec![
        format!("total={total}"),
        format!("completed={completed}"),
        format!("failed={failed}"),
    ];
    if let Some(total_tokens) = summary.get(meta::TOTAL_TOKENS).and_then(Value::as_u64) {
        parts.push(format!("total_tokens={total_tokens}"));
    }
    format!("summary: {}", parts.join(" "))
}

fn append_metadata_lines(lines: &mut Vec<String>, call: &ToolCall, result: &ToolResult) {
    match ToolCapability::from_dispatch_name(&call.name) {
        Some(ToolCapability::Read) => {
            push_arg_string(lines, label::PATH, &call.arguments, arg_key::PATH);
            push_arg_or_meta_string_array(
                lines,
                label::PATHS,
                &call.arguments,
                &result.metadata,
                arg_key::PATHS,
            );
            push_arg_or_meta_usize(
                lines,
                label::OFFSET,
                &call.arguments,
                &result.metadata,
                meta::OFFSET,
            );
            push_arg_or_meta_usize(
                lines,
                label::LIMIT,
                &call.arguments,
                &result.metadata,
                meta::LIMIT,
            );
        }
        Some(ToolCapability::Bash) => {
            for key in crate::tools::contract::BASH_COMMAND_ARG_KEYS {
                push_arg_string(lines, label::COMMAND, &call.arguments, key);
            }
            push_arg_or_meta_u64(
                lines,
                label::TIMEOUT,
                &call.arguments,
                &result.metadata,
                arg_key::TIMEOUT,
            );
            push_meta_value(lines, label::EXIT_CODE, &result.metadata, meta::EXIT_CODE);
            push_meta_value(lines, label::TIMED_OUT, &result.metadata, meta::TIMED_OUT);
            push_meta_value(
                lines,
                label::CLEANUP_WARNING,
                &result.metadata,
                meta::CLEANUP_WARNING,
            );
        }
        Some(ToolCapability::Edit) => {
            push_arg_string(lines, label::PATH, &call.arguments, arg_key::PATH);
            if let Some(count) = call
                .arguments
                .get(arg_key::EDITS)
                .and_then(Value::as_array)
                .map(Vec::len)
            {
                lines.push(format!("{}: {count}", label::EDIT_COUNT));
            } else {
                push_meta_value(lines, label::EDIT_COUNT, &result.metadata, meta::EDITS);
            }
            push_meta_value(
                lines,
                label::REPLACEMENTS,
                &result.metadata,
                meta::REPLACEMENTS,
            );
        }
        Some(ToolCapability::Write) => {
            push_arg_string(lines, label::PATH, &call.arguments, arg_key::PATH);
            if let Some(content) = call.arguments.get(arg_key::CONTENT).and_then(Value::as_str) {
                lines.push(format!("{}: {}", label::CONTENT_BYTES, content.len()));
            } else {
                push_meta_value(lines, label::CONTENT_BYTES, &result.metadata, meta::BYTES);
            }
        }
        Some(ToolCapability::Ffgrep) => {
            push_arg_string(lines, label::PATTERN, &call.arguments, arg_key::PATTERN);
            push_arg_string(lines, label::PATH, &call.arguments, arg_key::PATH);
            push_arg_or_meta_usize(
                lines,
                label::LIMIT,
                &call.arguments,
                &result.metadata,
                meta::LIMIT,
            );
            push_arg_or_meta_usize(
                lines,
                label::CONTEXT,
                &call.arguments,
                &result.metadata,
                arg_key::CONTEXT,
            );
            push_meta_value(lines, label::ENGINE, &result.metadata, meta::ENGINE);
            push_meta_value(lines, label::EXIT_CODE, &result.metadata, meta::EXIT_CODE);
        }
        Some(ToolCapability::Fffind) => {
            push_arg_string(lines, label::QUERY, &call.arguments, arg_key::QUERY);
            push_arg_string(lines, label::PATH, &call.arguments, arg_key::PATH);
            push_arg_or_meta_usize(
                lines,
                label::LIMIT,
                &call.arguments,
                &result.metadata,
                meta::LIMIT,
            );
            push_arg_or_meta_usize(
                lines,
                label::OFFSET,
                &call.arguments,
                &result.metadata,
                meta::OFFSET,
            );
            push_arg_or_meta_string(
                lines,
                label::KIND,
                &call.arguments,
                &result.metadata,
                meta::KIND,
            );
            push_meta_value(lines, label::ENGINE, &result.metadata, meta::ENGINE);
            push_meta_value(
                lines,
                label::TOTAL_MATCHED,
                &result.metadata,
                meta::TOTAL_MATCHED,
            );
            push_meta_value(lines, label::TRUNCATED, &result.metadata, meta::TRUNCATED);
            push_meta_value(
                lines,
                label::INDEX_READY,
                &result.metadata,
                meta::INDEX_READY,
            );
        }
        Some(ToolCapability::Skill) => {
            push_arg_string(lines, label::SKILL, &call.arguments, arg_key::NAME);
            push_arg_string(lines, label::REFERENCE, &call.arguments, arg_key::REFERENCE);
        }
        Some(ToolCapability::ParallelSubagents) => {
            if let Some(tasks) = call.arguments.get(arg_key::TASKS).and_then(Value::as_array) {
                lines.push(format!("{}: {}", label::TASK_COUNT, tasks.len()));
                let ids = (1..=tasks.len())
                    .map(|index| format!("g{index}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                if !ids.is_empty() {
                    lines.push(format!("{}: {ids}", label::TASK_IDS));
                }
                if let Some(identities) = subagent_identity_list(tasks) {
                    lines.push(format!("{}: {identities}", label::IDENTITIES));
                }
            }
            push_arg_or_meta_usize(
                lines,
                label::CONCURRENCY,
                &call.arguments,
                &result.metadata,
                meta::CONCURRENCY,
            );
            if let Some(summary) = result.metadata.get(meta::SUMMARY) {
                push_meta_value(lines, label::TOTAL_TOKENS, summary, meta::TOTAL_TOKENS);
            }
        }
        Some(ToolCapability::WebSearch) => {
            push_arg_string(lines, label::QUERY, &call.arguments, arg_key::QUERY);
            push_meta_value(
                lines,
                label::QUERY_COUNT,
                &result.metadata,
                meta::QUERY_COUNT,
            );
            push_meta_value(lines, label::RESULTS, &result.metadata, meta::TOTAL_RESULTS);
            push_meta_value(
                lines,
                label::INCLUDE_CONTENT,
                &result.metadata,
                meta::INCLUDE_CONTENT,
            );
            push_meta_value(lines, label::TRUNCATED, &result.metadata, meta::TRUNCATED);
        }
        Some(ToolCapability::CodeSearch) => {
            push_arg_string(lines, label::QUERY, &call.arguments, arg_key::QUERY);
            push_meta_value(lines, label::RESULTS, &result.metadata, meta::RESULTS);
            push_meta_value(lines, label::TRUNCATED, &result.metadata, meta::TRUNCATED);
        }
        Some(ToolCapability::Browser) => {
            push_arg_string(lines, label::COMMAND, &call.arguments, arg_key::COMMAND);
            push_arg_or_meta_string(
                lines,
                label::MODE,
                &call.arguments,
                &result.metadata,
                meta::MODE,
            );
            push_meta_value(lines, label::ACTION, &result.metadata, meta::ACTION);
            push_meta_value(
                lines,
                label::CONNECT_URL,
                &result.metadata,
                meta::CONNECT_URL,
            );
            push_meta_value(
                lines,
                label::IGNORE_HTTPS_ERRORS,
                &result.metadata,
                meta::IGNORE_HTTPS_ERRORS,
            );
            push_meta_value(lines, label::EXIT_CODE, &result.metadata, meta::EXIT_CODE);
            push_meta_value(lines, label::TIMED_OUT, &result.metadata, meta::TIMED_OUT);
            push_meta_value(lines, label::TRUNCATED, &result.metadata, meta::TRUNCATED);
            push_meta_value(
                lines,
                label::SCREENSHOT_PATH,
                &result.metadata,
                meta::SCREENSHOT_PATH,
            );
            push_meta_value(
                lines,
                label::CLEANUP_WARNING,
                &result.metadata,
                meta::CLEANUP_WARNING,
            );
        }
        None => append_safe_scalar_arguments(lines, &call.arguments),
    }
}

fn subagent_identity_list(tasks: &[Value]) -> Option<String> {
    let identities = tasks
        .iter()
        .enumerate()
        .filter_map(|(index, task)| {
            task.get(arg_key::IDENTITY)
                .and_then(Value::as_str)
                .map(|identity| format!("g{}={}", index + 1, redact_sensitive_text(identity)))
        })
        .collect::<Vec<_>>();
    (!identities.is_empty()).then(|| identities.join(", "))
}

fn push_arg_string(lines: &mut Vec<String>, label: &str, args: &Value, key: &str) {
    if let Some(value) = args.get(key).and_then(Value::as_str) {
        lines.push(format!("{label}: {}", redact_sensitive_text(value)));
    }
}

fn push_arg_or_meta_string_array(
    lines: &mut Vec<String>,
    label: &str,
    args: &Value,
    meta: &Value,
    key: &str,
) {
    let values = args
        .get(key)
        .or_else(|| meta.get(key))
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(redact_sensitive_text)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if !values.is_empty() {
        lines.push(format!("{label}: {}", values.join(", ")));
    }
}

fn push_arg_or_meta_usize(
    lines: &mut Vec<String>,
    label: &str,
    args: &Value,
    meta: &Value,
    key: &str,
) {
    if let Some(value) = args.get(key).and_then(Value::as_u64) {
        lines.push(format!("{label}: {value}"));
    } else {
        push_meta_value(lines, label, meta, key);
    }
}

fn push_arg_or_meta_u64(
    lines: &mut Vec<String>,
    label: &str,
    args: &Value,
    meta: &Value,
    key: &str,
) {
    push_arg_or_meta_usize(lines, label, args, meta, key);
}

fn push_arg_or_meta_string(
    lines: &mut Vec<String>,
    label: &str,
    args: &Value,
    meta: &Value,
    key: &str,
) {
    if let Some(value) = args.get(key).and_then(Value::as_str) {
        lines.push(format!("{label}: {}", redact_sensitive_text(value)));
    } else {
        push_meta_value(lines, label, meta, key);
    }
}

fn push_meta_value(lines: &mut Vec<String>, label: &str, meta: &Value, key: &str) {
    let Some(value) = meta.get(key) else {
        return;
    };
    if value.is_null() {
        return;
    }
    match value {
        Value::String(text) => lines.push(format!("{label}: {}", redact_sensitive_text(text))),
        Value::Bool(value) => lines.push(format!("{label}: {value}")),
        Value::Number(value) => lines.push(format!("{label}: {value}")),
        _ => {}
    }
}

fn append_safe_scalar_arguments(lines: &mut Vec<String>, args: &Value) {
    let Some(object) = args.as_object() else {
        return;
    };
    for (key, value) in object {
        if is_redacted_metadata_key(key) {
            continue;
        }
        match value {
            Value::String(text) => lines.push(format!("{}: {text}", key.to_uppercase())),
            Value::Bool(value) => lines.push(format!("{}: {value}", key.to_uppercase())),
            Value::Number(value) => lines.push(format!("{}: {value}", key.to_uppercase())),
            _ => {}
        }
    }
}

fn is_redacted_metadata_key(key: &str) -> bool {
    let normalized = key
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || *character == '_' || *character == '-'
        })
        .flat_map(char::to_lowercase)
        .collect::<String>();
    matches!(
        normalized.as_str(),
        key if REDACTED_METADATA_KEYS.contains(&key)
    ) || is_credential_like_key(&normalized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(name: &str, arguments: Value) -> ToolCall {
        ToolCall {
            id: "call_1".to_string(),
            name: name.to_string(),
            arguments,
        }
    }

    fn result(name: &str, success: bool, content: &str, metadata: Value) -> ToolResult {
        ToolResult {
            tool_name: name.to_string(),
            success,
            content: content.to_string(),
            metadata,
            display: crate::tools::ToolResultDisplay::default(),
        }
    }

    fn result_with_diff(
        name: &str,
        success: bool,
        content: &str,
        metadata: Value,
        diff: &str,
    ) -> ToolResult {
        ToolResult {
            tool_name: name.to_string(),
            success,
            content: content.to_string(),
            metadata,
            display: crate::tools::ToolResultDisplay {
                edit_diff: Some(diff.to_string()),
            },
        }
    }

    #[test]
    fn skill_activity_detail_is_metadata_only_without_wrapper_or_truncation_noise() {
        let block = format_tool_activity_detail_block(
            &call(
                "skill",
                json!({"name":"cli-defuddle","reference":"SKILL.md"}),
            ),
            &result(
                "skill",
                true,
                "# long skill body\n".repeat(300).as_str(),
                json!({"kind":"skill"}),
            ),
        );

        assert_eq!(
            block,
            "STATUS: success\nSKILL: cli-defuddle\nREFERENCE: SKILL.md\n"
        );
        assert!(!block.contains("TOOL START"), "{block}");
        assert!(!block.contains("OUTPUT:"), "{block}");
        assert!(!block.contains("activity preview truncated"), "{block}");
    }

    #[test]
    fn parallel_subagents_tool_block_omits_wrapper_and_keeps_safe_summary() {
        let block = format_tool_block(
            &call(
                "parallel_subagents",
                json!({"tasks":[{"intent":"inspect"}],"concurrency":1}),
            ),
            &result(
                "parallel_subagents",
                true,
                "child output",
                json!({"summary":{"total":1,"completed":1,"failed":0,"total_tokens":12345}}),
            ),
        );

        assert!(
            !block.contains("--- TOOL START: parallel_subagents ---"),
            "{block}"
        );
        assert!(
            !block.contains("--- TOOL END: parallel_subagents ---"),
            "{block}"
        );
        assert!(block.contains("STATUS: success"), "{block}");
        assert!(block.contains("TASK_COUNT: 1"), "{block}");
        assert!(block.contains("TASK_IDS: g1"), "{block}");
        assert!(block.contains("TOTAL_TOKENS: 12345"), "{block}");
        assert!(
            block.contains("summary: total=1 completed=1 failed=0 total_tokens=12345"),
            "{block}"
        );
        assert!(!block.contains("child output"), "{block}");
    }

    #[test]
    fn parallel_subagents_tool_block_omits_aggregate_tokens_when_summary_usage_unknown() {
        let block = format_tool_block(
            &call(
                "parallel_subagents",
                json!({"tasks":[{"intent":"known"},{"intent":"unknown"}],"concurrency":2}),
            ),
            &result(
                "parallel_subagents",
                true,
                "child output",
                json!({"summary":{"total":2,"completed":2,"failed":0}}),
            ),
        );

        assert!(
            block.contains("summary: total=2 completed=2 failed=0"),
            "{block}"
        );
        assert!(!block.contains("TOTAL_TOKENS:"), "{block}");
        assert!(!block.contains("total_tokens="), "{block}");
        assert!(!block.contains("child output"), "{block}");
    }

    #[test]
    fn edit_tool_activity_detail_includes_success_diff() {
        let diff =
            "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1,1 +1,1 @@\n-old\n+new";
        let block = format_tool_activity_detail_block(
            &call(
                "edit",
                json!({"path":"a.txt","edits":[{"oldText":"old","newText":"new"}]}),
            ),
            &result_with_diff("edit", true, "applied 1 edits", json!({}), diff),
        );

        assert!(block.contains("EDIT_COUNT: 1"));
        assert!(block.contains("OUTPUT:\napplied 1 edits"));
        assert!(block.contains("DIFF:\ndiff --git a/a.txt b/a.txt"));
        assert!(block.contains("-old"));
        assert!(block.contains("+new"));
    }

    #[test]
    fn edit_tool_block_omits_activity_diff_for_plain_output() {
        let diff = "diff --git a/a.txt b/a.txt\n@@ -1,1 +1,1 @@\n-old\n+new";
        let block = format_tool_block(
            &call(
                "edit",
                json!({"path":"a.txt","edits":[{"oldText":"old","newText":"new"}]}),
            ),
            &result_with_diff("edit", true, "applied 1 edits", json!({}), diff),
        );

        assert!(block.contains("OUTPUT:\napplied 1 edits"));
        assert!(!block.contains("DIFF:"), "{block}");
        assert!(!block.contains("@@ -1"), "{block}");
    }

    #[test]
    fn failed_edit_activity_detail_omits_diff() {
        let diff = "diff --git a/a.txt b/a.txt\n@@ -1,1 +1,1 @@\n-old\n+new";
        let block = format_tool_activity_detail_block(
            &call(
                "edit",
                json!({"path":"a.txt","edits":[{"oldText":"old","newText":"new"}]}),
            ),
            &result_with_diff("edit", false, "edit 0 old_text not found", json!({}), diff),
        );

        assert!(block.contains("STATUS: failure"));
        assert!(!block.contains("DIFF:"), "{block}");
        assert!(!block.contains("@@ -1"), "{block}");
    }

    #[test]
    fn edit_activity_detail_redacts_secret_like_diff_text() {
        let secret = "sk-editSecret123456";
        let diff = format!("diff --git a/a.txt b/a.txt\n@@ -1,1 +1,1 @@\n-old\n+{secret}");
        let block = format_tool_activity_detail_block(
            &call(
                "edit",
                json!({"path":"a.txt","edits":[{"oldText":"old","newText":"new"}]}),
            ),
            &result_with_diff("edit", true, "applied 1 edits", json!({}), &diff),
        );

        assert!(block.contains("<redacted>"));
        assert!(!block.contains(secret));
    }

    #[test]
    fn formats_read_tool_block_with_paths_offset_limit_and_output() {
        let block = format_tool_block(
            &call("read", json!({"paths":["file.txt"],"offset":2,"limit":3})),
            &result("read", true, "hello", json!({})),
        );
        assert!(!block.contains("TOOL START"));
        assert!(block.contains("STATUS: success"));
        assert!(block.contains("PATHS: file.txt"));
        assert!(block.contains("OFFSET: 2"));
        assert!(block.contains("LIMIT: 3"));
        assert!(block.contains("OUTPUT:\nhello\n"));
        assert!(!block.contains("TOOL END"));
        assert!(!block.contains("activity preview truncated"));
    }

    #[test]
    fn formats_multi_file_read_tool_block_with_path_values() {
        let block = format_tool_block(
            &call("read", json!({"paths":["a.txt", "b.txt"], "limit": 2})),
            &result("read", true, "--- FILE: a.txt ---\na", json!({})),
        );

        assert!(block.contains("PATHS: a.txt, b.txt"), "{block}");
        assert!(block.contains("LIMIT: 2"), "{block}");
        assert!(!block.contains("PATH: a.txt"), "{block}");
        assert!(!block.contains("TOOL START"), "{block}");
        assert!(!block.contains("TOOL END"), "{block}");
    }

    #[test]
    fn formats_bash_tool_block_with_command_timeout_exit_status_stdout_stderr() {
        let block = format_tool_block(
            &call("bash", json!({"command":"echo hi","timeout":9})),
            &result(
                "bash",
                true,
                "stdout:\nhi\nstderr:\n",
                json!({"exit_code":0,"timed_out":false}),
            ),
        );
        assert!(block.contains("COMMAND: echo hi"));
        assert!(block.contains("TIMEOUT: 9"));
        assert!(block.contains("EXIT_CODE: 0"));
        assert!(block.contains("TIMED_OUT: false"));
        assert!(block.contains("stdout:\nhi"));
    }

    #[test]
    fn formats_bash_cleanup_warning_without_leaking_secret_text() {
        let secret = "sk-cleanupSecret123456";
        let block = format_tool_block(
            &call("bash", json!({"command":"printf hi"})),
            &result(
                "bash",
                false,
                "stdout:\nhi\nstderr:\n[process cleanup incomplete: TERM signal command failed]",
                json!({
                    "exit_code": null,
                    "timed_out": true,
                    "cleanup_warning": format!("process cleanup incomplete: probe failed {secret}"),
                }),
            ),
        );

        assert!(block.contains("CLEANUP_WARNING: process cleanup incomplete"));
        assert!(block.contains("<redacted>"));
        assert!(!block.contains(secret), "{block}");
    }

    #[test]
    fn bash_cmd_alias_uses_contract_display_label_and_runtime_result_name() {
        let block = format_tool_block(
            &call("shell", json!({"cmd":"echo hi", "timeout":3})),
            &result(
                "bash",
                true,
                "stdout:\nhi\nstderr:\n",
                json!({"exit_code":0,"timed_out":false}),
            ),
        );

        assert!(!block.contains("TOOL START"));
        assert!(block.contains("COMMAND: echo hi"));
        assert!(block.contains("TIMEOUT: 3"));
        assert!(block.contains("EXIT_CODE: 0"));
        assert!(block.contains("TIMED_OUT: false"));
        assert!(!block.contains("CMD:"), "{block}");
    }

    #[test]
    fn formats_failed_tool_block_with_failure_status() {
        let block = format_tool_block(
            &call("unknown", json!({"path":"x"})),
            &result("unknown", false, "boom", json!({})),
        );
        assert!(block.contains("STATUS: failure"));
        assert!(block.contains("OUTPUT:\nboom"));
    }

    #[test]
    fn formats_write_and_edit_without_argument_payloads() {
        let write = format_tool_block(
            &call("write", json!({"path":"a.txt","content":"secret payload"})),
            &result("write", true, "wrote 14 bytes", json!({})),
        );
        assert!(write.contains("CONTENT_BYTES: 14"));
        assert!(!write.contains("secret payload"));
        let edit = format_tool_block(
            &call(
                "edit",
                json!({"path":"a.txt","edits":[{"oldText":"secret","newText":"other"}]}),
            ),
            &result(
                "edit",
                true,
                "applied 3 replacements across 1 edit",
                json!({"replacements":3}),
            ),
        );
        assert!(edit.contains("EDIT_COUNT: 1"));
        assert!(edit.contains("REPLACEMENTS: 3"));
        assert!(!edit.contains("oldText"));
        assert!(!edit.contains("secret"));
    }

    #[test]
    fn write_tool_result_detail_includes_written_data_for_success() {
        let block = format_tool_activity_detail_block(
            &call("write", json!({"path":"a.txt","content":"actual payload"})),
            &result("write", true, "wrote 14 bytes", json!({})),
        );

        assert!(block.contains("DESTINATION_FILE: a.txt"));
        assert!(block.contains("WRITTEN_DATA:\nactual payload"));
    }

    #[test]
    fn write_tool_result_detail_omits_attempted_payload_for_failure() {
        let attempted_payload = "attempted payload that was not written";
        let block = format_tool_activity_detail_block(
            &call("write", json!({"path":"a.txt","content":attempted_payload})),
            &result("write", false, "failed before writing", json!({})),
        );

        assert!(block.contains("STATUS: failure"));
        assert!(block.contains("PATH: a.txt"));
        assert!(!block.contains("DESTINATION_FILE:"), "{block}");
        assert!(!block.contains("WRITTEN_DATA:"), "{block}");
        assert!(!block.contains(attempted_payload), "{block}");
    }

    #[test]
    fn write_tool_result_detail_redacts_secret_written_data_for_success() {
        let secret = "sk-writtenSecret123456";
        let block = format_tool_activity_detail_block(
            &call("write", json!({"path":"secret.txt","content":secret})),
            &result("write", true, "wrote secret", json!({})),
        );

        assert!(block.contains("DESTINATION_FILE: secret.txt"));
        assert!(block.contains("WRITTEN_DATA:\n<redacted>"));
        assert!(!block.contains(secret));
    }

    #[test]
    fn formats_ffgrep_skill_and_parallel_subagents_metadata() {
        let grep = format_tool_block(
            &call(
                "ffgrep",
                json!({"pattern":"fn main","path":"src","limit":5,"context":2}),
            ),
            &result(
                "ffgrep",
                true,
                "src/main.rs:1:fn main",
                json!({"engine":"rg","exit_code":0}),
            ),
        );
        assert!(grep.contains("PATTERN: fn main"));
        assert!(grep.contains("CONTEXT: 2"));
        assert!(grep.contains("ENGINE: rg"));
        let find = format_tool_block(
            &call(
                "fffind",
                json!({"query":"lib","path":"src","kind":"mixed","limit":5,"offset":1}),
            ),
            &result(
                "fffind",
                true,
                "src/lib.rs",
                json!({"engine":"fff","total_matched":7,"truncated":true,"index_ready":true}),
            ),
        );
        assert!(find.contains("QUERY: lib"));
        assert!(find.contains("PATH: src"));
        assert!(find.contains("KIND: mixed"));
        assert!(find.contains("LIMIT: 5"));
        assert!(find.contains("OFFSET: 1"));
        assert!(find.contains("ENGINE: fff"));
        assert!(find.contains("TOTAL_MATCHED: 7"));
        assert!(find.contains("TRUNCATED: true"));
        assert!(find.contains("INDEX_READY: true"));
        let skill = format_tool_block(
            &call(
                "skill",
                json!({"name":"rust-dev","reference":"references/checklist.md"}),
            ),
            &result("skill", true, "body", json!({"kind":"reference"})),
        );
        assert_eq!(
            skill,
            "STATUS: success\nSKILL: rust-dev\nREFERENCE: references/checklist.md\n"
        );
        let sub = format_tool_block(
            &call(
                "parallel_subagents",
                json!({"tasks":[{"intent":"a","identity":"frontend-dev"},{"intent":"b"}],"concurrency":2}),
            ),
            &result("parallel_subagents", true, "done", json!({})),
        );
        assert!(sub.contains("TASK_COUNT: 2"));
        assert!(sub.contains("TASK_IDS: g1, g2"));
        assert!(sub.contains("IDENTITIES: g1=frontend-dev"));
        assert!(sub.contains("CONCURRENCY: 2"));
    }

    #[test]
    fn parallel_subagents_tool_block_omits_identity_line_when_no_identity_selected() {
        let block = format_tool_block(
            &call(
                "parallel_subagents",
                json!({"tasks":[{"intent":"a"},{"intent":"b"}],"concurrency":2}),
            ),
            &result("parallel_subagents", true, "done", json!({})),
        );

        assert!(block.contains("TASK_COUNT: 2"));
        assert!(!block.contains("IDENTITIES:"));
    }

    #[test]
    fn parallel_subagents_tool_block_does_not_leak_child_secret_payloads() {
        let secret = "sk-childSecret123456";
        let block = format_tool_block(
            &call(
                "parallel_subagents",
                json!({"tasks":[{"intent":"inspect"}],"concurrency":1}),
            ),
            &result(
                "parallel_subagents",
                false,
                &format!(
                    r#"{{"results":[{{"id":"g1","output":"{secret}","error":"token={secret}"}}]}}"#
                ),
                json!({"summary":{"total":1,"completed":0,"failed":1}}),
            ),
        );
        assert!(block.contains("TASK_COUNT: 1"));
        assert!(block.contains("summary: total=1 completed=0 failed=1"));
        assert!(!block.contains(secret), "{block}");
        assert!(!block.contains("token="), "{block}");
    }

    #[test]
    fn tool_display_redacts_secret_values() {
        let secret = "sk-testSecret123456";
        let block = format_tool_block(
            &call("bash", json!({"command": format!("echo {secret}")})),
            &result(
                "bash",
                true,
                &format!("stdout:\n{secret}\nstderr:\n"),
                json!({}),
            ),
        );
        assert!(block.contains("<redacted>"));
        assert!(!block.contains(secret));
    }

    #[test]
    fn search_tool_blocks_show_safe_query_and_result_metadata() {
        let web = format_tool_block(
            &call(
                "web_search",
                json!({"query":"rust", "includeContent": true}),
            ),
            &result(
                "web_search",
                true,
                "# rust\nEXA_API_KEY=sk-webSecret123456",
                json!({"query_count":1,"total_results":2,"include_content":true,"truncated":false}),
            ),
        );
        assert!(web.contains("QUERY: rust"));
        assert!(web.contains("QUERY_COUNT: 1"));
        assert!(web.contains("RESULTS: 2"));
        assert!(web.contains("INCLUDE_CONTENT: true"));
        assert!(web.contains("TRUNCATED: false"));
        assert!(web.contains("<redacted>"));
        assert!(!web.contains("sk-webSecret"));

        let code = format_tool_block(
            &call("code_search", json!({"query":"reqwest timeout"})),
            &result(
                "code_search",
                true,
                "context",
                json!({"results":3,"truncated":true}),
            ),
        );
        assert!(code.contains("QUERY: reqwest timeout"));
        assert!(code.contains("RESULTS: 3"));
        assert!(code.contains("TRUNCATED: true"));
    }

    #[test]
    fn browser_tool_block_shows_safe_metadata() {
        let block = format_tool_block(
            &call(
                "browser",
                json!({"command":"snapshot -i","mode":"connect","connectUrl":"http://user:secret@localhost:9222?token=sk-liveSecret123456"}),
            ),
            &result(
                "browser",
                false,
                "dev-browser failed with token=sk-resultSecret123456",
                json!({
                    "action":"snapshot",
                    "mode":"connect",
                    "connect_url":"http://<redacted>@localhost:9222?<redacted>",
                    "ignore_https_errors":false,
                    "exit_code":7,
                    "timed_out":false,
                    "truncated":false,
                    "screenshot_path":"/tmp/screen.png"
                }),
            ),
        );

        assert!(block.contains("COMMAND: snapshot -i"));
        assert!(block.contains("MODE: connect"));
        assert!(block.contains("ACTION: snapshot"));
        assert!(block.contains("CONNECT_URL: http://<redacted>@localhost:9222?<redacted>"));
        assert!(block.contains("EXIT_CODE: 7"));
        assert!(block.contains("TIMED_OUT: false"));
        assert!(block.contains("TRUNCATED: false"));
        assert!(block.contains("SCREENSHOT_PATH: /tmp/screen.png"));
        assert!(block.contains("<redacted>"));
        assert!(!block.contains("sk-liveSecret"));
        assert!(!block.contains("sk-resultSecret"));
    }

    #[test]
    fn unknown_tool_metadata_filters_credential_like_scalar_keys_case_insensitively() {
        let block = format_tool_block(
            &call(
                "custom_tool",
                json!({
                    "path": "safe.txt",
                    "count": 3,
                    "Authorization": "Bearer secret-1",
                    "apiKey": "secret-2",
                    "accessToken": "secret-3",
                    "ACCESS_TOKEN": "secret-4",
                    "token": "secret-5",
                    "secret": "secret-6",
                    "password": "secret-7",
                    "bearer": "secret-8",
                    "credential": "secret-9"
                }),
            ),
            &result("custom_tool", true, "ok", json!({})),
        );

        assert!(block.contains("PATH: safe.txt"));
        assert!(block.contains("COUNT: 3"));
        for leaked in [
            "AUTHORIZATION:",
            "APIKEY:",
            "ACCESSTOKEN:",
            "ACCESS_TOKEN:",
            "TOKEN:",
            "SECRET:",
            "PASSWORD:",
            "BEARER:",
            "CREDENTIAL:",
            "secret-",
        ] {
            assert!(!block.contains(leaked), "leaked {leaked} in {block}");
        }
    }
}
