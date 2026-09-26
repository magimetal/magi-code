use super::*;

pub(crate) fn drain_tui_events(
    receiver: &Receiver<TuiEvent>,
    state: &mut state::MissionControlState,
) -> DrainResult {
    let mut result = DrainResult::default();
    while let Ok(event) = receiver.try_recv() {
        apply_tui_event_to_state(state, event, &mut result);
    }
    result
}

pub(crate) fn drain_tui_events_budgeted(
    receiver: &Receiver<TuiEvent>,
    state: &mut state::MissionControlState,
    budget: DrainBudget,
) -> DrainOutcome {
    drain_tui_events_budgeted_from(receiver, state, budget, 0, Instant::now(), Instant::now)
}
