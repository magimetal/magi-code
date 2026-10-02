use super::*;

#[derive(Debug, Default, PartialEq, Eq)]
struct MouseHandlingResult {
    changed: bool,
    copy: Option<String>,
}

impl std::ops::Not for MouseHandlingResult {
    type Output = bool;

    fn not(self) -> bool {
        !self.changed && self.copy.is_none()
    }
}

fn handle_mouse_event(
    mouse: crossterm::event::MouseEvent,
    terminal_area: ratatui::layout::Rect,
    state: &mut state::MissionControlState,
) -> MouseHandlingResult {
    handle_mouse_event_with_scroll_rows(mouse, terminal_area, state, state::MOUSE_WHEEL_SCROLL_ROWS)
}

fn handle_mouse_event_with_scroll_rows(
    mouse: crossterm::event::MouseEvent,
    terminal_area: ratatui::layout::Rect,
    state: &mut state::MissionControlState,
    scroll_rows: u16,
) -> MouseHandlingResult {
    let Some(command) = classify_mouse_event(mouse, terminal_area, state, scroll_rows) else {
        return MouseHandlingResult::default();
    };
    let (changed, copy) =
        crate::tui::controller::apply_display_command_for_test(command, state, &[]);
    MouseHandlingResult { changed, copy }
}

fn mouse(
    kind: crossterm::event::MouseEventKind,
    column: u16,
    row: u16,
) -> crossterm::event::MouseEvent {
    crossterm::event::MouseEvent {
        kind,
        column,
        row,
        modifiers: crossterm::event::KeyModifiers::NONE,
    }
}
fn mouse_with_modifiers(
    kind: crossterm::event::MouseEventKind,
    column: u16,
    row: u16,
    modifiers: crossterm::event::KeyModifiers,
) -> crossterm::event::MouseEvent {
    crossterm::event::MouseEvent {
        kind,
        column,
        row,
        modifiers,
    }
}

fn rendered_close_click(
    state: &state::MissionControlState,
    area: ratatui::layout::Rect,
) -> crossterm::event::MouseEvent {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(
        area.right(),
        area.bottom(),
    ))
    .unwrap();
    terminal
        .draw(|frame| render::draw_in_area(frame, area, state))
        .unwrap();
    let buffer = terminal.backend().buffer();
    let search = render::top_modal_close_control_area(area, state).unwrap_or(area);
    let (column, row) = (search.y..search.bottom())
        .find_map(|y| {
            (search.x.max(1)..search.right().min(area.right().saturating_sub(1))).find_map(|x| {
                (buffer[(x, y)].symbol() == "X"
                    && buffer[(x - 1, y)].symbol() == "["
                    && buffer[(x + 1, y)].symbol() == "]")
                    .then_some((x, y))
            })
        })
        .expect("visible [X] close control");
    mouse(
        crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
        column,
        row,
    )
}

#[test]
fn summary_header_toggle_blocks_click_through_and_preserves_running_summary() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let area = ratatui::layout::Rect::new(3, 2, 100, 40);
    for tab in [state::RightColumnTab::Activity, state::RightColumnTab::Diff] {
        let mut state = state::MissionControlState::default();
        state.select_right_column_tab(tab);
        state.summary.enabled = true;
        state.summary.running = true;
        state.summary.entries = vec!["summary line\n".repeat(100)];
        let original = render::layout_for(area, &state);
        let toggle = render::summary_toggle_area(original.header, &state).unwrap();
        let click = mouse(MouseEventKind::Down(MouseButton::Left), toggle.x, toggle.y);
        assert!(handle_mouse_event(click, area, &mut state));
        assert!(state.is_summary_focused());
        let summary = render::layout_for(area, &state).summary.unwrap();
        for kind in [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Drag(MouseButton::Left),
            MouseEventKind::ScrollDown,
        ] {
            let command = classify_mouse_event(
                mouse(kind, original.transcript.x, original.transcript.y),
                area,
                &state,
                1,
            );
            assert_eq!(
                command,
                Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume))
            );
        }
        assert!(handle_mouse_event(
            mouse(MouseEventKind::ScrollDown, summary.x + 2, summary.y + 4),
            area,
            &mut state
        ));
        let scroll = state.summary.scroll;
        assert!(scroll > 0);
        assert!(handle_mouse_event(click, area, &mut state));
        assert_eq!(render::layout_for(area, &state), original);
        assert!(state.summary.enabled && state.summary.running);
        assert_eq!(state.summary.requested_enabled, None);
        assert!(handle_mouse_event(click, area, &mut state));
        assert_eq!(state.summary.scroll, scroll);
        let close = rendered_close_click(&state, area);
        let (_, command) = classify_mouse_input(close, area, &state, 1).into_parts();
        crate::tui::controller::apply_display_command_for_test(command.unwrap(), &mut state, &[]);
        assert_eq!(render::layout_for(area, &state), original);
        assert!(state.summary.enabled && state.summary.running);
        state.open_system_prompt_modal("blocking modal".into());
        assert!(!handle_mouse_event(click, area, &mut state));
        assert!(state.modals.header_modals.is_empty());
    }
}

