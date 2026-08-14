use super::*;
use crate::output::{ActivityEvent, ActivityKind, ActivityMetadata, ActivityStatus, OutputEvent};

fn roles(state: &MissionControlState) -> Vec<TranscriptCardRole> {
    project_cards(state)
        .into_iter()
        .map(|card| card.role)
        .collect()
}

fn linked_tool_state(
    id: &str,
    tool_name: &str,
    activity_label: &str,
    status: ActivityStatus,
    fields: Vec<(String, String)>,
    preview: &str,
) -> MissionControlState {
    let mut state = MissionControlState::default();
    let id = ActivityId::new(id);
    state.transcript.push_back(format!(
        "tool: {} {activity_label}",
        status_mark(transcript_status_from_activity(status))
    ));
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: tool_name.to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: None,
        kind: if tool_name == "subagents" {
            ActivityKind::SubagentBatch
        } else {
            ActivityKind::Tool
        },
        status,
        metadata: ActivityMetadata {
            label: activity_label.to_string(),
            detail: None,
            fields,
        },
    });
    state.apply_activity_event(ActivityEvent::Delta {
        id,
        preview: preview.to_string(),
    });
    state
}

fn read_card_state(
    id: &str,
    status: ActivityStatus,
    params: serde_json::Value,
    metadata: serde_json::Value,
    output: &str,
) -> MissionControlState {
    let mut state = MissionControlState::default();
    let id = ActivityId::new(id);
    state.transcript.push_back(format!(
        "tool: {} read",
        status_mark(transcript_status_from_activity(status))
    ));
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: "read".to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id,
        detail: crate::output::ToolActivityDetail {
            tool_name: "read".into(),
            label: "read".into(),
            params,
            metadata,
            status,
            output: output.into(),
            applied_diff: None,
        },
    });
    state
}

fn read_result(requested_path: &str, success: bool, error: Option<&str>) -> serde_json::Value {
    let mut result = serde_json::json!({
        "requested_path": requested_path,
        "success": success,
    });
    if let Some(error) = error {
        result["error"] = serde_json::Value::String(error.to_string());
    }
    result
}
fn bash_card_state(
    id: &str,
    tool_name: &str,
    status: ActivityStatus,
    params: serde_json::Value,
    metadata: serde_json::Value,
    output: &str,
) -> MissionControlState {
    let mut state = MissionControlState::default();
    let id = ActivityId::new(id);
    state.transcript.push_back(format!(
        "tool: {} {tool_name}",
        status_mark(transcript_status_from_activity(status))
    ));
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: tool_name.to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id,
        detail: crate::output::ToolActivityDetail {
            tool_name: tool_name.into(),
            label: tool_name.into(),
            params,
            metadata,
            status,
            output: output.into(),
            applied_diff: None,
        },
    });
    state
}
fn grep_card_state(
    id: &str,
    tool_name: &str,
    status: ActivityStatus,
    params: serde_json::Value,
    metadata: serde_json::Value,
    output: &str,
) -> MissionControlState {
    let mut state = MissionControlState::default();
    let id = ActivityId::new(id);
    state.transcript.push_back(format!(
        "tool: {} {tool_name}",
        status_mark(transcript_status_from_activity(status))
    ));
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: tool_name.to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id,
        detail: crate::output::ToolActivityDetail {
            tool_name: tool_name.into(),
            label: tool_name.into(),
            params,
            metadata,
            status,
            output: output.into(),
            applied_diff: None,
        },
    });
    state
}
fn ast_grep_card_state(
    id: &str,
    status: ActivityStatus,
    params: serde_json::Value,
    metadata: serde_json::Value,
    output: &str,
) -> MissionControlState {
    let mut state = MissionControlState::default();
    let id = ActivityId::new(id);
    state.transcript.push_back(format!(
        "tool: {} ast_grep",
        status_mark(transcript_status_from_activity(status))
    ));
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: "ast_grep".into(),
        },
    );
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id,
        detail: crate::output::ToolActivityDetail {
            tool_name: "ast_grep".into(),
            label: "ast_grep".into(),
            params,
            metadata,
            status,
            output: output.into(),
            applied_diff: None,
        },
    });
    state
}

#[test]
fn ast_grep_card_projects_params_counts_preview_and_truncation() {
    let state = ast_grep_card_state(
        "ast-grep-full",
        ActivityStatus::Success,
        serde_json::json!({
            "pattern":"$F($$$)", "path":"src", "language":"rust",
            "rewrite":"$F($$$)", "limit":7
        }),
        serde_json::json!({"matches_returned":1,"truncated":true,"stdout_truncated":true}),
        "one\ntwo\nthree\nfour\nfive",
    );
    let card = &project_cards(&state)[0];
    assert_eq!(card.role, TranscriptCardRole::AstGrep);
    assert_eq!(card.title, "✓ AST Grep · 1 match returned");
    assert_eq!(
        card.body,
        "\"$F($$$)\"\nin src\nlanguage rust\nrewrite \"$F($$$)\"\nlimit 7\none\ntwo\nthree\nfour\n… preview limited to 4 lines\n… output truncated"
    );

    for (count, title) in [
        (0, "✓ AST Grep · 0 matches"),
        (1, "✓ AST Grep · 1 match"),
        (2, "✓ AST Grep · 2 matches"),
    ] {
        let state = ast_grep_card_state(
            &format!("ast-grep-count-{count}"),
            ActivityStatus::Success,
            serde_json::json!({"pattern":"x"}),
            serde_json::json!({"matches_returned":count}),
            "",
        );
        assert_eq!(project_cards(&state)[0].title, title);
    }
    let missing = ast_grep_card_state(
        "ast-grep-missing-count",
        ActivityStatus::Success,
        serde_json::json!({"pattern":"x"}),
        serde_json::json!({}),
        "",
    );
    assert_eq!(project_cards(&missing)[0].title, "✓ AST Grep");

    let generic_truncation = ast_grep_card_state(
        "ast-grep-generic-truncation",
        ActivityStatus::Success,
        serde_json::json!({"pattern":"x"}),
        serde_json::json!({"matches_returned":2,"truncated":true}),
        "one\ntwo",
    );
    let card = &project_cards(&generic_truncation)[0];
    assert_eq!(card.title, "✓ AST Grep · 2 matches returned");
    assert!(card.body.ends_with("… search incomplete"));

    let output_only_truncation = ast_grep_card_state(
        "ast-grep-output-only-truncation",
        ActivityStatus::Success,
        serde_json::json!({"pattern":"x"}),
        serde_json::json!({"matches_returned":1,"stdout_truncated":true}),
        "one",
    );
    assert!(
        project_cards(&output_only_truncation)[0]
            .body
            .ends_with("… output truncated")
    );
}

#[test]
fn ast_grep_card_uses_path_and_language_metadata_and_preserves_failure_detail() {
    let state = ast_grep_card_state(
        "ast-grep-meta",
        ActivityStatus::Running,
        serde_json::json!({"pattern":"node"}),
        serde_json::json!({"path":"resolved/src","language":"typescript"}),
        "",
    );
    assert_eq!(
        project_cards(&state)[0].body,
        "\"node\"\nin resolved/src\nlanguage typescript"
    );

    let failed = ast_grep_card_state(
        "ast-grep-install",
        ActivityStatus::Failed,
        serde_json::json!({"pattern":"node","path":"src"}),
        serde_json::json!({}),
        "ast-grep binary not found; install ast-grep with cargo install ast-grep",
    );
    assert_eq!(
        project_cards(&failed)[0].body,
        "\"node\"\nin src\nast-grep binary not found; install ast-grep with cargo install ast-grep"
    );

    let cleanup = ast_grep_card_state(
        "ast-grep-cleanup",
        ActivityStatus::Failed,
        serde_json::json!({"pattern":"x"}),
        serde_json::json!({"cleanup_warning":"cleanup warning\nsecondary"}),
        "real error",
    );
    assert!(project_cards(&cleanup)[0].body.ends_with("cleanup warning"));
}

#[test]
fn ast_grep_card_timeout_cancellation_and_failure_status_are_exact() {
    let timeout = ast_grep_card_state(
        "ast-grep-timeout",
        ActivityStatus::Failed,
        serde_json::json!({"pattern":"x","path":"."}),
        serde_json::json!({"timed_out":true}),
        "partial",
    );
    assert_eq!(project_cards(&timeout)[0].title, "✗ AST Grep · timed out");
    assert!(
        project_cards(&timeout)[0]
            .body
            .ends_with("search timed out")
    );
    let canceled = ast_grep_card_state(
        "ast-grep-canceled",
        ActivityStatus::Canceled,
        serde_json::json!({"pattern":"x"}),
        serde_json::json!({}),
        "partial",
    );
    assert_eq!(
        project_cards(&canceled)[0].body,
        "\"x\"\nin .\nCanceled before completion"
    );
    let runtime_canceled = ast_grep_card_state(
        "ast-grep-runtime-canceled",
        ActivityStatus::Failed,
        serde_json::json!({"pattern":"x"}),
        serde_json::json!({}),
        "prompt canceled",
    );
    assert_eq!(
        project_cards(&runtime_canceled)[0].status,
        TranscriptCardStatus::Canceled
    );
    let failed = ast_grep_card_state(
        "ast-grep-negative-canceled",
        ActivityStatus::Failed,
        serde_json::json!({"pattern":"x"}),
        serde_json::json!({}),
        "real failure\nprompt canceled",
    );
    assert_eq!(
        project_cards(&failed)[0].status,
        TranscriptCardStatus::Failed
    );
    assert_eq!(project_cards(&failed)[0].body, "\"x\"\nin .\nreal failure");
}

#[test]
fn ast_grep_card_sanitizes_unicode_and_keeps_dedicated_copy_at_tiny_widths() {
    let secret = "ast-grep-secret";
    let long = "界".repeat(PREVIEW_LINE_MAX_DISPLAY_WIDTH);
    let state = ast_grep_card_state(
        "ast-grep-safe",
        ActivityStatus::Success,
        serde_json::json!({
            "pattern":format!("authorization: Bearer {secret}\u{1b}[31m\nforged"),
            "path":format!("src/authorization: Bearer {secret}\u{1b}]0;hidden\u{7}"), "language":long,
            "rewrite":format!("token={secret}"), "limit":4
        }),
        serde_json::json!({"matches_returned":1}),
        &format!("{long}\nauthorization: Bearer {secret}\u{1b}[2J"),
    );
    let card = &project_cards(&state)[0];
    assert!(!card.body.contains(secret));
    assert!(!card.body.contains('\u{1b}'));
    assert!(
        card.body
            .lines()
            .all(|line| UnicodeWidthStr::width(line) <= PREVIEW_LINE_MAX_DISPLAY_WIDTH)
    );
    let visual = state.transcript_visual_text();
    let tiny_state = ast_grep_card_state(
        "ast-grep-tiny",
        ActivityStatus::Success,
        serde_json::json!({"pattern":"x","path":"src","language":"rust","rewrite":"y","limit":4}),
        serde_json::json!({"matches_returned":1}),
        "safe output",
    );
    assert!(!visual.contains("🔧Tool:"));
    for width in [1, 2, 3, 12, CARD_LAYOUT_MIN_WIDTH, 80] {
        let lines = visual_lines(&tiny_state, width);
        assert!(lines.iter().all(
            |line| UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
        ));
        let copied = visual_text_for_width(&tiny_state, width);
        assert!(copied.contains("AST Grep"));
        assert!(!copied.contains(secret));
    }
    let empty = ast_grep_card_state(
        "ast-grep-empty",
        ActivityStatus::Running,
        serde_json::json!({}),
        serde_json::json!({}),
        "",
    );
    assert_eq!(project_cards(&empty)[0].body, "in .");
}

fn find_card_state(
    id: &str,
    tool_name: &str,
    status: ActivityStatus,
    params: serde_json::Value,
    metadata: serde_json::Value,
    output: &str,
) -> MissionControlState {
    let mut state = MissionControlState::default();
    let id = ActivityId::new(id);
    state.transcript.push_back(format!(
        "tool: {} {tool_name}",
        status_mark(transcript_status_from_activity(status))
    ));
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: tool_name.to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id,
        detail: crate::output::ToolActivityDetail {
            tool_name: tool_name.into(),
            label: tool_name.into(),
            params,
            metadata,
            status,
            output: output.into(),
            applied_diff: None,
        },
    });
    state
}

fn view_image_card_state(
    id: &str,
    status: ActivityStatus,
    params: serde_json::Value,
    metadata: serde_json::Value,
    output: &str,
) -> MissionControlState {
    let mut state = MissionControlState::default();
    let id = ActivityId::new(id);
    state.transcript.push_back(format!(
        "tool: {} view_image",
        status_mark(transcript_status_from_activity(status))
    ));
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: "view_image".to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id,
        detail: crate::output::ToolActivityDetail {
            tool_name: "view_image".into(),
            label: "view_image".into(),
            params,
            metadata,
            status,
            output: output.into(),
            applied_diff: None,
        },
    });
    state
}

#[test]
fn view_image_card_projects_running_and_success_contract() {
    let running = view_image_card_state(
        "view-image-running",
        ActivityStatus::Running,
        serde_json::json!({"path":"images/pending.png","prompt":"never display this prompt"}),
        serde_json::json!({}),
        "",
    );
    let card = &project_cards(&running)[0];
    assert_eq!(card.role, TranscriptCardRole::ViewImage);
    assert_eq!(card.title, "⟳ View Image");
    assert_eq!(card.metadata, vec!["images/pending.png"]);
    assert!(card.body.is_empty());
    assert!(card.media.is_none());
    assert!(!visual_text(&running).contains("never display this prompt"));

    let success = view_image_card_state(
        "view-image-success",
        ActivityStatus::Success,
        serde_json::json!({"path":"relative-request.png","prompt":"private prompt"}),
        serde_json::json!({
            "path":"/tmp/resolved.png",
            "provider":"openai",
            "model":"vision-model",
            "media_type":"image/png",
            "image_bytes":1234,
            "image_sha256":"0000000000000000000000000000000000000000000000000000000000000000",
            "prompt_chars":14,
            "truncated":true
        }),
        "line one\nline two\nline three\nline four\nline five\nline six",
    );
    let card = &project_cards(&success)[0];
    assert_eq!(card.title, "✓ View Image");
    assert_eq!(
        card.metadata,
        vec![
            "/tmp/resolved.png",
            "media image/png",
            "provider openai",
            "model vision-model",
            "1234 bytes",
            "prompt 14 chars",
            "response truncated",
        ]
    );
    assert_eq!(
        card.body,
        "line one\nline two\nline three\nline four\n… response preview limited to 4 lines"
    );
    let media = card.media.as_ref().expect("successful image attachment");
    assert_eq!(
        media.source_path,
        std::path::PathBuf::from("/tmp/resolved.png")
    );
    assert!(!visual_text(&success).contains("private prompt"));
}

