use super::{
    PickerViewport, SessionPickerViewport, SystemPromptViewport, printable_char_for_text_input,
};
use crate::tui::state::{AuthPickerMode, MissionControlState};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Clone, Copy)]
pub(super) struct ModalKeyViewports {
    pub(super) system_prompt: SystemPromptViewport,
    pub(super) rewind_modal: SystemPromptViewport,
    pub(super) usage_modal: SystemPromptViewport,
    pub(super) login_picker: PickerViewport,
    pub(super) model_picker: PickerViewport,
    pub(super) sessions_modal: SessionPickerViewport,
    pub(super) models_modal: PickerViewport,
    pub(super) theme_picker: PickerViewport,
}

pub(super) fn classify_modal_key(
    key: KeyEvent,
    state: &MissionControlState,
    viewports: ModalKeyViewports,
) -> Option<super::InputCommand> {
    if state.session_picker_visible() {
        return Some(classify_session_picker_key(
            key,
            state,
            viewports.sessions_modal,
        ));
    }

    if state.skills_modal_visible() {
        return Some(classify_settings_modal_key(
            key,
            state,
            super::SettingsModalKind::Skills,
            viewports.models_modal,
        ));
    }
    if state.mcp_modal_visible() {
        return Some(classify_settings_modal_key(
            key,
            state,
            super::SettingsModalKind::Mcp,
            viewports.models_modal,
        ));
    }
    if state.tools_modal_visible() {
        return Some(classify_settings_modal_key(
            key,
            state,
            super::SettingsModalKind::Tools,
            viewports.models_modal,
        ));
    }
    if state.subagents_modal_visible() {
        return Some(classify_settings_modal_key(
            key,
            state,
            super::SettingsModalKind::Subagents,
            viewports.models_modal,
        ));
    }
    if state.models_modal_visible() {
        return Some(classify_settings_modal_key(
            key,
            state,
            super::SettingsModalKind::Models,
            viewports.models_modal,
        ));
    }

    if state.usage_modal_visible() {
        return Some(classify_system_scroll_modal_key(
            key,
            super::ScrollTarget::Usage,
            viewports.usage_modal,
        ));
    }

    if state.system_prompt_modal_visible() {
        return Some(classify_system_scroll_modal_key(
            key,
            super::ScrollTarget::SystemPrompt,
            viewports.system_prompt,
        ));
    }

    if state.rewind_modal_visible() {
        return Some(classify_rewind_modal_key(
            key,
            state,
            viewports.rewind_modal,
        ));
    }

    if state.modals.logout_confirmation.is_some() {
        return Some(classify_logout_confirmation_key(key, state));
    }

    if state
        .modals
        .custom_provider_replacement_confirmation
        .is_some()
    {
        return Some(classify_custom_provider_replacement_key(key));
    }

    if state.modals.custom_provider_setup.is_some() {
        return Some(classify_custom_provider_setup_key(key));
    }

    if state.modals.active_login.is_some() {
        return Some(classify_active_login_key(key, state));
    }

    if state.modals.login_picker.is_some() {
        return Some(classify_login_picker_key(
            key,
            state,
            viewports.login_picker,
        ));
    }

    if state.modals.model_picker.is_some() {
        return Some(classify_model_picker_key(
            key,
            state,
            viewports.model_picker,
        ));
    }

    if state.theme_picker_visible() {
        return Some(classify_theme_picker_key(
            key,
            state,
            viewports.theme_picker,
        ));
    }

    None
}