#[test]
fn activity_and_files_header_clicks_preserve_summary_and_block_underlying_panes() {
    use crossterm::event::{MouseButton, MouseEventKind};
    for width in [60, 100] {
        let area = ratatui::layout::Rect::new(3, 2, width, 40);
        for tab in [state::RightColumnTab::Activity, state::RightColumnTab::Diff] {
            let mut state = state::MissionControlState::default();
            state.select_right_column_tab(tab);
            state.focus_transcript();
            state.set_prompt_text("draft", 3);
            state.focus_summary();
            let original = render::layout_for(area, &state);
            let toggles = render::header_toggle_areas(original.header, &state);
            for (index, modal) in [
                (1, state::ModalKind::ActivityTree),
                (2, state::ModalKind::SessionFiles),
            ] {
                let toggle = toggles[index].unwrap();
                let click = mouse(MouseEventKind::Down(MouseButton::Left), toggle.x, toggle.y);
                assert!(handle_mouse_event(click, area, &mut state));
                assert_eq!(state.top_modal(), Some(modal));
                assert!(
                    state
                        .modals
                        .header_modals
                        .contains(&state::ModalKind::Summary)
                );
                for kind in [
                    MouseEventKind::Down(MouseButton::Left),
                    MouseEventKind::Drag(MouseButton::Left),
                    MouseEventKind::ScrollDown,
                ] {
                    assert_eq!(
                        classify_mouse_event(
                            mouse(kind, original.transcript.x, original.transcript.y),
                            area,
                            &state,
                            1
                        ),
                        Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume))
                    );
                }
                assert!(handle_mouse_event(click, area, &mut state));
                assert_eq!(render::layout_for(area, &state), original);
                assert!(handle_mouse_event(click, area, &mut state));
                let close = rendered_close_click(&state, area);
                let (_, command) = classify_mouse_input(close, area, &state, 1).into_parts();
                crate::tui::controller::apply_display_command_for_test(
                    command.unwrap(),
                    &mut state,
                    &[],
                );
                assert_eq!(state.top_modal(), Some(state::ModalKind::Summary));
                assert_eq!(render::layout_for(area, &state), original);
                assert!(state.is_transcript_focused());
                assert_eq!(state.right_column_tab, tab);
                assert_eq!(state.prompt_plain_text(), "draft");
                assert_eq!(state.prompt_cursor(), 3);
                state.open_system_prompt_modal("blocking modal".into());
                assert!(!handle_mouse_event(click, area, &mut state));
                assert_eq!(state.modals.header_modals, [state::ModalKind::Summary]);
                state.close_system_prompt_modal();
            }
        }
    }
}
#[test]
fn close_click_targets_unfocused_stacked_modal_without_disturbing_prompt() {
    use crossterm::event::{MouseButton, MouseEventKind};
    use state::ModalKind;
    let area = ratatui::layout::Rect::new(3, 2, 120, 40);
    let mut state = state::MissionControlState::default();
    for modal in [
        ModalKind::Summary,
        ModalKind::SessionFiles,
        ModalKind::ActivityTree,
    ] {
        state.focus_header_modal(modal);
    }
    // A resize can leave only borders; hidden Summary controls must not activate.
    for height in 9..=12 {
        let small = ratatui::layout::Rect { height, ..area };
        let summary = render::layout_for(small, &state).summary.unwrap();
        handle_mouse_event(
            mouse(
                MouseEventKind::Down(MouseButton::Left),
                summary.x + 2,
                summary.bottom() - 1,
            ),
            small,
            &mut state,
        );
        assert_eq!(state.summary.requested_enabled, None);
        assert_eq!(state.modals.header_modals.len(), 3);
    }
    state.focus_prompt();
    state.set_prompt_text("draft", 3);
    for (closing, remaining) in [
        (
            ModalKind::SessionFiles,
            vec![ModalKind::Summary, ModalKind::ActivityTree],
        ),
        (ModalKind::Summary, vec![ModalKind::ActivityTree]),
        (ModalKind::ActivityTree, vec![]),
    ] {
        let panel = render::layout_for(area, &state)
            .header_modal_area(closing)
            .unwrap();
        let close = render::header_modal_close_control_area(panel, closing).unwrap();
        let click = mouse(
            MouseEventKind::Down(MouseButton::Left),
            close.right() - 2,
            close.y,
        );
        let (_, command) = classify_mouse_input(click, area, &state, 1).into_parts();
        crate::tui::controller::apply_display_command_for_test(command.unwrap(), &mut state, &[]);
        assert_eq!(state.modals.header_modals, remaining);
        assert!(state.prompt_accepts_input());
        assert_eq!(state.prompt_plain_text(), "draft");
        assert_eq!(state.prompt_cursor(), 3);
    }
}

#[test]
fn pinned_hide_controls_close_focused_and_unfocused_panels() {
    use crossterm::event::{MouseButton::Left, MouseEventKind::Down};
    use state::ModalKind;
    let area = ratatui::layout::Rect::new(0, 0, 150, 40);
    for focused in [false, true] {
        let mut state = state::MissionControlState::default();
        let header = render::layout_for(area, &state).header;
        let pin = render::header_pin_toggle_area(header, &state).unwrap();
        assert!(handle_mouse_event(
            mouse(Down(Left), pin.x, pin.y),
            area,
            &mut state
        ));
        assert!(state.modals.header_modals_pinned);
        let modals = [
            ModalKind::Workspaces,
            ModalKind::ActivityTree,
            ModalKind::SessionFiles,
            ModalKind::Summary,
        ];
        assert_eq!(state.modals.header_modals, modals);
        for modal in modals {
            if focused {
                state.focus_header_modal(modal);
            } else {
                state.focus_prompt();
            }
            let panel = render::layout_for(area, &state)
                .header_modal_area(modal)
                .unwrap();
            let close = render::header_modal_close_control_area(panel, modal).unwrap();
            let (_, command) =
                classify_mouse_input(mouse(Down(Left), close.x, close.y), area, &state, 1)
                    .into_parts();
            crate::tui::controller::apply_display_command_for_test(
                command.unwrap(),
                &mut state,
                &[],
            );
            assert!(!state.modals.header_modals.contains(&modal));
            assert_eq!(
                state.modals.header_modals_pinned,
                !state.modals.header_modals.is_empty()
            );
        }
        assert!(state.modals.header_modals.is_empty());
    }
}

