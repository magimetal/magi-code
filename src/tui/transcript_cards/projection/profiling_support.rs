use super::*;

pub(crate) fn reset_project_entry_count_for_profiling() {
    PROJECT_ENTRY_COUNT.with(|count| count.set(0));
}

pub(crate) fn project_entry_count_for_profiling() -> usize {
    PROJECT_ENTRY_COUNT.with(Cell::get)
}
