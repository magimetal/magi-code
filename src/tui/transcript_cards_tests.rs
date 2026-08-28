use super::*;
use crate::output::{ActivityEvent, ActivityKind, ActivityMetadata, ActivityStatus, OutputEvent};
use crate::tui::theme::MissionControlTheme;
use ratatui::style::Modifier;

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

fn browser_card_state(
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
        "tool: {} browser",
        status_mark(transcript_status_from_activity(status))
    ));
    state.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: tool_name.into(),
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

#[test]
fn browser_cards_route_only_canonical_name_and_cover_action_contexts() {
    for tool_name in ["Browser", "browser-tool"] {
        let state = browser_card_state(
            tool_name,
            tool_name,
            ActivityStatus::Success,
            serde_json::json!({"command":"open https://example.test/private"}),
            serde_json::json!({}),
            "",
        );
        assert_eq!(project_cards(&state)[0].role, TranscriptCardRole::Tool);
    }
    let cases = [
        (
            "open https://user:pass@example.test/path?q=secret#frag",
            "Browser • Open",
            "https://example.test",
        ),
        ("snapshot", "Browser • Snapshot", "page"),
        ("snapshot -i", "Browser • Snapshot", "interactive"),
        ("click @e12", "Browser • Click", "@e12"),
        ("fill @e12 secret", "Browser • Fill", "@e12 · text hidden"),
        ("type @e12 secret", "Browser • Type", "@e12 · text hidden"),
        (
            "select @e12 secret",
            "Browser • Select",
            "@e12 · value hidden",
        ),
        ("press Enter", "Browser • Press", "mode headless"),
        ("scroll down", "Browser • Scroll", "down 500px"),
        ("scroll left 12", "Browser • Scroll", "left 12px"),
        ("get title", "Browser • Get", "title"),
        ("get text @e12", "Browser • Get", "text @e12"),
        ("wait 25", "Browser • Wait", "25ms"),
        ("wait @e12", "Browser • Wait", "@e12"),
        ("screenshot", "Browser • Screenshot", "viewport"),
        ("screenshot --full", "Browser • Screenshot", "full-page"),
        ("close", "Browser • Close", "browser"),
    ];
    for (index, (command, title, context)) in cases.into_iter().enumerate() {
        let state = browser_card_state(
            &format!("browser-action-{index}"),
            "browser",
            ActivityStatus::Success,
            serde_json::json!({"command":command}),
            serde_json::json!({}),
            "raw output must not render",
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.role, TranscriptCardRole::Browser);
        assert_eq!(card.title, title, "{command}: body={:?}", card.body);
        assert!(card.body.contains(context), "{command}: {}", card.body);
        assert!(card.metadata.is_empty());
        assert!(!card.body.contains("secret"));
        assert!(!card.body.contains("raw output"));
    }
}

#[test]
fn browser_cards_project_lifecycle_and_failure_reasons() {
    let running = browser_card_state(
        "browser-running",
        "browser",
        ActivityStatus::Running,
        serde_json::json!({"command":"open https://example.test"}),
        serde_json::json!({}),
        "",
    );
    assert_eq!(project_cards(&running)[0].title, "Browser • Open");
    let success = browser_card_state(
        "browser-success",
        "browser",
        ActivityStatus::Success,
        serde_json::json!({"command":"open https://example.test"}),
        serde_json::json!({}),
        "ignored output",
    );
    assert_eq!(project_cards(&success)[0].title, "Browser • Open");
    for (id, metadata, output, title, reason) in [
        (
            "exit",
            serde_json::json!({"exit_code":7}),
            "failure",
            "Browser • Click",
            "exit code 7",
        ),
        (
            "timeout",
            serde_json::json!({"timed_out":true}),
            "partial",
            "Browser • Click • timed out",
            "browser command timed out",
        ),
        (
            "truncated",
            serde_json::json!({"truncated":true}),
            "partial",
            "Browser • Click • output truncated",
            "browser output exceeded limits",
        ),
        (
            "missing",
            serde_json::json!({}),
            "dev-browser is not installed",
            "Browser • Click",
            "Install dev-browser to continue",
        ),
        (
            "cleanup",
            serde_json::json!({"cleanup_warning":"leftover"}),
            "failure",
            "Browser • Click",
            "browser cleanup incomplete",
        ),
    ] {
        let state = browser_card_state(
            id,
            "browser",
            ActivityStatus::Failed,
            serde_json::json!({"command":"click @e1"}),
            metadata,
            output,
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.title, title);
        assert!(card.body.contains(reason), "{}", card.body);
    }
}

#[test]
fn browser_cleanup_warning_overrides_legacy_success_but_not_cancel() {
    let failed = browser_card_state(
        "browser-legacy-cleanup",
        "browser",
        ActivityStatus::Success,
        serde_json::json!({"command":"click @e1"}),
        serde_json::json!({"cleanup_warning":"leftover temp script"}),
        "ok",
    );
    let card = &project_cards(&failed)[0];
    assert_eq!(card.status, TranscriptCardStatus::Failed);
    assert_eq!(card.title, "Browser • Click");
    assert!(card.body.contains("browser cleanup incomplete"));

    let canceled = browser_card_state(
        "browser-canceled-cleanup",
        "browser",
        ActivityStatus::Canceled,
        serde_json::json!({"command":"click @e1"}),
        serde_json::json!({"cleanup_warning":"leftover temp script"}),
        "prompt canceled\ncleanup pending",
    );
    assert_eq!(
        project_cards(&canceled)[0].status,
        TranscriptCardStatus::Canceled
    );
}

#[test]
fn browser_cleanup_failure_reason_does_not_use_zero_exit_or_duplicate_cleanup() {
    let cleanup_only = browser_card_state(
        "browser-cleanup-only",
        "browser",
        ActivityStatus::Failed,
        serde_json::json!({"command":"click @e1"}),
        serde_json::json!({"cleanup_warning":"leftover temp script", "exit_code":0}),
        "ok",
    );
    let cleanup_body = &project_cards(&cleanup_only)[0].body;
    assert_eq!(
        cleanup_body.matches("browser cleanup incomplete").count(),
        1
    );
    assert!(!cleanup_body.contains("exit code 0"));

    let nonzero = browser_card_state(
        "browser-cleanup-secondary",
        "browser",
        ActivityStatus::Failed,
        serde_json::json!({"command":"click @e1"}),
        serde_json::json!({"cleanup_warning":"leftover temp script", "exit_code":7}),
        "failed",
    );
    let nonzero_body = &project_cards(&nonzero)[0].body;
    assert!(nonzero_body.contains("exit code 7"));
    assert!(nonzero_body.contains("browser cleanup incomplete"));
}

#[test]
fn browser_success_prompt_canceled_output_stays_success_even_multiline() {
    for output in ["prompt canceled", "browser output\nprompt canceled"] {
        let state = browser_card_state(
            "browser-success-cancel-text",
            "browser",
            ActivityStatus::Success,
            serde_json::json!({"command":"snapshot"}),
            serde_json::json!({}),
            output,
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.status, TranscriptCardStatus::Success);
        assert_eq!(card.title, "Browser • Snapshot");
    }
}

#[test]
fn browser_cards_distinguish_explicit_and_prompt_cancellation() {
    let explicit = browser_card_state(
        "browser-explicit-cancel",
        "browser",
        ActivityStatus::Canceled,
        serde_json::json!({"command":"close"}),
        serde_json::json!({}),
        "partial",
    );
    assert_eq!(
        project_cards(&explicit)[0].title,
        "Browser • Close • canceled"
    );
    let fallback = browser_card_state(
        "browser-fallback-cancel",
        "browser",
        ActivityStatus::Failed,
        serde_json::json!({"command":"close"}),
        serde_json::json!({}),
        "prompt canceled",
    );
    assert_eq!(
        project_cards(&fallback)[0].status,
        TranscriptCardStatus::Canceled
    );

    let multiline = browser_card_state(
        "browser-multiline-failure",
        "browser",
        ActivityStatus::Failed,
        serde_json::json!({"command":"close"}),
        serde_json::json!({}),
        "real failure\nprompt canceled",
    );
    assert_eq!(
        project_cards(&multiline)[0].status,
        TranscriptCardStatus::Failed
    );
}

#[test]
fn browser_copy_hides_sensitive_action_and_generic_envelope() {
    let state = browser_card_state(
        "browser-copy-secret",
        "browser",
        ActivityStatus::Success,
        serde_json::json!({"command":"fill @e1 super-secret"}),
        serde_json::json!({}),
        "super-secret",
    );
    let copied = visual_text_for_width(&state, CARD_LAYOUT_MIN_WIDTH);
    assert!(copied.contains("Browser • Fill"));
    assert!(copied.contains("text hidden"));
    assert!(!copied.contains("super-secret"));
    assert!(!copied.contains("OUTPUT:"));
}

#[test]
fn browser_metadata_action_fallback_is_title_cased_and_unsupported_is_generic() {
    let supported = browser_card_state(
        "browser-action-fallback",
        "browser",
        ActivityStatus::Success,
        serde_json::json!({}),
        serde_json::json!({"action":"snapshot"}),
        "",
    );
    assert_eq!(project_cards(&supported)[0].title, "Browser • Snapshot");
    let unsupported = browser_card_state(
        "browser-action-unsupported",
        "browser",
        ActivityStatus::Success,
        serde_json::json!({}),
        serde_json::json!({"action":"launch"}),
        "",
    );
    assert_eq!(project_cards(&unsupported)[0].title, "Browser");
}

#[test]
fn browser_cards_use_safe_metadata_precedence_and_hide_transport_values() {
    let state = browser_card_state(
        "browser-meta",
        "browser",
        ActivityStatus::Running,
        serde_json::json!({"command":"open https://example.test", "mode":"headed", "ignoreHttpsErrors":true, "connectUrl":"secret-param"}),
        serde_json::json!({"mode":"connect", "ignore_https_errors":false, "connect_url":"secret-meta"}),
        "",
    );
    let card = &project_cards(&state)[0];
    assert!(card.body.contains("mode connect"));
    assert!(!card.body.contains("secret-param"));
    assert!(!card.body.contains("secret-meta"));
    let fallback = browser_card_state(
        "browser-param-fallback",
        "browser",
        ActivityStatus::Running,
        serde_json::json!({"command":"open https://example.test", "mode":"headed", "ignoreHttpsErrors":true}),
        serde_json::json!({}),
        "",
    );
    assert!(project_cards(&fallback)[0].body.contains("mode headed"));
    assert!(
        project_cards(&fallback)[0]
            .body
            .contains("HTTPS errors ignored")
    );
}

#[test]
fn browser_cards_keep_only_successful_screenshot_path_and_bound_rows() {
    let secret = "browser-card-secret";
    let long = "界".repeat(PREVIEW_LINE_MAX_DISPLAY_WIDTH);
    let success = browser_card_state(
        "browser-shot",
        "browser",
        ActivityStatus::Success,
        serde_json::json!({"command":"screenshot"}),
        serde_json::json!({"screenshot_path":"/tmp/screenshot.png", "bytes":999}),
        &format!("raw snapshot {secret}\n{long}"),
    );
    let card = &project_cards(&success)[0];
    assert!(card.body.contains("saved /tmp/screenshot.png"));
    assert!(!card.body.contains('\u{1b}'));
    assert!(
        card.body
            .lines()
            .all(|line| UnicodeWidthStr::width(line) <= PREVIEW_LINE_MAX_DISPLAY_WIDTH)
    );
    let failed = browser_card_state(
        "browser-shot-failed",
        "browser",
        ActivityStatus::Failed,
        serde_json::json!({"command":"screenshot"}),
        serde_json::json!({"screenshot_path":"/tmp/hidden.png", "bytes":999}),
        "raw snapshot and screenshot bytes",
    );
    assert!(!project_cards(&failed)[0].body.contains("saved"));
    assert!(!project_cards(&failed)[0].body.contains("hidden.png"));
    for width in [1, 2, 3, 12, CARD_LAYOUT_MIN_WIDTH, 80] {
        let state = browser_card_state(
            &format!("browser-width-{width}"),
            "browser",
            ActivityStatus::Success,
            serde_json::json!({"command":"open https://safe.test"}),
            serde_json::json!({}),
            "safe output",
        );
        let lines = visual_lines(&state, width);
        assert!(lines.iter().all(
            |line| UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
        ));
        let visual = state.transcript_visual_text();
        assert!(!visual.contains("Tool:"));
        let copied = visual_text_for_width(&state, width);
        assert!(copied.contains("Browser"));
        assert!(copied.contains("safe.test"));
        assert!(copied.contains("mode headless"));
    }
}