#[test]
fn pin_toggle_click_keeps_transcript_interactive_and_restores_stack_after_changes() {
    use crossterm::event::{MouseButton::Left, MouseEventKind::*};
    let area = ratatui::layout::Rect::new(0, 0, 120, 40);
    let mut state = state::MissionControlState::default();
    for line in 0..80 {
        state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
            text: format!("transcript line {line}"),
        });
    }
    state.focus_summary();
    state.toggle_session_files_modal();
    let opened = state.modals.header_modals.clone();
    let layout = render::layout_for(area, &state);
    let pin = render::header_pin_toggle_area(layout.header, &state).unwrap();
    let click = mouse(Down(Left), pin.x, pin.y);
    assert!(handle_mouse_event(click, area, &mut state));
    assert!(state.modals.header_modals_pinned);
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(area.width, area.height))
            .unwrap();
    terminal.draw(|frame| render::draw(frame, &state)).unwrap();
    let layout = render::layout_for(area, &state);
    let transcript =
        render::content_text_area_for_pane(render::TuiPane::Transcript, layout.transcript);
    let wheel = mouse(ScrollUp, transcript.x, transcript.y);
    assert_eq!(
        mouse_scroll_batch(wheel, area, &state).unwrap().target,
        MouseScrollTarget::Transcript
    );
    assert!(handle_mouse_event(wheel, area, &mut state));
    assert!(state.transcript_scroll_offset() > 0);
    let scroll = state.transcript_scroll_offset();
    terminal.draw(|frame| render::draw(frame, &state)).unwrap();
    assert!(handle_mouse_event(
        mouse(Down(Left), transcript.x, transcript.y),
        area,
        &mut state
    ));
    assert!(state.is_transcript_focused());
    assert_eq!(state.modals.focused_header_modal, None);
    assert_eq!(state.modals.header_modals, opened);
    for tab in [state::RightColumnTab::Diff, state::RightColumnTab::Activity] {
        let target = render::layout_for(area, &state)
            .right_column_tab_area(tab)
            .unwrap();
        assert!(handle_mouse_event(
            mouse(Down(Left), target.x, target.y),
            area,
            &mut state
        ));
        assert_eq!(state.right_column_tab, tab);
        assert_eq!(
            state.header_modal_visible(),
            tab == state::RightColumnTab::Activity
        );
        assert_eq!(state.modals.header_modals, opened);
        assert_eq!(state.transcript_scroll_offset(), scroll);
    }
    state.open_system_prompt_modal("blocking dialog".into());
    handle_mouse_event(click, area, &mut state);
    assert!(state.modals.header_modals_pinned);
    state.close_system_prompt_modal();
    assert!(handle_mouse_event(click, area, &mut state));
    assert!(!state.modals.header_modals_pinned);
    assert_eq!(state.modals.header_modals, opened);
    assert_eq!(
        classify_mouse_event(wheel, area, &state, 3),
        Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume))
    );
}

#[test]
fn rail_clicks_switch_views_while_header_modals_are_open() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let area = ratatui::layout::Rect::new(3, 2, 100, 40);
    for modal_index in 0..3 {
        let mut state = state::MissionControlState::default();
        state.set_prompt_text("draft", 3);
        let layout = render::layout_for(area, &state);
        let toggle = render::header_toggle_areas(layout.header, &state)[modal_index].unwrap();
        assert!(handle_mouse_event(
            mouse(MouseEventKind::Down(MouseButton::Left), toggle.x, toggle.y),
            area,
            &mut state,
        ));
        let modal = state.top_modal();
        for tab in [state::RightColumnTab::Diff, state::RightColumnTab::Activity] {
            let layout = render::layout_for(area, &state);
            let target = layout.right_column_tab_area(tab).unwrap();
            let click = mouse(MouseEventKind::Down(MouseButton::Left), target.x, target.y);
            state.open_system_prompt_modal("blocking dialog".into());
            assert!(!handle_mouse_event(click, area, &mut state));
            assert_ne!(state.right_column_tab, tab);
            state.close_system_prompt_modal();
            assert!(handle_mouse_event(click, area, &mut state));
            assert_eq!(state.right_column_tab, tab);
            assert_eq!(state.top_modal(), modal);
            assert_eq!(state.prompt_plain_text(), "draft");
            assert_eq!(state.prompt_cursor(), 3);
        }
    }
}

