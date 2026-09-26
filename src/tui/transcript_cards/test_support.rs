use super::copy_mapping::visual_text_for_width;
use crate::tui::state::MissionControlState;

pub(crate) const CARD_LAYOUT_MIN_WIDTH: u16 = 48;

pub(crate) fn visual_text(state: &MissionControlState) -> String {
    visual_text_for_width(state, CARD_LAYOUT_MIN_WIDTH)
}
