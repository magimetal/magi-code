use super::*;

#[test]
fn render_activity_tree_scrolls_to_selected_overflow_item() {
    let mut state = MissionControlState::default();
    for index in 0..10 {
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new(format!("a{index}")),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new(format!("item-{index}")),
        });
    }
    state.selected = 9;

    let backend = TestBackend::new(80, 16);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();

    assert!(rendered.contains("item-9"));
    assert!(!rendered.contains("item-0"));
}

#[test]
fn render_selected_activity_detail_when_activity_selected_after_scrolling() {
    let mut state = MissionControlState::default();
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("a1"),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("bash echo"),
    });
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("a2"),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: ActivityStatus::Success,
        metadata: ActivityMetadata::new("read file"),
    });
    state.selected = 1;

    let backend = TestBackend::new(100, 30);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();

    assert!(rendered.contains("✓ SUCCESS"));
    assert!(rendered.contains("id: a2"));
    assert!(rendered.contains("label: read file"));
}

#[test]
fn render_activity_tree_includes_compact_metadata_without_raw_detail_noise() {
    let mut state = MissionControlState::default();
    let mut metadata = ActivityMetadata::new("bash cargo test");
    metadata.detail = Some("bash preview: final output only".to_string());
    metadata.fields = vec![
        ("exit_code".to_string(), "101".to_string()),
        ("output_lines".to_string(), "12".to_string()),
        ("timed_out".to_string(), "false".to_string()),
    ];
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("tool-1"),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: ActivityStatus::Failed,
        metadata,
    });

    let backend = TestBackend::new(200, 20);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let buffer = terminal.backend().buffer();
    let layout = layout_for(Rect::new(0, 0, 200, 20), &state);
    let rendered = rendered_text_in_area(buffer, layout.activity_tree.expect("activity tree"));

    assert!(rendered.contains("bash cargo test • exit 101 • lines 12"));
    assert!(!rendered.contains("tool •"), "{rendered}");
    assert!(!rendered.contains("timed out false"));
    assert!(!rendered.contains("final output only"));
}

#[test]
fn render_subagent_activity_tree_includes_identity_metadata() {
    let mut state = MissionControlState::default();
    let mut metadata = ActivityMetadata::new("g1 • inspect UI");
    metadata.fields = vec![("identity".to_string(), "frontend-dev".to_string())];
    let id = ActivityId::new("subagents/g1");
    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: None,
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata,
    });
    state.apply_activity_event(ActivityEvent::Delta {
        id,
        preview: "subagent task preview must stay off this row".to_string(),
    });

    let backend = TestBackend::new(200, 20);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let buffer = terminal.backend().buffer();
    let layout = layout_for(Rect::new(0, 0, 200, 20), &state);
    let rendered = rendered_text_in_area(buffer, layout.activity_tree.expect("activity tree"));

    assert!(rendered.contains("g1 • inspect UI • identity: frontend-dev"));
    assert!(
        !rendered.contains("subagent task preview must stay off this row"),
        "{rendered}"
    );
}

#[test]
fn render_activity_tree_omits_nested_assistant_preview() {
    let mut state = MissionControlState::default();
    let parent_id = ActivityId::new("subagents/g1");
    state.apply_activity_event(ActivityEvent::Started {
        id: parent_id.clone(),
        parent_id: None,
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("g1"),
    });

    let id = ActivityId::new("subagents/g1/assistant/0");
    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: Some(parent_id),
        kind: ActivityKind::Assistant,
        status: ActivityStatus::Success,
        metadata: ActivityMetadata::new("assistant"),
    });
    state.apply_activity_event(ActivityEvent::Delta {
        id,
        preview: "nested assistant preview must stay off this row".to_string(),
    });

    let backend = TestBackend::new(200, 20);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let buffer = terminal.backend().buffer();
    let tree = layout_for(Rect::new(0, 0, 200, 20), &state)
        .activity_tree
        .expect("activity tree");
    let rendered = rendered_text_in_area(buffer, tree);

    assert!(
        !rendered.contains("nested assistant preview must stay off this row"),
        "{rendered}"
    );
}

#[test]
fn render_activity_status_kind_and_selection_styles() {
    let mut state = MissionControlState {
        focus_pane: crate::tui::state::TuiFocusPane::ActivityTree,
        ..Default::default()
    };
    for (label, status, kind) in [
        ("queued-tool", ActivityStatus::Queued, ActivityKind::Tool),
        (
            "running-batch",
            ActivityStatus::Running,
            ActivityKind::SubagentBatch,
        ),
        (
            "success-task",
            ActivityStatus::Success,
            ActivityKind::SubagentTask,
        ),
        (
            "failed-assistant",
            ActivityStatus::Failed,
            ActivityKind::Assistant,
        ),
        (
            "canceled-diagnostic",
            ActivityStatus::Canceled,
            ActivityKind::Diagnostic,
        ),
    ] {
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new(label),
            parent_id: None,
            kind,
            status,
            metadata: ActivityMetadata::new(label),
        });
    }
    let backend = TestBackend::new(100, 30);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let rendered = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>();
    for mark in ["○", "●", "✓", "✗", "⊘"] {
        assert!(rendered.contains(mark), "missing {mark}: {rendered}");
    }
}