#[test]
fn transcript_has_exactly_one_padding_row_below_the_last_card() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "last card".to_string(),
    });
    let width = 24;

    let lines = visual_lines(&state, width);
    let bottom_padding = lines.last().expect("bottom padding row");
    assert!(line_text(&bottom_padding.line).trim().is_empty());
    assert!(!bottom_padding.copyable);
    assert!(
        bottom_padding
            .line
            .spans
            .iter()
            .all(|span| span.style.bg == Some(state.theme.surface_background()))
    );

    let card_bottom = lines
        .get(lines.len().saturating_sub(2))
        .expect("last card bottom row");
    assert!(
        card_bottom
            .line
            .spans
            .iter()
            .all(|span| span.style.bg == Some(state.theme.surface_panel()))
    );

    let visible = visible_scrollback_visual_lines(&state, width, 50, 0);
    assert_eq!(visible.scroll_offset, 0);
    assert_eq!(visible.lines.len(), lines.len());
    assert!(
        visible
            .lines
            .last()
            .is_some_and(|line| !line.copyable && line_text(&line.line).trim().is_empty())
    );
}

#[test]
fn browser_card_cache_refreshes_running_to_success() {
    let mut state = browser_card_state(
        "browser-refresh",
        "browser",
        ActivityStatus::Running,
        serde_json::json!({"command":"open https://pending.test"}),
        serde_json::json!({}),
        "",
    );
    assert_eq!(project_cards(&state)[0].title, "Browser • Open");
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id: ActivityId::new("browser-refresh"),
        detail: crate::output::ToolActivityDetail {
            tool_name: "browser".into(),
            label: "browser".into(),
            params: serde_json::json!({"command":"screenshot --full"}),
            metadata: serde_json::json!({"screenshot_path":"/tmp/ready.png"}),
            status: ActivityStatus::Success,
            output: "ready".into(),
            applied_diff: None,
        },
    });
    let card = &project_cards(&state)[0];
    assert_eq!(card.title, "Browser • Screenshot");
    assert_eq!(
        card.body, "full-page\nmode headless\nsaved /tmp/ready.png",
        "{}",
        card.body
    );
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
    assert_eq!(card.title, "AST Grep • 1 match returned");
    assert_eq!(
        card.body,
        "\"$F($$$)\"\nin src\nlanguage rust\nrewrite \"$F($$$)\"\nlimit 7\none\ntwo\nthree\nfour\n… preview limited to 4 lines\n… output truncated"
    );

    for (count, title) in [
        (0, "AST Grep • 0 matches"),
        (1, "AST Grep • 1 match"),
        (2, "AST Grep • 2 matches"),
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
    assert_eq!(project_cards(&missing)[0].title, "AST Grep");

    let generic_truncation = ast_grep_card_state(
        "ast-grep-generic-truncation",
        ActivityStatus::Success,
        serde_json::json!({"pattern":"x"}),
        serde_json::json!({"matches_returned":2,"truncated":true}),
        "one\ntwo",
    );
    let card = &project_cards(&generic_truncation)[0];
    assert_eq!(card.title, "AST Grep • 2 matches returned");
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
    assert_eq!(project_cards(&timeout)[0].title, "AST Grep • timed out");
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
    assert!(!visual.contains("Tool:"));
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
    assert_eq!(card.title, "View Image");
    assert_eq!(card.metadata, vec!["images/pending.png"]);
    assert!(card.body.is_empty());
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
            "prompt_chars":14,
            "truncated":true
        }),
        "line one\nline two\nline three\nline four\nline five\nline six",
    );
    let card = &project_cards(&success)[0];
    assert_eq!(card.title, "View Image");
    assert_eq!(
        card.metadata,
        vec![
            "/tmp/resolved.png",
            "provider openai",
            "model vision-model",
            "1234 bytes",
            "prompt 14 chars",
            "response truncated",
        ]
    );
    assert!(!visual_text(&success).contains("private prompt"));
}

#[test]
fn view_image_card_bounds_failures_and_sanitizes_untrusted_text() {
    let secret = "view-image-secret-value";
    for (status, title) in [
        (ActivityStatus::Failed, "View Image"),
        (ActivityStatus::Canceled, "View Image • canceled"),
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
    }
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
    assert_eq!(card.title, "Hash Edit");
    assert_eq!(
        card.body,
        "Update a.rs\nMove b.rs → moved.rs\nDelete c.rs\nUpdate d.rs\n… 1 more files"
    );
    for hidden in ["A1B2", "SWAP", "secret payload", "input_bytes", "Tool:"] {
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
    assert_eq!(card.title, "Hash Edit • +3 −3");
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
            "Hash Edit • moved",
            "Moved a.rs → b.rs",
        ),
        (
            "move-edit",
            serde_json::json!({"outcome":"success","added":2,"removed":1,"files":[{"path":"a.rs","destination":"b.rs","operation":"move","status":"committed"}]}),
            "Hash Edit • moved • +2 −1",
            "Moved a.rs → b.rs",
        ),
        (
            "delete",
            serde_json::json!({"outcome":"success","added":0,"removed":3,"files":[{"path":"old.rs","destination":null,"operation":"delete","status":"committed"}]}),
            "Hash Edit • deleted • −3",
            "Deleted old.rs",
        ),
        (
            "noop",
            serde_json::json!({"outcome":"success","added":0,"removed":0,"files":[{"path":"same.rs","destination":null,"operation":"noop","status":"committed"}]}),
            "Hash Edit • no changes",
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
        "Hash Edit • 2 files • no changes"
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
    assert_eq!(card.title, "Hash Edit • stale tag");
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
    assert_eq!(card.title, "Hash Edit • partial 1/3");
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
    assert_eq!(card.title, "Hash Edit • partial 1/2");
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
    assert_eq!(card.title, "Hash Edit • canceled");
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
    assert_eq!(card.title, "Hash Edit");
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
        assert!(!copied.contains("Tool:"));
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
    assert_eq!(card.title, "Find");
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
    assert_eq!(card.title, "Find • 1 path");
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
    assert_eq!(project_cards(&zero)[0].title, "Find • 0 paths");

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
    assert_eq!(card.title, "Find");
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
    assert_eq!(card.title, "Find • canceled");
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
    assert_eq!(card.title, "Find • 5 paths returned");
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
    assert_eq!(card.title, "Find • 1 path");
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
    for envelope in ["Tool:", "STATUS:", "QUERY:", "PATH:", "OUTPUT:"] {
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
    assert!(state.transcript_visual_text().contains("✓ Tool • ast-grep"));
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
    assert_eq!(card.title, "Code Search • 1 result");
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
    assert_eq!(card.title, "Web Search • 2 results returned");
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
    assert_eq!(project_cards(&partial)[0].title, "Web Search • 1 result");
    assert!(
        project_cards(&partial)[0]
            .body
            .ends_with("… some queries rate limited")
    );

    for (metadata, title) in [
        (
            serde_json::json!({"timed_out":true}),
            "Code Search • timed out",
        ),
        (
            serde_json::json!({"rate_limited":true}),
            "Code Search • rate limited",
        ),
        (
            serde_json::json!({"timed_out":true,"rate_limited":true}),
            "Code Search • timed out",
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
            "Code Search • canceled",
            "\"cancellation query\"\ncanceled",
        ),
        (
            "web_search",
            serde_json::json!({"queries":["rust cancellation", "second query"]}),
            TranscriptCardRole::WebSearch,
            "Web Search • canceled",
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
    assert_eq!(project_cards(&canceled)[0].title, "Code Search • canceled");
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
            &format!("authorization: Bearer {secret}\u{1b}[31m\n{long}"),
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
            assert!(!copied.contains("Tool:"));
        }
    }

    let failed = search_card_state(
        "search-error",
        "code_search",
        ActivityStatus::Failed,
        serde_json::json!({"query":"x"}),
        serde_json::json!({}),
        &format!("authorization: Bearer {secret}\u{1b}[2J {long}"),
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
    assert_eq!(project_cards(&state)[0].title, "Web Search");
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
    assert_eq!(project_cards(&state)[0].title, "Web Search • 1 result");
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
    assert_eq!(card.title, "Web Search");
    assert_eq!(card.body, "\"界\"");
    let missing = search_card_state(
        "code-missing-count",
        "code_search",
        ActivityStatus::Success,
        serde_json::json!({"query":"x"}),
        serde_json::json!({}),
        "safe",
    );
    assert_eq!(project_cards(&missing)[0].title, "Code Search");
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
    assert_eq!(card.title, "Grep");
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
    assert_eq!(card.title, "Grep • 2 matches");
    assert_eq!(
        card.body,
        "\"ToolActivityDetail\"\nin src/\nsrc/a.rs:1:ToolActivityDetail\nsrc/b.rs:2:ToolActivityDetail"
    );
    let visual = success.transcript_visual_text();
    assert!(!visual.contains("Tool:"), "{visual}");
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
    assert_eq!(card.title, "Grep • 0 matches");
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
    assert_eq!(card.title, "Grep");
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
    assert_eq!(card.title, "Grep • timed out");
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
    assert_eq!(card.title, "Grep • canceled");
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
        assert_eq!(card.title, "Grep • 4 matches returned");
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
    assert_eq!(card.title, "Grep • 4 matches returned");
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
    assert_eq!(card.title, "Grep • 1 match");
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
    assert_eq!(running.title, "Read");
    assert_eq!(running.body, "src/lib.rs:raw:2-3");

    let success = read_card_state(
        "read-success",
        ActivityStatus::Success,
        serde_json::json!({"path":"skill://rust-dev:3+"}),
        serde_json::json!({"hashline_seen_lines":[3,4],"truncated":true}),
        "secret file content",
    );
    let success = &project_cards(&success)[0];
    assert_eq!(success.title, "Read • truncated");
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
    assert_eq!(failed.title, "Read");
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
                {
                    "requested_path":"https://example.com:raw",
                    "success":true,
                    "truncated":true
                },
                read_result("issue://42", true, None)
            ]
        }),
        "unshown content",
    );
    let all = &project_cards(&all)[0];
    assert_eq!(all.title, "Read • 3 resources");
    assert_eq!(
        all.body,
        "✓ src/lib.rs\n△ https://example.com:raw\n  result truncated\n✓ issue://42"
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
    assert_eq!(partial.title, "Read • 2/3 resources");
    assert_eq!(
        partial.body,
        "✓ src/lib.rs\n✗ docs/missing.md\n  No such file or directory\n✓ pr://7"
    );

    let omitted = read_card_state(
        "read-omitted",
        ActivityStatus::Success,
        serde_json::json!({"paths":["src/lib.rs", "docs/later.md"]}),
        serde_json::json!({
            "files":2,
            "succeeded":1,
            "failed":0,
            "omitted":1,
            "results":[
                read_result("src/lib.rs", true, None),
                read_result(
                    "docs/later.md",
                    false,
                    Some("aggregate read output limit exceeded")
                )
            ]
        }),
        "--- READ OMITTED ---\nERROR: aggregate read output limit",
    );
    let omitted = &project_cards(&omitted)[0];
    assert_eq!(omitted.title, "Read • 1/2 resources");
    assert!(omitted.body.contains("✗ docs/later.md"));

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
    assert_eq!(failed.title, "Read • 2 resources");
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
    assert_eq!(card.title, "Read");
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
    assert_eq!(card.title, "Read • 1/2 resources");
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
    assert_eq!(cards[1].title, "Reasoning");
    assert_eq!(cards[2].title, "Agent");
}

#[test]
fn user_prompt_card_has_one_padding_row_above_its_text() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "prompt".into(),
    });

    let width = 48;
    let lines = visual_lines(&state, width);
    let rendered = lines
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>();

    assert!(rendered.len() >= 3);
    assert!(rendered[0].trim().is_empty());
    assert!(rendered[1].contains("User: prompt"));
    assert!(rendered[2].trim().is_empty());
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
        assert_eq!(rendered.matches("Reasoning").count(), 2, "width {width}");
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
    assert_eq!(cards[0].title, "Bash");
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
    assert!(visual.contains("Bash\n  printf"), "{visual}");
    assert!(
        visual.contains("✓ Tool • Bash Mode Response\n  STATUS: success"),
        "{visual}"
    );
    assert!(visual.contains("OUTPUT:\n  one"), "{visual}");
    assert!(visual.contains("five"), "{visual}");
}