#[test]
fn view_image_card_bounds_failures_and_sanitizes_untrusted_text() {
    let secret = "view-image-secret-value";
    for (status, title) in [
        (ActivityStatus::Failed, "✗ View Image"),
        (ActivityStatus::Canceled, "✗ View Image · canceled"),
    ] {
        let state = view_image_card_state(
            title,
            status,
            serde_json::json!({"path":format!("token={secret}\u{1b}[31m.png")}),
            serde_json::json!({"model":format!("authorization: Bearer {secret}")}),
            &format!("authorization: Bearer {secret}\u{1b}[2J\ninternal trace"),
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.title, title);
        assert_eq!(card.body, "authorization: <redacted> <redacted>");
        assert!(!card.body.contains('\n'));
        let visible = visual_text(&state);
        assert!(!visible.contains(secret));
        assert!(!visible.contains('\u{1b}'));
        assert!(card.media.is_none());
    }
}

#[test]
fn view_image_card_requires_source_digest_for_media() {
    let missing_digest = view_image_card_state(
        "view-image-missing-digest",
        ActivityStatus::Success,
        serde_json::json!({"path":"image.png"}),
        serde_json::json!({"path":"/tmp/image.png","image_bytes":123}),
        "safe response",
    );

    assert!(project_cards(&missing_digest)[0].media.is_none());

    let malformed_digest = format!("aé{}", "0".repeat(61));
    assert_eq!(malformed_digest.len(), 64);
    let malformed = view_image_card_state(
        "view-image-malformed-digest",
        ActivityStatus::Success,
        serde_json::json!({"path":"image.png"}),
        serde_json::json!({
            "path":"/tmp/image.png",
            "image_bytes":123,
            "image_sha256":malformed_digest
        }),
        "safe response",
    );
    assert!(project_cards(&malformed)[0].media.is_none());
}

#[test]
fn view_image_preview_rows_are_fixed_noncopyable_and_tiny_width_safe() {
    let state = view_image_card_state(
        "view-image-rows",
        ActivityStatus::Success,
        serde_json::json!({"path":"image.png"}),
        serde_json::json!({
            "path":"/tmp/image.png",
            "media_type":"image/png",
            "image_bytes":123,
            "image_sha256":"0000000000000000000000000000000000000000000000000000000000000000"
        }),
        "safe response",
    );
    for width in [1, 2, 3, 12, CARD_LAYOUT_MIN_WIDTH, 80] {
        let lines = visual_lines(&state, width);
        let media_rows = lines
            .iter()
            .filter(|line| line.media.is_some())
            .collect::<Vec<_>>();
        assert_eq!(media_rows.len(), crate::tui::image_preview::RESERVED_ROWS);
        assert!(media_rows.iter().all(|line| !line.copyable));
        assert!(lines.iter().all(|line| {
            UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
        }));
        let copied = visual_text_for_width(&state, width);
        assert!(copied.contains("/tmp/image.png"));
        assert!(copied.contains("safe response"));
    }
    assert!(
        visual_lines(&state, 80)
            .iter()
            .any(|line| line_text(&line.line).contains("Loading preview")),
        "pending preview should have a visible placeholder"
    );

    let request = state
        .prepare_preview_request_with_digest(
            ActivityId::new("view-image-rows"),
            std::path::PathBuf::from("/tmp/image.png"),
            123,
            crate::tui::image_preview::ImageDigest([0; 32]),
            80,
        )
        .unwrap();
    assert!(
        state.store_preview_result(crate::tui::image_preview::PreparedPreview {
            activity_id: request.activity_id,
            generation: request.generation,
            path: request.path,
            expected_bytes: request.expected_bytes,
            source_identity: None,
            width: request.width,
            result: Err(crate::tui::image_preview::PreviewError),
        })
    );
    assert!(
        visual_lines(&state, 80)
            .iter()
            .any(|line| line_text(&line.line).contains("Preview unavailable")),
        "failed preview should have a visible placeholder"
    );
}

#[test]
fn view_image_card_cache_refreshes_when_result_arrives() {
    let mut state = view_image_card_state(
        "view-image-refresh",
        ActivityStatus::Running,
        serde_json::json!({"path":"pending.png"}),
        serde_json::json!({}),
        "",
    );
    assert_eq!(project_cards(&state)[0].title, "⟳ View Image");
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id: ActivityId::new("view-image-refresh"),
        detail: crate::output::ToolActivityDetail {
            tool_name: "view_image".into(),
            label: "view_image".into(),
            params: serde_json::json!({"path":"pending.png"}),
            metadata: serde_json::json!({
                "path":"/tmp/ready.png",
                "image_bytes":123,
                "image_sha256":"0000000000000000000000000000000000000000000000000000000000000000"
            }),
            status: ActivityStatus::Success,
            output: "ready response".into(),
            applied_diff: None,
        },
    });
    let card = &project_cards(&state)[0];
    assert_eq!(card.title, "✓ View Image");
    assert_eq!(card.body, "ready response");
    assert_eq!(card.metadata[0], "/tmp/ready.png");
    assert!(card.media.is_some());
}

fn hash_edit_card_state(
    id: &str,
    status: ActivityStatus,
    input: &str,
    metadata: serde_json::Value,
    output: &str,
    applied_diff: Option<&str>,
) -> MissionControlState {
    let mut state = MissionControlState::default();
    let id = ActivityId::new(id);
    state.transcript.push_back(format!(
        "tool: {} hash_edit",
        status_mark(transcript_status_from_activity(status))
    ));
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: "hash_edit".to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id,
        detail: crate::output::ToolActivityDetail {
            tool_name: "hash_edit".into(),
            label: "hash_edit".into(),
            params: serde_json::json!({"input":input}),
            metadata,
            status,
            output: output.into(),
            applied_diff: applied_diff.map(Into::into),
        },
    });
    state
}

#[test]
fn hash_edit_card_projects_running_operations_without_patch_payload() {
    let input = "[a.rs#A1B2]\nSWAP 1.=1:\n+secret payload:\n[b.rs#B2C3]\nMV moved.rs\n[c.rs#C3D4]\nREM\n[d.rs#D4E5]\nINS.TAIL:\n+x\n[e.rs#E5F6]\nDEL 1";
    let state = hash_edit_card_state(
        "hash-edit-running",
        ActivityStatus::Running,
        input,
        serde_json::json!({}),
        "",
        None,
    );

    let card = &project_cards(&state)[0];
    assert_eq!(card.role, TranscriptCardRole::HashEdit);
    assert_eq!(card.title, "⟳ Hash Edit");
    assert_eq!(
        card.body,
        "Update a.rs\nMove b.rs → moved.rs\nDelete c.rs\nUpdate d.rs\n… 1 more files"
    );
    for hidden in ["A1B2", "SWAP", "secret payload", "input_bytes", "🔧Tool:"] {
        assert!(!state.transcript_visual_text().contains(hidden));
    }
}

#[test]
fn hash_edit_card_projects_success_titles_rows_and_diff_preview() {
    let update = hash_edit_card_state(
        "hash-edit-update",
        ActivityStatus::Success,
        "patch payload",
        serde_json::json!({
            "outcome":"success", "added":3, "removed":3, "diff_truncated":false,
            "files":[{"path":"src/a.rs","destination":null,"operation":"update","status":"committed"}]
        }),
        "applied",
        Some(
            "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,3 @@\n-old1\n+new1\n-old2\n+new2\n-old3\n+new3",
        ),
    );
    let card = &project_cards(&update)[0];
    assert_eq!(card.title, "✓ Hash Edit · +3 −3");
    assert_eq!(
        card.body,
        "Updated src/a.rs\n-old1\n+new1\n-old2\n+new2\n… diff preview limited to 4 changed lines"
    );
    assert!(!card.body.contains("+++"));
    assert!(!card.body.contains("@@"));

    let prefix_payload = hash_edit_card_state(
        "hash-edit-prefix-payload",
        ActivityStatus::Success,
        "raw patch",
        serde_json::json!({
            "outcome":"success", "added":1, "removed":1, "diff_truncated":false,
            "files":[{"path":"src/a.rs","operation":"update","status":"committed"}]
        }),
        "applied",
        Some(
            "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,1 +1,1 @@\n--- value\n+++ value",
        ),
    );
    let prefix_card = &project_cards(&prefix_payload)[0];
    assert!(
        prefix_card.body.contains("--- value"),
        "{}",
        prefix_card.body
    );
    assert!(
        prefix_card.body.contains("+++ value"),
        "{}",
        prefix_card.body
    );

    for (id, metadata, expected_title, expected_body) in [
        (
            "move",
            serde_json::json!({"outcome":"success","added":0,"removed":0,"files":[{"path":"a.rs","destination":"b.rs","operation":"move","status":"committed"}]}),
            "✓ Hash Edit · moved",
            "Moved a.rs → b.rs",
        ),
        (
            "move-edit",
            serde_json::json!({"outcome":"success","added":2,"removed":1,"files":[{"path":"a.rs","destination":"b.rs","operation":"move","status":"committed"}]}),
            "✓ Hash Edit · moved · +2 −1",
            "Moved a.rs → b.rs",
        ),
        (
            "delete",
            serde_json::json!({"outcome":"success","added":0,"removed":3,"files":[{"path":"old.rs","destination":null,"operation":"delete","status":"committed"}]}),
            "✓ Hash Edit · deleted · −3",
            "Deleted old.rs",
        ),
        (
            "noop",
            serde_json::json!({"outcome":"success","added":0,"removed":0,"files":[{"path":"same.rs","destination":null,"operation":"noop","status":"committed"}]}),
            "✓ Hash Edit · no changes",
            "Unchanged same.rs",
        ),
    ] {
        let state = hash_edit_card_state(
            id,
            ActivityStatus::Success,
            "raw patch",
            metadata,
            "applied",
            Some("--- a/old.rs\n+++ /dev/null\n-secret deleted content"),
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.title, expected_title);
        assert!(card.body.starts_with(expected_body), "{}", card.body);
        if id == "delete" {
            assert!(!card.body.contains("secret deleted content"));
        }
    }

    let multi_noop = hash_edit_card_state(
        "hash-edit-multi-noop",
        ActivityStatus::Success,
        "raw patch",
        serde_json::json!({
            "outcome":"success","added":0,"removed":0,
            "files":[
                {"path":"a","operation":"noop","status":"committed"},
                {"path":"b","operation":"noop","status":"committed"}
            ]
        }),
        "applied",
        None,
    );
    assert_eq!(
        project_cards(&multi_noop)[0].title,
        "✓ Hash Edit · 2 files · no changes"
    );

    let mixed_delete = hash_edit_card_state(
        "hash-edit-mixed-delete",
        ActivityStatus::Success,
        "raw patch",
        serde_json::json!({
            "outcome":"success","added":1,"removed":2,
            "files":[
                {"path":"a","operation":"update","status":"committed"},
                {"path":"b","operation":"delete","status":"committed"}
            ]
        }),
        "applied",
        Some(
            "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,1 +1,1 @@\n-old\n+new\n-secret deleted content",
        ),
    );
    let mixed_card = &project_cards(&mixed_delete)[0];
    assert!(!mixed_card.body.contains("secret deleted content"));
    assert!(!mixed_card.body.contains("+new"));
}

#[test]
fn hash_edit_card_projects_stale_partial_canceled_and_generic_failures() {
    let stale = hash_edit_card_state(
        "hash-edit-stale",
        ActivityStatus::Failed,
        "[src/a.rs#A1B2]\nDEL 1",
        serde_json::json!({
            "outcome":"stale_tag","error_kind":"stale_tag","path":"src/a.rs",
            "expected_tag":"A1B2","current_tag":"C3D4","sections":1,"committed":0
        }),
        "raw recovery context that must not render",
        None,
    );
    let card = &project_cards(&stale)[0];
    assert_eq!(card.title, "✗ Hash Edit · stale tag");
    assert_eq!(
        card.body,
        "src/a.rs\nExpected #A1B2 · current #C3D4\nRe-read file, then retry."
    );

    let partial = hash_edit_card_state(
        "hash-edit-partial",
        ActivityStatus::Failed,
        "raw patch",
        serde_json::json!({
            "outcome":"partial","error_kind":"write","sections":3,"committed":1,
            "files":[
                {"path":"a.rs","operation":"update","status":"committed"},
                {"path":"b.rs","operation":"update","status":"failed","error":"permission denied\ntrace"},
                {"path":"c.rs","operation":"update","status":"not_written"}
            ]
        }),
        "failure detail",
        None,
    );
    let card = &project_cards(&partial)[0];
    assert_eq!(card.title, "✗ Hash Edit · partial 1/3");
    assert_eq!(
        card.body,
        "✓ Updated a.rs\n✗ b.rs · permission denied\n○ c.rs · not written\nChanges to 1 file remain on disk."
    );

    let partial_canceled = hash_edit_card_state(
        "hash-edit-partial-canceled",
        ActivityStatus::Failed,
        "raw patch",
        serde_json::json!({
            "outcome":"partial","error_kind":"canceled","sections":2,"committed":1,"changed":1,
            "files":[
                {"path":"a.rs","operation":"update","status":"committed"},
                {"path":"b.rs","operation":"update","status":"canceled"}
            ]
        }),
        "prompt canceled",
        None,
    );
    let card = &project_cards(&partial_canceled)[0];
    assert_eq!(card.title, "✗ Hash Edit · partial 1/2");
    assert_eq!(
        card.body,
        "✓ Updated a.rs\n○ b.rs · not written\nChanges to 1 file remain on disk."
    );

    let canceled = hash_edit_card_state(
        "hash-edit-canceled",
        ActivityStatus::Failed,
        "raw patch",
        serde_json::json!({"outcome":"canceled","error_kind":"canceled","sections":0,"committed":0,"changed":0}),
        "prompt canceled",
        None,
    );
    let card = &project_cards(&canceled)[0];
    assert_eq!(card.status, TranscriptCardStatus::Canceled);
    assert_eq!(card.title, "✗ Hash Edit · canceled");
    assert_eq!(card.body, "Canceled before completion");

    let secret = "generic-failure-secret";
    let failed = hash_edit_card_state(
        "hash-edit-failed",
        ActivityStatus::Failed,
        "[known.rs#A1B2]\nDEL 1",
        serde_json::json!({"path":"known.rs"}),
        &format!("authorization: Bearer {secret}\ntrace"),
        None,
    );
    let card = &project_cards(&failed)[0];
    assert_eq!(card.title, "✗ Hash Edit");
    assert_eq!(card.body, "known.rs\nauthorization: <redacted> <redacted>");
    assert!(!card.body.contains(secret));
}

#[test]
fn hash_edit_card_sanitizes_and_preserves_copy_at_tiny_widths() {
    let path_secret = "path-secret-value";
    let diff_secret = "diff-secret-value";
    let state = hash_edit_card_state(
        "hash-edit-safe",
        ActivityStatus::Success,
        "[raw-secret.rs#A1B2]\nSWAP 1.=1:\n+raw payload",
        serde_json::json!({
            "outcome":"success","added":1,"removed":1,"diff_truncated":true,
            "files":[{"path":format!("src/token={path_secret}\u{1b}[31m.rs"),"operation":"update","status":"committed"}]
        }),
        "applied",
        Some(&format!(
            "--- a/x\n+++ b/x\n-old authorization: Bearer {diff_secret}\n+new\u{1b}[2J"
        )),
    );
    let card = &project_cards(&state)[0];
    assert!(card.body.contains("<redacted>"), "{}", card.body);
    assert!(!card.body.contains(path_secret));
    assert!(!card.body.contains(diff_secret));
    assert!(!card.body.contains("raw payload"));
    assert!(!card.body.contains('\u{1b}'));
    assert!(
        card.body
            .ends_with("… diff preview limited to 4 changed lines")
    );

    for width in [1, 2, 3, 12, CARD_LAYOUT_MIN_WIDTH, 80] {
        let lines = visual_lines(&state, width);
        assert!(!lines.is_empty());
        assert!(lines.iter().all(|line| {
            UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
        }));
        let copied = visual_text_for_width(&state, width);
        assert!(copied.contains("Hash Edit"), "width {width}: {copied:?}");
        assert!(copied.contains("Updated src/token=<redacted>"));
        assert!(!copied.contains(path_secret));
        assert!(!copied.contains(diff_secret));
        assert!(!copied.contains("raw payload"));
        assert!(!copied.contains("🔧Tool:"));
    }
}

