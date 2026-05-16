use super::state::{AutocompleteCandidate, MissionControlState};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum TuiAction {
    SubmitPrompt,
    InsertPromptNewline,
    Exit,
    ClearInputOrExit,
    FocusPrompt,
    FocusActivity,
    ToggleFocus,
    ToggleHelp,
    MoveSelectionUp,
    MoveSelectionDown,
    CollapseSelected,
    ExpandSelected,
    ExpandAll,
    CollapseAll,
    SelectFailed,
    SelectRunning,
    ScrollDetailUp,
    ScrollDetailDown,
    MovePromptCursorLeft,
    MovePromptCursorRight,
    MovePromptCursorUp,
    MovePromptCursorDown,
    ScrollPromptUp,
    ScrollPromptDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum KeyContext {
    Global,
    Prompt,
    Activity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct KeyPattern {
    code: KeyCode,
    modifiers: KeyModifiers,
}

impl KeyPattern {
    const fn new(code: KeyCode, modifiers: KeyModifiers) -> Self {
        Self { code, modifiers }
    }

    fn matches(self, key: KeyEvent) -> bool {
        key.code == self.code && key.modifiers == self.modifiers
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct KeyBinding {
    pub(crate) action: TuiAction,
    pub(crate) context: KeyContext,
    pub(crate) key: KeyPattern,
    pub(crate) label: &'static str,
    pub(crate) description: &'static str,
}

const DEFAULT_KEYBINDINGS: &[KeyBinding] = &[
    KeyBinding {
        action: TuiAction::ToggleHelp,
        context: KeyContext::Global,
        key: KeyPattern::new(KeyCode::F(1), KeyModifiers::NONE),
        label: "F1",
        description: "toggle help",
    },
    KeyBinding {
        action: TuiAction::Exit,
        context: KeyContext::Global,
        key: KeyPattern::new(KeyCode::Char('d'), KeyModifiers::CONTROL),
        label: "Ctrl-D",
        description: "exit",
    },
    KeyBinding {
        action: TuiAction::ClearInputOrExit,
        context: KeyContext::Global,
        key: KeyPattern::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
        label: "Ctrl-C",
        description: "clear prompt, or exit when empty",
    },
    KeyBinding {
        action: TuiAction::FocusActivity,
        context: KeyContext::Global,
        key: KeyPattern::new(KeyCode::Char('t'), KeyModifiers::CONTROL),
        label: "Ctrl-T",
        description: "focus activity tree",
    },
    KeyBinding {
        action: TuiAction::FocusPrompt,
        context: KeyContext::Global,
        key: KeyPattern::new(KeyCode::Esc, KeyModifiers::NONE),
        label: "Esc",
        description: "focus prompt and close help",
    },
    KeyBinding {
        action: TuiAction::ToggleFocus,
        context: KeyContext::Global,
        key: KeyPattern::new(KeyCode::Tab, KeyModifiers::NONE),
        label: "Tab",
        description: "toggle prompt/activity focus",
    },
    KeyBinding {
        action: TuiAction::ToggleFocus,
        context: KeyContext::Global,
        key: KeyPattern::new(KeyCode::BackTab, KeyModifiers::SHIFT),
        label: "Shift-Tab",
        description: "toggle prompt/activity focus",
    },
    KeyBinding {
        action: TuiAction::SubmitPrompt,
        context: KeyContext::Prompt,
        key: KeyPattern::new(KeyCode::Enter, KeyModifiers::NONE),
        label: "Enter",
        description: "submit prompt",
    },
    KeyBinding {
        action: TuiAction::InsertPromptNewline,
        context: KeyContext::Prompt,
        key: KeyPattern::new(KeyCode::Enter, KeyModifiers::SHIFT),
        label: "Shift-Enter",
        description: "insert newline",
    },
    KeyBinding {
        action: TuiAction::MovePromptCursorLeft,
        context: KeyContext::Prompt,
        key: KeyPattern::new(KeyCode::Left, KeyModifiers::NONE),
        label: "Left",
        description: "move prompt cursor left",
    },
    KeyBinding {
        action: TuiAction::MovePromptCursorRight,
        context: KeyContext::Prompt,
        key: KeyPattern::new(KeyCode::Right, KeyModifiers::NONE),
        label: "Right",
        description: "move prompt cursor right",
    },
    KeyBinding {
        action: TuiAction::MovePromptCursorUp,
        context: KeyContext::Prompt,
        key: KeyPattern::new(KeyCode::Up, KeyModifiers::NONE),
        label: "Up",
        description: "move prompt cursor up",
    },
    KeyBinding {
        action: TuiAction::MovePromptCursorDown,
        context: KeyContext::Prompt,
        key: KeyPattern::new(KeyCode::Down, KeyModifiers::NONE),
        label: "Down",
        description: "move prompt cursor down",
    },
    KeyBinding {
        action: TuiAction::ScrollPromptUp,
        context: KeyContext::Prompt,
        key: KeyPattern::new(KeyCode::Up, KeyModifiers::ALT),
        label: "Alt-Up",
        description: "scroll prompt up",
    },
    KeyBinding {
        action: TuiAction::ScrollPromptDown,
        context: KeyContext::Prompt,
        key: KeyPattern::new(KeyCode::Down, KeyModifiers::ALT),
        label: "Alt-Down",
        description: "scroll prompt down",
    },
    KeyBinding {
        action: TuiAction::MoveSelectionDown,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::Char('j'), KeyModifiers::ALT),
        label: "Alt-J",
        description: "move selection down",
    },
    KeyBinding {
        action: TuiAction::MoveSelectionUp,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::Char('k'), KeyModifiers::ALT),
        label: "Alt-K",
        description: "move selection up",
    },
    KeyBinding {
        action: TuiAction::MoveSelectionUp,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::Up, KeyModifiers::NONE),
        label: "Up",
        description: "move selection up",
    },
    KeyBinding {
        action: TuiAction::MoveSelectionDown,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::Down, KeyModifiers::NONE),
        label: "Down",
        description: "move selection down",
    },
    KeyBinding {
        action: TuiAction::CollapseSelected,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::Left, KeyModifiers::NONE),
        label: "Left",
        description: "collapse selected activity",
    },
    KeyBinding {
        action: TuiAction::ExpandSelected,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::Right, KeyModifiers::NONE),
        label: "Right",
        description: "expand selected activity",
    },
    KeyBinding {
        action: TuiAction::CollapseSelected,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::Char('h'), KeyModifiers::ALT),
        label: "Alt-H",
        description: "collapse selected activity",
    },
    KeyBinding {
        action: TuiAction::ExpandSelected,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::Char('l'), KeyModifiers::ALT),
        label: "Alt-L",
        description: "expand selected activity",
    },
    KeyBinding {
        action: TuiAction::ExpandAll,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::Char('e'), KeyModifiers::ALT),
        label: "Alt-E",
        description: "expand all activities",
    },
    KeyBinding {
        action: TuiAction::CollapseAll,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::Char('c'), KeyModifiers::ALT),
        label: "Alt-C",
        description: "collapse all activities",
    },
    KeyBinding {
        action: TuiAction::SelectFailed,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::Char('f'), KeyModifiers::ALT),
        label: "Alt-F",
        description: "select first failed activity",
    },
    KeyBinding {
        action: TuiAction::SelectRunning,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::Char('r'), KeyModifiers::ALT),
        label: "Alt-R",
        description: "select first running activity",
    },
    KeyBinding {
        action: TuiAction::ScrollDetailUp,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::PageUp, KeyModifiers::NONE),
        label: "PageUp",
        description: "scroll detail up",
    },
    KeyBinding {
        action: TuiAction::ScrollDetailDown,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::PageDown, KeyModifiers::NONE),
        label: "PageDown",
        description: "scroll detail down",
    },
    KeyBinding {
        action: TuiAction::ScrollDetailUp,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::Up, KeyModifiers::ALT),
        label: "Alt-Up",
        description: "scroll detail up",
    },
    KeyBinding {
        action: TuiAction::ScrollDetailDown,
        context: KeyContext::Activity,
        key: KeyPattern::new(KeyCode::Down, KeyModifiers::ALT),
        label: "Alt-Down",
        description: "scroll detail down",
    },
];