#[test]
fn bash_mode_response_cache_rebuilds_after_command_rollover() {
    let mut state = MissionControlState::default();
    let id = ActivityId::new("bash-rollover");
    state.apply_output_event(&OutputEvent::BashCommand {
        command: "printf response".into(),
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
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id,
        detail: crate::output::ToolActivityDetail {
            tool_name: "bash".into(),
            label: "bash".into(),
            params: serde_json::json!({"command":"printf response"}),
            metadata: serde_json::json!({
                "exit_code": 0,
                "stdout": "one\ntwo\n",
                "stderr": ""
            }),
            status: ActivityStatus::Success,
            output: "stdout:\none\ntwo\nstderr:\n".into(),
            applied_diff: None,
        },
    });
    state
        .transcript
        .extend((0..498).map(|index| format!("session: filler {index}")));
    assert_eq!(state.transcript.len(), 500);
    state.invalidate_transcript_cache();

    let warmed = project_cards(&state);
    assert_eq!(warmed[1].title, BASH_MODE_RESPONSE_TITLE);
    let _ = state.cached_transcript_lines(80);

    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "after rollover".into(),
    });
    assert_eq!(state.transcript_index_base, 1);
    assert_eq!(
        state.transcript.front().map(String::as_str),
        Some("tool: ✓ bash • exit 0")
    );

    let cached_cards = project_cards(&state);
    assert_eq!(cached_cards[0].role, TranscriptCardRole::Bash);
    assert_eq!(cached_cards[0].title, "Bash • exit 0");
    let cached_lines = state
        .cached_transcript_lines(80)
        .into_iter()
        .map(|line| line_text(&line))
        .collect::<Vec<_>>();

    state.invalidate_transcript_cache();
    let rebuilt_cards = project_cards(&state);
    let rebuilt_lines = state
        .cached_transcript_lines(80)
        .into_iter()
        .map(|line| line_text(&line))
        .collect::<Vec<_>>();

    assert_eq!(cached_cards, rebuilt_cards);
    assert_eq!(cached_lines, rebuilt_lines);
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
    assert_eq!(cards[0].title, "Bash • exit 0");
    assert_eq!(cards[0].body, "printf hi\n5 lines");

    let visual = state.transcript_visual_text();
    assert!(
        visual.contains("✓ Bash • exit 0\n  printf hi\n  5 lines"),
        "{visual}"
    );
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
    assert_eq!(card.title, "Bash");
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
    assert_eq!(card.title, "Bash • exit 101");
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
    assert_eq!(card.title, "Bash • timed out");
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
    assert_eq!(card.title, "Bash • canceled");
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
    assert_eq!(card.title, "Bash • canceled");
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
fn subagent_card_parses_intent_led_rows_and_aggregate_progress() {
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
            label: "g1 • depth 2 • implement the subagent card".to_string(),
            detail: None,
            fields: vec![
                ("identity".to_string(), "rust-dev".to_string()),
                ("agent".to_string(), "card-builder".to_string()),
                ("provider".to_string(), "anthropic".to_string()),
                ("model".to_string(), "claude-sonnet".to_string()),
                ("reasoning".to_string(), "high".to_string()),
            ],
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
            fields: vec![("identity".to_string(), "identity-only".to_string())],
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
            fields: vec![
                ("provider".to_string(), "openai-codex".to_string()),
                ("model".to_string(), "gpt-5".to_string()),
            ],
        },
    });
    state.apply_activity_event(ActivityEvent::Delta {
        id: ActivityId::new("call_parallel/g3"),
        preview: "provider timeout after 30s".to_string(),
    });

    let cards = project_cards(&state);
    let card = &cards[0];
    assert_eq!(card.children.len(), 3);

    // intent parsed, depth stripped, identity and display metadata surfaced
    assert_eq!(card.children[0].task_id, "g1");
    assert_eq!(card.children[0].intent, "implement the subagent card");
    assert_eq!(card.children[0].identity.as_deref(), Some("rust-dev"));
    assert_eq!(card.children[0].agent.as_deref(), Some("card-builder"));
    assert_eq!(
        card.children[0].model_line.as_deref(),
        Some("anthropic/claude-sonnet(high)")
    );

    assert_eq!(card.children[1].task_id, "g2");
    assert_eq!(card.children[1].intent, "investigate theme colors");
    assert_eq!(card.children[1].identity.as_deref(), Some("identity-only"));
    assert!(card.children[1].agent.is_none());
    assert!(card.children[1].model_line.is_none());
    assert_eq!(
        card.children[2].model_line.as_deref(),
        Some("openai-codex/gpt-5(default)")
    );

    // aggregate progress derived from children + tasks field
    let subagent_card = card.subagent_card.as_ref().expect("subagent card summary");
    assert_eq!(subagent_card.total, 3);
    assert_eq!(subagent_card.done, 1);
    assert_eq!(subagent_card.failed, 1);
    assert_eq!(subagent_card.running, 1);

    // header carries the bar + tally; body is free of raw tool noise
    let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
    let rendered = wide_lines
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains("Subagents"), "{rendered}");
    assert!(rendered.contains("2/3 settled"), "{rendered}");
    assert!(rendered.contains("RUN1"), "{rendered}");
    assert!(rendered.contains("FAIL1"), "{rendered}");
    assert!(
        rendered.contains("implement the subagent card"),
        "{rendered}"
    );
    assert!(!rendered.contains("DONE"), "{rendered}");
    assert!(!rendered.contains("audit cache invalidation"), "{rendered}");
    assert!(rendered.contains("[g1 card-builder ✓]"), "{rendered}");
    assert!(rendered.contains("[g2 identity-only ●]"), "{rendered}");
    assert!(rendered.contains("[g3 ✗]"), "{rendered}");
    assert!(!rendered.contains("depth"), "{rendered}");
    assert!(!rendered.contains("TASK_COUNT"), "{rendered}");

    let wide_model_rendered = visual_lines(&state, 80)
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        wide_model_rendered.contains("✓ g1 · rust-dev · anthropic/claude-sonnet(high)"),
        "{wide_model_rendered}"
    );
    state.pin_subagent_card_task(parent, ActivityId::new("call_parallel/g2"));
    let pinned_g2 = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH)
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(pinned_g2.contains("● g2 · identity-only"), "{pinned_g2}");
    assert!(
        !pinned_g2.contains("anthropic/claude-sonnet"),
        "{pinned_g2}"
    );
}

#[test]
fn subagent_card_sanitizes_provider_controlled_metadata_fields() {
    let mut state = linked_tool_state(
        "metadata-parent",
        "subagents",
        "subagents • 1 tasks",
        ActivityStatus::Running,
        vec![("tasks".to_string(), "1".to_string())],
        "",
    );
    let parent = ActivityId::new("metadata-parent");
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("metadata-parent/g1"),
        parent_id: Some(parent),
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata {
            label: "g1 • depth 2 • inspect metadata".to_string(),
            detail: None,
            fields: vec![
                ("identity".to_string(), "identity\nline".to_string()),
                ("agent".to_string(), "builder\nsk-ant-secret123".to_string()),
                ("provider".to_string(), "provider\nline".to_string()),
                ("model".to_string(), "model\nline".to_string()),
                ("reasoning".to_string(), "high\nline".to_string()),
            ],
        },
    });

    let child = &project_cards(&state)[0].children[0];
    assert_eq!(child.identity.as_deref(), Some("identity\\nline"));
    assert_eq!(child.agent.as_deref(), Some("builder\\n<redacted>"));
    assert_eq!(
        child.model_line.as_deref(),
        Some("provider\\nline/model\\nline(high\\nline)")
    );
    assert!(
        child
            .identity
            .as_ref()
            .is_some_and(|value| !value.contains('\n'))
    );
    assert!(
        child
            .agent
            .as_ref()
            .is_some_and(|value| !value.contains('\n'))
    );
    assert!(
        child
            .model_line
            .as_ref()
            .is_some_and(|value| !value.contains('\n'))
    );
}

#[test]
fn subagent_card_headers_match_completed_and_active_failed_states() {
    let mut completed = MissionControlState::default();
    append_subagent_card_batch(
        &mut completed,
        "completed-header",
        &[ActivityStatus::Success, ActivityStatus::Success],
    );
    let completed_header = visual_lines(&completed, 80)
        .into_iter()
        .find(|line| line.copy_text.starts_with("Subagents"))
        .expect("completed header")
        .copy_text;
    assert_eq!(completed_header, "Subagents • 2/2 settled");
    for status in ["DONE", "RUN", "FAIL", "WAIT"] {
        assert!(!completed_header.contains(status), "{completed_header}");
    }

    let mut active_failed = MissionControlState::default();
    append_subagent_card_batch(
        &mut active_failed,
        "active-failed-header",
        &[
            ActivityStatus::Running,
            ActivityStatus::Failed,
            ActivityStatus::Queued,
        ],
    );
    let active_failed_header = visual_lines(&active_failed, 80)
        .into_iter()
        .find(|line| line.copy_text.starts_with("Subagents"))
        .expect("active/failed header")
        .copy_text;
    assert_eq!(
        active_failed_header,
        "Subagents • 1/3 settled • RUN1 • FAIL1 • WAIT1",
    );
    for status in ["RUN1", "FAIL1", "WAIT1"] {
        assert!(
            active_failed_header.contains(status),
            "{active_failed_header}"
        );
    }
}

#[test]
fn subagent_card_has_one_blank_row_after_final_roster_row() {
    let mut state = MissionControlState::default();
    append_subagent_card_batch(
        &mut state,
        "roster-spacing",
        &[ActivityStatus::Running, ActivityStatus::Running],
    );
    let lines = visual_lines(&state, 80);
    let final_roster = lines
        .iter()
        .rposition(|line| {
            line.hit_regions.iter().any(|region| {
                matches!(
                    region.target,
                    super::visual_lines::TranscriptHitTarget::SelectTask { .. }
                )
            })
        })
        .expect("final roster row");
    assert!(
        lines[final_roster + 1].copy_text.trim().is_empty(),
        "lines={lines:?} final_roster={final_roster}"
    );
    assert!(
        !lines[final_roster + 2].copy_text.trim().is_empty(),
        "lines={lines:?} final_roster={final_roster}"
    );
}

#[test]
fn long_subagent_card_intent_is_single_row_with_body_background() {
    let mut state = MissionControlState::default();
    let parent = ActivityId::new("subagent_card_wrap");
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
        id: ActivityId::new("subagent_card_wrap/g1"),
        parent_id: Some(parent),
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("g1 • depth 2 • wrapped selection fragment"),
    });

    let width = 24;
    let lines = visual_lines(&state, width);
    let intent_lines = lines
        .iter()
        .filter(|line| line.copyable && line.copy_text.contains("wrapped"))
        .collect::<Vec<_>>();
    assert_eq!(intent_lines.len(), 1, "expected one intent row: {lines:?}");
    assert_eq!(visual_line_rows(intent_lines[0], width), 1);
    assert!(
        intent_lines[0]
            .line
            .spans
            .iter()
            .all(|span| span.style.bg == Some(MissionControlTheme::default().surface_panel()))
    );
    assert!(intent_lines[0].hit_regions.is_empty());
    let chip = lines
        .iter()
        .find(|line| line.copy_text.contains("[g1 ●]"))
        .expect("compact task chip");
    assert!(matches!(
        chip.hit_regions.as_slice(),
        [super::visual_lines::TranscriptHitRegion {
            target: super::visual_lines::TranscriptHitTarget::SelectTask { .. },
            ..
        }]
    ));
}

#[test]
fn subagent_card_handles_no_separator_label_shape() {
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
        visual.contains("✓ Tool • dynamic_tool\n  STATUS: success"),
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
    assert!(wide_header.starts_with(" ✓ Bash • exit 0"), "{wide_header}");
    assert!(!wide_header.contains("cargo check"), "{wide_header}");

    let visual = state.transcript_visual_text();
    assert_eq!(visual, "✓ Bash • exit 0\n  cargo check\n  1 line");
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
    // Subagent card panel carries aggregate progress, not raw tool-output metadata.
    assert!(cards[0].metadata.is_empty());
    let subagent_card = cards[0]
        .subagent_card
        .as_ref()
        .expect("subagent batch carries subagent card summary");
    assert_eq!(subagent_card.total, 2);
    assert_eq!(subagent_card.done, 0);
    assert_eq!(subagent_card.failed, 0);

    let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
    let wide_header = line_text(&wide_lines[0].line);
    assert!(wide_header.contains("Subagents"), "{wide_header}");
    assert!(wide_header.contains("0/2 settled"), "{wide_header}");
    // Raw tool-output noise stays out of the card.
    assert!(!wide_header.contains("TASK_COUNT"), "{wide_header}");
    assert!(!wide_header.contains("Tool:"), "{wide_header}");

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
    assert!(text.contains("Agent\n  world"));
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
fn wraps_unicode_sequence_by_display_width() {
    let text = "- 界 Existing worktree changes remain";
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
        for text in ["界", "界界", "e\u{0301}"] {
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
        text: "界 界界 e\u{0301}".to_string(),
    });

    for width in [1, 2] {
        let copied = visual_text_for_width(&state, width);
        assert!(
            copied.contains("界 界界 e\u{0301}"),
            "width {width}: {copied:?}"
        );
        assert!(
            visual_lines(&state, width)
                .iter()
                .filter(|line| line.copyable)
                .all(|line| {
                    !line.copy_text.is_empty()
                        || line
                            .copy_byte_range
                            .is_some_and(|(start, end)| start == end)
                })
        );
    }
}

