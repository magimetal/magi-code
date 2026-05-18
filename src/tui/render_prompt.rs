use super::render::{overlay_block, pane_text_area, render_overlay_fill_horizontal, themed_block};
use crate::tui::{
    state::{MissionControlState, MAX_AUTOCOMPLETE_VISIBLE_ROWS, PROMPT_CURSOR_GLYPH},
    theme::MATRIX_GREEN,
};
use ratatui::{
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
    Frame,
};

pub(super) fn draw_prompt(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let block = themed_block("Prompt", state.focus_input)
        .title(
            Line::styled(
                "Enter submit - Shift-Enter newline",
                MATRIX_GREEN.title(state.focus_input),
            )
            .alignment(Alignment::Right),
        )
        .title_bottom(
            Line::styled(
                prompt_metadata_title(state),
                MATRIX_GREEN.muted(state.focus_input),
            )
            .alignment(Alignment::Right),
        );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    let visible_rows = text_area.height.max(1);
    let wrap_width = text_area.width.max(1);
    let input = Paragraph::new(prompt_lines(state))
        .style(MATRIX_GREEN.pane())
        .wrap(Wrap { trim: false })
        .scroll((state.prompt_render_scroll(visible_rows, wrap_width), 0));
    frame.render_widget(input, text_area);
}

fn prompt_lines(state: &MissionControlState) -> Vec<Line<'static>> {
    let prompt_style = MATRIX_GREEN.pane();
    state
        .prompt_text()
        .split('\n')
        .map(|line| {
            if let Some(cursor) = line.find(PROMPT_CURSOR_GLYPH) {
                let (before, cursor_and_after) = line.split_at(cursor);
                let after = &cursor_and_after[PROMPT_CURSOR_GLYPH.len_utf8()..];
                Line::from(vec![
                    Span::styled(before.to_string(), prompt_style),
                    Span::styled(
                        PROMPT_CURSOR_GLYPH.to_string(),
                        MATRIX_GREEN.cursor(state.focus_input),
                    ),
                    Span::styled(after.to_string(), prompt_style),
                ])
            } else {
                Line::from(Span::styled(line.to_string(), prompt_style))
            }
        })
        .collect()
}

fn prompt_metadata_title(state: &MissionControlState) -> String {
    let provider = state.provider.trim();
    let model = state.model.trim();
    if provider.is_empty() && model.is_empty() {
        String::new()
    } else if provider.is_empty() {
        model.to_string()
    } else if model.is_empty() {
        provider.to_string()
    } else {
        format!("{provider} · {model}")
    }
}

pub(super) fn draw_autocomplete(
    frame: &mut Frame<'_>,
    terminal_area: Rect,
    prompt_area: Rect,
    state: &MissionControlState,
) {
    let Some(autocomplete) = &state.autocomplete else {
        return;
    };
    if autocomplete.candidates.is_empty() || terminal_area.width == 0 || terminal_area.height == 0 {
        return;
    }

    let visible_count = autocomplete
        .candidates
        .len()
        .min(MAX_AUTOCOMPLETE_VISIBLE_ROWS);
    let popup_height = (visible_count as u16)
        .saturating_add(2)
        .min(terminal_area.height);
    if popup_height == 0 {
        return;
    }
    let min_width = 24;
    let popup_width = prompt_area.width.max(min_width).min(terminal_area.width);
    let x = prompt_area.x.min(
        terminal_area
            .x
            .saturating_add(terminal_area.width.saturating_sub(popup_width)),
    );
    let y = if prompt_area.y.saturating_sub(terminal_area.y) >= popup_height {
        prompt_area.y.saturating_sub(popup_height)
    } else {
        prompt_area.y.saturating_add(prompt_area.height).min(
            terminal_area
                .y
                .saturating_add(terminal_area.height.saturating_sub(popup_height)),
        )
    };
    let area = Rect::new(x, y, popup_width, popup_height);

    let selected = autocomplete
        .selected
        .min(autocomplete.candidates.len().saturating_sub(1));
    let start = selected.saturating_add(1).saturating_sub(visible_count);
    let lines: Vec<Line<'_>> = autocomplete
        .candidates
        .iter()
        .enumerate()
        .skip(start)
        .take(visible_count)
        .map(|(index, candidate)| {
            let selected_style = index == selected;
            let base = if selected_style {
                MATRIX_GREEN.selection()
            } else {
                MATRIX_GREEN.panel_alt()
            };
            let name_style = if selected_style {
                MATRIX_GREEN.selection().add_modifier(Modifier::BOLD)
            } else {
                Style::new()
                    .fg(MATRIX_GREEN.green_bright)
                    .bg(MATRIX_GREEN.panel_alt)
                    .add_modifier(Modifier::BOLD)
            };
            let description_style = if selected_style {
                MATRIX_GREEN.selection()
            } else {
                Style::new()
                    .fg(MATRIX_GREEN.green_muted)
                    .bg(MATRIX_GREEN.panel_alt)
            };
            Line::from(vec![
                Span::styled(format!("/{:<12}", candidate.name), name_style),
                Span::styled(candidate.description.clone(), description_style),
                Span::styled(" ", base),
            ])
        })
        .collect();

    frame.render_widget(Clear, area);
    let block = overlay_block("Slash commands");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = render_overlay_fill_horizontal(frame, inner);
    frame.render_widget(
        Paragraph::new(lines).style(MATRIX_GREEN.panel_alt()),
        text_area,
    );
}
