use super::super::*;
use super::support::*;
use crate::tui::state::{ModalKind, RightColumnTab, TuiFocusPane};

#[test]
fn unpinning_closes_only_stacks_opened_by_pin() {
    let pin = modified_key(KeyCode::Char('a'), KeyModifiers::ALT);
    for tab in [RightColumnTab::Activity, RightColumnTab::Diff] {
        for already_open in [false, true] {
            let mut state = state_with_activity();
            state.select_right_column_tab(tab);
            state.set_prompt_text("draft", 3);
            if already_open {
                state.focus_summary();
            }
            handle_key(pin, &mut state);
            let opened = state.modals.header_modals.clone();
            handle_key(pin, &mut state);
            assert!(!state.modals.header_modals_pinned);
            if already_open {
                assert_eq!(state.modals.header_modals, opened);
            } else {
                assert!(state.modals.header_modals.is_empty());
                assert_eq!(state.modals.focused_header_modal, None);
            }
            handle_key(pin, &mut state);
            assert_eq!(state.modals.header_modals, opened);
            assert_eq!(state.right_column_tab, tab);
            assert_eq!(state.prompt_plain_text(), "draft");
            assert_eq!(state.prompt_cursor(), 3);
        }
    }
}

#[test]
fn pinning_empty_stack_opens_all_and_last_keyboard_hide_unpins() {
    for tab in [RightColumnTab::Activity, RightColumnTab::Diff] {
        let mut state = state_with_activity();
        state.select_right_column_tab(tab);
        state.set_prompt_text("draft", 3);
        handle_key(
            modified_key(KeyCode::Char('a'), KeyModifiers::ALT),
            &mut state,
        );
        assert!(state.modals.header_modals_pinned);
        assert_eq!(
            state.modals.header_modals,
            [
                ModalKind::Workspaces,
                ModalKind::ActivityTree,
                ModalKind::SessionFiles,
                ModalKind::Summary
            ]
        );
        assert!(state.prompt_accepts_input());
        for (index, number) in ['3', '2', '4', '1'].into_iter().enumerate() {
            handle_key(
                modified_key(KeyCode::Char(number), KeyModifiers::ALT),
                &mut state,
            );
            assert_eq!(state.modals.header_modals.len(), 3 - index);
            assert_eq!(state.modals.header_modals_pinned, index != 3);
        }
        assert_eq!(state.right_column_tab, tab);
        assert_eq!(state.prompt_plain_text(), "draft");
        assert_eq!(state.prompt_cursor(), 3);
        assert_eq!(state.summary.requested_enabled, None);
    }
}

#[test]
fn pinning_keeps_stack_on_transcript_and_restores_overlays_when_unpinned() {
    let pin = modified_key(KeyCode::Char('a'), KeyModifiers::ALT);
    for starting_tab in [RightColumnTab::Activity, RightColumnTab::Diff] {
        let mut state = state_with_activity();
        state.select_right_column_tab(starting_tab);
        for number in ['3', '2', '1'] {
            handle_key(
                modified_key(KeyCode::Char(number), KeyModifiers::ALT),
                &mut state,
            );
        }
        let opened = state.modals.header_modals.clone();
        state.set_prompt_text("draft", 3);
        state.summary.scroll = 2;
        state.session_files.scroll = 3;
        handle_key(pin, &mut state);
        assert!(state.modals.header_modals_pinned);
        assert_eq!(
            state.header_modal_visible(),
            starting_tab == RightColumnTab::Activity
        );
        state.select_right_column_tab(RightColumnTab::Activity);
        state.focus_prompt();
        handle_key(key(KeyCode::Tab), &mut state);
        assert!(state.is_transcript_focused());
        assert_eq!(state.modals.focused_header_modal, None);
        for &modal in &opened {
            handle_key(key(KeyCode::Tab), &mut state);
            assert_eq!(state.modals.focused_header_modal, Some(modal));
            handle_key(key(KeyCode::Esc), &mut state);
            assert_eq!(state.modals.focused_header_modal, Some(modal));
            assert_eq!(state.modals.header_modals, opened);
        }
        handle_key(key(KeyCode::Tab), &mut state);
        assert!(state.prompt_accepts_input());
        handle_key(key(KeyCode::BackTab), &mut state);
        assert_eq!(state.right_column_tab, RightColumnTab::Diff);
        assert_eq!(state.top_modal(), None);
        assert!(state.prompt_accepts_input());
        handle_key(key(KeyCode::Tab), &mut state);
        assert!(
            !state.is_prompt_focused(),
            "Changes columns retain keyboard navigation"
        );
        handle_key(key(KeyCode::Esc), &mut state);
        assert!(state.prompt_accepts_input());
        handle_key(key(KeyCode::BackTab), &mut state);
        assert_eq!(state.right_column_tab, RightColumnTab::Activity);
        assert!(state.header_modal_visible());
        assert_eq!(state.modals.header_modals, opened);
        assert_eq!(state.prompt_plain_text(), "draft");
        assert_eq!(state.prompt_cursor(), 3);
        assert_eq!(state.summary.scroll, 2);
        assert_eq!(state.session_files.scroll, 3);
        assert_eq!(state.summary.requested_enabled, None);
        handle_key(key(KeyCode::BackTab), &mut state);
        handle_key(pin, &mut state);
        assert!(!state.modals.header_modals_pinned);
        assert!(
            state.header_modal_visible(),
            "unpinning restores overlays on Changes"
        );
        assert_eq!(state.modals.header_modals, opened);
        assert!(state.prompt_accepts_input());
        state.open_system_prompt_modal("blocking dialog".into());
        handle_key(pin, &mut state);
        assert!(!state.modals.header_modals_pinned);
    }
    let mut side = MissionControlState {
        transcript_only_layout: true,
        ..Default::default()
    };
    handle_key(pin, &mut side);
    assert!(!side.modals.header_modals_pinned);
}

