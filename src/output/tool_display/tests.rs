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
fn bash_summary_and_details_show_jev_assessment() {
    let call = call("bash", json!({"command":"rm -rf target"}));
    let result = result(
        "bash",
        true,
        "",
        json!({
            "exit_code": 0,
            "bash_protection": {
                "consulted": true,
                "protection_level": "relaxed",
                "score": 1.92,
                "confidence": 0.94,
                "probabilities": {"0": 0.01, "1": 0.06, "2": 0.93},
                "decision": "allowed by user",
                "failure_policy": null
            }
        }),
    );

    assert!(tool_summary_metadata(&call, &result).contains(&(
        "jev".to_string(),
        "risk 1.92/2 · confidence 94% · allowed by user".to_string()
    )));
    let block = format_tool_block(&call, &result);
    assert!(block.contains("JEV PROTECTION LEVEL: relaxed"), "{block}");
    assert!(
        block.contains("JEV PROBABILITIES: 0=1%, 1=6%, 2=93%"),
        "{block}"
    );
}

#[test]
fn hash_edit_display_label_pending_summary_and_diff_match_edit_shape() {
    let hash_call = call("hash_edit", json!({"input":"[a.txt#ABCD]\nSWAP 1:\n1:new"}));
    assert!(should_show_pending_tool(&hash_call));
    assert_eq!(tool_display_label(&hash_call), "hash_edit");
    assert_eq!(pending_tool_status(&hash_call), ToolStatus::Running);
    assert_eq!(
        pending_tool_summary_metadata(&hash_call),
        vec![("bytes".to_string(), "26".to_string())]
    );

    let diff = "diff --git a/a.txt b/a.txt\n@@ -1,1 +1,1 @@\n-old\n+new";
    let result = result_with_diff(
        "hash_edit",
        true,
        "applied hash edit",
        json!({"path":"a.txt","input_bytes":26}),
        diff,
    );
    let summary = tool_summary_metadata(&hash_call, &result);
    assert_eq!(summary, vec![("bytes".to_string(), "26".to_string())]);
    let detail = tool_activity_detail(&hash_call, &result, "hash edit", ActivityStatus::Success);
    assert_eq!(detail.applied_diff.as_deref(), Some(diff));
}

