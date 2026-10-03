use super::*;

pub(crate) fn visible_scrollback_visual_lines(
    state: &MissionControlState,
    width: u16,
    visible_rows: u16,
    scrollback_rows: usize,
) -> VisibleTranscriptVisualLines {
    scrollback_visual_lines(state, width, visible_rows, scrollback_rows, false)
}
