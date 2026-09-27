use super::*;
use serde_json::json;

fn nested_call(state: &mut MissionControlState, id: &str, status: ActivityStatus, output: &str) {
    let id = ActivityId::new(id);
    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: Some(ActivityId::new("batch")),
        kind: ActivityKind::Tool,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("read"),
    });
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id,
        detail: crate::output::ToolActivityDetail {
            tool_name: "read".into(),
            label: "read".into(),
            params: json!({"paths":["src/settings.rs"]}),
            metadata: json!({}),
            status,
            output: output.into(),
            applied_diff: None,
        },
    });
}

#[test]
fn code_mode_live_calls_refresh_cached_card_and_keep_old_failures_visible() {
    let mut state = tool_card_state(
        "batch",
        "code_mode",
        ActivityStatus::Running,
        json!({"intent":"Inspect configuration", "code":"hidden script"}),
        json!({}),
        "",
    );
    let before = visual_text_for_width(&state, 80);
    assert!(before.contains("Code Mode • 0 calls"));
    assert!(!before.contains("pending"));
    assert!(before.contains("No tool calls yet"));
    assert!(before.contains("Intent: Inspect configuration"));
    assert_eq!(before.matches("Inspect configuration").count(), 1);
    let lines = visual_lines(&state, 48);
    let rendered = lines
        .iter()
        .map(|line| rendered_line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(rendered.contains('╭'), "{rendered}");
    assert!(
        rendered.contains("│ Intent: Inspect configuration"),
        "{rendered}"
    );
    assert!(rendered.contains('╰'), "{rendered}");
    let intent_row = lines
        .iter()
        .position(|line| line.copy_text.starts_with("Intent:"))
        .unwrap();
    let intent_line = rendered_line_text(&lines[intent_row].line);
    let column =
        unicode_width::UnicodeWidthStr::width(&intent_line[..intent_line.find("Intent:").unwrap()]);
    let position = text_position_for_visual_cell(&state, intent_row, column, 48).unwrap();
    assert!(visual_text_for_width(&state, 48)[position.byte..].starts_with("Intent:"));
    assert!(!before.contains("hidden script"));
    nested_call(
        &mut state,
        "first",
        ActivityStatus::Failed,
        "missing configuration file",
    );
    for index in 0..5 {
        nested_call(
            &mut state,
            &format!("read-{index}"),
            ActivityStatus::Success,
            "hidden file contents",
        );
    }
    nested_call(&mut state, "current", ActivityStatus::Running, "");
    let text = visual_text_for_width(&state, 80);
    assert!(text.contains("6 calls completed · 1 failed"), "{text}");
    assert!(
        text.contains("✗ read: missing configuration file"),
        "{text}"
    );
    assert!(text.contains("● read  src/settings.rs"), "{text}");
    assert!(!text.contains("hidden file contents"));
    let rendered = visual_lines(&state, 80);
    let call = rendered
        .iter()
        .find(|line| line.copy_text.contains("● read  src/settings.rs"))
        .unwrap();
    assert!(rendered_line_text(&call.line).contains("│ ● read"));
    assert!(call.line.spans.iter().any(|span| {
        span.content.contains("● read")
            && span.style.bg == Some(state.theme.surface_background())
            && span.style.fg == Some(state.theme.text_command())
    }));
    assert_eq!(state.transcript.len(), 1);
    let current = state.nodes[&ActivityId::new("current")]
        .tool_detail
        .clone()
        .unwrap();
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id: ActivityId::new("current"),
        detail: crate::output::ToolActivityDetail {
            tool_name: "mcp__demo__lookup".into(),
            output: "hidden nested MCP result".into(),
            status: ActivityStatus::Success,
            ..current
        },
    });
    state.apply_activity_event(ActivityEvent::Delta {
        id: ActivityId::new("current"),
        preview: "hidden nested MCP result".into(),
    });
    let text = visual_text_for_width(&state, 80);
    assert!(text.contains("✓ mcp__demo__lookup"), "{text}");
    assert!(!text.contains("hidden nested MCP result"), "{text}");
}

