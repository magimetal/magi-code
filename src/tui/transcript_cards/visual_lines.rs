use super::{
    TRANSCRIPT_VIEWPORT_OVERSCAN_ROWS,
    projection::{
        SquadSummary, TranscriptCard, TranscriptCardRole, TranscriptCardStatus, project_card_spans,
        project_card_spans_reverse, project_cards,
    },
};
use crate::{
    output::ActivityStatus,
    rendering::DisplayRole,
    tui::{
        state::{MissionControlState, activity_status_mark},
        theme::MATRIX_GREEN,
        transcript,
    },
};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use std::cell::Ref;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranscriptMediaRow {
    pub(crate) activity_id: crate::output::ActivityId,
    pub(crate) source_path: std::path::PathBuf,
    pub(crate) expected_bytes: u64,
    pub(crate) expected_digest: crate::tui::image_preview::ImageDigest,
    pub(crate) row_index: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct TranscriptVisualLine {
    pub(crate) line: Line<'static>,
    pub(crate) copy_text: String,
    pub(crate) copy_byte_range: Option<(usize, usize)>,
    pub(crate) copyable: bool,
    pub(crate) copy_continuation: bool,
    pub(crate) visual_copy_column_offset: u16,
    pub(crate) media: Option<TranscriptMediaRow>,
}

pub(crate) fn visual_lines(state: &MissionControlState, width: u16) -> Vec<TranscriptVisualLine> {
    let mut lines = Vec::new();
    for (index, card) in project_cards(state).iter().enumerate() {
        append_card_visual_lines(
            state,
            &mut lines,
            card,
            state.is_transcript_focused(),
            width.max(1),
            index > 0,
        );
    }
    annotate_copy_byte_ranges(&mut lines, 0, false);
    lines
}

pub(crate) fn cached_visual_lines_ref(
    state: &MissionControlState,
    width: u16,
) -> Ref<'_, Vec<TranscriptVisualLine>> {
    let width = width.max(1);
    let generation = state.transcript_visual_generation();
    let active = state.is_transcript_focused();
    let needs_refresh = state
        .transcript_cache
        .borrow()
        .visual_lines
        .get(&width)
        .is_none_or(|cached| cached.generation != generation || cached.active != active);

    if needs_refresh {
        let lines = visual_lines(state, width);
        state.transcript_cache.borrow_mut().visual_lines.insert(
            width,
            transcript::CachedTranscriptVisualLines {
                generation,
                active,
                lines,
            },
        );
    }
    Ref::map(state.transcript_cache.borrow(), |cache| {
        &cache
            .visual_lines
            .get(&width)
            .expect("transcript visual lines cached")
            .lines
    })
}

pub(crate) fn visible_scrollback_lines(
    state: &MissionControlState,
    width: u16,
    visible_rows: u16,
    scrollback_rows: usize,
) -> VisibleTranscriptLines {
    visible_scrollback_visual_lines(state, width, visible_rows, scrollback_rows)
        .into_visible_lines()
}

