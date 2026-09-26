use super::*;

pub(crate) fn take_project_span_visits_for_test() -> usize {
    PROJECT_SPAN_VISITS.with(|count| count.replace(0))
}

pub(crate) fn cached_card_ptr_for_test(
    state: &MissionControlState,
    entry_index: usize,
) -> *const TranscriptCard {
    Arc::as_ptr(&project_card_span(state, entry_index, next_forward_span(state, entry_index)).card)
}