#[test]
fn code_mode_completion_shows_audit_counts_and_safe_changed_paths_in_narrow_copy() {
    let state = tool_card_state(
        "batch",
        "code_mode",
        ActivityStatus::Success,
        json!({"intent":"Update 界 defaults\u{1b}[31m", "code":"hidden script"}),
        json!({"code_mode_execution":{
            "inner_calls":102, "successful":102, "recoverable_failures":0, "unknown_outcomes":0,
            "elapsed_ms":1200, "actions":[{"tool":"read"},{"tool":"read"},{"tool":"hash_edit"}],
            "actions_omitted":99, "changed_path_count":5, "changed_paths_incomplete":true,
            "changed_paths":["src/界.rs","src/settings.rs","src/third.rs","src/fourth.rs"], "warnings":[]
        }}),
        "{\"value\":\"hidden return value\"}",
    );
    let card = &project_cards(&state)[0];
    assert_eq!(card.role, TranscriptCardRole::CodeMode);
    assert_eq!(card.title, "Code Mode • 102 calls • 1.2s");
    for width in [8, 18, 80] {
        let text = visual_text_for_width(&state, width);
        assert!(text.contains("Intent: Update 界 defaults"), "{text}");
        assert_eq!(text.matches("Update 界 defaults").count(), 1);
        assert!(text.contains("hash_edit ×1 · read ×2"), "{text}");
        assert!(text.contains("99 calls not listed"), "{text}");
        assert!(text.contains("✓ 102 succeeded"), "{text}");
        assert!(text.contains("at least 5 tracked files changed"), "{text}");
        assert!(text.contains("src/界.rs"), "{text}");
        assert!(text.contains("2 more tracked files"), "{text}");
        assert!(!text.contains('\u{1b}'));
        assert!(!text.contains("hidden"));
        assert!(!text.contains("src/fourth.rs"));
    }
}

#[test]
fn code_mode_script_success_does_not_hide_nested_failures_or_unknown_outcomes() {
    let mut state = tool_card_state(
        "batch",
        "code_mode",
        ActivityStatus::Success,
        json!({"code":"return null;"}),
        json!({"code_mode_execution":{
            "inner_calls":3, "successful":1, "recoverable_failures":1, "unknown_outcomes":1,
            "elapsed_ms":420, "actions":[], "warnings":["Some effects may be untracked"]
        }}),
        "{\"value\":null}",
    );
    nested_call(
        &mut state,
        "failed",
        ActivityStatus::Failed,
        "missing configuration file",
    );
    let text = visual_text_for_width(&state, 80);
    assert!(!text.contains("Intent:"), "{text}");
    assert!(
        text.contains("Model response: token estimate unavailable"),
        "{text}"
    );
    assert!(
        text.contains("⚠ Script completed · 1 succeeded · 1 failed · 1 unknown outcome"),
        "{text}"
    );
    assert!(
        text.contains("✗ read: missing configuration file"),
        "{text}"
    );
    assert!(text.contains("⚠ Some effects may be untracked"), "{text}");
    assert_eq!(
        project_cards(&state)[0].status,
        TranscriptCardStatus::Success
    );
    let lines = visual_lines(&state, 120);
    let warning = lines
        .iter()
        .find(|line| line.copy_text.contains("⚠ Script completed"))
        .unwrap();
    assert!(
        warning.line.spans.iter().any(|span| span.style.fg
            == Some(state.theme.activity_status_color(ActivityStatus::Running)))
    );
}

