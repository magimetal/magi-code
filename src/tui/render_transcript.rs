use super::{
    render::{padded_title_text, pane_text_area, themed_block},
    transcript::TRANSCRIPT_TURN_SEPARATOR,
};
use crate::{
    rendering::{DisplayLine, RenderInputKind, render},
    tui::{
        layout::TuiPane,
        state::{CachedTranscriptEntry, MissionControlState, transcript_entry_parts},
        theme::MATRIX_GREEN,
    },
};
const STREAMING_ASSISTANT_MARKDOWN_PREVIEW_BYTES: usize = 24 * 1024;
const STREAMING_ASSISTANT_MARKDOWN_PREVIEW_LINES: usize = 240;
const STREAMING_ASSISTANT_PREVIEW_MARKER: &str =
    "[… streaming preview truncated; final message will render fully …]";

use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

pub(super) fn draw_transcript(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let mut block = themed_block("", state.is_transcript_focused()).title(transcript_title(state));
    let inner = block.inner(area);
    let text_area = pane_text_area(inner);
    let visible_rows = text_area.height;
    let wrap_width = text_area.width.max(1);
    if let Some(context_usage) = state.context_usage {
        block = block.title(
            padded_title_text(
                context_usage_title(context_usage.current_tokens, context_usage.max_tokens),
                MATRIX_GREEN.title(state.is_transcript_focused()),
            )
            .alignment(Alignment::Right),
        );
    }
    if let Some(status_title) = transcript_status_title(state) {
        block = block.title_bottom(status_title);
    }
    if let Some(scroll_label) = transcript_scroll_label(state, visible_rows, wrap_width) {
        block = block.title_bottom(
            padded_title_text(
                scroll_label,
                MATRIX_GREEN.title(state.is_transcript_focused()),
            )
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

fn transcript_title(state: &MissionControlState) -> Line<'static> {
    let title_style = MATRIX_GREEN.title(state.is_transcript_focused());
    let Some(prompt) = state.running_prompt_text() else {
        return padded_title_text("Transcript (Alt-1)", title_style);
    };
    let prompt = elide_border_prompt(prompt, 80);
    let mut spans = vec![Span::styled(
        " Transcript (Alt-1) · ".to_string(),
        title_style,
    )];
    spans.push(Span::styled(
        prompt,
        MATRIX_GREEN.accent(state.is_transcript_focused()),
    ));
    spans.push(Span::styled(" ".to_string(), title_style));
    Line::from(spans)
}

fn transcript_status_title(state: &MissionControlState) -> Option<Line<'static>> {
    if state.status.is_empty() && !state.running_prompt_cancelable() {
        return None;
    }

    let title_style = MATRIX_GREEN.title(state.is_transcript_focused());
    let hint_style = Style::new()
        .fg(MATRIX_GREEN.green_dim)
        .bg(MATRIX_GREEN.background)
        .remove_modifier(Modifier::BOLD);
    let mut spans = Vec::new();
    spans.push(Span::styled(" ".to_string(), title_style));
    if !state.status.is_empty() {
        spans.push(Span::styled(state.status.clone(), title_style));
    }
    if state.running_prompt_cancelable() {
        spans.push(Span::styled(" (alt-c to cancel)".to_string(), hint_style));
    }
    spans.push(Span::styled(" ".to_string(), title_style));
    Some(Line::from(spans))
}

fn elide_border_prompt(prompt: &str, max_chars: usize) -> String {
    let sanitized = super::transcript::sanitize_preview(prompt);
    let compact = sanitized.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = compact.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{truncated}…")
    } else {
        truncated
    }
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
    state.cached_transcript_lines()
}

pub(super) fn cached_transcript_lines(state: &MissionControlState) -> Vec<Line<'static>> {
    if state.transcript.is_empty() {
        state.transcript_cache.borrow_mut().rendered_entries.clear();
        return vec![Line::from(Span::styled(
            "Transcript will appear here. Type a prompt below.",
            MATRIX_GREEN.dim(state.is_transcript_focused()),
        ))];
    }

    let mut lines = Vec::new();
    let mut user_turn_seen = false;
    let active_assistant_index = state.active_assistant_transcript_index();
    let mut cache = state.transcript_cache.borrow_mut();
    cache
        .rendered_entries
        .resize_with(state.transcript.len(), || None);
    cache.rendered_entries.truncate(state.transcript.len());

    for (index, entry) in state.transcript.iter().enumerate() {
        if index > 0 {
            lines.push(Line::from(""));
        }
        if transcript_entry_kind(entry) == Some("you") {
            if user_turn_seen {
                lines.push(transcript_turn_separator_line(
                    state.is_transcript_focused(),
                ));
            }
            user_turn_seen = true;
        }
        let label_override = active_assistant_index
            .filter(|active_index| *active_index == index)
            .map(|_| "✦ Assistant …");
        let cached = cache.rendered_entries[index]
            .as_ref()
            .filter(|cached| {
                cached.entry == *entry
                    && cached.active == state.is_transcript_focused()
                    && cached.label_override == label_override
            })
            .map(|cached| cached.lines.clone());
        let entry_lines = cached.unwrap_or_else(|| {
            let mut entry_lines = Vec::new();
            append_transcript_entry_lines(
                &mut entry_lines,
                entry,
                state.is_transcript_focused(),
                label_override,
            );
            cache.rendered_entries[index] = Some(CachedTranscriptEntry {
                entry: entry.clone(),
                active: state.is_transcript_focused(),
                label_override,
                lines: entry_lines.clone(),
            });
            entry_lines
        });
        lines.extend(entry_lines);
    }
    lines
}