fn classify_theme_picker_key(
    key: KeyEvent,
    state: &MissionControlState,
    viewport: PickerViewport,
) -> super::InputCommand {
    if state.theme_picker_save_pending() {
        return super::InputCommand::None;
    }

    let preview = |id: Option<String>, display: super::DisplayCommand| match id {
        Some(id) => {
            super::InputCommand::action_with_display(super::InputAction::PreviewTheme(id), display)
        }
        None => super::InputCommand::display(display),
    };
    let visible_rows = viewport.visible_rows as usize;
    match (key.code, key.modifiers) {
        (KeyCode::Up, KeyModifiers::NONE) => preview(
            theme_selected_id_after_move(state, 1, false),
            super::DisplayCommand::Modal(super::ModalCommand::ThemeMove {
                amount: 1,
                down: false,
                visible_rows,
            }),
        ),
        (KeyCode::Down, KeyModifiers::NONE) => preview(
            theme_selected_id_after_move(state, 1, true),
            super::DisplayCommand::Modal(super::ModalCommand::ThemeMove {
                amount: 1,
                down: true,
                visible_rows,
            }),
        ),
        (KeyCode::PageUp, KeyModifiers::NONE) => preview(
            theme_selected_id_after_move(state, visible_rows.max(1), false),
            super::DisplayCommand::Modal(super::ModalCommand::ThemeMove {
                amount: visible_rows.max(1),
                down: false,
                visible_rows,
            }),
        ),
        (KeyCode::PageDown, KeyModifiers::NONE) => preview(
            theme_selected_id_after_move(state, visible_rows.max(1), true),
            super::DisplayCommand::Modal(super::ModalCommand::ThemeMove {
                amount: visible_rows.max(1),
                down: true,
                visible_rows,
            }),
        ),
        (KeyCode::Enter, KeyModifiers::NONE) => {
            super::InputCommand::action(super::InputAction::ConfirmTheme)
        }
        (KeyCode::Esc, KeyModifiers::NONE) => {
            super::InputCommand::action(super::InputAction::CancelTheme)
        }
        (KeyCode::Backspace, KeyModifiers::NONE) => preview(
            theme_selected_id_after_edit(state, ThemeQueryEdit::Backspace),
            super::DisplayCommand::Modal(super::ModalCommand::ThemeBackspace),
        ),
        (KeyCode::Delete, KeyModifiers::NONE) => preview(
            theme_selected_id_after_edit(state, ThemeQueryEdit::Delete),
            super::DisplayCommand::Modal(super::ModalCommand::ThemeDelete),
        ),
        (KeyCode::Left, KeyModifiers::NONE) => super::InputCommand::display(
            super::DisplayCommand::Modal(super::ModalCommand::ThemeCursorLeft),
        ),
        (KeyCode::Right, KeyModifiers::NONE) => super::InputCommand::display(
            super::DisplayCommand::Modal(super::ModalCommand::ThemeCursorRight),
        ),
        (KeyCode::Home, KeyModifiers::NONE) => super::InputCommand::display(
            super::DisplayCommand::Modal(super::ModalCommand::ThemeCursorHome),
        ),
        (KeyCode::End, KeyModifiers::NONE) => super::InputCommand::display(
            super::DisplayCommand::Modal(super::ModalCommand::ThemeCursorEnd),
        ),
        (KeyCode::Char(ch), modifiers)
            if modifiers.is_empty() || modifiers == KeyModifiers::SHIFT =>
        {
            preview(
                theme_selected_id_after_edit(state, ThemeQueryEdit::Insert(ch)),
                super::DisplayCommand::Modal(super::ModalCommand::ThemeInsertChar(ch)),
            )
        }
        _ => super::InputCommand::None,
    }
}

#[derive(Debug, Clone, Copy)]
enum ThemeQueryEdit {
    Insert(char),
    Backspace,
    Delete,
}

fn theme_selected_id_after_move(
    state: &MissionControlState,
    amount: usize,
    down: bool,
) -> Option<String> {
    let picker = state.modals.theme_picker.as_ref()?;
    if picker.loading || picker.filtered_indices.is_empty() {
        return None;
    }
    let selected = if down {
        picker
            .selected
            .saturating_add(amount)
            .min(picker.filtered_indices.len() - 1)
    } else {
        picker.selected.saturating_sub(amount)
    };
    picker
        .filtered_indices
        .get(selected)
        .and_then(|index| picker.entries.get(*index))
        .map(|entry| entry.id.clone())
}