#[test]
fn find_card_projects_lifecycle_counts_kinds_and_alias() {
    let running = find_card_state(
        "find-running",
        "fffind",
        ActivityStatus::Running,
        serde_json::json!({"query":"card"}),
        serde_json::json!({}),
        "",
    );
    let card = &project_cards(&running)[0];
    assert_eq!(card.role, TranscriptCardRole::Find);
    assert_eq!(card.title, "⟳ Find");
    assert_eq!(card.body, "\"card\"\nfiles in .");

    let one = find_card_state(
        "find-one",
        "find",
        ActivityStatus::Success,
        serde_json::json!({"query":"  card  ","path":"src","kind":"mixed"}),
        serde_json::json!({"query":"card","matches_returned":1,"total_matched":1,"truncated":false,"index_ready":true}),
        "src/tui/transcript_cards/",
    );
    let card = &project_cards(&one)[0];
    assert_eq!(card.title, "✓ Find · 1 path");
    assert_eq!(
        card.body,
        "\"card\"\nfiles and directories in src\nsrc/tui/transcript_cards/"
    );

    let zero = find_card_state(
        "find-zero",
        "find",
        ActivityStatus::Success,
        serde_json::json!({"query":"missing"}),
        serde_json::json!({"matches_returned":0,"total_matched":0,"truncated":false,"index_ready":true}),
        "",
    );
    assert_eq!(project_cards(&zero)[0].title, "✓ Find · 0 paths");

    let secret = ["find", "failure", "secret"].join("-");
    let failed = find_card_state(
        "find-failed",
        "find",
        ActivityStatus::Failed,
        serde_json::json!({"query":"card"}),
        serde_json::json!({}),
        &format!("authorization: Bearer {secret}\u{1b}[2J\ntrace omitted"),
    );
    let card = &project_cards(&failed)[0];
    assert_eq!(card.title, "✗ Find");
    assert!(card.body.contains("<redacted>"), "{}", card.body);
    assert!(!card.body.contains(&secret));
    assert!(!card.body.contains("trace omitted"));
    assert!(!card.body.contains('\u{1b}'));

    let canceled = find_card_state(
        "find-canceled",
        "find",
        ActivityStatus::Canceled,
        serde_json::json!({"query":"card","kind":"directories"}),
        serde_json::json!({}),
        "partial output",
    );
    let card = &project_cards(&canceled)[0];
    assert_eq!(card.title, "✗ Find · canceled");
    assert_eq!(card.body, "\"card\"\ndirectories in .\ncanceled");
}

#[test]
fn find_card_projects_bounded_preview_and_pagination() {
    let state = find_card_state(
        "find-page",
        "find",
        ActivityStatus::Success,
        serde_json::json!({"query":"card", "path":"src", "kind":"directories", "offset":2, "limit":5}),
        serde_json::json!({"matches_returned":5,"total_matched":8,"truncated":true,"index_ready":false}),
        "src/a/\nsrc/b/\nsrc/c/\nsrc/d/\nsrc/e/",
    );
    let card = &project_cards(&state)[0];
    assert_eq!(card.title, "✓ Find · 5 paths returned");
    assert_eq!(
        card.body,
        "\"card\"\ndirectories in src\noffset 2 · limit 5\nsrc/a/\nsrc/b/\nsrc/c/\nsrc/d/\n… preview limited to 4 paths\n… showing 3–7 of 8 paths\n… index not ready; results may be incomplete"
    );
    assert!(!card.body.contains("src/e/"));

    let unknown_total = find_card_state(
        "find-truncated",
        "find",
        ActivityStatus::Success,
        serde_json::json!({"query":"card"}),
        serde_json::json!({"matches_returned":1,"truncated":true}),
        "src/card.rs",
    );
    assert!(
        project_cards(&unknown_total)[0]
            .body
            .ends_with("… more paths may exist")
    );

    let beyond_end = find_card_state(
        "find-beyond-end",
        "find",
        ActivityStatus::Success,
        serde_json::json!({"query":"card","offset":usize::MAX,"limit":2}),
        serde_json::json!({"matches_returned":0,"total_matched":3,"truncated":false}),
        "",
    );
    assert!(
        project_cards(&beyond_end)[0]
            .body
            .ends_with("… showing 0 of 3 paths")
    );
}

#[test]
fn find_card_sanitizes_and_preserves_copy_at_tiny_widths() {
    let query_secret = ["find", "query", "secret"].join("-");
    let output_secret = ["find", "output", "secret"].join("-");
    let query = format!("quote\\\" slash\\\\ token={query_secret}\u{1b}[31m\nforged");
    let output = format!("  dir/\tname/ authorization: Bearer {output_secret}\u{1b}[2J");
    let state = find_card_state(
        "find-safe",
        "find",
        ActivityStatus::Success,
        serde_json::json!({
            "query":query,
            "path":"  root\tname\u{1b}]0;hidden\u{7}  ",
            "kind":"mixed"
        }),
        serde_json::json!({"matches_returned":1,"total_matched":1,"truncated":false,"index_ready":true}),
        &output,
    );
    let card = &project_cards(&state)[0];
    assert_eq!(card.title, "✓ Find · 1 path");
    let expected_query =
        serde_json::to_string(&crate::tui::transcript::sanitize_preview(&query)).unwrap();
    assert!(card.body.starts_with(&expected_query), "{}", card.body);
    assert!(card.body.contains("files and directories in   root\\tname"));
    assert!(card.body.contains("  dir/\\tname/"));
    assert!(card.body.contains("<redacted>"));
    assert!(!card.body.contains(&query_secret));
    assert!(!card.body.contains(&output_secret));
    assert!(!card.body.contains("hidden"));
    assert!(!card.body.contains('\u{1b}'));
    let visual = state.transcript_visual_text();
    for envelope in ["🔧Tool:", "STATUS:", "QUERY:", "PATH:", "OUTPUT:"] {
        assert!(!visual.contains(envelope), "{visual}");
    }
    for width in [1, 2, 3, 12, CARD_LAYOUT_MIN_WIDTH, 80] {
        let lines = visual_lines(&state, width);
        assert!(!lines.is_empty());
        assert!(lines.iter().all(|line| {
            UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
        }));
        let copied = visual_text_for_width(&state, width);
        assert!(copied.contains("Find"), "width {width}: {copied:?}");
        assert!(copied.contains("files and directories"));
        assert!(!copied.contains(&query_secret));
        assert!(!copied.contains(&output_secret));
        assert!(!copied.contains("hidden"));
    }
}

#[test]
fn noncanonical_ast_grep_name_keeps_generic_card() {
    let state = linked_tool_state(
        "ast-grep-generic",
        "ast-grep",
        "ast-grep",
        ActivityStatus::Success,
        Vec::new(),
        "src/lib.rs:1:match",
    );
    let card = &project_cards(&state)[0];
    assert_eq!(card.role, TranscriptCardRole::Tool);
    assert!(state.transcript_visual_text().contains("🔧Tool: ast-grep"));
}
fn search_card_state(
    id: &str,
    tool_name: &str,
    status: ActivityStatus,
    params: serde_json::Value,
    metadata: serde_json::Value,
    output: &str,
) -> MissionControlState {
    grep_card_state(id, tool_name, status, params, metadata, output)
}

#[test]
fn canonical_search_cards_route_and_render_runtime_metadata() {
    let code = search_card_state(
        "code-search",
        "code_search",
        ActivityStatus::Success,
        serde_json::json!({"query":"reqwest timeout"}),
        serde_json::json!({"results":1}),
        "one result\ntwo result",
    );
    let card = &project_cards(&code)[0];
    assert_eq!(card.role, TranscriptCardRole::CodeSearch);
    assert_eq!(card.title, "✓ Code Search · 1 result");
    assert_eq!(card.body, "\"reqwest timeout\"\none result\ntwo result");
    assert!(card.metadata.is_empty());

    let web = search_card_state(
        "web-search",
        "web_search",
        ActivityStatus::Success,
        serde_json::json!({"queries":["rust", "cargo"]}),
        serde_json::json!({"total_results":2,"truncated":true}),
        "title one\ntitle two\ntitle three\ntitle four\ntitle five",
    );
    let card = &project_cards(&web)[0];
    assert_eq!(card.role, TranscriptCardRole::WebSearch);
    assert_eq!(card.title, "✓ Web Search · 2 results returned");
    assert!(card.body.starts_with("\"rust\"\n\"cargo\"\n"));
    assert!(card.body.contains("… preview limited to 4 lines"));
    assert!(card.body.ends_with("… search incomplete"));
    assert!(card.metadata.is_empty());
}

#[test]
fn search_cards_preserve_partial_success_and_failure_variants() {
    let partial = search_card_state(
        "web-partial",
        "web_search",
        ActivityStatus::Success,
        serde_json::json!({"queries":["ok", "failed"]}),
        serde_json::json!({"total_results":1,"rate_limited":true}),
        "# ok\nEXA search failed: rate limited",
    );
    assert_eq!(project_cards(&partial)[0].title, "✓ Web Search · 1 result");
    assert!(
        project_cards(&partial)[0]
            .body
            .ends_with("… some queries rate limited")
    );

    for (metadata, title) in [
        (
            serde_json::json!({"timed_out":true}),
            "✗ Code Search · timed out",
        ),
        (
            serde_json::json!({"rate_limited":true}),
            "✗ Code Search · rate limited",
        ),
        (
            serde_json::json!({"timed_out":true,"rate_limited":true}),
            "✗ Code Search · timed out",
        ),
    ] {
        let state = search_card_state(
            "code-failure",
            "code_search",
            ActivityStatus::Failed,
            serde_json::json!({"query":"secret"}),
            metadata,
            "authorization: Bearer hidden",
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.title, title);
        assert!(!card.body.contains("hidden"));
    }
    for (tool, params, role, title, query_row) in [
        (
            "code_search",
            serde_json::json!({"query":"cancellation query"}),
            TranscriptCardRole::CodeSearch,
            "✗ Code Search · canceled",
            "\"cancellation query\"\ncanceled",
        ),
        (
            "web_search",
            serde_json::json!({"queries":["rust cancellation", "second query"]}),
            TranscriptCardRole::WebSearch,
            "✗ Web Search · canceled",
            "\"rust cancellation\"\n\"second query\"\ncanceled",
        ),
    ] {
        let state = search_card_state(
            &format!("{tool}-canceled"),
            tool,
            ActivityStatus::Canceled,
            params,
            serde_json::json!({}),
            "partial output",
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.role, role);
        assert_eq!(card.status, TranscriptCardStatus::Canceled);
        assert_eq!(card.title, title);
        assert_eq!(card.body, query_row);
    }

    let canceled = search_card_state(
        "code-canceled",
        "code_search",
        ActivityStatus::Failed,
        serde_json::json!({"query":"x"}),
        serde_json::json!({}),
        "prompt canceled",
    );
    assert_eq!(
        project_cards(&canceled)[0].title,
        "✗ Code Search · canceled"
    );
    let not_canceled = search_card_state(
        "code-not-canceled",
        "code_search",
        ActivityStatus::Failed,
        serde_json::json!({"query":"x"}),
        serde_json::json!({}),
        "failure\nprompt canceled",
    );
    assert_eq!(
        project_cards(&not_canceled)[0].status,
        TranscriptCardStatus::Failed
    );
}

#[test]
fn search_cards_bound_rows_sanitize_both_roles_and_preserve_partial_markers() {
    let secret = "search-card-secret";
    let long = "界".repeat(PREVIEW_LINE_MAX_DISPLAY_WIDTH);
    for (tool, role, params) in [
        (
            "code_search",
            TranscriptCardRole::CodeSearch,
            serde_json::json!({"query":format!("authorization: Bearer {secret} {long}")}),
        ),
        (
            "web_search",
            TranscriptCardRole::WebSearch,
            serde_json::json!({"queries":[format!("token={secret} {long}"), "second"]}),
        ),
    ] {
        let state = search_card_state(
            tool,
            tool,
            ActivityStatus::Success,
            params,
            serde_json::json!({"results":1,"total_results":1,"timed_out":true,"rate_limited":true}),
            &format!("authorization: Bearer {secret}\u{1b}[31m\n{}", long),
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.role, role);
        assert!(!card.body.contains(secret));
        assert!(!card.body.contains('\u{1b}'));
        assert!(
            card.body
                .lines()
                .all(|line| UnicodeWidthStr::width(line) <= PREVIEW_LINE_MAX_DISPLAY_WIDTH)
        );
        if role == TranscriptCardRole::WebSearch {
            assert!(card.body.ends_with("… some queries timed out"));
        } else {
            assert!(!card.body.contains("some queries timed out"));
        }
        let tiny_params = if role == TranscriptCardRole::WebSearch {
            serde_json::json!({"queries":["safe query"]})
        } else {
            serde_json::json!({"query":"safe query"})
        };
        let tiny = search_card_state(
            &format!("{tool}-tiny"),
            tool,
            ActivityStatus::Success,
            tiny_params,
            serde_json::json!({"results":1,"total_results":1}),
            "safe output",
        );
        for width in [1, 2, 3, 12, CARD_LAYOUT_MIN_WIDTH, 80] {
            let lines = visual_lines(&tiny, width);
            assert!(!lines.is_empty());
            assert!(lines.iter().all(|line| {
                UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
            }));
            let copied = visual_text_for_width(&tiny, width);
            assert!(copied.contains(if role == TranscriptCardRole::WebSearch {
                "Web Search"
            } else {
                "Code Search"
            }));
            assert!(copied.contains("safe query"));
            assert!(copied.contains("safe output"));
            assert!(!copied.contains(secret));
            assert!(!copied.contains("🔧Tool:"));
        }
    }

    let failed = search_card_state(
        "search-error",
        "code_search",
        ActivityStatus::Failed,
        serde_json::json!({"query":"x"}),
        serde_json::json!({}),
        &format!("authorization: Bearer {secret}\u{1b}[2J {}", long),
    );
    let body = &project_cards(&failed)[0].body;
    assert!(!body.contains(secret));
    assert!(!body.contains('\u{1b}'));
    assert!(
        body.lines()
            .all(|line| UnicodeWidthStr::width(line) <= PREVIEW_LINE_MAX_DISPLAY_WIDTH)
    );
}

