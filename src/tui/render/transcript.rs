use super::{hotkey_line, padded_title_text};
use crate::tui::{
    PADDED_INLINE_SEPARATOR,
    effects::TuiEffectFrame,
    layout::TuiPane,
    state::{MissionControlState, transcript_entry_parts},
    theme::MATRIX_GREEN,
};

use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    text::{Line, Span},
    widgets::{Block, Paragraph, Wrap},
};

const MIN_ASSISTANT_REVEAL_WIDTH: u16 = 8;
const MIN_TRANSCRIPT_CARD_EFFECT_WIDTH: u16 = 16;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranscriptCardEffectTarget {
    pub(crate) id: crate::tui::transcript_cards::TranscriptCardId,
    pub(crate) area: Rect,
}

pub(super) fn draw_transcript(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &MissionControlState,
    _effects: TuiEffectFrame,
) {
    frame.render_widget(Block::default().style(MATRIX_GREEN.pane()), area);
    let text_area = super::transcript_text_area_for_pane(area);
    let visible_rows = text_area.height;
    let wrap_width = text_area.width.max(1);
    if area.height > 0 && area.width > 0 {
        frame.render_widget(
            Paragraph::new(transcript_title(state)).style(MATRIX_GREEN.pane()),
            Rect::new(area.x, area.y, area.width, 1),
        );
        let mut right_labels = Vec::new();
        if let Some(context_usage) = state.context_usage {
            right_labels.push(context_usage_title(
                context_usage.current_tokens,
                context_usage.max_tokens,
                context_usage.reasoning_tokens,
            ));
        }
        if let Some(scroll_label) = transcript_scroll_label(state, visible_rows, wrap_width) {
            right_labels.push(scroll_label);
        }
        if !right_labels.is_empty() {
            frame.render_widget(
                Paragraph::new(padded_title_text(
                    right_labels.join(PADDED_INLINE_SEPARATOR),
                    MATRIX_GREEN.title(state.is_transcript_focused()),
                ))
                .style(MATRIX_GREEN.pane())
                .alignment(Alignment::Right),
                Rect::new(area.x, area.y, area.width, 1),
            );
        }
    }
    frame.render_widget(
        Paragraph::new(state.cached_transcript_lines(wrap_width))
            .style(MATRIX_GREEN.pane())
            .wrap(Wrap { trim: false })
            .scroll((state.transcript_render_scroll(visible_rows, wrap_width), 0)),
        text_area,
    );
}

fn transcript_title(state: &MissionControlState) -> Line<'static> {
    hotkey_line(
        format!(" 📝Session: {} ", state.footer_session),
        MATRIX_GREEN.title(state.is_transcript_focused()),
    )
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
    let percent = current_tokens
        .saturating_mul(100)
        .checked_div(max_tokens)
        .map_or("--".to_string(), |percent| percent.to_string());
    let percent = format!("{percent:>3}%");
    let mut title = format!("🗄️Context {percent}/{}", compact_context_limit(max_tokens));
    if let Some(reasoning_tokens) = reasoning_tokens {
        title.push_str(&format!(
            "{PADDED_INLINE_SEPARATOR}🧠Thinking: {reasoning_tokens:>6}"
        ));
    }
    title
}

fn compact_context_limit(tokens: usize) -> String {
    if tokens < 1_000 {
        return tokens.to_string();
    }
    format!("{}k", tokens.saturating_add(500) / 1_000)
}

pub(crate) fn transcript_card_target_area_for_entry(
    transcript_area: Rect,
    state: &MissionControlState,
    entry_index: usize,
) -> Option<TranscriptCardEffectTarget> {
    transcript_card_target_area(transcript_area, state, |id| id.entry_index == entry_index)
}

pub(crate) fn transcript_card_target_area_for_activity(
    transcript_area: Rect,
    state: &MissionControlState,
    activity_id: &crate::output::ActivityId,
) -> Option<TranscriptCardEffectTarget> {
    transcript_card_target_area(transcript_area, state, |id| {
        id.activity_id.as_ref() == Some(activity_id)
    })
}

