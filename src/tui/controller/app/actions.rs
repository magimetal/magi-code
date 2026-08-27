use super::super::*;

pub(super) enum AppControlFlow {
    Continue,
    Exit,
}

pub(super) struct ActionContext<'a> {
    pub(super) receiver: &'a Receiver<TuiEvent>,
    pub(super) autocomplete_candidates: &'a mut Vec<state::AutocompleteCandidate>,
    pub(super) clipboard: &'a mut dyn input::clipboard::ClipboardWriter,
    pub(super) last_area: ratatui::layout::Rect,
}