#[test]
fn search_card_cache_refreshes_running_to_result() {
    let mut state = search_card_state(
        "search-refresh",
        "web_search",
        ActivityStatus::Running,
        serde_json::json!({"queries":["rust"]}),
        serde_json::json!({}),
        "",
    );
    assert_eq!(project_cards(&state)[0].title, "⟳ Web Search");
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id: ActivityId::new("search-refresh"),
        detail: crate::output::ToolActivityDetail {
            tool_name: "web_search".into(),
            label: "web_search".into(),
            params: serde_json::json!({"queries":["rust"]}),
            metadata: serde_json::json!({"total_results":1}),
            status: ActivityStatus::Success,
            output: "result".into(),
            applied_diff: None,
        },
    });
    assert_eq!(project_cards(&state)[0].title, "✓ Web Search · 1 result");
    assert_eq!(project_cards(&state)[0].body, "\"rust\"\nresult");
}
#[test]
fn search_cards_keep_running_and_missing_count_compact() {
    let running = search_card_state(
        "web-running",
        "web_search",
        ActivityStatus::Running,
        serde_json::json!({"queries":["界"]}),
        serde_json::json!({}),
        "",
    );
    let card = &project_cards(&running)[0];
    assert_eq!(card.title, "⟳ Web Search");
    assert_eq!(card.body, "\"界\"");
    let missing = search_card_state(
        "code-missing-count",
        "code_search",
        ActivityStatus::Success,
        serde_json::json!({"query":"x"}),
        serde_json::json!({}),
        "safe",
    );
    assert_eq!(project_cards(&missing)[0].title, "✓ Code Search");
    assert!(project_cards(&missing)[0].metadata.is_empty());
}

#[test]
fn noncanonical_search_names_remain_generic() {
    for name in ["web-search", "code-search"] {
        let state = linked_tool_state(
            name,
            name,
            name,
            ActivityStatus::Running,
            Vec::new(),
            "pending",
        );
        assert_eq!(project_cards(&state)[0].role, TranscriptCardRole::Tool);
    }
}

#[test]
fn grep_card_projects_running_success_zero_and_alias() {
    let running = grep_card_state(
        "grep-running",
        "ffgrep",
        ActivityStatus::Running,
        serde_json::json!({"pattern":"ToolActivityDetail","path":"src/"}),
        serde_json::json!({}),
        "",
    );
    let card = &project_cards(&running)[0];
    assert_eq!(card.role, TranscriptCardRole::Grep);
    assert_eq!(card.title, "⟳ Grep");
    assert_eq!(card.body, "\"ToolActivityDetail\"\nin src/");

    let success = grep_card_state(
        "grep-success",
        "grep",
        ActivityStatus::Success,
        serde_json::json!({"pattern":"ToolActivityDetail","path":"src/"}),
        serde_json::json!({"matches_returned":2,"truncated":false}),
        "src/a.rs:1:ToolActivityDetail\nsrc/b.rs:2:ToolActivityDetail",
    );
    let card = &project_cards(&success)[0];
    assert_eq!(card.title, "✓ Grep · 2 matches");
    assert_eq!(
        card.body,
        "\"ToolActivityDetail\"\nin src/\nsrc/a.rs:1:ToolActivityDetail\nsrc/b.rs:2:ToolActivityDetail"
    );
    let visual = success.transcript_visual_text();
    assert!(!visual.contains("🔧Tool:"), "{visual}");
    assert!(!visual.contains("STATUS:"), "{visual}");
    assert!(!visual.contains("PATTERN:"), "{visual}");
    assert!(!visual.contains("OUTPUT:"), "{visual}");

    let zero = grep_card_state(
        "grep-zero",
        "grep",
        ActivityStatus::Success,
        serde_json::json!({"pattern":"missing"}),
        serde_json::json!({"matches_returned":0,"truncated":false}),
        "",
    );
    let card = &project_cards(&zero)[0];
    assert_eq!(card.title, "✓ Grep · 0 matches");
    assert_eq!(card.body, "\"missing\"\nin .");
}

#[test]
fn grep_card_projects_failures_timeout_and_truncation_precisely() {
    let failed = grep_card_state(
        "grep-failed",
        "grep",
        ActivityStatus::Failed,
        serde_json::json!({"pattern":"[","path":"src"}),
        serde_json::json!({}),
        "regex parse error: unclosed character class\nbacktrace omitted",
    );
    let card = &project_cards(&failed)[0];
    assert_eq!(card.title, "✗ Grep");
    assert_eq!(
        card.body,
        "\"[\"\nin src\nregex parse error: unclosed character class"
    );

    let timeout = grep_card_state(
        "grep-timeout",
        "grep",
        ActivityStatus::Failed,
        serde_json::json!({"pattern":"needle","path":"."}),
        serde_json::json!({"timed_out":true}),
        "partial output",
    );
    let card = &project_cards(&timeout)[0];
    assert_eq!(card.title, "✗ Grep · timed out");
    assert_eq!(card.body, "\"needle\"\nin .\nsearch timed out");

    let canceled = grep_card_state(
        "grep-canceled",
        "grep",
        ActivityStatus::Canceled,
        serde_json::json!({"pattern":"needle","path":"src"}),
        serde_json::json!({}),
        "partial output",
    );
    let card = &project_cards(&canceled)[0];
    assert_eq!(card.title, "✗ Grep · canceled");
    assert_eq!(card.body, "\"needle\"\nin src\ncanceled");

    for (reason, message) in [
        ("matches", "… more matches may exist"),
        ("bytes", "… search incomplete: file size limit"),
    ] {
        let truncated = grep_card_state(
            "grep-truncated",
            "grep",
            ActivityStatus::Success,
            serde_json::json!({"pattern":"needle","path":"src"}),
            serde_json::json!({"matches_returned":4,"truncated":true,"limit_reason":reason}),
            "a:1:needle\nb:1:needle\nc:1:needle\nd:1:needle\ne:1:needle",
        );
        let card = &project_cards(&truncated)[0];
        assert_eq!(card.title, "✓ Grep · 4 matches returned");
        assert!(
            card.body.contains("… preview limited to 4 lines"),
            "{}",
            card.body
        );
        assert!(card.body.ends_with(message), "{}", card.body);
        assert!(!card.body.contains("e:1:needle"), "{}", card.body);
    }
}

#[test]
fn grep_card_quotes_pattern_and_reports_independent_truncation_limits() {
    let quoted = grep_card_state(
        "grep-quoted",
        "grep",
        ActivityStatus::Running,
        serde_json::json!({"pattern":"quote\" and slash\\","path":"."}),
        serde_json::json!({}),
        "",
    );
    let card = &project_cards(&quoted)[0];
    assert_eq!(card.body, "\"quote\\\" and slash\\\\\"\nin .");

    let truncated = grep_card_state(
        "grep-multiple-limits",
        "grep",
        ActivityStatus::Success,
        serde_json::json!({"pattern":"needle","path":"src"}),
        serde_json::json!({
            "matches_returned":4,
            "truncated":true,
            "match_limit_reached":true,
            "byte_limit_reached":true,
            "limit_reason":"multiple"
        }),
        "a:1:needle",
    );
    let card = &project_cards(&truncated)[0];
    assert_eq!(card.title, "✓ Grep · 4 matches returned");
    assert!(
        card.body
            .ends_with("… more matches may exist\n… search incomplete: file size limit")
    );
}

#[test]
fn grep_card_sanitizes_pattern_scope_preview_and_handles_tiny_widths() {
    let secret = ["pattern", "secret"].join("-");
    let bearer = ["output", "secret"].join("-");
    let pattern = format!("{}{}\x1b[31m\nforged", "token=", secret);
    let output = format!("src/a.rs:1:authorization: {}{}\x1b[2J", "Bearer ", bearer);
    let state = grep_card_state(
        "grep-safe",
        "grep",
        ActivityStatus::Success,
        serde_json::json!({
            "pattern":pattern,
            "path":"src\tsecret\u{1b}]0;hidden\u{7}"
        }),
        serde_json::json!({"matches_returned":1,"truncated":false}),
        &output,
    );
    let card = &project_cards(&state)[0];
    assert_eq!(card.title, "✓ Grep · 1 match");
    assert!(card.body.contains("<redacted>"), "{}", card.body);
    assert!(card.body.contains("in src\\tsecret"), "{}", card.body);
    assert!(!card.body.contains(&secret), "{}", card.body);
    assert!(!card.body.contains(&bearer), "{}", card.body);
    assert!(!card.body.contains("hidden"), "{}", card.body);
    assert!(!card.body.contains('\u{1b}'), "{}", card.body);
    for width in [1, 2, 3, 12, CARD_LAYOUT_MIN_WIDTH, 80] {
        let lines = visual_lines(&state, width);
        assert!(!lines.is_empty());
        assert!(lines.iter().all(|line| {
            UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
        }));
        let copied = visual_text_for_width(&state, width);
        assert!(copied.contains("Grep"), "width {width}: {copied:?}");
        assert!(!copied.contains("hidden"), "width {width}: {copied:?}");
    }
}

#[test]
fn read_card_projects_single_running_success_failure_and_selectors() {
    let running = read_card_state(
        "read-running",
        ActivityStatus::Running,
        serde_json::json!({"path":"src/lib.rs:raw:2-3"}),
        serde_json::json!({}),
        "",
    );
    let running = &project_cards(&running)[0];
    assert_eq!(running.role, TranscriptCardRole::Read);
    assert_eq!(running.title, "⟳ Read");
    assert_eq!(running.body, "src/lib.rs:raw:2-3");

    let success = read_card_state(
        "read-success",
        ActivityStatus::Success,
        serde_json::json!({"path":"skill://rust-dev:3+"}),
        serde_json::json!({"hashline_seen_lines":[3,4]}),
        "secret file content",
    );
    let success = &project_cards(&success)[0];
    assert_eq!(success.title, "✓ Read");
    assert_eq!(success.body, "skill://rust-dev:3+\n2 lines");
    assert!(!success.body.contains("secret file content"));

    let failed = read_card_state(
        "read-failed",
        ActivityStatus::Failed,
        serde_json::json!({"path":"docs/missing.md"}),
        serde_json::json!({}),
        "No such file or directory\nbacktrace omitted",
    );
    let failed = &project_cards(&failed)[0];
    assert_eq!(failed.title, "✗ Read");
    assert_eq!(failed.body, "docs/missing.md\nNo such file or directory");
}

#[test]
fn read_card_projects_multi_all_partial_and_all_failed_in_request_order() {
    let all = read_card_state(
        "read-all",
        ActivityStatus::Success,
        serde_json::json!({"paths":["src/lib.rs", "https://example.com:raw", "issue://42"]}),
        serde_json::json!({
            "files":3,
            "succeeded":3,
            "failed":0,
            "results":[
                read_result("src/lib.rs", true, None),
                read_result("https://example.com:raw", true, None),
                read_result("issue://42", true, None)
            ]
        }),
        "unshown content",
    );
    let all = &project_cards(&all)[0];
    assert_eq!(all.title, "✓ Read · 3 resources");
    assert_eq!(
        all.body,
        "✓ src/lib.rs\n✓ https://example.com:raw\n✓ issue://42"
    );

    let partial = read_card_state(
        "read-partial",
        ActivityStatus::Success,
        serde_json::json!({"paths":["src/lib.rs", "docs/missing.md", "pr://7"]}),
        serde_json::json!({
            "files":3,
            "succeeded":2,
            "failed":1,
            "aggregate_truncated":true,
            "results":[
                read_result("src/lib.rs", true, None),
                read_result("docs/missing.md", false, Some("No such file or directory")),
                read_result("pr://7", true, None)
            ]
        }),
        "unshown content",
    );
    let partial = &project_cards(&partial)[0];
    assert_eq!(partial.title, "✓ Read · 2/3 resources");
    assert_eq!(
        partial.body,
        "✓ src/lib.rs\n✗ docs/missing.md\n  No such file or directory\n✓ pr://7"
    );

    let failed = read_card_state(
        "read-none",
        ActivityStatus::Failed,
        serde_json::json!({"paths":["missing-a", "missing-b"]}),
        serde_json::json!({
            "files":2,
            "succeeded":0,
            "failed":2,
            "results":[
                read_result("missing-a", false, Some("first failure")),
                read_result("missing-b", false, Some("second failure"))
            ]
        }),
        "",
    );
    let failed = &project_cards(&failed)[0];
    assert_eq!(failed.title, "✗ Read · 2 resources");
    assert!(failed.body.contains("✗ missing-a\n  first failure"));
    assert!(failed.body.contains("✗ missing-b\n  second failure"));
}

#[test]
fn read_card_treats_one_element_paths_as_single_resource() {
    let state = read_card_state(
        "read-one-paths",
        ActivityStatus::Success,
        serde_json::json!({"paths":["session://abc:2"]}),
        serde_json::json!({
            "files":1,
            "succeeded":1,
            "failed":0,
            "results":[{
                "requested_path":"session://abc:2",
                "success":true,
                "hashline_seen_lines":[2]
            }]
        }),
        "selected session line",
    );

    let card = &project_cards(&state)[0];
    assert_eq!(card.title, "✓ Read");
    assert_eq!(card.body, "session://abc:2\n1 lines");
}

#[test]
fn read_card_preserves_targets_errors_and_copy_text_except_display_controls() {
    let state = read_card_state(
        "read-safe",
        ActivityStatus::Failed,
        serde_json::json!({
            "path":"https://user:secret@example.com/file?token=literal\u{1b}[31m:raw:2-4\nforged\trow\u{1b}]0;hidden\u{7}"
        }),
        serde_json::json!({}),
        "authorization: Bearer useful-error\u{1b}[2J\nraw file contents",
    );
    let card = &project_cards(&state)[0];
    let target = "https://user:secret@example.com/file?token=literal:raw:2-4forgedrow";
    assert_eq!(
        card.body,
        format!("{target}\nauthorization: Bearer useful-error")
    );
    assert!(!card.body.contains('\u{1b}'));
    assert!(!card.body.contains('\u{7}'));
    assert!(!card.body.contains("hidden"));
    assert!(!card.body.contains("raw file contents"));

    for width in [1, 2, 12] {
        let copied = visual_text_for_width(&state, width);
        assert!(copied.contains("Read"), "width {width}: {copied:?}");
        assert!(copied.contains(target), "width {width}: {copied:?}");
        assert!(
            copied.contains("authorization: Bearer useful-error"),
            "width {width}: {copied:?}"
        );
        assert!(!copied.contains("raw file contents"));
        assert!(!copied.contains("STATUS:"));
        assert!(!copied.contains("OUTPUT:"));
        assert!(!copied.contains('\u{1b}'));
    }
}

#[test]
fn read_card_preserves_multi_resource_errors_except_display_controls() {
    let state = read_card_state(
        "read-multi-safe",
        ActivityStatus::Success,
        serde_json::json!({"paths":["ok?api_key=literal", "missing?token=literal\nforged\trow\u{1b}[31m"]}),
        serde_json::json!({
            "files":2,
            "succeeded":1,
            "failed":1,
            "results":[
                read_result("ok?api_key=literal", true, None),
                read_result(
                    "missing?token=literal\nforged\trow\u{1b}[31m",
                    false,
                    Some("authorization: Bearer useful-error\u{1b}]0;hidden\u{7}")
                )
            ]
        }),
        "unshown content",
    );

    let card = &project_cards(&state)[0];
    assert_eq!(card.title, "✓ Read · 1/2 resources");
    assert_eq!(
        card.body,
        "✓ ok?api_key=literal\n✗ missing?token=literalforgedrow\n  authorization: Bearer useful-error"
    );
}

