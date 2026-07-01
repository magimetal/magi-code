use super::{PICKER_MODAL, draw_modal_panel, picker_modal_list_area};
use crate::tui::{state::MissionControlState, theme::MATRIX_GREEN};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
};

pub(crate) fn subagents_modal_list_area(area: Rect) -> Option<Rect> {
    picker_modal_list_area(area, "Subagents", 2)
}

pub(in crate::tui::render) fn draw_subagents_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &MissionControlState,
) {
    let Some(modal_state) = &state.modals.subagents_modal else {
        return;
    };
    let Some(text_area) = draw_modal_panel(frame, area, "Subagents", PICKER_MODAL) else {
        return;
    };
    if text_area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new(super::super::hotkey_line(
            "[Tab] switch scope • [Up]/[Down] move • [Enter] toggle • [Esc] close",
            MATRIX_GREEN.muted(false),
        ))
        .style(MATRIX_GREEN.muted(false)),
        Rect::new(text_area.x, text_area.y, text_area.width, 1),
    );
    frame.render_widget(
        Paragraph::new(format!("Scope: {}", modal_state.scope_label)).style(MATRIX_GREEN.pane()),
        Rect::new(
            text_area.x,
            text_area.y.saturating_add(1),
            text_area.width,
            1,
        ),
    );
    let list_y = text_area.y.saturating_add(2);
    let list_height = text_area
        .y
        .saturating_add(text_area.height)
        .saturating_sub(list_y);
    if list_height == 0 {
        return;
    }
    if modal_state.rows.is_empty() {
        frame.render_widget(
            Paragraph::new("No subagent profiles discovered").style(MATRIX_GREEN.pane()),
            Rect::new(text_area.x, list_y, text_area.width, list_height),
        );
        return;
    }
    let visible = modal_state
        .rows
        .iter()
        .skip(modal_state.scroll)
        .take(list_height as usize)
        .map(|row| {
            let mark = if row.enabled { "[x]" } else { "[ ]" };
            let label = if row.description.is_empty() {
                format!("{mark} {}", row.id)
            } else {
                format!("{mark} {} — {}", row.id, row.description)
            };
            ListItem::new(Line::from(vec![Span::raw(label)]))
        })
        .collect::<Vec<_>>();
    let mut list_state = ListState::default().with_selected(Some(
        modal_state.selected.saturating_sub(modal_state.scroll),
    ));
    frame.render_stateful_widget(
        List::new(visible)
            .style(MATRIX_GREEN.pane())
            .highlight_style(MATRIX_GREEN.selection())
            .highlight_symbol("> "),
        Rect::new(text_area.x, list_y, text_area.width, list_height),
        &mut list_state,
    );
}
