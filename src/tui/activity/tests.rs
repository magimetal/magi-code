use super::*;

const OLD_ACTIVITY_PREVIEW_TRUNCATED_MARKER: &str = "[… activity preview truncated …]";

#[test]
fn bound_preview_limits_bytes_without_visible_marker() {
    let (bounded, truncated) = bound_preview(&"x".repeat(MAX_ACTIVITY_PREVIEW_BYTES + 1));

    assert!(truncated);
    assert!(bounded.len() <= MAX_ACTIVITY_PREVIEW_BYTES);
    assert!(!bounded.contains(OLD_ACTIVITY_PREVIEW_TRUNCATED_MARKER));
}

#[test]
fn bound_preview_limits_lines_without_visible_marker() {
    let (bounded, truncated) = bound_preview(&"line\n".repeat(MAX_ACTIVITY_PREVIEW_LINES + 20));

    assert!(truncated);
    assert!(bounded.lines().count() <= MAX_ACTIVITY_PREVIEW_LINES);
    assert!(!bounded.contains(OLD_ACTIVITY_PREVIEW_TRUNCATED_MARKER));
}

fn activity_node_for_tree_metadata(
    kind: ActivityKind,
    tool_name: &str,
    params: Value,
    fields: Vec<(String, String)>,
) -> ActivityNode {
    ActivityNode {
        id: ActivityId::new("activity"),
        transcript_tool_name: None,
        transcript_subagent: None,
        transcript_reasoning: None,
        transcript_bash_command: None,
        parent_id: None,
        parent_provenance: ActivityParentProvenance::Unavailable,
        kind,
        status: ActivityStatus::Success,
        started_at: chrono::Local::now(),
        update_sequence: 0,
        own_update_sequence: 0,
        preview: String::new(),
        preview_truncated: false,
        subagent_display: SubagentDisplayState::default(),
        usage: None,
        last_known_cache_percent: None,
        last_known_latest_cache_percent: None,
        tool_detail: Some(crate::output::ToolActivityDetail {
            tool_name: tool_name.into(),
            label: "read 1 file".into(),
            params,
            metadata: Value::Null,
            status: ActivityStatus::Success,
            output: "".into(),
            applied_diff: None,
        }),
        hash_edit_tree_summary: None,
        metadata: ActivityMetadata {
            label: "read 1 file".to_string(),
            detail: None,
            fields,
        },
    }
}

fn read_activity_detail(params: Value, metadata: Value) -> crate::output::ToolActivityDetail {
    crate::output::ToolActivityDetail {
        tool_name: "read".into(),
        label: "read file".into(),
        params,
        metadata,
        status: ActivityStatus::Success,
        output: String::new().into(),
        applied_diff: None,
    }
}

fn hash_edit_activity_detail(
    input: &str,
    status: ActivityStatus,
) -> crate::output::ToolActivityDetail {
    crate::output::ToolActivityDetail {
        tool_name: "hash_edit".into(),
        label: "hash_edit".into(),
        params: serde_json::json!({"input": input}),
        metadata: Value::Null,
        status,
        output: String::new().into(),
        applied_diff: None,
    }
}

fn hash_edit_activity_node(input: &str, fields: Vec<(String, String)>) -> ActivityNode {
    let detail = hash_edit_activity_detail(input, ActivityStatus::Success);
    let hash_edit_tree_summary = hash_edit_activity_tree_summary(&detail);
    let mut node = activity_node_for_tree_metadata(
        ActivityKind::Tool,
        "hash_edit",
        serde_json::json!({"input": input}),
        fields,
    );
    node.tool_detail = Some(detail);
    node.hash_edit_tree_summary = hash_edit_tree_summary;
    node
}