#[derive(Debug, Clone, Copy)]
pub(crate) struct PromptViewport {
    pub(crate) visible_rows: u16,
    pub(crate) wrap_width: u16,
}

impl PromptViewport {
    fn safe(self) -> Self {
        Self {
            visible_rows: self.visible_rows.max(1),
            wrap_width: self.wrap_width.max(1),
        }
    }
}

const DEFAULT_PROMPT_VIEWPORT: PromptViewport = PromptViewport {
    visible_rows: 1,
    wrap_width: 80,
};

pub(crate) enum InputAction {
    None,
    Submit(String),
    Exit,
}

pub(crate) fn default_keybindings() -> &'static [KeyBinding] {
    DEFAULT_KEYBINDINGS
}

pub(crate) fn help_text() -> String {
    let mut lines = vec![
        "Keys".to_string(),
        "".to_string(),
        "Prompt typing: unmodified printable characters are inserted into the prompt.".to_string(),
        "Focus: Ctrl-T activity tree · Esc prompt · Tab toggle".to_string(),
        "Autocomplete: first-character / shows slash commands · Up/Down navigate · Tab/Enter accept · Esc dismiss".to_string(),
        "".to_string(),
    ];
    for context in [KeyContext::Global, KeyContext::Prompt, KeyContext::Activity] {
        lines.push(format!("{context:?}"));
        for binding in default_keybindings()
            .iter()
            .filter(|binding| binding.context == context)
        {
            lines.push(format!("  {:<9} {}", binding.label, binding.description));
        }
        lines.push(String::new());
    }
    lines.push("/new starts a fresh session and clears the view; /quit exits. Other slash commands are suggested but not executed in TUI mode.".to_string());
    lines.join("\n")
}

