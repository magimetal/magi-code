use super::*;

fn append_mouse_subagent_card(state: &mut state::MissionControlState, batch: &str) {
    let batch_id = crate::output::ActivityId::new(batch);
    let index = state.transcript.len();
    state
        .transcript
        .push_back("tool: ⟳ subagents • running".to_string());
    state.transcript.link_activity(
        index,
        crate::tui::transcript_cards::TranscriptActivityLink {
            activity_id: batch_id.clone(),
            tool_name: "subagents".to_string(),
        },
    );
    state.apply_activity_event(crate::output::ActivityEvent::Started {
        id: batch_id.clone(),
        parent_id: None,
        kind: crate::output::ActivityKind::SubagentBatch,
        status: crate::output::ActivityStatus::Running,
        metadata: crate::output::ActivityMetadata::new("subagents • 1 tasks"),
    });
    state.apply_activity_event(crate::output::ActivityEvent::Started {
        id: crate::output::ActivityId::new(format!("{batch}/g1")),
        parent_id: Some(batch_id),
        kind: crate::output::ActivityKind::SubagentTask,
        status: crate::output::ActivityStatus::Running,
        metadata: crate::output::ActivityMetadata::new("g1 • depth 1 • ordinary intent text"),
    });
}

fn transcript_target_cell(
    area: ratatui::layout::Rect,
    state: &state::MissionControlState,
    predicate: impl Fn(&crate::tui::transcript_cards::TranscriptHitTarget) -> bool,
) -> (u16, u16) {
    let pane = render::layout_for(area, state)
        .pane_area(render::TuiPane::Transcript)
        .expect("transcript pane");
    let text = render::content_text_area_for_pane(render::TuiPane::Transcript, pane);
    let width = render::transcript_scroll_view_content_width(text).max(1);
    let visible = crate::tui::transcript_cards::visible_scrollback_visual_lines(
        state,
        width,
        text.height,
        state.transcript_scroll_offset(),
    );
    assert_eq!(visible.scroll_offset, 0);
    for (row, line) in visible.lines.iter().enumerate() {
        if let Some(region) = line
            .hit_regions
            .iter()
            .find(|region| predicate(&region.target))
        {
            return (
                text.x.saturating_add(region.columns.start),
                text.y.saturating_add(row as u16),
            );
        }
    }
    panic!("target not visible");
}

#[test]
fn subagent_card_mouse_routes_exact_typed_controls_without_stealing_text_selection() {
    let area = ratatui::layout::Rect::new(0, 0, 120, 40);
    let mut state = state::MissionControlState::default();
    append_mouse_subagent_card(&mut state, "mouse-a");
    append_mouse_subagent_card(&mut state, "mouse-b");
    let batch_b = crate::output::ActivityId::new("mouse-b");
    let task_b = crate::output::ActivityId::new("mouse-b/g1");

    let (column, row) = transcript_target_cell(area, &state, |target| {
        matches!(
            target,
            crate::tui::transcript_cards::TranscriptHitTarget::SelectTask {
                batch_id,
                task_id
            } if batch_id == &batch_b && task_id == &task_b
        )
    });
    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column,
            row,
        ),
        area,
        &mut state,
    ));
    assert_eq!(
        state.subagent_card_selection_for(&batch_b),
        state::SubagentCardSelection {
            task_id: Some(task_b.clone()),
        }
    );

    let pane = render::layout_for(area, &state)
        .pane_area(render::TuiPane::Transcript)
        .expect("transcript pane");
    let text = render::content_text_area_for_pane(render::TuiPane::Transcript, pane);
    let width = render::transcript_scroll_view_content_width(text).max(1);
    let visible = crate::tui::transcript_cards::visible_scrollback_visual_lines(
        &state,
        width,
        text.height,
        state.transcript_scroll_offset(),
    );
    let (intent_row, intent_line) = visible
        .lines
        .iter()
        .enumerate()
        .find(|(_, line)| line.copy_text.contains("ordinary intent text"))
        .expect("intent line");
    assert!(intent_line.hit_regions.is_empty());
    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            text.x.saturating_add(intent_line.visual_copy_column_offset),
            text.y.saturating_add(intent_row as u16),
        ),
        area,
        &mut state,
    ));
    assert!(state.selection.is_some());

    let (column, row) = transcript_target_cell(area, &state, |target| {
        matches!(
            target,
            crate::tui::transcript_cards::TranscriptHitTarget::OpenTranscript {
                batch_id,
                task_id,
            } if batch_id == &batch_b && task_id == &task_b
        )
    });
    state.expanded.remove(&batch_b);
    assert!(!state.expanded.contains(&batch_b));
    let before = (
        state.selected_activity_id(),
        state.focus_pane,
        state.expanded.clone(),
        state.transcript_scroll_offset(),
        state.detail_offset(),
        state.selection,
    );
    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column,
            row,
        ),
        area,
        &mut state,
    ));
    assert!(state.subagent_viewer_visible());
    assert_eq!(state.subagent_viewer_selected_task_id(), Some(task_b));
    assert_eq!(state.selected_activity_id(), before.0);
    assert_eq!(state.focus_pane, before.1);
    assert_eq!(state.expanded, before.2);
    assert_eq!(state.transcript_scroll_offset(), before.3);
    assert_eq!(state.detail_offset(), before.4);
    assert_eq!(state.selection, before.5);
}

