use crate::{
    output::redact_sensitive_text,
    rendering::{RenderInputKind, plain_projection, render},
};
use std::collections::{HashMap, VecDeque};
use unicode_width::UnicodeWidthChar;

const MAX_TRANSCRIPT_LINES: usize = 500;

pub(crate) const TRANSCRIPT_TURN_SEPARATOR: &str = "── user turn ──";

#[derive(Debug, Clone)]
pub(crate) struct CachedTranscriptEntry {
    pub(crate) entry: String,
    pub(crate) active: bool,
    pub(crate) label_override: Option<&'static str>,
    pub(crate) lines: Vec<ratatui::text::Line<'static>>,
}

#[derive(Debug, Default)]
pub(crate) struct TranscriptRenderCache {
    pub(crate) rendered_lines: Option<Vec<ratatui::text::Line<'static>>>,
    pub(crate) rendered_entries: Vec<Option<CachedTranscriptEntry>>,
    pub(crate) visual_text: Option<String>,
    pub(crate) visual_rows: HashMap<u16, usize>,
}

impl TranscriptRenderCache {
    pub(crate) fn clear(&mut self) {
        self.rendered_lines = None;
        self.visual_text = None;
        self.visual_rows.clear();
    }
}

pub(crate) fn push_transcript(transcript: &mut Vec<String>, line: String) {
    transcript.push(sanitize_preview(&line));
    truncate_transcript(transcript);
}

pub(crate) fn push_error_transcript(transcript: &mut Vec<String>, message: &str) {
    let message = compact_error_message(&sanitize_preview(message));
    if message.is_empty() {
        return;
    }

    let line = format!("error: {message}");
    if transcript.last().is_some_and(|last| last == &line) {
        return;
    }

    transcript.push(line);
    truncate_transcript(transcript);
}

