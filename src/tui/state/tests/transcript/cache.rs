use super::*;

#[test]
fn transcript_cache_invalidates_after_tool_error_and_reset_entries() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "hi".to_string(),
    });
    let _ = state.cached_transcript_lines(80);
    let _ = state.transcript_visual_rows(8);
    assert!(
        state
            .transcript_cache
            .borrow()
            .visual_lines
            .contains_key(&80)
    );
    assert!(state.transcript_cache.borrow().visual_rows.contains_key(&8));

    apply_tool_started(
        &mut state,
        test_tool_call(
            "call_write",
            "write",
            serde_json::json!({"path":"file.txt","content":"hi"}),
        ),
        "write file.txt",
    );
    assert!(state.transcript_cache.borrow().visual_lines.is_empty());

    let _ = state.transcript_visual_rows(8);
    state.record_error_transcript("boom");
    assert!(state.transcript_cache.borrow().visual_rows.is_empty());

    let _ = state.transcript_visual_rows(8);
    state.reset_for_new_session();
    assert!(state.transcript_cache.borrow().visual_rows.is_empty());
}

#[test]
fn non_anchor_reasoning_revision_invalidates_grouped_visual_geometry() {
    let mut state = MissionControlState::default();
    for (item_id, text) in [("rs_a", "first"), ("rs_b", "short")] {
        state.apply_output_event(&OutputEvent::ThinkingSummaryCompleteIdentified {
            text: text.to_string(),
            item_id: Some(item_id.to_string()),
            turn_id: Some("turn_1".to_string()),
        });
    }
    let rows_before = state.transcript_visual_rows(20);

    state.apply_output_event(&OutputEvent::ThinkingSummaryCompleteIdentified {
        text: "expanded reasoning member ".repeat(20),
        item_id: Some("rs_b".to_string()),
        turn_id: Some("turn_1".to_string()),
    });

    assert!(state.transcript_cache.borrow().scrollbar_rows.is_empty());
    assert!(state.transcript_visual_rows(20) > rows_before);
}

#[test]
fn transcript_rollover_rebases_cached_reasoning_group_anchor() {
    let mut state = MissionControlState::default();
    for index in 0..498 {
        state.push_transcript(format!("info: line {index}"));
    }
    state.push_transcript("thinking: first".to_string());
    state.push_transcript("thinking: second".to_string());
    assert_eq!(project_cards(&state).last().unwrap().id.entry_index, 498);

    state.push_transcript("thinking: third".to_string());

    let reasoning = project_cards(&state).pop().unwrap();
    assert_eq!(reasoning.id.entry_index, 497);
    assert_eq!(reasoning.body, "first\n\nsecond\n\nthird");
}

#[test]
fn cached_transcript_lines_match_uncached_projection() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "show markdown".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "# Title\n\n- item".to_string(),
    });

    let cached = state.cached_transcript_lines(80);
    let uncached = crate::tui::transcript_projection::uncached_transcript_lines(&state, 80);
    assert_eq!(
        cached_render_line_text(&cached),
        cached_render_line_text(&uncached)
    );
}

#[test]
fn cached_transcript_lines_reuses_width_cache() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "first".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "one".to_string(),
    });
    let first = state.cached_transcript_lines(80);
    assert!(
        state
            .transcript_cache
            .borrow()
            .visual_lines
            .contains_key(&80)
    );

    let second = state.cached_transcript_lines(80);
    assert_eq!(
        cached_render_line_text(&first),
        cached_render_line_text(&second)
    );

    let narrow = state.cached_transcript_lines(20);
    assert!(
        state
            .transcript_cache
            .borrow()
            .visual_lines
            .contains_key(&20)
    );
    assert_ne!(
        cached_render_line_text(&second),
        cached_render_line_text(&narrow)
    );
    assert!(!cached_render_line_text(&second).contains('┌'));
    assert!(!cached_render_line_text(&narrow).contains('┌'));
}

