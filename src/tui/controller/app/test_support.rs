use super::*;

impl DrainLoopBudgetState {
    pub(super) fn request_input_paint_at(
        &mut self,
        redraw_intent: &mut RedrawIntent,
        started: Instant,
    ) {
        self.request_input_paint(redraw_intent, true, started);
    }
}

impl MissionControlApp {
    pub(super) fn handle_session_switch_drain(
        &mut self,
        ui_state: &mut state::MissionControlState,
        drain_result: &DrainResult,
        receiver: &Receiver<TuiEvent>,
    ) -> bool {
        self.handle_session_switch_drain_with_title(ui_state, drain_result, receiver)
            .0
    }

    pub(super) fn handle_session_title_drain(
        &mut self,
        ui_state: &mut state::MissionControlState,
        drain_result: &DrainResult,
    ) -> bool {
        self.handle_session_title_drain_with_skip(ui_state, drain_result, None)
    }

    pub(crate) fn poll_auth_until_idle(&mut self, ui: &mut state::MissionControlState) -> bool {
        self.reap_auth_worker(ui);
        self.auth_worker.is_none()
    }

    pub(in crate::tui) fn poll_settings_until_idle(
        &mut self,
        ui: &mut state::MissionControlState,
    ) -> bool {
        self.reap_settings_persistence_worker(ui);
        !self.settings_persistence.is_pending()
    }
}

pub(super) fn apply_prompt_key_burst_event(
    event: TerminalInputEvent,
    state: &mut state::MissionControlState,
    terminal_area: ratatui::layout::Rect,
    autocomplete_candidates: &[state::AutocompleteCandidate],
) -> bool {
    let Some(command) =
        classify_prompt_key_burst_event(event, state, terminal_area, autocomplete_candidates)
    else {
        return false;
    };
    let (action, display) = command.into_parts();
    if let Some(display) = display {
        display_reducer::apply_display_command(display, state, autocomplete_candidates);
    }
    if let input::InputAction::InsertConnectProviderText(text) = action {
        state.insert_modal_field_text(&text.into_inner());
    }
    true
}

pub(crate) fn apply_display_command_for_test(
    command: input::DisplayCommand,
    state: &mut state::MissionControlState,
    autocomplete_candidates: &[state::AutocompleteCandidate],
) -> (bool, Option<String>) {
    let result = display_reducer::apply_display_command(command, state, autocomplete_candidates);
    (result.changed, result.copy)
}