#[test]
fn prompt_clicks_focus_editor_without_closing_header_modals() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
    let area = ratatui::layout::Rect::new(0, 0, 100, 40);
    for number in ['1', '2', '3'] {
        let mut state = state::MissionControlState::default();
        state.set_prompt_text("draft", 5);
        input::test_support::handle_key(
            KeyEvent::new(KeyCode::Char(number), KeyModifiers::ALT),
            &mut state,
        );
        let modal = state.top_modal();
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(area.width, area.height))
                .unwrap();
        terminal
            .draw(|frame| render::draw_in_area(frame, area, &state))
            .unwrap();
        let prompt = render::content_text_area_for_pane(
            render::TuiPane::Prompt,
            render::layout_for(area, &state).prompt,
        );
        assert!(handle_mouse_event(
            mouse(MouseEventKind::Down(MouseButton::Left), prompt.x, prompt.y),
            area,
            &mut state
        ));
        assert!(state.prompt_accepts_input());
        assert_eq!(state.top_modal(), modal);
        terminal
            .draw(|frame| render::draw_in_area(frame, area, &state))
            .unwrap();
        assert!(state.prompt_editor.rendered_cursor_position().is_some());
        input::test_support::handle_key(
            KeyEvent::new(KeyCode::Char('7'), KeyModifiers::NONE),
            &mut state,
        );
        assert_eq!(state.prompt_plain_text(), "7draft");
        assert_eq!(state.top_modal(), modal);
        state.set_prompt_text("/n", 2);
        state.recompute_autocomplete(&[state::AutocompleteCandidate::slash_command(
            "new",
            "start a new session",
        )]);
        assert!(state.autocomplete_visible());
        let close = rendered_close_click(&state, area);
        let (_, command) = classify_mouse_input(close, area, &state, 1).into_parts();
        crate::tui::controller::apply_display_command_for_test(command.unwrap(), &mut state, &[]);
        assert_eq!(state.top_modal(), None);
        assert!(state.autocomplete_visible());
        assert_eq!(state.prompt_plain_text(), "/n");
    }
}

#[test]
fn modal_close_clicks_follow_rendered_controls_and_only_close_top_modal() {
    use crossterm::event::{MouseButton, MouseEventKind};
    for area in [
        ratatui::layout::Rect::new(3, 2, 100, 30),
        ratatui::layout::Rect::new(3, 2, 32, 12),
    ] {
        for kind in [
            state::ModalKind::SystemPrompt,
            state::ModalKind::Usage,
            state::ModalKind::ModelPicker,
        ] {
            let mut state = state::MissionControlState::default();
            match kind {
                state::ModalKind::SystemPrompt => {
                    state.open_system_prompt_modal("system prompt".into())
                }
                state::ModalKind::Usage => state.open_usage_modal_loading(),
                state::ModalKind::ModelPicker => {
                    state.open_model_picker(Vec::new(), Default::default(), None, 10)
                }
                _ => unreachable!(),
            }
            state.show_help = true;
            let click = rendered_close_click(&state, area);
            let close = classify_mouse_input(click, area, &state, 1);
            assert!(!matches!(close, input::InputCommand::None));
            for kind in [
                MouseEventKind::Down(MouseButton::Right),
                MouseEventKind::Up(MouseButton::Left),
                MouseEventKind::Drag(MouseButton::Left),
                MouseEventKind::ScrollDown,
            ] {
                assert_ne!(
                    classify_mouse_input(
                        crossterm::event::MouseEvent { kind, ..click },
                        area,
                        &state,
                        1
                    ),
                    close
                );
            }
            assert_ne!(
                classify_mouse_input(
                    mouse(click.kind, click.column + 2, click.row),
                    area,
                    &state,
                    1
                ),
                close
            );
            // The Esc label is clickable too, not just the X.
            assert_eq!(
                classify_mouse_input(
                    mouse(click.kind, click.column - 8, click.row),
                    area,
                    &state,
                    1
                ),
                close
            );
            let (action, display) = close.into_parts();
            assert_eq!(action, input::InputAction::None);
            crate::tui::controller::apply_display_command_for_test(
                display.unwrap(),
                &mut state,
                &[],
            );
            assert!(state.top_modal().is_none());
            assert!(state.show_help);
            let click = rendered_close_click(&state, area);
            let (_, display) = classify_mouse_input(click, area, &state, 1).into_parts();
            crate::tui::controller::apply_display_command_for_test(
                display.unwrap(),
                &mut state,
                &[],
            );
            assert!(!state.show_help);
        }
    }
}

#[test]
fn settings_close_click_preserves_discard_confirmation_and_busy_guard() {
    use crate::tui::settings_editor::{EditorRequest, SettingsEditor};
    let area = ratatui::layout::Rect::new(0, 0, 140, 50);
    let mut state = state::MissionControlState::default();
    let mut editor = SettingsEditor::loading(crate::config::SettingsScope::Global);
    editor.loaded(&crate::config::Settings::default());
    editor.key(crossterm::event::KeyEvent::new(
        crossterm::event::KeyCode::Enter,
        crossterm::event::KeyModifiers::NONE,
    ));
    state.modals.settings_editor = Some(editor);
    for closes in [false, true] {
        let click = rendered_close_click(&state, area);
        let (action, _) = classify_mouse_input(click, area, &state, 1).into_parts();
        let input::InputAction::SettingsEditorKey(key) = action else {
            panic!("close must use Settings Esc handling")
        };
        let result = state.modals.settings_editor.as_mut().unwrap().key(key);
        assert_eq!(matches!(result, EditorRequest::Close), closes);
    }
    let click = rendered_close_click(&state, area);
    state.modals.settings_editor.as_mut().unwrap().busy = true;
    assert!(render::top_modal_close_control_area(area, &state).is_none());
    assert!(matches!(
        classify_mouse_input(click, area, &state, 1),
        input::InputCommand::Action(input::InputAction::SettingsEditorMouse(..))
    ));
}