pub(crate) fn visible_tail_lines(
    state: &MissionControlState,
    width: u16,
    visible_rows: u16,
) -> VisibleTranscriptLines {
    visible_scrollback_lines(state, width, visible_rows, 0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TranscriptScrollbarMetrics {
    pub(crate) content_length: usize,
    pub(crate) position: usize,
    pub(crate) viewport_length: usize,
}

impl TranscriptScrollbarMetrics {
    fn new(total_rows: usize, position: usize, viewport_length: usize) -> Self {
        let max_position = total_rows.saturating_sub(viewport_length);
        Self {
            content_length: max_position.saturating_add(1),
            position: position.min(max_position),
            viewport_length,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct VisibleTranscriptLines {
    pub(crate) lines: Vec<Line<'static>>,
    pub(crate) scroll_offset: usize,
    pub(crate) has_overflow_above: bool,
    pub(crate) scrollbar: TranscriptScrollbarMetrics,
}
#[derive(Debug, Clone)]
pub(crate) struct VisibleTranscriptVisualLines {
    pub(crate) lines: Vec<TranscriptVisualLine>,
    pub(crate) scroll_offset: usize,
    pub(crate) has_overflow_above: bool,
    pub(crate) scrollbar: TranscriptScrollbarMetrics,
    #[cfg(test)]
    pub(crate) visual_start_row: usize,
}

impl VisibleTranscriptVisualLines {
    fn into_visible_lines(self) -> VisibleTranscriptLines {
        VisibleTranscriptLines {
            lines: self.lines.into_iter().map(|line| line.line).collect(),
            scroll_offset: self.scroll_offset,
            has_overflow_above: self.has_overflow_above,
            scrollbar: self.scrollbar,
        }
    }
}

fn annotate_copy_byte_ranges(
    lines: &mut [TranscriptVisualLine],
    mut byte_base: usize,
    mut copy_line_seen: bool,
) -> (usize, bool) {
    for line in lines {
        line.copy_byte_range = None;
        if !line.copyable {
            continue;
        }
        if !line.copy_continuation && copy_line_seen {
            byte_base = byte_base.saturating_add(1);
        }
        copy_line_seen = true;
        let line_start = byte_base;
        let line_end = line_start.saturating_add(line.copy_text.len());
        line.copy_byte_range = Some((line_start, line_end));
        byte_base = line_end;
    }
    (byte_base, copy_line_seen)
}

pub(crate) fn visible_visual_lines_windowed(
    state: &MissionControlState,
    width: u16,
    visible_start: usize,
    visible_rows: u16,
) -> VisibleTranscriptVisualLines {
    let width = width.max(1);
    let visible_end = visible_start.saturating_add(usize::from(visible_rows));
    let stop_row = visible_end.saturating_add(usize::from(TRANSCRIPT_VIEWPORT_OVERSCAN_ROWS));
    let mut current_row = 0usize;
    let mut visible_lines = Vec::new();
    let mut scroll_offset = 0usize;

    if state.transcript.is_empty() {
        for line in visual_lines(state, width) {
            append_visible_visual_line(
                line,
                width,
                visible_start,
                visible_end,
                &mut current_row,
                &mut visible_lines,
                &mut scroll_offset,
            );
        }
        return VisibleTranscriptVisualLines {
            lines: visible_lines,
            scroll_offset,
            has_overflow_above: visible_start > 0,
            scrollbar: TranscriptScrollbarMetrics::new(
                current_row,
                visible_start,
                usize::from(visible_rows),
            ),
            #[cfg(test)]
            visual_start_row: visible_start,
        };
    }

    let mut byte_base = 0usize;
    let mut copy_line_seen = false;
    for span in project_card_spans(state) {
        let entry_index = span.first_entry_index;
        let card = span.card;
        let mut block = card_visual_lines(
            state,
            &card,
            state.is_transcript_focused(),
            width,
            entry_index > 0,
        );
        let (next_byte_base, next_copy_line_seen) =
            annotate_copy_byte_ranges(&mut block, byte_base, copy_line_seen);
        byte_base = next_byte_base;
        copy_line_seen = next_copy_line_seen;
        for line in block {
            if current_row >= stop_row {
                return VisibleTranscriptVisualLines {
                    lines: visible_lines,
                    scroll_offset,
                    has_overflow_above: visible_start > 0,
                    scrollbar: TranscriptScrollbarMetrics::new(
                        current_row,
                        visible_start,
                        usize::from(visible_rows),
                    ),
                    #[cfg(test)]
                    visual_start_row: visible_start,
                };
            }
            append_visible_visual_line(
                line,
                width,
                visible_start,
                visible_end,
                &mut current_row,
                &mut visible_lines,
                &mut scroll_offset,
            );
        }
    }

    VisibleTranscriptVisualLines {
        lines: visible_lines,
        scroll_offset,
        has_overflow_above: visible_start > 0,
        scrollbar: TranscriptScrollbarMetrics::new(
            current_row,
            visible_start,
            usize::from(visible_rows),
        ),
        #[cfg(test)]
        visual_start_row: visible_start,
    }
}

pub(crate) fn visible_scrollback_visual_lines(
    state: &MissionControlState,
    width: u16,
    visible_rows: u16,
    scrollback_rows: usize,
) -> VisibleTranscriptVisualLines {
    let width = width.max(1);
    let visible_rows = usize::from(visible_rows);
    let target_rows = visible_rows
        .saturating_add(scrollback_rows)
        .saturating_add(usize::from(TRANSCRIPT_VIEWPORT_OVERSCAN_ROWS));
    if state.transcript.is_empty() {
        return visible_visual_lines_windowed(state, width, 0, visible_rows as u16);
    }

    let mut blocks = Vec::new();
    let mut collected_rows = 0usize;
    let mut consumed_source_rows = 0usize;
    let mut reached_start = false;
    for span in project_card_spans_reverse(state) {
        let entry_index = span.first_entry_index;
        consumed_source_rows =
            consumed_source_rows.saturating_add(span.end_entry_index.saturating_sub(entry_index));
        let card = span.card;
        let block = card_visual_lines(
            state,
            &card,
            state.is_transcript_focused(),
            width,
            entry_index > 0,
        );
        collected_rows = collected_rows.saturating_add(visual_rows_for_lines(&block, width));
        blocks.push((entry_index, block));
        if entry_index == 0 {
            reached_start = true;
            break;
        }
        if collected_rows >= target_rows {
            break;
        }
    }
    let estimated_total_rows = if reached_start {
        collected_rows
    } else {
        collected_rows
            .saturating_mul(state.transcript.len())
            .div_ceil(consumed_source_rows.max(1))
            .max(
                visible_rows
                    .saturating_add(scrollback_rows)
                    .saturating_add(1),
            )
    };
    let total_rows = *state
        .transcript_cache
        .borrow_mut()
        .scrollbar_rows
        .entry(width)
        .or_insert(estimated_total_rows);
    let viewport_length = visible_rows;
    let position = total_rows
        .saturating_sub(viewport_length)
        .saturating_sub(scrollback_rows);
    let lines = blocks
        .into_iter()
        .rev()
        .flat_map(|(_, block)| block)
        .collect::<Vec<_>>();
    let visible_start = collected_rows
        .saturating_sub(visible_rows)
        .saturating_sub(scrollback_rows);
    let mut visible =
        visible_visual_lines_from_visual_lines(&lines, width, visible_start, visible_rows as u16);
    visible.has_overflow_above = !reached_start || visible_start > 0;
    visible.scrollbar = TranscriptScrollbarMetrics::new(total_rows, position, viewport_length);
    visible
}
fn append_visible_visual_line(
    line: TranscriptVisualLine,
    width: u16,
    visible_start: usize,
    visible_end: usize,
    current_row: &mut usize,
    visible_lines: &mut Vec<TranscriptVisualLine>,
    scroll_offset: &mut usize,
) {
    let rows = visual_line_rows(&line, width);
    let next_row = current_row.saturating_add(rows);
    if next_row <= visible_start {
        *current_row = next_row;
        return;
    }
    if *current_row < visible_end {
        if visible_lines.is_empty() {
            *scroll_offset = visible_start.saturating_sub(*current_row);
        }
        visible_lines.push(line);
    }
    *current_row = next_row;
}

fn visible_visual_lines_from_visual_lines(
    lines: &[TranscriptVisualLine],
    width: u16,
    visible_start: usize,
    visible_rows: u16,
) -> VisibleTranscriptVisualLines {
    let visible_end = visible_start.saturating_add(usize::from(visible_rows));
    let mut current_row = 0usize;
    let mut visible_lines = Vec::new();
    let mut scroll_offset = 0usize;

    for visual_line in lines {
        let rows = visual_line_rows(visual_line, width);
        let next_row = current_row.saturating_add(rows);
        if next_row <= visible_start {
            current_row = next_row;
            continue;
        }
        if current_row >= visible_end {
            break;
        }
        if visible_lines.is_empty() {
            scroll_offset = visible_start.saturating_sub(current_row);
        }
        visible_lines.push(visual_line.clone());
        current_row = next_row;
    }

    VisibleTranscriptVisualLines {
        lines: visible_lines,
        scroll_offset,
        has_overflow_above: visible_start > 0,
        scrollbar: TranscriptScrollbarMetrics {
            content_length: current_row,
            position: visible_start,
            viewport_length: usize::from(visible_rows),
        },
        #[cfg(test)]
        visual_start_row: visible_start,
    }
}

fn card_visual_lines(
    state: &MissionControlState,
    card: &TranscriptCard,
    active: bool,
    width: u16,
    prepend_blank: bool,
) -> Vec<TranscriptVisualLine> {
    let mut lines = Vec::new();
    append_card_visual_lines(state, &mut lines, card, active, width, prepend_blank);
    lines
}

fn append_card_visual_lines(
    state: &MissionControlState,
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    active: bool,
    width: u16,
    prepend_blank: bool,
) {
    if prepend_blank {
        lines.push(blank_visual_line(card, width));
    }
    append_wide_card_lines(state, lines, card, active, width);
}

pub(crate) fn rendered_line_text(line: &Line<'static>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect::<String>()
}

pub(crate) fn visual_line_rows(line: &TranscriptVisualLine, width: u16) -> usize {
    transcript::ratatui_wrapped_line_rows(vec![line.line.clone()], width)
}

fn card_header_title(card: &TranscriptCard) -> String {
    if card.role == TranscriptCardRole::SubagentBatch {
        return squad_header_text(card);
    }
    if matches!(card.role, TranscriptCardRole::Tool) {
        return format!("🔧Tool: {}", card.title);
    }
    if matches!(
        card.role,
        TranscriptCardRole::HashEdit
            | TranscriptCardRole::Write
            | TranscriptCardRole::ViewImage
            | TranscriptCardRole::Read
            | TranscriptCardRole::Bash
            | TranscriptCardRole::Grep
            | TranscriptCardRole::AstGrep
            | TranscriptCardRole::CodeSearch
            | TranscriptCardRole::WebSearch
            | TranscriptCardRole::Find
            | TranscriptCardRole::ListFiles
            | TranscriptCardRole::RepoMap
    ) {
        return card.title.clone();
    }

    let status = display_status_mark(card);
    if status.is_empty() {
        card.title.clone()
    } else {
        format!("{status} {}", card.title)
    }
}

fn squad_header_text(card: &TranscriptCard) -> String {
    let Some(squad) = &card.squad else {
        return "🛰 Squad".to_string();
    };
    let progress = squad_progress_bar(squad, 8);
    let tally = squad_tally(squad);
    if tally.is_empty() {
        format!("🛰 Squad ── {progress} {}/{}", squad.done, squad.total)
    } else {
        format!(
            "🛰 Squad ── {progress} {}/{} ── {}",
            squad.done, squad.total, tally
        )
    }
}

fn visual_rows_for_lines(lines: &[TranscriptVisualLine], width: u16) -> usize {
    lines.iter().map(|line| visual_line_rows(line, width)).sum()
}

fn squad_progress_bar(squad: &SquadSummary, cells: usize) -> String {
    let total = squad.total.max(1);
    let completed = squad.done.saturating_add(squad.failed);
    let mut filled = completed.saturating_mul(cells) / total;
    let running_cell = if squad.running > 0 && filled < cells {
        1
    } else {
        0
    };
    filled = filled.saturating_sub(running_cell);
    let empty = cells.saturating_sub(filled).saturating_sub(running_cell);
    format!(
        "{}{}{}",
        "█".repeat(filled),
        "▒".repeat(running_cell),
        "░".repeat(empty)
    )
}

fn squad_tally(squad: &SquadSummary) -> String {
    let mut parts = Vec::new();
    if squad.running > 0 {
        parts.push(format!("⟳{}", squad.running));
    }
    if squad.failed > 0 {
        parts.push(format!("✗{}", squad.failed));
    }
    parts.join(" ")
}

fn append_wide_card_lines(
    state: &MissionControlState,
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    active: bool,
    width: u16,
) {
    let body_style = role_body_style(card.role, active).bg(card_body_background(card.role));
    if card.role == TranscriptCardRole::UserPrompt {
        append_user_prompt_lines(lines, card, body_style, width);
        return;
    }
    let label_style = if card.role == TranscriptCardRole::Error {
        role_label_style(card.role, active)
    } else {
        role_label_style(card.role, active).bg(MATRIX_GREEN.panel_alt)
    };
    let title = card_header_title(card);
    let inner_width = usize::from(width).saturating_sub(if width >= 3 { 2 } else { 0 });
    let rendered_title = truncate_to_display_width(&title, inner_width);
    let mut header = Vec::new();
    if width >= 3 {
        header.push(Span::styled(" ", label_style));
    }
    header.push(Span::styled(
        pad_full_width(rendered_title, display_width_to_u16(inner_width)),
        label_style,
    ));
    if width >= 3 {
        header.push(Span::styled(" ", label_style));
    }
    lines.push(TranscriptVisualLine {
        line: Line::from(header),
        copy_text: title,
        copy_byte_range: None,
        copyable: true,
        copy_continuation: false,
        visual_copy_column_offset: if width >= 3 { 1 } else { 0 },
        media: None,
    });
    push_body_blank(lines, card, width);
    append_card_body_lines(lines, state, card, active, body_style, width);
    push_body_blank(lines, card, width);
}

fn push_body_blank(lines: &mut Vec<TranscriptVisualLine>, card: &TranscriptCard, width: u16) {
    lines.push(TranscriptVisualLine {
        line: Line::from(Span::styled(
            " ".repeat(usize::from(width)),
            Style::default().bg(card_body_background(card.role)),
        )),
        copy_text: String::new(),
        copy_byte_range: None,
        copyable: false,
        copy_continuation: false,
        visual_copy_column_offset: 0,
        media: None,
    });
}

fn horizontal_padding(width: u16) -> (usize, usize) {
    if width >= 3 { (1, 1) } else { (0, 0) }
}
fn body_wrap_width(width: u16) -> usize {
    let (left, right) = horizontal_padding(width);
    usize::from(width)
        .saturating_sub(left)
        .saturating_sub(right)
        .max(1)
}

fn body_line_copy_offset(width: u16, extra: u16) -> u16 {
    let (left, _) = horizontal_padding(width);
    display_width_to_u16(left.saturating_add(usize::from(extra)))
}

fn append_card_body_lines(
    lines: &mut Vec<TranscriptVisualLine>,
    state: &MissionControlState,
    card: &TranscriptCard,
    active: bool,
    body_style: Style,
    width: u16,
) {
    if card.role == TranscriptCardRole::SubagentBatch {
        append_squad_body_lines(lines, card, active, width, body_style);
        return;
    }
    for metadata in &card.metadata {
        push_text_line(
            lines,
            card,
            format!("  {metadata}"),
            MATRIX_GREEN.dim(active).bg(card_body_background(card.role)),
            false,
            width,
            body_style,
        );
    }
    if let Some(media) = &card.media {
        let preview_state = state
            .preview_cache_entry(&media.activity_id)
            .map(|entry| entry.state);
        let placeholder = match preview_state {
            Some(crate::tui::image_preview::PreviewState::Ready(_)) => None,
            Some(crate::tui::image_preview::PreviewState::Error) => Some("Preview unavailable"),
            _ => Some("Loading preview…"),
        };
        for row_index in 0..crate::tui::image_preview::RESERVED_ROWS {
            let text = if row_index == 0 {
                placeholder.unwrap_or("")
            } else {
                ""
            };
            lines.push(TranscriptVisualLine {
                line: Line::from(Span::styled(
                    pad_full_width(text.to_string(), width),
                    body_style,
                )),
                copy_text: String::new(),
                copy_byte_range: None,
                copyable: false,
                copy_continuation: false,
                visual_copy_column_offset: 0,
                media: Some(TranscriptMediaRow {
                    activity_id: media.activity_id.clone(),
                    source_path: media.source_path.clone(),
                    expected_bytes: media.expected_bytes,
                    expected_digest: media.expected_digest,
                    row_index,
                }),
            });
        }
    }
    if card.role == TranscriptCardRole::Assistant {
        for line in &card.assistant_lines {
            let mut spans = Vec::with_capacity(line.spans.len().saturating_add(1));
            spans.push(AssistantVisualSpan::styled(
                "  ",
                MATRIX_GREEN.pane().bg(card_body_background(card.role)),
                None,
            ));
            spans.extend(line.spans.iter().cloned().map(|span| {
                AssistantVisualSpan::styled(
                    span.text,
                    MATRIX_GREEN
                        .display_role(span.role)
                        .bg(card_body_background(card.role)),
                    Some(span.role),
                )
            }));
            push_wide_assistant_spans(lines, card, spans, true, width, body_style);
        }
    } else {
        for body_line in card.body.lines() {
            push_text_line(
                lines,
                card,
                format!("  {body_line}"),
                body_style,
                true,
                width,
                body_style,
            );
        }
    }
    for child in &card.children {
        let child_status = status_mark(child.status);
        let label = if child_status.is_empty() {
            format!("  - {}", child.label)
        } else {
            format!("  - {child_status} {}", child.label)
        };
        push_text_line(
            lines,
            card,
            label,
            MATRIX_GREEN
                .transcript_tool_body()
                .bg(card_body_background(card.role)),
            true,
            width,
            body_style,
        );
    }
}

fn append_user_prompt_lines(
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    body_style: Style,
    width: u16,
) {
    push_body_blank(lines, card, width);
    let mut first = true;
    for body_line in card.body.lines() {
        let text = if first {
            format!("  User: {body_line}")
        } else {
            format!("  {body_line}")
        };
        push_text_line(lines, card, text, body_style, true, width, body_style);
        first = false;
    }
    if first {
        push_text_line(
            lines,
            card,
            "  User: ".to_string(),
            body_style,
            true,
            width,
            body_style,
        );
    }
    push_body_blank(lines, card, width);
}

fn append_squad_body_lines(
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    active: bool,
    width: u16,
    body_style: Style,
) {
    for child in &card.children {
        let status_glyph = status_mark(child.status);
        let status_style = child_status_style(child.status);
        let mut spans: Vec<Span<'static>> = Vec::new();
        spans.push(Span::styled("  ", body_style));
        spans.push(Span::styled(format!("{status_glyph:>2} "), status_style));
        if !child.task_id.is_empty() {
            spans.push(Span::styled(
                format!("{} ", child.task_id),
                MATRIX_GREEN
                    .accent(active)
                    .bg(card_body_background(card.role)),
            ));
        }
        if let Some(identity) = &child.identity {
            spans.push(Span::styled(
                format!("{identity}  "),
                MATRIX_GREEN.dim(active).bg(card_body_background(card.role)),
            ));
        }
        let intent = if child.intent.is_empty() {
            child.label.clone()
        } else {
            child.intent.clone()
        };
        spans.push(Span::styled(
            intent.clone(),
            MATRIX_GREEN
                .transcript_tool_body()
                .bg(card_body_background(card.role)),
        ));
        for (index, row_spans) in wrap_spans_to_width(spans, body_wrap_width(width))
            .into_iter()
            .enumerate()
        {
            let copy_text = spans_text(&row_spans);
            lines.push(TranscriptVisualLine {
                line: wide_body_line(row_spans, width, body_style),
                copy_text,
                copy_byte_range: None,
                copyable: true,
                copy_continuation: index > 0,
                visual_copy_column_offset: body_line_copy_offset(width, 0),
                media: None,
            });
        }
        if child.status == TranscriptCardStatus::Failed && !child.body.is_empty() {
            for body_line in child.body.lines() {
                push_text_line(
                    lines,
                    card,
                    format!("      └ {body_line}"),
                    MATRIX_GREEN.dim(false).bg(card_body_background(card.role)),
                    true,
                    width,
                    body_style,
                );
            }
        }
    }
}

fn child_status_style(status: TranscriptCardStatus) -> Style {
    match status {
        TranscriptCardStatus::Success => MATRIX_GREEN.accent(false),
        TranscriptCardStatus::Failed => MATRIX_GREEN.transcript_error_label(),
        TranscriptCardStatus::Running => MATRIX_GREEN.transcript_tool_body(),
        TranscriptCardStatus::Canceled => MATRIX_GREEN.muted(false),
        TranscriptCardStatus::None => MATRIX_GREEN.muted(false),
    }
}

fn push_text_line(
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    text: String,
    style: Style,
    is_body: bool,
    width: u16,
    body_style: Style,
) {
    push_wide_spans(
        lines,
        card,
        vec![Span::styled(text, style)],
        is_body,
        width,
        body_style,
    );
}

fn push_wide_spans(
    lines: &mut Vec<TranscriptVisualLine>,
    _card: &TranscriptCard,
    spans: Vec<Span<'static>>,
    _is_body: bool,
    width: u16,
    edge_style: Style,
) {
    for (index, row_spans) in wrap_spans_to_width(spans, body_wrap_width(width))
        .into_iter()
        .enumerate()
    {
        let copy_text = spans_text(&row_spans);
        lines.push(TranscriptVisualLine {
            line: wide_body_line(row_spans, width, edge_style),
            copy_text,
            copy_byte_range: None,
            copyable: true,
            copy_continuation: index > 0,
            visual_copy_column_offset: body_line_copy_offset(width, 0),
            media: None,
        });
    }
}

#[derive(Debug, Clone)]
struct AssistantVisualSpan {
    text: String,
    style: Style,
    role: Option<DisplayRole>,
}

impl AssistantVisualSpan {
    fn styled<T: Into<String>>(text: T, style: Style, role: Option<DisplayRole>) -> Self {
        Self {
            text: text.into(),
            style,
            role,
        }
    }

    fn into_ratatui_span(self) -> Span<'static> {
        Span::styled(self.text, self.style)
    }
}

fn push_wide_assistant_spans(
    lines: &mut Vec<TranscriptVisualLine>,
    _card: &TranscriptCard,
    spans: Vec<AssistantVisualSpan>,
    _is_body: bool,
    width: u16,
    edge_style: Style,
) {
    for (index, row_spans) in wrap_assistant_spans_to_width(spans, body_wrap_width(width))
        .into_iter()
        .enumerate()
    {
        let copy_text = assistant_wide_copy_text(&row_spans);
        let gutter = assistant_code_gutter_width(&row_spans);
        lines.push(TranscriptVisualLine {
            line: wide_body_line(
                row_spans
                    .into_iter()
                    .map(AssistantVisualSpan::into_ratatui_span)
                    .collect(),
                width,
                edge_style,
            ),
            copy_text,
            copy_byte_range: None,
            copyable: true,
            copy_continuation: index > 0,
            visual_copy_column_offset: body_line_copy_offset(width, gutter),
            media: None,
        });
    }
}

fn assistant_wide_copy_text(spans: &[AssistantVisualSpan]) -> String {
    spans
        .iter()
        .filter(|span| span.role != Some(DisplayRole::CodeBlockGutter))
        .map(|span| span.text.as_str())
        .collect()
}

fn assistant_code_gutter_width(spans: &[AssistantVisualSpan]) -> u16 {
    display_width_to_u16(
        spans
            .iter()
            .filter(|span| span.role == Some(DisplayRole::CodeBlockGutter))
            .map(|span| UnicodeWidthStr::width(span.text.as_str()))
            .sum(),
    )
}

fn display_width_to_u16(width: usize) -> u16 {
    width.min(usize::from(u16::MAX)) as u16
}

fn wide_body_line(
    mut content_spans: Vec<Span<'static>>,
    width: u16,
    body_style: Style,
) -> Line<'static> {
    for span in &mut content_spans {
        span.style = span.style.bg(body_style.bg.unwrap_or(MATRIX_GREEN.panel));
    }
    let (left, right) = horizontal_padding(width);
    let content_width = spans_display_width(&content_spans);
    let available = usize::from(width)
        .saturating_sub(left)
        .saturating_sub(right);
    let padding = available.saturating_sub(content_width);
    let mut result = Vec::new();
    if left > 0 {
        result.push(Span::styled(" ".repeat(left), body_style));
    }
    result.extend(content_spans);
    if padding.saturating_add(right) > 0 {
        result.push(Span::styled(
            " ".repeat(padding.saturating_add(right)),
            body_style,
        ));
    }
    Line::from(result)
}

pub(super) fn wrap_spans_to_width(
    spans: Vec<Span<'static>>,
    max_width: usize,
) -> Vec<Vec<Span<'static>>> {
    let max_width = max_width.max(1);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut row_width = 0usize;

    for span in spans {
        let style = span.style;
        let mut segment = String::new();
        let mut index = 0usize;
        let content = span.content.as_ref();
        while let Some(unit) = next_display_width_unit(content, index) {
            index = unit.end;
            let unit_width = unit.width;
            if row_width.saturating_add(unit_width) > max_width
                && (!row.is_empty() || !segment.is_empty())
            {
                if !segment.is_empty() {
                    row.push(Span::styled(std::mem::take(&mut segment), style));
                }
                rows.push(std::mem::take(&mut row));
                row_width = 0;
            }
            segment.push_str(unit.text);
            row_width = row_width.saturating_add(unit_width);
            if row_width >= max_width {
                row.push(Span::styled(std::mem::take(&mut segment), style));
                rows.push(std::mem::take(&mut row));
                row_width = 0;
            }
        }
        if !segment.is_empty() {
            row.push(Span::styled(segment, style));
        }
    }

    if rows.is_empty() || !row.is_empty() {
        rows.push(row);
    }
    rows
}

fn wrap_assistant_spans_to_width(
    spans: Vec<AssistantVisualSpan>,
    max_width: usize,
) -> Vec<Vec<AssistantVisualSpan>> {
    let max_width = max_width.max(1);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut row_width = 0usize;

    for span in spans {
        let style = span.style;
        let role = span.role;
        let mut segment = String::new();
        let mut index = 0usize;
        while let Some(unit) = next_display_width_unit(&span.text, index) {
            index = unit.end;
            let unit_width = unit.width;
            if row_width.saturating_add(unit_width) > max_width
                && (!row.is_empty() || !segment.is_empty())
            {
                if !segment.is_empty() {
                    row.push(AssistantVisualSpan::styled(
                        std::mem::take(&mut segment),
                        style,
                        role,
                    ));
                }
                rows.push(std::mem::take(&mut row));
                row_width = 0;
            }
            segment.push_str(unit.text);
            row_width = row_width.saturating_add(unit_width);
            if row_width >= max_width {
                row.push(AssistantVisualSpan::styled(
                    std::mem::take(&mut segment),
                    style,
                    role,
                ));
                rows.push(std::mem::take(&mut row));
                row_width = 0;
            }
        }
        if !segment.is_empty() {
            row.push(AssistantVisualSpan::styled(segment, style, role));
        }
    }

    if rows.is_empty() || !row.is_empty() {
        rows.push(row);
    }
    rows
}

#[derive(Debug, Clone, Copy)]
struct DisplayWidthUnit<'a> {
    text: &'a str,
    end: usize,
    width: usize,
}

fn next_display_width_unit(text: &str, start: usize) -> Option<DisplayWidthUnit<'_>> {
    let (offset, unit) = text[start..]
        .grapheme_indices(true)
        .find(|(_, grapheme)| !grapheme.chars().any(char::is_control))?;
    let end = start + offset + unit.len();
    Some(DisplayWidthUnit {
        text: unit,
        end,
        width: UnicodeWidthStr::width(unit),
    })
}

