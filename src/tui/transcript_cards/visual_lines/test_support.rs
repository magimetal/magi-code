use super::*;
use std::cell::Cell;

thread_local! {
    pub(super) static VISUAL_BLOCK_REBUILDS: Cell<usize> = const { Cell::new(0) };
    pub(super) static VISUAL_ROW_MEASUREMENTS: Cell<usize> = const { Cell::new(0) };
}

pub(crate) fn reset_visual_cache_counters_for_test() {
    VISUAL_BLOCK_REBUILDS.with(|count| count.set(0));
    VISUAL_ROW_MEASUREMENTS.with(|count| count.set(0));
}

pub(crate) fn visual_block_rebuild_count_for_test() -> usize {
    VISUAL_BLOCK_REBUILDS.with(Cell::get)
}

pub(crate) fn visual_row_measurement_count_for_test() -> usize {
    VISUAL_ROW_MEASUREMENTS.with(Cell::get)
}

pub(crate) fn visual_block_width_count_for_test(state: &MissionControlState) -> usize {
    state.transcript_cache.borrow().visual_blocks.len()
}

pub(crate) fn visual_width_cache_presence_for_test(
    state: &MissionControlState,
    width: u16,
) -> [bool; 4] {
    let width = width.max(1);
    let cache = state.transcript_cache.borrow();
    [
        cache.visual_rows.contains_key(&width),
        cache.scrollbar_rows.contains_key(&width),
        cache.visual_lines.contains_key(&width),
        cache.visual_blocks.contains_key(&width),
    ]
}

pub(crate) fn visible_scrollback_visual_lines(
    state: &MissionControlState,
    width: u16,
    visible_rows: u16,
    scrollback_rows: usize,
) -> VisibleTranscriptVisualLines {
    scrollback_visual_lines(state, width, visible_rows, scrollback_rows, false)
}
