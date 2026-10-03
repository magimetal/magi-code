use super::*;

#[test]
fn main_pane_wheel_gutters_match_content_but_do_not_start_selection() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState::default();
    for pane in [render::TuiPane::Transcript, render::TuiPane::ActivityTree] {
        if pane == render::TuiPane::ActivityTree {
            state.focus_activity_tree();
            state.focus_summary();
        }
        let layout = render::layout_for(area, &state);
        let text = render::content_text_area_for_pane(pane, layout.pane_area(pane).unwrap());
        for kind in [
            crossterm::event::MouseEventKind::ScrollUp,
            crossterm::event::MouseEventKind::ScrollDown,
        ] {
            let content = mouse_scroll_batch(mouse(kind, text.x, text.y), area, &state).unwrap();
            let gutter =
                mouse_scroll_batch(mouse(kind, text.right() - 1, text.y), area, &state).unwrap();
            assert!(content.coalesces_with(gutter), "{pane:?}");
            let content_command =
                classify_mouse_event(mouse(kind, text.x, text.y), area, &state, 3).unwrap();
            let gutter_command =
                classify_mouse_event(mouse(kind, text.right() - 1, text.y), area, &state, 3)
                    .unwrap();
            assert_eq!(content_command, gutter_command);
            assert!(matches!(gutter_command, input::DisplayCommand::Scroll(_)));
        }
        assert!(matches!(
            classify_mouse_event(
                mouse(
                    crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                    text.right() - 1,
                    text.y
                ),
                area,
                &state,
                3,
            ),
            Some(input::DisplayCommand::Mouse(
                input::MouseCommand::ClearSelection | input::MouseCommand::Consume
            )) | Some(input::DisplayCommand::Focus(
                input::FocusCommand::HeaderModal(state::ModalKind::ActivityTree,)
            ))
        ));
    }
    state.toggle_activity_tree_modal();
    let layout = render::layout_for(area, &state);
    let prompt = render::content_text_area_for_pane(
        render::TuiPane::Prompt,
        layout.pane_area(render::TuiPane::Prompt).unwrap(),
    );
    for column in [prompt.x, prompt.right() - 1] {
        assert!(
            mouse_scroll_batch(
                mouse(
                    crossterm::event::MouseEventKind::ScrollDown,
                    column,
                    prompt.y
                ),
                area,
                &state
            )
            .is_none()
        );
    }
}

#[test]
fn mouse_scroll_batch_classifies_same_target_batches_and_excludes_clicks() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState::default();

    let first = mouse(crossterm::event::MouseEventKind::ScrollUp, 1, 4);
    let second = mouse(crossterm::event::MouseEventKind::ScrollUp, 1, 5);
    let click = mouse(
        crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
        1,
        4,
    );
    let other_direction = mouse(crossterm::event::MouseEventKind::ScrollDown, 1, 4);

    let first_batch = mouse_scroll_batch(first, area, &state).expect("scroll batch");
    assert!(
        first_batch.coalesces_with(mouse_scroll_batch(second, area, &state).expect("same target"))
    );
    assert!(!first_batch.coalesces_with(
        mouse_scroll_batch(other_direction, area, &state).expect("direction differs")
    ));
    state.focus_activity_tree();
    let tree = render::content_text_area_for_pane(
        render::TuiPane::ActivityTree,
        render::layout_for(area, &state).activity_tree.unwrap(),
    );
    let detail = mouse(crossterm::event::MouseEventKind::ScrollUp, tree.x, tree.y);
    assert!(
        !first_batch
            .coalesces_with(mouse_scroll_batch(detail, area, &state).expect("target differs"))
    );
    assert_eq!(mouse_scroll_batch(click, area, &state), None);
}