pub(crate) fn transcript_card_target_area_for_id(
    transcript_area: Rect,
    state: &MissionControlState,
    target_id: &crate::tui::transcript_cards::TranscriptCardId,
) -> Option<TranscriptCardEffectTarget> {
    transcript_card_target_area(transcript_area, state, |id| id == target_id)
}

pub(crate) fn running_transcript_card_target_areas(
    transcript_area: Rect,
    state: &MissionControlState,
) -> Vec<TranscriptCardEffectTarget> {
    if state.selection.is_some() || !crate::tui::effects::transcript_effects_visible(state) {
        return Vec::new();
    }
    let text_area = super::transcript_text_area_for_pane(transcript_area);
    if text_area.width < crate::tui::transcript_cards::CARD_LAYOUT_MIN_WIDTH
        || text_area.height == 0
    {
        return Vec::new();
    }
    let running_ids = crate::tui::transcript_cards::project_cards(state)
        .into_iter()
        .filter(|card| card.status == crate::tui::transcript_cards::TranscriptCardStatus::Running)
        .map(|card| card.id)
        .collect::<Vec<_>>();
    if running_ids.is_empty() {
        return Vec::new();
    }

    let lines = crate::tui::transcript_cards::visual_lines(state, text_area.width);
    let render_scroll =
        usize::from(state.transcript_render_scroll(text_area.height, text_area.width));
    let visible_end = render_scroll.saturating_add(usize::from(text_area.height));
    running_ids
        .into_iter()
        .filter_map(|target_id| {
            let (card_id, start, end) =
                transcript_card_line_range_by(&lines, |id| id == &target_id)?;
            visible_rect_for_logical_range(
                &lines,
                (start, end),
                render_scroll,
                visible_end,
                text_area,
            )
            .map(|area| TranscriptCardEffectTarget { id: card_id, area })
        })
        .collect()
}

fn transcript_card_target_area(
    transcript_area: Rect,
    state: &MissionControlState,
    matches_id: impl Fn(&crate::tui::transcript_cards::TranscriptCardId) -> bool,
) -> Option<TranscriptCardEffectTarget> {
    if state.selection.is_some() || !crate::tui::effects::transcript_effects_visible(state) {
        return None;
    }
    let text_area = super::transcript_text_area_for_pane(transcript_area);
    if text_area.width < MIN_TRANSCRIPT_CARD_EFFECT_WIDTH || text_area.height == 0 {
        return None;
    }
    let lines = crate::tui::transcript_cards::visual_lines(state, text_area.width);
    let (card_id, start, end) = transcript_card_line_range_by(&lines, matches_id)?;
    let render_scroll =
        usize::from(state.transcript_render_scroll(text_area.height, text_area.width));
    let visible_end = render_scroll.saturating_add(usize::from(text_area.height));
    visible_rect_for_logical_range(&lines, (start, end), render_scroll, visible_end, text_area)
        .map(|area| TranscriptCardEffectTarget { id: card_id, area })
}

pub(crate) fn assistant_reveal_target_area(
    transcript_area: Rect,
    state: &MissionControlState,
) -> Option<AssistantRevealTarget> {
    if state.assistant_streaming || state.selection.is_some() {
        return None;
    }
    let text_area = super::transcript_text_area_for_pane(transcript_area);
    if text_area.width < MIN_ASSISTANT_REVEAL_WIDTH || text_area.height == 0 {
        return None;
    }
    let entry_index = latest_completed_assistant_entry_index(state)?;
    let entry = state.transcript.get(entry_index)?;
    let lines = crate::tui::transcript_cards::visual_lines(state, text_area.width);
    let (start, end) = transcript_card_body_line_range(&lines, entry_index)
        .or_else(|| transcript_card_line_range(&lines, entry_index))?;
    if start >= end {
        return None;
    }

    let identity = AssistantRevealIdentity {
        entry_index,
        content_marker: stable_content_marker(entry),
    };
    let render_scroll =
        usize::from(state.transcript_render_scroll(text_area.height, text_area.width));
    let visible_end = render_scroll.saturating_add(usize::from(text_area.height));
    visible_rect_for_logical_range(&lines, (start, end), render_scroll, visible_end, text_area)
        .map(|area| AssistantRevealTarget { identity, area })
}