#[test]
fn activity_tree_formats_single_and_grouped_reasoning_without_agent_duplication() {
    let mut state = MissionControlState::default();
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("reasoning-one"),
        parent_id: None,
        kind: ActivityKind::Assistant,
        status: ActivityStatus::Success,
        metadata: ActivityMetadata::reasoning(&["checked inputs".to_string()]),
    });
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("reasoning-two"),
        parent_id: None,
        kind: ActivityKind::Assistant,
        status: ActivityStatus::Success,
        metadata: ActivityMetadata::reasoning(&[
            "checked inputs".to_string(),
            "planned fix".to_string(),
        ]),
    });

    let backend = TestBackend::new(120, 20);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let layout = layout_for(Rect::new(0, 0, 120, 20), &state);
    let rendered = rendered_text_in_area(
        terminal.backend().buffer(),
        layout.activity_tree.expect("activity tree"),
    );

    assert!(
        rendered.contains("reasoning • checked inputs"),
        "{rendered}"
    );
    assert!(rendered.contains("reasoning summaries ×2"), "{rendered}");
    assert!(!rendered.contains("agent • reasoning"), "{rendered}");
    assert!(!rendered.contains("×1"), "{rendered}");
}

#[test]
fn render_activity_tree_shows_sanitized_assistant_preview_with_muted_style() {
    let mut state = MissionControlState::default();
    let id = ActivityId::new("assistant-preview");
    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: None,
        kind: ActivityKind::Assistant,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("assistant"),
    });
    state.apply_activity_event(ActivityEvent::FinalPreview {
        id,
        preview: "\n  \u{1b}[31mfirst answer\u{7}\u{1b}[0m\nsecond answer".to_string(),
        metadata: None,
        status: Some(ActivityStatus::Success),
    });

    let backend = TestBackend::new(180, 20);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let buffer = terminal.backend().buffer();
    let tree = layout_for(Rect::new(0, 0, 180, 20), &state)
        .activity_tree
        .expect("activity tree");
    let rendered = rendered_text_in_area(buffer, tree);

    assert!(rendered.contains("agent • first answer"), "{rendered}");
    assert!(!rendered.contains("second answer"), "{rendered}");
    assert!(!rendered.contains('\u{1b}'), "{rendered}");

    let (x, y) = super::find_text_in_area(buffer, tree, "first answer").expect("preview text");
    let expected_style = state.theme.muted(false).fg.expect("muted style foreground");
    assert_eq!(buffer[(x, y)].fg, expected_style);
}

#[test]
fn render_activity_tree_bounds_preview_to_80_column_tree_width() {
    let mut state = MissionControlState::default();
    let id = ActivityId::new("assistant-width");
    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: None,
        kind: ActivityKind::Assistant,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("assistant"),
    });
    state.apply_activity_event(ActivityEvent::FinalPreview {
        id,
        preview: "This is a long assistant response whose tail must not be clipped".to_string(),
        metadata: None,
        status: Some(ActivityStatus::Success),
    });

    let backend = TestBackend::new(80, 24);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let buffer = terminal.backend().buffer();
    let tree = layout_for(Rect::new(0, 0, 80, 24), &state)
        .activity_tree
        .expect("activity tree");
    let rendered = rendered_text_in_area(buffer, tree);
    let row = rendered
        .lines()
        .find(|line| line.contains("agent"))
        .expect("assistant row");

    assert!(row.contains('…'), "{row}");
    assert!(!row.contains("tail must not be clipped"), "{row}");
}

#[test]
fn render_activity_tree_omits_preview_when_narrow_row_has_no_room() {
    let mut state = MissionControlState::default();
    let id = ActivityId::new("assistant-narrow");
    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: None,
        kind: ActivityKind::Assistant,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("assistant"),
    });
    state.apply_activity_event(ActivityEvent::FinalPreview {
        id,
        preview: "preview must be omitted".to_string(),
        metadata: None,
        status: Some(ActivityStatus::Success),
    });

    let backend = TestBackend::new(20, 4);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| super::super::activity::draw_tree(frame, Rect::new(0, 0, 20, 4), &state))
        .unwrap();
    let rendered = rendered_text_in_area(terminal.backend().buffer(), Rect::new(0, 0, 20, 4));

    assert!(!rendered.contains("preview must be omitted"), "{rendered}");
}