#[test]
fn projects_core_transcript_roles_and_stable_ids() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "prompt".into(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
        text: "summary".into(),
    });
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "answer".into(),
    });
    state.record_error_transcript("boom");

    let cards = project_cards(&state);
    assert_eq!(
        cards.iter().map(|card| card.role).collect::<Vec<_>>(),
        vec![
            TranscriptCardRole::UserPrompt,
            TranscriptCardRole::Reasoning,
            TranscriptCardRole::Assistant,
            TranscriptCardRole::Error,
        ]
    );
    assert_eq!(cards[0].id.entry_index, 0);
    assert_eq!(cards[2].id.entry_index, 2);
    assert_eq!(cards[0].title, "");
    assert_eq!(cards[1].title, "🧠Reasoning Summary");
    assert_eq!(cards[2].title, "🤖Assistant");
}

#[test]
fn groups_adjacent_reasoning_rows_with_boundaries_and_identity_preserved() {
    let mut state = MissionControlState::default();
    state.transcript.extend([
        "thinking: A".to_string(),
        "thinking: B".to_string(),
        "assistant: answer".to_string(),
        "thinking: C".to_string(),
        "thinking: C".to_string(),
    ]);

    let cards = project_cards(&state);
    assert_eq!(
        cards.iter().map(|card| card.role).collect::<Vec<_>>(),
        vec![
            TranscriptCardRole::Reasoning,
            TranscriptCardRole::Assistant,
            TranscriptCardRole::Reasoning,
        ]
    );
    assert_eq!(cards[0].id.entry_index, 0);
    assert_eq!(cards[0].body, "A\n\nB");
    assert_eq!(cards[2].body, "C\n\nC");

    for width in [CARD_LAYOUT_MIN_WIDTH - 1, CARD_LAYOUT_MIN_WIDTH] {
        let rendered = visual_lines(&state, width)
            .iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            rendered.matches("Reasoning Summary").count(),
            2,
            "width {width}"
        );
        assert!(rendered.contains("A"), "{rendered}");
        assert!(rendered.contains("B"), "{rendered}");
    }
}

#[test]
fn grouped_tail_scrollbar_estimate_scales_by_consumed_source_rows() {
    let mut state = MissionControlState::default();
    for index in 0..400 {
        state
            .transcript
            .push_back(format!("session: ordinary entry {index}"));
    }
    for index in 0..100 {
        state
            .transcript
            .push_back(format!("thinking: reasoning member {index}"));
    }

    let width = 80;
    let exact_rows = visual_lines(&state, width)
        .iter()
        .map(|line| visual_line_rows(line, width))
        .sum::<usize>();
    state.invalidate_transcript_cache();
    let visible = visible_scrollback_visual_lines(&state, width, 6, 0);

    assert!(visible.scrollbar.content_length > 6);
    assert!(
        visible.scrollbar.content_length <= exact_rows.saturating_mul(2),
        "estimate {} should stay proportional to exact rows {exact_rows}",
        visible.scrollbar.content_length
    );
}
#[test]
fn projects_bash_command_as_bash_card_not_user_turn() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::BashCommand {
        command: "printf hi".into(),
    });

    let cards = project_cards(&state);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].role, TranscriptCardRole::Bash);
    assert_eq!(cards[0].title, "⌘ Bash");
    assert_eq!(cards[0].body, "printf hi");
}

#[test]
fn bash_mode_tool_card_uses_full_activity_preview_inline() {
    let mut state = MissionControlState::default();
    let id = ActivityId::new("bash_mode_1");
    state.apply_output_event(&OutputEvent::BashCommand {
        command: "printf 'one\\ntwo\\nthree\\nfour\\nfive\\n'".into(),
    });
    state
        .transcript
        .push_back("tool: ✓ bash • exit 0".to_string());
    state.transcript_activity_links.insert(
        1,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: "bash".to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: ActivityStatus::Success,
        metadata: ActivityMetadata::new("bash"),
    });
    state.apply_activity_event(ActivityEvent::Delta {
        id,
        preview:
            "STATUS: success\nCOMMAND: printf\nEXIT_CODE: 0\nOUTPUT:\none\ntwo\nthree\nfour\nfive\n"
                .to_string(),
    });

    let cards = project_cards(&state);
    assert_eq!(cards.len(), 2);
    assert_eq!(cards[0].role, TranscriptCardRole::Bash);
    assert_eq!(cards[1].role, TranscriptCardRole::Tool);
    assert_eq!(cards[1].title, BASH_MODE_RESPONSE_TITLE);
    assert!(cards[1].body.contains("OUTPUT:"), "{}", cards[1].body);
    assert!(cards[1].body.contains("five"), "{}", cards[1].body);
    assert!(cards[1].body.lines().count() > TOOL_PREVIEW_LINES);

    let visual = state.transcript_visual_text();
    assert!(visual.contains("⌘ Bash\n  printf"), "{visual}");
    assert!(
        visual.contains("🔧Tool: Bash Mode Response\n  STATUS: success"),
        "{visual}"
    );
    assert!(visual.contains("OUTPUT:\n  one"), "{visual}");
    assert!(visual.contains("five"), "{visual}");
}

#[test]
fn normal_bash_tool_card_uses_structured_command_and_result_summary() {
    let state = bash_card_state(
        "call_bash",
        "bash",
        ActivityStatus::Success,
        serde_json::json!({"command":"printf hi"}),
        serde_json::json!({
            "exit_code":0,
            "timed_out":false,
            "stdout":"one\ntwo\nthree\nfour\nfive\n",
            "stderr":""
        }),
        "stdout:\none\ntwo\nthree\nfour\nfive\nstderr:\n",
    );

    let cards = project_cards(&state);
    assert_eq!(cards[0].role, TranscriptCardRole::Bash);
    assert_eq!(cards[0].title, "✓ Bash · exit 0");
    assert_eq!(cards[0].body, "printf hi\n5 lines");

    let visual = state.transcript_visual_text();
    assert!(
        visual.contains("✓ Bash · exit 0\n  printf hi\n  5 lines"),
        "{visual}"
    );
    assert!(!visual.contains("🔧Tool:"), "{visual}");
    assert!(!visual.contains("STATUS:"), "{visual}");
    assert!(!visual.contains("COMMAND:"), "{visual}");
    assert!(!visual.contains("OUTPUT:"), "{visual}");
    assert!(!visual.contains("one"), "{visual}");
}

#[test]
fn bash_card_projects_running_failure_timeout_cancel_and_alias() {
    let running = bash_card_state(
        "bash-running",
        "shell",
        ActivityStatus::Running,
        serde_json::json!({"cmd":"cargo check"}),
        serde_json::json!({}),
        "",
    );
    let card = &project_cards(&running)[0];
    assert_eq!(card.title, "⟳ Bash");
    assert_eq!(card.body, "cargo check");

    let failed = bash_card_state(
        "bash-failed",
        "bash",
        ActivityStatus::Failed,
        serde_json::json!({"command":"cargo test"}),
        serde_json::json!({"exit_code":101,"timed_out":false,"stdout":"","stderr":"test parser failed\nmore"}),
        "stdout:\n\nstderr:\ntest parser failed\nmore",
    );
    let card = &project_cards(&failed)[0];
    assert_eq!(card.title, "✗ Bash · exit 101");
    assert_eq!(card.body, "cargo test\ntest parser failed");

    let timed_out = bash_card_state(
        "bash-timeout",
        "bash",
        ActivityStatus::Failed,
        serde_json::json!({"command":"sleep 60","timeout":9}),
        serde_json::json!({"exit_code":null,"timed_out":true,"stdout":"","stderr":""}),
        "stdout:\n\nstderr:\n",
    );
    let card = &project_cards(&timed_out)[0];
    assert_eq!(card.title, "✗ Bash · timed out");
    assert_eq!(card.body, "sleep 60\ntimed out after 9s");

    let canceled = bash_card_state(
        "bash-canceled",
        "bash",
        ActivityStatus::Canceled,
        serde_json::json!({"command":"sleep 60"}),
        serde_json::json!({}),
        "prompt canceled",
    );
    let card = &project_cards(&canceled)[0];
    assert_eq!(card.title, "✗ Bash · canceled");
    assert_eq!(card.body, "sleep 60\ncanceled");

    let runtime_canceled = bash_card_state(
        "bash-runtime-canceled",
        "bash",
        ActivityStatus::Failed,
        serde_json::json!({"command":"sleep 60"}),
        serde_json::json!({}),
        "prompt canceled",
    );
    let card = &project_cards(&runtime_canceled)[0];
    assert_eq!(card.status, TranscriptCardStatus::Canceled);
    assert_eq!(card.title, "✗ Bash · canceled");
    assert_eq!(card.body, "sleep 60\ncanceled");
}

#[test]
fn bash_card_handles_metadata_free_failure_truncation_and_cleanup_warning() {
    let failed = bash_card_state(
        "bash-preflight",
        "bash",
        ActivityStatus::Failed,
        serde_json::json!({"command":"cat ../outside"}),
        serde_json::json!({}),
        "cwd-scope preflight rejected parent traversal",
    );
    assert_eq!(
        project_cards(&failed)[0].body,
        "cat ../outside\ncwd-scope preflight rejected parent traversal"
    );

    let truncated = bash_card_state(
        "bash-truncated",
        "bash",
        ActivityStatus::Failed,
        serde_json::json!({"command":"yes"}),
        serde_json::json!({"exit_code":0,"stdout_truncated":true,"stderr_truncated":false,"stdout":"many","stderr":""}),
        "stdout:\nmany\nstderr:\n\n[output truncated]",
    );
    assert_eq!(project_cards(&truncated)[0].body, "yes\noutput truncated");

    let cleanup = bash_card_state(
        "bash-cleanup",
        "bash",
        ActivityStatus::Failed,
        serde_json::json!({"command":"sleep 1"}),
        serde_json::json!({"cleanup_warning":"process cleanup incomplete"}),
        "stdout:\n\nstderr:\n\n[process cleanup incomplete]",
    );
    assert_eq!(
        project_cards(&cleanup)[0].body,
        "sleep 1\nprocess cleanup incomplete"
    );
}

#[test]
fn projects_empty_state() {
    let state = MissionControlState::default();
    let cards = project_cards(&state);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].role, TranscriptCardRole::Empty);
    assert!(cards[0].body.contains("Transcript will appear here"));
}

#[test]
fn maps_local_diagnostics_sessions_canceled_and_legacy_safely() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::Diagnostic {
        level: "info".into(),
        message: "note".into(),
    });
    state.apply_output_event(&OutputEvent::Diagnostic {
        level: "warning".into(),
        message: "careful".into(),
    });
    state.apply_output_event(&OutputEvent::Diagnostic {
        level: "error".into(),
        message: "bad".into(),
    });
    state.record_canceled_transcript("prompt text");
    state.transcript.push_back("session • restored".to_string());
    state
        .transcript
        .push_back("weird legacy prefix".to_string());
    state.invalidate_transcript_cache();

    let cards = project_cards(&state);
    assert_eq!(
        cards.iter().map(|card| card.role).collect::<Vec<_>>(),
        vec![
            TranscriptCardRole::Diagnostic,
            TranscriptCardRole::Diagnostic,
            TranscriptCardRole::Error,
            TranscriptCardRole::Diagnostic,
            TranscriptCardRole::Session,
            TranscriptCardRole::Diagnostic,
        ]
    );
    assert_eq!(cards[3].title, "Canceled");
    assert_eq!(cards[3].body, "prompt text");
    assert_eq!(cards[5].title, "Legacy diagnostic");
}

#[test]
fn maps_hook_diagnostic_without_raw_prefix_in_body() {
    let mut state = MissionControlState::default();
    state.transcript.push_back("hook: tool warning".to_string());
    let cards = project_cards(&state);
    assert_eq!(cards[0].role, TranscriptCardRole::Diagnostic);
    assert_eq!(cards[0].title, "Hook diagnostic");
    assert_eq!(cards[0].body, "tool warning");
    assert!(!cards[0].body.contains("hook:"));
}

#[test]
fn detects_subagents_and_child_rows_from_activity() {
    let mut state = MissionControlState::default();
    let parent = ActivityId::new("call_parallel");
    state
        .transcript
        .push_back("tool: ⟳ subagents • running".to_string());
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: parent.clone(),
            tool_name: "subagents".to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::Started {
        id: parent.clone(),
        parent_id: None,
        kind: ActivityKind::SubagentBatch,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("subagents • 2 tasks"),
    });
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("call_parallel/g1"),
        parent_id: Some(parent.clone()),
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Success,
        metadata: ActivityMetadata::new("g1 identity rust-dev"),
    });

    let cards = project_cards(&state);
    assert_eq!(cards[0].role, TranscriptCardRole::SubagentBatch);
    assert_eq!(cards[0].children.len(), 1);
    assert_eq!(cards[0].children[0].status, TranscriptCardStatus::Success);
}

#[test]
fn squad_card_parses_intent_led_rows_and_aggregate_progress() {
    let mut state = MissionControlState::default();
    let parent = ActivityId::new("call_parallel");
    state
        .transcript
        .push_back("tool: ⟳ subagents • running".to_string());
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: parent.clone(),
            tool_name: "subagents".to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::Started {
        id: parent.clone(),
        parent_id: None,
        kind: ActivityKind::SubagentBatch,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata {
            label: "subagents • 3 tasks".to_string(),
            detail: None,
            fields: vec![("tasks".to_string(), "3".to_string())],
        },
    });
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("call_parallel/g1"),
        parent_id: Some(parent.clone()),
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Success,
        metadata: ActivityMetadata {
            label: "g1 • depth 2 • implement the squad card".to_string(),
            detail: None,
            fields: vec![("identity".to_string(), "rust-dev".to_string())],
        },
    });
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("call_parallel/g2"),
        parent_id: Some(parent.clone()),
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata {
            label: "g2 • depth 2 • investigate theme colors".to_string(),
            detail: None,
            fields: vec![],
        },
    });
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("call_parallel/g3"),
        parent_id: Some(parent.clone()),
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Failed,
        metadata: ActivityMetadata {
            label: "g3 • depth 2 • audit cache invalidation".to_string(),
            detail: None,
            fields: vec![],
        },
    });
    state.apply_activity_event(ActivityEvent::Delta {
        id: ActivityId::new("call_parallel/g3"),
        preview: "provider timeout after 30s".to_string(),
    });

    let cards = project_cards(&state);
    let card = &cards[0];
    assert_eq!(card.children.len(), 3);

    // intent parsed, depth stripped, identity surfaced
    assert_eq!(card.children[0].task_id, "g1");
    assert_eq!(card.children[0].intent, "implement the squad card");
    assert_eq!(card.children[0].identity.as_deref(), Some("rust-dev"));

    assert_eq!(card.children[1].task_id, "g2");
    assert_eq!(card.children[1].intent, "investigate theme colors");
    assert!(card.children[1].identity.is_none());

    // aggregate progress derived from children + tasks field
    let squad = card.squad.as_ref().expect("squad summary");
    assert_eq!(squad.total, 3);
    assert_eq!(squad.done, 1);
    assert_eq!(squad.failed, 1);
    assert_eq!(squad.running, 1);

    // header carries the bar + tally; body is free of raw tool noise
    let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
    let rendered = wide_lines
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("🛰 Squad"), "{rendered}");
    assert!(rendered.contains("1/3"), "{rendered}");
    assert!(rendered.contains("⟳1"), "{rendered}");
    assert!(rendered.contains("✗1"), "{rendered}");
    assert!(rendered.contains("implement the squad card"), "{rendered}");
    assert!(rendered.contains("investigate theme colors"), "{rendered}");
    assert!(rendered.contains("audit cache invalidation"), "{rendered}");
    // failed child surfaces its reason inline
    assert!(
        rendered.contains("provider timeout after 30s"),
        "{rendered}"
    );
    assert!(!rendered.contains("depth"), "{rendered}");
    assert!(!rendered.contains("TASK_COUNT"), "{rendered}");
}

