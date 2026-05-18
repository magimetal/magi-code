use crate::{
    output::redact_sensitive_text,
    rendering::{plain_projection, render, RenderInputKind},
};
use std::collections::VecDeque;
use unicode_width::UnicodeWidthChar;

const MAX_TRANSCRIPT_LINES: usize = 500;

pub(crate) const TRANSCRIPT_TURN_SEPARATOR: &str = "── user turn ──";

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
    if let Some(last) = transcript.last_mut() {
        if last.starts_with("assistant: ") {
            last.push_str(&text);
            return;
        }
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
    if let Some(last) = transcript.last_mut() {
        if last.starts_with("assistant: ") {
            let streamed = last.trim_start_matches("assistant: ");
            if text.starts_with(streamed) || !streamed.ends_with(&text) {
                *last = final_line;
            }
            return;
        }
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