#[test]
fn subagent_card_mouse_routes_typed_chip_at_nonzero_transcript_scrollback() {
    let area = ratatui::layout::Rect::new(0, 0, 120, 40);
    let mut state = state::MissionControlState::default();
    append_mouse_subagent_card(&mut state, "scroll-batch");
    for index in 0..30 {
        state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
            text: format!("later transcript row {index}"),
        });
    }
    let batch = crate::output::ActivityId::new("scroll-batch");
    let task = crate::output::ActivityId::new("scroll-batch/g1");
    let pane = render::layout_for(area, &state)
        .pane_area(render::TuiPane::Transcript)
        .expect("transcript pane");
    let text = render::content_text_area_for_pane(render::TuiPane::Transcript, pane);
    let width = render::transcript_scroll_view_content_width(text).max(1);
    let mut target_cell = None;
    for scrollback in 1..200usize {
        state.set_scroll_offset(&state.scroll_views.transcript, scrollback);
        let visible = crate::tui::transcript_cards::visible_scrollback_visual_lines(
            &state,
            width,
            text.height,
            state.transcript_scroll_offset(),
        );
        for (row, line) in visible.lines.iter().enumerate() {
            if let Some(region) = line.hit_regions.iter().find(|region| {
                matches!(
                    &region.target,
                    crate::tui::transcript_cards::TranscriptHitTarget::SelectTask {
                        batch_id,
                        task_id
                    } if batch_id == &batch && task_id == &task
                )
            }) {
                target_cell = Some((
                    text.x.saturating_add(region.columns.start),
                    text.y.saturating_add(row as u16),
                ));
                break;
            }
        }
        if target_cell.is_some() {
            break;
        }
    }
    let (column, row) = target_cell.expect("scrolled subagent card chip visible");
    assert!(state.transcript_scroll_offset() > 0);
    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column,
            row,
        ),
        area,
        &mut state,
    ));
    assert_eq!(
        state.subagent_card_selection_for(&batch),
        state::SubagentCardSelection {
            task_id: Some(task),
        }
    );
}

