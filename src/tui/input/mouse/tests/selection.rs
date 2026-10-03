use super::*;
#[test]
fn mouse_activity_tree_opens_details_and_keyboard_preserves_expansion_access() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState {
        focus_pane: crate::tui::state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let parent = crate::output::ActivityId::new("parent");
    let child = crate::output::ActivityId::new("child");
    let sibling = crate::output::ActivityId::new("sibling");
    state.apply_activity_event(crate::output::ActivityEvent::Started {
        id: parent.clone(),
        parent_id: None,
        kind: crate::output::ActivityKind::Tool,
        status: crate::output::ActivityStatus::Running,
        metadata: crate::output::ActivityMetadata::new("parent item"),
    });
    state.apply_activity_event(crate::output::ActivityEvent::Started {
        id: child,
        parent_id: Some(parent.clone()),
        kind: crate::output::ActivityKind::Tool,
        status: crate::output::ActivityStatus::Running,
        metadata: crate::output::ActivityMetadata::new("child item"),
    });
    state.apply_activity_event(crate::output::ActivityEvent::Started {
        id: sibling.clone(),
        parent_id: None,
        kind: crate::output::ActivityKind::Tool,
        status: crate::output::ActivityStatus::Running,
        metadata: crate::output::ActivityMetadata::new("sibling item"),
    });

    state.focus_activity_tree();
    let tree = render::layout_for(area, &state)
        .pane_area(render::TuiPane::ActivityTree)
        .unwrap();
    let text = render::content_text_area_for_pane(render::TuiPane::ActivityTree, tree);

    assert!(handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: text.x,
            row: text.y + 2,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert_eq!(state.top_modal(), Some(state::ModalKind::ActivityDetail));
    assert_eq!(state.selected_activity_id(), Some(sibling.clone()));
    assert!(state.expanded.contains(&parent));

    input::test_support::handle_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Esc,
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut state,
    );
    assert!(handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: text.x,
            row: text.y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    ));
    assert_eq!(state.selected_activity_id(), Some(parent.clone()));
    assert!(state.expanded.contains(&parent));

    input::test_support::handle_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Esc,
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut state,
    );
    input::test_support::handle_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Left,
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut state,
    );
    assert!(!state.expanded.contains(&parent));
    input::test_support::handle_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Right,
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut state,
    );
    assert!(state.expanded.contains(&parent));
}

#[test]
fn mouse_detail_metadata_heading_toggles_but_other_detail_rows_do_not() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState {
        focus_pane: crate::tui::state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let mut metadata = crate::output::ActivityMetadata::new("metadata click");
    metadata.fields = vec![("value".to_string(), "visible expanded value".to_string())];
    state.apply_activity_event(crate::output::ActivityEvent::Started {
        id: crate::output::ActivityId::new("metadata-click"),
        parent_id: None,
        kind: crate::output::ActivityKind::Tool,
        status: crate::output::ActivityStatus::Success,
        metadata,
    });
    state.open_activity_detail();
    let detail = render::activity_detail_modal_area(area);
    let text = render::content_text_area_for_pane(render::TuiPane::Detail, detail);
    let wrap_width = render::scroll_view_content_width(text).max(1);
    let header_row = state
        .detail_metadata_header_viewport_rows(text.height, wrap_width)
        .unwrap()
        .start;

    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            text.x,
            text.y + header_row,
        ),
        area,
        &mut state,
    ));
    assert!(state.is_activity_detail_focused());
    assert!(state.detail_metadata_expanded());
    assert!(
        state
            .visible_activity_body_lines(0, usize::MAX, wrap_width)
            .iter()
            .any(|line| line.plain_text().contains("visible expanded value"))
    );

    assert!(!handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            text.x,
            text.y,
        ),
        area,
        &mut state,
    ));
    assert!(state.detail_metadata_expanded());

    let header_row = state
        .detail_metadata_header_viewport_rows(text.height, wrap_width)
        .unwrap()
        .start;
    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            text.x,
            text.y + header_row,
        ),
        area,
        &mut state,
    ));
    assert!(!state.detail_metadata_expanded());
}

#[test]
fn mouse_detail_wrapped_metadata_heading_accepts_continuation_row_click() {
    let area = ratatui::layout::Rect::new(0, 0, 30, 30);
    let mut state = state::MissionControlState::default();
    state.apply_activity_event(crate::output::ActivityEvent::ToolResultDetail {
        id: crate::output::ActivityId::new("wrapped-metadata-click"),
        detail: crate::output::ToolActivityDetail {
            tool_name: "read".into(),
            label: "read file".into(),
            params: serde_json::json!({"path":"file.txt"}),
            metadata: serde_json::json!({"lines":1}),
            status: crate::output::ActivityStatus::Success,
            output: "visible output".into(),
            applied_diff: None,
        },
    });
    state.open_activity_detail();
    let detail = render::activity_detail_modal_area(area);
    let text = render::content_text_area_for_pane(render::TuiPane::Detail, detail);
    let wrap_width = render::scroll_view_content_width(text).max(1);
    let header_rows = state
        .detail_metadata_header_viewport_rows(text.height, wrap_width)
        .unwrap();
    assert!(header_rows.len() > 1);

    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            text.x,
            text.y + header_rows.end - 1,
        ),
        area,
        &mut state,
    ));
    assert!(state.detail_metadata_expanded());
}