#[test]
fn saving_login_has_no_clickable_close_control() {
    let area = ratatui::layout::Rect::new(0, 0, 140, 50);
    let mut state = state::MissionControlState::default();
    state.open_connect_provider(Vec::new(), None);
    let click = rendered_close_click(&state, area);
    assert_eq!(
        classify_mouse_input(click, area, &state, 1).into_parts().0,
        input::InputAction::CancelConnectProvider
    );
    state.modals.connect_provider.as_mut().unwrap().stage = state::ConnectProviderStage::Saving;
    assert!(render::top_modal_close_control_area(area, &state).is_none());
    assert_eq!(
        classify_mouse_input(click, area, &state, 1).into_parts().0,
        input::InputAction::None
    );
}

#[test]
fn restart_welcome_blocks_hidden_transcript_mouse_input_but_preserves_prompt() {
    use crossterm::event::{MouseButton::Left, MouseEventKind::*};
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState {
        update_restart_welcome: true,
        release_notes: Some("notes"),
        ..Default::default()
    };
    state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
        text: "hidden persisted conversation".to_string(),
    });
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    terminal.draw(|frame| render::draw(frame, &state)).unwrap();
    let layout = render::layout_for(area, &state);
    let transcript = render::content_text_area_for_pane(
        render::TuiPane::Transcript,
        layout.pane_area(render::TuiPane::Transcript).unwrap(),
    );
    for kind in [Down(Left), Drag(Left), Up(Left), ScrollUp, ScrollDown] {
        let event = mouse(kind, transcript.x, transcript.y);
        assert_eq!(
            classify_mouse_event(event, area, &state, 3),
            Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume))
        );
        assert!(handle_mouse_event(event, area, &mut state).copy.is_none());
    }
    let prompt = render::content_text_area_for_pane(
        render::TuiPane::Prompt,
        layout.pane_area(render::TuiPane::Prompt).unwrap(),
    );
    assert!(matches!(
        classify_mouse_event(mouse(Down(Left), prompt.x, prompt.y), area, &state, 3),
        Some(input::DisplayCommand::Mouse(
            input::MouseCommand::StartPromptSelection { .. }
        ))
    ));
    state.update_restart_welcome = false;
    assert!(matches!(
        classify_mouse_event(
            mouse(Down(Left), transcript.x, transcript.y),
            area,
            &state,
            3
        ),
        Some(input::DisplayCommand::Mouse(
            input::MouseCommand::StartTranscriptSelection { .. }
        ))
    ));
}

#[test]
fn release_notes_mouse_scroll_is_scoped_and_clamped_to_content() {
    use crossterm::event::MouseEventKind;
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState {
        release_notes: Some("notes"),
        ..Default::default()
    };
    state
        .release_notes_area
        .set(ratatui::layout::Rect::new(5, 8, 30, 5));
    state.release_notes_viewport.set((28, 3));
    state.release_notes_total.set(20);
    state.release_notes_viewed.set(3);
    let wheel = mouse(MouseEventKind::ScrollDown, 6, 9);
    assert_eq!(
        mouse_scroll_batch(wheel, area, &state).unwrap().target,
        MouseScrollTarget::ReleaseNotes
    );
    assert!(handle_mouse_event_with_scroll_rows(wheel, area, &mut state, 100).changed);
    assert_eq!(state.release_notes_offset.get(), 17);
    assert!(!handle_mouse_event_with_scroll_rows(wheel, area, &mut state, 100).changed);
    assert_eq!(state.release_notes_offset.get(), 17);
    assert!(!crate::tui::release_notes::mouse_scroll_hit(
        mouse(MouseEventKind::ScrollDown, 4, 9),
        &state
    ));
    assert!(!crate::tui::release_notes::mouse_scroll_hit(
        mouse(MouseEventKind::ScrollDown, 35, 9),
        &state
    ));
    assert!(!crate::tui::release_notes::mouse_scroll_hit(
        mouse(
            MouseEventKind::Down(crossterm::event::MouseButton::Left),
            6,
            9
        ),
        &state
    ));
    state.transcript_only_layout = true;
    assert!(!crate::tui::release_notes::mouse_scroll_hit(wheel, &state));
    state.transcript_only_layout = false;
    state.right_column_tab = state::RightColumnTab::Diff;
    assert!(!crate::tui::release_notes::mouse_scroll_hit(wheel, &state));
    state.right_column_tab = state::RightColumnTab::Activity;
    state.open_system_prompt_modal("system prompt".into());
    assert!(!crate::tui::release_notes::mouse_scroll_hit(wheel, &state));
}