#[test]
fn diff_wheel_batches_preserve_axis_direction_and_pane_boundaries() {
    use crossterm::event::{KeyModifiers, MouseEventKind};

    let area = ratatui::layout::Rect::new(0, 0, 120, 35);
    let mut state = state::MissionControlState::default();
    state.select_right_column_tab(state::RightColumnTab::Diff);
    let transcript = render::layout_for(area, &state).transcript;
    let row = transcript.y.saturating_add(1);
    let pane_points = (transcript.x..transcript.right())
        .filter_map(|column| {
            let event = mouse(MouseEventKind::ScrollUp, column, row);
            crate::tui::diff::mouse_pane(event, transcript).map(|pane| (pane, column))
        })
        .fold(Vec::<(usize, u16)>::new(), |mut points, point| {
            if points.last().is_none_or(|last| last.0 != point.0) {
                points.push(point);
            }
            points
        });
    assert!(
        pane_points.len() >= 2,
        "diff should expose multiple wheel targets"
    );
    let (first_pane, first_column) = pane_points[0];
    let (second_pane, second_column) = pane_points[1];

    let shifted_up = mouse_with_modifiers(
        MouseEventKind::ScrollUp,
        first_column,
        row,
        KeyModifiers::SHIFT,
    );
    let shifted_batch = mouse_scroll_batch(shifted_up, area, &state).expect("shift wheel");
    assert_eq!(
        shifted_batch,
        MouseScrollBatch {
            target: MouseScrollTarget::Diff(first_pane),
            kind: MouseEventKind::ScrollLeft,
        }
    );
    assert!(
        shifted_batch.coalesces_with(
            mouse_scroll_batch(
                mouse(MouseEventKind::ScrollLeft, first_column, row),
                area,
                &state,
            )
            .expect("native horizontal wheel")
        )
    );
    for boundary in [
        mouse(MouseEventKind::ScrollUp, first_column, row),
        mouse(MouseEventKind::ScrollRight, first_column, row),
        mouse(MouseEventKind::ScrollLeft, second_column, row),
    ] {
        assert!(
            !shifted_batch.coalesces_with(
                mouse_scroll_batch(boundary, area, &state).expect("diff wheel boundary")
            ),
            "axis, direction, and pane changes must remain queued"
        );
    }
    assert_eq!(
        mouse_scroll_batch(
            mouse(MouseEventKind::ScrollLeft, second_column, row),
            area,
            &state,
        )
        .unwrap()
        .target,
        MouseScrollTarget::Diff(second_pane)
    );

    match classify_mouse_event(shifted_up, area, &state, 11) {
        Some(input::DisplayCommand::Diff(crate::tui::diff::DiffCommand::Mouse(
            routed,
            routed_area,
            rows,
        ))) => {
            assert_eq!(routed.kind, MouseEventKind::ScrollLeft);
            assert_eq!(routed_area, area);
            assert_eq!(rows, 11);
        }
        command => panic!("unexpected shifted diff command: {command:?}"),
    }
}

#[test]
fn invalid_mouse_hits_clear_selection_through_classifier_and_reducer() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Prompt,
        prompt_editor: crate::tui::state::PromptEditor::new("abcdef", 6),
        ..Default::default()
    };
    let prompt_area = render::layout_for(area, &state)
        .pane_area(render::TuiPane::Prompt)
        .expect("prompt pane");
    let coordinates = [
        (prompt_area.x, prompt_area.y),
        (
            area.x.saturating_add(area.width),
            area.y.saturating_add(area.height),
        ),
    ];

    for (column, row) in coordinates {
        state.start_prompt_selection_at(0);
        state.update_prompt_selection_at(3);
        assert!(state.prompt_selection_text().is_some());

        let command = classify_mouse_event(
            mouse(
                crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column,
                row,
            ),
            area,
            &state,
            1,
        )
        .expect("invalid hit command");
        assert!(matches!(
            command,
            input::DisplayCommand::Mouse(input::MouseCommand::ClearSelection)
        ));

        let (changed, copy) =
            crate::tui::controller::apply_display_command_for_test(command, &mut state, &[]);
        assert!(changed);
        assert_eq!(copy, None);
        assert!(state.prompt_selection_text().is_none());
    }
}