#[test]
fn newer_equal_presentation_theme_revision_rebuilds_visual_cache() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "cached answer".to_string(),
    });
    let _ = state.cached_transcript_lines(80);

    let newer = MissionControlTheme::from_runtime_appearance(
        &crate::appearance::RuntimeAppearance::default(),
        1,
    );
    assert!(state.theme.presentation_eq(newer));
    reset_project_entry_count_for_test();
    assert!(state.set_theme(newer, false));

    let _ = state.cached_transcript_lines(80);
    assert!(project_entry_count_for_test() > 0);
}

#[test]
fn set_theme_restore_and_commit_rebuild_visual_cache() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "cached answer".to_string(),
    });

    let mut preview_appearance = crate::appearance::RuntimeAppearance::default();
    preview_appearance.policy.depth = crate::appearance::ColorDepth::Ansi256;
    let preview = MissionControlTheme::from_runtime_appearance(&preview_appearance, 1);
    assert!(state.set_theme(preview, false));
    let _ = state.cached_transcript_lines(80);

    let restore = MissionControlTheme::from_runtime_appearance(
        &crate::appearance::RuntimeAppearance::default(),
        0,
    );
    reset_project_entry_count_for_test();
    assert!(state.set_theme(restore, false));
    let _ = state.cached_transcript_lines(80);
    assert!(project_entry_count_for_test() > 0);

    let committed = MissionControlTheme::from_runtime_appearance(
        &crate::appearance::RuntimeAppearance::default(),
        2,
    );
    reset_project_entry_count_for_test();
    assert!(state.set_theme(committed, false));
    let _ = state.cached_transcript_lines(80);
    assert!(project_entry_count_for_test() > 0);
    assert_eq!(state.theme_revision(), 2);
}

#[test]
fn cached_visual_line_lookup_uses_generation_cache_key() {
    let mut state = MissionControlState::default();
    for index in 0..50 {
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: format!("answer {index}"),
        });
    }

    let _ = state.cached_transcript_lines(80);
    let generation = state.transcript_visual_generation();
    reset_project_entry_count_for_test();

    let _ = state.cached_transcript_lines(80);

    assert_eq!(state.transcript_visual_generation(), generation);
    assert_eq!(project_entry_count_for_test(), 0);
    assert_eq!(
        state
            .transcript_cache
            .borrow()
            .visual_lines
            .get(&80)
            .map(|cached| cached.generation),
        Some(generation)
    );
}

#[test]
fn appending_transcript_entry_changes_generation_and_refreshes_cache() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "first".to_string(),
    });
    let first = cached_render_line_text(&state.cached_transcript_lines(80));
    let generation = state.transcript_visual_generation();

    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "answer".to_string(),
    });
    let second = cached_render_line_text(&state.cached_transcript_lines(80));

    assert_ne!(state.transcript_visual_generation(), generation);
    assert!(first.contains("first"));
    assert!(second.contains("answer"));
}

#[test]
fn active_assistant_row_mutation_changes_generation_and_refreshes_cache() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "draft".to_string(),
    });
    let _ = state.cached_transcript_lines(80);
    let generation = state.transcript_visual_generation();

    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: " update".to_string(),
    });
    let rendered = cached_render_line_text(&state.cached_transcript_lines(80));

    assert_ne!(state.transcript_visual_generation(), generation);
    assert!(rendered.contains("draft update"), "{rendered}");
}