#[test]
fn wide_card_borders_hold_with_grapheme_clusters() {
    let state = linked_tool_state(
        "call_read",
        "read",
        "read unicode",
        ActivityStatus::Success,
        Vec::new(),
        "界⌨ e\u{0301}".repeat(8).as_str(),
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
    let input = format!("{}\nkept", "界".repeat(140));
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

    assert!(rendered.iter().any(|line| line.contains("User: ")));
    assert!(rendered.len() > 1, "body should wrap: {rendered:?}");
    for line in &rendered {
        assert_eq!(
            UnicodeWidthStr::width(line.as_str()),
            usize::from(CARD_LAYOUT_MIN_WIDTH),
            "{line}"
        );
        assert!(!line.contains(['┌', '┐', '└', '┘']));
    }
    assert_eq!(
        lines[0].line.spans[0].style.bg,
        Some(MissionControlTheme::default().surface_panel())
    );
    assert!(
        lines[0]
            .line
            .spans
            .iter()
            .all(|span| span.style.bg == Some(MissionControlTheme::default().surface_panel()))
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
                .any(|line| line.copy_text.starts_with("User: "))
        );
        assert!(lines.iter().all(|line| {
            let text = line_text(&line.line);
            UnicodeWidthStr::width(text.as_str()) == usize::from(width)
                && !text.contains(['┌', '┐', '└', '┘'])
        }));
        let body = lines
            .iter()
            .find(|line| line.copy_text.starts_with("User: "))
            .unwrap();
        assert!(
            body.line
                .spans
                .iter()
                .all(|span| span.style.bg == Some(MissionControlTheme::default().surface_panel()))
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
            let expected_column = if std::ptr::eq(state, &user) { 12 } else { 3 };
            assert_eq!(rendered.find(marker), Some(expected_column), "{rendered:?}");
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
fn visual_text_position_maps_inline_user_body_to_copy_text() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "hello".into(),
    });
    let width = CARD_LAYOUT_MIN_WIDTH;
    let (row, rendered) = visual_lines(&state, width)
        .into_iter()
        .enumerate()
        .map(|(row, line)| (row, line_text(&line.line)))
        .find(|(_, line)| line.contains("User: hello"))
        .expect("inline user body");
    let hello = rendered.find("hello").expect("message start");
    let start = text_position_for_visual_cell(&state, row, hello, width).expect("body start");
    let end =
        text_position_for_visual_cell(&state, row, hello + "hello".len(), width).expect("body end");

    assert_eq!(
        state.transcript_visual_text().get(start.byte..end.byte),
        Some("hello")
    );
    state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
    state.update_selection(crate::tui::layout::TuiPane::Transcript, end);
    assert_eq!(
        state.finish_selection(crate::tui::layout::TuiPane::Transcript, width),
        Some("hello".to_string())
    );
}

#[test]
fn width_one_selection_maps_oversized_grapheme_and_highlights_replacement() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt { text: "界".into() });
    let width = 1;
    let (row, column) = visual_lines(&state, width)
        .into_iter()
        .enumerate()
        .find_map(|(row, line)| {
            let rendered = line_text(&line.line);
            rendered.find('�').map(|column| (row, column))
        })
        .expect("width-one replacement cell");
    let start = text_position_for_visual_cell(&state, row, column, width).expect("cell start");
    let end = text_position_for_visual_cell(&state, row, column + 1, width).expect("cell end");
    let copy_text = visual_text_for_width(&state, width);
    assert_eq!(copy_text.get(start.byte..end.byte), Some("界"));

    state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
    state.update_selection(crate::tui::layout::TuiPane::Transcript, end);
    let selected = state.visible_transcript_lines(width, 40);
    let replacement = selected
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .find(|span| span.content.as_ref() == "�")
        .expect("selected replacement cell");
    assert_eq!(
        replacement.style,
        MissionControlTheme::default().selection()
    );
    assert_eq!(
        state.finish_selection(crate::tui::layout::TuiPane::Transcript, width),
        Some("界".to_string())
    );
}

#[test]
fn pointer_selection_keeps_leading_and_trailing_zero_width_graphemes() {
    for (input, expected) in [("\u{0301}a", "\u{0301}a"), ("a\u{200b}", "a\u{200b}")] {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: input.to_string(),
        });
        let width = CARD_LAYOUT_MIN_WIDTH;
        let lines = visual_lines(&state, width);
        let (row, column) = lines
            .iter()
            .enumerate()
            .find_map(|(row, line)| {
                let rendered = line_text(&line.line);
                let a_byte = rendered.find('a')?;
                Some((row, UnicodeWidthStr::width(&rendered[..a_byte])))
            })
            .expect("visible grapheme");
        let start = text_position_for_visual_cell(&state, row, column, width)
            .expect("visible grapheme start");
        let end = text_position_for_visual_cell(&state, row, column + 1, width)
            .expect("visible grapheme end");

        assert_eq!(
            visual_text_for_width(&state, width).get(start.byte..end.byte),
            Some(expected),
            "input={input:?}"
        );
        state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
        state.update_selection(crate::tui::layout::TuiPane::Transcript, end);
        assert_eq!(
            state.finish_selection(crate::tui::layout::TuiPane::Transcript, width),
            Some(expected.to_string()),
            "input={input:?}"
        );
    }
}

#[test]
fn pointer_selection_keeps_wrapped_leading_zero_width_with_wide_grapheme() {
    let mut state = MissionControlState::default();
    let expected = "\u{0301}界";
    state.transcript.push_back(format!("you: {expected}"));
    let width = 9;
    let lines = visual_lines(&state, width);
    let (row, column) = lines
        .iter()
        .enumerate()
        .find_map(|(row, line)| {
            let rendered = line_text(&line.line);
            let byte = rendered.find('界')?;
            Some((row, UnicodeWidthStr::width(&rendered[..byte])))
        })
        .expect("wrapped visible grapheme");
    assert!(row > 0);
    assert!(!line_text(&lines[row - 1].line).contains('\u{0301}'));

    let start =
        text_position_for_visual_cell(&state, row, column, width).expect("visible grapheme start");
    let end =
        text_position_for_visual_cell(&state, row, column + UnicodeWidthStr::width("界"), width)
            .expect("visible grapheme end");
    assert_eq!(
        visual_text_for_width(&state, width).get(start.byte..end.byte),
        Some(expected)
    );

    state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
    state.update_selection(crate::tui::layout::TuiPane::Transcript, end);
    assert_eq!(
        state.finish_selection(crate::tui::layout::TuiPane::Transcript, width),
        Some(expected.to_string())
    );
}

#[test]
fn reverse_highlight_keeps_wrapped_leading_zero_width_with_wide_grapheme() {
    let mut state = MissionControlState::default();
    let expected = "\u{0301}界";
    state.transcript.push_back(format!("you: {expected}"));
    let width = 9;
    let lines = visual_lines(&state, width);
    let (label_row, label_column) = lines
        .iter()
        .enumerate()
        .find_map(|(row, line)| {
            let rendered = line_text(&line.line);
            let byte = rendered.find("User: ")?;
            Some((row, UnicodeWidthStr::width(&rendered[..byte])))
        })
        .expect("user label");
    let (grapheme_row, grapheme_column) = lines
        .iter()
        .enumerate()
        .find_map(|(row, line)| {
            let rendered = line_text(&line.line);
            let byte = rendered.find('界')?;
            Some((row, UnicodeWidthStr::width(&rendered[..byte])))
        })
        .expect("visible grapheme");
    let label_start =
        text_position_for_visual_cell(&state, label_row, label_column, width).expect("label start");
    let grapheme_end = text_position_for_visual_cell(
        &state,
        grapheme_row,
        grapheme_column + UnicodeWidthStr::width("界"),
        width,
    )
    .expect("visible grapheme end");

    state.start_selection(crate::tui::layout::TuiPane::Transcript, grapheme_end);
    state.update_selection(crate::tui::layout::TuiPane::Transcript, label_start);
    let selected = state.visible_transcript_lines(width, 20);
    let selected_grapheme = selected
        .lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .find(|span| {
            span.content.as_ref().contains('界')
                && span.style == MissionControlTheme::default().selection()
        })
        .expect("reverse-selected grapheme");
    assert!(selected_grapheme.content.as_ref().contains('界'));
    assert_eq!(
        state.finish_selection(crate::tui::layout::TuiPane::Transcript, width),
        Some(format!("User: {expected}"))
    );
}

#[test]
fn pointer_selection_keeps_leading_zero_width_with_oversized_replacement() {
    let mut state = MissionControlState::default();
    let expected = "\u{0301}界";
    state.transcript.push_back(format!("you: {expected}"));
    let width = 3;
    let (row, column) = visual_lines(&state, width)
        .into_iter()
        .enumerate()
        .find_map(|(row, line)| {
            let rendered = line_text(&line.line);
            rendered
                .find('�')
                .map(|byte| (row, UnicodeWidthStr::width(&rendered[..byte])))
        })
        .expect("replacement cell");
    let start = text_position_for_visual_cell(&state, row, column, width).expect("cell start");
    let end = text_position_for_visual_cell(&state, row, column + 1, width).expect("cell end");
    assert_eq!(
        visual_text_for_width(&state, width).get(start.byte..end.byte),
        Some(expected)
    );

    state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
    state.update_selection(crate::tui::layout::TuiPane::Transcript, end);
    let selected = state.visible_transcript_lines(width, 20);
    assert!(
        selected
            .lines
            .iter()
            .flat_map(|line| line.spans.iter())
            .any(|span| {
                span.content.as_ref().contains('�')
                    && span.style == MissionControlTheme::default().selection()
            })
    );
    assert_eq!(
        state.finish_selection(crate::tui::layout::TuiPane::Transcript, width),
        Some(expected.to_string())
    );
}

