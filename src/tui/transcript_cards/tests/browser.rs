use super::*;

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