#[test]
fn hash_edit_activity_tree_summary_formats_stable_operation_verbs() {
    for (input, expected_label, expected_metadata) in [
        (
            "[activity.rs#ABCD]\nSWAP 1.=1:\n+new",
            "hash_edit 1 file",
            "Update activity.rs",
        ),
        (
            "[old.rs#ABCD]\nMV new.rs",
            "hash_edit 1 file",
            "Move old.rs → new.rs",
        ),
        (
            "[legacy.rs#ABCD]\nREM",
            "hash_edit 1 file",
            "Delete legacy.rs",
        ),
    ] {
        let detail = hash_edit_activity_detail(input, ActivityStatus::Running);
        assert_eq!(
            hash_edit_activity_tree_summary(&detail).map(|summary| summary.label()),
            Some(expected_label.to_string())
        );
        assert_eq!(
            compact_activity_tree_metadata(&hash_edit_activity_node(
                input,
                vec![("bytes".to_string(), "99".to_string())],
            )),
            expected_metadata
        );
    }
}

#[test]
fn hash_edit_activity_tree_summary_truncates_after_two_operations() {
    let input =
        "[old.rs#ABCD]\nMV new.rs\n[tests.rs#ABCD]\nSWAP 1.=1:\n+new\n[legacy.rs#ABCD]\nREM";
    let detail = hash_edit_activity_detail(input, ActivityStatus::Success);
    assert_eq!(
        hash_edit_activity_tree_summary(&detail).map(|summary| summary.label()),
        Some("hash_edit 3 files".to_string())
    );
    assert_eq!(
        compact_activity_tree_metadata(&hash_edit_activity_node(
            input,
            vec![("bytes".to_string(), "99".to_string())],
        )),
        "Move old.rs → new.rs, Update tests.rs … +1"
    );
}

#[test]
fn hash_edit_activity_tree_summary_uses_unique_suffixes_for_all_paths() {
    let input = "[a/mod.rs#ABCD]\nMV b/mod.rs\n[c/mod.rs#ABCD]\nSWAP 1.=1:\n+new";
    assert_eq!(
        compact_activity_tree_metadata(&hash_edit_activity_node(input, Vec::new(),)),
        "Move a/mod.rs → b/mod.rs, Update c/mod.rs"
    );
}

#[test]
fn hash_edit_activity_tree_summary_falls_back_for_malformed_input() {
    let input = "not a hashline patch";
    let node = hash_edit_activity_node(input, vec![("bytes".to_string(), "42".to_string())]);
    assert_eq!(compact_activity_tree_metadata(&node), "bytes 20");
    assert_eq!(
        hash_edit_activity_tree_summary(node.tool_detail.as_ref().unwrap())
            .map(|summary| summary.label()),
        Some("hash_edit".to_string())
    );
    assert_eq!(
        node.hash_edit_tree_summary
            .as_ref()
            .map(|summary| summary.metadata()),
        Some("bytes 20".to_string())
    );
}

#[test]
fn hash_edit_activity_tree_summary_uses_metadata_input_bytes_after_param_redaction() {
    let secret = "credential-value";
    let input = format!("not a hashline patch api_key={secret}");
    let call = crate::providers::ToolCall {
        id: "hash-edit-result-only".to_string(),
        name: "hash_edit".to_string(),
        arguments: serde_json::json!({"input": input.clone()}),
    };
    let result = crate::tools::ToolResult {
        tool_name: "hash_edit".to_string(),
        success: false,
        content: String::new(),
        metadata: serde_json::json!({"input_bytes": input.len()}),
        display: crate::tools::ToolResultDisplay::default(),
    };
    let detail = crate::output::tool_display::tool_activity_detail(
        &call,
        &result,
        "hash_edit",
        ActivityStatus::Failed,
    );
    let sanitized_input = detail.params["input"].as_str().expect("input parameter");
    assert_ne!(sanitized_input.len(), input.len());
    assert!(!sanitized_input.contains(secret));

    let summary = hash_edit_activity_tree_summary(&detail).expect("malformed summary");
    assert_eq!(summary.metadata(), format!("bytes {}", input.len()));
}

#[test]
fn hash_edit_activity_tree_summary_sanitizes_paths_and_omits_patch_body() {
    let input =
        "[src/\u{1b}[31mapi_key=supersecret.rs#ABCD]\nSWAP 1.=1:\n+PATCH_BODY_MUST_NOT_RENDER";
    let summary = compact_activity_tree_metadata(&hash_edit_activity_node(input, Vec::new()));
    assert!(!summary.contains('\u{1b}'));
    assert!(!summary.contains("supersecret"));
    assert!(summary.contains("<redacted>"), "{summary}");
    assert!(!summary.contains("PATCH_BODY_MUST_NOT_RENDER"));
}