#[test]
fn pointer_selection_keeps_trailing_zero_width_with_full_row_grapheme() {
    let mut state = MissionControlState::default();
    let expected = "a\u{200b}";
    state.transcript.push_back("you: a\u{200b}界".to_string());
    let width = 9;
    let lines = visual_lines(&state, width);
    let (row, column) = lines
        .iter()
        .enumerate()
        .find_map(|(row, line)| {
            let rendered = line_text(&line.line);
            let byte = rendered.find('a')?;
            Some((row, UnicodeWidthStr::width(&rendered[..byte])))
        })
        .expect("visible grapheme");
    assert!(!line_text(&lines[row + 1].line).contains('\u{200b}'));

    let start = text_position_for_visual_cell(&state, row, column, width).expect("cell start");
    let end = text_position_for_visual_cell(&state, row, column + 1, width).expect("cell end");
    assert_eq!(
        visual_text_for_width(&state, width).get(start.byte..end.byte),
        Some(expected)
    );
    state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
    state.update_selection(crate::tui::layout::TuiPane::Transcript, end);
    assert_eq!(
        state.finish_selection(crate::tui::layout::TuiPane::Transcript, width),
        Some(expected.to_string())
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
    assert_eq!(card.title, "Write");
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
    assert_eq!(card.title, "Write • 42 bytes");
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
    assert_eq!(card.title, "Write");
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
    assert_eq!(card.title, "Write • canceled");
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
    assert_eq!(card.title, "Write • canceled");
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
    assert_eq!(card.title, "List Files");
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
    assert_eq!(card.title, "List Files • 0 files");
    assert_eq!(card.body, ".\n0 entries");

    let unknown_empty = list_files_card_state(
        "list-unknown-empty",
        ActivityStatus::Success,
        serde_json::json!({"path":"unknown"}),
        serde_json::json!({}),
        "",
    );
    let card = &project_cards(&unknown_empty)[0];
    assert_eq!(card.title, "List Files");
    assert_eq!(card.body, "unknown");

    let unknown_nonempty = list_files_card_state(
        "list-unknown-nonempty",
        ActivityStatus::Success,
        serde_json::json!({"path":"unknown"}),
        serde_json::json!({}),
        "visible.txt",
    );
    let card = &project_cards(&unknown_nonempty)[0];
    assert_eq!(card.title, "List Files");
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
    assert_eq!(card.title, "List Files • 3 entries");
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
        "List Files • 5 entries"
    );

    let fallback = list_files_card_state(
        "list-fallback",
        ActivityStatus::Success,
        serde_json::json!({"path":"request"}),
        serde_json::json!({"files":1,"directories":0}),
        "file",
    );
    let card = &project_cards(&fallback)[0];
    assert_eq!(card.title, "List Files • 1 file");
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
    assert_eq!(card.title, "List Files • 1000 entries returned");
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
    assert_eq!(card.title, "List Files • entries returned");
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
    assert_eq!(card.title, "List Files");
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
        assert_eq!(card.title, "List Files • canceled");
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
    assert_eq!(card.title, "Repo Map");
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
    assert_eq!(card.title, "Repo Map");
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
        assert_eq!(card.title, "Repo Map • canceled");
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
    assert_eq!(card.title, "Repo Map");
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
    assert!(!rendered.contains("Tool:"));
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

fn append_subagent_card_batch(
    state: &mut MissionControlState,
    batch: &str,
    statuses: &[ActivityStatus],
) -> ActivityId {
    let batch_id = ActivityId::new(batch);
    let index = state.transcript.len();
    state
        .transcript
        .push_back("tool: ⟳ subagents • running".to_string());
    state.transcript_activity_links.insert(
        index,
        TranscriptActivityLink {
            activity_id: batch_id.clone(),
            tool_name: "subagents".to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::Started {
        id: batch_id.clone(),
        parent_id: None,
        kind: ActivityKind::SubagentBatch,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata {
            label: format!("subagents • {} tasks", statuses.len()),
            detail: None,
            fields: vec![("tasks".to_string(), statuses.len().to_string())],
        },
    });
    for (index, status) in statuses.iter().copied().enumerate() {
        let task = index + 1;
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new(format!("{batch}/g{task}")),
            parent_id: Some(batch_id.clone()),
            kind: ActivityKind::SubagentTask,
            status,
            metadata: ActivityMetadata {
                label: format!("g{task} • depth 1 • task intent {task}"),
                detail: Some(format!("FORBIDDEN CHILD PROMPT {task}")),
                fields: vec![("identity".to_string(), format!("agent-{task}"))],
            },
        });
    }
    batch_id
}

#[test]
fn subagent_card_follow_uses_newest_updated_active_task_and_pin_stays_stable() {
    let mut state = MissionControlState::default();
    let batch = append_subagent_card_batch(
        &mut state,
        "follow-batch",
        &[ActivityStatus::Running, ActivityStatus::Running],
    );
    assert_eq!(
        project_cards(&state)[0]
            .subagent_card
            .as_ref()
            .and_then(|subagent_card| subagent_card.selected_task_id.as_deref()),
        Some("g1")
    );
    assert!(
        !project_cards(&state)[0]
            .subagent_card
            .as_ref()
            .expect("subagent card summary")
            .follow_live
    );

    state.apply_activity_event(ActivityEvent::Delta {
        id: ActivityId::new("follow-batch/g1"),
        preview: "g1 newest output".to_string(),
    });
    state.apply_activity_event(ActivityEvent::Delta {
        id: ActivityId::new("follow-batch/g2"),
        preview: "g2 later output".to_string(),
    });
    assert_eq!(
        project_cards(&state)[0]
            .subagent_card
            .as_ref()
            .and_then(|subagent_card| subagent_card.selected_task_id.as_deref()),
        Some("g1")
    );

    state.pin_subagent_card_task(batch.clone(), ActivityId::new("follow-batch/g2"));
    state.apply_activity_event(ActivityEvent::Delta {
        id: ActivityId::new("follow-batch/g1"),
        preview: "\nstill newest".to_string(),
    });
    assert_eq!(
        project_cards(&state)[0]
            .subagent_card
            .as_ref()
            .and_then(|subagent_card| subagent_card.selected_task_id.as_deref()),
        Some("g2")
    );

    state.follow_subagent_card_live(batch);
    assert_eq!(
        project_cards(&state)[0]
            .subagent_card
            .as_ref()
            .and_then(|subagent_card| subagent_card.selected_task_id.as_deref()),
        Some("g1")
    );
}

#[test]
fn subagent_card_tail_uses_latest_own_and_descendant_lines_without_prompt_context() {
    let mut state = MissionControlState::default();
    let batch = append_subagent_card_batch(&mut state, "tail-batch", &[ActivityStatus::Running]);
    let task = ActivityId::new("tail-batch/g1");
    state.apply_activity_event(ActivityEvent::Delta {
        id: task.clone(),
        preview: "initial one\ninitial two\nown final one\nown final two".to_string(),
    });
    let tool = ActivityId::new("tail-batch/g1/tool-1");
    state.apply_activity_event(ActivityEvent::Started {
        id: tool.clone(),
        parent_id: Some(task.clone()),
        kind: ActivityKind::Tool,
        status: ActivityStatus::Success,
        metadata: ActivityMetadata::new("Read · safe.rs"),
    });
    state.apply_activity_event(ActivityEvent::Delta {
        id: tool,
        preview: "tool initial\ntool final".to_string(),
    });

    let card = &project_cards(&state)[0];
    let tail = &card.children[0].live_tail;
    assert!(
        tail.iter().any(|line| line.contains("tool • final")),
        "{tail:?}"
    );
    assert!(
        tail.iter().any(|line| line.contains("own final two")),
        "{tail:?}"
    );
    assert!(
        !tail.iter().any(|line| line.contains("initial one")),
        "{tail:?}"
    );
    let tool_final = tail
        .iter()
        .position(|line| line.contains("tool • final"))
        .expect("tool final row");
    let own_final = tail
        .iter()
        .position(|line| line.contains("own final two"))
        .expect("own final row");
    assert!(own_final < tool_final, "{tail:?}");
    assert!(tail.len() <= 5);

    state.pin_subagent_card_task(batch, task.clone());
    assert!(state.open_subagent_card_transcript(task));
    let detail = state.selected_activity_cached_text();
    assert!(detail.contains("task intent 1"), "{detail}");
    assert!(detail.contains("tool final"), "{detail}");
    assert!(!detail.contains("FORBIDDEN CHILD PROMPT"), "{detail}");

    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("later-root"),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("Later root"),
    });
    assert_eq!(
        state.selected_activity_id(),
        Some(ActivityId::new("tail-batch/g1"))
    );
}
#[test]
fn subagent_card_rows_setting_limits_projected_tail_and_activity_section() {
    let mut state = MissionControlState {
        subagent_card_rows: 2,
        ..Default::default()
    };
    append_subagent_card_batch(&mut state, "rows-batch", &[ActivityStatus::Running]);
    let task = ActivityId::new("rows-batch/g1");
    state.apply_activity_event(ActivityEvent::Delta {
        id: task,
        preview: "first\nsecond\nthird\nfourth\nfifth\nsixth".to_string(),
    });

    let card = &project_cards(&state)[0];
    assert_eq!(card.children[0].live_tail.len(), 2);

    let lines = visual_lines(&state, 80);
    let activity_rows = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.copy_text.contains("agent •"))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    assert_eq!(activity_rows.len(), 2, "{lines:?}");
    let controls_row = lines
        .iter()
        .position(|line| line.copy_text.contains("[Follow live]"))
        .expect("follow-live controls row");
    assert_eq!(controls_row, activity_rows[1] + 2, "{lines:?}");
}

#[test]
fn subagent_card_roster_is_two_rows_bounded_typed_and_responsive() {
    let mut state = MissionControlState::default();
    let statuses = [
        ActivityStatus::Success,
        ActivityStatus::Running,
        ActivityStatus::Failed,
        ActivityStatus::Queued,
        ActivityStatus::Success,
        ActivityStatus::Failed,
        ActivityStatus::Queued,
        ActivityStatus::Success,
    ];
    append_subagent_card_batch(&mut state, "many-batch", &statuses);
    for width in [1, 2, 12, 24, 48, 80] {
        let lines = visual_lines(&state, width);
        assert!(lines.iter().all(|line| {
            UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
        }));
    }

    let lines = visual_lines(&state, 24);
    let roster = lines
        .iter()
        .filter(|line| {
            line.hit_regions.iter().any(|region| {
                matches!(
                    region.target,
                    super::visual_lines::TranscriptHitTarget::SelectTask { .. }
                )
            })
        })
        .collect::<Vec<_>>();
    assert!(roster.len() <= 2, "{lines:?}");
    assert!(
        lines.iter().any(|line| line.copy_text.contains("more")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.copy_text.contains("[g1 agent-1 ✓]")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.copy_text.contains('+') && line.copy_text.contains("more")),
        "{lines:?}"
    );
    for line in roster {
        for region in &line.hit_regions {
            assert!(region.columns.start < region.columns.end);
            assert!(region.columns.end <= 24);
        }
    }
}

#[test]
fn subagent_card_hit_targets_keep_multiple_batches_exact() {
    let mut state = MissionControlState::default();
    append_subagent_card_batch(&mut state, "batch-a", &[ActivityStatus::Running]);
    append_subagent_card_batch(&mut state, "batch-b", &[ActivityStatus::Running]);
    let targets = visual_lines(&state, 80)
        .into_iter()
        .flat_map(|line| line.hit_regions)
        .filter_map(|region| match region.target {
            super::visual_lines::TranscriptHitTarget::SelectTask { batch_id, task_id } => {
                Some((batch_id, task_id))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(targets.contains(&(ActivityId::new("batch-a"), ActivityId::new("batch-a/g1"))));
    assert!(targets.contains(&(ActivityId::new("batch-b"), ActivityId::new("batch-b/g1"))));
}

#[test]
fn subagent_card_selection_keeps_roster_order_and_follow_live_has_active_style() {
    let mut state = MissionControlState::default();
    let batch = append_subagent_card_batch(
        &mut state,
        "stable-roster",
        &[
            ActivityStatus::Running,
            ActivityStatus::Running,
            ActivityStatus::Running,
        ],
    );
    let roster_text = |state: &MissionControlState| {
        visual_lines(state, 80)
            .into_iter()
            .filter(|line| {
                line.hit_regions.iter().any(|region| {
                    matches!(
                        region.target,
                        super::visual_lines::TranscriptHitTarget::SelectTask { .. }
                    )
                })
            })
            .map(|line| line.copy_text)
            .collect::<Vec<_>>()
            .join("\n")
    };
    let initial = roster_text(&state);
    assert!(initial.find("g1").unwrap() < initial.find("g2").unwrap());
    assert!(initial.find("g2").unwrap() < initial.find("g3").unwrap());

    state.pin_subagent_card_task(batch.clone(), ActivityId::new("stable-roster/g1"));
    let pinned = visual_lines(&state, 80);
    assert_eq!(roster_text(&state), initial);
    let g1 = pinned
        .iter()
        .flat_map(|line| &line.line.spans)
        .find(|span| span.content == "[g1 agent-1 ●]")
        .expect("g1 chip");
    let g3 = pinned
        .iter()
        .flat_map(|line| &line.line.spans)
        .find(|span| span.content == "[g3 agent-3 ●]")
        .expect("g3 chip");
    assert!(g1.style.add_modifier.contains(Modifier::REVERSED));
    assert!(!g3.style.add_modifier.contains(Modifier::REVERSED));
    let pinned_follow = pinned
        .iter()
        .flat_map(|line| &line.line.spans)
        .find(|span| span.content == "[Follow live]")
        .expect("follow control");
    assert!(
        !pinned_follow
            .style
            .add_modifier
            .contains(Modifier::REVERSED)
    );

    state.follow_subagent_card_live(batch);
    let following = visual_lines(&state, 80);
    assert_eq!(roster_text(&state), initial);
    let active_follow = following
        .iter()
        .flat_map(|line| &line.line.spans)
        .find(|span| span.content == "[Follow live]")
        .expect("follow control");
    assert!(
        active_follow
            .style
            .add_modifier
            .contains(Modifier::REVERSED)
    );
}

#[test]
fn subagent_card_tail_is_five_newest_activities_in_ascending_order() {
    let mut state = MissionControlState::default();
    let batch = append_subagent_card_batch(&mut state, "ordered-tail", &[ActivityStatus::Running]);
    let task = ActivityId::new("ordered-tail/g1");
    for index in 1..=5 {
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new(format!("ordered-tail/g1/tool-{index}")),
            parent_id: Some(task.clone()),
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new(format!(
                "activity {index} {}",
                "writes without wrapping ".repeat(8)
            )),
        });
    }
    state.pin_subagent_card_task(batch.clone(), task.clone());

    let card = &project_cards(&state)[0];
    let tail = &card.children[0].live_tail;
    assert_eq!(tail.len(), 5, "{tail:?}");
    for (row, expected) in tail.iter().zip([1, 2, 3, 4, 5]) {
        assert!(row.contains(&format!("activity {expected}")), "{tail:?}");
    }

    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("ordered-tail/g1/tool-6"),
        parent_id: Some(task),
        kind: ActivityKind::Tool,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new(format!(
            "activity 6 {}",
            "writes without wrapping ".repeat(8)
        )),
    });
    let tail = &project_cards(&state)[0].children[0].live_tail;
    assert_eq!(tail.len(), 5, "{tail:?}");
    for (row, expected) in tail.iter().zip([2, 3, 4, 5, 6]) {
        assert!(row.contains(&format!("activity {expected}")), "{tail:?}");
    }

    for width in [12, 24, 48] {
        let lines = visual_lines(&state, width);
        let activity_rows = lines
            .iter()
            .filter(|line| line.copy_text.trim_start().starts_with("tool •"))
            .collect::<Vec<_>>();
        assert_eq!(activity_rows.len(), 5, "width {width}: {lines:?}");
        assert!(
            activity_rows
                .iter()
                .all(|line| visual_line_rows(line, width) == 1),
            "width {width}: {activity_rows:?}"
        );
    }

    let lines = visual_lines(&state, 80);
    let chip = lines
        .iter()
        .find(|line| line.copy_text.contains("[g1 agent-1 ●]"))
        .expect("chip row");
    assert!(chip.copy_text.starts_with("  [g1 agent-1 ●]"));
    assert_eq!(chip.hit_regions[0].columns.start, 3);
    assert!(
        lines
            .iter()
            .any(|line| line.copy_text.starts_with("  tool •"))
    );
}

