use super::super::*;
use super::support::*;
use std::collections::HashSet;

#[test]
fn keybindings_have_no_duplicate_keys_in_same_context() {
    let mut seen = HashSet::new();
    for binding in default_keybindings() {
        assert!(
            seen.insert((binding.context, binding.key)),
            "duplicate keybinding in {:?}: {}",
            binding.context,
            binding.label
        );
    }
}

#[test]
fn alt_up_down_keybindings_are_context_specific() {
    assert_eq!(
        action_for_key(
            modified_key(KeyCode::Up, KeyModifiers::ALT),
            KeyContext::Prompt
        ),
        Some(KeyCommand::ScrollTranscriptUp)
    );
    assert_eq!(
        action_for_key(
            modified_key(KeyCode::Down, KeyModifiers::ALT),
            KeyContext::Prompt
        ),
        Some(KeyCommand::ScrollTranscriptDown)
    );
    assert_eq!(
        action_for_key(
            modified_key(KeyCode::Up, KeyModifiers::ALT),
            KeyContext::ActivityDetail
        ),
        Some(KeyCommand::ScrollDetailUp)
    );
    assert_eq!(
        action_for_key(
            modified_key(KeyCode::Down, KeyModifiers::ALT),
            KeyContext::ActivityDetail
        ),
        Some(KeyCommand::ScrollDetailDown)
    );
}

#[test]
fn ctrl_shift_left_right_keybindings_are_global_layout_shortcuts() {
    assert_eq!(
        action_for_key(
            modified_key(KeyCode::Right, KeyModifiers::CONTROL | KeyModifiers::SHIFT),
            KeyContext::Prompt
        ),
        Some(KeyCommand::FocusActivityLayout)
    );
    assert_eq!(
        action_for_key(
            modified_key(KeyCode::Left, KeyModifiers::CONTROL | KeyModifiers::SHIFT),
            KeyContext::Prompt
        ),
        Some(KeyCommand::FocusTranscriptLayout)
    );
    assert_eq!(
        action_for_key(
            modified_key(KeyCode::Right, KeyModifiers::CONTROL | KeyModifiers::SHIFT),
            KeyContext::ActivityTree
        ),
        Some(KeyCommand::FocusActivityLayout)
    );
    assert_eq!(
        action_for_key(
            modified_key(KeyCode::Left, KeyModifiers::CONTROL | KeyModifiers::SHIFT),
            KeyContext::ActivityTree
        ),
        Some(KeyCommand::FocusTranscriptLayout)
    );
}

#[test]
fn alt_left_right_keybindings_remain_global_layout_aliases() {
    assert_eq!(
        action_for_key(
            modified_key(KeyCode::Right, KeyModifiers::ALT),
            KeyContext::Prompt
        ),
        Some(KeyCommand::FocusActivityLayout)
    );
    assert_eq!(
        action_for_key(
            modified_key(KeyCode::Left, KeyModifiers::ALT),
            KeyContext::Prompt
        ),
        Some(KeyCommand::FocusTranscriptLayout)
    );
    assert_eq!(
        action_for_key(
            modified_key(KeyCode::Right, KeyModifiers::ALT),
            KeyContext::ActivityTree
        ),
        Some(KeyCommand::FocusActivityLayout)
    );
    assert_eq!(
        action_for_key(
            modified_key(KeyCode::Left, KeyModifiers::ALT),
            KeyContext::ActivityTree
        ),
        Some(KeyCommand::FocusTranscriptLayout)
    );
}

