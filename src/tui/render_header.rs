use super::{
    input,
    render::{header_block, overlay_block, pane_text_area, render_overlay_fill},
};
use crate::tui::{state::MissionControlState, theme::MATRIX_GREEN};
use ratatui::{
    layout::{Alignment, Rect},
    style::Modifier,
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
    Frame,
};

pub(super) fn draw_header(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let focus = if state.focus_input {
        "prompt"
    } else {
        "activity"
    };
    let block = header_block(state.focus_input);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                "MAGI-CODE",
                MATRIX_GREEN.accent(true).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" · TAB focus: ", MATRIX_GREEN.muted(true)),
            Span::styled(focus, MATRIX_GREEN.accent(true)),
        ]))
        .style(MATRIX_GREEN.pane()),
        text_area,
    );
}

pub(super) fn draw_status(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            footer_left_text(state),
            MATRIX_GREEN.status_line(),
        )))
        .style(MATRIX_GREEN.status_line()),
        area,
    );
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            "F1 help",
            MATRIX_GREEN.status_line(),
        )))
        .style(MATRIX_GREEN.status_line())
        .alignment(Alignment::Right),
        area,
    );
}

fn footer_left_text(state: &MissionControlState) -> String {
    let mut parts = vec![
        format!("Sess: {}", state.footer_session),
        state.footer_cwd.clone(),
    ];
    if let Some(branch) = state
        .footer_git_branch
        .as_deref()
        .filter(|branch| !branch.is_empty())
    {
        parts.push(branch.to_string());
    }
    parts.join(" - ")
}

pub(super) fn draw_help(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    frame.render_widget(Clear, area);
    let block = overlay_block("Help");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = render_overlay_fill(frame, inner);
    let help_text = input::help_text();
    let scroll = state.help_render_scroll(text_area.height, text_area.width.max(1), &help_text);
    frame.render_widget(
        Paragraph::new(help_text)
            .style(MATRIX_GREEN.panel_alt())
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0)),
        text_area,
    );
}