fn theme_selected_id_after_edit(
    state: &MissionControlState,
    edit: ThemeQueryEdit,
) -> Option<String> {
    use unicode_segmentation::UnicodeSegmentation;

    let picker = state.modals.theme_picker.as_ref()?;
    if picker.loading {
        return None;
    }
    let mut query = picker.query.clone();
    let cursor = picker.query_cursor;
    match edit {
        ThemeQueryEdit::Insert(ch) => {
            query.insert(cursor, ch);
        }
        ThemeQueryEdit::Backspace => {
            if let Some((previous, _)) = query[..cursor].grapheme_indices(true).next_back() {
                query.drain(previous..cursor);
            }
        }
        ThemeQueryEdit::Delete => {
            if let Some(grapheme) = query[cursor..].graphemes(true).next() {
                query.drain(cursor..cursor + grapheme.len());
            }
        }
    }

    let selected_id = picker
        .filtered_indices
        .get(picker.selected)
        .and_then(|index| picker.entries.get(*index))
        .map(|entry| entry.id.as_str());
    let needle = query.to_lowercase();
    let filtered_indices = picker
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            needle.is_empty()
                || entry.id.to_lowercase().contains(&needle)
                || entry.display_name.to_lowercase().contains(&needle)
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    let selected = selected_id
        .and_then(|id| {
            filtered_indices.iter().position(|index| {
                picker
                    .entries
                    .get(*index)
                    .is_some_and(|entry| entry.id == id)
            })
        })
        .unwrap_or(0);
    filtered_indices
        .get(selected.min(filtered_indices.len().saturating_sub(1)))
        .and_then(|index| picker.entries.get(*index))
        .map(|entry| entry.id.clone())
}

fn classify_session_picker_key(
    key: KeyEvent,
    state: &MissionControlState,
    viewport: SessionPickerViewport,
) -> super::InputCommand {
    let focus = state
        .modals
        .session_picker
        .as_ref()
        .map(|picker| picker.focus)
        .unwrap_or(crate::tui::state::SessionPickerFocus::List);
    let focus = if viewport.preview_visible {
        focus
    } else {
        crate::tui::state::SessionPickerFocus::List
    };
    let display = |command| super::InputCommand::display(super::DisplayCommand::Modal(command));
    match (key.code, key.modifiers) {
        (KeyCode::Tab, KeyModifiers::NONE) if viewport.preview_visible => {
            display(super::ModalCommand::SessionPickerFocusNext)
        }
        (KeyCode::BackTab, modifiers)
            if viewport.preview_visible
                && (modifiers.is_empty() || modifiers == KeyModifiers::SHIFT) =>
        {
            display(super::ModalCommand::SessionPickerFocusPrevious)
        }
        (KeyCode::Up, KeyModifiers::NONE) => match focus {
            crate::tui::state::SessionPickerFocus::List => {
                display(super::ModalCommand::SessionPickerMove {
                    focus,
                    down: false,
                    amount: 1,
                    visible_rows: viewport.list_rows as usize,
                    preview_rows: viewport.preview_rows,
                    preview_width: viewport.preview_width,
                })
            }
            crate::tui::state::SessionPickerFocus::Preview => {
                super::InputCommand::display(super::DisplayCommand::Scroll(super::ScrollCommand {
                    target: super::ScrollTarget::SessionPreview,
                    down: false,
                    rows: 1,
                    visible_rows: viewport.preview_rows,
                    wrap_width: viewport.preview_width,
                }))
            }
        },
        (KeyCode::Down, KeyModifiers::NONE) => match focus {
            crate::tui::state::SessionPickerFocus::List => {
                display(super::ModalCommand::SessionPickerMove {
                    focus,
                    down: true,
                    amount: 1,
                    visible_rows: viewport.list_rows as usize,
                    preview_rows: viewport.preview_rows,
                    preview_width: viewport.preview_width,
                })
            }
            crate::tui::state::SessionPickerFocus::Preview => {
                super::InputCommand::display(super::DisplayCommand::Scroll(super::ScrollCommand {
                    target: super::ScrollTarget::SessionPreview,
                    down: true,
                    rows: 1,
                    visible_rows: viewport.preview_rows,
                    wrap_width: viewport.preview_width,
                }))
            }
        },
        (KeyCode::PageUp, KeyModifiers::NONE) => match focus {
            crate::tui::state::SessionPickerFocus::List => {
                display(super::ModalCommand::SessionPickerMove {
                    focus,
                    down: false,
                    amount: viewport.list_rows.max(1) as usize,
                    visible_rows: viewport.list_rows as usize,
                    preview_rows: viewport.preview_rows,
                    preview_width: viewport.preview_width,
                })
            }
            crate::tui::state::SessionPickerFocus::Preview => {
                super::InputCommand::display(super::DisplayCommand::Scroll(super::ScrollCommand {
                    target: super::ScrollTarget::SessionPreview,
                    down: false,
                    rows: viewport.preview_rows,
                    visible_rows: viewport.preview_rows,
                    wrap_width: viewport.preview_width,
                }))
            }
        },
        (KeyCode::PageDown, KeyModifiers::NONE) => match focus {
            crate::tui::state::SessionPickerFocus::List => {
                display(super::ModalCommand::SessionPickerMove {
                    focus,
                    down: true,
                    amount: viewport.list_rows.max(1) as usize,
                    visible_rows: viewport.list_rows as usize,
                    preview_rows: viewport.preview_rows,
                    preview_width: viewport.preview_width,
                })
            }
            crate::tui::state::SessionPickerFocus::Preview => {
                super::InputCommand::display(super::DisplayCommand::Scroll(super::ScrollCommand {
                    target: super::ScrollTarget::SessionPreview,
                    down: true,
                    rows: viewport.preview_rows,
                    visible_rows: viewport.preview_rows,
                    wrap_width: viewport.preview_width,
                }))
            }
        },
        (KeyCode::Enter, KeyModifiers::NONE) => {
            state
                .selected_session_id()
                .map_or(super::InputCommand::None, |session_id| {
                    super::InputCommand::action_with_display(
                        super::InputAction::SelectSession(session_id),
                        super::DisplayCommand::Modal(super::ModalCommand::CloseSessionPicker),
                    )
                })
        }
        (KeyCode::Esc, KeyModifiers::NONE) => display(super::ModalCommand::CloseSessionPicker),
        _ => super::InputCommand::None,
    }
}

