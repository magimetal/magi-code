use super::*;

mod app;
mod app_support;
mod drain;
mod input_bridge;
mod pacing;

pub(crate) use app::*;
pub(crate) use app_support::*;
pub(crate) use drain::*;
pub(crate) use input_bridge::*;
pub(crate) use pacing::*;
#[cfg(test)]
pub(crate) fn apply_display_command_for_test(
    command: crate::tui::input::DisplayCommand,
    state: &mut crate::tui::state::MissionControlState,
    autocomplete_candidates: &[crate::tui::state::AutocompleteCandidate],
) -> (bool, Option<String>) {
    app::apply_display_command_for_test(command, state, autocomplete_candidates)
}