#[test]
fn system_prompt_and_rewind_wheel_include_gutter_but_not_modal_edges() {
    use crossterm::event::MouseEventKind::{Down, Drag, ScrollDown, ScrollUp};

    let terminal_area = ratatui::layout::Rect::new(0, 0, 100, 30);
    for modal in [state::ModalKind::SystemPrompt, state::ModalKind::Rewind] {
        let mut state = state::MissionControlState::default();
        let (text, batch_target, scroll_target) = match modal {
            state::ModalKind::SystemPrompt => {
                state.open_system_prompt_modal("system prompt".to_string());
                (
                    render::system_prompt_text_area(terminal_area).unwrap(),
                    MouseScrollTarget::SystemPrompt,
                    input::ScrollTarget::SystemPrompt,
                )
            }
            state::ModalKind::Rewind => {
                state.open_rewind_modal("rewind".to_string(), None, false);
                (
                    render::rewind_modal_text_area(terminal_area).unwrap(),
                    MouseScrollTarget::RewindModal,
                    input::ScrollTarget::Rewind,
                )
            }
            _ => unreachable!(),
        };
        for kind in [ScrollDown, ScrollUp] {
            for column in [text.x, text.right() - 1] {
                let event = mouse(kind, column, text.y);
                assert_eq!(
                    mouse_scroll_batch(event, terminal_area, &state),
                    Some(MouseScrollBatch {
                        target: batch_target,
                        kind,
                    }),
                    "{modal:?} at column {column}"
                );
                assert_eq!(
                    classify_mouse_event(event, terminal_area, &state, 3),
                    Some(input::DisplayCommand::Scroll(input::ScrollCommand {
                        target: scroll_target,
                        down: kind == ScrollDown,
                        rows: 3,
                        visible_rows: text.height,
                        wrap_width: render::scroll_view_content_width(text),
                    }))
                );
            }
            for (column, row) in [
                (text.x - 1, text.y),
                (text.right(), text.y),
                (text.right() - 1, text.y - 1),
                (text.right() - 1, text.bottom()),
            ] {
                let event = mouse(kind, column, row);
                assert_eq!(mouse_scroll_batch(event, terminal_area, &state), None);
                assert_eq!(classify_mouse_event(event, terminal_area, &state, 3), None);
            }
        }
        for kind in [
            Down(crossterm::event::MouseButton::Left),
            Drag(crossterm::event::MouseButton::Left),
        ] {
            let event = mouse(kind, text.right() - 1, text.y);
            assert_eq!(mouse_scroll_batch(event, terminal_area, &state), None);
            assert_eq!(
                classify_mouse_event(event, terminal_area, &state, 3),
                Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume))
            );
        }
    }
}

#[test]
fn usage_wheel_scrolls_content_and_gutter_without_reaching_underlying_panes() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut state = state::MissionControlState::default();
    state.open_usage_modal_loading();
    state.set_usage_modal_result(crate::tui::usage::UsageLoadResult::Loaded(
        crate::tui::usage::UsageReport {
            generated_at: None,
            help: Vec::new(),
            warning: None,
            providers: (0..40)
                .map(|row| crate::tui::usage::UsageProviderRow {
                    provider: format!("provider-{row}"),
                    label: format!("Provider {row}"),
                    source: "source".to_string(),
                    plan: None,
                    status: "fresh".to_string(),
                    windows: Vec::new(),
                })
                .collect(),
        },
    ));
    let text = render::usage_modal_text_area(area).unwrap();
    assert_eq!(state.top_modal(), Some(state::ModalKind::Usage));
    assert!(state.usage_scroll_overflow(text.height, render::scroll_view_content_width(text)) > 3);
    for column in [text.x, text.right() - 1] {
        assert!(matches!(
            classify_mouse_event(
                mouse(crossterm::event::MouseEventKind::ScrollDown, column, text.y),
                area,
                &state,
                3
            ),
            Some(input::DisplayCommand::Scroll(input::ScrollCommand {
                target: input::ScrollTarget::Usage,
                ..
            }))
        ));
        assert!(handle_mouse_event_with_scroll_rows(
            mouse(crossterm::event::MouseEventKind::ScrollDown, column, text.y),
            area,
            &mut state,
            3,
        ));
        assert_eq!(state.scroll_offset(&state.scroll_views.usage_modal), 3);
        assert!(handle_mouse_event_with_scroll_rows(
            mouse(crossterm::event::MouseEventKind::ScrollUp, column, text.y),
            area,
            &mut state,
            3,
        ));
        assert_eq!(state.scroll_offset(&state.scroll_views.usage_modal), 0);
    }
    assert!(!handle_mouse_event(
        mouse(crossterm::event::MouseEventKind::ScrollDown, 1, 1),
        area,
        &mut state,
    ));
    assert_eq!(state.transcript_scroll_offset(), 0);
    assert_eq!(state.activity_scroll_offset(), 0);
    assert_eq!(state.detail_offset(), 0);
    assert_eq!(state.scroll_offset(&state.scroll_views.usage_modal), 0);
}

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

#[test]
fn session_picker_mouse_wheel_scrolls_list_and_blocks_fallthrough() {
    let mut state = state::MissionControlState {
        transcript: vec!["hello\nworld\nagain".to_string()].into(),
        ..Default::default()
    };
    state.open_session_picker(
        (0..4)
            .map(|index| state::SessionPickerRow {
                id: format!("session-{index}"),
                label: format!("session-{index}"),
                is_current: false,
                preview: None,
            })
            .collect(),
        2,
    );
    let area = ratatui::layout::Rect::new(0, 0, 80, 24);
    let list = render::sessions_modal_list_area(area).unwrap();
    let result = handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: list.x,
            row: list.y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    );
    assert!(result.changed);
    assert_eq!(state.modals.session_picker.as_ref().unwrap().selected, 1);
    assert_eq!(state.transcript_scroll_offset(), 0);
}