fn classify_settings_modal_key(
    key: KeyEvent,
    state: &MissionControlState,
    kind: super::SettingsModalKind,
    viewport: PickerViewport,
) -> super::InputCommand {
    let display = |command| super::InputCommand::display(super::DisplayCommand::Modal(command));
    match (key.code, key.modifiers) {
        (KeyCode::Tab, KeyModifiers::NONE) => super::InputCommand::action(match kind {
            super::SettingsModalKind::Skills => super::InputAction::ToggleSkillsSettingsScope,
            super::SettingsModalKind::Mcp => super::InputAction::None,
            super::SettingsModalKind::Tools => super::InputAction::ToggleToolsSettingsScope,
            super::SettingsModalKind::Subagents => super::InputAction::ToggleSubagentsSettingsScope,
            super::SettingsModalKind::Models => super::InputAction::ToggleModelsSettingsScope,
        }),
        (KeyCode::Up, KeyModifiers::NONE) => display(settings_move_command(kind, false, viewport)),
        (KeyCode::Down, KeyModifiers::NONE) => display(settings_move_command(kind, true, viewport)),
        (KeyCode::Enter, KeyModifiers::NONE) => {
            let toggle = match kind {
                super::SettingsModalKind::Skills => state
                    .modals
                    .skills_modal
                    .as_ref()
                    .and_then(|modal| modal.rows.get(modal.selected))
                    .map(|row| (row.name.clone(), !row.enabled))
                    .map(|(key, enabled)| {
                        (
                            super::InputAction::SetSkillEnabled {
                                name: key.clone(),
                                enabled,
                            },
                            super::ModalCommand::SetSettingRow { kind, key, enabled },
                        )
                    }),
                super::SettingsModalKind::Mcp => state
                    .modals
                    .mcp_modal
                    .as_ref()
                    .and_then(|modal| modal.rows.get(modal.selected))
                    .map(|row| (row.name.clone(), !row.enabled))
                    .map(|(key, enabled)| {
                        (
                            super::InputAction::SetMcpServerEnabled {
                                name: key.clone(),
                                enabled,
                            },
                            super::ModalCommand::SetSettingRow { kind, key, enabled },
                        )
                    }),
                super::SettingsModalKind::Tools => state
                    .modals
                    .tools_modal
                    .as_ref()
                    .and_then(|modal| modal.rows.get(modal.selected))
                    .map(|row| (row.name.clone(), !row.enabled))
                    .map(|(key, enabled)| {
                        (
                            super::InputAction::SetToolEnabled {
                                name: key.clone(),
                                enabled,
                            },
                            super::ModalCommand::SetSettingRow { kind, key, enabled },
                        )
                    }),
                super::SettingsModalKind::Subagents => state
                    .modals
                    .subagents_modal
                    .as_ref()
                    .and_then(|modal| modal.rows.get(modal.selected))
                    .map(|row| (row.id.clone(), !row.enabled))
                    .map(|(key, enabled)| {
                        (
                            super::InputAction::SetSubagentProfileEnabled {
                                id: key.clone(),
                                enabled,
                            },
                            super::ModalCommand::SetSettingRow { kind, key, enabled },
                        )
                    }),
                super::SettingsModalKind::Models => state
                    .modals
                    .models_modal
                    .as_ref()
                    .and_then(|modal| modal.rows.get(modal.selected))
                    .map(|row| (row.id.clone(), !row.enabled))
                    .map(|(key, enabled)| {
                        (
                            super::InputAction::SetModelEnabled {
                                id: key.clone(),
                                enabled,
                            },
                            super::ModalCommand::SetSettingRow { kind, key, enabled },
                        )
                    }),
            };
            toggle.map_or(super::InputCommand::None, |(action, command)| {
                super::InputCommand::action_with_display(
                    action,
                    super::DisplayCommand::Modal(command),
                )
            })
        }
        (KeyCode::Esc, KeyModifiers::NONE) => display(super::ModalCommand::CloseSettings(kind)),
        _ => super::InputCommand::None,
    }
}