pub(super) fn spans_text(spans: &[Span<'static>]) -> String {
    spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect::<String>()
}

pub(super) fn spans_display_width(spans: &[Span<'static>]) -> usize {
    spans
        .iter()
        .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
        .sum()
}

fn blank_visual_line(_card: &TranscriptCard, width: u16) -> TranscriptVisualLine {
    TranscriptVisualLine {
        line: Line::from(Span::styled(
            " ".repeat(usize::from(width)),
            MATRIX_GREEN.pane().bg(MATRIX_GREEN.background),
        )),
        copy_text: String::new(),
        copy_byte_range: None,
        copyable: true,
        copy_continuation: false,
        visual_copy_column_offset: 0,
        media: None,
    }
}

fn pad_full_width(text: String, width: u16) -> String {
    let width = usize::from(width);
    let mut text = truncate_to_display_width(&text, width);
    let padding = width.saturating_sub(UnicodeWidthStr::width(text.as_str()));
    text.push_str(&" ".repeat(padding));
    text
}

fn truncate_to_display_width(text: &str, max_width: usize) -> String {
    let mut out = String::new();
    let mut width = 0usize;
    let mut index = 0usize;
    while let Some(unit) = next_display_width_unit(text, index) {
        if width.saturating_add(unit.width) > max_width {
            break;
        }
        out.push_str(unit.text);
        width = width.saturating_add(unit.width);
        index = unit.end;
    }
    out
}

fn role_label_style(role: TranscriptCardRole, active: bool) -> Style {
    match role {
        TranscriptCardRole::Error => MATRIX_GREEN.transcript_error_label(),
        TranscriptCardRole::Session
        | TranscriptCardRole::Bash
        | TranscriptCardRole::Diagnostic
        | TranscriptCardRole::Compaction
        | TranscriptCardRole::Empty => MATRIX_GREEN.muted(active),
        TranscriptCardRole::Reasoning => MATRIX_GREEN.dim(active).add_modifier(Modifier::BOLD),
        TranscriptCardRole::Tool
        | TranscriptCardRole::HashEdit
        | TranscriptCardRole::Write
        | TranscriptCardRole::ViewImage
        | TranscriptCardRole::Read
        | TranscriptCardRole::Grep
        | TranscriptCardRole::AstGrep
        | TranscriptCardRole::CodeSearch
        | TranscriptCardRole::WebSearch
        | TranscriptCardRole::Find
        | TranscriptCardRole::ListFiles
        | TranscriptCardRole::RepoMap
        | TranscriptCardRole::SubagentBatch
        | TranscriptCardRole::UserPrompt
        | TranscriptCardRole::Assistant => MATRIX_GREEN.accent(active).add_modifier(Modifier::BOLD),
    }
}

fn role_body_style(role: TranscriptCardRole, _active: bool) -> Style {
    match role {
        TranscriptCardRole::UserPrompt | TranscriptCardRole::Bash => {
            MATRIX_GREEN.transcript_user_body()
        }
        TranscriptCardRole::Tool
        | TranscriptCardRole::HashEdit
        | TranscriptCardRole::Write
        | TranscriptCardRole::ViewImage
        | TranscriptCardRole::Read
        | TranscriptCardRole::Grep
        | TranscriptCardRole::AstGrep
        | TranscriptCardRole::CodeSearch
        | TranscriptCardRole::WebSearch
        | TranscriptCardRole::Find
        | TranscriptCardRole::ListFiles
        | TranscriptCardRole::RepoMap
        | TranscriptCardRole::SubagentBatch => MATRIX_GREEN.transcript_tool_body(),
        TranscriptCardRole::Error => MATRIX_GREEN.transcript_error_body(),
        TranscriptCardRole::Session
        | TranscriptCardRole::Diagnostic
        | TranscriptCardRole::Compaction => MATRIX_GREEN.transcript_session_body(),
        TranscriptCardRole::Reasoning => MATRIX_GREEN.dim(false),
        TranscriptCardRole::Assistant | TranscriptCardRole::Empty => MATRIX_GREEN.pane(),
    }
}

fn card_body_background(role: TranscriptCardRole) -> ratatui::style::Color {
    if role == TranscriptCardRole::Error {
        MATRIX_GREEN.error_bg
    } else {
        MATRIX_GREEN.panel
    }
}

fn display_status_mark(card: &TranscriptCard) -> &'static str {
    match card.role {
        TranscriptCardRole::Assistant
        | TranscriptCardRole::UserPrompt
        | TranscriptCardRole::Bash
        | TranscriptCardRole::Reasoning => "",
        _ => status_mark(card.status),
    }
}

pub(super) fn status_mark(status: TranscriptCardStatus) -> &'static str {
    match status {
        TranscriptCardStatus::Running => activity_status_mark(ActivityStatus::Running),
        TranscriptCardStatus::Success => activity_status_mark(ActivityStatus::Success),
        TranscriptCardStatus::Failed => activity_status_mark(ActivityStatus::Failed),
        TranscriptCardStatus::Canceled => activity_status_mark(ActivityStatus::Canceled),
        TranscriptCardStatus::None => "",
    }
}
