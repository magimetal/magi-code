use super::*;

#[test]
fn transcript_render_scroll_tails_overflow_and_supports_manual_scrollback() {
    let mut state = MissionControlState::default();
    for line in 0..10 {
        state.push_transcript(format!("line {line}"));
    }

    let expected_overflow = state.transcript_visual_rows(80).saturating_sub(4);

    assert_eq!(state.transcript_render_scroll(4, 80), expected_overflow);

    assert!(state.scroll_transcript_mouse_up(4, 80));
    assert_eq!(
        state.transcript_scroll_offset(),
        usize::from(MOUSE_WHEEL_SCROLL_ROWS)
    );
    assert_eq!(
        state.transcript_render_scroll(4, 80),
        expected_overflow.saturating_sub(usize::from(MOUSE_WHEEL_SCROLL_ROWS))
    );

    assert!(state.scroll_transcript_mouse_down(4, 80));
    assert_eq!(state.transcript_scroll_offset(), 0);
    assert_eq!(state.transcript_render_scroll(4, 80), expected_overflow);
}

#[test]
fn transcript_render_scroll_counts_wrapped_visual_rows() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "abcdefghijabcdefghijabcdefghijabcdefghij".to_string(),
    });

    let visual_rows = state.transcript_visual_rows(10);
    let initial_scroll = state.transcript_render_scroll(3, 10);
    assert!(visual_rows > 5);
    assert!(initial_scroll > 0);

    assert!(state.scroll_transcript_mouse_up(3, 10));
    assert!(state.transcript_render_scroll(3, 10) < initial_scroll);
}

#[test]
fn transcript_render_scroll_counts_word_wrapped_rows() {
    let state = MissionControlState {
        transcript: vec![
            "assistant: alpha beta gamma delta epsilon zeta eta theta iota SENTINEL".to_string(),
        ]
        .into(),
        ..Default::default()
    };

    let raw_rows =
        crate::tui::transcript::ratatui_wrapped_visual_rows(&state.transcript.join("\n"), 18);
    let display_rows = state.transcript_visual_rows(18);
    let expected_overflow = display_rows.saturating_sub(3);

    assert_eq!(raw_rows, 5);
    assert!(display_rows > raw_rows);
    assert_eq!(state.transcript_scroll_overflow(3, 18), expected_overflow);
    assert_eq!(state.transcript_render_scroll(3, 18), expected_overflow);
}

#[test]
fn transcript_render_scroll_keeps_usize_offsets_above_u16_max() {
    let state = MissionControlState {
        transcript: vec![format!("error: {}", "x".repeat(70_000))].into(),
        ..Default::default()
    };

    let scroll = state.transcript_render_scroll(1, 1);

    assert!(scroll > usize::from(u16::MAX), "scroll was {scroll}");
}

#[test]
fn transcript_mouse_hit_testing_uses_word_wrap_for_spaces_and_long_words() {
    let state = MissionControlState {
        transcript: vec!["assistant: alpha beta supercalifragilistic".to_string()].into(),
        ..Default::default()
    };
    let visual = state.transcript_visual_text();

    assert_eq!(state.transcript_visual_rows(8), 10);
    assert_eq!(
        state
            .transcript_text_position_for_cell(2, 1, 10, 8)
            .map(|position| position.byte),
        Some(visual.find("alpha").unwrap().saturating_sub(2))
    );
    assert_eq!(
        state
            .transcript_text_position_for_cell(2, 3, 10, 8)
            .map(|position| position.byte),
        visual.find("alpha")
    );
    assert_eq!(
        state
            .transcript_text_position_for_cell(3, 1, 10, 8)
            .map(|position| position.byte),
        Some(visual.find("alpha").unwrap() + 4)
    );
    assert_eq!(
        state
            .transcript_text_position_for_cell(6, 1, 10, 8)
            .map(|position| position.byte),
        Some(visual.find("supercalifragilistic").unwrap() + 11)
    );
}

#[test]
fn transcript_timestamps_preserve_live_replacements_and_prune_with_rows() {
    let first = chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2024, 1, 2, 3, 4, 5).unwrap();
    let second = chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2024, 1, 2, 3, 4, 6).unwrap();
    let mut assistant = MissionControlState::default();
    assistant.apply_output_event_at(
        &OutputEvent::AssistantDelta {
            text: "streamed".into(),
        },
        Some(first),
    );
    assistant.apply_output_event_at(
        &OutputEvent::AssistantComplete {
            text: "streamed final".into(),
        },
        Some(second),
    );
    assert_eq!(
        assistant.transcript_timestamp(0),
        Some(first.with_timezone(&chrono::Local))
    );

    let call = test_tool_call("timestamp-tool", "read", serde_json::json!({"path":"a"}));
    let result = test_tool_result("read", true, "ok", serde_json::json!({}));
    let summary = crate::output::tool_display_summary(&call, &result);
    let mut tool = MissionControlState::default();
    tool.apply_output_event_at(
        &OutputEvent::ToolStarted {
            call: Box::new(call.clone()),
            label: "read".into(),
        },
        Some(first),
    );
    tool.apply_output_event_at(
        &OutputEvent::ToolResult {
            changed_paths: Vec::new(),
            call: Box::new(call),
            result: Box::new(result),
            summary: Box::new(summary),
        },
        Some(second),
    );
    assert_eq!(
        tool.transcript_timestamp(0),
        Some(first.with_timezone(&chrono::Local))
    );

    for index in 0..500 {
        tool.apply_output_event_at(
            &OutputEvent::Diagnostic {
                level: "info".into(),
                message: format!("row {index}"),
            },
            Some(second),
        );
    }
    assert!(tool.transcript.index_base() > 0);
    assert!(!tool.transcript.timestamps().contains_key(&0));
    assert_eq!(
        tool.transcript_timestamp(0),
        Some(second.with_timezone(&chrono::Local))
    );

    tool.reset_for_new_session();
    assert!(tool.transcript.timestamps().is_empty());
}
