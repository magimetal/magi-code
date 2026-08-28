use super::super::*;
use super::support::*;

#[test]
fn alt_a_toggles_activity_column_without_editing_or_losing_state() {
    let mut state = state_with_activity();
    state.focus_activity_detail();
    state.focus_activity_layout();
    state.set_prompt_text("draft", 3);
    state.selected = 1;
    state.expanded.insert(ActivityId::new("running"));
    state.set_scroll_offset(&state.scroll_views.transcript, 4);
    state.set_scroll_offset(&state.scroll_views.activity_tree, 5);
    state.set_scroll_offset(&state.scroll_views.detail, 6);
    let before = (
        state.layout_mode,
        state.prompt_plain_text(),
        state.prompt_cursor(),
        state.selected,
        state.expanded.clone(),
        state.transcript_scroll_offset(),
        state.activity_scroll_offset(),
        state.detail_offset(),
    );

    assert_eq!(
        handle_key(
            modified_key(KeyCode::Char('a'), KeyModifiers::ALT),
            &mut state,
        ),
        InputAction::None
    );
    assert!(!state.activity_column_visible());
    assert!(state.is_transcript_focused());
    assert!(!state.prompt_cursor_visible());
    assert_eq!(
        (
            state.layout_mode,
            state.prompt_plain_text(),
            state.prompt_cursor(),
            state.selected,
            state.expanded.clone(),
            state.transcript_scroll_offset(),
            state.activity_scroll_offset(),
            state.detail_offset(),
        ),
        before
    );

    assert_eq!(
        handle_key(
            modified_key(KeyCode::Char('a'), KeyModifiers::ALT),
            &mut state,
        ),
        InputAction::None
    );
    assert!(state.activity_column_visible());
    assert!(state.is_transcript_focused());
    assert_eq!(state.prompt_plain_text(), "draft");

    state.focus_prompt();
    state.toggle_activity_column();
    assert!(!state.activity_column_visible());
    assert!(state.is_prompt_focused());
    handle_key(
        modified_key(KeyCode::Char('a'), KeyModifiers::ALT),
        &mut state,
    );
    assert!(state.activity_column_visible());
    assert!(state.is_prompt_focused());
    assert_eq!(state.prompt_plain_text(), "draft");
}

#[test]
fn activity_focus_shortcuts_reveal_hidden_column() {
    let mut state = state_with_activity();
    state.toggle_activity_column();
    assert!(!state.activity_column_visible());

    handle_key(
        modified_key(KeyCode::Char('1'), KeyModifiers::ALT),
        &mut state,
    );
    assert!(state.activity_column_visible());
    assert!(state.is_activity_tree_focused());

    handle_key(
        modified_key(KeyCode::Char('a'), KeyModifiers::ALT),
        &mut state,
    );
    handle_key(
        modified_key(KeyCode::Char('2'), KeyModifiers::ALT),
        &mut state,
    );
    assert!(state.activity_column_visible());
    assert!(state.is_activity_detail_focused());

    handle_key(
        modified_key(KeyCode::Char('a'), KeyModifiers::ALT),
        &mut state,
    );
    handle_key(
        modified_key(KeyCode::Char('t'), KeyModifiers::CONTROL),
        &mut state,
    );
    assert!(state.activity_column_visible());
    assert!(state.is_activity_tree_focused());
}

#[test]
fn activity_layout_shortcuts_reveal_hidden_column_without_changing_focus() {
    for key in [
        modified_key(KeyCode::Right, KeyModifiers::CONTROL | KeyModifiers::SHIFT),
        modified_key(KeyCode::Right, KeyModifiers::ALT),
    ] {
        let mut state = state_with_activity();
        state.focus_transcript();
        state.toggle_activity_column();
        let focus_before = state.focus_pane;
        assert!(!state.activity_column_visible());

        assert_eq!(handle_key(key, &mut state), InputAction::None);
        assert!(state.activity_column_visible());
        assert_eq!(
            state.layout_mode,
            crate::tui::state::TuiLayoutMode::ActivityFocused
        );
        assert_eq!(state.focus_pane, focus_before);
        assert!(state.is_transcript_focused());
    }
}

#[test]
fn alt_number_focuses_panes_without_side_effects() {
    let mut state = state_with_activity();
    state.focus_prompt();
    state.set_prompt_text("draft", 3);
    state.set_scroll_offset(&state.scroll_views.transcript, 4);
    state.set_scroll_offset(&state.scroll_views.activity_tree, 5);
    state.set_scroll_offset(&state.scroll_views.detail, 6);
    let selected = state.selected;

    assert_eq!(
        handle_key(
            modified_key(KeyCode::Char('1'), KeyModifiers::ALT),
            &mut state
        ),
        InputAction::None
    );
    assert!(state.is_activity_tree_focused());
    assert_eq!(state.prompt_plain_text(), "draft");
    assert_eq!(state.prompt_cursor(), 3);
    assert_eq!(state.selected, selected);
    assert_eq!(state.transcript_scroll_offset(), 4);
    assert_eq!(state.detail_offset(), 6);

    assert_eq!(
        handle_key(
            modified_key(KeyCode::Char('2'), KeyModifiers::ALT),
            &mut state
        ),
        InputAction::None
    );
    assert!(state.is_activity_detail_focused());
    assert_eq!(state.selected, selected);
    assert_eq!(state.activity_scroll_offset(), 5);

    assert_eq!(
        handle_key(
            modified_key(KeyCode::Char('3'), KeyModifiers::ALT),
            &mut state
        ),
        InputAction::None
    );
    assert!(state.is_activity_detail_focused());
    assert_eq!(state.prompt_plain_text(), "draft");
}

#[test]
fn focus_bindings_do_not_require_printable_hotkeys() {
    let mut state = MissionControlState {
        focus_pane: crate::tui::state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    assert!(matches!(
        handle_key(
            modified_key(KeyCode::Char('t'), KeyModifiers::CONTROL),
            &mut state
        ),
        InputAction::None
    ));
    assert!(state.is_activity_tree_focused());
    assert!(matches!(
        handle_key(key(KeyCode::Esc), &mut state),
        InputAction::None
    ));
    assert!(state.is_prompt_focused());
}

#[test]
fn shift_tab_still_cycles_primary_agent_not_right_tab() {
    let mut state = MissionControlState::default();
    state.set_primary_agents(vec![crate::tui::state::PrimaryAgentEntry {
        id: "tars".to_string(),
        name: "TARS".to_string(),
        description: "tactical unit".to_string(),
        prompt: "stay alive".to_string(),
    }]);
    assert_eq!(
        handle_key(
            modified_key(KeyCode::BackTab, KeyModifiers::SHIFT),
            &mut state
        ),
        InputAction::PrimaryAgentSelectionChanged(Some("tars".to_string()))
    );
}
