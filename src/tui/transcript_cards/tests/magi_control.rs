use super::*;
use serde_json::json;

#[test]
fn magi_control_usage_card_keeps_percentage_reported_to_model() {
    let output = "context window: 37% used (37500/100000) tokens";
    let mut state = tool_card_state(
        "usage",
        "magi_control",
        ActivityStatus::Success,
        json!({"action":"context_usage", "context":"ignored context"}),
        json!({"action":"context_usage", "percentage":37, "current_tokens":37500, "max_tokens":100000}),
        output,
    );
    state.context_usage = Some(crate::tui::state::ContextUsageState {
        current_tokens: 90000,
        max_tokens: 100000,
        ..Default::default()
    });

    let card = &project_cards(&state)[0];
    assert_eq!(card.role, TranscriptCardRole::MagiControl);
    assert_eq!(card.title, "Magi Control • Context Usage");
    assert_eq!(card.body, output);
    let copied = visual_text_for_width(&state, 24);
    assert!(copied.contains(output));
    assert!(!copied.contains("90%"));
    assert!(!copied.contains("ignored context"));
    assert!(!copied.contains("Tool •"));
}

#[test]
fn magi_control_compact_shows_full_safe_context_from_start_to_finish() {
    let context = format!(
        "Preserve decisions:\n\n  - Keep indentation\n  - Keep 界 text\n{}\nNext steps:\nRun checks\napi_key=sk-secret123456789\nFinal instruction\u{1b}[31m",
        "long handoff line ".repeat(100)
    );
    let safe_context = context
        .replace("sk-secret123456789", "<redacted>")
        .replace("\u{1b}[31m", "");
    let call = crate::providers::ToolCall {
        id: "compact".into(),
        name: "magi_control".into(),
        arguments: json!({"action":"compact", "context":context}),
    };
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::ToolStarted {
        call: Box::new(call.clone()),
        label: "magi_control".into(),
    });
    let card = &project_cards(&state)[0];
    assert_eq!(card.title, "Magi Control • Compact");
    assert_eq!(card.status, TranscriptCardStatus::Running);
    assert_eq!(card.body, safe_context);

    let output = "compaction requested; execution will continue automatically after compaction";
    let result = crate::tools::ToolResult {
        tool_name: "magi_control".into(),
        success: true,
        content: output.into(),
        metadata: json!({"action":"compact"}),
        display: Default::default(),
    };
    state.apply_output_event(&OutputEvent::ToolResult {
        changed_paths: Vec::new(),
        summary: Box::new(crate::output::tool_display_summary(&call, &result)),
        call: Box::new(call),
        result: Box::new(result),
    });
    let card = &project_cards(&state)[0];
    assert_eq!(card.status, TranscriptCardStatus::Success);
    assert_eq!(card.body, format!("{output}\n\n{safe_context}"));

    for width in [12, 80] {
        let copied = visual_text_for_width(&state, width);
        for line in safe_context.lines() {
            assert!(copied.contains(line));
        }
        assert!(!copied.contains("sk-secret123456789"));
        assert!(!copied.contains('\u{1b}'));
        let rendered = visual_lines(&state, width);
        let activity = activity_card_visual_lines(
            &state,
            state.nodes.values().next().expect("control activity"),
            width,
            false,
        );
        for lines in [&rendered, &activity] {
            assert!(lines.iter().any(|line| line.copy_text.contains("Final")));
            for line in lines {
                let text = line_text(&line.line);
                assert!(!text.contains("sk-secret123456789"));
                assert!(!text.contains('\u{1b}'));
            }
        }
    }
}

#[test]
fn magi_control_cards_keep_results_without_context_and_on_failure() {
    for (action, status, output) in [
        ("compact", ActivityStatus::Success, "compaction requested"),
        (
            "compact",
            ActivityStatus::Failed,
            "magi_control action `compact` is disabled",
        ),
        (
            "context_usage",
            ActivityStatus::Failed,
            "current context-window usage is unavailable",
        ),
        ("compact", ActivityStatus::Failed, "prompt canceled"),
    ] {
        let state = tool_card_state(
            "control",
            "magi_control",
            status,
            json!({"action":action}),
            json!({}),
            output,
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.body, output);
        assert_eq!(
            card.status,
            if output == "prompt canceled" {
                TranscriptCardStatus::Canceled
            } else {
                transcript_status_from_activity(status)
            }
        );
        assert!(visual_text(&state).contains(output));
    }
}