fn settings_move_command(
    kind: super::SettingsModalKind,
    down: bool,
    viewport: PickerViewport,
) -> super::ModalCommand {
    super::ModalCommand::MoveSettings {
        kind,
        down,
        visible_rows: viewport.visible_rows as usize,
    }
}

fn classify_system_scroll_modal_key(
    key: KeyEvent,
    target: super::ScrollTarget,
    viewport: SystemPromptViewport,
) -> super::InputCommand {
    let display = |command| super::InputCommand::display(super::DisplayCommand::Modal(command));
    let scroll = |down, rows| {
        super::InputCommand::display(super::DisplayCommand::Scroll(super::ScrollCommand {
            target,
            down,
            rows,
            visible_rows: viewport.visible_rows,
            wrap_width: viewport.wrap_width,
        }))
    };
    match (key.code, key.modifiers) {
        (KeyCode::Esc | KeyCode::Char('q'), KeyModifiers::NONE) => match target {
            super::ScrollTarget::SystemPrompt => display(super::ModalCommand::CloseSystemPrompt),
            super::ScrollTarget::Usage => display(super::ModalCommand::CloseUsage),
            _ => super::InputCommand::None,
        },
        (KeyCode::Up, KeyModifiers::NONE | KeyModifiers::ALT) => scroll(false, 1),
        (KeyCode::Down, KeyModifiers::NONE | KeyModifiers::ALT) => scroll(true, 1),
        (KeyCode::PageUp, KeyModifiers::NONE) => scroll(false, viewport.visible_rows),
        (KeyCode::PageDown, KeyModifiers::NONE) => scroll(true, viewport.visible_rows),
        (KeyCode::Home, KeyModifiers::NONE) => scroll(false, u16::MAX),
        (KeyCode::End, KeyModifiers::NONE) => scroll(true, u16::MAX),
        _ => super::InputCommand::None,
    }
}

fn classify_rewind_modal_key(
    key: KeyEvent,
    state: &MissionControlState,
    viewport: SystemPromptViewport,
) -> super::InputCommand {
    let display = |command| super::InputCommand::display(super::DisplayCommand::Modal(command));
    let scroll = |down, rows| {
        super::InputCommand::display(super::DisplayCommand::Scroll(super::ScrollCommand {
            target: super::ScrollTarget::Rewind,
            down,
            rows,
            visible_rows: viewport.visible_rows,
            wrap_width: viewport.wrap_width,
        }))
    };
    match (key.code, key.modifiers) {
        (KeyCode::Enter, KeyModifiers::NONE) => {
            if state.modals.rewind_modal.as_ref().is_some_and(|modal| {
                (modal.plan.is_some() && !modal.dry_run) || !modal.plans.is_empty()
            }) {
                super::InputCommand::action(super::InputAction::ConfirmRewind)
            } else {
                super::InputCommand::None
            }
        }
        (KeyCode::Esc, KeyModifiers::NONE) => super::InputCommand::action_with_display(
            super::InputAction::CancelRewind,
            super::DisplayCommand::Modal(super::ModalCommand::CloseRewind),
        ),
        (KeyCode::Up, KeyModifiers::NONE | KeyModifiers::ALT) => {
            display(super::ModalCommand::RewindPickerMoveOrScroll {
                down: false,
                viewport,
            })
        }
        (KeyCode::Down, KeyModifiers::NONE | KeyModifiers::ALT) => {
            display(super::ModalCommand::RewindPickerMoveOrScroll {
                down: true,
                viewport,
            })
        }
        (KeyCode::PageUp, KeyModifiers::NONE) => scroll(false, viewport.visible_rows),
        (KeyCode::PageDown, KeyModifiers::NONE) => scroll(true, viewport.visible_rows),
        _ => super::InputCommand::None,
    }
}