fn add_subagent_card_assistant_activity(
    state: &mut MissionControlState,
    task: &ActivityId,
    id: &str,
    text: &str,
) {
    let id = ActivityId::new(id);
    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: Some(task.clone()),
        kind: ActivityKind::Assistant,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("assistant"),
    });
    state.apply_activity_event(ActivityEvent::Delta {
        id,
        preview: text.to_string(),
    });
}

fn add_subagent_card_tool_activity(
    state: &mut MissionControlState,
    task: &ActivityId,
    id: &str,
    tool_name: &str,
    label: &str,
) {
    let id = ActivityId::new(id);
    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: Some(task.clone()),
        kind: ActivityKind::Tool,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new(label),
    });
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id,
        detail: crate::output::ToolActivityDetail {
            tool_name: tool_name.into(),
            label: label.into(),
            params: serde_json::json!({"authorization":"FORBIDDEN PARAM"}),
            metadata: serde_json::json!({}),
            status: ActivityStatus::Success,
            output: "FORBIDDEN OUTPUT SECRET".into(),
            applied_diff: None,
        },
    });
}

#[test]
fn subagent_card_tail_includes_assistant_reasoning_and_arbitrary_id_tool_activities() {
    let mut state = MissionControlState::default();
    append_subagent_card_batch(&mut state, "coverage-batch", &[ActivityStatus::Running]);
    let task = ActivityId::new("coverage-batch/g1");
    add_subagent_card_assistant_activity(
        &mut state,
        &task,
        "assistant-arbitrary-id",
        "assistant visible answer",
    );
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("reasoning-arbitrary-id"),
        parent_id: Some(task.clone()),
        kind: ActivityKind::Assistant,
        status: ActivityStatus::Success,
        metadata: ActivityMetadata::reasoning(&["reasoning visible summary".to_string()]),
    });
    add_subagent_card_tool_activity(&mut state, &task, "call-bash", "bash", "cargo check");
    add_subagent_card_tool_activity(&mut state, &task, "call-find", "find", "Cargo.toml");
    add_subagent_card_tool_activity(&mut state, &task, "call-read", "read", "src/lib.rs");

    let tail = &project_cards(&state)[0].children[0].live_tail;
    assert_eq!(tail.len(), 5, "{tail:?}");
    assert!(tail[0].contains("assistant visible answer"), "{tail:?}");
    assert!(tail[1].contains("reasoning visible summary"), "{tail:?}");
    assert!(tail[2].contains("bash • cargo check"), "{tail:?}");
    assert!(tail[3].contains("find • Cargo.toml"), "{tail:?}");
    assert!(tail[4].contains("read • src/lib.rs"), "{tail:?}");
    let joined = tail.join("\n");
    assert!(!joined.contains("FORBIDDEN"), "{joined}");
}

#[test]
fn subagent_card_stage_reserves_five_activity_rows_and_spacer_before_controls() {
    fn control_distance(state: &MissionControlState) -> usize {
        let lines = visual_lines(state, 80);
        let intent = lines
            .iter()
            .position(|line| line.copy_text.contains("task intent 1"))
            .expect("intent row");
        let controls = lines
            .iter()
            .position(|line| line.copy_text.contains("[Follow live]"))
            .expect("controls row");
        controls.saturating_sub(intent)
    }

    let mut zero = MissionControlState::default();
    let zero_batch = ActivityId::new("fixed-zero");
    zero.transcript
        .push_back("tool: ⟳ subagents • running".to_string());
    zero.transcript_activity_links.insert(
        0,
        TranscriptActivityLink {
            activity_id: zero_batch.clone(),
            tool_name: "subagents".to_string(),
        },
    );
    zero.apply_activity_event(ActivityEvent::Started {
        id: zero_batch,
        parent_id: None,
        kind: ActivityKind::SubagentBatch,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata {
            label: "subagents • 0 tasks".to_string(),
            detail: None,
            fields: vec![("tasks".to_string(), "0".to_string())],
        },
    });

    let mut empty = MissionControlState::default();
    append_subagent_card_batch(&mut empty, "fixed-empty", &[ActivityStatus::Running]);
    assert_eq!(control_distance(&empty), 7);
    assert_eq!(
        visual_lines(&zero, 80).len(),
        visual_lines(&empty, 80).len()
    );
    assert!(
        visual_lines(&zero, 80)
            .iter()
            .any(|line| line.copy_text.contains("[Follow live]"))
    );

    let mut one = MissionControlState::default();
    append_subagent_card_batch(&mut one, "fixed-one", &[ActivityStatus::Running]);
    add_subagent_card_assistant_activity(
        &mut one,
        &ActivityId::new("fixed-one/g1"),
        "single-assistant",
        "one activity",
    );
    assert_eq!(control_distance(&one), 7);

    let mut five = MissionControlState::default();
    append_subagent_card_batch(&mut five, "fixed-five", &[ActivityStatus::Running]);
    let task = ActivityId::new("fixed-five/g1");
    for index in 1..=5 {
        add_subagent_card_tool_activity(
            &mut five,
            &task,
            &format!("fixed-tool-{index}"),
            "read",
            &format!("file-{index}.rs"),
        );
    }
    assert_eq!(control_distance(&five), 7);

    let lines = visual_lines(&five, 80);
    let controls = lines
        .iter()
        .position(|line| line.copy_text.contains("[Follow live]"))
        .expect("controls row");
    assert!(lines[controls - 1].copy_text.trim().is_empty());
}

#[test]
fn card_headers_have_one_padding_consistent_status_marks_and_bullet_separators() {
    let theme = crate::tui::theme::MissionControlTheme::default();
    let states = [
        (
            bash_card_state(
                "header-running",
                "bash",
                ActivityStatus::Running,
                serde_json::json!({"command":"cargo check"}),
                serde_json::json!({}),
                "",
            ),
            "● Bash",
            crate::tui::theme::MissionControlTheme::default()
                .activity_status_color(ActivityStatus::Running),
            Modifier::BOLD,
        ),
        (
            bash_card_state(
                "header-success",
                "bash",
                ActivityStatus::Success,
                serde_json::json!({"command":"cargo check"}),
                serde_json::json!({"exit_code":0}),
                "ok",
            ),
            "✓ Bash • exit 0",
            theme.activity_status_color(ActivityStatus::Success),
            Modifier::empty(),
        ),
        (
            bash_card_state(
                "header-failed",
                "bash",
                ActivityStatus::Failed,
                serde_json::json!({"command":"cargo check"}),
                serde_json::json!({"exit_code":1}),
                "failed",
            ),
            "✗ Bash • exit 1",
            theme.activity_status_color(ActivityStatus::Failed),
            Modifier::BOLD,
        ),
        (
            bash_card_state(
                "header-canceled",
                "bash",
                ActivityStatus::Canceled,
                serde_json::json!({"command":"cargo check"}),
                serde_json::json!({}),
                "canceled",
            ),
            "⊘ Bash • canceled",
            crate::tui::theme::MissionControlTheme::default()
                .activity_status_color(ActivityStatus::Canceled),
            Modifier::DIM,
        ),
    ];

    for (state, expected, status_color, status_modifier) in states {
        let header = &visual_lines(&state, 80)[0];
        let rendered = line_text(&header.line);
        assert!(
            rendered.starts_with(format!(" {expected}").as_str()),
            "{rendered:?}"
        );
        assert!(!header.copy_text.contains(" · "), "{}", header.copy_text);
        assert_eq!(header.visual_copy_column_offset, 1);
        assert_eq!(UnicodeWidthStr::width(rendered.as_str()), 80);
        assert_eq!(header.line.spans[1].style.fg, Some(status_color));
        assert_eq!(header.line.spans[1].style.add_modifier, status_modifier);
        let title = header
            .line
            .spans
            .iter()
            .find(|span| span.content.contains("Bash"))
            .expect("Bash title span");
        assert_eq!(title.style.fg, Some(theme.text_accent()));
        assert!(title.style.add_modifier.contains(Modifier::BOLD));
        assert!(
            header
                .line
                .spans
                .iter()
                .all(|span| span.style.bg == Some(theme.surface_panel_alt()))
        );
    }

    let generic = linked_tool_state(
        "header-generic",
        "dynamic_tool",
        "dynamic_tool",
        ActivityStatus::Success,
        Vec::new(),
        "ok",
    );
    let generic_header = &visual_lines(&generic, 80)[0];
    assert!(line_text(&generic_header.line).starts_with(" ✓ Tool • dynamic_tool"));
    let generic_title = generic_header
        .line
        .spans
        .iter()
        .find(|span| span.content.contains("Tool"))
        .expect("generic tool title span");
    assert_eq!(generic_title.style.fg, Some(theme.text_accent()));
    assert!(generic_title.style.add_modifier.contains(Modifier::BOLD));

    let mut subagent_card = MissionControlState::default();
    append_subagent_card_batch(
        &mut subagent_card,
        "header-subagent_card",
        &[ActivityStatus::Success],
    );
    assert!(
        line_text(&visual_lines(&subagent_card, 80)[0].line)
            .starts_with(" Subagents • 1/1 settled")
    );
}

#[test]
fn card_headers_preserve_status_contract_at_tiny_widths() {
    let state = bash_card_state(
        "tiny-running-header",
        "bash",
        ActivityStatus::Running,
        serde_json::json!({"command":"cargo check"}),
        serde_json::json!({}),
        "",
    );
    for (width, expected) in [(1, " "), (2, " ●")] {
        let header = &visual_lines(&state, width)[0];
        assert_eq!(line_text(&header.line), expected);
        assert_eq!(
            UnicodeWidthStr::width(line_text(&header.line).as_str()),
            width as usize
        );
        assert_eq!(header.copy_text, "● Bash");
        assert_eq!(header.visual_copy_column_offset, 1);
    }
}

#[test]
fn legacy_generic_tool_marks_normalize_to_canonical_headers() {
    for (legacy, expected_status, expected_title, expected_header) in [
        (
            "⟳ alpha • running",
            TranscriptCardStatus::Running,
            "alpha",
            "● Tool • alpha",
        ),
        (
            "○ beta • queued",
            TranscriptCardStatus::Running,
            "beta",
            "● Tool • beta",
        ),
        (
            "⊘ gamma • canceled",
            TranscriptCardStatus::Canceled,
            "gamma • canceled",
            "⊘ Tool • gamma • canceled",
        ),
    ] {
        let mut state = MissionControlState::default();
        state.transcript.push_back(format!("tool: {legacy}"));
        let card = &project_cards(&state)[0];
        assert_eq!(card.status, expected_status);
        assert_eq!(card.title, expected_title);
        assert!(
            line_text(&visual_lines(&state, 80)[0].line)
                .starts_with(format!(" {expected_header}").as_str()),
            "{legacy}"
        );
    }
}