#[test]
fn linked_read_activity_update_changes_generation_without_showing_content_preview() {
    let mut state = MissionControlState::default();
    let call = test_tool_call(
        "call_read",
        "read",
        serde_json::json!({"path":"src/lib.rs"}),
    );
    let id = ActivityId::new(call.id.clone());
    apply_tool_started(&mut state, call, "read src/lib.rs");
    let before = cached_render_line_text(&state.cached_transcript_lines(80));
    let generation = state.transcript_visual_generation();

    state.apply_activity_event(ActivityEvent::Delta {
        id: ActivityId::new("unrelated"),
        preview: "noise".to_string(),
    });
    assert_eq!(state.transcript_visual_generation(), generation);

    state.apply_activity_event(ActivityEvent::Delta {
        id,
        preview: "fresh preview".to_string(),
    });
    let rendered = cached_render_line_text(&state.cached_transcript_lines(80));

    assert_ne!(state.transcript_visual_generation(), generation);
    assert_eq!(rendered, before);
    assert!(!rendered.contains("fresh preview"), "{rendered}");
}
#[test]
fn activity_events_reproject_only_affected_linked_read_card() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "first".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "historical answer".to_string(),
    });
    let call = test_tool_call(
        "call_read",
        "read",
        serde_json::json!({"path":"src/lib.rs"}),
    );
    let id = ActivityId::new(call.id.clone());
    apply_tool_started(&mut state, call, "read src/lib.rs");
    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("read src/lib.rs"),
    });
    state.apply_activity_event(ActivityEvent::Delta {
        id: id.clone(),
        preview: "initial preview".to_string(),
    });
    let _ = state.cached_transcript_lines(80);

    reset_project_entry_count_for_test();
    state.apply_activity_event(ActivityEvent::Delta {
        id: id.clone(),
        preview: "\nfresh preview".to_string(),
    });
    let rendered = cached_render_line_text(&state.cached_transcript_lines(80));

    assert_eq!(project_entry_count_for_test(), 1);
    assert!(rendered.contains("historical answer"), "{rendered}");
    assert!(!rendered.contains("fresh preview"), "{rendered}");

    reset_project_entry_count_for_test();
    state.apply_activity_event(ActivityEvent::Finished {
        id: id.clone(),
        status: ActivityStatus::Success,
        metadata: None,
    });
    let _ = state.cached_transcript_lines(80);

    assert_eq!(project_entry_count_for_test(), 1);
    assert_eq!(
        project_cards(&state).get(2).map(|card| card.status),
        Some(crate::tui::transcript_cards::TranscriptCardStatus::Success)
    );

    reset_project_entry_count_for_test();
    state.apply_activity_event(ActivityEvent::Delta {
        id: ActivityId::new("unrelated"),
        preview: "noise".to_string(),
    });
    let rendered = cached_render_line_text(&state.cached_transcript_lines(80));

    assert_eq!(project_entry_count_for_test(), 0);
    assert!(rendered.contains("historical answer"), "{rendered}");
    assert!(!rendered.contains("fresh preview"), "{rendered}");
}

#[test]
fn descendant_activity_event_reprojects_only_parent_linked_transcript_card() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "historical answer".to_string(),
    });
    let call = subagents_call();
    let parent = ActivityId::new(call.id.clone());
    let child = ActivityId::new("call_subagents/g1");
    apply_tool_started(&mut state, call, "subagents • 2 tasks");
    state.apply_activity_event(ActivityEvent::Started {
        id: parent.clone(),
        parent_id: None,
        kind: ActivityKind::SubagentBatch,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("subagents • 2 tasks"),
    });
    state.apply_activity_event(ActivityEvent::Started {
        id: child.clone(),
        parent_id: Some(parent),
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("g1 inspect"),
    });
    let _ = state.cached_transcript_lines(80);

    reset_project_entry_count_for_test();
    state.apply_activity_event(ActivityEvent::Delta {
        id: child,
        preview: "child preview".to_string(),
    });
    let rendered = cached_render_line_text(&state.cached_transcript_lines(80));

    assert_eq!(project_entry_count_for_test(), 1);
    assert!(rendered.contains("historical answer"), "{rendered}");
    assert!(rendered.contains("inspect"), "{rendered}");
}

#[test]
fn cached_transcript_lines_reprojects_only_changed_transcript_card() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "first".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "historical answer".to_string(),
    });
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "second".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "draft".to_string(),
    });
    let _ = state.cached_transcript_lines(80);

    reset_project_entry_count_for_test();
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: " update".to_string(),
    });
    let rendered = cached_render_line_text(&state.cached_transcript_lines(80));

    assert_eq!(project_entry_count_for_test(), 1);
    assert!(rendered.contains("historical answer"));
    assert!(rendered.contains("draft update"));

    let call = test_tool_call(
        "call_read",
        "read",
        serde_json::json!({"path":"src/lib.rs"}),
    );
    apply_tool_started(&mut state, call.clone(), "read src/lib.rs");
    let _ = state.cached_transcript_lines(80);

    reset_project_entry_count_for_test();
    apply_tool_result(
        &mut state,
        call,
        test_tool_result("read", true, "done", serde_json::json!({"bytes":4})),
    );
    let rendered = cached_render_line_text(&state.cached_transcript_lines(80));

    assert_eq!(project_entry_count_for_test(), 1);
    assert!(rendered.contains("historical answer"));
    assert!(rendered.contains("Read"));
}