#[test]
fn hash_edit_activity_tree_summary_is_preserved_across_statuses() {
    let input = "[activity.rs#ABCD]\nSWAP 1.=1:\n+new";
    for status in [
        ActivityStatus::Running,
        ActivityStatus::Success,
        ActivityStatus::Failed,
    ] {
        let detail = hash_edit_activity_detail(input, status);
        assert_eq!(
            hash_edit_activity_tree_summary(&detail).map(|summary| summary.metadata()),
            Some("Update activity.rs".to_string())
        );
    }
}

#[test]
fn compact_read_activity_metadata_uses_canonical_selector_metadata() {
    for (metadata, expected) in [
        (
            serde_json::json!({
                "source": "src/filename.ext",
                "path": "/workspace/src/filename.ext",
                "offset": 99,
                "selector": {"raw": false, "lines": {"type": "single", "line": 136}}
            }),
            "filename.ext:136",
        ),
        (
            serde_json::json!({
                "source": "src/filename.ext",
                "offset": 99,
                "selector": {"raw": false, "lines": {"type": "range", "start": 2, "end": 8}}
            }),
            "filename.ext:2",
        ),
        (
            serde_json::json!({
                "source": "src/filename.ext",
                "offset": 99,
                "selector": {"raw": false, "lines": {"type": "from_start", "end": 8}}
            }),
            "filename.ext:1",
        ),
        (
            serde_json::json!({
                "source": "src/filename.ext",
                "offset": 99,
                "selector": {"raw": false, "lines": {"type": "from_line", "start": 4}}
            }),
            "filename.ext:4",
        ),
        (
            serde_json::json!({
                "source": "src/filename.ext",
                "offset": 99,
                "selector": {"raw": false, "lines": {"type": "count", "start": 5, "count": 2}}
            }),
            "filename.ext:5",
        ),
        (
            serde_json::json!({
                "source": "src/filename.ext",
                "offset": 99,
                "selector": {"raw": true, "lines": {"type": "range", "start": 6, "end": 9}}
            }),
            "filename.ext:6",
        ),
        (
            serde_json::json!({
                "source": "nested/file.rs",
                "offset": 136,
                "selector": null,
                "raw": false
            }),
            "file.rs:136",
        ),
        (
            serde_json::json!({
                "source": "notes:raw",
                "path": "/workspace/notes:raw",
                "offset": 11,
                "selector": null,
                "raw": false
            }),
            "notes:raw:11",
        ),
    ] {
        assert_eq!(
            compact_read_activity_detail(&read_activity_detail(Value::Null, metadata)),
            Some(expected.to_string()),
            "expected={expected}"
        );
    }
}

#[test]
fn compact_read_activity_metadata_fallback_does_not_parse_request_selectors() {
    let detail = read_activity_detail(
        serde_json::json!({"path": "src/notes:raw", "offset": 9}),
        serde_json::json!({"offset": 9, "selector": "malformed"}),
    );
    assert_eq!(
        compact_read_activity_detail(&detail),
        Some("notes:raw".to_string())
    );
}

#[test]
fn compact_read_activity_failed_single_preserves_requested_selector() {
    let mut detail = read_activity_detail(
        serde_json::json!({"path": "src/file.rs:136", "offset": 1}),
        serde_json::json!({}),
    );
    detail.status = ActivityStatus::Failed;

    assert_eq!(
        compact_read_activity_detail(&detail),
        Some("file.rs:136".to_string())
    );
}

#[test]
fn compact_read_activity_partial_failure_does_not_append_to_request_only_targets() {
    let mut detail = read_activity_detail(
        serde_json::json!({"paths": ["src/file.rs:136", "src/ok.rs", "omitted.rs"]}),
        serde_json::json!({
            "offset": 1,
            "results": [
                {
                    "requested_path": "src/file.rs:136",
                    "success": false,
                    "error": "missing"
                },
                {
                    "requested_path": "src/ok.rs",
                    "source": "src/ok.rs",
                    "success": true,
                    "selector": null
                },
                {
                    "requested_path": "omitted.rs",
                    "success": false,
                    "omitted": true
                }
            ]
        }),
    );
    detail.status = ActivityStatus::Failed;

    assert_eq!(
        compact_read_activity_detail(&detail),
        Some("file.rs:136, ok.rs:1 …".to_string())
    );
}