#[test]
fn batched_mouse_scroll_applies_row_delta_and_clamps_detail() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState::default();
    state.apply_activity_event(crate::output::ActivityEvent::Started {
        id: crate::output::ActivityId::new("tool-1"),
        parent_id: None,
        kind: crate::output::ActivityKind::Tool,
        status: crate::output::ActivityStatus::Running,
        metadata: crate::output::ActivityMetadata::new("long detail"),
    });
    state.apply_activity_event(crate::output::ActivityEvent::Delta {
        id: crate::output::ActivityId::new("tool-1"),
        preview: (0..40)
            .map(|line| format!("detail line {line}"))
            .collect::<Vec<_>>()
            .join("\n"),
    });

    state.open_activity_detail();
    let detail = render::activity_detail_modal_area(area);
    let text = render::content_text_area_for_pane(render::TuiPane::Detail, detail);
    let rows = state::MOUSE_WHEEL_SCROLL_ROWS * 3;
    assert!(handle_mouse_event_with_scroll_rows(
        mouse(crossterm::event::MouseEventKind::ScrollDown, text.x, text.y,),
        area,
        &mut state,
        rows,
    ));
    assert_eq!(state.detail_offset(), usize::from(rows));

    let offset = state.detail_offset();
    for kind in [
        crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
        crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
        crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
        crossterm::event::MouseEventKind::ScrollDown,
    ] {
        assert_eq!(
            classify_mouse_event(mouse(kind, 0, 0), area, &state, 3),
            Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume))
        );
        assert!(!handle_mouse_event(mouse(kind, 0, 0), area, &mut state));
    }
    assert_eq!(state.detail_offset(), offset);
    assert_eq!(state.transcript_scroll_offset(), 0);
    assert_eq!(state.activity_scroll_offset(), 0);
    assert_eq!(state.session_files.scroll, 0);
    let body_rows = state.detail_body_viewport_rows(text.height, text.width.max(1));
    let full_pane_overflow = state.detail_overflow(text.height, text.width.max(1));
    let overflow = state.detail_overflow(body_rows, text.width.max(1));
    assert!(overflow > full_pane_overflow);
    assert!(handle_mouse_event_with_scroll_rows(
        mouse(crossterm::event::MouseEventKind::ScrollDown, text.x, text.y,),
        area,
        &mut state,
        u16::MAX,
    ));
    assert_eq!(state.detail_offset(), overflow);
}