#[test]
fn session_picker_mouse_wheel_at_bounds_is_bounded() {
    let mut state = state::MissionControlState {
        transcript: vec!["hello\nworld\nagain".to_string()].into(),
        ..Default::default()
    };
    state.open_session_picker(
        (0..3)
            .map(|index| state::SessionPickerRow {
                id: format!("session-{index}"),
                label: format!("session-{index}"),
                is_current: false,
                preview: None,
            })
            .collect(),
        2,
    );
    let area = ratatui::layout::Rect::new(0, 0, 80, 24);
    let list = render::sessions_modal_list_area(area).unwrap();

    let at_top = handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollUp,
            column: list.x,
            row: list.y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    );
    assert!(!at_top.changed);
    assert_eq!(state.modals.session_picker.as_ref().unwrap().selected, 0);
    assert_eq!(state.scroll_offset(&state.scroll_views.session_list), 0);
    assert_eq!(state.transcript_scroll_offset(), 0);
    assert_eq!(state.activity_scroll_offset(), 0);
    assert_eq!(state.detail_offset(), 0);
    assert_eq!(state.help_offset(), 0);

    for _ in 0..4 {
        let _ = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: list.x,
                row: list.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
    }
    let picker = state.modals.session_picker.as_ref().unwrap();
    assert_eq!(picker.selected, 2);
    assert_eq!(state.scroll_offset(&state.scroll_views.session_list), 0);
    assert_eq!(state.transcript_scroll_offset(), 0);
    assert_eq!(state.activity_scroll_offset(), 0);
    assert_eq!(state.detail_offset(), 0);
    assert_eq!(state.help_offset(), 0);
}

#[test]
fn session_picker_preview_mouse_wheel_scrolls_preview_and_blocks_fallthrough() {
    let mut state = state::MissionControlState {
        transcript: vec!["hello\nworld\nagain".to_string()].into(),
        ..Default::default()
    };
    state.open_session_picker(
        vec![state::SessionPickerRow {
            id: "session-a".to_string(),
            label: "session-a".to_string(),
            is_current: false,
            preview: None,
        }],
        2,
    );
    state.set_session_preview(
        "session-a",
        state::SessionPreviewState::Ready(state::SessionPreview {
            first: state::PreviewMessage {
                role: "user",
                text: (0..40)
                    .map(|index| format!("preview line {index}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            },
            most_recent: None,
        }),
    );
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let preview = render::sessions_modal_preview_area(area).unwrap();
    let result = handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: preview.x,
            row: preview.y,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        area,
        &mut state,
    );

    assert!(result.changed);
    let picker = state.modals.session_picker.as_ref().unwrap();
    assert_eq!(picker.selected, 0);
    assert!(state.scroll_offset(&state.scroll_views.session_preview) > 0);
    assert_eq!(state.transcript_scroll_offset(), 0);
    assert_eq!(state.activity_scroll_offset(), 0);
    assert_eq!(state.detail_offset(), 0);
    assert_eq!(state.help_offset(), 0);
}

#[test]
fn skills_modal_mouse_blocks_fallthrough() {
    let mut state = state::MissionControlState {
        transcript: vec!["hello\nworld\nagain".to_string()].into(),
        ..Default::default()
    };
    state.open_skills_modal(
        vec![state::SkillToggleRow {
            name: "review".to_string(),
            source: "test".to_string(),
            enabled: true,
        }],
        input::DEFAULT_PICKER_VISIBLE_ROWS as usize,
    );
    let result = handle_mouse_event(
        crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::ScrollDown,
            column: 1,
            row: 1,
            modifiers: crossterm::event::KeyModifiers::NONE,
        },
        ratatui::layout::Rect::new(0, 0, 80, 24),
        &mut state,
    );
    assert!(!result.changed);
    assert_eq!(state.transcript_scroll_offset(), 0);
}

#[test]
fn skills_modal_mouse_wheel_scrolls_view_without_moving_selection() {
    let mut state = state::MissionControlState::default();
    state.open_skills_modal(
        (0..20)
            .map(|index| state::SkillToggleRow {
                name: format!("skill-{index}"),
                source: "test".to_string(),
                enabled: true,
            })
            .collect(),
        input::DEFAULT_PICKER_VISIBLE_ROWS as usize,
    );
    let terminal_area = ratatui::layout::Rect::new(0, 0, 80, 24);
    let list_area = render::skills_modal_list_area(terminal_area).unwrap();

    let result = handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::ScrollDown,
            list_area.x,
            list_area.y,
        ),
        terminal_area,
        &mut state,
    );

    assert!(result.changed);
    assert_eq!(state.modals.skills_modal.as_ref().unwrap().selected, 0);
    assert!(state.scroll_offset(&state.scroll_views.skills_modal) > 0);
}