#[test]
fn subagent_viewer_mouse_scrolls_timeline_and_switches_tabs_without_fallthrough() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState::default();
    let batch = crate::output::ActivityId::new("mouse-viewer-batch");
    let first = batch.child("g1");
    let second = batch.child("g2");
    state.apply_activity_event(crate::output::ActivityEvent::Started {
        id: batch.clone(),
        parent_id: None,
        kind: crate::output::ActivityKind::SubagentBatch,
        status: crate::output::ActivityStatus::Running,
        metadata: crate::output::ActivityMetadata::new("subagents"),
    });
    for task in [&first, &second] {
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: task.clone(),
            parent_id: Some(batch.clone()),
            kind: crate::output::ActivityKind::SubagentTask,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new(task.as_str()),
        });
    }
    let detail = batch.child("g1/detail");
    state.apply_activity_event(crate::output::ActivityEvent::Started {
        id: detail.clone(),
        parent_id: Some(first.clone()),
        kind: crate::output::ActivityKind::Diagnostic,
        status: crate::output::ActivityStatus::Running,
        metadata: crate::output::ActivityMetadata::new("detail"),
    });
    state.apply_activity_event(crate::output::ActivityEvent::Delta {
        id: detail,
        preview: (0..30)
            .map(|index| format!("viewer line {index}"))
            .collect::<Vec<_>>()
            .join("\n"),
    });
    assert!(state.open_subagent_viewer(batch, first.clone()));
    state.selected = 7;
    state.focus_pane = state::TuiFocusPane::Transcript;
    let underlying_before = (
        state.selected_activity_id(),
        state.focus_pane,
        state.transcript_scroll_offset(),
        state.detail_offset(),
    );

    let timeline = render::subagent_viewer_timeline_area(area).expect("viewer timeline");
    let before_offset = state.subagent_viewer_scroll_offset(
        timeline.height,
        render::scroll_view_content_width(timeline).max(1),
    );
    assert!(matches!(
        classify_mouse_event(
            mouse(
                crossterm::event::MouseEventKind::ScrollUp,
                timeline.x,
                timeline.y,
            ),
            area,
            &state,
            3,
        ),
        Some(input::DisplayCommand::Scroll(input::ScrollCommand {
            target: input::ScrollTarget::SubagentViewer,
            down: false,
            ..
        }))
    ));
    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::ScrollUp,
            timeline.x,
            timeline.y,
        ),
        area,
        &mut state,
    ));
    assert!(
        state.subagent_viewer_scroll_offset(
            timeline.height,
            render::scroll_view_content_width(timeline).max(1),
        ) < before_offset
    );
    assert_eq!(
        (
            state.selected_activity_id(),
            state.focus_pane,
            state.transcript_scroll_offset(),
            state.detail_offset(),
        ),
        underlying_before
    );

    let mut second_tab_cell = None;
    'cells: for row in area.y..area.y.saturating_add(area.height) {
        for column in area.x..area.x.saturating_add(area.width) {
            if render::subagent_viewer_tab_at(area, &state, column, row) == Some(1) {
                second_tab_cell = Some((column, row));
                break 'cells;
            }
        }
    }
    let (column, row) = second_tab_cell.expect("second viewer tab");
    assert_eq!(
        classify_mouse_event(
            mouse(
                crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column,
                row,
            ),
            area,
            &state,
            3,
        ),
        Some(input::DisplayCommand::Mouse(
            input::MouseCommand::SelectSubagentViewerTab { visible_index: 1 }
        ))
    );
    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column,
            row,
        ),
        area,
        &mut state,
    ));
    assert_eq!(state.subagent_viewer_selected_task_id(), Some(second));
    assert_eq!(state.selected_activity_id(), underlying_before.0);

    assert_eq!(
        classify_mouse_event(
            mouse(
                crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                area.x,
                area.y,
            ),
            area,
            &state,
            3,
        ),
        Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume))
    );
}
#[test]
fn subagent_viewer_mouse_opens_for_a_tool_with_direct_sibling_tasks() {
    let area = ratatui::layout::Rect::new(0, 0, 120, 40);
    let mut state = state::MissionControlState::default();
    let tool = crate::output::ActivityId::new("parent-tool");
    let clicked = tool.child("g1");
    let sibling = tool.child("g2");
    let nested = clicked.child("nested");
    state
        .transcript
        .push_back("tool: ⟳ subagents • running".to_string());
    state.transcript.link_activity(
        0,
        crate::tui::transcript_cards::TranscriptActivityLink {
            activity_id: tool.clone(),
            tool_name: "subagents".to_string(),
        },
    );
    state.apply_activity_event(crate::output::ActivityEvent::Started {
        id: tool.clone(),
        parent_id: None,
        kind: crate::output::ActivityKind::Tool,
        status: crate::output::ActivityStatus::Running,
        metadata: crate::output::ActivityMetadata::new("subagents • 2 tasks"),
    });
    for task in [&clicked, &sibling] {
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: task.clone(),
            parent_id: Some(tool.clone()),
            kind: crate::output::ActivityKind::SubagentTask,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new(
                task.as_str().rsplit('/').next().unwrap_or(task.as_str()),
            ),
        });
    }
    state.apply_activity_event(crate::output::ActivityEvent::Started {
        id: nested,
        parent_id: Some(clicked.clone()),
        kind: crate::output::ActivityKind::SubagentTask,
        status: crate::output::ActivityStatus::Running,
        metadata: crate::output::ActivityMetadata::new("nested task"),
    });

    let before = (state.selected_activity_id(), state.focus_pane);
    let (column, row) = transcript_target_cell(area, &state, |target| {
        matches!(
            target,
            crate::tui::transcript_cards::TranscriptHitTarget::OpenTranscript {
                batch_id,
                task_id,
            } if batch_id == &tool && task_id == &clicked
        )
    });
    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column,
            row,
        ),
        area,
        &mut state,
    ));
    assert!(state.subagent_viewer_visible());
    let viewer = state
        .modals
        .subagent_viewer
        .as_ref()
        .expect("subagent viewer");
    assert_eq!(viewer.batch_id, tool);
    assert_eq!(viewer.selected_task_id, clicked);
    assert_eq!(
        state.subagent_viewer_selected_task_id(),
        Some(clicked.clone())
    );
    assert_eq!(state.subagent_viewer_tabs(), vec![clicked, sibling]);
    assert_eq!((state.selected_activity_id(), state.focus_pane), before);
}
