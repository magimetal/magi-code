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
    CyclePrimaryAgent,
    CycleThinkingLevel,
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
    ScrollTranscriptUp,
    ScrollTranscriptDown,
    FocusTranscriptLayout,
    FocusActivityLayout,
    MovePromptCursorLeft,
    MovePromptCursorRight,
    MovePromptCursorUp,
    MovePromptCursorDown,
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
        action: TuiAction::CyclePrimaryAgent,
        context: KeyContext::Global,
        key: KeyPattern::new(KeyCode::BackTab, KeyModifiers::SHIFT),
        label: "Shift-Tab",
        description: "cycle primary agent selection",
    },
    KeyBinding {
        action: TuiAction::CycleThinkingLevel,
        context: KeyContext::Global,
        key: KeyPattern::new(KeyCode::Char('t'), KeyModifiers::ALT),
        label: "Alt-T",
        description: "cycle thinking level",
    },
    KeyBinding {
        action: TuiAction::FocusActivityLayout,
        context: KeyContext::Global,
        key: KeyPattern::new(
            KeyCode::Right,
            KeyModifiers::CONTROL.union(KeyModifiers::SHIFT),
        ),
        label: "Ctrl-Shift-Right",
        description: "activity-focused layout",
    },
    KeyBinding {
        action: TuiAction::FocusTranscriptLayout,
        context: KeyContext::Global,
        key: KeyPattern::new(
            KeyCode::Left,
            KeyModifiers::CONTROL.union(KeyModifiers::SHIFT),
        ),
        label: "Ctrl-Shift-Left",
        description: "transcript-focused layout",
    },
    KeyBinding {
        action: TuiAction::FocusActivityLayout,
        context: KeyContext::Global,
        key: KeyPattern::new(KeyCode::Right, KeyModifiers::ALT),
        label: "Alt-Right",
        description: "activity-focused layout alias",
    },
    KeyBinding {
        action: TuiAction::FocusTranscriptLayout,
        context: KeyContext::Global,
        key: KeyPattern::new(KeyCode::Left, KeyModifiers::ALT),
        label: "Alt-Left",
        description: "transcript-focused layout alias",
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
        action: TuiAction::ScrollTranscriptUp,
        context: KeyContext::Prompt,
        key: KeyPattern::new(KeyCode::Up, KeyModifiers::ALT),
        label: "Alt-Up",
        description: "scroll transcript up",
    },
    KeyBinding {
        action: TuiAction::ScrollTranscriptDown,
        context: KeyContext::Prompt,
        key: KeyPattern::new(KeyCode::Down, KeyModifiers::ALT),
        label: "Alt-Down",
        description: "scroll transcript down",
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

#[cfg(test)]
pub(super) fn default_keybindings() -> &'static [KeyBinding] {
    DEFAULT_KEYBINDINGS
}

pub(super) fn help_text() -> String {
    let mut lines = vec![
        "Mission Control Help".to_string(),
        "".to_string(),
        "Prompt: type normally; Enter submits; Shift-Enter inserts a newline; arrows move the cursor.".to_string(),
        "Transcript: Alt-Up/Alt-Down scrolls transcript while prompt focus stays active; while a prompt is running, Alt-C requests cancellation.".to_string(),
        "Long prompt: mouse wheel over Prompt scrolls the editor.".to_string(),
        "Focus: Ctrl-T activity tree; Esc focuses prompt and closes help; Tab toggles focus; Shift-Tab cycles primary agent selection; Alt-T cycles thinking level.".to_string(),
        "Layout: Ctrl-Shift-Right uses activity-focused columns; Ctrl-Shift-Left restores transcript-focused columns. Alt-Right/Alt-Left remain secondary aliases where terminals deliver them.".to_string(),
        "Help: F1 toggles this overlay; mouse wheel over Help scrolls this text.".to_string(),
        "Autocomplete: first-character / shows supported TUI slash commands; @ anywhere tags cwd files with fuzzy matching; $ anywhere tags enabled skills with fuzzy matching; Up/Down navigate; Tab/Enter accept; Esc dismiss.".to_string(),
        "System prompt modal: Esc/q close; Up/Down/Alt-Up/Alt-Down/PageUp/PageDown/Home/End and mouse wheel scroll.".to_string(),
        "TUI slash commands: /login openai-codex authenticates; /logout openai-codex removes local auth; /model selects models; /system-prompt opens read-only prompt inspection; /skills manages skills; /sessions opens the session switcher; /new starts a fresh session and clears transcript/activity/detail/help scroll; /quit exits.".to_string(),
        "Mouse: wheel follows the hovered scrollable pane; click activity items to select, click selected parents to expand/collapse.".to_string(),
        "".to_string(),
    ];
    for context in [KeyContext::Global, KeyContext::Prompt, KeyContext::Activity] {
        lines.push(format!("{context:?}"));
        for binding in DEFAULT_KEYBINDINGS
            .iter()
            .filter(|binding| binding.context == context)
        {
            lines.push(format!("  {:<9} {}", binding.label, binding.description));
        }
        lines.push(String::new());
    }
    lines.join("\n")
}

pub(super) fn action_for_key(key: KeyEvent, active_context: KeyContext) -> Option<TuiAction> {
    DEFAULT_KEYBINDINGS
        .iter()
        .find(|binding| {
            (binding.context == KeyContext::Global || binding.context == active_context)
                && binding.key.matches(key)
        })
        .map(|binding| binding.action)
}