#[test]
fn pin_toggle_keeps_help_focus_and_activity_state() {
    let pin = modified_key(KeyCode::Char('a'), KeyModifiers::ALT);
    for (focus_pane, show_help) in [
        (TuiFocusPane::Transcript, false),
        (TuiFocusPane::Prompt, false),
        (TuiFocusPane::Transcript, true),
        (TuiFocusPane::Prompt, true),
    ] {
        let mut state = state_with_activity();
        state.focus_pane = focus_pane;
        state.show_help = show_help;
        state.set_prompt_text("draft", 3);
        state.selected = 1;
        state.expanded.insert(ActivityId::new("running"));
        state.set_scroll_offset(&state.scroll_views.transcript, 4);
        state.set_scroll_offset(&state.scroll_views.activity_tree, 5);
        state.set_scroll_offset(&state.scroll_views.detail, 6);
        let snapshot = |state: &MissionControlState| {
            (
                state.focus_pane,
                state.prompt_plain_text(),
                state.prompt_cursor(),
                state.selected,
                state.expanded.clone(),
                state.transcript_scroll_offset(),
                state.activity_scroll_offset(),
                state.detail_offset(),
            )
        };
        let before = snapshot(&state);
        for pinned in [true, false] {
            assert_eq!(handle_key(pin, &mut state), InputAction::None);
            assert_eq!(state.modals.header_modals_pinned, pinned);
            assert_eq!(state.show_help, show_help);
            assert_eq!(snapshot(&state), before);
        }
    }
}

#[test]
fn shift_tab_switches_views_and_preserves_header_modals_and_drafts() {
    for event in [
        key(KeyCode::BackTab),
        modified_key(KeyCode::BackTab, KeyModifiers::SHIFT),
        modified_key(KeyCode::Tab, KeyModifiers::SHIFT),
    ] {
        for modal_key in [None, Some('1'), Some('2'), Some('3')] {
            let mut state = state_with_activity();
            state.set_prompt_text("draft", 3);
            state.set_scroll_offset(&state.scroll_views.transcript, 4);
            state.summary.scroll = 2;
            state.session_files.scroll = 3;
            if let Some(number) = modal_key {
                handle_key(
                    modified_key(KeyCode::Char(number), KeyModifiers::ALT),
                    &mut state,
                );
            }
            let modal = state.top_modal();
            for focus in [TuiFocusPane::Transcript, TuiFocusPane::Prompt] {
                if focus == TuiFocusPane::Prompt {
                    state.focus_prompt();
                } else {
                    state.focus_transcript();
                }
                let modal_focused = state.modals.focused_header_modal;
                for expected in [RightColumnTab::Diff, RightColumnTab::Activity] {
                    handle_key(event, &mut state);
                    assert_eq!(state.right_column_tab, expected);
                    assert_eq!(state.top_modal(), modal);
                    if modal.is_some() {
                        assert_eq!(state.focus_pane, focus);
                        assert_eq!(state.modals.focused_header_modal, modal_focused);
                        assert_eq!(state.prompt_accepts_input(), focus == TuiFocusPane::Prompt);
                    }
                    assert_eq!(state.prompt_plain_text(), "draft");
                    assert_eq!(state.prompt_cursor(), 3);
                    assert_eq!(state.transcript_scroll_offset(), 4);
                    assert_eq!(state.summary.scroll, 2);
                    assert_eq!(state.session_files.scroll, 3);
                }
            }
            state.open_system_prompt_modal("blocking dialog".into());
            handle_key(event, &mut state);
            assert!(state.system_prompt_modal_visible());
            assert_eq!(state.right_column_tab, RightColumnTab::Activity);
        }
    }
}