#[cfg(test)]
pub(crate) fn handle_key(key: KeyEvent, state: &mut MissionControlState) -> InputAction {
    handle_key_with_viewport(key, state, None, &[])
}

pub(crate) fn handle_key_with_viewport(
    key: KeyEvent,
    state: &mut MissionControlState,
    prompt_viewport: Option<PromptViewport>,
    autocomplete_candidates: &[AutocompleteCandidate],
) -> InputAction {
    let viewport = prompt_viewport.unwrap_or(DEFAULT_PROMPT_VIEWPORT).safe();

    if state.focus_input && state.autocomplete_visible() {
        match (key.code, key.modifiers) {
            (KeyCode::Tab | KeyCode::Enter, KeyModifiers::NONE) => {
                state.accept_autocomplete(viewport.visible_rows, viewport.wrap_width);
                return InputAction::None;
            }
            (KeyCode::Up, KeyModifiers::NONE) => {
                state.move_autocomplete_selection_up();
                return InputAction::None;
            }
            (KeyCode::Down, KeyModifiers::NONE) => {
                state.move_autocomplete_selection_down();
                return InputAction::None;
            }
            (KeyCode::Esc, KeyModifiers::NONE) => {
                state.dismiss_autocomplete_for_current_token();
                return InputAction::None;
            }
            _ => {}
        }
    }

    let active_context = if state.focus_input {
        KeyContext::Prompt
    } else {
        KeyContext::Activity
    };

    if let Some(action) = action_for_key(key, active_context) {
        let result = apply_action(action, state, viewport);
        refresh_autocomplete_after_key(state, autocomplete_candidates);
        return result;
    }

    if state.focus_input {
        match key.code {
            KeyCode::Backspace if key.modifiers == KeyModifiers::NONE => {
                state.backspace_prompt_char(viewport.visible_rows, viewport.wrap_width);
                refresh_autocomplete_after_key(state, autocomplete_candidates);
            }
            KeyCode::Delete if key.modifiers == KeyModifiers::NONE => {
                state.delete_prompt_char(viewport.visible_rows, viewport.wrap_width);
                refresh_autocomplete_after_key(state, autocomplete_candidates);
            }
            KeyCode::Char(ch)
                if key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT =>
            {
                state.insert_prompt_char(ch, viewport.visible_rows, viewport.wrap_width);
                refresh_autocomplete_after_key(state, autocomplete_candidates);
            }
            _ => {}
        }
    }

    InputAction::None
}

fn refresh_autocomplete_after_key(
    state: &mut MissionControlState,
    candidates: &[AutocompleteCandidate],
) {
    if state.focus_input {
        state.recompute_autocomplete(candidates);
    } else {
        state.hide_autocomplete();
    }
}

fn action_for_key(key: KeyEvent, active_context: KeyContext) -> Option<TuiAction> {
    DEFAULT_KEYBINDINGS
        .iter()
        .find(|binding| {
            (binding.context == KeyContext::Global || binding.context == active_context)
                && binding.key.matches(key)
        })
        .map(|binding| binding.action)
}