#[test]
fn error_and_markless_semantic_headers_keep_their_exceptions() {
    let mut error = MissionControlState::default();
    error
        .transcript
        .push_back("error: failed safely".to_string());
    let error_header = &visual_lines(&error, 80)[0];
    assert!(line_text(&error_header.line).starts_with(" ✗ Error"));
    assert!(
        error_header
            .line
            .spans
            .iter()
            .all(|span| span.style.bg == Some(MissionControlTheme::default().surface_error()))
    );

    for entry in ["assistant: answer", "thinking: summary"] {
        let mut state = MissionControlState::default();
        state.transcript.push_back(entry.to_string());
        let header = &visual_lines(&state, 80)[0];
        assert!(!header.copy_text.starts_with(['✓', '✗', '●', '⊘']));
        assert!(matches!(header.copy_text.as_str(), "Agent" | "Reasoning"));
    }
}

#[test]
fn canceled_read_and_generic_tool_use_one_canonical_suffix() {
    let read = read_card_state(
        "canceled-read-header",
        ActivityStatus::Canceled,
        serde_json::json!({"paths":["src/lib.rs", "src/main.rs"]}),
        serde_json::json!({"files":2}),
        "prompt canceled",
    );
    let read_card = &project_cards(&read)[0];
    assert_eq!(read_card.title, "Read • 2 resources • canceled");
    assert_eq!(
        read_card.body,
        "src/lib.rs\nsrc/main.rs\nCanceled before completion"
    );
    assert!(
        line_text(&visual_lines(&read, 80)[0].line).starts_with(" ⊘ Read • 2 resources • canceled")
    );

    let tool = linked_tool_state(
        "canceled-generic-header",
        "dynamic_tool",
        "dynamic_tool",
        ActivityStatus::Canceled,
        Vec::new(),
        "canceled",
    );
    let tool_header = line_text(&visual_lines(&tool, 80)[0].line);
    assert!(tool_header.starts_with(" ⊘ Tool • dynamic_tool • canceled"));
    assert_eq!(tool_header.matches("canceled").count(), 1);
}

#[test]
fn subagent_card_rows_deduplicate_tool_names_and_format_reasoning_counts() {
    let mut state = MissionControlState::default();
    append_subagent_card_batch(&mut state, "row-format", &[ActivityStatus::Running]);
    let task = ActivityId::new("row-format/g1");
    add_subagent_card_tool_activity(
        &mut state,
        &task,
        "row-format/bash",
        "bash",
        "bash git diff --stat",
    );
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("row-format/reasoning-one"),
        parent_id: Some(task.clone()),
        kind: ActivityKind::Assistant,
        status: ActivityStatus::Success,
        metadata: ActivityMetadata::reasoning(&["checked inputs".to_string()]),
    });
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("row-format/reasoning-two"),
        parent_id: Some(task),
        kind: ActivityKind::Assistant,
        status: ActivityStatus::Success,
        metadata: ActivityMetadata::reasoning(&[
            "checked inputs".to_string(),
            "planned fix".to_string(),
        ]),
    });

    let tail = &project_cards(&state)[0].children[0].live_tail;
    assert!(
        tail.iter().any(|line| line == "bash • git diff --stat • ✓"),
        "{tail:?}"
    );
    assert!(
        !tail.iter().any(|line| line.contains("bash • bash")),
        "{tail:?}"
    );
    assert!(tail.iter().any(|line| line == "reasoning • checked inputs"));
    assert!(
        tail.iter()
            .any(|line| line == "reasoning summaries ×2 • planned fix")
    );
    assert!(
        !tail
            .iter()
            .any(|line| line.contains("×1") || line.contains("1. checked"))
    );
}

#[test]
fn subagent_card_live_tail_uses_five_latest_lines_from_one_streaming_agent() {
    let mut state = MissionControlState::default();
    append_subagent_card_batch(&mut state, "stream-tail", &[ActivityStatus::Running]);
    let task = ActivityId::new("stream-tail/g1");
    let assistant = ActivityId::new("stream-tail/g1/assistant");
    state.apply_activity_event(ActivityEvent::Started {
        id: assistant.clone(),
        parent_id: Some(task),
        kind: ActivityKind::Assistant,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("agent"),
    });
    state.apply_activity_event(ActivityEvent::Delta {
        id: assistant.clone(),
        preview: "one\ntwo\nthree\nfour\nfive\n".to_string(),
    });
    assert_eq!(
        project_cards(&state)[0].children[0].live_tail,
        ["one", "two", "three", "four", "five"].map(|line| format!("agent • {line}"))
    );
    state.apply_activity_event(ActivityEvent::Delta {
        id: assistant.clone(),
        preview: "six\n".to_string(),
    });
    let tail = &project_cards(&state)[0].children[0].live_tail;
    assert_eq!(
        tail,
        &[
            "agent • two",
            "agent • three",
            "agent • four",
            "agent • five",
            "agent • six",
        ]
    );

    state.apply_activity_event(ActivityEvent::Delta {
        id: assistant,
        preview: "six\n".to_string(),
    });
    let tail = &project_cards(&state)[0].children[0].live_tail;
    assert_eq!(tail[3], "agent • six");
    assert_eq!(tail[4], "agent • six");
}

#[test]
fn subagent_card_live_tail_uses_plain_category_labels_without_duplicates() {
    let mut state = MissionControlState::default();
    append_subagent_card_batch(&mut state, "plain-categories", &[ActivityStatus::Running]);
    let task = ActivityId::new("plain-categories/g1");
    for (id, kind, label) in [
        (
            "diagnostic",
            ActivityKind::Diagnostic,
            "diagnostic • checking state",
        ),
        ("hook", ActivityKind::Hook, "hook"),
        (
            "provider",
            ActivityKind::ProviderContextInjection,
            "provider context injection • loaded instructions",
        ),
        (
            "batch",
            ActivityKind::SubagentBatch,
            "subagent batch • 2 tasks",
        ),
        (
            "compact",
            ActivityKind::Compaction,
            "compaction • reclaim context",
        ),
    ] {
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new(format!("plain-categories/g1/{id}")),
            parent_id: Some(task.clone()),
            kind,
            status: ActivityStatus::Success,
            metadata: ActivityMetadata::new(label),
        });
    }

    let tail = &project_cards(&state)[0].children[0].live_tail;
    assert_eq!(
        tail,
        &[
            "diagnostic • checking state",
            "hook",
            "provider context injection • loaded instructions",
            "subagent batch • 2 tasks",
            "compaction • reclaim context",
        ]
    );
}

#[test]
fn transcript_timestamps_render_inline_and_stay_out_of_copy() {
    let local_timestamp =
        chrono::TimeZone::with_ymd_and_hms(&chrono::Local, 2024, 1, 2, 3, 4, 5).unwrap();
    let timestamp = local_timestamp.with_timezone(&chrono::Utc);
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "answer".into(),
    });
    state.set_transcript_timestamp_for_test(0, local_timestamp);

    let lines = visual_lines(&state, 24);
    let header = line_text(&lines[0].line);
    assert_eq!(UnicodeWidthStr::width(header.as_str()), 24);
    assert!(header.ends_with(" 03:04:05"), "{header:?}");
    assert_eq!(lines[0].copy_text, "Agent");
    assert!(!state.transcript_visual_text().contains("03:04:05"));

    let mut user = MissionControlState::default();
    user.apply_output_event_at(
        &OutputEvent::UserPrompt {
            text: "hello".into(),
        },
        Some(timestamp),
    );
    let user_lines = visual_lines(&user, 24);
    assert_eq!(line_text(&user_lines[1].line), " 03:04:05 | User: hello ");
    assert_eq!(user_lines[1].copy_text, "User: hello");
    assert!(user_lines[1].copyable);
    assert!(!user_lines[0].copyable);
    assert!(!user_lines[2].copyable);
    assert_eq!(user_lines[0].copy_text, "");
    assert_eq!(user_lines[2].copy_text, "");
    assert!(!user.transcript_visual_text().contains("03:04:05"));
    assert!(
        user_lines[1]
            .line
            .spans
            .iter()
            .all(|span| { span.style.bg == Some(MissionControlTheme::default().surface_panel()) })
    );

    let timestamp_span = user_lines[1]
        .line
        .spans
        .iter()
        .find(|span| span.content.as_ref() == "03:04:05")
        .expect("inline timestamp span");
    assert_eq!(
        timestamp_span.style.fg,
        Some(MissionControlTheme::default().text_muted())
    );
    assert!(timestamp_span.style.add_modifier.contains(Modifier::DIM));
    let user_start = line_text(&user_lines[1].line)
        .find("User: ")
        .expect("user label");
    let timestamp_start = line_text(&user_lines[1].line)
        .find("03:04:05")
        .expect("timestamp");
    for column in timestamp_start..user_start {
        let start = text_position_for_visual_cell(&user, 1, column, 24).expect("prefix start");
        let end = text_position_for_visual_cell(&user, 1, column + 1, 24).expect("prefix end");
        assert_eq!(start.byte, end.byte, "column={column}");
    }
    let start = text_position_for_visual_cell(&user, 1, user_start, 24).expect("user start");
    let end = text_position_for_visual_cell(&user, 1, 24, 24).expect("user end");
    user.start_selection(crate::tui::layout::TuiPane::Transcript, start);
    user.update_selection(crate::tui::layout::TuiPane::Transcript, end);
    assert_eq!(
        user.finish_selection(crate::tui::layout::TuiPane::Transcript, 24),
        Some("User: hello".to_string())
    );
}

#[test]
fn user_prompt_without_timestamp_has_no_dangling_separator() {
    let mut state = MissionControlState::default();
    state.transcript.push_back("you: hello".to_string());

    let lines = visual_lines(&state, 24);
    assert_eq!(lines[1].copy_text, "User: hello");
    assert_eq!(line_text(&lines[1].line), " User: hello            ");
    assert!(!line_text(&lines[1].line).contains(" | "));
    assert_eq!(visual_text_for_width(&state, 24), "User: hello");
}

#[test]
fn user_prompt_multiline_and_empty_copy_keep_logical_newlines() {
    let mut state = MissionControlState::default();
    state
        .transcript
        .push_back("you: first\n\nthird".to_string());
    assert_eq!(visual_text_for_width(&state, 24), "User: first\n\nthird");

    let mut empty = MissionControlState::default();
    empty.transcript.push_back("you: ".to_string());
    let lines = visual_lines(&empty, 24);
    assert_eq!(lines[1].copy_text, "User: ");
    assert_eq!(visual_text_for_width(&empty, 24), "User: ");
}

#[test]
fn user_prompt_inline_prefix_wraps_and_keeps_tiny_rows_full_width() {
    let timestamp = chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2024, 1, 2, 3, 4, 5).unwrap();
    let mut state = MissionControlState::default();
    state.apply_output_event_at(
        &OutputEvent::UserPrompt {
            text: "abc界".into(),
        },
        Some(timestamp),
    );

    for width in [1, 2, 3, 12, 24] {
        let lines = visual_lines(&state, width);
        assert!(
            lines.iter().all(|line| {
                UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
            }),
            "width={width}: {lines:?}"
        );
        assert_eq!(
            visual_text_for_width(&state, width),
            "User: abc界",
            "width={width}"
        );
        assert!(lines.iter().all(|line| visual_line_rows(line, width) == 1));
    }
}

#[test]
fn transcript_timestamp_headers_fit_narrow_widths_without_wrapping() {
    let local_timestamp =
        chrono::TimeZone::with_ymd_and_hms(&chrono::Local, 2024, 1, 2, 3, 4, 5).unwrap();
    let timestamp = local_timestamp.with_timezone(&chrono::Utc);
    let mut state = MissionControlState::default();
    state.apply_output_event_at(
        &OutputEvent::AssistantComplete {
            text: "answer".into(),
        },
        Some(timestamp),
    );

    for width in 1..=12 {
        let lines = visual_lines(&state, width);
        assert_eq!(visual_line_rows(&lines[0], width), 1, "width={width}");
        assert!(lines.iter().all(|line| {
            UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
        }));
    }
}

fn timestamped_long_header_state() -> MissionControlState {
    let mut state = linked_tool_state(
        "timestamp-long-header",
        "very-long-tool-name-hidden-tail",
        "very-long-tool-name-hidden-tail",
        ActivityStatus::Success,
        Vec::new(),
        "safe output",
    );
    let timestamp =
        chrono::TimeZone::with_ymd_and_hms(&chrono::Local, 2024, 1, 2, 3, 4, 5).unwrap();
    state.set_transcript_timestamp_for_test(0, timestamp);
    state
}