#[test]
fn subagents_tool_block_omits_wrapper_and_keeps_safe_summary() {
    let block = format_tool_block(
        &call(
            "subagents",
            json!({"tasks":[{"intent":"inspect"}],"concurrency":1}),
        ),
        &result(
            "subagents",
            true,
            "child output",
            json!({"summary":{"total":1,"completed":1,"failed":0,"total_tokens":12345}}),
        ),
    );

    assert!(!block.contains("--- TOOL START: subagents ---"), "{block}");
    assert!(!block.contains("--- TOOL END: subagents ---"), "{block}");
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
fn subagents_tool_block_omits_aggregate_tokens_when_summary_usage_unknown() {
    let block = format_tool_block(
        &call(
            "subagents",
            json!({"tasks":[{"intent":"known"},{"intent":"unknown"}],"concurrency":2}),
        ),
        &result(
            "subagents",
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
fn read_activity_detail_redacts_credentials_and_strips_controls() {
    let target = "https://user:secret@example.com/file?token=literal\x1b[31m:raw:2-4\nforged\trow";
    let read_call = call(
        "read",
        json!({"path":target, "api_key":"plain-param-secret"}),
    );
    let label = format!("read {target}\x1b]0;hidden\x07");
    let pending = tool_activity_detail_pending(&read_call, label.clone(), ActivityStatus::Running);

    assert_eq!(
        pending.params["path"],
        "https://user:secret@example.com/file?token=<redacted>forgedrow"
    );
    assert_eq!(pending.params["api_key"], "<redacted>");
    assert_eq!(
        pending.label.as_ref(),
        "read https://user:secret@example.com/file?token=<redacted>forgedrow"
    );
    assert_eq!(
        tool_display_label(&read_call),
        "read https://user:secret@example.com/file?token=<redacted>forgedrow"
    );

    let read_result = result(
        "read",
        false,
        "authorization: Bearer useful-error\x1b[2J",
        json!({
            "error":"could not read token=literal\x1b]8;;https://bad.example\x1b\\",
            "api_key":"plain-metadata-secret",
            "title":"authorization: Bearer metadata-secret",
            "results":[{
                "requested_path":target,
                "success":false,
                "error":"authorization: Bearer useful-error\x07"
            }]
        }),
    );
    let detail = tool_activity_detail(&read_call, &read_result, label, ActivityStatus::Failed);

    assert_eq!(detail.metadata["error"], "could not read token=<redacted>");
    assert_eq!(detail.metadata["api_key"], "<redacted>");
    assert_eq!(
        detail.metadata["results"][0]["requested_path"],
        "https://user:secret@example.com/file?token=<redacted>forgedrow"
    );
    assert_eq!(
        detail.metadata["results"][0]["error"],
        "authorization: <redacted> <redacted>"
    );
    assert_eq!(
        detail.metadata["title"],
        "authorization: <redacted> <redacted>"
    );
    assert_eq!(
        detail.output.as_ref(),
        "authorization: <redacted> <redacted>"
    );
}

#[test]
fn generic_activity_detail_keeps_credential_redaction() {
    let generic_call = call(
        "bash",
        json!({"command":"printf hi", "api_key":"plain-secret"}),
    );
    let detail = tool_activity_detail(
        &generic_call,
        &result(
            "bash",
            false,
            "authorization: Bearer useful-error",
            json!({"access_token":"plain-token"}),
        ),
        "bash token=label-secret",
        ActivityStatus::Failed,
    );

    assert_eq!(detail.params["api_key"], "<redacted>");
    assert_eq!(detail.metadata["access_token"], "<redacted>");
    assert_eq!(detail.label.as_ref(), "bash token=<redacted>");
    assert!(!detail.output.contains("useful-error"));
    assert!(detail.output.contains("<redacted>"));
}

#[test]
fn read_tool_block_preserves_resource_headers_and_errors_but_redacts_content() {
    let target = "https://user:secret@example.com/file?token=literal\x1b[31m:2-4";
    let content = format!(
        "--- FILE: {target} ---\nERROR: authorization: Bearer file-secret\n\n--- FILE: missing ---\nERROR: authorization: Bearer useful-error\x1b]0;hidden\x07"
    );
    let block = format_tool_block(
        &call("read", json!({"paths":[target, "missing"]})),
        &result(
            "read",
            true,
            &content,
            json!({
                "results":[
                    {"requested_path":target,"success":true},
                    {"requested_path":"missing","success":false,"error":"authorization: Bearer useful-error"}
                ]
            }),
        ),
    );

    assert!(
        block.contains("--- FILE: https://user:secret@example.com/file?token=<redacted>"),
        "{block}"
    );
    assert!(
        block.contains("ERROR: authorization: <redacted> <redacted>"),
        "{block}"
    );
    assert!(!block.contains("file-secret"), "{block}");
    assert!(!block.contains("useful-error"), "{block}");
    assert!(!block.contains("hidden"), "{block}");
    assert!(!block.contains('\x1b'), "{block}");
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
fn formats_write_without_argument_payloads() {
    let write = format_tool_block(
        &call("write", json!({"path":"a.txt","content":"secret payload"})),
        &result("write", true, "wrote 14 bytes", json!({})),
    );
    assert!(write.contains("CONTENT_BYTES: 14"));
    assert!(!write.contains("secret payload"));
}

#[test]
fn formats_list_files_metadata_with_truncation() {
    let block = format_tool_block(
        &call("list_files", json!({"path":"dir"})),
        &result(
            "list_files",
            true,
            "a.txt\nb.txt",
            json!({"path":"dir","files":2,"directories":1,"truncated":false}),
        ),
    );

    assert!(block.contains("PATH: dir"), "{block}");
    assert!(block.contains("FILES: 2"), "{block}");
    assert!(block.contains("DIRECTORIES: 1"), "{block}");
    assert!(block.contains("TRUNCATED: false"), "{block}");
}

#[test]
fn formats_grep_find_and_subagents_metadata() {
    let grep = format_tool_block(
        &call(
            "grep",
            json!({"patterns":["fn main"],"path":"src","limit":5,"context":2}),
        ),
        &result(
            "grep",
            true,
            "src/main.rs:1:fn main",
            json!({"engine":"native"}),
        ),
    );
    assert!(grep.contains("PATTERN: fn main"));
    assert!(grep.contains("CONTEXT: 2"));
    assert!(grep.contains("ENGINE: native"));
    assert!(!grep.contains("EXIT_CODE"));
    assert_eq!(
        tool_display_label(&call("grep", json!({"patterns":["alpha", "beta"]}))),
        "grep alpha, beta"
    );
    let find = format_tool_block(
        &call(
            "find",
            json!({"query":"lib","path":"src","kind":"mixed","limit":5,"offset":1}),
        ),
        &result(
            "find",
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
    let sub = format_tool_block(
        &call(
            "subagents",
            json!({"tasks":[{"intent":"a","identity":"frontend-dev"},{"intent":"b"}],"concurrency":2}),
        ),
        &result("subagents", true, "done", json!({})),
    );
    assert!(sub.contains("TASK_COUNT: 2"));
    assert!(sub.contains("TASK_IDS: g1, g2"));
    assert!(sub.contains("IDENTITIES: g1=frontend-dev"));
    assert!(sub.contains("CONCURRENCY: 2"));
}

#[test]
fn subagents_tool_block_omits_identity_line_when_no_identity_selected() {
    let block = format_tool_block(
        &call(
            "subagents",
            json!({"tasks":[{"intent":"a"},{"intent":"b"}],"concurrency":2}),
        ),
        &result("subagents", true, "done", json!({})),
    );

    assert!(block.contains("TASK_COUNT: 2"));
    assert!(!block.contains("IDENTITIES:"));
}

#[test]
fn subagents_tool_block_does_not_leak_child_secret_payloads() {
    let secret = "sk-childSecret123456";
    let block = format_tool_block(
        &call(
            "subagents",
            json!({"tasks":[{"intent":"inspect"}],"concurrency":1}),
        ),
        &result(
            "subagents",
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
        &call("web", json!({"operation":"search", "query":"rust"})),
        &result(
            "web",
            true,
            "# rust\nEXA_API_KEY=sk-webSecret123456",
            json!({"results":2,"truncated":false}),
        ),
    );
    assert!(web.contains("QUERY: rust"));
    assert!(web.contains("RESULTS: 2"));
    assert!(web.contains("TRUNCATED: false"));
    assert!(web.contains("<redacted>"));
    assert!(!web.contains("sk-webSecret"));
}

#[test]
fn unknown_tool_metadata_redacts_secret_like_values_under_safe_scalar_keys() {
    let secret = "sk-safeScalarSecret123456";
    let block = format_tool_block(
        &call(
            "custom_tool",
            json!({"path":"safe.txt","note":secret,"enabled":true,"count":3}),
        ),
        &result("custom_tool", true, "ok", json!({})),
    );

    assert!(block.contains("PATH: safe.txt"), "{block}");
    assert!(block.contains("NOTE: <redacted>"), "{block}");
    assert!(block.contains("ENABLED: true"), "{block}");
    assert!(block.contains("COUNT: 3"), "{block}");
    assert!(!block.contains(secret), "{block}");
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

#[test]
fn code_mode_response_tokens_count_protected_outer_result_including_host_evidence() {
    let raw_output =
        json!({"value":"large nested content ".repeat(1000), "status":"completed"}).to_string();
    let evidence = json!({"inner_calls":1,"successful":1,"warnings":["read: quarantined"]});
    let result = result(
        "code_mode",
        true,
        &raw_output,
        json!({
            "code_mode_execution": evidence,
            "prompt_injection_protection":{"action":"quarantine","enforced":true}
        }),
    );
    let detail = tool_activity_detail(
        &call("code_mode", json!({"code":"return result;"})),
        &result,
        "code_mode",
        ActivityStatus::Success,
    );
    let expected_response = format!(
        "Tool output withheld by prompt-injection protection. Raw output remains in local session history; it has not been cleared for model context.\nHost-owned Code Mode execution evidence and warnings:\n{evidence}"
    );
    assert_eq!(
        detail.metadata["code_mode_response_token_estimate"],
        crate::context::estimate_text_tokens(&expected_response)
    );
    assert!(
        detail.metadata["code_mode_response_token_estimate"]
            .as_u64()
            .unwrap()
            < crate::context::estimate_text_tokens(&raw_output) as u64
    );
    assert!(
        result
            .metadata
            .get("code_mode_response_token_estimate")
            .is_none()
    );
}