#[test]
fn transcript_selection_uses_cached_visual_text() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "hello world".to_string(),
    });
    let text = state.transcript_visual_text();
    let start = text.find("hello").unwrap();
    let end = start + "hello".len();
    state.start_selection(TuiPane::Transcript, TextPosition::new(start, 0, 0));
    state.update_selection(TuiPane::Transcript, TextPosition::new(end, 0, 5));

    assert_eq!(
        state
            .finish_selection(
                TuiPane::Transcript,
                crate::tui::transcript_cards::CARD_LAYOUT_MIN_WIDTH
            )
            .as_deref(),
        Some("hello")
    );
}

#[test]
fn activity_tree_render_scroll_keeps_viewport_when_selection_is_offscreen() {
    let mut state = MissionControlState::default();
    for index in 0..10 {
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new(format!("tool-{index}")),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new(format!("tool {index}")),
        });
    }
    state.selected = 0;
    state.set_scroll_offset(&state.scroll_views.activity_tree, 5);

    assert_eq!(state.activity_tree_render_scroll(3), 5);
    assert_eq!(state.selected_activity_id().unwrap().as_str(), "tool-0");
}

#[test]
fn activity_tree_append_preserves_manual_selection() {
    let mut state = MissionControlState::default();
    for index in 0..4 {
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new(format!("tool-{index}")),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new(format!("tool {index}")),
        });
    }
    state.selected = 1;
    state.activity_follow_tail = false;

    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("tool-4"),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("tool 4"),
    });

    assert_eq!(state.selected, 1);
}

#[test]
fn transcript_rollover_keeps_bookkeeping_bounded_and_tool_behavior_visible() {
    let mut state = MissionControlState::default();
    for index in 0..500 {
        state.push_transcript(format!("info: line {index}"));
    }

    let call = crate::providers::ToolCall {
        id: "call_rollover".to_string(),
        name: "read".to_string(),
        arguments: serde_json::json!({"path": "src/lib.rs"}),
    };
    state.apply_output_event(&OutputEvent::ToolStarted {
        call: Box::new(call.clone()),
        label: "src/lib.rs".to_string(),
    });
    assert_eq!(state.active_tool_transcripts.len(), 1);
    assert_eq!(state.transcript.activity_links().len(), 1);

    for index in 0..501 {
        state.push_transcript(format!("info: rollover {index}"));
    }
    assert!(state.active_tool_transcripts.is_empty());
    assert!(state.transcript.activity_links().is_empty());

    let result = crate::tools::ToolResult {
        tool_name: "read".to_string(),
        success: true,
        content: "file contents".to_string(),
        metadata: serde_json::json!({}),
        display: crate::tools::ToolResultDisplay::default(),
    };
    let summary = crate::output::tool_display_summary(&call, &result);
    state.apply_output_event(&OutputEvent::ToolResult {
        changed_paths: Vec::new(),
        call: Box::new(call),
        result: Box::new(result),
        summary: Box::new(summary),
    });

    assert_eq!(state.transcript.len(), 500);
    assert!(state.transcript.back().unwrap().starts_with("tool: "));
    assert!(state.active_tool_transcripts.is_empty());
    assert_eq!(state.transcript.activity_links().len(), 1);
}

#[test]
fn transcript_rollover_invalidates_scrollbar_row_estimate() {
    let mut state = MissionControlState::default();
    for index in 0..500 {
        state.push_transcript(format!("info: line {index}"));
    }
    let _ = crate::tui::transcript_projection::visible_transcript_lines(&state, 80, 6);
    assert!(
        state
            .transcript_cache
            .borrow()
            .scrollbar_rows
            .contains_key(&80)
    );

    state.push_transcript(format!("assistant: {}", "wrapped ".repeat(80)));

    assert!(state.transcript_cache.borrow().scrollbar_rows.is_empty());
}