fn compact_error_message(message: &str) -> String {
    message
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(3)
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(crate) fn append_assistant_delta(transcript: &mut Vec<String>, text: &str) {
    let text = sanitize_preview(text);
    if let Some(last) = transcript.last_mut()
        && last.starts_with("assistant: ")
    {
        last.push_str(&text);
        return;
    }
    transcript.push(format!("assistant: {text}"));
    truncate_transcript(transcript);
}

pub(crate) fn reconcile_assistant_text(transcript: &mut Vec<String>, text: &str) {
    let text = sanitize_preview(text);
    if text.is_empty() {
        return;
    }
    let final_line = format!("assistant: {text}");
    if let Some(last) = transcript.last_mut()
        && last.starts_with("assistant: ")
    {
        let streamed = last.trim_start_matches("assistant: ");
        if text.starts_with(streamed) || !streamed.ends_with(&text) {
            *last = final_line;
        }
        return;
    }
    transcript.push(final_line);
    truncate_transcript(transcript);
}

fn truncate_transcript(transcript: &mut Vec<String>) {
    if transcript.len() > MAX_TRANSCRIPT_LINES {
        let drain = transcript.len() - MAX_TRANSCRIPT_LINES;
        transcript.drain(0..drain);
    }
}

pub(crate) fn sanitize_preview(text: &str) -> String {
    redact_sensitive_text(strip_control_sequences(text).as_str())
}

fn strip_control_sequences(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            while let Some(next) = chars.peek().copied() {
                chars.next();
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else if ch.is_control() && ch != '\n' && ch != '\t' {
            continue;
        } else {
            out.push(ch);
        }
    }
    out
}

pub(crate) fn transcript_entry_parts(entry: &str) -> Option<(&'static str, &'static str, &str)> {
    if let Some(body) = entry.strip_prefix("you: ") {
        Some(("◇ You", "you", body))
    } else if let Some(body) = entry.strip_prefix("assistant: ") {
        Some(("✦ Assistant", "assistant", body))
    } else if let Some(body) = entry.strip_prefix("thinking: ") {
        Some(("✧ Thinking", "thinking", body))
    } else if let Some(body) = entry.strip_prefix("tool: ") {
        Some(("⚙ Tool", "tool", body))
    } else if let Some(body) = entry.strip_prefix("error: ") {
        Some(("! Error", "error", body))
    } else if let Some(body) = entry.strip_prefix("session: ") {
        Some(("· Session", "session", body))
    } else if let Some(body) = entry.strip_prefix("session · ") {
        Some(("· Session", "session", body))
    } else {
        None
    }
}

fn format_transcript_label_and_body(label: &str, body: &str) -> String {
    let body = body.trim_end_matches('\n');
    if body.is_empty() {
        return label.to_string();
    }

    let mut formatted = String::with_capacity(label.len() + body.len() + 4);
    formatted.push_str(label);
    for line in body.split('\n') {
        formatted.push('\n');
        formatted.push_str("  ");
        formatted.push_str(line);
    }
    formatted
}

pub(crate) fn transcript_entry_visual_text_with_label(
    entry: &str,
    label_override: Option<&str>,
) -> String {
    let Some((label, kind, body)) = transcript_entry_parts(entry) else {
        return entry.to_string();
    };
    let label = label_override.unwrap_or(label);
    let body = body.trim_end_matches('\n');
    if body.is_empty() {
        return label.to_string();
    }
    if kind != "assistant" {
        return format_transcript_label_and_body(label, body);
    }
    let rendered = render(body, RenderInputKind::Markdown);
    let body_text = plain_projection(&rendered);
    format_transcript_label_and_body(label, &body_text)
}

pub(crate) fn transcript_visual_text_with_active_assistant(
    entries: &[String],
    active_assistant_index: Option<usize>,
) -> String {
    let mut formatted = String::new();
    let mut user_turn_seen = false;
    for (index, entry) in entries.iter().enumerate() {
        if index > 0 {
            formatted.push_str("\n\n");
        }
        if matches!(transcript_entry_parts(entry), Some((_, "you", _))) {
            if user_turn_seen {
                formatted.push_str(TRANSCRIPT_TURN_SEPARATOR);
                formatted.push('\n');
            }
            user_turn_seen = true;
        }
        let label_override = active_assistant_index
            .filter(|active_index| *active_index == index)
            .map(|_| "✦ Assistant …");
        formatted.push_str(&transcript_entry_visual_text_with_label(
            entry,
            label_override,
        ));
    }
    formatted
}

pub(crate) fn ratatui_wrapped_visual_rows(text: &str, wrap_width: u16) -> usize {
    let wrap_width = usize::from(wrap_width.max(1));
    text.split('\n')
        .map(|line| ratatui_word_wrapped_line_rows(line, wrap_width))
        .sum()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct VisualRow {
    start: usize,
    end: usize,
    columns: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct VisualUnit {
    start: usize,
    end: usize,
    columns: usize,
}

pub(crate) fn text_position_for_visual_cell(
    text: &str,
    row: usize,
    column: usize,
    wrap_width: u16,
) -> Option<crate::tui::input::selection::TextPosition> {
    let rows = visual_row_ranges(text, wrap_width);
    let selected = rows.get(row).or_else(|| rows.last())?;
    let byte = byte_index_for_row_column(text, *selected, column);
    Some(crate::tui::input::selection::TextPosition::new(
        byte, row, column,
    ))
}

fn visual_row_ranges(text: &str, wrap_width: u16) -> Vec<VisualRow> {
    let wrap_width = usize::from(wrap_width.max(1));
    let mut rows = Vec::new();
    let mut line_start = 0usize;
    let mut saw = false;
    for segment in text.split_inclusive('\n') {
        saw = true;
        let line = segment.strip_suffix('\n').unwrap_or(segment);
        push_visual_line_rows(
            text,
            line_start,
            line_start + line.len(),
            wrap_width,
            &mut rows,
        );
        line_start += segment.len();
        if segment.ends_with('\n') && line_start == text.len() {
            rows.push(VisualRow {
                start: line_start,
                end: line_start,
                columns: 0,
            });
        }
    }
    if !saw {
        rows.push(VisualRow {
            start: 0,
            end: 0,
            columns: 0,
        });
    } else if line_start < text.len() {
        push_visual_line_rows(text, line_start, text.len(), wrap_width, &mut rows);
    }
    rows
}

fn push_visual_line_rows(
    text: &str,
    line_start: usize,
    line_end: usize,
    wrap_width: usize,
    rows: &mut Vec<VisualRow>,
) {
    if line_start == line_end {
        rows.push(VisualRow {
            start: line_start,
            end: line_end,
            columns: 0,
        });
        return;
    }

    let mut line_width = 0usize;
    let mut word_width = 0usize;
    let mut whitespace_width = 0usize;
    let mut pending_line: Vec<VisualUnit> = Vec::new();
    let mut pending_word: Vec<VisualUnit> = Vec::new();
    let mut pending_whitespace: VecDeque<VisualUnit> = VecDeque::new();
    let mut non_whitespace_previous = false;

    for (offset, ch) in text[line_start..line_end].char_indices() {
        let start = line_start + offset;
        let unit = VisualUnit {
            start,
            end: start + ch.len_utf8(),
            columns: char_display_width(ch),
        };
        if unit.columns > wrap_width {
            continue;
        }

        let is_whitespace = ch.is_whitespace();
        let word_found = non_whitespace_previous && is_whitespace;
        let untrimmed_overflow = pending_line.is_empty()
            && word_width
                .saturating_add(whitespace_width)
                .saturating_add(unit.columns)
                > wrap_width;

        if word_found || untrimmed_overflow {
            line_width = line_width.saturating_add(whitespace_width);
            pending_line.extend(pending_whitespace.drain(..));
            whitespace_width = 0;
            line_width = line_width.saturating_add(word_width);
            pending_line.append(&mut pending_word);
            word_width = 0;
        }

        let line_full = line_width >= wrap_width;
        let pending_word_overflow = unit.columns > 0
            && line_width
                .saturating_add(whitespace_width)
                .saturating_add(word_width)
                >= wrap_width;

        if line_full || pending_word_overflow {
            push_units_as_row(&pending_line, rows);
            let mut remaining_width = wrap_width.saturating_sub(line_width);
            pending_line.clear();
            line_width = 0;

            while let Some(front) = pending_whitespace.front().copied() {
                if front.columns > remaining_width {
                    break;
                }
                whitespace_width = whitespace_width.saturating_sub(front.columns);
                remaining_width = remaining_width.saturating_sub(front.columns);
                pending_whitespace.pop_front();
            }

            if is_whitespace && pending_whitespace.is_empty() {
                non_whitespace_previous = false;
                continue;
            }
        }

        if is_whitespace {
            whitespace_width = whitespace_width.saturating_add(unit.columns);
            pending_whitespace.push_back(unit);
        } else {
            word_width = word_width.saturating_add(unit.columns);
            pending_word.push(unit);
        }
        non_whitespace_previous = !is_whitespace;
    }

    pending_line.extend(pending_whitespace);
    pending_line.extend(pending_word);
    if pending_line.is_empty() {
        rows.push(VisualRow {
            start: line_start,
            end: line_end,
            columns: 0,
        });
    } else {
        push_units_as_row(&pending_line, rows);
    }
}

fn push_units_as_row(units: &[VisualUnit], rows: &mut Vec<VisualRow>) {
    if let (Some(first), Some(last)) = (units.first(), units.last()) {
        rows.push(VisualRow {
            start: first.start,
            end: last.end,
            columns: units.iter().map(|unit| unit.columns).sum(),
        });
    }
}

fn byte_index_for_row_column(text: &str, row: VisualRow, column: usize) -> usize {
    let target = column.min(row.columns);
    if target == 0 {
        return row.start;
    }
    let mut width = 0usize;
    for (offset, ch) in text[row.start..row.end].char_indices() {
        let next_width = width.saturating_add(char_display_width(ch));
        if next_width > target {
            return row.start + offset;
        }
        width = next_width;
        if width == target {
            return row.start + offset + ch.len_utf8();
        }
    }
    row.end
}

fn ratatui_word_wrapped_line_rows(line: &str, wrap_width: usize) -> usize {
    let mut rows = 0usize;
    let mut line_width = 0usize;
    let mut word_width = 0usize;
    let mut whitespace_width = 0usize;
    let mut pending_line_has_content = false;
    let mut pending_word_has_content = false;
    let mut pending_whitespace = VecDeque::new();
    let mut non_whitespace_previous = false;

    for ch in line.chars() {
        let is_whitespace = ch.is_whitespace();
        let symbol_width = char_display_width(ch);
        if symbol_width > wrap_width {
            continue;
        }

        let word_found = non_whitespace_previous && is_whitespace;
        let untrimmed_overflow = !pending_line_has_content
            && word_width
                .saturating_add(whitespace_width)
                .saturating_add(symbol_width)
                > wrap_width;

        if word_found || untrimmed_overflow {
            line_width = line_width.saturating_add(whitespace_width);
            pending_line_has_content |= whitespace_width > 0;
            line_width = line_width.saturating_add(word_width);
            pending_line_has_content |= pending_word_has_content;
            pending_whitespace.clear();
            whitespace_width = 0;
            word_width = 0;
            pending_word_has_content = false;
        }

        let line_full = line_width >= wrap_width;
        let pending_word_overflow = symbol_width > 0
            && line_width
                .saturating_add(whitespace_width)
                .saturating_add(word_width)
                >= wrap_width;

        if line_full || pending_word_overflow {
            rows = rows.saturating_add(1);
            let mut remaining_width = wrap_width.saturating_sub(line_width);
            line_width = 0;
            pending_line_has_content = false;

            while let Some(width) = pending_whitespace.front().copied() {
                if width > remaining_width {
                    break;
                }
                whitespace_width = whitespace_width.saturating_sub(width);
                remaining_width = remaining_width.saturating_sub(width);
                pending_whitespace.pop_front();
            }

            if is_whitespace && pending_whitespace.is_empty() {
                non_whitespace_previous = false;
                continue;
            }
        }

        if is_whitespace {
            whitespace_width = whitespace_width.saturating_add(symbol_width);
            pending_whitespace.push_back(symbol_width);
        } else {
            word_width = word_width.saturating_add(symbol_width);
            pending_word_has_content = true;
        }

        non_whitespace_previous = !is_whitespace;
    }

    let has_remaining =
        pending_line_has_content || pending_word_has_content || whitespace_width > 0;
    if has_remaining {
        rows = rows.saturating_add(1);
    }
    rows.max(1)
}

fn char_display_width(ch: char) -> usize {
    UnicodeWidthChar::width(ch).unwrap_or(0)
}

pub(crate) fn usize_to_u16_saturating(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}