fn transcript_card_body_line_range(
    lines: &[crate::tui::transcript_cards::TranscriptVisualLine],
    entry_index: usize,
) -> Option<(usize, usize)> {
    let start = lines
        .iter()
        .position(|line| line.card_id.entry_index == entry_index && line.is_body)?;
    let end = lines[start..]
        .iter()
        .position(|line| line.card_id.entry_index != entry_index || !line.is_body)
        .map(|offset| start + offset)
        .unwrap_or(lines.len());
    Some((start, end))
}

fn transcript_card_line_range(
    lines: &[crate::tui::transcript_cards::TranscriptVisualLine],
    entry_index: usize,
) -> Option<(usize, usize)> {
    let start = lines
        .iter()
        .position(|line| line.card_id.entry_index == entry_index)?;
    let end = lines[start..]
        .iter()
        .position(|line| line.card_id.entry_index != entry_index)
        .map(|offset| start + offset)
        .unwrap_or(lines.len());
    Some((start, end))
}

fn transcript_card_line_range_by(
    lines: &[crate::tui::transcript_cards::TranscriptVisualLine],
    matches_id: impl Fn(&crate::tui::transcript_cards::TranscriptCardId) -> bool,
) -> Option<(crate::tui::transcript_cards::TranscriptCardId, usize, usize)> {
    let start = lines.iter().position(|line| matches_id(&line.card_id))?;
    let card_id = lines[start].card_id.clone();
    let end = lines[start..]
        .iter()
        .position(|line| line.card_id != card_id)
        .map(|offset| start + offset)
        .unwrap_or(lines.len());
    Some((card_id, start, end))
}

fn latest_completed_assistant_entry_index(state: &MissionControlState) -> Option<usize> {
    state.transcript.iter().rposition(|entry| {
        transcript_entry_parts(entry)
            .is_some_and(|(_, kind, body)| kind == "assistant" && !body.trim().is_empty())
    })
}

fn visible_rect_for_logical_range(
    lines: &[crate::tui::transcript_cards::TranscriptVisualLine],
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
    lines: &[crate::tui::transcript_cards::TranscriptVisualLine],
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
        let rows = crate::tui::transcript_cards::visual_line_rows(line, wrap_width);
        visual_row = visual_row.saturating_add(rows);
        if index + 1 == end_line {
            return start.map(|start| (start, visual_row));
        }
    }
    None
}

fn stable_content_marker(entry: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in entry.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

pub(in crate::tui) fn cached_transcript_lines(
    state: &MissionControlState,
    width: u16,
) -> Vec<Line<'static>> {
    crate::tui::transcript_cards::visual_lines(state, width)
        .into_iter()
        .map(|line| line.line)
        .collect()
}

pub(in crate::tui) fn uncached_transcript_lines(
    state: &MissionControlState,
    width: u16,
) -> Vec<Line<'static>> {
    if let Some(selection) = state
        .selection
        .as_ref()
        .filter(|selection| selection.pane == TuiPane::Transcript)
        .and_then(|selection| selection.byte_range())
    {
        return selected_transcript_lines(state, width, selection);
    }

    crate::tui::transcript_cards::visual_lines(state, width)
        .into_iter()
        .map(|line| line.line)
        .collect()
}