#[test]
fn wrapped_squad_child_keeps_body_background_and_selection_mapping() {
    let mut state = MissionControlState::default();
    let parent = ActivityId::new("squad_wrap");
    state
        .transcript
        .push_back("tool: ⟳ subagents • running".to_string());
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: parent.clone(),
            tool_name: "subagents".to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::Started {
        id: parent.clone(),
        parent_id: None,
        kind: ActivityKind::SubagentBatch,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("subagents • 1 tasks"),
    });
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("squad_wrap/g1"),
        parent_id: Some(parent),
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("g1 • depth 2 • wrapped selection fragment"),
    });

    let width = 24;
    let lines = visual_lines(&state, width);
    let wrapped = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| {
            line.copyable
                && (line.copy_text.contains("select") || line.copy_text.contains("fragment"))
        })
        .collect::<Vec<_>>();
    assert!(
        wrapped.len() >= 2,
        "expected wrapped child lines: {lines:?}"
    );
    assert_eq!(
        visual_text_for_width(&state, width)
            .matches("wrapped")
            .count(),
        1
    );
    for (_, line) in &wrapped {
        assert!(
            line.line
                .spans
                .iter()
                .all(|span| span.style.bg == Some(MATRIX_GREEN.panel))
        );
    }
    let (fragment_row, fragment_line) = wrapped
        .iter()
        .find(|(_, line)| line.copy_text.contains("fragment"))
        .copied()
        .expect("fragment on wrapped line");
    let column = fragment_line.visual_copy_column_offset as usize
        + UnicodeWidthStr::width(
            &fragment_line.copy_text[..fragment_line.copy_text.find("fragment").expect("fragment")],
        );
    let position = text_position_for_visual_cell(&state, fragment_row, column, width)
        .expect("wrapped Squad child selection position");
    let copied = visual_text_for_width(&state, width);
    assert_eq!(
        &copied[position.byte..position.byte + "fragment".len()],
        "fragment"
    );
}

#[test]
fn squad_card_handles_no_separator_label_shape() {
    let mut state = MissionControlState::default();
    let parent = ActivityId::new("call_parallel");
    state
        .transcript
        .push_back("tool: ⟳ subagents • running".to_string());
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: parent.clone(),
            tool_name: "subagents".to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::Started {
        id: parent.clone(),
        parent_id: None,
        kind: ActivityKind::SubagentBatch,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("subagents • 1 tasks"),
    });
    // Fallback activity-state path emits labels without inline separators:
    // `"g1 inspect"` not `"g1 • depth 2 • inspect"`.
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("call_parallel/g1"),
        parent_id: Some(parent),
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("g1 inspect"),
    });

    let cards = project_cards(&state);
    let card = &cards[0];
    assert_eq!(card.children.len(), 1);
    assert_eq!(card.children[0].task_id, "g1");
    assert_eq!(card.children[0].intent, "inspect");

    let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
    let rendered = wide_lines
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("g1"), "{rendered}");
    assert!(rendered.contains("inspect"), "{rendered}");
}

#[test]
fn generic_tool_card_keeps_existing_preview_behavior() {
    let state = linked_tool_state(
        "call_dynamic",
        "dynamic_tool",
        "dynamic_tool inspect",
        ActivityStatus::Success,
        vec![("path".to_string(), "src/lib.rs".to_string())],
        "STATUS: success\nPATH: src/lib.rs\nOUTPUT:\ncontents",
    );

    let cards = project_cards(&state);
    assert_eq!(cards[0].role, TranscriptCardRole::Tool);
    assert_eq!(cards[0].title, "dynamic_tool");
    assert!(cards[0].body.contains("STATUS: success"));
    assert!(cards[0].body.contains("PATH: src/lib.rs"));

    let visual = state.transcript_visual_text();
    assert!(
        visual.contains("🔧Tool: dynamic_tool\n  STATUS: success"),
        "{visual}"
    );
    assert!(visual.contains("PATH: src/lib.rs"), "{visual}");
}

#[test]
fn bash_tool_card_header_and_body_use_dedicated_projection() {
    let state = bash_card_state(
        "call_bash_header",
        "bash",
        ActivityStatus::Success,
        serde_json::json!({"command":"cargo check"}),
        serde_json::json!({"exit_code":0,"timed_out":false,"stdout":"ok","stderr":""}),
        "stdout:\nok\nstderr:\n",
    );

    let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
    let wide_header = line_text(&wide_lines[0].line);
    assert!(wide_header.starts_with(" ✓ Bash · exit 0"), "{wide_header}");
    assert!(!wide_header.contains("🔧Tool:"), "{wide_header}");
    assert!(!wide_header.contains("cargo check"), "{wide_header}");

    let visual = state.transcript_visual_text();
    assert_eq!(visual, "✓ Bash · exit 0\n  cargo check\n  1 line");
}

#[test]
fn subagents_card_header_uses_dispatch_name_without_task_metadata() {
    let state = linked_tool_state(
        "call_parallel",
        "subagents",
        "subagents • 2 tasks",
        ActivityStatus::Running,
        vec![("tasks".to_string(), "2".to_string())],
        "STATUS: running\nTASK_COUNT: 2\nTASK_IDS: g1, g2\nsummary: total=2 completed=0 failed=0",
    );

    let cards = project_cards(&state);
    assert_eq!(cards[0].role, TranscriptCardRole::SubagentBatch);
    // Squad panel carries aggregate progress, not raw tool-output metadata.
    assert!(cards[0].metadata.is_empty());
    let squad = cards[0]
        .squad
        .as_ref()
        .expect("subagent batch carries squad summary");
    assert_eq!(squad.total, 2);
    assert_eq!(squad.done, 0);
    assert_eq!(squad.failed, 0);

    let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
    let wide_header = line_text(&wide_lines[0].line);
    assert!(wide_header.starts_with(" 🛰 Squad ──"), "{wide_header}");
    assert!(wide_header.contains("0/2"), "{wide_header}");
    // Raw tool-output noise stays out of the card.
    assert!(!wide_header.contains("TASK_COUNT"), "{wide_header}");
    assert!(!wide_header.contains('🔧'), "{wide_header}");

    let rendered = wide_lines
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!rendered.contains("[view-activity]"), "{rendered}");
    assert!(!rendered.contains("TASK_COUNT"), "{rendered}");
    assert!(!rendered.contains("TASK_IDS"), "{rendered}");
}

#[test]
fn tool_and_subagent_cards_have_no_activity_affordance() {
    let mut state = MissionControlState::default();
    state
        .transcript
        .push_back("tool: ✓ read • done".to_string());
    state
        .transcript
        .push_back("tool: ⟳ subagents • running".to_string());
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: ActivityId::new("call_read"),
            tool_name: "read".to_string(),
        },
    );
    state.transcript_activity_links.insert(
        1,
        TranscriptActivityLink {
            activity_id: ActivityId::new("call_parallel"),
            tool_name: "subagents".to_string(),
        },
    );
    state.invalidate_transcript_cache();

    for width in [20, CARD_LAYOUT_MIN_WIDTH, 80] {
        let rendered = visual_lines(&state, width)
            .iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !rendered.contains("[view-activity]"),
            "width {width}: {rendered}"
        );
        assert!(
            !rendered.contains("[activity]"),
            "width {width}: {rendered}"
        );
    }
}

#[test]
fn visual_text_excludes_card_decoration_and_keeps_labels() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "hello".into(),
    });
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "**world**".into(),
    });

    let text = visual_text(&state);
    assert!(text.contains("User: hello"));
    assert!(text.contains("🤖Assistant\n  world"));
    assert!(text.contains("  User: hello"));
    assert!(!text.contains('┌'));
    assert!(!text.contains('│'));
}

#[test]
fn tui_perf_projected_card_counter_only_updates_when_enabled() {
    let mut disabled = MissionControlState::default();
    disabled.transcript.push_back("assistant: off".to_string());
    let _ = project_cards(&disabled);
    assert_eq!(disabled.perf.latest_snapshot(), None);

    let mut enabled = MissionControlState {
        perf: crate::tui::perf::TuiPerfCounters::with_enabled(true),
        ..Default::default()
    };
    enabled.transcript.push_back("assistant: on".to_string());
    enabled.perf.reset_projected_cards();
    let _ = project_cards(&enabled);
    enabled.perf.record_draw_us(1);

    let snapshot = enabled.perf.latest_snapshot().unwrap();
    assert_eq!(snapshot.projected_cards, 1);
}

fn line_text(line: &Line<'static>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect::<String>()
}

#[test]
fn wraps_warning_emoji_sequence_by_display_width() {
    let text = "- ⚠️ Existing worktree changes remain";
    let max_width = UnicodeWidthStr::width(text) - 1;

    let rows = wrap_spans_to_width(vec![Span::raw(text.to_string())], max_width);

    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows.iter().map(|row| spans_text(row)).collect::<String>(),
        text
    );
    assert!(
        rows.iter().all(|row| spans_display_width(row) <= max_width),
        "rows exceeded {max_width}: {rows:?}"
    );
}

#[test]
fn narrow_wrap_preserves_wide_graphemes_in_copy_projection() {
    for width in [1, 2] {
        for text in ["界", "😀", "👩‍💻", "⚠️", "e\u{0301}"] {
            let rows = wrap_spans_to_width(vec![Span::raw(text.to_string())], width);
            assert_eq!(
                rows.iter().map(|row| spans_text(row)).collect::<String>(),
                text,
                "width {width}, text {text:?}"
            );
            assert!(!rows.is_empty());
        }
    }
}

#[test]
fn narrow_assistant_copy_projection_preserves_wide_graphemes() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "界 😀 👩‍💻 ⚠️ e\u{0301}".to_string(),
    });

    for width in [1, 2] {
        let copied = visual_text_for_width(&state, width);
        assert!(
            copied.contains("界 😀 👩‍💻 ⚠️ e\u{0301}"),
            "width {width}: {copied:?}"
        );
        assert!(
            visual_lines(&state, width)
                .iter()
                .filter(|line| line.copyable)
                .all(|line| !line.copy_text.is_empty())
        );
    }
}

#[test]
fn wide_card_borders_hold_with_grapheme_clusters() {
    let state = linked_tool_state(
        "call_read",
        "read",
        "read emoji",
        ActivityStatus::Success,
        Vec::new(),
        "👨‍👩‍👧‍👦 ⌨️ e\u{0301}".repeat(8).as_str(),
    );

    for line in visual_lines(&state, CARD_LAYOUT_MIN_WIDTH) {
        let text = line_text(&line.line);
        assert_eq!(
            UnicodeWidthStr::width(text.as_str()),
            usize::from(CARD_LAYOUT_MIN_WIDTH),
            "{text}"
        );
        if text.starts_with('│') {
            assert!(text.ends_with('│'), "{text}");
        }
    }
}

#[test]
fn bounded_lines_truncates_long_display_width_without_breaking_graphemes() {
    let input = format!("{}\nkept", "👨‍👩‍👧‍👦".repeat(140));
    let bounded = bounded_lines(&input, 2);
    let first = bounded.lines().next().unwrap();

    assert!(first.ends_with("… [truncated]"), "{first}");
    assert!(UnicodeWidthStr::width(first) <= PREVIEW_LINE_MAX_DISPLAY_WIDTH);
    assert!(first.is_char_boundary(first.trim_end_matches("… [truncated]").len()));
    assert!(bounded.contains("\nkept"), "{bounded}");
}

#[test]
fn card_bands_fill_width_and_wrap_body_rows() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu".into(),
    });

    let lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
    let rendered = lines
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>();

    assert!(
        rendered
            .iter()
            .filter(|line| line.starts_with("   User: "))
            .count()
            >= 1
    );
    assert!(rendered.len() > 1, "body should wrap: {rendered:?}");
    for line in &rendered {
        assert_eq!(
            UnicodeWidthStr::width(line.as_str()),
            usize::from(CARD_LAYOUT_MIN_WIDTH),
            "{line}"
        );
        assert!(!line.contains(['┌', '┐', '└', '┘']));
    }
    assert_eq!(lines[0].line.spans[0].style.bg, Some(MATRIX_GREEN.panel));
    assert!(
        lines[0]
            .line
            .spans
            .iter()
            .all(|span| span.style.bg == Some(MATRIX_GREEN.panel))
    );
}

#[test]
fn assistant_markdown_code_gutter_stays_visual_but_not_copy_text() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "```rust\nfn main() {}\n```".into(),
    });

    let rendered = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH)
        .into_iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("│ fn main() {}"), "{rendered}");

    let copy_text = state.transcript_visual_text();
    assert!(copy_text.contains("fn main() {}"), "{copy_text}");
    assert!(!copy_text.contains("│ fn main() {}"), "{copy_text}");
}

#[test]
fn compact_assistant_markdown_code_gutter_stays_visual_but_not_copy_text() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "```text\nalpha\n```".into(),
    });

    let compact_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH - 1);
    let rendered = compact_lines
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("  │ alpha"), "{rendered}");

    let copy_text = compact_lines
        .iter()
        .filter(|line| line.copyable)
        .map(|line| line.copy_text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(copy_text.contains("alpha"), "{copy_text}");
    assert!(!copy_text.contains("│ alpha"), "{copy_text}");
}

#[test]
fn compact_code_gutter_visual_selection_copy_starts_at_visible_code_text() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "```text\nalpha\n```".into(),
    });

    let width = CARD_LAYOUT_MIN_WIDTH - 1;
    let rendered = visual_lines(&state, width)
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("  │ alpha"), "{rendered}");

    let alpha_row = visual_lines(&state, width)
        .iter()
        .position(|line| line_text(&line.line).contains("  │ alpha"))
        .expect("alpha row");
    let start = text_position_for_visual_cell(&state, alpha_row, 5, width).expect("alpha start");
    let end = text_position_for_visual_cell(&state, alpha_row, 10, width).expect("alpha end");
    state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
    state.update_selection(crate::tui::layout::TuiPane::Transcript, end);

    assert_eq!(
        state.finish_selection(crate::tui::layout::TuiPane::Transcript, width),
        Some("alpha".to_string())
    );
}

#[test]
fn wide_code_gutter_visual_selection_copy_starts_at_visible_code_text() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "```text\nalpha\n```".into(),
    });

    let width = CARD_LAYOUT_MIN_WIDTH;
    let rendered = visual_lines(&state, width)
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("  │ alpha"), "{rendered}");

    let alpha_row = visual_lines(&state, width)
        .iter()
        .position(|line| line_text(&line.line).contains("  │ alpha"))
        .expect("alpha row");
    let start = text_position_for_visual_cell(&state, alpha_row, 5, width).expect("alpha start");
    let end = text_position_for_visual_cell(&state, alpha_row, 10, width).expect("alpha end");
    state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
    state.update_selection(crate::tui::layout::TuiPane::Transcript, end);

    assert_eq!(
        state.finish_selection(crate::tui::layout::TuiPane::Transcript, width),
        Some("alpha".to_string())
    );
}

