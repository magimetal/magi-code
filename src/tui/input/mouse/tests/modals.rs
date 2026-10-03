use super::*;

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
                (0, state::ModalKind::ActivityTree),
                (1, state::ModalKind::SessionFiles),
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