#[test]
fn mouse_transcript_click_keeps_selection_behavior() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState {
        focus_pane: crate::tui::state::TuiFocusPane::Prompt,
        transcript: vec!["tool: ✓ read • done".to_string()].into(),
        ..Default::default()
    };
    let transcript = render::layout_for(area, &state)
        .pane_area(render::TuiPane::Transcript)
        .unwrap();
    let text = render::content_text_area_for_pane(render::TuiPane::Transcript, transcript);
    let result = handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: text.x + 4,
            row: text.y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    );

    assert!(result.changed);
    assert!(!state.is_activity_tree_focused());
    assert!(state.selection.is_some());
}

#[test]
fn mouse_prompt_drag_returns_copy_and_up_without_down_does_not() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("hello world", 0),
        focus_pane: crate::tui::state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let prompt = render::layout_for(area, &state)
        .pane_area(render::TuiPane::Prompt)
        .unwrap();
    let text = render::content_text_area_for_pane(render::TuiPane::Prompt, prompt);
    let backend = ratatui::backend::TestBackend::new(area.width, area.height);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| render::draw(frame, &state)).unwrap();

    let no_down = handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
            column: text.x + 1,
            row: text.y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    );
    assert_eq!(no_down.copy, None);
    assert_eq!(state.prompt_cursor(), 1);
    terminal.draw(|frame| render::draw(frame, &state)).unwrap();

    handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: text.x,
            row: text.y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    );
    terminal.draw(|frame| render::draw(frame, &state)).unwrap();
    handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
            column: text.x + 5,
            row: text.y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    );
    terminal.draw(|frame| render::draw(frame, &state)).unwrap();
    let copied = handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
            column: text.x + 5,
            row: text.y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    );
    assert_eq!(copied.copy.as_deref(), Some("hello"));
    assert!(state.selection.is_none());
}

#[test]
fn mouse_transcript_drag_copies_visible_text_without_soft_wrap_newline() {
    let area = ratatui::layout::Rect::new(0, 0, 80, 24);
    let mut state = state::MissionControlState::default();
    state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
        text: "abcdef ghij".to_string(),
    });
    let transcript = render::layout_for(area, &state)
        .pane_area(render::TuiPane::Transcript)
        .unwrap();
    let text = render::content_text_area_for_pane(render::TuiPane::Transcript, transcript);
    let wrap_width = render::transcript_scroll_view_content_width(text).max(1);
    let (row, start, end) = crate::tui::transcript_cards::visual_lines(&state, wrap_width)
        .into_iter()
        .enumerate()
        .find_map(|(row, line)| {
            let rendered = crate::tui::transcript_cards::rendered_line_text(&line.line);
            let start = rendered.find("abcdef")?;
            Some((row as u16, start, start + "abcdef".len()))
        })
        .expect("user message row");
    handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            text.x + u16::try_from(start).unwrap_or(u16::MAX),
            text.y + row,
        ),
        area,
        &mut state,
    );
    handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
            text.x + u16::try_from(end).unwrap_or(u16::MAX),
            text.y + row,
        ),
        area,
        &mut state,
    );
    let copied = handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
            text.x + u16::try_from(end).unwrap_or(u16::MAX),
            text.y + row,
        ),
        area,
        &mut state,
    );
    assert_eq!(copied.copy.as_deref(), Some("abcdef"));
}

#[test]
fn mouse_transcript_word_wrap_selection_keeps_spaces_and_no_soft_newline() {
    let area = ratatui::layout::Rect::new(0, 0, 28, 24);
    let mut state = state::MissionControlState {
        transcript: vec!["you: alpha beta gamma delta".to_string()].into(),
        ..Default::default()
    };
    let transcript = render::layout_for(area, &state)
        .pane_area(render::TuiPane::Transcript)
        .unwrap();
    let text = render::content_text_area_for_pane(render::TuiPane::Transcript, transcript);
    let wrap_width = render::transcript_scroll_view_content_width(text).max(1);
    let lines = crate::tui::transcript_cards::visual_lines(&state, wrap_width);
    let (first_row, first_start) = lines
        .iter()
        .enumerate()
        .find_map(|(row, line)| {
            let rendered = crate::tui::transcript_cards::rendered_line_text(&line.line);
            let start = rendered.find("alpha")?;
            Some((row, start))
        })
        .expect("first wrapped user row");
    let (second_row, second_end) = lines
        .iter()
        .enumerate()
        .find_map(|(row, line)| {
            if row != first_row + 1 {
                return None;
            }
            let rendered = crate::tui::transcript_cards::rendered_line_text(&line.line);
            let end = rendered.find("gamma")?.saturating_add("gamma".len());
            Some((row, end))
        })
        .expect("next wrapped user row");
    assert_eq!(second_row, first_row + 1);

    handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            text.x + u16::try_from(first_start).unwrap_or(u16::MAX),
            text.y + u16::try_from(first_row).unwrap_or(u16::MAX),
        ),
        area,
        &mut state,
    );
    handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
            text.x + u16::try_from(second_end).unwrap_or(u16::MAX),
            text.y + u16::try_from(second_row).unwrap_or(u16::MAX),
        ),
        area,
        &mut state,
    );
    let copied = handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
            text.x + u16::try_from(second_end).unwrap_or(u16::MAX),
            text.y + u16::try_from(second_row).unwrap_or(u16::MAX),
        ),
        area,
        &mut state,
    );
    assert_eq!(copied.copy.as_deref(), Some("alpha beta gamma"));
    assert!(!copied.copy.as_deref().unwrap_or_default().contains('\n'));
}