#[test]
fn wide_assistant_literal_pipe_copy_selection_preserves_authored_text() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "│ literal".into(),
    });

    let width = CARD_LAYOUT_MIN_WIDTH;
    let rendered = visual_lines(&state, width)
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("  │ literal"), "{rendered}");

    let pipe_row = visual_lines(&state, width)
        .iter()
        .position(|line| line_text(&line.line).contains("  │ literal"))
        .expect("literal pipe row");
    let start = text_position_for_visual_cell(&state, pipe_row, 3, width).expect("pipe start");
    let end = text_position_for_visual_cell(&state, pipe_row, 12, width).expect("literal end");
    state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
    state.update_selection(crate::tui::layout::TuiPane::Transcript, end);

    assert_eq!(
        state.finish_selection(crate::tui::layout::TuiPane::Transcript, width),
        Some("│ literal".to_string())
    );
}

#[test]
fn wide_visual_text_copy_excludes_full_card_border_glyphs() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "copy text without decoration".into(),
    });

    let copy_text = visual_text(&state);

    assert!(copy_text.contains("User: "));
    assert!(copy_text.contains("copy text without decoration"));
    for border in ['┌', '┐', '└', '┘', '│', '─'] {
        assert!(
            !copy_text.contains(border),
            "copy text leaked {border}: {copy_text}"
        );
    }
}

#[test]
fn compact_visual_lines_at_narrow_widths_have_no_card_border_and_copy_has_no_artifacts() {
    for width in [20, 32, CARD_LAYOUT_MIN_WIDTH - 1] {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "hello compact copy".into(),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "plain assistant answer".into(),
        });

        let rendered = visual_lines(&state, width)
            .iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!rendered.contains('┌'), "width {width}");
        assert!(!rendered.contains('│'), "width {width}");
        assert!(!rendered.contains('─'), "width {width}");

        let copy_text = visual_text_for_width(&state, width);
        let copy_len = copy_text.len();
        state.start_selection(
            crate::tui::layout::TuiPane::Transcript,
            crate::tui::input::selection::TextPosition::new(0, 0, 0),
        );
        state.update_selection(
            crate::tui::layout::TuiPane::Transcript,
            crate::tui::input::selection::TextPosition::new(copy_len, 0, copy_len),
        );
        let copied = state
            .finish_selection(crate::tui::layout::TuiPane::Transcript, width)
            .expect("copied text");
        assert!(copied.contains("hello compact copy"));
        assert!(copied.contains("plain assistant answer"));
        assert!(!copied.contains('┌'));
        assert!(!copied.contains('│'));
        assert!(!copied.contains('─'));
    }
}

#[test]
fn card_shell_is_consistent_across_widths() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "hello".into(),
    });
    state
        .transcript
        .push_back("tool: ⟳ bash • running".to_string());

    for width in [20, CARD_LAYOUT_MIN_WIDTH, 80] {
        let lines = visual_lines(&state, width);
        assert!(
            lines
                .iter()
                .any(|line| line.copy_text.starts_with("  User: "))
        );
        assert!(lines.iter().all(|line| {
            let text = line_text(&line.line);
            UnicodeWidthStr::width(text.as_str()) == usize::from(width)
                && !text.contains(['┌', '┐', '└', '┘'])
        }));
        let body = lines
            .iter()
            .find(|line| line.copy_text == "  User: hello")
            .unwrap();
        assert!(
            body.line
                .spans
                .iter()
                .all(|span| span.style.bg == Some(MATRIX_GREEN.panel))
        );
    }
}

#[test]
fn top_level_card_content_uses_consistent_horizontal_padding() {
    let mut user = MissionControlState::default();
    user.apply_output_event(&OutputEvent::UserPrompt { text: "u".into() });

    let mut assistant = MissionControlState::default();
    assistant.apply_output_event(&OutputEvent::AssistantComplete {
        text: "answer".into(),
    });

    let read = read_card_state(
        "padding-read",
        ActivityStatus::Success,
        serde_json::json!({"path":"r"}),
        serde_json::json!({"hashline_seen_lines":[1]}),
        "content",
    );
    let tool = linked_tool_state(
        "padding-tool",
        "dynamic_tool",
        "dynamic_tool",
        ActivityStatus::Success,
        Vec::new(),
        "STATUS: success",
    );

    for width in [20, CARD_LAYOUT_MIN_WIDTH, 80] {
        for (state, marker) in [
            (&user, "User: u"),
            (&assistant, "answer"),
            (&read, "r"),
            (&tool, "STATUS: success"),
        ] {
            let rendered = visual_lines(state, width)
                .into_iter()
                .map(|line| line_text(&line.line))
                .find(|line| line.contains(marker))
                .unwrap_or_else(|| panic!("missing {marker:?} at width {width}"));
            assert_eq!(rendered.find(marker), Some(3), "{rendered:?}");
            assert_eq!(
                UnicodeWidthStr::width(rendered.as_str()),
                usize::from(width),
                "{rendered:?}"
            );
            assert!(rendered.ends_with(' '), "{rendered:?}");
        }
    }

    for width in [1, 2] {
        for state in [&user, &assistant, &read, &tool] {
            assert!(!visual_lines(state, width).is_empty());
        }
    }
}

#[test]
fn visual_text_position_maps_indented_body_to_copy_text() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "hello".into(),
    });

    let start =
        text_position_for_visual_cell(&state, 1, 9, CARD_LAYOUT_MIN_WIDTH).expect("body start");
    let end =
        text_position_for_visual_cell(&state, 1, 14, CARD_LAYOUT_MIN_WIDTH).expect("body end");

    assert_eq!(
        state.transcript_visual_text().get(start.byte..end.byte),
        Some("hello")
    );
    state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
    state.update_selection(crate::tui::layout::TuiPane::Transcript, end);
    assert_eq!(
        state.finish_selection(
            crate::tui::layout::TuiPane::Transcript,
            CARD_LAYOUT_MIN_WIDTH
        ),
        Some("hello".to_string())
    );
}

#[test]
fn activity_preview_updates_invalidate_generic_tool_card_projection() {
    let mut state = MissionControlState::default();
    let id = ActivityId::new("call_dynamic");
    state
        .transcript
        .push_back("tool: ⟳ dynamic_tool • running".to_string());
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: "dynamic_tool".to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("dynamic_tool"),
    });
    let before = state.transcript_visual_text();
    assert!(!before.contains("fresh preview"));

    state.apply_activity_event(ActivityEvent::Delta {
        id,
        preview: "fresh preview".to_string(),
    });

    assert!(state.transcript_visual_text().contains("fresh preview"));
}

#[test]
fn streaming_assistant_renders_markdown_as_plain_text() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: format!("{}**bold** {}", "plain ".repeat(40), "tail ".repeat(40)),
    });

    let cards = project_cards(&state);
    assert_eq!(cards[0].status, TranscriptCardStatus::Running);
    let text = plain_projection(&cards[0].assistant_lines);
    assert!(text.contains("**bold**"), "{text}");
}

#[test]
fn completed_assistant_projects_plain_first_then_rich_without_changing_body() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "**bold**".to_string(),
    });

    state.begin_final_assistant_plain_first_paint();
    let first = project_cards(&state);
    assert_eq!(first[0].status, TranscriptCardStatus::Success);
    assert_eq!(first[0].body, "**bold**");
    assert_eq!(plain_projection(&first[0].assistant_lines), "**bold**");
    state.finish_final_assistant_plain_first_paint();

    let second = project_cards(&state);
    assert_eq!(second[0].body, "**bold**");
    assert_eq!(plain_projection(&second[0].assistant_lines), "bold");
}

#[test]
fn completed_assistant_plain_first_waits_while_transcript_selection_active() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "**bold**".to_string(),
    });

    state.start_selection(
        crate::tui::layout::TuiPane::Transcript,
        crate::tui::input::selection::TextPosition::new(0, 0, 0),
    );
    assert!(!state.begin_final_assistant_plain_first_paint());
    let selected_visible = state.visible_transcript_lines(CARD_LAYOUT_MIN_WIDTH, 10);
    let selected_render = selected_visible
        .lines
        .iter()
        .map(line_text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(selected_render.contains("bold"), "{selected_render}");
    assert!(!selected_render.contains("**bold**"), "{selected_render}");

    assert!(state.clear_selection());
    state.begin_final_assistant_plain_first_paint();
    let first = project_cards(&state);
    assert_eq!(first[0].body, "**bold**");
    assert_eq!(plain_projection(&first[0].assistant_lines), "**bold**");
    state.finish_final_assistant_plain_first_paint();

    let second = project_cards(&state);
    assert_eq!(second[0].body, "**bold**");
    assert_eq!(plain_projection(&second[0].assistant_lines), "bold");
}

#[test]
fn completed_assistant_renders_markdown_projection() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "**bold**".to_string(),
    });

    let cards = project_cards(&state);
    assert_eq!(cards[0].status, TranscriptCardStatus::Success);
    let text = plain_projection(&cards[0].assistant_lines);
    assert_eq!(text, "bold");
}

#[test]
fn tool_preview_card_body_is_line_bounded_without_visible_truncation_marker() {
    let marker = "[… activity preview truncated …]";
    let body = bounded_lines("one\ntwo\nthree\nfour\nfive", 4);

    assert_eq!(body, "one\ntwo\nthree\nfour");
    assert_eq!(body.lines().count(), 4);
    assert!(!body.contains(marker));
}

#[test]
fn unknown_legacy_prefix_is_diagnostic_not_empty() {
    let state = MissionControlState {
        transcript: vec!["mystery: value".to_string()].into(),
        ..Default::default()
    };
    assert_eq!(roles(&state), vec![TranscriptCardRole::Diagnostic]);
}

fn write_card_state(
    id: &str,
    status: ActivityStatus,
    params: serde_json::Value,
    metadata: serde_json::Value,
    output: &str,
) -> MissionControlState {
    let mut state = MissionControlState::default();
    let activity_id = ActivityId::new(id);
    state.transcript.push_back(format!(
        "tool: {} write",
        status_mark(transcript_status_from_activity(status))
    ));
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: activity_id.clone(),
            tool_name: "write".into(),
        },
    );
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id: activity_id,
        detail: crate::output::ToolActivityDetail {
            tool_name: "write".into(),
            label: "write".into(),
            params,
            metadata,
            status,
            output: output.into(),
            applied_diff: None,
        },
    });
    state
}

#[test]
fn write_card_projects_lifecycle_metadata_path_and_safe_copy() {
    let running = write_card_state(
        "write-running",
        ActivityStatus::Writing,
        serde_json::json!({"path":"pending.txt", "content":"must not render"}),
        serde_json::json!({}),
        "content must not render",
    );
    let card = &project_cards(&running)[0];
    assert_eq!(card.role, TranscriptCardRole::Write);
    assert_eq!(card.title, "⟳ Write");
    assert_eq!(card.body, "pending.txt");
    assert!(!running.transcript_visual_text().contains("must not render"));

    let success = write_card_state(
        "write-success",
        ActivityStatus::Success,
        serde_json::json!({"path":"relative.txt", "content":"secret content"}),
        serde_json::json!({"path":"/tmp/resolved.txt", "bytes":42}),
        "secret content",
    );
    let card = &project_cards(&success)[0];
    assert_eq!(card.title, "✓ Write · 42 bytes");
    assert_eq!(card.body, "/tmp/resolved.txt");
    assert!(!card.body.contains("42 bytes"));
    assert!(!success.transcript_visual_text().contains("secret content"));

    let failed = write_card_state(
        "write-failed",
        ActivityStatus::Failed,
        serde_json::json!({"path":"fallback.txt"}),
        serde_json::json!({"path":"/tmp/should-not-win.txt", "bytes":999}),
        "\npermission denied\ntrace must not render",
    );
    let card = &project_cards(&failed)[0];
    assert_eq!(card.title, "✗ Write");
    assert_eq!(card.body, "fallback.txt\npermission denied");
    assert!(!card.body.contains("should-not-win"));
    assert!(!card.body.contains("trace must not render"));

    let canceled = write_card_state(
        "write-canceled",
        ActivityStatus::Canceled,
        serde_json::json!({"path":"cancelled.txt"}),
        serde_json::json!({}),
        "ignored output",
    );
    let card = &project_cards(&canceled)[0];
    assert_eq!(card.status, TranscriptCardStatus::Canceled);
    assert_eq!(card.title, "✗ Write · canceled");
    assert_eq!(card.body, "cancelled.txt\nCanceled before completion");

    let runtime_canceled = write_card_state(
        "write-runtime-canceled",
        ActivityStatus::Failed,
        serde_json::json!({"path":"runtime-cancelled.txt"}),
        serde_json::json!({}),
        "prompt canceled",
    );
    let card = &project_cards(&runtime_canceled)[0];
    assert_eq!(card.status, TranscriptCardStatus::Canceled);
    assert_eq!(card.title, "✗ Write · canceled");
    assert_eq!(
        card.body,
        "runtime-cancelled.txt\nCanceled before completion"
    );

    let unsafe_state = write_card_state(
        "write-safe",
        ActivityStatus::Success,
        serde_json::json!({"path":"relative.txt", "content":"Bearer content-secret"}),
        serde_json::json!({"path":"/tmp/token=path-secret\u{1b}[2m.txt", "bytes":1}),
        "ignored",
    );
    let card = &project_cards(&unsafe_state)[0];
    assert!(card.body.contains("<redacted>"));
    assert!(!card.body.contains("path-secret"));
    assert!(!card.body.contains('\u{1b}'));

    let long_path = format!("/tmp/{}.txt", "a".repeat(300));
    let long_state = write_card_state(
        "write-long-path",
        ActivityStatus::Success,
        serde_json::json!({"path":"relative.txt", "content":"Bearer content-secret"}),
        serde_json::json!({"path":long_path, "bytes":1}),
        "ignored",
    );
    let card = &project_cards(&long_state)[0];
    assert!(UnicodeWidthStr::width(card.body.as_str()) <= PREVIEW_LINE_MAX_DISPLAY_WIDTH);
    assert!(card.body.ends_with("… [truncated]"));
    let unicode_state = write_card_state(
        "write-unicode",
        ActivityStatus::Success,
        serde_json::json!({"path":"relative.txt", "content":"hidden"}),
        serde_json::json!({"path":"/tmp/界面.txt", "bytes":1}),
        "ignored",
    );
    assert!(visual_text_for_width(&unicode_state, 12).contains("/tmp/界面.txt"));

    for width in [1, 2, 3, 12, CARD_LAYOUT_MIN_WIDTH, 80] {
        let lines = visual_lines(&long_state, width);
        assert!(lines.iter().all(|line| {
            UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
        }));
        let copied = visual_text_for_width(&long_state, width);
        assert!(copied.contains("Write"));
        assert!(!copied.contains("content-secret"));
        assert!(!copied.contains('\u{1b}'));
    }
}