#[test]
fn code_mode_termination_keeps_partial_changes_and_cancellation_visible() {
    for status in [ActivityStatus::Failed, ActivityStatus::Canceled] {
        let state = tool_card_state(
            "batch",
            "code_mode",
            status,
            json!({"code":"throw new Error('stopped')"}),
            json!({"code_mode_execution":{
                "inner_calls":2, "successful":1, "recoverable_failures":0, "unknown_outcomes":1,
                "changed_path_count":1, "changed_paths":["src/settings.rs"], "warnings":[]
            }}),
            "{\"status\":\"terminated\",\"error\":\"JavaScript runtime limit exceeded\"}",
        );
        let text = visual_text_for_width(&state, 80);
        assert!(text.contains("1 unknown outcome"), "{text}");
        assert!(
            text.contains("Completed actions remain applied; no rollback"),
            "{text}"
        );
        assert!(text.contains("1 tracked file changed"), "{text}");
        assert!(text.contains("src/settings.rs"), "{text}");
        if status == ActivityStatus::Failed {
            assert!(text.contains("JavaScript runtime limit exceeded"), "{text}");
        } else {
            assert!(text.contains("Script canceled"), "{text}");
        }
    }
}

#[test]
fn code_mode_live_call_motion_matches_other_cards_without_changing_copy_or_cache() {
    let mut state = tool_card_state(
        "batch",
        "code_mode",
        ActivityStatus::Running,
        json!({"intent":"Inspect ● configuration", "code":"hidden script"}),
        json!({}),
        "",
    );
    state.start_running_prompt("work".into());
    state.activity_motion.run_namespace = Some("batch".into());
    for (id, status) in [
        ("batch/succeeded", ActivityStatus::Success),
        ("batch/failed", ActivityStatus::Failed),
        ("batch/canceled", ActivityStatus::Canceled),
        ("batch/current", ActivityStatus::Running),
    ] {
        nested_call(&mut state, id, status, "");
    }
    let visible_text = |state: &MissionControlState| {
        crate::tui::transcript_projection::visible_transcript_lines(state, 80, 40)
            .lines
            .iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let copy = state.transcript_visual_text();
    let first = visible_text(&state);
    assert_eq!(
        first.matches(state.activity_spinner()).count(),
        2,
        "{first}"
    );
    assert!(first.contains("Inspect ● configuration"));
    assert!(first.contains('✓') && first.contains('✗') && first.contains('⊘'));
    let cached = std::sync::Arc::clone(&state.transcript_cache.borrow().visual_blocks[&80][&0]);
    state.activity_motion.phase = 1;
    assert_ne!(first, visible_text(&state));
    assert_eq!(state.transcript_visual_text(), copy);
    assert!(std::sync::Arc::ptr_eq(
        &cached,
        &state.transcript_cache.borrow().visual_blocks[&80][&0]
    ));
    for width in [1, 2, 3, 4, 8, 16] {
        let original = visible_scrollback_visual_lines(&state, width, 40, 0);
        let animated =
            crate::tui::transcript_projection::visible_transcript_lines(&state, width, 40);
        for (before, after) in original.lines.iter().zip(&animated.lines) {
            assert_eq!(before.line.width(), after.width());
        }
    }
    state.reduced_motion = true;
    let still = visible_text(&state);
    assert!(!still.contains(state.activity_spinner()));
    state.reduced_motion = false;
    state.activity_motion.run_namespace = Some("next-run/".into());
    assert_eq!(visible_text(&state), still);
    state.activity_motion.run_namespace = Some("batch".into());
    let completed = ActivityEvent::Finished {
        id: ActivityId::new("batch/current"),
        status: ActivityStatus::Success,
        metadata: None,
    };
    state.observe_live_card_completion(&completed, std::time::Instant::now());
    state.apply_activity_event(completed);
    let finished_call = visible_text(&state);
    assert_eq!(finished_call.matches(state.activity_spinner()).count(), 1);
    let accented = crate::tui::transcript_projection::visible_transcript_lines(&state, 80, 40);
    assert_eq!(
        accented
            .lines
            .iter()
            .flat_map(|line| &line.spans)
            .filter(|span| span.content == "✓"
                && span.style.add_modifier.contains(Modifier::UNDERLINED))
            .count(),
        1
    );
    state.apply_activity_event(ActivityEvent::Finished {
        id: ActivityId::new("batch"),
        status: ActivityStatus::Success,
        metadata: None,
    });
    let finished = visible_text(&state);
    assert!(!finished.contains(state.activity_spinner()));
    assert!(
        finished.contains("1 failed · 1 unknown outcome"),
        "{finished}"
    );
}