#[test]
fn system_prompt_modal_mouse_wheel_scrolls_content_and_blocks_fallthrough() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState::default();
    for line in 0..30 {
        state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
            text: format!("transcript line {line}"),
        });
    }
    state.apply_activity_event(crate::output::ActivityEvent::Started {
        id: crate::output::ActivityId::new("tool-1"),
        parent_id: None,
        kind: crate::output::ActivityKind::Tool,
        status: crate::output::ActivityStatus::Running,
        metadata: crate::output::ActivityMetadata::new("long detail"),
    });
    state.apply_activity_event(crate::output::ActivityEvent::Delta {
        id: crate::output::ActivityId::new("tool-1"),
        preview: (0..20)
            .map(|line| format!("detail line {line}"))
            .collect::<Vec<_>>()
            .join("\n"),
    });
    state.set_prompt_text(&"x".repeat(1000), 0);
    state.open_system_prompt_modal(
        (0..40)
            .map(|line| format!("system prompt line {line}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let modal_content = render::system_prompt_text_area(area).unwrap();

    assert!(handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: modal_content.x + modal_content.width / 2,
            row: modal_content.y + modal_content.height / 2,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert_eq!(
        state.scroll_offset(&state.scroll_views.system_prompt),
        usize::from(state::MOUSE_WHEEL_SCROLL_ROWS)
    );
    assert_eq!(state.transcript_scroll_offset(), 0);
    assert_eq!(state.activity_scroll_offset(), 0);
    assert_eq!(state.detail_offset(), 0);
    assert_eq!(state.help_offset(), 0);

    assert!(handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollUp,
            column: modal_content.x + modal_content.width / 2,
            row: modal_content.y + modal_content.height / 2,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert_eq!(state.scroll_offset(&state.scroll_views.system_prompt), 0);

    let before = (
        state.transcript_scroll_offset(),
        state.activity_scroll_offset(),
        state.detail_offset(),
        state.help_offset(),
        state.scroll_offset(&state.scroll_views.system_prompt),
    );
    assert!(!handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: 1,
            row: 1,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert_eq!(
        before,
        (
            state.transcript_scroll_offset(),
            state.activity_scroll_offset(),
            state.detail_offset(),
            state.help_offset(),
            state.scroll_offset(&state.scroll_views.system_prompt),
        )
    );
}

#[test]
fn mouse_wheel_scrolls_hovered_scrollable_pane() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState::default();
    for line in 0..30 {
        state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
            text: format!("line {line}"),
        });
    }
    state.apply_activity_event(crate::output::ActivityEvent::Started {
        id: crate::output::ActivityId::new("tool-1"),
        parent_id: None,
        kind: crate::output::ActivityKind::Tool,
        status: crate::output::ActivityStatus::Running,
        metadata: crate::output::ActivityMetadata::new("long detail"),
    });
    state.apply_activity_event(crate::output::ActivityEvent::Delta {
        id: crate::output::ActivityId::new("tool-1"),
        preview: (0..20)
            .map(|line| format!("detail line {line}"))
            .collect::<Vec<_>>()
            .join("\n"),
    });

    state.open_activity_detail();
    assert!(handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: 61,
            row: 18,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert_eq!(
        state.detail_offset(),
        usize::from(state::MOUSE_WHEEL_SCROLL_ROWS)
    );

    assert!(handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollUp,
            column: 61,
            row: 18,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert_eq!(state.detail_offset(), 0);
    assert!(!handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollUp,
            column: 61,
            row: 18,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));

    input::test_support::handle_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Esc,
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut state,
    );
    state.focus_activity_tree();
    for index in 0..40 {
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: crate::output::ActivityId::new(format!("tree-{index}")),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new(format!("tree item {index}")),
        });
    }
    state.selected = 0;
    let selected_before = state.selected_activity_id();
    let detail_before = state.selected_activity_text();
    state.set_scroll_offset(&state.scroll_views.activity_tree, 0);
    state.set_scroll_offset(&state.scroll_views.detail, 2);
    let tree = render::content_text_area_for_pane(
        render::TuiPane::ActivityTree,
        render::layout_for(area, &state).activity_tree.unwrap(),
    );
    assert!(handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: tree.x,
            row: tree.y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert_eq!(
        state.activity_scroll_offset(),
        usize::from(state::MOUSE_WHEEL_SCROLL_ROWS)
    );
    assert_eq!(state.selected, 0);
    assert_eq!(state.selected_activity_id(), selected_before);
    assert_eq!(state.selected_activity_text(), detail_before);
    assert_eq!(state.detail_offset(), 2);
    assert!(handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollUp,
            column: tree.x,
            row: tree.y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert_eq!(state.activity_scroll_offset(), 0);
    assert_eq!(state.selected, 0);
    assert_eq!(state.detail_offset(), 2);

    state.toggle_activity_tree_modal();
    assert!(handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollUp,
            column: 1,
            row: 4,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert_eq!(
        state.transcript_scroll_offset(),
        usize::from(state::MOUSE_WHEEL_SCROLL_ROWS)
    );

    assert!(handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: 1,
            row: 4,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert_eq!(state.transcript_scroll_offset(), 0);
    assert!(!handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: 1,
            row: 4,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));

    state.set_prompt_text(&"0123456789".repeat(100), 0);
    let layout = render::layout_for(area, &state);
    let prompt = layout.pane_area(render::TuiPane::Prompt).unwrap();
    let prompt_before = (
        state.prompt_plain_text(),
        state.prompt_cursor(),
        state.prompt_selection_text(),
        state.detail_offset(),
    );
    assert!(!handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: prompt.x + 1,
            row: prompt.y + 1,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert!(!handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollUp,
            column: prompt.x + 1,
            row: prompt.y + 1,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert_eq!(
        prompt_before,
        (
            state.prompt_plain_text(),
            state.prompt_cursor(),
            state.prompt_selection_text(),
            state.detail_offset(),
        )
    );

    state.show_help = true;
    let help = render::layout_for(area, &state)
        .pane_area(render::TuiPane::Help)
        .unwrap();
    assert!(handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: help.x + help.width / 2,
            row: help.y + help.height / 2,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert_eq!(
        state.help_offset(),
        usize::from(state::MOUSE_WHEEL_SCROLL_ROWS)
    );
    assert_eq!(state.transcript_scroll_offset(), 0);
    assert_eq!(state.activity_scroll_offset(), 0);
    assert!(handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollUp,
            column: help.x + help.width / 2,
            row: help.y + help.height / 2,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert_eq!(state.help_offset(), 0);
    let help_click = classify_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            help.x + help.width / 2,
            help.y + help.height / 2,
        ),
        area,
        &state,
        1,
    );
    assert!(matches!(
        help_click,
        Some(input::DisplayCommand::Mouse(
            input::MouseCommand::ClearSelection
        ))
    ));
    assert_eq!(state.help_offset(), 0);

    assert!(!handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: 99,
            row: 29,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
}

#[test]
fn prompt_wheel_is_a_no_op_and_does_not_replace_the_real_hit_map() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("hello world", 0),
        focus_pane: crate::tui::state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    state.prompt_editor.start_selection_at(1);
    state.prompt_editor.update_selection_at(5);
    let layout = render::layout_for(area, &state);
    let prompt = layout.pane_area(render::TuiPane::Prompt).unwrap();
    let text = render::content_text_area_for_pane(render::TuiPane::Prompt, prompt);
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(area.width, area.height))
            .unwrap();
    terminal.draw(|frame| render::draw(frame, &state)).unwrap();

    let before = (
        state.prompt_plain_text(),
        state.prompt_cursor(),
        state.prompt_selection_text(),
    );
    assert_eq!(
        mouse_scroll_batch(
            mouse(crossterm::event::MouseEventKind::ScrollDown, text.x, text.y),
            area,
            &state,
        ),
        None
    );
    assert!(!handle_mouse_event(
        mouse(crossterm::event::MouseEventKind::ScrollDown, text.x, text.y),
        area,
        &mut state,
    ));
    assert_eq!(
        (
            state.prompt_plain_text(),
            state.prompt_cursor(),
            state.prompt_selection_text(),
        ),
        before
    );

    // Do not redraw after the no-op wheel: the following click/drag must use the existing hit map.
    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left,),
            text.x + 1,
            text.y
        ),
        area,
        &mut state,
    ));
    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left,),
            text.x + 5,
            text.y
        ),
        area,
        &mut state,
    ));
    assert_eq!(state.prompt_selection_text().as_deref(), Some("ello"));
}