#[test]
fn ctrl_shift_left_right_switch_layout_without_changing_prompt_or_scroll_state() {
    let candidates = autocomplete_candidates();
    let mut state = state_with_activity();
    state.focus_prompt();
    state.set_prompt_text("/q", 2);
    state.set_scroll_offset(&state.scroll_views.transcript, 4);
    state.set_scroll_offset(&state.scroll_views.activity_tree, 5);
    state.set_scroll_offset(&state.scroll_views.detail, 6);
    state.recompute_autocomplete(&candidates);
    let autocomplete_before = state.autocomplete.clone();

    assert_eq!(
        handle_key(
            modified_key(KeyCode::Right, KeyModifiers::CONTROL | KeyModifiers::SHIFT),
            &mut state
        ),
        InputAction::None
    );
    assert_eq!(
        state.layout_mode,
        crate::tui::state::TuiLayoutMode::ActivityFocused
    );
    assert_eq!(
        handle_key(
            modified_key(KeyCode::Left, KeyModifiers::CONTROL | KeyModifiers::SHIFT),
            &mut state
        ),
        InputAction::None
    );
    assert_eq!(
        state.layout_mode,
        crate::tui::state::TuiLayoutMode::TranscriptFocused
    );
    assert_eq!(state.prompt_plain_text(), "/q");
    assert_eq!(state.prompt_cursor(), 2);
    assert_eq!(state.transcript_scroll_offset(), 4);
    assert_eq!(state.activity_scroll_offset(), 5);
    assert_eq!(state.detail_offset(), 6);
    assert_eq!(state.selected, 0);
    assert!(state.is_prompt_focused());
    assert_eq!(state.autocomplete, autocomplete_before);
}

#[test]
fn removed_alt_shortcuts_are_ignored_without_mutating_normal_state() {
    for focus_pane in [
        crate::tui::state::TuiFocusPane::Prompt,
        crate::tui::state::TuiFocusPane::Transcript,
        crate::tui::state::TuiFocusPane::ActivityTree,
        crate::tui::state::TuiFocusPane::ActivityDetail,
        crate::tui::state::TuiFocusPane::Summary,
    ] {
        let mut state = state_with_activity();
        state.set_prompt_text("draft", 3);
        state.selected = 1;
        state
            .expanded
            .insert(crate::output::ActivityId::new("running"));
        state.set_scroll_offset(&state.scroll_views.transcript, 4);
        state.set_scroll_offset(&state.scroll_views.activity_tree, 5);
        state.set_scroll_offset(&state.scroll_views.detail, 6);
        state.refresh_thinking_levels(
            crate::thinking::ThinkingLevel::Medium,
            crate::thinking::ThinkingLevel::EFFORT_GENERIC.to_vec(),
        );
        state.layout_mode = crate::tui::state::TuiLayoutMode::ActivityFocused;
        state.status = "ready".to_string();

        match focus_pane {
            crate::tui::state::TuiFocusPane::Prompt => state.focus_prompt(),
            crate::tui::state::TuiFocusPane::Transcript => state.focus_transcript(),
            crate::tui::state::TuiFocusPane::ActivityTree => state.focus_activity_tree(),
            crate::tui::state::TuiFocusPane::ActivityDetail => state.focus_activity_detail(),
            crate::tui::state::TuiFocusPane::Summary => state.focus_summary(),
        }

        let snapshot = |state: &MissionControlState| {
            (
                (
                    state.prompt_plain_text(),
                    state.prompt_cursor(),
                    state.prompt_content_revision(),
                    state.prompt_cursor_visible(),
                    state.focus_pane,
                    state.layout_mode,
                    state.activity_column_visible(),
                    state.right_column_tab,
                    state.selected,
                    state.expanded.clone(),
                    state.transcript_scroll_offset(),
                    state.activity_scroll_offset(),
                ),
                (
                    state.detail_offset(),
                    state.thinking_levels.clone(),
                    state.thinking_level,
                    state.effective_thinking_level,
                    state.status.clone(),
                ),
            )
        };
        let before = snapshot(&state);

        for (label, key) in [
            ("Alt-1", modified_key(KeyCode::Char('1'), KeyModifiers::ALT)),
            ("Alt-2", modified_key(KeyCode::Char('2'), KeyModifiers::ALT)),
            ("Alt-T", modified_key(KeyCode::Char('t'), KeyModifiers::ALT)),
        ] {
            assert_eq!(handle_key(key, &mut state), InputAction::None, "{label}");
            assert_eq!(snapshot(&state), before, "{label} changed state");
        }
    }
}