pub(super) fn uncached_transcript_lines(state: &MissionControlState) -> Vec<Line<'static>> {
    if let Some(selection) = state
        .selection
        .as_ref()
        .filter(|selection| selection.pane == TuiPane::Transcript)
        .and_then(|selection| selection.byte_range())
    {
        let text = state.transcript_visual_text();
        let base = if state.transcript.is_empty() {
            MATRIX_GREEN.dim(state.is_transcript_focused())
        } else {
            MATRIX_GREEN.pane()
        };
        return lines_with_selection(&text, Some(selection), base);
    }

    if state.transcript.is_empty() {
        return vec![Line::from(Span::styled(
            "Transcript will appear here. Type a prompt below.",
            MATRIX_GREEN.dim(state.is_transcript_focused()),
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
                lines.push(transcript_turn_separator_line(
                    state.is_transcript_focused(),
                ));
            }
            user_turn_seen = true;
        }
        let label_override = active_assistant_index
            .filter(|active_index| *active_index == index)
            .map(|_| "✦ Assistant …");
        append_transcript_entry_lines(
            &mut lines,
            entry,
            state.is_transcript_focused(),
            label_override,
        );
    }
    lines
}

fn lines_with_selection(
    text: &str,
    selection: Option<(usize, usize)>,
    base_style: Style,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut line_start = 0usize;
    for segment in text.split_inclusive('\n') {
        let line = segment.strip_suffix('\n').unwrap_or(segment);
        lines.push(line_with_selection(line, line_start, selection, base_style));
        line_start += segment.len();
    }
    if text.is_empty() || text.ends_with('\n') {
        lines.push(line_with_selection("", text.len(), selection, base_style));
    }
    lines
}

fn line_with_selection(
    line: &str,
    line_start: usize,
    selection: Option<(usize, usize)>,
    base_style: Style,
) -> Line<'static> {
    let line_end = line_start + line.len();
    let Some((sel_start, sel_end)) = selection else {
        return Line::from(Span::styled(line.to_string(), base_style));
    };
    let start = sel_start.clamp(line_start, line_end);
    let end = sel_end.clamp(line_start, line_end);
    if start >= end {
        return Line::from(Span::styled(line.to_string(), base_style));
    }
    let mut spans = Vec::new();
    if line_start < start {
        spans.push(Span::styled(
            line[..start - line_start].to_string(),
            base_style,
        ));
    }
    spans.push(Span::styled(
        line[start - line_start..end - line_start].to_string(),
        MATRIX_GREEN.selection(),
    ));
    if end < line_end {
        spans.push(Span::styled(
            line[end - line_start..].to_string(),
            base_style,
        ));
    }
    Line::from(spans)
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
        let body = streaming_assistant_render_body(body, label_override.is_some());
        lines.extend(
            render(&body, RenderInputKind::Markdown)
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

fn streaming_assistant_render_body(body: &str, streaming: bool) -> std::borrow::Cow<'_, str> {
    if !streaming
        || (body.len() <= STREAMING_ASSISTANT_MARKDOWN_PREVIEW_BYTES
            && body.lines().count() <= STREAMING_ASSISTANT_MARKDOWN_PREVIEW_LINES)
    {
        return std::borrow::Cow::Borrowed(body);
    }

    let suffix = utf8_suffix(body, STREAMING_ASSISTANT_MARKDOWN_PREVIEW_BYTES);
    let recent = suffix
        .lines()
        .rev()
        .take(STREAMING_ASSISTANT_MARKDOWN_PREVIEW_LINES)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n");
    std::borrow::Cow::Owned(format!("{STREAMING_ASSISTANT_PREVIEW_MARKER}\n{recent}"))
}