#[test]
fn default_layout_routes_right_side_to_transcript() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState::default();
    for line in 0..40 {
        state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
            text: format!("line {line}"),
        });
    }

    let layout = render::layout_for(area, &state);
    assert_eq!(layout.pane_at(90, 4), Some(render::TuiPane::Transcript));
    assert_eq!(layout.pane_area(render::TuiPane::ActivityTree), None);
    assert_eq!(layout.pane_area(render::TuiPane::Detail), None);
    assert_eq!(
        mouse_scroll_batch(
            mouse(crossterm::event::MouseEventKind::ScrollUp, 90, 4,),
            area,
            &state
        )
        .map(|batch| batch.target),
        Some(MouseScrollTarget::Transcript)
    );

    assert!(handle_mouse_event(
        mouse(crossterm::event::MouseEventKind::ScrollUp, 90, 4,),
        area,
        &mut state,
    ));
    assert_eq!(
        state.transcript_scroll_offset(),
        usize::from(state::MOUSE_WHEEL_SCROLL_ROWS)
    );
}

#[test]
fn summary_files_mouse_scroll_targets_hovered_section() {
    let mut state = state::MissionControlState::default();
    state.focus_summary();
    state.summary.entries = vec!["summary\n".repeat(100)];
    for index in 0..100 {
        state.session_files.record(
            "write",
            true,
            &serde_json::json!({"path":format!("{index:03}.rs")}),
            &[],
        );
    }
    let area = ratatui::layout::Rect::new(0, 0, 120, 50);
    state.toggle_session_files_modal();
    let summary = render::layout_for(area, &state).summary.unwrap();
    let files =
        render::summary_section_body(render::layout_for(area, &state).detail.unwrap(), true);
    let log = render::summary_section_body(summary, false);
    let down = crossterm::event::MouseEventKind::ScrollDown;
    assert!(handle_mouse_event(
        mouse(down, files.x, files.y),
        area,
        &mut state
    ));
    assert!(state.session_files.scroll > 0);
    assert_eq!(state.summary.scroll, 0);
    let before = state.session_files.scroll;
    state.focus_summary();
    assert!(handle_mouse_event(
        mouse(down, log.x, log.y),
        area,
        &mut state
    ));
    assert!(state.summary.scroll > 0);
    assert_eq!(state.session_files.scroll, before);
    let click = crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left);
    assert_eq!(
        classify_mouse_event(mouse(click, files.x, files.y), area, &state, 1),
        Some(input::DisplayCommand::Focus(
            input::FocusCommand::HeaderModal(state::ModalKind::SessionFiles)
        ))
    );
    assert!(
        state
            .modals
            .header_modals
            .contains(&state::ModalKind::SessionFiles)
    );
}