fn list_files_card_state(
    id: &str,
    status: ActivityStatus,
    params: serde_json::Value,
    metadata: serde_json::Value,
    output: &str,
) -> MissionControlState {
    let mut state = MissionControlState::default();
    let id = ActivityId::new(id);
    state.transcript.push_back(format!(
        "tool: {} list_files",
        status_mark(transcript_status_from_activity(status))
    ));
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: "list_files".into(),
        },
    );
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id,
        detail: crate::output::ToolActivityDetail {
            tool_name: "list_files".into(),
            label: "list_files".into(),
            params,
            metadata,
            status,
            output: output.into(),
            applied_diff: None,
        },
    });
    state
}

#[test]
fn list_files_card_projects_running_modes_and_empty_success() {
    let files = list_files_card_state(
        "list-running-files",
        ActivityStatus::Running,
        serde_json::json!({"path":"src"}),
        serde_json::json!({}),
        "",
    );
    let card = &project_cards(&files)[0];
    assert_eq!(card.title, "⟳ List Files");
    assert_eq!(card.body, "src");
    assert!(card.metadata.is_empty());

    let mixed = list_files_card_state(
        "list-running-mixed",
        ActivityStatus::Running,
        serde_json::json!({"path":"src","include_directories":true}),
        serde_json::json!({}),
        "",
    );
    assert_eq!(project_cards(&mixed)[0].body, "src\ninclude directories");

    let empty = list_files_card_state(
        "list-empty",
        ActivityStatus::Success,
        serde_json::json!({"path":"."}),
        serde_json::json!({"files":0,"directories":0}),
        "",
    );
    let card = &project_cards(&empty)[0];
    assert_eq!(card.title, "✓ List Files · 0 files");
    assert_eq!(card.body, ".\n0 entries");

    let unknown_empty = list_files_card_state(
        "list-unknown-empty",
        ActivityStatus::Success,
        serde_json::json!({"path":"unknown"}),
        serde_json::json!({}),
        "",
    );
    let card = &project_cards(&unknown_empty)[0];
    assert_eq!(card.title, "✓ List Files");
    assert_eq!(card.body, "unknown");

    let unknown_nonempty = list_files_card_state(
        "list-unknown-nonempty",
        ActivityStatus::Success,
        serde_json::json!({"path":"unknown"}),
        serde_json::json!({}),
        "visible.txt",
    );
    let card = &project_cards(&unknown_nonempty)[0];
    assert_eq!(card.title, "✓ List Files");
    assert_eq!(card.body, "unknown\nvisible.txt");
}

#[test]
fn list_files_card_uses_paths_and_metadata_contract() {
    let success = list_files_card_state(
        "list-success",
        ActivityStatus::Success,
        serde_json::json!({"path":"request","include_directories":false}),
        serde_json::json!({"path":"resolved","files":2,"directories":1}),
        "a.txt\nb.txt\ndir",
    );
    let card = &project_cards(&success)[0];
    assert_eq!(card.title, "✓ List Files · 3 entries");
    assert_eq!(card.body, "resolved\na.txt\nb.txt\ndir");
    assert!(card.metadata.is_empty());

    let metadata_mixed = list_files_card_state(
        "list-metadata-mixed",
        ActivityStatus::Success,
        serde_json::json!({"path":"request"}),
        serde_json::json!({"path":"resolved","files":2,"directories":3}),
        "file\ndir",
    );
    assert_eq!(
        project_cards(&metadata_mixed)[0].title,
        "✓ List Files · 5 entries"
    );

    let fallback = list_files_card_state(
        "list-fallback",
        ActivityStatus::Success,
        serde_json::json!({"path":"request"}),
        serde_json::json!({"files":1,"directories":0}),
        "file",
    );
    let card = &project_cards(&fallback)[0];
    assert_eq!(card.title, "✓ List Files · 1 file");
    assert_eq!(card.body, "request\nfile");

    let default_path = list_files_card_state(
        "list-default-path",
        ActivityStatus::Success,
        serde_json::json!({}),
        serde_json::json!({"files":1,"directories":0}),
        "file",
    );
    assert_eq!(project_cards(&default_path)[0].body, ".\nfile");
}

#[test]
fn list_files_card_bounds_preview_truncation_and_untrusted_text() {
    let output_secret = "list-files-output-secret";
    let path_secret = "list-files-path-secret";
    let long_path = format!(
        "界/token={path_secret}/{}\u{1b}[31m",
        "very-long-path/".repeat(30)
    );
    let state = list_files_card_state(
        "list-bounded",
        ActivityStatus::Success,
        serde_json::json!({"path":long_path,"include_directories":true}),
        serde_json::json!({"files":998,"directories":2,"truncated":true}),
        &format!("one\nauthorization: Bearer {output_secret}\u{1b}[31m\nthree\nfour\nfive"),
    );
    let card = &project_cards(&state)[0];
    assert_eq!(card.title, "✓ List Files · 1000 entries returned");
    assert!(card.body.contains("… preview limited to 4 lines"));
    assert!(card.body.contains("… output capped at 1000 entries"));
    assert!(card.body.contains("<redacted>"));
    assert!(!card.body.contains("five"));
    assert!(!card.body.contains(output_secret));
    assert!(!card.body.contains(path_secret));
    assert!(!card.body.contains('\u{1b}'));
    assert!(
        card.body
            .lines()
            .all(|line| { UnicodeWidthStr::width(line) <= PREVIEW_LINE_MAX_DISPLAY_WIDTH })
    );

    let unknown_count = list_files_card_state(
        "list-truncated-unknown-count",
        ActivityStatus::Success,
        serde_json::json!({"path":"."}),
        serde_json::json!({"truncated":true}),
        "visible.txt",
    );
    let card = &project_cards(&unknown_count)[0];
    assert_eq!(card.title, "✓ List Files · entries returned");
    assert!(card.body.ends_with("… output capped at 1000 entries"));
}

#[test]
fn list_files_card_failed_and_canceled_paths_are_safe_and_recover() {
    let failed = list_files_card_state(
        "list-failed",
        ActivityStatus::Failed,
        serde_json::json!({"path":"params-path"}),
        serde_json::json!({"path":"metadata-path"}),
        "authorization: Bearer list-files-secret\u{1b}[2J\nsecond line",
    );
    let card = &project_cards(&failed)[0];
    assert_eq!(card.title, "✗ List Files");
    assert_eq!(
        card.body, "params-path\nauthorization: <redacted> <redacted>",
        "body={:?}",
        card.body
    );

    for (status, output) in [
        (ActivityStatus::Canceled, "partial output"),
        (ActivityStatus::Failed, "prompt canceled"),
    ] {
        let state = list_files_card_state(
            &format!("list-canceled-{status:?}"),
            status,
            serde_json::json!({"path":"cancel-path"}),
            serde_json::json!({"outcome":"canceled"}),
            output,
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.status, TranscriptCardStatus::Canceled);
        assert_eq!(card.title, "✗ List Files · canceled");
        assert_eq!(card.body, "cancel-path\nCanceled before completion");
    }
}

#[test]
fn list_files_card_visual_copy_is_bounded_at_tiny_widths() {
    let state = list_files_card_state(
        "list-visual",
        ActivityStatus::Success,
        serde_json::json!({"path":"visual"}),
        serde_json::json!({"files":1}),
        "entry",
    );
    for width in [1, 2, 3, 12, CARD_LAYOUT_MIN_WIDTH, 80] {
        let lines = visual_lines(&state, width);
        assert!(
            lines.iter().all(|line| {
                UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
            }),
            "width {width}"
        );
        let copied = visual_text_for_width(&state, width);
        assert!(copied.contains("List Files"), "width {width}: {copied:?}");
        assert!(copied.contains("visual"), "width {width}: {copied:?}");
        assert!(copied.contains("entry"), "width {width}: {copied:?}");
    }
    let unicode = list_files_card_state(
        "list-visual-unicode",
        ActivityStatus::Success,
        serde_json::json!({"path":"visual/界"}),
        serde_json::json!({"files":1}),
        "entry-界",
    );
    let copied = visual_text_for_width(&unicode, 12);
    assert!(copied.contains("visual/界"));
    assert!(copied.contains("entry-界"));
}

fn repo_map_card_state(
    id: &str,
    status: ActivityStatus,
    params: serde_json::Value,
    metadata: serde_json::Value,
    output: &str,
) -> MissionControlState {
    let mut state = MissionControlState::default();
    let id = ActivityId::new(id);
    state.transcript.push_back(format!(
        "tool: {} repo_map",
        status_mark(transcript_status_from_activity(status))
    ));
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: "repo_map".into(),
        },
    );
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id,
        detail: crate::output::ToolActivityDetail {
            tool_name: "repo_map".into(),
            label: "repo_map".into(),
            params,
            metadata,
            status,
            output: output.into(),
            applied_diff: None,
        },
    });
    state
}

#[test]
fn repo_map_card_projects_state_stats_and_preview_limit() {
    let running = repo_map_card_state(
        "repo-map-running",
        ActivityStatus::Running,
        serde_json::json!({"path":"src", "query":"needle", "maxTokens":99}),
        serde_json::json!({}),
        "",
    );
    let card = &project_cards(&running)[0];
    assert_eq!(card.role, TranscriptCardRole::RepoMap);
    assert_eq!(card.title, "⟳ Repo Map");
    assert_eq!(card.body, "in src\nquery \"needle\"\n99 token budget");
    assert!(card.metadata.is_empty());

    let default_running = repo_map_card_state(
        "repo-map-running-default",
        ActivityStatus::Running,
        serde_json::json!({}),
        serde_json::json!({}),
        "",
    );
    assert_eq!(project_cards(&default_running)[0].body, "in .");

    let success = repo_map_card_state(
        "repo-map-success",
        ActivityStatus::Success,
        serde_json::json!({"path":"param", "query":"params win", "maxTokens":99}),
        serde_json::json!({"path":"metadata", "query":"metadata loses", "max_tokens":123,
            "files_scanned":1, "files_parsed":1, "symbols":1, "references":2,
            "languages":["Rust", "TypeScript", "Go", "Python", "Ruby"]}),
        "one\ntwo\nthree\nfour\nfive",
    );
    let card = &project_cards(&success)[0];
    assert_eq!(card.title, "✓ Repo Map");
    assert!(card.metadata.is_empty());
    assert!(card.body.contains("in metadata"));
    assert!(card.body.contains("query \"params win\""));
    assert!(card.body.contains("123 token budget"));
    assert!(
        card.body
            .contains("1 scanned · 1 parsed · 1 symbol · 2 references"),
        "{}",
        card.body
    );
    assert!(
        card.body
            .contains("languages Rust, TypeScript, Go, Python, Ruby")
    );
    assert!(card.body.contains("four\n… preview limited to 4 lines"));
    assert!(!card.body.contains("five"));
}

#[test]
fn repo_map_card_defaults_and_truncation_reasons() {
    let state = repo_map_card_state(
        "repo-map-default",
        ActivityStatus::Success,
        serde_json::json!({}),
        serde_json::json!({}),
        "",
    );
    assert_eq!(project_cards(&state)[0].body, "in .");
    for (reason, suffix) in [
        ("file_count", ": file count limit"),
        ("output_bytes", ": output limit"),
        ("unknown", ""),
    ] {
        let state = repo_map_card_state(
            "repo-map-truncated",
            ActivityStatus::Success,
            serde_json::json!({}),
            serde_json::json!({"truncated":true,"limit_reason":reason}),
            "",
        );
        assert_eq!(
            project_cards(&state)[0].body,
            format!("in .\n… map incomplete{suffix}")
        );
    }
}

#[test]
fn repo_map_card_failures_cancellation_and_redaction() {
    let failed = repo_map_card_state(
        "repo-map-failed",
        ActivityStatus::Failed,
        serde_json::json!({"path":"param-path", "maxTokens":7}),
        serde_json::json!({"path":"metadata-path"}),
        "authorization: Bearer repo-map-secret\nsecond error",
    );
    let card = &project_cards(&failed)[0];
    assert_eq!(
        card.body,
        "in param-path\n7 token budget\nauthorization: <redacted> <redacted>"
    );
    for (status, output) in [
        (ActivityStatus::Canceled, "partial output"),
        (ActivityStatus::Failed, "prompt canceled"),
    ] {
        let state = repo_map_card_state(
            "repo-map-canceled",
            status,
            serde_json::json!({"path":"cancel-path"}),
            serde_json::json!({}),
            output,
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.status, TranscriptCardStatus::Canceled);
        assert_eq!(card.title, "✗ Repo Map · canceled");
        assert_eq!(card.body, "in cancel-path\nCanceled before completion");
    }

    let failed_with_cancel_line = repo_map_card_state(
        "repo-map-failed-with-cancel-line",
        ActivityStatus::Failed,
        serde_json::json!({"path":"failed-path"}),
        serde_json::json!({}),
        "repository scan failed\nprompt canceled",
    );
    let card = &project_cards(&failed_with_cancel_line)[0];
    assert_eq!(card.status, TranscriptCardStatus::Failed);
    assert_eq!(card.title, "✗ Repo Map");
    assert_eq!(card.body, "in failed-path\nrepository scan failed");
    let state = repo_map_card_state(
        "repo-map-safe",
        ActivityStatus::Success,
        serde_json::json!({"path":"path=token=repo-map-secret\u{1b}[31m", "query":"authorization: Bearer repo-map-secret\nforged"}),
        serde_json::json!({"languages":["authorization: Bearer repo-map-secret\u{1b}]0;hidden\u{7}"]}),
        "authorization: Bearer repo-map-secret\u{1b}[2J",
    );
    let card = &project_cards(&state)[0];
    assert!(!card.body.contains("repo-map-secret"));
    assert!(!card.body.contains('\u{1b}'));
    for line in card.body.lines() {
        assert!(
            UnicodeWidthStr::width(line) <= PREVIEW_LINE_MAX_DISPLAY_WIDTH,
            "{line:?}"
        );
    }

    let long = "界".repeat(PREVIEW_LINE_MAX_DISPLAY_WIDTH);
    let state = repo_map_card_state(
        "repo-map-long-unicode",
        ActivityStatus::Success,
        serde_json::json!({"path":long, "query":long}),
        serde_json::json!({"languages":[long]}),
        &long,
    );
    assert!(
        project_cards(&state)[0]
            .body
            .lines()
            .all(|line| UnicodeWidthStr::width(line) <= PREVIEW_LINE_MAX_DISPLAY_WIDTH)
    );
}

#[test]
fn repo_map_card_visual_copy_is_bounded_and_dedicated() {
    let state = repo_map_card_state(
        "repo-map-header",
        ActivityStatus::Success,
        serde_json::json!({"path":"src/λ"}),
        serde_json::json!({"languages":["Rust"]}),
        "ok",
    );
    let rendered = state.transcript_visual_text();
    assert!(rendered.starts_with("✓ Repo Map"), "{rendered}");
    assert!(!rendered.contains("🔧Tool:"));
    for width in [1, 2, 3, 12, CARD_LAYOUT_MIN_WIDTH, 80] {
        let lines = visual_lines(&state, width);
        assert!(lines.iter().all(
            |line| UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
        ));
        let copied = visual_text_for_width(&state, width);
        assert!(copied.contains("Repo Map"));
        assert!(copied.contains("src/λ"));
        assert!(copied.contains("ok"));
    }
}