#[test]
fn compact_read_activity_metadata_uses_shortest_unique_local_suffixes() {
    let metadata = serde_json::json!({
        "offset": 7,
        "results": [
            {"requested_path": "src/a/mod.rs", "source": "src/a/mod.rs", "selector": null},
            {"requested_path": "src/b/mod.rs", "source": "src/b/mod.rs", "selector": null},
            {"requested_path": "src/c/lib.rs", "source": "src/c/lib.rs", "selector": null}
        ]
    });
    assert_eq!(
        compact_read_activity_detail(&read_activity_detail(Value::Null, metadata)),
        Some("a/mod.rs:7, b/mod.rs:7 …".to_string())
    );
}

#[test]
fn compact_read_activity_metadata_strips_mixed_case_signed_url_parts() {
    let signed_url = "HTTPS://user:password@example.com/docs?X-Amz-Signature=secret#fragment";
    let metadata = serde_json::json!({
        "offset": 136,
        "source": signed_url,
        "selector": null
    });
    let summary = compact_read_activity_detail(&read_activity_detail(Value::Null, metadata))
        .expect("signed URL summary");
    assert_eq!(summary, "https://example.com/docs");
    assert!(!summary.contains("password"));
    assert!(!summary.contains("X-Amz-Signature"));
    assert!(!summary.contains("fragment"));
    assert_eq!(
        sanitize_read_activity_label(&format!("read {signed_url}")),
        "read https://example.com/docs"
    );

    let malformed_url =
        "HTTPS://user:password@example.com:badport/docs?X-Amz-Signature=secret#fragment";
    let mut failed = read_activity_detail(
        serde_json::json!({"path": malformed_url}),
        serde_json::json!({}),
    );
    failed.status = ActivityStatus::Failed;
    failed.label = format!("read {malformed_url}").into();
    assert_eq!(
        compact_read_activity_detail(&failed),
        Some("HTTPS://example.com:badport/docs".to_string())
    );
    assert_eq!(
        sanitize_read_activity_label(&failed.label),
        "read HTTPS://example.com:badport/docs"
    );
}

#[test]
fn compact_read_activity_pending_label_sanitizes_mixed_case_url() {
    let signed_url = "HTTPS://user:password@example.com/docs?X-Amz-Signature=secret#fragment";
    let mut detail = read_activity_detail(
        serde_json::json!({"path": signed_url}),
        serde_json::json!({}),
    );
    detail.status = ActivityStatus::Running;
    detail.label = format!("read {signed_url}").into();

    assert_eq!(compact_read_activity_detail(&detail), None);
    assert_eq!(
        sanitize_read_activity_label(&detail.label),
        "read https://example.com/docs"
    );
}

#[test]
fn compact_read_activity_metadata_preserves_resources_and_truncates_targets() {
    assert_eq!(
        compact_read_activity_detail(&read_activity_detail(
            Value::Null,
            serde_json::json!({
                "offset": 136,
                "results": [
                    {
                        "requested_path": "https://example.com/docs?signature=secret#fragment",
                        "source": "https://example.com/docs?signature=secret#fragment",
                        "selector": null
                    },
                    {
                        "requested_path": "skill://guide/reference:7",
                        "source": "skill://guide/reference",
                        "selector": {"raw": false, "lines": {"type": "single", "line": 7}}
                    }
                ]
            }),
        )),
        Some("https://example.com/docs, skill://guide/reference:7".to_string())
    );
    assert_eq!(
        compact_read_activity_detail(&read_activity_detail(
            Value::Null,
            serde_json::json!({
                "offset": 3,
                "results": [
                    {"requested_path": "one.rs", "source": "one.rs", "selector": null},
                    {"requested_path": "two.rs", "source": "two.rs", "selector": null},
                    {"requested_path": "three.rs", "source": "three.rs", "selector": null}
                ]
            }),
        )),
        Some("one.rs:3, two.rs:3 …".to_string())
    );
}