fn selected_transcript_lines(
    state: &MissionControlState,
    width: u16,
    selection: (usize, usize),
) -> Vec<Line<'static>> {
    let mut byte_base = 0usize;
    let mut copy_line_seen = false;
    crate::tui::transcript_cards::visual_lines(state, width)
        .into_iter()
        .map(|visual_line| {
            if !visual_line.copyable {
                return visual_line.line;
            }
            if !visual_line.copy_continuation && copy_line_seen {
                byte_base = byte_base.saturating_add(1);
            }
            copy_line_seen = true;
            let line_start = byte_base;
            let line_end = line_start.saturating_add(visual_line.copy_text.len());
            byte_base = line_end;
            let start = selection.0.max(line_start);
            let end = selection.1.min(line_end);
            if start >= end {
                visual_line.line
            } else {
                visual_line_with_selection(&visual_line, start - line_start, end - line_start)
            }
        })
        .collect()
}

fn visual_line_with_selection(
    visual_line: &crate::tui::transcript_cards::TranscriptVisualLine,
    copy_start: usize,
    copy_end: usize,
) -> Line<'static> {
    let rendered_text = crate::tui::transcript_cards::rendered_line_text(&visual_line.line);
    let copy_start = copy_start.min(visual_line.copy_text.len());
    let copy_end = copy_end.min(visual_line.copy_text.len());
    let rendered_start_column = usize::from(visual_line.visual_copy_column_offset)
        .saturating_add(display_width_for_prefix(&visual_line.copy_text, copy_start));
    let rendered_end_column = usize::from(visual_line.visual_copy_column_offset)
        .saturating_add(display_width_for_prefix(&visual_line.copy_text, copy_end));
    let rendered_start = byte_index_for_display_column(&rendered_text, rendered_start_column);
    let rendered_end = byte_index_for_display_column(&rendered_text, rendered_end_column);
    line_with_rendered_selection(&visual_line.line, rendered_start, rendered_end)
}

fn display_width_for_prefix(text: &str, byte_end: usize) -> usize {
    let byte_end = byte_end.min(text.len());
    let safe_end = if text.is_char_boundary(byte_end) {
        byte_end
    } else {
        text.char_indices()
            .map(|(index, _)| index)
            .take_while(|index| *index < byte_end)
            .last()
            .unwrap_or(0)
    };
    unicode_width::UnicodeWidthStr::width(&text[..safe_end])
}

fn line_with_rendered_selection(
    line: &Line<'static>,
    selection_start: usize,
    selection_end: usize,
) -> Line<'static> {
    if selection_start >= selection_end {
        return line.clone();
    }

    let mut spans = Vec::new();
    let mut span_start = 0usize;
    for span in &line.spans {
        let text = span.content.as_ref();
        let span_end = span_start.saturating_add(text.len());
        let start = selection_start.max(span_start).min(span_end);
        let end = selection_end.max(span_start).min(span_end);
        if span_start < start {
            spans.push(Span::styled(
                text[..start - span_start].to_string(),
                span.style,
            ));
        }
        if start < end {
            spans.push(Span::styled(
                text[start - span_start..end - span_start].to_string(),
                MATRIX_GREEN.selection(),
            ));
        }
        if end < span_end {
            spans.push(Span::styled(
                text[end - span_start..].to_string(),
                span.style,
            ));
        }
        span_start = span_end;
    }
    Line::from(spans)
}

