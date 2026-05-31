use super::{hotkey_line, hotkey_span, padded_title_text, pane_text_area, themed_block};
use crate::{
    rendering::{DisplayLine, RenderInputKind, render},
    tui::{
        effects::TuiEffectFrame,
        layout::TuiPane,
        state::{CachedTranscriptEntry, MissionControlState, transcript_entry_parts},
        theme::MATRIX_GREEN,
        transcript::TRANSCRIPT_TURN_SEPARATOR,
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

const MIN_ASSISTANT_REVEAL_WIDTH: u16 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct AssistantRevealIdentity {
    pub(crate) entry_index: usize,
    pub(crate) content_marker: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AssistantRevealTarget {
    pub(crate) identity: AssistantRevealIdentity,
    pub(crate) area: Rect,
}

pub(super) fn draw_transcript(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &MissionControlState,
    effects: TuiEffectFrame,
) {
    let mut block = themed_block("", state.is_transcript_focused()).title(transcript_title(state));
    let inner = block.inner(area);
    let text_area = pane_text_area(inner);
    let visible_rows = text_area.height;
    let wrap_width = text_area.width.max(1);
    if let Some(context_usage) = state.context_usage {
        block = block.title(
            padded_title_text(
                context_usage_title(
                    context_usage.current_tokens,
                    context_usage.max_tokens,
                    context_usage.reasoning_tokens,
                ),
                MATRIX_GREEN.title(state.is_transcript_focused()),
            )
            .alignment(Alignment::Right),
        );
    }
    if let Some(status_title) = transcript_status_title(state, effects.running_status) {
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
    hotkey_line(
        " Transcript [Alt-1] ",
        MATRIX_GREEN.title(state.is_transcript_focused()),
    )
}

fn transcript_status_title(
    state: &MissionControlState,
    running_status: Option<&'static str>,
) -> Option<Line<'static>> {
    if state.status.is_empty() && !state.running_prompt_cancelable() && running_status.is_none() {
        return None;
    }

    let title_style = MATRIX_GREEN.title(state.is_transcript_focused());
    let hint_text_style = title_style;
    let mut spans = Vec::new();
    spans.push(Span::styled(" ".to_string(), title_style));
    if let Some(running_status) = running_status {
        spans.push(Span::styled(
            format!("{running_status} "),
            MATRIX_GREEN.accent(state.is_transcript_focused()),
        ));
    }
    if !state.status.is_empty() {
        spans.push(Span::styled(state.status.clone(), title_style));
    }
    if state.running_prompt_cancelable() {
        spans.push(Span::styled(" ".to_string(), hint_text_style));
        spans.push(hotkey_span("[Alt-C]"));
        spans.push(Span::styled(" to cancel".to_string(), hint_text_style));
    }
    spans.push(Span::styled(" ".to_string(), title_style));
    Some(Line::from(spans))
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

fn context_usage_title(
    current_tokens: usize,
    max_tokens: usize,
    reasoning_tokens: Option<usize>,
) -> String {
    let mut title = match current_tokens.saturating_mul(100).checked_div(max_tokens) {
        Some(percent) => format!("ctx {current_tokens} / {max_tokens} · {percent}%"),
        None => format!("ctx {current_tokens}"),
    };
    if let Some(reasoning_tokens) = reasoning_tokens {
        title.push_str(&format!(" · thinking {reasoning_tokens}"));
    }
    title
}

fn transcript_lines(state: &MissionControlState) -> Vec<Line<'static>> {
    state.cached_transcript_lines()
}

pub(crate) fn assistant_reveal_target_area(
    transcript_area: Rect,
    state: &MissionControlState,
) -> Option<AssistantRevealTarget> {
    if state.assistant_streaming || state.selection.is_some() {
        return None;
    }
    let text_area = super::content_text_area_for_pane(TuiPane::Transcript, transcript_area);
    if text_area.width < MIN_ASSISTANT_REVEAL_WIDTH || text_area.height == 0 {
        return None;
    }
    let entry_index = latest_completed_assistant_entry_index(state)?;
    let entry = state.transcript.get(entry_index)?;
    let lines = state.cached_transcript_lines();
    let range = transcript_entry_logical_line_range(state, entry_index)?;
    if range.entry_line_count == 0 {
        return None;
    }

    let identity = AssistantRevealIdentity {
        entry_index,
        content_marker: stable_content_marker(entry),
    };
    let render_scroll =
        usize::from(state.transcript_render_scroll(text_area.height, text_area.width));
    let visible_end = render_scroll.saturating_add(usize::from(text_area.height));
    let body_range = (range.start.saturating_add(1), range.end);
    visible_rect_for_logical_range(&lines, body_range, render_scroll, visible_end, text_area)
        .or_else(|| {
            visible_rect_for_logical_range(
                &lines,
                (range.start, range.start.saturating_add(1)),
                render_scroll,
                visible_end,
                text_area,
            )
        })
        .map(|area| AssistantRevealTarget { identity, area })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TranscriptEntryLineRange {
    start: usize,
    end: usize,
    entry_line_count: usize,
}

fn latest_completed_assistant_entry_index(state: &MissionControlState) -> Option<usize> {
    state.transcript.iter().rposition(|entry| {
        transcript_entry_parts(entry)
            .is_some_and(|(_, kind, body)| kind == "assistant" && !body.trim().is_empty())
    })
}

fn transcript_entry_logical_line_range(
    state: &MissionControlState,
    target_index: usize,
) -> Option<TranscriptEntryLineRange> {
    let mut start = 0usize;
    let mut user_turn_seen = false;
    let active_assistant_index = state.active_assistant_transcript_index();
    let mut cache = state.transcript_cache.borrow_mut();
    cache
        .rendered_entries
        .resize_with(state.transcript.len(), || None);
    cache.rendered_entries.truncate(state.transcript.len());

    for (index, entry) in state.transcript.iter().enumerate() {
        if index > 0 {
            start = start.saturating_add(1);
        }
        if transcript_entry_kind(entry) == Some("you") {
            if user_turn_seen {
                start = start.saturating_add(1);
            }
            user_turn_seen = true;
        }
        let label_override = active_assistant_index
            .filter(|active_index| *active_index == index)
            .map(|_| "✦ Assistant …");
        let entry_line_count = cache.rendered_entries[index]
            .as_ref()
            .filter(|cached| {
                cached.entry == *entry
                    && cached.active == state.is_transcript_focused()
                    && cached.label_override == label_override
            })
            .map(|cached| cached.lines.len())
            .unwrap_or_else(|| {
                let mut entry_lines = Vec::new();
                append_transcript_entry_lines(
                    &mut entry_lines,
                    entry,
                    state.is_transcript_focused(),
                    label_override,
                );
                let len = entry_lines.len();
                cache.rendered_entries[index] = Some(CachedTranscriptEntry {
                    entry: entry.clone(),
                    active: state.is_transcript_focused(),
                    label_override,
                    lines: entry_lines,
                });
                len
            });
        let end = start.saturating_add(entry_line_count);
        if index == target_index {
            return Some(TranscriptEntryLineRange {
                start,
                end,
                entry_line_count,
            });
        }
        start = end;
    }
    None
}

fn visible_rect_for_logical_range(
    lines: &[Line<'static>],
    logical_range: (usize, usize),
    visible_start: usize,
    visible_end: usize,
    text_area: Rect,
) -> Option<Rect> {
    let (target_start, target_end) = visual_row_range_for_logical_lines(
        lines,
        logical_range.0,
        logical_range.1,
        text_area.width,
    )?;
    let start = target_start.max(visible_start);
    let end = target_end.min(visible_end);
    if start >= end {
        return None;
    }
    let y_offset = u16::try_from(start.saturating_sub(visible_start)).ok()?;
    let height = u16::try_from(end.saturating_sub(start)).ok()?;
    Some(Rect::new(
        text_area.x,
        text_area.y.saturating_add(y_offset),
        text_area.width,
        height,
    ))
}

fn visual_row_range_for_logical_lines(
    lines: &[Line<'static>],
    logical_start: usize,
    logical_end: usize,
    wrap_width: u16,
) -> Option<(usize, usize)> {
    if logical_start >= logical_end || logical_start >= lines.len() {
        return None;
    }
    let mut visual_row = 0usize;
    let mut start = None;
    let end_line = logical_end.min(lines.len());
    for (index, line) in lines.iter().enumerate() {
        if index == logical_start {
            start = Some(visual_row);
        }
        let rows =
            crate::tui::transcript::ratatui_wrapped_visual_rows(&line_plain_text(line), wrap_width);
        visual_row = visual_row.saturating_add(rows);
        if index + 1 == end_line {
            return start.map(|start| (start, visual_row));
        }
    }
    None
}

fn line_plain_text(line: &Line<'static>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

fn stable_content_marker(entry: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in entry.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

pub(in crate::tui) fn cached_transcript_lines(state: &MissionControlState) -> Vec<Line<'static>> {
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

pub(in crate::tui) fn uncached_transcript_lines(state: &MissionControlState) -> Vec<Line<'static>> {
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
    fn assistant_reveal_target_maps_bottom_pinned_final_body_rows() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
            text: "inspect".to_string(),
        });
        state.apply_output_event(&crate::output::OutputEvent::AssistantComplete {
            text: "final answer".to_string(),
        });
        let area = Rect::new(0, 0, 80, 12);

        let target = assistant_reveal_target_area(area, &state).expect("target");

        assert_eq!(target.identity.entry_index, 1);
        assert_eq!(target.area, Rect::new(2, 5, 76, 1));
    }

    #[test]
    fn assistant_reveal_target_maps_only_visible_body_rows_for_wrapped_markdown() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::AssistantComplete {
            text: "alpha beta gamma delta epsilon zeta".to_string(),
        });
        let area = Rect::new(0, 0, 18, 6);

        let target = assistant_reveal_target_area(area, &state).expect("target");

        assert_eq!(target.identity.entry_index, 0);
        assert!(target.area.height >= 2, "{:?}", target.area);
        assert!(target.area.y > 1, "{:?}", target.area);
        assert_eq!(target.area.x, 2);
        assert_eq!(target.area.width, 14);
    }

    #[test]
    fn assistant_reveal_target_skips_when_final_answer_scrolled_away() {
        let mut state = MissionControlState::default();
        for index in 0..20 {
            state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
                text: format!("prompt {index}"),
            });
        }
        state.apply_output_event(&crate::output::OutputEvent::AssistantComplete {
            text: "final answer".to_string(),
        });
        let area = Rect::new(0, 0, 80, 8);
        let text_area = crate::tui::render::content_text_area_for_pane(TuiPane::Transcript, area);
        state.transcript_scroll =
            state.transcript_scroll_overflow(text_area.height, text_area.width);

        assert_eq!(assistant_reveal_target_area(area, &state), None);
    }

    #[test]
    fn assistant_reveal_target_skips_streaming_selection_and_tiny_area() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::AssistantComplete {
            text: "final answer".to_string(),
        });

        assert_eq!(
            assistant_reveal_target_area(Rect::new(0, 0, 7, 8), &state),
            None
        );

        state.assistant_streaming = true;
        assert_eq!(
            assistant_reveal_target_area(Rect::new(0, 0, 80, 8), &state),
            None
        );
        state.assistant_streaming = false;

        state.start_selection(
            TuiPane::Transcript,
            crate::tui::input::selection::TextPosition::new(0, 0, 0),
        );
        assert_eq!(
            assistant_reveal_target_area(Rect::new(0, 0, 80, 8), &state),
            None
        );
    }

    #[test]
    fn transcript_title_omits_running_prompt_preview() {
        let mut state = MissionControlState::default();
        state.start_running_prompt("inspect\nrepo".to_string());

        let title = transcript_title(&state);
        let text = title
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>();

        assert_eq!(text, " Transcript [Alt-1] ");
        assert!(!text.contains("inspect repo"));
        assert!(!text.contains("[Alt-C] to cancel"));
    }

    #[test]
    fn transcript_bottom_status_shows_cancel_hint_when_cancelable() {
        let mut state = MissionControlState {
            status: "running prompt…".to_string(),
            ..Default::default()
        };
        state.start_running_prompt("inspect".to_string());

        let status = transcript_status_title(&state, None).expect("bottom status");
        let text = status
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>();

        assert!(text.contains("running prompt…"));
        assert!(text.contains("[Alt-C] to cancel"));
        let hint = status
            .spans
            .iter()
            .find(|span| span.content.as_ref() == "[Alt-C]")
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
        assert_eq!(idle, " Transcript [Alt-1] ");

        let mut state = MissionControlState {
            status: "running prompt…".to_string(),
            ..Default::default()
        };
        state.start_running_prompt("inspect".to_string());
        state.request_running_prompt_cancel();
        let canceling = transcript_status_title(&state, None)
            .expect("bottom status")
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>();
        assert!(canceling.contains("running prompt…"));
        assert!(!canceling.contains("[Alt-C] to cancel"));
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
            .draw(|frame| draw_transcript(frame, area, &state, TuiEffectFrame::default()))
            .unwrap();

        let buffer = terminal.backend().buffer();
        let title = find_text(buffer, "Transcript [Alt-1]").expect("top title");
        assert!(find_text(buffer, "Transcript [Alt-1] · inspect").is_none());
        let status = find_text(buffer, "running prompt…").expect("bottom status");
        let hint = find_text(buffer, "[Alt-C]").expect("bottom hint");

        assert_eq!(title.1, area.y);
        assert_eq!(status.1, area.y + area.height - 1);
        assert_eq!(hint.1, area.y + area.height - 1);
        assert!(hint.0 > status.0);
        assert_eq!(buffer[hint].fg, MATRIX_GREEN.green_dim);
        assert!(!buffer[hint].modifier.contains(Modifier::BOLD));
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