#[test]
fn compact_activity_tree_metadata_falls_back_for_invalid_read_and_non_read_nodes() {
    let fields = vec![
        ("files".to_string(), "1".to_string()),
        ("offset".to_string(), "136".to_string()),
    ];
    let expected = "files 1 • offset 136";

    assert_eq!(
        compact_activity_tree_metadata(&activity_node_for_tree_metadata(
            ActivityKind::Tool,
            "read",
            serde_json::json!({}),
            fields.clone(),
        )),
        expected
    );
    assert_eq!(
        compact_activity_tree_metadata(&activity_node_for_tree_metadata(
            ActivityKind::Tool,
            "read",
            serde_json::json!({"paths": "not-an-array"}),
            fields.clone(),
        )),
        expected
    );
    assert_eq!(
        compact_activity_tree_metadata(&activity_node_for_tree_metadata(
            ActivityKind::Tool,
            "bash",
            serde_json::json!({"command": "echo ok"}),
            fields.clone(),
        )),
        expected
    );
    assert_eq!(
        compact_activity_tree_metadata(&activity_node_for_tree_metadata(
            ActivityKind::Hook,
            "read",
            serde_json::json!({"paths": ["file.rs"]}),
            fields,
        )),
        expected
    );
}

#[test]
fn tool_detail_collapses_only_metadata_section() {
    let detail = crate::output::ToolActivityDetail {
        tool_name: "read".into(),
        label: "read file".into(),
        params: serde_json::json!({"path":"secret-path"}),
        metadata: serde_json::json!({"lines":3}),
        status: ActivityStatus::Success,
        output: "visible output".into(),
        applied_diff: None,
    };

    let lines = tool_activity_detail_lines(&detail, false);
    let body = lines
        .body
        .iter()
        .map(DisplayLine::plain_text)
        .collect::<Vec<_>>();
    assert!(body.iter().any(|line| line == "▸ Metadata / Params"));
    assert!(!body.iter().any(|line| line.contains("secret-path")));
    assert!(body.iter().any(|line| line == "Sanitized Output:"));
    assert!(body.iter().any(|line| line == "visible output"));
    assert_eq!(lines.metadata_header, Some(1));
}

#[test]
fn tool_detail_uses_exact_section_order_and_diff_roles() {
    let detail = crate::output::ToolActivityDetail {
        tool_name: "hash_edit".into(),
        label: "hash_edit src/lib.rs".into(),
        params: serde_json::json!({"input":"patch"}),
        metadata: serde_json::json!({"files_changed":1}),
        status: ActivityStatus::Success,
        output: "applied patch".into(),
        applied_diff: Some("diff --git a/src/lib.rs b/src/lib.rs\n@@ -1 +1 @@\n-old\n+new".into()),
    };

    let lines = tool_activity_detail_lines(&detail, true);
    assert_eq!(lines.summary[0].plain_text(), "Status: SUCCESS");
    assert_eq!(
        lines.summary[1].plain_text(),
        "Tool • hash_edit • hash_edit src/lib.rs"
    );
    let body = lines
        .body
        .iter()
        .map(DisplayLine::plain_text)
        .collect::<Vec<_>>();
    let metadata = body
        .iter()
        .position(|line| line == "▾ Metadata / Params")
        .unwrap();
    let output = body
        .iter()
        .position(|line| line == "Sanitized Output:")
        .unwrap();
    let diff = body
        .iter()
        .position(|line| line == "Applied Diff:")
        .unwrap();
    assert!(metadata < output && output < diff, "{body:?}");
    assert!(body.iter().any(|line| line == "applied patch"));
    assert!(lines.body.iter().any(|line| {
        line.plain_text() == "-old"
            && line
                .spans
                .first()
                .is_some_and(|span| span.role == DisplayRole::DiffRemoved)
    }));
    assert!(lines.body.iter().any(|line| {
        line.plain_text() == "+new"
            && line
                .spans
                .first()
                .is_some_and(|span| span.role == DisplayRole::DiffInserted)
    }));
}
