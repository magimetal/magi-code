use super::*;

pub(crate) use super::span_cache::test_support::{
    cached_card_ptr_for_test, take_project_span_visits_for_test,
};

pub(crate) fn reset_project_entry_count_for_test() {
    PROJECT_ENTRY_COUNT.with(|count| count.set(0));
}

pub(crate) fn project_entry_count_for_test() -> usize {
    PROJECT_ENTRY_COUNT.with(Cell::get)
}
