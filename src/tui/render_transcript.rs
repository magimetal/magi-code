use super::{
    render::{pane_text_area, themed_block},
    transcript::TRANSCRIPT_TURN_SEPARATOR,
};
use crate::{
    rendering::{render, DisplayLine, RenderInputKind},
    tui::{
        state::{transcript_entry_parts, MissionControlState},
        theme::MATRIX_GREEN,
    },
};
use ratatui::{
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
    Frame,
};

pub(super) fn draw_transcript(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let mut block = themed_block("Transcript", state.focus_input);
    let inner = block.inner(area);
    let text_area = pane_text_area(inner);
    let visible_rows = text_area.height;
    let wrap_width = text_area.width.max(1);
    if let Some(context_usage) = state.context_usage {
        block = block.title(
            Line::styled(
                context_usage_title(context_usage.current_tokens, context_usage.max_tokens),
                MATRIX_GREEN.title(state.focus_input),
            )
            .alignment(Alignment::Right),
        );
    }
    if !state.status.is_empty() {
        block = block.title_bottom(Line::styled(
            state.status.clone(),
            MATRIX_GREEN.title(state.focus_input),
        ));
    }
    if let Some(scroll_label) = transcript_scroll_label(state, visible_rows, wrap_width) {
        block = block.title_bottom(
            Line::styled(scroll_label, MATRIX_GREEN.title(state.focus_input))
                .alignment(Alignment::Right),
        );
    }
    frame.render_widget(block, area);
    frame.render_widget(
        Paragraph::new(transcript_lines(state))
            .style(MATRIX_GREEN.pane())
            .wrap(Wrap { trim: false })
            .scroll((state.transcript_render_scroll(visible_rows, wrap_width), 0)),
        text_area,
    );
}

fn transcript_scroll_label(
    state: &MissionControlState,
    visible_rows: u16,
    wrap_width: u16,
) -> Option<String> {
    let overflow = state.transcript_scroll_overflow(visible_rows, wrap_width);
    if overflow == 0 {
        return None;
    }

    let scrollback = state.transcript_scroll.min(overflow);
    if scrollback == 0 {
        Some("latest".to_string())
    } else if scrollback == overflow {
        Some("top of scrollback".to_string())
    } else if wrap_width < 24 {
        Some(format!("↑ {scrollback}"))
    } else {
        Some(format!("{scrollback} lines above latest"))
    }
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
    let mut user_turn_seen = false;
    let active_assistant_index = state.active_assistant_transcript_index();
    for (index, entry) in state.transcript.iter().enumerate() {
        if index > 0 {
            lines.push(Line::from(""));
        }
        if transcript_entry_kind(entry) == Some("you") {
            if user_turn_seen {
                lines.push(transcript_turn_separator_line(state.focus_input));
            }
            user_turn_seen = true;
        }
        let label_override = active_assistant_index
            .filter(|active_index| *active_index == index)
            .map(|_| "✦ Assistant …");
        append_transcript_entry_lines(&mut lines, entry, state.focus_input, label_override);
    }
    lines
}

fn transcript_entry_kind(entry: &str) -> Option<&'static str> {
    transcript_entry_parts(entry).map(|(_, kind, _)| kind)
}

fn transcript_turn_separator_line(active: bool) -> Line<'static> {
    Line::from(Span::styled(
        TRANSCRIPT_TURN_SEPARATOR,
        MATRIX_GREEN.muted(active).add_modifier(Modifier::DIM),
    ))
}

fn append_transcript_entry_lines(
    lines: &mut Vec<Line<'static>>,
    entry: &str,
    active: bool,
    label_override: Option<&str>,
) {
    let Some((label, kind, body)) = transcript_entry_parts(entry) else {
        lines.extend(
            entry
                .split('\n')
                .map(|line| Line::from(Span::styled(line.to_string(), MATRIX_GREEN.pane()))),
        );
        return;
    };

    let label = label_override.unwrap_or(label);
    let label_style = match kind {
        "error" => MATRIX_GREEN.transcript_error_label(),
        "session" => MATRIX_GREEN.muted(active),
        _ => MATRIX_GREEN.accent(active).add_modifier(Modifier::BOLD),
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
        let body_style = transcript_body_style(kind);
        lines.extend(
            body.split('\n')
                .map(|line| Line::from(Span::styled(format!("  {line}"), body_style))),
        );
    }
}

fn transcript_body_style(kind: &str) -> Style {
    match kind {
        "you" => MATRIX_GREEN.transcript_user_body(),
        "tool" => MATRIX_GREEN.transcript_tool_body(),
        "error" => MATRIX_GREEN.transcript_error_body(),
        "session" => MATRIX_GREEN.transcript_session_body(),
        _ => MATRIX_GREEN.pane(),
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