#[test]
fn plain_thinking_text_and_shift_tab_remain_available_after_alt_t_removal() {
    let mut state = MissionControlState {
        focus_pane: crate::tui::state::TuiFocusPane::Prompt,
        prompt_editor: crate::tui::state::PromptEditor::new("draft", 5),
        ..Default::default()
    };
    state.refresh_thinking_levels(
        crate::thinking::ThinkingLevel::Medium,
        crate::thinking::ThinkingLevel::EFFORT_GENERIC.to_vec(),
    );
    state.set_primary_agents(vec![crate::tui::state::PrimaryAgentEntry {
        id: "tars".to_string(),
        name: "TARS".to_string(),
        description: "tactical unit".to_string(),
        prompt: "stay alive".to_string(),
    }]);

    assert_eq!(
        handle_key(key(KeyCode::Char('t')), &mut state),
        InputAction::None
    );
    assert_eq!(state.prompt_plain_text(), "draftt");
    assert_eq!(state.thinking_level, crate::thinking::ThinkingLevel::Medium);
    assert_eq!(
        handle_key(
            modified_key(KeyCode::BackTab, KeyModifiers::SHIFT),
            &mut state
        ),
        InputAction::PrimaryAgentSelectionChanged(Some("tars".to_string()))
    );
}

#[test]
fn help_text_is_generated_from_keymap_and_mentions_auth_commands() {
    let help = help_text();
    for binding in default_keybindings() {
        assert!(help.contains(binding.label), "missing {}", binding.label);
        assert!(
            help.contains(binding.description),
            "missing {}",
            binding.description
        );
    }
    assert!(help.contains("type normally"));
    assert!(help.contains("arrows move the cursor"));
    assert!(help.contains("[Alt-Up]/[Alt-Down] scroll transcript while Prompt is focused"));
    assert!(help.contains("mouse wheel over Transcript also scrolls transcript"));
    assert!(!help.contains("with Transcript focused"));
    assert!(help.contains("[Ctrl-Shift-Right] uses activity-focused columns"));
    assert!(help.contains("[Alt-Right]/[Alt-Left] remain secondary aliases"));
    assert!(help.contains(
        "Long prompt: use cursor keys to navigate; the prompt does not scroll with the mouse wheel."
    ));
    assert!(!help.contains("Alt-Up/Alt-Down or mouse wheel over Prompt"));
    assert!(!help.contains("scroll prompt up"));
    assert!(!help.contains("scroll prompt down"));
    assert!(help.contains("mouse wheel over Help scrolls this text"));
    assert!(help.contains("Mouse: wheel follows the hovered scrollable pane; the Prompt editor is not mouse-scrollable"));
    assert!(help.contains("System prompt modal: [Esc]/[q] close; [Up]/[Down]/[Alt-Up]/[Alt-Down]/[PageUp]/[PageDown]/[Home]/[End] and mouse wheel scroll."));
    assert!(help.contains("@ anywhere tags cwd files with fuzzy matching"));
    assert!(help.contains("$ anywhere tags enabled skills with fuzzy matching"));
    assert!(help.contains("/login openai-codex authenticates"));
    assert!(help.contains("/logout openai-codex removes local auth"));
    assert!(help.contains("/new starts a fresh session"));
    assert!(help.contains("/quit exits"));
    assert!(help.contains("[Ctrl-T] focuses activity tree"));
    assert!(help.contains("[Tab] switches the visible right-column tab"));
    assert!(!help.contains("[Alt-1]"));
    assert!(!help.contains("[Alt-2]"));
    assert!(!help.contains("[Alt-T]"));
    assert!(!help.contains("Ctrl-Shift-T"));
    assert!(!help.contains("future work in TUI mode"));
}