fn byte_index_for_display_column(text: &str, column: usize) -> usize {
    if column == 0 {
        return 0;
    }
    let mut width = 0usize;
    for (offset, ch) in text.char_indices() {
        let next_width =
            width.saturating_add(unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0));
        if next_width > column {
            return offset;
        }
        width = next_width;
        if width == column {
            return offset + ch.len_utf8();
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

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
        assert_eq!(target.area, Rect::new(1, 6, 78, 1));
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
        assert_eq!(target.area.x, 1);
        assert_eq!(target.area.width, 16);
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
    fn draw_transcript_renders_tool_activity_button() {
        let mut state = MissionControlState::default();
        let id = crate::output::ActivityId::new("call_read");
        state.transcript.push("tool: ✓ read • done".to_string());
        state.transcript_activity_links.insert(
            0,
            crate::tui::state::TranscriptActivityLink {
                activity_id: id.clone(),
                tool_name: "read".to_string(),
            },
        );
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id,
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Success,
            metadata: crate::output::ActivityMetadata::new("read src/lib.rs"),
        });
        let backend = TestBackend::new(80, 12);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();

        terminal
            .draw(|frame| {
                draw_transcript(
                    frame,
                    Rect::new(0, 0, 80, 8),
                    &state,
                    TuiEffectFrame::default(),
                )
            })
            .unwrap();

        let buffer = terminal.backend().buffer();
        assert!(find_text(buffer, "🔧").is_some());
        assert!(find_text(buffer, "Tool: read").is_some());
        assert!(find_text(buffer, "╭─ read").is_none());
        assert!(find_text(buffer, "read src/lib.rs").is_none());
        let button = find_text(buffer, "[view-activity]").expect("activity button");
        assert_eq!(
            buffer[(button.0 + "[view-activity]".len() as u16, button.1)].symbol(),
            "╯"
        );
        assert!(
            button.0 > 40,
            "button should render on right edge: {button:?}"
        );
        assert_eq!(buffer[button].fg, MATRIX_GREEN.green_bright);
        assert!(!state.transcript_visual_text().contains("[view-activity]"));
        assert!(!state.transcript_visual_text().contains("[activity]"));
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

        assert_eq!(text, " 📝Session:  ");
        assert!(!text.contains("inspect repo"));
        assert!(!text.contains("[Alt-C] to cancel"));
    }

    #[test]
    fn context_usage_title_uses_icon_labels_and_compact_limit() {
        let title = context_usage_title(16274, 272000, Some(0));

        assert_eq!(title, "🗄️Context   5%/272k • 🧠Thinking:      0");
        assert!(!title.contains("16274"));
    }

    #[test]
    fn context_usage_title_uses_fixed_width_volatile_fields() {
        assert_eq!(
            context_usage_title(3000, 100000, None),
            "🗄️Context   3%/100k"
        );
        assert_eq!(
            context_usage_title(30000, 100000, None),
            "🗄️Context  30%/100k"
        );
        assert_eq!(
            context_usage_title(100000, 100000, None),
            "🗄️Context 100%/100k"
        );
        assert_eq!(context_usage_title(0, 0, None), "🗄️Context  --%/0");
        assert!(context_usage_title(16274, 272000, Some(42)).contains("🧠Thinking:     42"));
    }

    #[test]
    fn draw_transcript_keeps_context_header_columns_stable_between_percent_widths() {
        let mut state = MissionControlState::default();
        state.context_usage = Some(crate::tui::state::ContextUsageState {
            current_tokens: 30000,
            max_tokens: 100000,
            reasoning_tokens: None,
            source: crate::output::ContextUsageSource::ProviderExact,
            request_sequence: 1,
        });
        let area = Rect::new(0, 0, 80, 8);
        let backend = TestBackend::new(area.width, area.height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();

        terminal
            .draw(|frame| draw_transcript(frame, area, &state, TuiEffectFrame::default()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let context_30 = find_ascii_text(buffer, "Context").expect("30% context label");
        let percent_30 = find_ascii_text(buffer, " 30%").expect("30% field");
        assert_eq!(buffer[(percent_30.0 + 1, percent_30.1)].symbol(), "3");
        assert_eq!(buffer[(percent_30.0 + 2, percent_30.1)].symbol(), "0");
        assert_eq!(buffer[(percent_30.0 + 3, percent_30.1)].symbol(), "%");

        state.context_usage = Some(crate::tui::state::ContextUsageState {
            current_tokens: 3000,
            max_tokens: 100000,
            reasoning_tokens: None,
            source: crate::output::ContextUsageSource::ProviderExact,
            request_sequence: 2,
        });
        terminal
            .draw(|frame| draw_transcript(frame, area, &state, TuiEffectFrame::default()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let context_3 = find_ascii_text(buffer, "Context").expect("3% context label");
        let percent_3 = find_ascii_text(buffer, "  3%").expect("3% field");

        assert_eq!(context_3, context_30);
        assert_eq!(percent_3, percent_30);
        assert_eq!(buffer[(percent_30.0 + 1, percent_30.1)].symbol(), " ");
        assert_eq!(buffer[(percent_30.0 + 2, percent_30.1)].symbol(), "3");
        assert_eq!(buffer[(percent_30.0 + 3, percent_30.1)].symbol(), "%");
    }

    #[test]
    fn context_usage_title_joins_with_scroll_label_using_approved_separator() {
        let title = [
            context_usage_title(16274, 272000, Some(0)),
            "latest".to_string(),
        ]
        .join(PADDED_INLINE_SEPARATOR);

        assert_eq!(title, "🗄️Context   5%/272k • 🧠Thinking:      0 • latest");
    }

    #[test]
    fn context_usage_title_rounds_non_even_thousand_limits() {
        assert_eq!(
            context_usage_title(5000, 272600, None),
            "🗄️Context   1%/273k"
        );
    }

    #[test]
    fn draw_transcript_omits_running_status_and_cancel_hint() {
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
        let title = find_text(buffer, "Session:").expect("top title");
        assert_eq!(title.1, area.y);
        assert!(find_text(buffer, "Transcript [Alt-1]").is_none());
        assert!(find_text(buffer, "running prompt…").is_none());
        assert!(find_text(buffer, "[Alt-C]").is_none());
    }

    #[test]
    fn wide_transcript_visual_rows_match_rendered_wrapping_and_tail_at_48_and_80() {
        for width in [48, 80] {
            let state = long_transcript_state();
            let area = Rect::new(0, 0, width + 2, 8);
            let text_area =
                crate::tui::render::content_text_area_for_pane(TuiPane::Transcript, area);
            let rendered_rows = crate::tui::transcript_cards::visual_lines(&state, width)
                .iter()
                .map(|line| crate::tui::transcript_cards::visual_line_rows(line, width))
                .sum::<usize>();

            assert_eq!(text_area.width, width);
            assert_eq!(
                rendered_rows,
                crate::tui::transcript_cards::visual_lines(&state, width).len(),
                "width {width} should pre-wrap decorated card rows before rendering"
            );
            assert_eq!(state.transcript_visual_rows(width), rendered_rows);
            assert_eq!(
                state.transcript_render_scroll(text_area.height, text_area.width),
                state.transcript_scroll_overflow(text_area.height, text_area.width)
            );

            let backend = TestBackend::new(area.width, area.height);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();
            terminal
                .draw(|frame| draw_transcript(frame, area, &state, TuiEffectFrame::default()))
                .unwrap();

            assert!(
                find_text(terminal.backend().buffer(), "LATEST-LINE").is_some(),
                "width {width} should keep latest assistant row visible when bottom-pinned"
            );
        }
    }

    #[test]
    fn wide_transcript_selection_preserves_card_decoration_and_highlights_content_only() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
            text: "hello wide selection".to_string(),
        });
        let area = Rect::new(0, 0, 56, 8);
        let text_area = crate::tui::render::content_text_area_for_pane(TuiPane::Transcript, area);
        let start = state
            .transcript_text_position_for_cell(1, 4, text_area.height, text_area.width)
            .expect("selection start");
        let end = state
            .transcript_text_position_for_cell(1, 9, text_area.height, text_area.width)
            .expect("selection end");
        state.start_selection(TuiPane::Transcript, start);
        state.update_selection(TuiPane::Transcript, end);

        let backend = TestBackend::new(area.width, area.height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| draw_transcript(frame, area, &state, TuiEffectFrame::default()))
            .unwrap();

        let buffer = terminal.backend().buffer();
        assert!(find_text(buffer, "╭─ 👤").is_some());
        assert!(find_text(buffer, "You").is_some());
        let row_start = find_text(buffer, "│   hello").expect("decorated body row");
        assert_eq!(buffer[row_start].symbol(), "│");
        let right_border = (text_area.x + text_area.width - 1, row_start.1);
        assert_eq!(buffer[right_border].symbol(), "│");
        assert_ne!(buffer[right_border].bg, MATRIX_GREEN.selection);
        assert_ne!(buffer[row_start].bg, MATRIX_GREEN.selection);
        assert_ne!(
            buffer[(row_start.0 + 1, row_start.1)].bg,
            MATRIX_GREEN.selection
        );
        for offset in 4..9 {
            assert_eq!(
                buffer[(row_start.0 + offset, row_start.1)].bg,
                MATRIX_GREEN.selection
            );
        }
        assert_ne!(
            buffer[(row_start.0 + 9, row_start.1)].bg,
            MATRIX_GREEN.selection
        );
    }

    #[test]
    fn compact_transcript_selection_highlights_content_without_border_columns() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
            text: "hello compact selection".to_string(),
        });
        let area = Rect::new(0, 0, 36, 8);
        let text_area = crate::tui::render::content_text_area_for_pane(TuiPane::Transcript, area);
        let start = state
            .transcript_text_position_for_cell(1, 2, text_area.height, text_area.width)
            .expect("selection start");
        let end = state
            .transcript_text_position_for_cell(1, 7, text_area.height, text_area.width)
            .expect("selection end");
        state.start_selection(TuiPane::Transcript, start);
        state.update_selection(TuiPane::Transcript, end);

        let backend = TestBackend::new(area.width, area.height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| draw_transcript(frame, area, &state, TuiEffectFrame::default()))
            .unwrap();

        let buffer = terminal.backend().buffer();
        let row_start = find_text(buffer, "  hello compact").expect("compact body row");
        assert_no_text_area_symbol(buffer, text_area, "│");
        assert_ne!(buffer[row_start].bg, MATRIX_GREEN.selection);
        assert_ne!(
            buffer[(row_start.0 + 1, row_start.1)].bg,
            MATRIX_GREEN.selection
        );
        for offset in 2..7 {
            assert_eq!(
                buffer[(row_start.0 + offset, row_start.1)].bg,
                MATRIX_GREEN.selection
            );
        }
        assert_ne!(
            buffer[(row_start.0 + 7, row_start.1)].bg,
            MATRIX_GREEN.selection
        );
    }

    #[test]
    fn compact_assistant_code_gutter_selection_renders_alpha_without_utf8_panic() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::AssistantComplete {
            text: "```text\nalpha\n```".to_string(),
        });
        let area = Rect::new(
            0,
            0,
            crate::tui::transcript_cards::CARD_LAYOUT_MIN_WIDTH + 1,
            8,
        );
        let text_area = crate::tui::render::content_text_area_for_pane(TuiPane::Transcript, area);
        let alpha_row = crate::tui::transcript_cards::visual_lines(&state, text_area.width)
            .iter()
            .position(|line| {
                crate::tui::transcript_cards::rendered_line_text(&line.line).contains("  │ alpha")
            })
            .expect("alpha row");
        let start = state
            .transcript_text_position_for_cell(
                alpha_row as u16,
                4,
                text_area.height,
                text_area.width,
            )
            .expect("selection start");
        let end = state
            .transcript_text_position_for_cell(
                alpha_row as u16,
                9,
                text_area.height,
                text_area.width,
            )
            .expect("selection end");
        state.start_selection(TuiPane::Transcript, start);
        state.update_selection(TuiPane::Transcript, end);

        let backend = TestBackend::new(area.width, area.height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| draw_transcript(frame, area, &state, TuiEffectFrame::default()))
            .unwrap();

        let buffer = terminal.backend().buffer();
        let row_start = find_text(buffer, "  │ alpha").expect("compact code row");
        assert_ne!(
            buffer[(row_start.0 + 2, row_start.1)].bg,
            MATRIX_GREEN.selection
        );
        assert_ne!(
            buffer[(row_start.0 + 3, row_start.1)].bg,
            MATRIX_GREEN.selection
        );
        for offset in 4..9 {
            assert_eq!(
                buffer[(row_start.0 + offset, row_start.1)].bg,
                MATRIX_GREEN.selection
            );
        }
    }

    #[test]
    fn wide_assistant_code_gutter_selection_renders_alpha_without_utf8_panic() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::AssistantComplete {
            text: "```text\nalpha\n```".to_string(),
        });
        let area = Rect::new(
            0,
            0,
            crate::tui::transcript_cards::CARD_LAYOUT_MIN_WIDTH + 2,
            8,
        );
        let text_area = crate::tui::render::content_text_area_for_pane(TuiPane::Transcript, area);
        let alpha_row = crate::tui::transcript_cards::visual_lines(&state, text_area.width)
            .iter()
            .position(|line| {
                crate::tui::transcript_cards::rendered_line_text(&line.line).contains("│   │ alpha")
            })
            .expect("alpha row");
        let start = state
            .transcript_text_position_for_cell(
                alpha_row as u16,
                6,
                text_area.height,
                text_area.width,
            )
            .expect("selection start");
        let end = state
            .transcript_text_position_for_cell(
                alpha_row as u16,
                11,
                text_area.height,
                text_area.width,
            )
            .expect("selection end");
        state.start_selection(TuiPane::Transcript, start);
        state.update_selection(TuiPane::Transcript, end);

        let backend = TestBackend::new(area.width, area.height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| draw_transcript(frame, area, &state, TuiEffectFrame::default()))
            .unwrap();

        let buffer = terminal.backend().buffer();
        let row_start = find_text(buffer, "│   │ alpha").expect("wide code row");
        for offset in [0, 4, 5] {
            assert_ne!(
                buffer[(row_start.0 + offset, row_start.1)].bg,
                MATRIX_GREEN.selection
            );
        }
        for offset in 6..11 {
            assert_eq!(
                buffer[(row_start.0 + offset, row_start.1)].bg,
                MATRIX_GREEN.selection
            );
        }
    }

    fn long_transcript_state() -> MissionControlState {
        let mut state = MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
            text: "please inspect the transcript timeline with enough prompt words to wrap inside a decorated wide card".to_string(),
        });
        state.transcript.push(
            "tool: ⟳ bash • running with enough tool preview words to wrap inside the bordered card display"
                .to_string(),
        );
        state.apply_output_event(&crate::output::OutputEvent::AssistantComplete {
            text: "assistant response carries enough markdown words to wrap after the wide card prefix and still finish on LATEST-LINE".to_string(),
        });
        state
    }

    fn assert_no_text_area_symbol(buffer: &ratatui::buffer::Buffer, area: Rect, symbol: &str) {
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                assert_ne!(buffer[(x, y)].symbol(), symbol, "symbol at ({x}, {y})");
            }
        }
    }

    fn find_ascii_text(buffer: &ratatui::buffer::Buffer, needle: &str) -> Option<(u16, u16)> {
        let needle = needle.chars().map(|ch| ch.to_string()).collect::<Vec<_>>();
        let needle_width = u16::try_from(needle.len()).ok()?;
        if needle_width == 0 || needle_width > buffer.area.width {
            return None;
        }

        for y in 0..buffer.area.height {
            for x in 0..=buffer.area.width - needle_width {
                if needle
                    .iter()
                    .enumerate()
                    .all(|(offset, symbol)| buffer[(x + offset as u16, y)].symbol() == symbol)
                {
                    return Some((x, y));
                }
            }
        }
        None
    }

    fn find_text(buffer: &ratatui::buffer::Buffer, needle: &str) -> Option<(u16, u16)> {
        let width = buffer.area.width;
        let height = buffer.area.height;
        for y in 0..height {
            let row = (0..width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>();
            if let Some(index) = row.find(needle) {
                return Some((row[..index].chars().count() as u16, y));
            }
        }
        None
    }
}
