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
    assert!(before.contains("Code Mode • running"));
    assert!(before.contains("Inspect configuration"));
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
    for width in [18, 80] {
        let text = visual_text_for_width(&state, width);
        assert!(text.contains("Update 界 defaults"), "{text}");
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