fn apply_action(
    action: TuiAction,
    state: &mut MissionControlState,
    prompt_viewport: PromptViewport,
) -> InputAction {
    let has_activity = !state.visible_nodes().is_empty();
    match action {
        TuiAction::SubmitPrompt => {
            let prompt = state.take_prompt_for_submit();
            if prompt.trim() == "/quit" {
                return InputAction::Exit;
            }
            return InputAction::Submit(prompt);
        }
        TuiAction::InsertPromptNewline => {
            state.insert_prompt_char(
                '\n',
                prompt_viewport.visible_rows,
                prompt_viewport.wrap_width,
            );
        }
        TuiAction::Exit => return InputAction::Exit,
        TuiAction::ClearInputOrExit => {
            if state.input.is_empty() {
                return InputAction::Exit;
            }
            state.clear_prompt_input();
        }
        TuiAction::FocusPrompt => {
            state.focus_input = true;
            state.prompt_cursor_visible = true;
            state.show_help = false;
        }
        TuiAction::FocusActivity => state.focus_input = false,
        TuiAction::ToggleFocus => {
            state.focus_input = !state.focus_input;
            if state.focus_input {
                state.prompt_cursor_visible = true;
            }
        }
        TuiAction::ToggleHelp => state.show_help = !state.show_help,
        TuiAction::MoveSelectionUp if has_activity => {
            let previous = state.selected;
            state.selected = state.selected.saturating_sub(1);
            if state.selected != previous {
                state.reset_detail_scroll();
            }
        }
        TuiAction::MoveSelectionDown if has_activity => {
            let previous = state.selected;
            let max = state.visible_nodes().len().saturating_sub(1);
            state.selected = (state.selected + 1).min(max);
            if state.selected != previous {
                state.reset_detail_scroll();
            }
        }
        TuiAction::CollapseSelected if has_activity => {
            let previous_selection = state.selected_activity_id();
            if let Some((_, id)) = state.visible_nodes().get(state.selected).cloned() {
                if state.has_activity_children(&id) {
                    state.expanded.remove(&id);
                }
            }
            state.normalize_selection_after_visible_change(previous_selection);
        }
        TuiAction::ExpandSelected if has_activity => {
            let previous_selection = state.selected_activity_id();
            if let Some((_, id)) = state.visible_nodes().get(state.selected).cloned() {
                if state.has_activity_children(&id) {
                    state.expanded.insert(id);
                }
            }
            state.normalize_selection_after_visible_change(previous_selection);
        }
        TuiAction::ExpandAll if has_activity => {
            let previous_selection = state.selected_activity_id();
            for (_, id) in state.visible_nodes() {
                state.expanded.insert(id);
            }
            state.normalize_selection_after_visible_change(previous_selection);
        }
        TuiAction::CollapseAll if has_activity => {
            let previous_selection = state.selected_activity_id();
            state.expanded.clear();
            state.normalize_selection_after_visible_change(previous_selection);
        }
        TuiAction::SelectFailed if has_activity => {
            select_status(state, crate::output::ActivityStatus::Failed)
        }
        TuiAction::SelectRunning if has_activity => {
            select_status(state, crate::output::ActivityStatus::Running)
        }
        TuiAction::ScrollDetailUp => state.scroll_detail_up(),
        TuiAction::ScrollDetailDown => state.scroll_detail_down(),
        TuiAction::MovePromptCursorLeft => {
            state.move_prompt_cursor_left(prompt_viewport.visible_rows, prompt_viewport.wrap_width)
        }
        TuiAction::MovePromptCursorRight => {
            state.move_prompt_cursor_right(prompt_viewport.visible_rows, prompt_viewport.wrap_width)
        }
        TuiAction::MovePromptCursorUp => {
            state.move_prompt_cursor_up(prompt_viewport.visible_rows, prompt_viewport.wrap_width)
        }
        TuiAction::MovePromptCursorDown => {
            state.move_prompt_cursor_down(prompt_viewport.visible_rows, prompt_viewport.wrap_width)
        }
        TuiAction::ScrollPromptUp => {
            state.scroll_prompt_up_by(
                crate::tui::state::MOUSE_WHEEL_SCROLL_ROWS,
                prompt_viewport.visible_rows,
                prompt_viewport.wrap_width,
            );
        }
        TuiAction::ScrollPromptDown => {
            state.scroll_prompt_down_by(
                crate::tui::state::MOUSE_WHEEL_SCROLL_ROWS,
                prompt_viewport.visible_rows,
                prompt_viewport.wrap_width,
            );
        }
        _ => {}
    }
    InputAction::None
}