#[test]
fn header_modals_preserve_tab_layout_focus_draft_and_scroll() {
    let area = Rect::new(3, 2, 120, 40);
    for tab in [RightColumnTab::Activity, RightColumnTab::Diff] {
        for focus in [TuiFocusPane::Prompt, TuiFocusPane::Transcript] {
            for (number, modal) in [
                ('2', ModalKind::ActivityTree),
                ('3', ModalKind::SessionFiles),
                ('4', ModalKind::Summary),
            ] {
                let mut state = state_with_activity();
                state.select_right_column_tab(tab);
                state.focus_pane = focus;
                state.set_prompt_text("draft", 3);
                state.set_scroll_offset(&state.scroll_views.transcript, 4);
                let before = crate::tui::render::layout_for(area, &state);
                for close in [
                    modified_key(KeyCode::Char(number), KeyModifiers::ALT),
                    key(KeyCode::Esc),
                ] {
                    handle_key(
                        modified_key(KeyCode::Char(number), KeyModifiers::ALT),
                        &mut state,
                    );
                    assert_eq!(state.top_modal(), Some(modal));
                    let open = crate::tui::render::layout_for(area, &state);
                    assert_eq!(open.transcript, before.transcript);
                    assert_eq!(open.prompt, before.prompt);
                    assert_eq!(open.right_column_rail, before.right_column_rail);
                    assert!(!input_accepts_paste(&state));
                    handle_key(close, &mut state);
                    assert_eq!(state.top_modal(), None);
                    assert_eq!(crate::tui::render::layout_for(area, &state), before);
                    assert_eq!(state.right_column_tab, tab);
                    assert_eq!(state.focus_pane, focus);
                    assert_eq!(state.prompt_plain_text(), "draft");
                    assert_eq!(state.prompt_cursor(), 3);
                    assert_eq!(state.transcript_scroll_offset(), 4);
                    assert_eq!(state.summary.requested_enabled, None);
                }
            }
        }
    }
}

#[test]
fn header_modals_allow_prompt_typing_editing_paste_and_submission() {
    for tab in [RightColumnTab::Activity, RightColumnTab::Diff] {
        for number in ['1', '2', '3'] {
            for first in ['a', '7', '界', 'f'] {
                let mut state = state_with_activity();
                state.select_right_column_tab(tab);
                state.focus_transcript();
                handle_key(
                    modified_key(KeyCode::Char(number), KeyModifiers::ALT),
                    &mut state,
                );
                let modal = state.top_modal();
                handle_key(key(KeyCode::Char(first)), &mut state);
                assert!(state.prompt_accepts_input());
                handle_key(key(KeyCode::Char('!')), &mut state);
                handle_key(key(KeyCode::Left), &mut state);
                handle_key(key(KeyCode::Delete), &mut state);
                assert!(input_accepts_paste(&state));
                handle_paste_with_viewport(" pasted", &mut state, None, &[]);
                assert_eq!(state.prompt_plain_text(), format!("{first} pasted"));
                assert_eq!(state.top_modal(), modal);
                handle_key(key(KeyCode::Tab), &mut state);
                assert!(!state.prompt_accepts_input());
                handle_key(key(KeyCode::Tab), &mut state);
                assert!(state.prompt_accepts_input());
                assert!(
                    matches!(handle_key(key(KeyCode::Enter), &mut state), InputAction::Submit(text) if text == format!("{first} pasted"))
                );
                assert_eq!(state.top_modal(), modal);
                assert_eq!(state.summary.requested_enabled, None);
                assert_eq!(state.right_column_tab, tab);
            }
        }
    }
}

