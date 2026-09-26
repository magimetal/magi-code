use super::{
    AutocompleteCandidate, DEFAULT_PICKER_VISIBLE_ROWS, InputAction, InputCommand, KeyViewports,
    PickerViewport, PromptViewport, SessionPickerViewport, TranscriptViewport,
    classify_key_inner_at, classify_key_with_all_viewports, classify_paste_with_all_viewports,
    text_char_for_key_burst,
};
use crate::tui::state::MissionControlState;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use std::time::Instant;

const DEFAULT_PICKER_VIEWPORT: PickerViewport = PickerViewport {
    visible_rows: DEFAULT_PICKER_VISIBLE_ROWS,
};

const DEFAULT_SESSION_PICKER_VIEWPORT: SessionPickerViewport = SessionPickerViewport {
    list_rows: DEFAULT_PICKER_VISIBLE_ROWS,
    preview_rows: DEFAULT_PICKER_VISIBLE_ROWS,
    preview_width: 80,
    preview_visible: true,
};

fn test_default_key_viewports() -> KeyViewports {
    KeyViewports {
        connect_provider: Some(DEFAULT_PICKER_VIEWPORT),
        connect_provider_modal_visible: true,
        connect_provider_custom_field_visible: true,
        connect_provider_oauth_controls_visible: true,
        connect_provider_oauth_fallback_visible: true,
        logout_picker: Some(DEFAULT_PICKER_VIEWPORT),
        logout_confirmation_action_row: Some(Rect::new(0, 0, 1, 1)),
        model_picker: Some(DEFAULT_PICKER_VIEWPORT),
        sessions_modal: Some(DEFAULT_SESSION_PICKER_VIEWPORT),
        skills_modal: Some(DEFAULT_PICKER_VIEWPORT),
        skills_scope_visible: true,
        mcp_modal: Some(DEFAULT_PICKER_VIEWPORT),
        tools_modal: Some(DEFAULT_PICKER_VIEWPORT),
        tools_scope_visible: true,
        subagents_modal: Some(DEFAULT_PICKER_VIEWPORT),
        subagents_scope_visible: true,
        theme_picker: Some(DEFAULT_PICKER_VIEWPORT),
        theme_query_visible: true,
        ..KeyViewports::default()
    }
}

fn apply_test_command(
    command: InputCommand,
    state: &mut MissionControlState,
    autocomplete_candidates: &[AutocompleteCandidate],
) -> InputAction {
    let (action, display) = command.into_parts();
    if let Some(display) = display {
        let _ = crate::tui::controller::apply_display_command_for_test(
            display,
            state,
            autocomplete_candidates,
        );
    }
    action
}

pub(crate) fn handle_key(key: KeyEvent, state: &mut MissionControlState) -> InputAction {
    handle_key_with_viewport(key, state, None, &[])
}

pub(crate) fn handle_key_with_viewport(
    key: KeyEvent,
    state: &mut MissionControlState,
    prompt_viewport: Option<PromptViewport>,
    autocomplete_candidates: &[AutocompleteCandidate],
) -> InputAction {
    handle_key_with_viewports(key, state, prompt_viewport, None, autocomplete_candidates)
}

pub(crate) fn handle_key_with_viewports(
    key: KeyEvent,
    state: &mut MissionControlState,
    prompt_viewport: Option<PromptViewport>,
    transcript_viewport: Option<TranscriptViewport>,
    autocomplete_candidates: &[AutocompleteCandidate],
) -> InputAction {
    let mut viewports = test_default_key_viewports();
    viewports.prompt = prompt_viewport;
    viewports.transcript = transcript_viewport;
    apply_test_command(
        classify_key_with_all_viewports(key, state, viewports, autocomplete_candidates),
        state,
        autocomplete_candidates,
    )
}

pub(crate) fn handle_key_with_all_viewports(
    key: KeyEvent,
    state: &mut MissionControlState,
    viewports: KeyViewports,
    autocomplete_candidates: &[AutocompleteCandidate],
) -> InputAction {
    apply_test_command(
        classify_key_with_all_viewports(key, state, viewports, autocomplete_candidates),
        state,
        autocomplete_candidates,
    )
}

pub(crate) fn classify_key_at(
    key: KeyEvent,
    state: &MissionControlState,
    viewports: KeyViewports,
    autocomplete_candidates: &[AutocompleteCandidate],
    now: Instant,
) -> InputCommand {
    classify_key_inner_at(key, state, viewports, autocomplete_candidates, now)
}

pub(crate) fn handle_key_at(
    key: KeyEvent,
    state: &mut MissionControlState,
    viewports: KeyViewports,
    autocomplete_candidates: &[AutocompleteCandidate],
    now: Instant,
) -> InputAction {
    apply_test_command(
        classify_key_at(key, state, viewports, autocomplete_candidates, now),
        state,
        autocomplete_candidates,
    )
}

pub(crate) fn handle_paste_with_viewport(
    text: &str,
    state: &mut MissionControlState,
    prompt_viewport: Option<PromptViewport>,
    autocomplete_candidates: &[AutocompleteCandidate],
) -> InputAction {
    apply_test_command(
        classify_paste_with_all_viewports(
            text,
            state,
            KeyViewports {
                prompt: prompt_viewport,
                ..KeyViewports::default()
            },
            autocomplete_candidates,
        ),
        state,
        autocomplete_candidates,
    )
}

pub(crate) fn text_for_key_burst(keys: &[KeyEvent]) -> Option<String> {
    keys.iter().copied().map(text_char_for_key_burst).collect()
}

pub(crate) fn take_prompt_action(state: &mut MissionControlState) -> InputAction {
    handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), state)
}
