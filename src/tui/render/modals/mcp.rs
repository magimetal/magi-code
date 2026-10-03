use super::{
    PICKER_MODAL, draw_modal_panel_with_hotkeys, picker_list_area, picker_modal_list_area,
    render_picker_list,
};
use crate::tui::state::MissionControlState;
use ratatui::{
    Frame,
    layout::Rect,
    text::Line,
    widgets::{ListItem, Paragraph},
};
pub(crate) fn mcp_modal_list_area(area: Rect) -> Option<Rect> {
    picker_modal_list_area(area, "MCP Servers", 1)
}
pub(in crate::tui::render) fn draw_mcp_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &MissionControlState,
) {
    let Some(m) = &state.modals.mcp_modal else {
        return;
    };
    let theme = state.theme;
    let Some(a) = draw_modal_panel_with_hotkeys(
        frame,
        area,
        "MCP Servers",
        PICKER_MODAL,
        theme,
        "[↑/↓] move • [Enter] toggle next launch",
        Some("[Esc] close"),
    ) else {
        return;
    };
    if a.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new("default: off").style(theme.muted(false)),
        Rect::new(a.x, a.y, a.width, 1),
    );
    let Some(list_area) = picker_list_area(a, 1) else {
        return;
    };
    if m.rows.is_empty() {
        frame.render_widget(
            Paragraph::new(vec![
                Line::from("No MCP servers configured."),
                Line::from("Add definitions to CONFIG_DIR/.mcp.json or cwd/.mcp.json"),
            ])
            .style(theme.pane()),
            list_area,
        );
        return;
    }
    let items = m
        .rows
        .iter()
        .map(|r| {
            ListItem::new(Line::from(format!(
                "{} {} ({})",
                if r.enabled { "[x]" } else { "[ ]" },
                r.name,
                r.kind
            )))
        })
        .collect::<Vec<_>>();
    render_picker_list(
        frame,
        list_area,
        items,
        m.selected,
        &state.scroll_views.mcp_modal,
        theme,
    );
}