fn classify_logout_confirmation_key(
    key: KeyEvent,
    state: &MissionControlState,
) -> super::InputCommand {
    match (key.code, key.modifiers) {
        (KeyCode::Enter, KeyModifiers::NONE) => state
            .modals
            .logout_confirmation
            .as_ref()
            .map(|confirmation| {
                super::InputCommand::action_with_display(
                    super::InputAction::ConfirmLogout(confirmation.provider_id.clone()),
                    super::DisplayCommand::Modal(super::ModalCommand::CloseLogoutConfirmation),
                )
            })
            .unwrap_or(super::InputCommand::None),
        (KeyCode::Esc, KeyModifiers::NONE) => super::InputCommand::action_with_display(
            super::InputAction::CancelLogout,
            super::DisplayCommand::Modal(super::ModalCommand::CloseLogoutConfirmation),
        ),
        _ => super::InputCommand::None,
    }
}

fn classify_custom_provider_replacement_key(key: KeyEvent) -> super::InputCommand {
    match (key.code, key.modifiers) {
        (KeyCode::Enter, KeyModifiers::NONE) => {
            super::InputCommand::action(super::InputAction::ConfirmCustomProviderReplacement)
        }
        (KeyCode::Esc, KeyModifiers::NONE) => super::InputCommand::action_with_display(
            super::InputAction::CancelCustomProviderReplacement,
            super::DisplayCommand::Modal(super::ModalCommand::CloseCustomProviderReplacement),
        ),
        _ => super::InputCommand::None,
    }
}

fn classify_custom_provider_setup_key(key: KeyEvent) -> super::InputCommand {
    let display = |command| super::InputCommand::display(super::DisplayCommand::Modal(command));
    match (key.code, key.modifiers) {
        (KeyCode::Esc, KeyModifiers::NONE) => {
            super::InputCommand::action(super::InputAction::CancelLogin)
        }
        (KeyCode::Enter | KeyCode::Tab, KeyModifiers::NONE) => {
            super::InputCommand::action(super::InputAction::SubmitCustomProviderSetupStep)
        }
        (KeyCode::BackTab, modifiers)
            if modifiers.is_empty() || modifiers == KeyModifiers::SHIFT =>
        {
            display(super::ModalCommand::CustomProviderPreviousStep)
        }
        (KeyCode::Backspace, KeyModifiers::NONE) => {
            display(super::ModalCommand::ModalFieldBackspace)
        }
        (KeyCode::Delete, KeyModifiers::NONE) => display(super::ModalCommand::ModalFieldDelete),
        (KeyCode::Left, KeyModifiers::NONE) => display(super::ModalCommand::ModalFieldLeft),
        (KeyCode::Right, KeyModifiers::NONE) => display(super::ModalCommand::ModalFieldRight),
        (KeyCode::Home, KeyModifiers::NONE) => display(super::ModalCommand::ModalFieldHome),
        (KeyCode::End, KeyModifiers::NONE) => display(super::ModalCommand::ModalFieldEnd),
        (KeyCode::Char(_), _) => printable_char_for_text_input(key)
            .map_or(super::InputCommand::None, |ch| {
                display(super::ModalCommand::ModalFieldInsertChar(ch))
            }),
        _ => super::InputCommand::None,
    }
}

