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
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("subagents/g1"),
        parent_id: None,
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata,
    });

    let backend = TestBackend::new(200, 20);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let buffer = terminal.backend().buffer();
    let layout = layout_for(Rect::new(0, 0, 200, 20), &state);
    let rendered = rendered_text_in_area(buffer, layout.activity_tree.expect("activity tree"));

    assert!(rendered.contains("g1 • inspect UI • identity: frontend-dev"));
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