#[test]
fn header_modals_stack_in_opening_order_and_keep_independent_focus() {
    for order in [
        [0, 1, 2, 3],
        [0, 3, 2, 1],
        [1, 0, 3, 2],
        [2, 3, 0, 1],
        [3, 2, 1, 0],
        [3, 0, 2, 1],
    ] {
        let modals = [
            ModalKind::Workspaces,
            ModalKind::ActivityTree,
            ModalKind::SessionFiles,
            ModalKind::Summary,
        ];
        let mut state = state_with_activity();
        state.set_prompt_text("draft", 5);
        let toggle = |index: usize| {
            modified_key(
                KeyCode::Char(['1', '2', '3', '4'][index]),
                KeyModifiers::ALT,
            )
        };
        let mut expected = Vec::new();
        for index in order {
            handle_key(toggle(index), &mut state);
            expected.push(modals[index]);
            assert_eq!(state.top_modal(), Some(modals[index]));
            assert_eq!(state.modals.header_modals, expected);
        }
        // Closing a middle panel preserves the others; reopening appends it.
        handle_key(toggle(order[1]), &mut state);
        expected.remove(1);
        assert_eq!(state.modals.header_modals, expected);
        handle_key(toggle(order[1]), &mut state);
        expected.push(modals[order[1]]);
        assert_eq!(state.modals.header_modals, expected);
        handle_key(
            modified_key(KeyCode::Char('t'), KeyModifiers::CONTROL),
            &mut state,
        );
        assert!(state.is_activity_tree_focused());
        assert_eq!(state.modals.header_modals, expected);
        state.focus_prompt();
        for _ in 0..2 {
            handle_key(key(KeyCode::Tab), &mut state);
            assert!(state.is_transcript_focused());
            assert_eq!(state.modals.focused_header_modal, None);
            handle_key(key(KeyCode::Tab), &mut state);
            assert!(state.prompt_accepts_input());
        }
        for tab in [RightColumnTab::Diff, RightColumnTab::Activity] {
            handle_key(key(KeyCode::BackTab), &mut state);
            assert_eq!(state.right_column_tab, tab);
            assert!(state.prompt_accepts_input());
            assert_eq!(state.modals.header_modals, expected);
        }
        assert_eq!(state.prompt_plain_text(), "draft");
        state.open_system_prompt_modal("blocking dialog".into());
        for index in order {
            handle_key(toggle(index), &mut state);
            assert!(state.system_prompt_modal_visible());
            assert_eq!(state.modals.header_modals, expected);
        }
        state.close_system_prompt_modal();
        while !expected.is_empty() {
            handle_key(key(KeyCode::Esc), &mut state);
            expected.pop();
            assert_eq!(state.modals.header_modals, expected);
            assert!(state.prompt_accepts_input());
        }
    }
}

#[test]
fn removed_panel_sizing_shortcuts_do_not_change_layout_or_draft() {
    let mut state = state_with_activity();
    state.set_prompt_text("draft", 3);
    let area = Rect::new(0, 0, 120, 40);
    let before = crate::tui::render::layout_for(area, &state);
    for event in [
        modified_key(KeyCode::Left, KeyModifiers::ALT),
        modified_key(KeyCode::Right, KeyModifiers::ALT),
        modified_key(KeyCode::Left, KeyModifiers::CONTROL | KeyModifiers::SHIFT),
        modified_key(KeyCode::Right, KeyModifiers::CONTROL | KeyModifiers::SHIFT),
    ] {
        handle_key(event, &mut state);
        assert_eq!(crate::tui::render::layout_for(area, &state), before);
        assert_eq!(state.prompt_plain_text(), "draft");
    }
}

#[test]
fn ctrl_t_opens_activity_tree_and_escape_restores_primary_focus() {
    for (mut state, focus_pane, presses) in [
        (MissionControlState::default(), TuiFocusPane::Prompt, 1),
        (state_with_activity(), TuiFocusPane::Prompt, 2),
        (state_with_activity(), TuiFocusPane::Transcript, 2),
    ] {
        state.focus_pane = focus_pane;
        for _ in 0..presses {
            assert_eq!(
                handle_key(
                    modified_key(KeyCode::Char('t'), KeyModifiers::CONTROL),
                    &mut state,
                ),
                InputAction::None
            );
            assert!(state.is_activity_tree_focused());
        }
        assert_eq!(handle_key(key(KeyCode::Esc), &mut state), InputAction::None);
        assert_eq!(state.focus_pane, focus_pane);
        assert_eq!(state.top_modal(), None);
    }
}

#[test]
fn tab_cycles_only_prompt_and_transcript() {
    let mut state = state_with_activity();
    handle_key(key(KeyCode::Tab), &mut state);
    assert!(state.is_transcript_focused());
    handle_key(key(KeyCode::Tab), &mut state);
    assert!(state.is_prompt_focused());
    assert_eq!(state.top_modal(), None);
}