#[test]
fn transcript_timestamp_copy_mapping_collapses_tiny_timestamp_headers() {
    let mut state = timestamped_long_header_state();
    for width in 1..=8 {
        let lines = visual_lines(&state, width);
        assert!(
            lines[0].copy_text.is_empty(),
            "width={width}: {:?}",
            lines[0]
        );
        for column in 0..usize::from(width) {
            let start = text_position_for_visual_cell(&state, 0, column, width)
                .expect("timestamp cell start");
            let end = text_position_for_visual_cell(&state, 0, column + 1, width)
                .expect("timestamp cell end");
            assert_eq!(start.byte, end.byte, "width={width} column={column}");
            state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
            state.update_selection(crate::tui::layout::TuiPane::Transcript, end);
            assert_eq!(
                state.finish_selection(crate::tui::layout::TuiPane::Transcript, width),
                None,
                "width={width} column={column}"
            );
        }
    }
}

#[test]
fn transcript_timestamp_copy_mapping_collapses_trailing_region_and_hidden_title() {
    let mut state = timestamped_long_header_state();
    let width = 24;
    let lines = visual_lines(&state, width);
    let header_copy = lines[0].copy_text.clone();
    assert_eq!(header_copy, "✓ Tool • very-");
    assert!(!header_copy.contains("hidden-tail"));
    let rendered = line_text(&lines[0].line);
    assert!(rendered.ends_with(" 03:04:05"), "{rendered:?}");
    let timestamp_start = usize::from(width) - "03:04:05".len();

    for start_column in [timestamp_start - 1, timestamp_start] {
        let start = text_position_for_visual_cell(&state, 0, start_column, width)
            .expect("trailing-region start");
        let end = text_position_for_visual_cell(&state, 0, usize::from(width), width)
            .expect("timestamp end");
        assert_eq!(start.byte, end.byte, "start_column={start_column}");
        state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
        state.update_selection(crate::tui::layout::TuiPane::Transcript, end);
        assert_eq!(
            state.finish_selection(crate::tui::layout::TuiPane::Transcript, width),
            None,
            "start_column={start_column}"
        );
    }

    let start = text_position_for_visual_cell(&state, 0, 1, width).expect("header start");
    let end =
        text_position_for_visual_cell(&state, 0, usize::from(width), width).expect("header end");
    state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
    state.update_selection(crate::tui::layout::TuiPane::Transcript, end);
    let copied = state
        .finish_selection(crate::tui::layout::TuiPane::Transcript, width)
        .expect("visible header copy");
    assert_eq!(copied, header_copy);
    assert!(!copied.contains("hidden-tail"));
}

#[test]
fn unchanged_projection_reuses_shared_card_and_thinking_invalidates_only_changed_entry() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "prompt".into(),
    });
    reset_project_entry_count_for_test();
    let first_user = cached_card_ptr_for_test(&state, 0);
    let second_user = cached_card_ptr_for_test(&state, 0);
    assert_eq!(first_user, second_user);
    assert_eq!(project_entry_count_for_test(), 1);

    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "first".into(),
    });
    let cards = project_cards(&state);
    assert_eq!(cards[1].body, "first");
    let cached_user = cached_card_ptr_for_test(&state, 0);
    assert_eq!(first_user, cached_user);

    reset_project_entry_count_for_test();
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: " second".into(),
    });
    let cards = project_cards(&state);
    assert_eq!(cards[1].body, "first second");
    assert_eq!(project_entry_count_for_test(), 1);
    assert_eq!(first_user, cached_card_ptr_for_test(&state, 0));
}

#[test]
#[ignore = "release-mode transcript projection measurement; run with --release --ignored --nocapture"]
fn transcript_projection_and_thinking_measurement() {
    let mut state = MissionControlState::default();
    for index in 0..500 {
        state.transcript.push_back(format!(
            "assistant: entry {index} {}",
            "wrapped ".repeat(40)
        ));
    }
    let _ = visible_scrollback_visual_lines(&state, 80, 20, 200);
    reset_project_entry_count_for_test();
    let started = std::time::Instant::now();
    for _ in 0..100 {
        let _ = visible_scrollback_visual_lines(&state, 80, 20, 200);
    }
    eprintln!(
        "transcript_cache unchanged_frames=100 elapsed_us={} projected_cards={} entry_hash_bytes=0 shared_cards=true backend=projection physical_terminal=false",
        started.elapsed().as_micros(),
        project_entry_count_for_test()
    );

    for (label, width, focus) in [
        (
            "narrow_prompt_focus",
            40,
            crate::tui::state::TuiFocusPane::Prompt,
        ),
        (
            "wide_transcript_focus",
            120,
            crate::tui::state::TuiFocusPane::Transcript,
        ),
    ] {
        state.focus_pane = focus;
        let started = std::time::Instant::now();
        let visible = visible_scrollback_visual_lines(&state, width, 20, 200);
        eprintln!(
            "transcript_scenario name={} elapsed_us={} visible_lines={} width={} backend=projection physical_terminal=false",
            label,
            started.elapsed().as_micros(),
            visible.lines.len(),
            width
        );
    }
    state.start_selection(
        crate::tui::layout::TuiPane::Transcript,
        crate::tui::input::selection::TextPosition::new(0, 0, 0),
    );
    state.update_selection(
        crate::tui::layout::TuiPane::Transcript,
        crate::tui::input::selection::TextPosition::new(20, 0, 20),
    );
    let started = std::time::Instant::now();
    let selected = state.visible_transcript_lines(80, 20);
    eprintln!(
        "transcript_scenario name=selection elapsed_us={} visible_lines={} width=80 backend=projection physical_terminal=false",
        started.elapsed().as_micros(),
        selected.lines.len()
    );

    let mut streaming = MissionControlState::default();
    let started = std::time::Instant::now();
    reset_project_entry_count_for_test();
    for _ in 0..100 {
        streaming.apply_output_event(&OutputEvent::ThinkingSummaryDelta { text: "x".into() });
        let _ = visible_scrollback_visual_lines(&streaming, 80, 20, 0);
    }
    eprintln!(
        "transcript_thinking deltas=100 elapsed_us={} projected_cards={} appended_bytes={} backend=projection physical_terminal=false",
        started.elapsed().as_micros(),
        project_entry_count_for_test(),
        streaming.thinking_append_work_bytes
    );
}

#[test]
fn unchanged_scrollback_reuses_visual_blocks_and_wrapped_rows() {
    let mut state = MissionControlState::default();
    state
        .transcript
        .extend((0..8).map(|index| format!("session: cached entry {index} wrapped text")));
    state.invalidate_transcript_cache();

    reset_visual_cache_counters_for_test();
    let first = visible_scrollback_visual_lines(&state, 40, 12, 0);
    assert!(visual_block_rebuild_count_for_test() > 0);
    assert!(visual_row_measurement_count_for_test() > 0);
    let first_text = first
        .lines
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>();

    reset_visual_cache_counters_for_test();
    let second = visible_scrollback_visual_lines(&state, 40, 12, 0);
    assert_eq!(visual_block_rebuild_count_for_test(), 0);
    assert_eq!(visual_row_measurement_count_for_test(), 0);
    assert_eq!(
        second
            .lines
            .iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>(),
        first_text
    );

    reset_visual_cache_counters_for_test();
    let _ = visible_scrollback_visual_lines(&state, 41, 12, 0);
    assert!(visual_block_rebuild_count_for_test() > 0);
    assert!(visual_row_measurement_count_for_test() > 0);

    state.focus_transcript();
    reset_visual_cache_counters_for_test();
    let _ = visible_scrollback_visual_lines(&state, 41, 12, 0);
    assert!(visual_block_rebuild_count_for_test() > 0);
    assert!(visual_row_measurement_count_for_test() > 0);

    let themed = MissionControlTheme::from_runtime_appearance(
        &crate::appearance::RuntimeAppearance::default(),
        1,
    );
    assert!(state.set_theme(themed, false));
    reset_visual_cache_counters_for_test();
    let _ = visible_scrollback_visual_lines(&state, 41, 12, 0);
    assert!(visual_block_rebuild_count_for_test() > 0);
    assert!(visual_row_measurement_count_for_test() > 0);

    state.transcript[0] = "session: changed content".to_string();
    state.invalidate_transcript_cache();
    reset_visual_cache_counters_for_test();
    let changed = visible_scrollback_visual_lines(&state, 41, u16::MAX, 0);
    assert!(visual_block_rebuild_count_for_test() > 0);
    assert!(
        changed
            .lines
            .iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>()
            .join("\n")
            .contains("changed content")
    );
}

#[test]
fn grouped_blocks_and_front_pruning_keep_cached_rows_and_lines_distinct() {
    let mut grouped = MissionControlState::default();
    grouped.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
        text: "first reasoning".to_string(),
    });
    reset_visual_cache_counters_for_test();
    let _ = visible_scrollback_visual_lines(&grouped, 40, 20, 0);
    reset_visual_cache_counters_for_test();
    grouped.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
        text: "second reasoning".to_string(),
    });
    let expanded = visible_scrollback_visual_lines(&grouped, 40, 20, 0);
    assert!(visual_block_rebuild_count_for_test() > 0);
    let expanded_text = expanded
        .lines
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(expanded_text.contains("first reasoning"));
    assert!(expanded_text.contains("second reasoning"));
    reset_visual_cache_counters_for_test();
    let _ = visible_scrollback_visual_lines(&grouped, 40, 20, 0);
    assert_eq!(visual_block_rebuild_count_for_test(), 0);
    assert_eq!(visual_row_measurement_count_for_test(), 0);

    let mut pruning = MissionControlState::default();
    pruning
        .transcript
        .extend((0..500).map(|index| format!("session: entry {index}")));
    pruning.invalidate_transcript_cache();
    reset_visual_cache_counters_for_test();
    let _ = visible_scrollback_visual_lines(&pruning, 40, u16::MAX, 0);
    reset_visual_cache_counters_for_test();
    pruning.apply_output_event(&OutputEvent::UserPrompt {
        text: "after pruning".to_string(),
    });
    let after_pruning = visible_scrollback_visual_lines(&pruning, 40, u16::MAX, 0);
    assert!(visual_block_rebuild_count_for_test() > 0);
    assert!(visual_block_rebuild_count_for_test() <= 2);
    assert!(
        after_pruning
            .lines
            .iter()
            .any(|line| line_text(&line.line).contains("after pruning"))
    );
    let uncached_after_pruning = {
        pruning.invalidate_transcript_cache();
        visible_scrollback_visual_lines(&pruning, 40, u16::MAX, 0)
    };
    assert_eq!(
        after_pruning
            .lines
            .iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>(),
        uncached_after_pruning
            .lines
            .iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>()
    );
    assert!(visual_block_width_count_for_test(&pruning) <= 4);
}

#[test]
fn transcript_width_cache_evicts_oldest_width_from_every_cache() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "width cache prompt".into(),
    });
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "width cache response with enough text to wrap".into(),
    });

    let widths = [12, 24, 36, 48, 60];
    let expected_oldest = state
        .cached_transcript_lines(widths[0])
        .into_iter()
        .map(|line| line_text(&line))
        .collect::<Vec<_>>();
    for &width in &widths {
        let _ = state.transcript_visual_rows(width);
        let _ = visible_scrollback_visual_lines(&state, width, u16::MAX, 0);
        assert_eq!(
            visual_width_cache_presence_for_test(&state, width),
            [true; 4],
            "width {width} was not retained in every cache"
        );
    }

    assert_eq!(
        visual_width_cache_presence_for_test(&state, widths[0]),
        [false; 4],
        "oldest width was not evicted from every cache"
    );
    for &width in &widths[1..] {
        assert_eq!(
            visual_width_cache_presence_for_test(&state, width),
            [true; 4],
            "width {width} was evicted unexpectedly"
        );
    }

    reset_visual_cache_counters_for_test();
    let revisited = state
        .cached_transcript_lines(widths[0])
        .into_iter()
        .map(|line| line_text(&line))
        .collect::<Vec<_>>();
    assert!(visual_block_rebuild_count_for_test() > 0);
    assert_eq!(revisited, expected_oldest);

    let _ = state.transcript_visual_rows(widths[0]);
    let _ = visible_scrollback_visual_lines(&state, widths[0], u16::MAX, 0);
    assert_eq!(
        visual_width_cache_presence_for_test(&state, widths[0]),
        [true; 4]
    );
}