fn utf8_suffix(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut start = text.len().saturating_sub(max_bytes);
    while start < text.len() && !text.is_char_boundary(start) {
        start = start.saturating_add(1);
    }
    &text[start..]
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

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, style::Modifier};

    fn line_text(lines: &[Line<'static>]) -> String {
        lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn streaming_large_assistant_uses_bounded_preview_until_complete() {
        let large = format!(
            "old-start\n{}\nrecent-end",
            "middle line\n".repeat(STREAMING_ASSISTANT_MARKDOWN_PREVIEW_LINES + 20)
        );
        let mut state = MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::AssistantDelta {
            text: large.clone(),
        });

        let streaming = line_text(&uncached_transcript_lines(&state));
        assert!(streaming.contains(STREAMING_ASSISTANT_PREVIEW_MARKER));
        assert!(streaming.contains("recent-end"));
        assert!(!streaming.contains("old-start"));

        state.apply_output_event(&crate::output::OutputEvent::AssistantComplete { text: large });
        let complete = line_text(&uncached_transcript_lines(&state));
        assert!(!complete.contains(STREAMING_ASSISTANT_PREVIEW_MARKER));
        assert!(complete.contains("old-start"));
        assert!(complete.contains("recent-end"));
    }

    #[test]
    fn transcript_title_shows_running_prompt_without_cancel_hint() {
        let mut state = MissionControlState::default();
        state.start_running_prompt("inspect\nrepo".to_string());

        let title = transcript_title(&state);
        let text = title
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>();

        assert!(text.contains("Transcript (Alt-1) · inspect repo"));
        assert!(!text.contains("(alt-c to cancel)"));
    }

    #[test]
    fn transcript_bottom_status_shows_cancel_hint_when_cancelable() {
        let mut state = MissionControlState {
            status: "running prompt…".to_string(),
            ..Default::default()
        };
        state.start_running_prompt("inspect".to_string());

        let status = transcript_status_title(&state).expect("bottom status");
        let text = status
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>();

        assert!(text.contains("running prompt…"));
        assert!(text.contains("(alt-c to cancel)"));
        let hint = status
            .spans
            .iter()
            .find(|span| span.content.as_ref() == " (alt-c to cancel)")
            .expect("hint span");
        assert_eq!(hint.style.fg, Some(MATRIX_GREEN.green_dim));
        assert!(!hint.style.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn transcript_bottom_status_hides_hint_when_canceling_or_idle() {
        let state = MissionControlState::default();
        let idle = transcript_title(&state)
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>();
        assert_eq!(idle, " Transcript (Alt-1) ");

        let mut state = MissionControlState {
            status: "running prompt…".to_string(),
            ..Default::default()
        };
        state.start_running_prompt("inspect".to_string());
        state.request_running_prompt_cancel();
        let canceling = transcript_status_title(&state)
            .expect("bottom status")
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>();
        assert!(canceling.contains("running prompt…"));
        assert!(!canceling.contains("alt-c to cancel"));
    }

    #[test]
    fn draw_transcript_places_cancel_hint_on_bottom_status_border() {
        let mut state = MissionControlState {
            status: "running prompt…".to_string(),
            ..Default::default()
        };
        state.start_running_prompt("inspect".to_string());
        let backend = TestBackend::new(80, 12);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        let area = Rect::new(0, 0, 80, 8);

        terminal
            .draw(|frame| draw_transcript(frame, area, &state))
            .unwrap();

        let buffer = terminal.backend().buffer();
        let title = find_text(buffer, "Transcript (Alt-1) · inspect").expect("top title");
        let status = find_text(buffer, "running prompt…").expect("bottom status");
        let hint = find_text(buffer, "(alt-c to cancel)").expect("bottom hint");

        assert_eq!(title.1, area.y);
        assert_eq!(status.1, area.y + area.height - 1);
        assert_eq!(hint.1, area.y + area.height - 1);
        assert!(hint.0 > status.0);
        assert_eq!(buffer[hint].fg, MATRIX_GREEN.green_dim);
        assert!(!buffer[hint].modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn border_prompt_is_sanitized_and_elided() {
        let prompt = format!("first\n{}", "x".repeat(100));
        let elided = elide_border_prompt(&prompt, 12);

        assert_eq!(elided, "first xxxxxx…");
        assert!(!elided.contains('\n'));
    }

    fn find_text(buffer: &ratatui::buffer::Buffer, needle: &str) -> Option<(u16, u16)> {
        let width = buffer.area.width;
        let height = buffer.area.height;
        for y in 0..height {
            let row = (0..width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>();
            if let Some(index) = row.find(needle) {
                return Some((index as u16, y));
            }
        }
        None
    }
}