#[test]
fn summary_controls_scroll_without_changing_activity_selection() {
    let mut state = state_with_activity();
    state.focus_activity_tree();
    state.selected = 1;
    state
        .expanded
        .insert(crate::output::ActivityId::new("running"));
    state.set_scroll_offset(&state.scroll_views.activity_tree, 1);
    state.set_scroll_offset(&state.scroll_views.detail, 2);
    state.focus_summary();
    state.summary.entries = vec!["summary line\n".repeat(100)];
    assert_eq!(
        handle_key(key(KeyCode::Enter), &mut state),
        InputAction::None
    );
    assert_eq!(state.summary.requested_enabled, Some(true));
    assert_eq!(
        handle_key(key(KeyCode::Down), &mut state),
        InputAction::None
    );
    assert_eq!(state.summary.scroll, 1);
    let before = (
        state.selected,
        state.expanded.clone(),
        state.activity_scroll_offset(),
        state.detail_offset(),
    );

    for code in [
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::PageUp,
        KeyCode::PageDown,
    ] {
        assert_eq!(handle_key(key(code), &mut state), InputAction::None);
    }

    assert_eq!(
        (
            state.selected,
            state.expanded.clone(),
            state.activity_scroll_offset(),
            state.detail_offset(),
        ),
        before
    );
}

#[test]
fn summary_files_keyboard_scroll_is_independent() {
    let mut state = state_with_activity();
    state.focus_summary();
    state.summary.entries = vec!["summary\n".repeat(100)];
    for index in 0..100 {
        state.session_files.record(
            "read",
            true,
            &serde_json::json!({"path":format!("src/{index:03}.rs")}),
            &[],
        );
    }
    handle_key(key(KeyCode::Down), &mut state);
    assert_eq!(state.summary.scroll, 1);
    handle_key(
        modified_key(KeyCode::Char('3'), KeyModifiers::ALT),
        &mut state,
    );
    assert_eq!(state.top_modal(), Some(ModalKind::SessionFiles));
    handle_key(key(KeyCode::Down), &mut state);
    assert_eq!(state.session_files.scroll, 1);
    assert_eq!(state.summary.scroll, 1);
    handle_key(key(KeyCode::PageDown), &mut state);
    assert!(state.session_files.scroll > 1);
    state.focus_summary();
    assert!(state.is_summary_focused());
    handle_key(key(KeyCode::Up), &mut state);
    assert_eq!(state.summary.scroll, 0);
    assert!(state.session_files.scroll > 1);
}

#[test]
fn session_files_enter_does_not_start_summary_generation() {
    let mut state = state_with_activity();
    state.toggle_session_files_modal();
    handle_key(key(KeyCode::Enter), &mut state);
    assert_eq!(state.summary.requested_enabled, None);
    assert!(
        state
            .modals
            .header_modals
            .contains(&ModalKind::SessionFiles)
    );
}

#[test]
fn activity_details_enter_scroll_escape_and_input_isolation() {
    let mut state = state_with_activity();
    state.apply_activity_event(ActivityEvent::Delta {
        id: ActivityId::new("running"),
        preview: "detail line\n".repeat(100),
    });
    state.focus_activity_tree();
    state.set_prompt_text("unchanged", 9);
    let area = Rect::new(0, 0, 100, 40);
    handle_key(key(KeyCode::Enter), &mut state);
    assert_eq!(
        state.top_modal(),
        Some(crate::tui::state::ModalKind::ActivityDetail)
    );
    let selected = state.selected_activity_id();
    let viewports = crate::tui::viewports::key_viewports(area, &state);
    handle_key_with_all_viewports(key(KeyCode::PageDown), &mut state, viewports, &[]);
    assert_eq!(
        state.detail_offset(),
        usize::from(viewports.detail.unwrap().visible_rows)
    );
    for event in [
        key(KeyCode::Tab),
        key(KeyCode::Char('x')),
        modified_key(KeyCode::Char('2'), KeyModifiers::ALT),
    ] {
        handle_key(event, &mut state);
    }
    assert_eq!(state.prompt_plain_text(), "unchanged");
    assert_eq!(state.selected_activity_id(), selected);
    assert_eq!(
        state.right_column_tab,
        crate::tui::state::RightColumnTab::Activity
    );
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("new activity"),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("new activity"),
    });
    assert!(
        state
            .selected_activity_summary_lines()
            .iter()
            .any(|line| line.plain_text().contains("id: running"))
    );
    assert!(!input_accepts_paste(&state));
    handle_key(key(KeyCode::Esc), &mut state);
    assert_eq!(state.top_modal(), Some(ModalKind::ActivityTree));
    assert!(state.is_activity_tree_focused());
    handle_key(key(KeyCode::Enter), &mut state);
    assert_eq!(state.detail_offset(), 0);
}
