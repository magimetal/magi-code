use super::render::{pane_text_area, themed_block};
use crate::{
    rendering::{render, DisplayLine, RenderInputKind},
    tui::{
        state::{transcript_entry_parts, MissionControlState},
        theme::MATRIX_GREEN,
    },
};
use ratatui::{
    layout::{Alignment, Rect},
    style::Modifier,
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
    Frame,
};

pub(super) fn draw_transcript(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let mut block = themed_block("Transcript", state.focus_input);
    if let Some(context_usage) = state.context_usage {
        block = block.title(
            Line::styled(
                context_usage_title(context_usage.current_tokens, context_usage.max_tokens),
                MATRIX_GREEN.title(state.focus_input),
            )
            .alignment(Alignment::Right),
        );
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    let visible_rows = text_area.height;
    let wrap_width = text_area.width.max(1);
    frame.render_widget(
        Paragraph::new(transcript_lines(state))
            .style(MATRIX_GREEN.pane())
            .wrap(Wrap { trim: false })
            .scroll((state.transcript_render_scroll(visible_rows, wrap_width), 0)),
        text_area,
    );
}

fn context_usage_title(current_tokens: usize, max_tokens: usize) -> String {
    match current_tokens.saturating_mul(100).checked_div(max_tokens) {
        Some(percent) => format!("ctx {current_tokens} / {max_tokens} · {percent}%"),
        None => format!("ctx {current_tokens}"),
    }
}

fn transcript_lines(state: &MissionControlState) -> Vec<Line<'static>> {
    if state.transcript.is_empty() {
        return vec![Line::from(Span::styled(
            "Transcript will appear here. Type a prompt below.",
            MATRIX_GREEN.dim(state.focus_input),
        ))];
    }

    let mut lines = Vec::new();
    for (index, entry) in state.transcript.iter().enumerate() {
        if index > 0 {
            lines.push(Line::from(""));
        }
        append_transcript_entry_lines(&mut lines, entry, state.focus_input);
    }
    lines
}

fn append_transcript_entry_lines(lines: &mut Vec<Line<'static>>, entry: &str, active: bool) {
    let Some((label, kind, body)) = transcript_entry_parts(entry) else {
        lines.extend(
            entry
                .split('\n')
                .map(|line| Line::from(Span::styled(line.to_string(), MATRIX_GREEN.pane()))),
        );
        return;
    };

    let label_style = if kind == "session" {
        MATRIX_GREEN.muted(active)
    } else {
        MATRIX_GREEN.accent(active).add_modifier(Modifier::BOLD)
    };
    lines.push(Line::from(Span::styled(label.to_string(), label_style)));

    let body = body.trim_end_matches('\n');
    if body.is_empty() {
        return;
    }
    if kind == "assistant" {
        lines.extend(
            render(body, RenderInputKind::Markdown)
                .into_iter()
                .map(|line| indent_display_line(line, "  ")),
        );
    } else {
        lines.extend(body.split('\n').map(|line| {
            Line::from(Span::styled(
                format!("  {line}"),
                if kind == "session" {
                    MATRIX_GREEN.muted(active)
                } else {
                    MATRIX_GREEN.pane()
                },
            ))
        }));
    }
}

fn indent_display_line(line: DisplayLine, indent: &'static str) -> Line<'static> {
    let mut spans = Vec::with_capacity(line.spans.len().saturating_add(1));
    spans.push(Span::styled(indent, MATRIX_GREEN.pane()));
    spans.extend(
        line.spans
            .into_iter()
            .map(|span| Span::styled(span.text, MATRIX_GREEN.display_role(span.role))),
    );
    Line::from(spans)
}