fn select_status(state: &mut MissionControlState, status: crate::output::ActivityStatus) {
    for (index, (_, id)) in state.visible_nodes().iter().enumerate() {
        if state.nodes.get(id).map(|node| node.status) == Some(status) {
            if state.selected != index {
                state.selected = index;
                state.reset_detail_scroll();
            }
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::{
        ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivityStatus,
    };
    use std::collections::HashSet;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn modified_key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    fn state_with_activity() -> MissionControlState {
        let mut state = MissionControlState::default();
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("running"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("running"),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("failed"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Failed,
            metadata: ActivityMetadata::new("failed"),
        });
        state
    }

    fn state_with_parent_and_child() -> MissionControlState {
        let mut state = MissionControlState {
            focus_input: false,
            ..Default::default()
        };
        let parent = ActivityId::new("parent");
        state.apply_activity_event(ActivityEvent::Started {
            id: parent.clone(),
            parent_id: None,
            kind: ActivityKind::SubagentBatch,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("parent activity"),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("child"),
            parent_id: Some(parent),
            kind: ActivityKind::Tool,
            status: ActivityStatus::Success,
            metadata: ActivityMetadata::new("child activity"),
        });
        state
    }

    #[test]
    fn typed_chars_enter_prompt_by_default_and_enter_submits() {
        let mut state = MissionControlState {
            focus_input: true,
            ..Default::default()
        };
        assert!(matches!(
            handle_key(key(KeyCode::Char('h')), &mut state),
            InputAction::None
        ));
        assert_eq!(state.input, "h");
        assert!(matches!(
            handle_key(key(KeyCode::Char('f')), &mut state),
            InputAction::None
        ));
        assert_eq!(state.input, "hf");
        match handle_key(key(KeyCode::Enter), &mut state) {
            InputAction::Submit(prompt) => assert_eq!(prompt, "hf"),
            _ => panic!("expected submit"),
        }
    }

    #[test]
    fn question_mark_is_prompt_text_not_help() {
        let mut state = MissionControlState {
            focus_input: true,
            ..Default::default()
        };
        assert!(matches!(
            handle_key(key(KeyCode::Char('?')), &mut state),
            InputAction::None
        ));
        assert_eq!(state.input, "?");
        assert!(!state.show_help);
    }

    #[test]
    fn unmodified_command_letters_are_prompt_text_not_actions() {
        let mut state = state_with_activity();
        state.focus_input = true;
        for ch in ['h', 'l', 'e', 'c', 'f', 'r', '?'] {
            assert!(matches!(
                handle_key(key(KeyCode::Char(ch)), &mut state),
                InputAction::None
            ));
        }
        assert_eq!(state.input, "hlecfr?");
        assert_eq!(state.selected, 0);
        assert!(!state.show_help);
    }

    #[test]
    fn f1_toggles_help_and_quit_submit_still_exits() {
        let mut state = MissionControlState::default();
        assert!(matches!(
            handle_key(key(KeyCode::F(1)), &mut state),
            InputAction::None
        ));
        assert!(state.show_help);

        let mut state = MissionControlState {
            input: "/quit".to_string(),
            focus_input: true,
            ..Default::default()
        };
        assert!(matches!(
            handle_key(key(KeyCode::Enter), &mut state),
            InputAction::Exit
        ));
    }

    #[test]
    fn modifier_bindings_trigger_activity_actions() {
        let mut state = state_with_activity();
        state.focus_input = false;
        assert_eq!(state.selected, 0);

        assert!(matches!(
            handle_key(
                modified_key(KeyCode::Char('j'), KeyModifiers::ALT),
                &mut state
            ),
            InputAction::None
        ));
        assert_eq!(state.selected, 1);

        assert!(matches!(
            handle_key(
                modified_key(KeyCode::Char('k'), KeyModifiers::ALT),
                &mut state
            ),
            InputAction::None
        ));
        assert_eq!(state.selected, 0);

        assert!(matches!(
            handle_key(
                modified_key(KeyCode::Char('f'), KeyModifiers::ALT),
                &mut state
            ),
            InputAction::None
        ));
        assert_eq!(state.selected, 1);

        assert!(matches!(
            handle_key(
                modified_key(KeyCode::Char('r'), KeyModifiers::ALT),
                &mut state
            ),
            InputAction::None
        ));
        assert_eq!(state.selected, 0);
    }

    #[test]
    fn focus_bindings_do_not_require_printable_hotkeys() {
        let mut state = MissionControlState {
            focus_input: true,
            ..Default::default()
        };
        assert!(matches!(
            handle_key(
                modified_key(KeyCode::Char('t'), KeyModifiers::CONTROL),
                &mut state
            ),
            InputAction::None
        ));
        assert!(!state.focus_input);
        assert!(matches!(
            handle_key(key(KeyCode::Esc), &mut state),
            InputAction::None
        ));
        assert!(state.focus_input);
    }

    #[test]
    fn ctrl_c_clears_input_then_exits_when_empty() {
        let mut state = MissionControlState {
            input: "abc".to_string(),
            ..Default::default()
        };
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert!(matches!(handle_key(ctrl_c, &mut state), InputAction::None));
        assert!(state.input.is_empty());
        assert!(matches!(handle_key(ctrl_c, &mut state), InputAction::Exit));
    }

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
    fn left_and_right_collapse_and_expand_selected_activity() {
        let mut state = state_with_parent_and_child();
        assert_eq!(state.visible_nodes().len(), 2);
        assert_eq!(state.selected, 0);

        assert!(matches!(
            handle_key(key(KeyCode::Left), &mut state),
            InputAction::None
        ));
        assert_eq!(state.visible_nodes().len(), 1);
        assert_eq!(state.selected, 0);
        assert_eq!(state.selected_activity_id().unwrap().as_str(), "parent");

        assert!(matches!(
            handle_key(key(KeyCode::Right), &mut state),
            InputAction::None
        ));
        assert_eq!(state.visible_nodes().len(), 2);
        assert_eq!(state.selected, 0);
        assert_eq!(state.selected_activity_id().unwrap().as_str(), "parent");
    }

    #[test]
    fn left_right_on_leaf_are_no_ops() {
        let mut state = state_with_parent_and_child();
        state.selected = 1;
        let child = state.selected_activity_id().unwrap();
        let was_expanded = state.expanded.clone();

        assert!(matches!(
            handle_key(key(KeyCode::Left), &mut state),
            InputAction::None
        ));
        assert_eq!(state.selected, 1);
        assert_eq!(state.selected_activity_id().unwrap(), child);
        assert_eq!(state.expanded, was_expanded);

        assert!(matches!(
            handle_key(key(KeyCode::Right), &mut state),
            InputAction::None
        ));
        assert_eq!(state.selected, 1);
        assert_eq!(state.selected_activity_id().unwrap(), child);
        assert_eq!(state.expanded, was_expanded);
    }

    #[test]
    fn alt_up_down_scroll_detail_like_page_keys() {
        let mut state = state_with_activity();
        state.focus_input = false;

        assert!(matches!(
            handle_key(modified_key(KeyCode::Down, KeyModifiers::ALT), &mut state),
            InputAction::None
        ));
        assert_eq!(state.detail_scroll, 5);

        assert!(matches!(
            handle_key(modified_key(KeyCode::Up, KeyModifiers::ALT), &mut state),
            InputAction::None
        ));
        assert_eq!(state.detail_scroll, 0);
    }

    #[test]
    fn changing_activity_selection_resets_detail_scroll() {
        let mut state = state_with_activity();
        state.focus_input = false;
        state.scroll_detail_down();
        assert_eq!(state.detail_scroll, 5);

        assert!(matches!(
            handle_key(key(KeyCode::Down), &mut state),
            InputAction::None
        ));
        assert_eq!(state.selected, 1);
        assert_eq!(state.detail_scroll, 0);

        state.scroll_detail_down();
        assert!(matches!(
            handle_key(
                modified_key(KeyCode::Char('r'), KeyModifiers::ALT),
                &mut state
            ),
            InputAction::None
        ));
        assert_eq!(state.selected, 0);
        assert_eq!(state.detail_scroll, 0);
    }

    #[test]
    fn collapse_all_clamps_child_selection_and_preserves_valid_detail() {
        let mut state = MissionControlState {
            focus_input: false,
            ..Default::default()
        };
        let parent = ActivityId::new("parent");
        let child = ActivityId::new("child");
        state.apply_activity_event(ActivityEvent::Started {
            id: parent.clone(),
            parent_id: None,
            kind: ActivityKind::SubagentBatch,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("parent activity"),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: child,
            parent_id: Some(parent),
            kind: ActivityKind::Tool,
            status: ActivityStatus::Success,
            metadata: ActivityMetadata::new("child activity"),
        });
        assert_eq!(state.visible_nodes().len(), 2);
        state.selected = 1;
        state.scroll_detail_down();

        assert!(matches!(
            handle_key(
                modified_key(KeyCode::Char('c'), KeyModifiers::ALT),
                &mut state
            ),
            InputAction::None
        ));

        assert_eq!(state.visible_nodes().len(), 1);
        assert_eq!(state.selected, 0);
        assert_eq!(state.detail_scroll, 0);
        let detail = state.selected_activity_text();
        assert!(detail.contains("id: parent"));
        assert!(detail.contains("label: parent activity"));
        assert!(!detail.contains("No activity selected"));
    }

    #[test]
    fn prompt_arrows_move_cursor_not_activity_selection_when_prompt_focused() {
        let mut state = state_with_activity();
        state.focus_input = true;
        state.input = "abcd".to_string();
        state.prompt_cursor = 2;

        assert!(matches!(
            handle_key_with_viewport(key(KeyCode::Left), &mut state, None, &[]),
            InputAction::None
        ));
        assert_eq!(state.prompt_cursor, 1);
        assert_eq!(state.selected, 0);
        assert!(matches!(
            handle_key_with_viewport(key(KeyCode::Right), &mut state, None, &[]),
            InputAction::None
        ));
        assert_eq!(state.prompt_cursor, 2);
    }

    #[test]
    fn activity_arrows_still_control_activity_when_activity_focused() {
        let mut state = state_with_activity();
        state.focus_input = false;

        assert!(matches!(
            handle_key_with_viewport(key(KeyCode::Down), &mut state, None, &[]),
            InputAction::None
        ));
        assert_eq!(state.selected, 1);
        assert_eq!(state.prompt_cursor, 0);
    }

    #[test]
    fn prompt_typing_backspace_delete_edit_at_cursor() {
        let mut state = MissionControlState {
            input: "ac🙂".to_string(),
            focus_input: true,
            prompt_cursor: 1,
            ..Default::default()
        };
        let viewport = Some(PromptViewport {
            visible_rows: 2,
            wrap_width: 10,
        });

        assert!(matches!(
            handle_key_with_viewport(key(KeyCode::Char('é')), &mut state, viewport, &[]),
            InputAction::None
        ));
        assert_eq!(state.input, "aéc🙂");
        assert_eq!(state.prompt_cursor, "aé".len());
        assert!(matches!(
            handle_key_with_viewport(key(KeyCode::Delete), &mut state, viewport, &[]),
            InputAction::None
        ));
        assert_eq!(state.input, "aé🙂");
        assert!(matches!(
            handle_key_with_viewport(key(KeyCode::Backspace), &mut state, viewport, &[]),
            InputAction::None
        ));
        assert_eq!(state.input, "a🙂");
    }

    #[test]
    fn prompt_alt_up_down_scroll_prompt_not_detail_when_prompt_focused() {
        let mut state = state_with_activity();
        state.focus_input = true;
        state.input = "x".repeat(30);
        state.prompt_cursor = 0;
        let viewport = Some(PromptViewport {
            visible_rows: 2,
            wrap_width: 5,
        });

        assert!(matches!(
            handle_key_with_viewport(
                modified_key(KeyCode::Down, KeyModifiers::ALT),
                &mut state,
                viewport,
                &[]
            ),
            InputAction::None
        ));
        assert_eq!(
            state.prompt_scroll,
            crate::tui::state::MOUSE_WHEEL_SCROLL_ROWS
        );
        assert_eq!(state.detail_scroll, 0);
        assert!(matches!(
            handle_key_with_viewport(
                modified_key(KeyCode::Up, KeyModifiers::ALT),
                &mut state,
                viewport,
                &[]
            ),
            InputAction::None
        ));
        assert_eq!(state.prompt_scroll, 0);
    }

    #[test]
    fn shift_enter_inserts_newline_at_cursor_and_plain_enter_submits_multiline_prompt() {
        let mut state = MissionControlState {
            input: "helloworld".to_string(),
            focus_input: true,
            prompt_cursor: "hello".len(),
            ..Default::default()
        };

        assert!(matches!(
            handle_key_with_viewport(
                modified_key(KeyCode::Enter, KeyModifiers::SHIFT),
                &mut state,
                None,
                &[]
            ),
            InputAction::None
        ));
        assert_eq!(state.input, "hello\nworld");
        assert_eq!(state.prompt_cursor, "hello\n".len());

        match handle_key_with_viewport(key(KeyCode::Enter), &mut state, None, &[]) {
            InputAction::Submit(prompt) => assert_eq!(prompt, "hello\nworld"),
            _ => panic!("expected submit"),
        }
    }

    #[test]
    fn submit_after_middle_insertion_returns_canonical_text_and_resets_editor_state() {
        let mut state = MissionControlState {
            input: "ac".to_string(),
            focus_input: true,
            prompt_cursor: 1,
            prompt_scroll: 1,
            ..Default::default()
        };
        assert!(matches!(
            handle_key_with_viewport(key(KeyCode::Char('b')), &mut state, None, &[]),
            InputAction::None
        ));
        match handle_key_with_viewport(key(KeyCode::Enter), &mut state, None, &[]) {
            InputAction::Submit(prompt) => assert_eq!(prompt, "abc"),
            _ => panic!("expected submit"),
        }
        assert!(state.input.is_empty());
        assert_eq!(state.prompt_cursor, 0);
        assert_eq!(state.prompt_scroll, 0);
    }

    #[test]
    fn quit_submits_as_exit_even_when_cursor_is_not_at_end() {
        let mut state = MissionControlState {
            input: "/quit".to_string(),
            focus_input: true,
            prompt_cursor: 1,
            ..Default::default()
        };

        assert!(matches!(
            handle_key_with_viewport(key(KeyCode::Enter), &mut state, None, &[]),
            InputAction::Exit
        ));
    }

    #[test]
    fn help_text_is_generated_from_keymap() {
        let help = help_text();
        for binding in default_keybindings() {
            assert!(help.contains(binding.label), "missing {}", binding.label);
            assert!(
                help.contains(binding.description),
                "missing {}",
                binding.description
            );
        }
        assert!(help.contains("unmodified printable characters"));
    }

    fn autocomplete_candidates() -> Vec<AutocompleteCandidate> {
        vec![
            AutocompleteCandidate {
                name: "model".to_string(),
                description: "show model".to_string(),
            },
            AutocompleteCandidate {
                name: "login".to_string(),
                description: "login".to_string(),
            },
            AutocompleteCandidate {
                name: "logout".to_string(),
                description: "logout".to_string(),
            },
        ]
    }

    fn handle_key_with_candidates(key: KeyEvent, state: &mut MissionControlState) -> InputAction {
        let candidates = autocomplete_candidates();
        handle_key_with_viewport(key, state, None, &candidates)
    }

    #[test]
    fn autocomplete_tab_accepts_when_visible_and_tab_toggles_focus_when_hidden() {
        let mut state = MissionControlState {
            input: "/mo".to_string(),
            prompt_cursor: 3,
            focus_input: true,
            ..Default::default()
        };
        state.recompute_autocomplete(&autocomplete_candidates());
        assert!(state.autocomplete_visible());
        assert!(matches!(
            handle_key_with_candidates(key(KeyCode::Tab), &mut state),
            InputAction::None
        ));
        assert_eq!(state.input, "/model");
        assert!(state.focus_input);

        assert!(matches!(
            handle_key(key(KeyCode::Tab), &mut state),
            InputAction::None
        ));
        assert!(!state.focus_input);
    }

    #[test]
    fn autocomplete_enter_accepts_when_visible_without_submitting() {
        let mut state = MissionControlState {
            input: "/mo".to_string(),
            prompt_cursor: 3,
            focus_input: true,
            ..Default::default()
        };
        state.recompute_autocomplete(&autocomplete_candidates());
        assert!(state.autocomplete_visible());

        assert!(matches!(
            handle_key_with_candidates(key(KeyCode::Enter), &mut state),
            InputAction::None
        ));
        assert_eq!(state.input, "/model");
        assert!(state.focus_input);
    }

    #[test]
    fn autocomplete_arrows_navigate_when_visible_and_move_cursor_when_hidden() {
        let mut state = MissionControlState {
            input: "/lo".to_string(),
            prompt_cursor: 3,
            focus_input: true,
            ..Default::default()
        };
        state.recompute_autocomplete(&autocomplete_candidates());
        assert!(matches!(
            handle_key_with_candidates(key(KeyCode::Down), &mut state),
            InputAction::None
        ));
        assert_eq!(state.autocomplete.as_ref().unwrap().selected, 1);
        assert_eq!(state.prompt_cursor, 3);
        assert!(matches!(
            handle_key_with_candidates(key(KeyCode::Up), &mut state),
            InputAction::None
        ));
        assert_eq!(state.autocomplete.as_ref().unwrap().selected, 0);

        state.hide_autocomplete();
        state.input = "a\nb".to_string();
        state.prompt_cursor = state.input.len();
        assert!(matches!(
            handle_key(key(KeyCode::Up), &mut state),
            InputAction::None
        ));
        assert!(state.prompt_cursor < state.input.len());
    }

    #[test]
    fn autocomplete_esc_dismisses_before_focus_and_help_behavior() {
        let mut state = MissionControlState {
            input: "/mo".to_string(),
            prompt_cursor: 3,
            focus_input: true,
            show_help: true,
            ..Default::default()
        };
        state.recompute_autocomplete(&autocomplete_candidates());
        assert!(matches!(
            handle_key_with_candidates(key(KeyCode::Esc), &mut state),
            InputAction::None
        ));
        assert!(!state.autocomplete_visible());
        assert!(state.show_help);
        assert!(state.focus_input);

        state.focus_input = false;
        assert!(matches!(
            handle_key(key(KeyCode::Esc), &mut state),
            InputAction::None
        ));
        assert!(state.focus_input);
        assert!(!state.show_help);
    }

    #[test]
    fn autocomplete_recomputes_and_hides_after_prompt_edits() {
        let mut state = MissionControlState {
            focus_input: true,
            ..Default::default()
        };
        assert!(matches!(
            handle_key_with_candidates(key(KeyCode::Char('/')), &mut state),
            InputAction::None
        ));
        assert!(state.autocomplete_visible());
        assert!(matches!(
            handle_key_with_candidates(key(KeyCode::Char('m')), &mut state),
            InputAction::None
        ));
        assert_eq!(
            state.autocomplete.as_ref().unwrap().candidates[0].name,
            "model"
        );
        assert!(matches!(
            handle_key_with_candidates(key(KeyCode::Backspace), &mut state),
            InputAction::None
        ));
        assert!(state.autocomplete_visible());
        assert!(matches!(
            handle_key_with_candidates(key(KeyCode::Backspace), &mut state),
            InputAction::None
        ));
        assert!(state.autocomplete.is_none());
    }
}