fn classify_active_login_key(key: KeyEvent, state: &MissionControlState) -> super::InputCommand {
    let display = |command| super::InputCommand::display(super::DisplayCommand::Modal(command));
    match (key.code, key.modifiers) {
        (KeyCode::Esc, KeyModifiers::NONE) => {
            super::InputCommand::action(super::InputAction::CancelLogin)
        }
        (KeyCode::Char('y'), KeyModifiers::CONTROL) => {
            super::InputCommand::action(super::InputAction::CopyLoginUrl)
        }
        (KeyCode::Char('o'), KeyModifiers::CONTROL) => {
            super::InputCommand::action(super::InputAction::OpenLoginUrl)
        }
        (KeyCode::Enter, KeyModifiers::NONE) => state
            .modals
            .active_login
            .as_ref()
            .map(|login| login.fallback_input.value().to_string())
            .filter(|value| !value.trim().is_empty())
            .map(|value| {
                super::InputCommand::action_with_display(
                    super::InputAction::SubmitLoginFallback(value),
                    super::DisplayCommand::Modal(super::ModalCommand::TakeLoginFallback),
                )
            })
            .unwrap_or(super::InputCommand::None),
        (KeyCode::Tab | KeyCode::BackTab, _) => super::InputCommand::None,
        (KeyCode::Backspace, KeyModifiers::NONE) => {
            display(super::ModalCommand::ModalFieldBackspace)
        }
        (KeyCode::Delete, KeyModifiers::NONE) => display(super::ModalCommand::ModalFieldDelete),
        (KeyCode::Left, KeyModifiers::NONE) => display(super::ModalCommand::ModalFieldLeft),
        (KeyCode::Right, KeyModifiers::NONE) => display(super::ModalCommand::ModalFieldRight),
        (KeyCode::Home, KeyModifiers::NONE) => display(super::ModalCommand::ModalFieldHome),
        (KeyCode::End, KeyModifiers::NONE) => display(super::ModalCommand::ModalFieldEnd),
        (KeyCode::Char(_), _) => printable_char_for_text_input(key)
            .map_or(super::InputCommand::None, |ch| {
                display(super::ModalCommand::ModalFieldInsertChar(ch))
            }),
        _ => super::InputCommand::None,
    }
}

fn classify_login_picker_key(
    key: KeyEvent,
    state: &MissionControlState,
    viewport: PickerViewport,
) -> super::InputCommand {
    let display = |command| super::InputCommand::display(super::DisplayCommand::Modal(command));
    match (key.code, key.modifiers) {
        (KeyCode::Up, KeyModifiers::NONE) => display(super::ModalCommand::LoginPickerMove {
            down: false,
            visible_rows: viewport.visible_rows as usize,
        }),
        (KeyCode::Down, KeyModifiers::NONE) => display(super::ModalCommand::LoginPickerMove {
            down: true,
            visible_rows: viewport.visible_rows as usize,
        }),
        (KeyCode::Enter, KeyModifiers::NONE) => {
            let provider_id = state.selected_login_provider_id();
            let mode = state.modals.login_picker.as_ref().map(|picker| picker.mode);
            provider_id.map_or(super::InputCommand::None, |provider_id| {
                let action = if mode == Some(AuthPickerMode::Logout) {
                    super::InputAction::SelectLogoutProvider(provider_id)
                } else {
                    super::InputAction::SelectLoginProvider(provider_id)
                };
                super::InputCommand::action_with_display(
                    action,
                    super::DisplayCommand::Modal(super::ModalCommand::CloseLoginPicker),
                )
            })
        }
        (KeyCode::Esc, KeyModifiers::NONE) => display(super::ModalCommand::CloseLoginPicker),
        _ => super::InputCommand::None,
    }
}

fn classify_model_picker_key(
    key: KeyEvent,
    state: &MissionControlState,
    viewport: PickerViewport,
) -> super::InputCommand {
    let display = |command| super::InputCommand::display(super::DisplayCommand::Modal(command));
    match (key.code, key.modifiers) {
        (KeyCode::Up, KeyModifiers::NONE) => display(super::ModalCommand::ModelPickerMove {
            down: false,
            visible_rows: viewport.visible_rows as usize,
        }),
        (KeyCode::Down, KeyModifiers::NONE) => display(super::ModalCommand::ModelPickerMove {
            down: true,
            visible_rows: viewport.visible_rows as usize,
        }),
        (KeyCode::Enter, KeyModifiers::NONE) => {
            state
                .selected_model_picker_id()
                .map_or(super::InputCommand::None, |model_id| {
                    super::InputCommand::action_with_display(
                        super::InputAction::SelectModel(model_id),
                        super::DisplayCommand::Modal(super::ModalCommand::CloseModelPicker),
                    )
                })
        }
        (KeyCode::Esc, KeyModifiers::NONE) => display(super::ModalCommand::CloseModelPicker),
        _ => super::InputCommand::None,
    }
}