#[test]
fn skills_modal_click_toggles_row() {
    let mut state = state::MissionControlState::default();
    state.open_skills_modal(
        vec![state::SkillToggleRow {
            name: "review".to_string(),
            source: "test".to_string(),
            enabled: true,
        }],
        input::DEFAULT_PICKER_VISIBLE_ROWS as usize,
    );
    let terminal_area = ratatui::layout::Rect::new(0, 0, 80, 24);
    let list_area = render::skills_modal_list_area(terminal_area).unwrap();

    assert_eq!(
        classify_mouse_input(
            mouse(
                crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left,),
                list_area.x + 2,
                list_area.y + 1,
            ),
            terminal_area,
            &state,
            3,
        ),
        input::InputCommand::action(input::InputAction::SetSkillEnabled {
            name: "review".to_string(),
            enabled: false,
        })
    );
}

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
fn right_column_tab_rail_clicks_use_tab_edges_and_consume_other_hits() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 37);
    let mut state = state::MissionControlState::default();
    state.focus_transcript();
    let layout = render::layout_for(area, &state);
    let rail = layout
        .pane_area(render::TuiPane::RightColumnRail)
        .expect("right-column rail");

    for tab in [
        crate::tui::state::RightColumnTab::Activity,
        crate::tui::state::RightColumnTab::Diff,
    ] {
        let tab_area = layout.right_column_tab_area(tab).expect("tab area");
        for (column, row) in [
            (tab_area.x, tab_area.y),
            (
                tab_area.x + tab_area.width - 1,
                tab_area.y + tab_area.height - 1,
            ),
        ] {
            assert_eq!(
                classify_mouse_event(
                    mouse(
                        crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                        column,
                        row,
                    ),
                    area,
                    &state,
                    1,
                ),
                Some(input::DisplayCommand::Focus(
                    input::FocusCommand::RightColumnTab(tab),
                ))
            );
        }
    }

    let activity_tab = layout
        .right_column_tab_area(crate::tui::state::RightColumnTab::Activity)
        .expect("activity tab area");
    let separator_row = activity_tab.y + activity_tab.height;
    assert_eq!(
        classify_mouse_event(
            mouse(
                crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                rail.x,
                separator_row,
            ),
            area,
            &state,
            1,
        ),
        Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume))
    );
    for kind in [
        crossterm::event::MouseEventKind::ScrollDown,
        crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
        crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
    ] {
        assert_eq!(
            classify_mouse_event(mouse(kind, rail.x, separator_row), area, &state, 1),
            Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume))
        );
    }

    let summary_toggle = render::summary_toggle_area(layout.header, &state).unwrap();
    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            summary_toggle.x,
            summary_toggle.y,
        ),
        area,
        &mut state,
    ));
    assert!(state.is_summary_focused());

    let summary = render::layout_for(area, &state)
        .pane_area(render::TuiPane::Summary)
        .expect("summary pane");
    for kind in [
        crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
        crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
    ] {
        assert_eq!(
            classify_mouse_event(mouse(kind, summary.x, summary.y), area, &state, 1),
            Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume))
        );
    }
    let text = render::content_text_area_for_pane(render::TuiPane::Summary, summary);
    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            text.x,
            text.y
        ),
        area,
        &mut state
    ));
    assert_eq!(state.summary.requested_enabled, Some(true));
    state.summary.entries = vec!["summary line\n".repeat(100)];
    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::ScrollDown,
            text.x,
            text.y + 2
        ),
        area,
        &mut state
    ));
    assert!(state.summary.scroll > 0);

    let summary_toggle = render::summary_toggle_area(layout.header, &state).unwrap();
    assert!(handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            summary_toggle.x,
            summary_toggle.y,
        ),
        area,
        &mut state,
    ));
    assert!(state.modals.header_modals.is_empty());
    assert!(state.is_transcript_focused());
}

fn assert_modal_owns_right_column_rail_click(
    state: &mut state::MissionControlState,
    area: ratatui::layout::Rect,
) {
    let tab_area = render::layout_for(area, state)
        .right_column_tab_area(crate::tui::state::RightColumnTab::Diff)
        .expect("diff rail tab area");
    let column = tab_area.x;
    let row = tab_area.y;
    let before = (state.right_column_tab, state.focus_pane);

    assert_eq!(
        classify_mouse_event(
            mouse(
                crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column,
                row,
            ),
            area,
            state,
            1,
        ),
        Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume))
    );
    let result = handle_mouse_event(
        mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column,
            row,
        ),
        area,
        state,
    );
    assert!(!result.changed);
    assert_eq!((state.right_column_tab, state.focus_pane), before);
}

#[test]
fn modal_mouse_owns_right_column_rail_clicks_without_changing_focus() {
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);

    let mut system_prompt = state::MissionControlState::default();
    system_prompt.open_system_prompt_modal("system prompt".to_string());
    assert_modal_owns_right_column_rail_click(&mut system_prompt, area);

    let mut usage = state::MissionControlState::default();
    usage.open_usage_modal_loading();
    assert_modal_owns_right_column_rail_click(&mut usage, area);

    let mut model_picker = state::MissionControlState::default();
    model_picker.open_model_picker(
        vec![crate::model_catalog::ModelCatalogEntry::new_codex(
            "gpt-test",
        )],
        std::collections::BTreeSet::new(),
        None,
        10,
    );
    assert_modal_owns_right_column_rail_click(&mut model_picker, area);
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

#[test]
fn four_header_shortcuts_and_clicks_select_same_panels() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
    let modals = [
        state::ModalKind::Workspaces,
        state::ModalKind::ActivityTree,
        state::ModalKind::SessionFiles,
        state::ModalKind::Summary,
    ];
    for width in [30, 60, 80, 160] {
        let area = ratatui::layout::Rect::new(0, 0, width, 30);
        let base = state::MissionControlState::default();
        let header = render::layout_for(area, &base).header;
        for (index, toggle) in render::header_toggle_areas(header, &base)
            .into_iter()
            .enumerate()
        {
            let mut keyboard = state::MissionControlState::default();
            super::super::test_support::handle_key(
                KeyEvent::new(
                    KeyCode::Char(char::from(b'1' + index as u8)),
                    KeyModifiers::ALT,
                ),
                &mut keyboard,
            );
            assert_eq!(keyboard.modals.header_modals, [modals[index]]);
            if let Some(toggle) = toggle {
                let mut clicked = state::MissionControlState::default();
                handle_mouse_event(
                    mouse(MouseEventKind::Down(MouseButton::Left), toggle.x, toggle.y),
                    area,
                    &mut clicked,
                );
                assert_eq!(clicked.modals.header_modals, keyboard.modals.header_modals);
            }
        }
    }
}
