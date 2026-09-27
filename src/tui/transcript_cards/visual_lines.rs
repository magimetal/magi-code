mod streaming;
#[cfg(test)]
mod streaming_tests;
pub(crate) use streaming::StreamingBody;
mod tables;

use super::{
    TRANSCRIPT_VIEWPORT_OVERSCAN_ROWS,
    projection::{
        ProjectedTranscriptCard, TranscriptCard, TranscriptCardChild, TranscriptCardRole,
        TranscriptCardStatus, project_card_spans, project_card_spans_reverse_from, project_cards,
    },
};
use crate::{
    output::ActivityStatus,
    rendering::DisplayRole,
    tui::{
        normalize_inline_separators,
        state::{MissionControlState, activity_status_mark},
        theme::MissionControlTheme,
        transcript,
    },
};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
#[cfg(test)]
use std::cell::Cell;
use std::{cell::Ref, ops::Range, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[cfg(test)]
thread_local! {
    static VISUAL_BLOCK_REBUILDS: Cell<usize> = const { Cell::new(0) };
    static VISUAL_ROW_MEASUREMENTS: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
pub(super) mod test_support;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TranscriptHitTarget {
    SelectTask {
        batch_id: crate::output::ActivityId,
        task_id: crate::output::ActivityId,
    },
    OpenTranscript {
        batch_id: crate::output::ActivityId,
        task_id: crate::output::ActivityId,
    },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranscriptHitRegion {
    pub(crate) columns: Range<u16>,
    pub(crate) target: TranscriptHitTarget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranscriptVisualLine {
    pub(crate) image_row: Option<crate::tui::images::ImageRow>,
    pub(crate) line: Line<'static>,
    pub(crate) copy_text: String,
    pub(crate) copy_byte_range: Option<(usize, usize)>,
    pub(crate) copyable: bool,
    pub(crate) copy_continuation: bool,
    pub(crate) hit_regions: Vec<TranscriptHitRegion>,
    pub(crate) visual_copy_column_offset: u16,
    pub(crate) visual_copy_byte_boundaries: Vec<usize>,
    pub(crate) status_indicators: Vec<(u16, Option<crate::output::ActivityId>)>,
}

pub(super) fn visit_visual_lines<T>(
    state: &MissionControlState,
    width: u16,
    mut visit: impl FnMut(&TranscriptVisualLine, usize) -> Option<T>,
) -> Option<T> {
    let width = width.max(1);
    if state.transcript.is_empty() {
        return visual_lines(state, width)
            .iter()
            .find_map(|line| visit(line, visual_line_rows(line, width)));
    }
    for span in project_card_spans(state) {
        let block = cached_card_visual_block(state, &span, width);
        if let Some(result) = block.visit_lines(0..block.rows, |line, _, rows, _| visit(line, rows))
        {
            return Some(result);
        }
    }
    visit(
        &transcript_bottom_padding_visual_line(width, state.theme),
        1,
    )
}

pub(crate) fn visual_lines(state: &MissionControlState, width: u16) -> Vec<TranscriptVisualLine> {
    visual_lines_with_rows(state, width).0
}

fn visual_lines_with_rows(
    state: &MissionControlState,
    width: u16,
) -> (Vec<TranscriptVisualLine>, usize) {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut rows = 0usize;
    if state.transcript.is_empty() {
        let card = project_cards(state).pop().expect("empty transcript card");
        append_wide_card_lines(
            state,
            &mut lines,
            &card,
            0,
            state.is_transcript_focused(),
            width,
            None,
        );
        rows = lines.iter().map(|line| visual_line_rows(line, width)).sum();
    } else {
        for span in project_card_spans(state) {
            let block = cached_card_visual_block(state, &span, width);
            rows = rows.saturating_add(block.rows);
            block.visit_lines(0..block.rows, |line, _, _, _| {
                lines.push(line.clone());
                None::<()>
            });
        }
    }
    lines.push(transcript_bottom_padding_visual_line(width, state.theme));
    rows = rows.saturating_add(1);
    annotate_copy_byte_ranges(&mut lines);
    (lines, rows)
}

pub(crate) fn cached_visual_lines_ref(
    state: &MissionControlState,
    width: u16,
) -> Ref<'_, Vec<TranscriptVisualLine>> {
    let width = width.max(1);
    let generation = state.transcript_visual_generation();
    let theme_revision = state.theme_revision();
    let active = state.is_transcript_focused();
    let needs_refresh = state
        .transcript_cache
        .borrow()
        .visual_lines
        .get(&width)
        .is_none_or(|cached| {
            cached.generation != generation
                || cached.theme_revision != theme_revision
                || cached.active != active
        });

    if needs_refresh {
        let (lines, rows) = visual_lines_with_rows(state, width);
        let mut cache = state.transcript_cache.borrow_mut();
        cache.touch_visual_width(width);
        cache.visual_lines.insert(
            width,
            transcript::CachedTranscriptVisualLines {
                generation,
                theme_revision,
                active,
                lines,
                rows,
            },
        );
    } else {
        state
            .transcript_cache
            .borrow_mut()
            .touch_visual_width(width);
    }
    Ref::map(state.transcript_cache.borrow(), |cache| {
        &cache
            .visual_lines
            .get(&width)
            .expect("transcript visual lines cached")
            .lines
    })
}

pub(crate) fn cached_visual_rows(state: &MissionControlState, width: u16) -> usize {
    let width = width.max(1);
    if state.active_assistant_transcript_index().is_some() {
        return project_card_spans(state)
            .map(|span| cached_card_visual_block(state, &span, width).rows)
            .fold(1usize, usize::saturating_add);
    }
    let _ = cached_visual_lines_ref(state, width);
    state
        .transcript_cache
        .borrow()
        .visual_lines
        .get(&width)
        .map(|cached| cached.rows)
        .unwrap_or_default()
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
    pub(crate) image_rows: Vec<(usize, crate::tui::images::ImageRow)>,
    pub(crate) scroll_offset: usize,
    pub(crate) scrollbar: TranscriptScrollbarMetrics,
}

#[derive(Debug, Clone)]
pub(crate) struct VisibleTranscriptVisualLines {
    pub(crate) lines: Vec<TranscriptVisualLine>,
    pub(crate) scroll_offset: usize,
    pub(crate) scrollbar: TranscriptScrollbarMetrics,
    #[cfg(test)]
    pub(crate) has_overflow_above: bool,
    #[cfg(test)]
    pub(crate) visual_start_row: usize,
}

fn annotate_copy_byte_ranges(lines: &mut [TranscriptVisualLine]) {
    let mut byte_base = 0;
    let mut copy_line_seen = false;
    for line in lines {
        line.copy_byte_range = advance_copy_byte_range(line, &mut byte_base, &mut copy_line_seen);
    }
}

fn advance_copy_byte_range(
    line: &TranscriptVisualLine,
    byte_base: &mut usize,
    copy_line_seen: &mut bool,
) -> Option<(usize, usize)> {
    if !line.copyable {
        return None;
    }
    if !line.copy_continuation && *copy_line_seen {
        *byte_base = byte_base.saturating_add(1);
    }
    *copy_line_seen = true;
    let start = *byte_base;
    *byte_base = byte_base.saturating_add(line.copy_text.len());
    Some((start, *byte_base))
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
            #[cfg(test)]
            has_overflow_above: visible_start > 0,
            #[cfg(test)]
            visual_start_row: visible_start,
            lines: visible_lines,
            scroll_offset,
            scrollbar: TranscriptScrollbarMetrics::new(
                current_row,
                visible_start,
                usize::from(visible_rows),
            ),
        };
    }

    let mut byte_base = 0usize;
    let mut copy_line_seen = false;
    for span in project_card_spans(state) {
        if current_row >= stop_row {
            break;
        }
        let block = cached_card_visual_block(state, &span, width);
        byte_base = byte_base.saturating_add(usize::from(copy_line_seen));
        block.visit_lines(
            visible_start.saturating_sub(current_row)..visible_end.saturating_sub(current_row),
            |line, row, _, copy| {
                if visible_lines.is_empty() {
                    scroll_offset = visible_start.saturating_sub(current_row + row);
                }
                let mut line = line.clone();
                line.copy_byte_range =
                    copy.map(|(start, end)| (byte_base + start, byte_base + end));
                visible_lines.push(line);
                None::<()>
            },
        );
        byte_base = byte_base.saturating_add(block.copy_bytes());
        copy_line_seen = true;
        current_row = current_row.saturating_add(block.rows);
    }
    append_visible_visual_line_with_rows(
        transcript_bottom_padding_visual_line(width, state.theme),
        1,
        visible_start,
        visible_end,
        &mut current_row,
        &mut visible_lines,
        &mut scroll_offset,
    );
    VisibleTranscriptVisualLines {
        #[cfg(test)]
        has_overflow_above: visible_start > 0,
        lines: visible_lines,
        scroll_offset,
        scrollbar: TranscriptScrollbarMetrics::new(
            current_row,
            visible_start,
            usize::from(visible_rows),
        ),
        #[cfg(test)]
        visual_start_row: visible_start,
    }
}

pub(crate) fn visible_anchored_scrollback_visual_lines(
    state: &MissionControlState,
    width: u16,
    visible_rows: u16,
) -> VisibleTranscriptVisualLines {
    scrollback_visual_lines(
        state,
        width,
        visible_rows,
        state.transcript_scroll_offset(),
        true,
    )
}

fn scrollback_visual_lines(
    state: &MissionControlState,
    width: u16,
    visible_rows: u16,
    mut scrollback_rows: usize,
    anchor_viewport: bool,
) -> VisibleTranscriptVisualLines {
    let width = width.max(1);
    let visible_rows = usize::from(visible_rows);
    let anchor = state
        .transcript_scroll_anchor
        .get()
        .filter(|_| anchor_viewport && scrollback_rows > 0);
    if state.transcript.is_empty() {
        return visible_visual_lines_windowed(state, width, 0, visible_rows as u16);
    }

    let mut index = {
        let mut cache = state.transcript_cache.borrow_mut();
        let cached_index = cache.history_indices.remove(&width).filter(|index| {
            index.generation == state.transcript_visual_generation()
                && index.source_start == state.transcript_absolute_index(0)
                && index.source_len == state.transcript.len()
                && index.theme_revision == state.theme_revision()
                && index.active == state.is_transcript_focused()
                && index.subagent_card_rows == state.subagent_card_rows()
        });
        if cached_index.is_none() {
            // Exact heights from a previous source range are no longer exact.
            cache.scrollbar_rows.remove(&width);
        }
        cached_index.unwrap_or_else(|| transcript::CachedTranscriptHistoryIndex {
            generation: state.transcript_visual_generation(),
            source_start: state.transcript_absolute_index(0),
            source_len: state.transcript.len(),
            theme_revision: state.theme_revision(),
            active: state.is_transcript_focused(),
            subagent_card_rows: state.subagent_card_rows(),
            next_entry: state.transcript.len(),
            ..Default::default()
        })
    };
    if let Some(anchor) = anchor {
        let local_entry = state.transcript_local_index(anchor.entry_index);
        let target_entry = local_entry.unwrap_or(0);
        extend_history_index(state, width, &mut index, 0, target_entry);
        let block_index = index
            .entry_indices
            .partition_point(|&entry| entry > target_entry);
        if let Some(block) = index.blocks.get(block_index) {
            let row = if local_entry.is_some() {
                anchor.row.min(block.rows.saturating_sub(1))
            } else {
                0
            };
            let anchored_scrollback = index.cumulative_rows[block_index]
                .saturating_sub(row)
                .saturating_sub(visible_rows);
            // Apply user movement relative to the last painted row, not a growing tail.
            scrollback_rows = if scrollback_rows >= anchor.scrollback_rows {
                anchored_scrollback.saturating_add(scrollback_rows - anchor.scrollback_rows)
            } else {
                anchored_scrollback.saturating_sub(anchor.scrollback_rows - scrollback_rows)
            };
        }
    }
    let target_rows = visible_rows
        .saturating_add(scrollback_rows)
        .saturating_add(usize::from(TRANSCRIPT_VIEWPORT_OVERSCAN_ROWS));
    extend_history_index(
        state,
        width,
        &mut index,
        target_rows,
        state.transcript.len(),
    );
    let collected_rows = index.cumulative_rows.last().copied().unwrap_or(1);
    let reached_start = index.next_entry == 0;
    let consumed_source_rows = state.transcript.len().saturating_sub(index.next_entry);
    let scrollback_rows = scrollback_rows.min(collected_rows.saturating_sub(visible_rows));
    let start = index
        .cumulative_rows
        .partition_point(|&rows| rows <= scrollback_rows);
    let end = index
        .cumulative_rows
        .partition_point(|&rows| rows < target_rows)
        .saturating_add(1)
        .min(index.blocks.len());
    let window_rows = if end == 0 {
        1
    } else {
        index.cumulative_rows[end - 1]
    };
    let blocks = index.blocks[start..end].to_vec();
    if anchor_viewport && visible_rows > 0 {
        // Resizing or shrinking content must not resume following without user input.
        let stored_scrollback = scrollback_rows.max(usize::from(
            anchor.is_some_and(|anchor| anchor.scrollback_rows > 0),
        ));
        state.transcript_tail_distance.set(stored_scrollback);
        let top_from_tail = visible_rows.saturating_add(scrollback_rows);
        let block_index = index
            .cumulative_rows
            .partition_point(|&rows| rows < top_from_tail)
            .min(index.blocks.len().saturating_sub(1));
        state
            .transcript_scroll_anchor
            .set(index.entry_indices.get(block_index).and_then(|&entry| {
                Some(transcript::TranscriptScrollAnchor {
                    entry_index: state.transcript_absolute_index(entry)?,
                    row: index.cumulative_rows[block_index].saturating_sub(top_from_tail),
                    scrollback_rows: stored_scrollback,
                })
            }));
    }
    state
        .transcript_cache
        .borrow_mut()
        .history_indices
        .insert(width, index);
    let estimated_total_rows = if reached_start {
        collected_rows
    } else {
        collected_rows
            .saturating_sub(1)
            .saturating_mul(state.transcript.len())
            .div_ceil(consumed_source_rows.max(1))
            .saturating_add(1)
            .max(
                visible_rows
                    .saturating_add(scrollback_rows)
                    .saturating_add(1),
            )
    };
    let total_rows = {
        let mut cache = state.transcript_cache.borrow_mut();
        cache.touch_visual_width(width);
        // Refine windowed estimates while scrolling, then keep the exact full-range
        // measurement once the start of the transcript has been reached.
        let measurement = cache.scrollbar_rows.entry(width).or_insert(
            transcript::CachedTranscriptScrollbarRows {
                rows: estimated_total_rows,
                exact: reached_start,
            },
        );
        if !measurement.exact {
            measurement.rows = estimated_total_rows;
            measurement.exact = reached_start;
        }
        measurement.rows
    };
    let viewport_length = visible_rows;
    let position = total_rows
        .saturating_sub(viewport_length)
        .saturating_sub(scrollback_rows);
    let visible_start = window_rows
        .saturating_sub(visible_rows)
        .saturating_sub(scrollback_rows);
    let mut visible = visible_visual_lines_from_cached_blocks(
        blocks,
        transcript_bottom_padding_visual_line(width, state.theme),
        visible_start,
        visible_rows as u16,
    );
    #[cfg(test)]
    {
        visible.has_overflow_above = !reached_start || visible_start > 0;
    }
    visible.scrollbar = TranscriptScrollbarMetrics::new(total_rows, position, viewport_length);
    visible
}

fn extend_history_index(
    state: &MissionControlState,
    width: u16,
    index: &mut transcript::CachedTranscriptHistoryIndex,
    target_rows: usize,
    target_entry: usize,
) {
    let mut collected_rows = index.cumulative_rows.last().copied().unwrap_or(1);
    if collected_rows >= target_rows && index.next_entry <= target_entry {
        return;
    }
    for span in project_card_spans_reverse_from(state, index.next_entry) {
        let block = cached_card_visual_block(state, &span, width);
        collected_rows = collected_rows.saturating_add(block.rows);
        index.next_entry = span.first_entry_index;
        index.entry_indices.push(span.first_entry_index);
        index.blocks.push(block);
        index.cumulative_rows.push(collected_rows);
        if collected_rows >= target_rows && index.next_entry <= target_entry {
            break;
        }
    }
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
    append_visible_visual_line_with_rows(
        line,
        rows,
        visible_start,
        visible_end,
        current_row,
        visible_lines,
        scroll_offset,
    );
}

fn append_visible_visual_line_with_rows(
    line: TranscriptVisualLine,
    rows: usize,
    visible_start: usize,
    visible_end: usize,
    current_row: &mut usize,
    visible_lines: &mut Vec<TranscriptVisualLine>,
    scroll_offset: &mut usize,
) {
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

fn visible_visual_lines_from_cached_blocks(
    blocks: Vec<Arc<transcript::CachedTranscriptVisualBlock>>,
    bottom_padding: TranscriptVisualLine,
    visible_start: usize,
    visible_rows: u16,
) -> VisibleTranscriptVisualLines {
    let visible_end = visible_start.saturating_add(usize::from(visible_rows));
    let mut current_row = 0usize;
    let mut visible_lines = Vec::new();
    let mut scroll_offset = 0usize;

    for block in blocks.into_iter().rev() {
        if current_row >= visible_end {
            break;
        }
        block.visit_lines(
            visible_start.saturating_sub(current_row)..visible_end.saturating_sub(current_row),
            |line, row, _, _| {
                if visible_lines.is_empty() {
                    scroll_offset = visible_start.saturating_sub(current_row + row);
                }
                visible_lines.push(line.clone());
                None::<()>
            },
        );
        current_row = current_row.saturating_add(block.rows);
    }
    append_visible_visual_line_with_rows(
        bottom_padding,
        1,
        visible_start,
        visible_end,
        &mut current_row,
        &mut visible_lines,
        &mut scroll_offset,
    );

    VisibleTranscriptVisualLines {
        lines: visible_lines,
        scroll_offset,
        #[cfg(test)]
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

fn cached_card_visual_block(
    state: &MissionControlState,
    span: &ProjectedTranscriptCard,
    width: u16,
) -> Arc<transcript::CachedTranscriptVisualBlock> {
    let width = width.max(1);
    let entry_index = span.first_entry_index;
    let cache_index = state
        .transcript_absolute_index(entry_index)
        .unwrap_or(entry_index);
    let active = state.is_transcript_focused();
    let prepend_blank = entry_index > 0;
    let theme_revision = state.theme_revision();
    let subagent_card_rows = if span.card.role == TranscriptCardRole::SubagentBatch {
        state.subagent_card_rows()
    } else {
        0
    };

    let previous = {
        let mut cache = state.transcript_cache.borrow_mut();
        cache.touch_visual_width(width);
        if let Some(block) = cache
            .visual_blocks
            .get(&width)
            .and_then(|blocks| blocks.get(&cache_index))
            .filter(|block| {
                block.content_marker == span.content_marker
                    && block.theme_revision == theme_revision
                    && block.active == active
                    && block.prepend_blank == prepend_blank
                    && block.subagent_card_rows == subagent_card_rows
            })
        {
            return Arc::clone(block);
        }
        if cache
            .streaming_reuse
            .as_ref()
            .is_some_and(|(_, index, _)| *index == cache_index)
        {
            cache
                .streaming_reuse
                .take()
                .filter(|(old_width, _, block)| {
                    *old_width == width
                        && block.theme_revision == theme_revision
                        && block.active == active
                        && block.prepend_blank == prepend_blank
                        && block.subagent_card_rows == subagent_card_rows
                })
                .map(|(_, _, block)| block)
        } else {
            None
        }
    };

    #[cfg(test)]
    VISUAL_BLOCK_REBUILDS.with(|count| count.set(count.get().saturating_add(1)));
    let lines = card_visual_lines_uncached(
        state,
        &span.card,
        entry_index,
        active,
        width,
        prepend_blank,
        None,
    );
    let streaming = streaming::is_windowed(&span.card).then(|| {
        StreamingBody::new(
            Arc::clone(&span.card),
            width,
            state.theme,
            active,
            previous.as_ref().and_then(|block| block.streaming.as_ref()),
        )
    });
    drop(previous);
    let line_rows = lines
        .iter()
        .map(|line| visual_line_rows(line, width))
        .collect::<Vec<_>>();
    let rows =
        line_rows.iter().copied().sum::<usize>() + streaming.as_ref().map_or(0, |body| body.rows);
    let block = Arc::new(transcript::CachedTranscriptVisualBlock {
        content_marker: span.content_marker,
        theme_revision,
        active,
        prepend_blank,
        subagent_card_rows,
        lines,
        line_rows,
        rows,
        streaming,
    });
    state
        .transcript_cache
        .borrow_mut()
        .insert_visual_block(width, cache_index, Arc::clone(&block));
    block
}

pub(crate) fn activity_card_visual_lines(
    state: &MissionControlState,
    node: &crate::tui::activity::ActivityNode,
    width: u16,
    prepend_blank: bool,
) -> Vec<TranscriptVisualLine> {
    let card = super::projection::project_activity_card(state, node);
    card_visual_lines_uncached(
        state,
        &card,
        usize::MAX,
        false,
        width.max(1),
        prepend_blank,
        Some(node),
    )
}

pub(crate) fn activity_viewer_notice_visual_line(
    state: &MissionControlState,
    width: u16,
    text: impl Into<String>,
) -> TranscriptVisualLine {
    let width = width.max(1);
    let style = state.theme.muted(false).bg(state.theme.surface_panel());
    TranscriptVisualLine {
        image_row: None,
        status_indicators: Vec::new(),
        line: wide_body_line(vec![Span::styled(text.into(), style)], width, style),
        copy_text: String::new(),
        copy_byte_range: None,
        copyable: false,
        copy_continuation: false,
        visual_copy_column_offset: 0,
        visual_copy_byte_boundaries: Vec::new(),
        hit_regions: Vec::new(),
    }
}

fn card_visual_lines_uncached(
    state: &MissionControlState,
    card: &TranscriptCard,
    entry_index: usize,
    active: bool,
    width: u16,
    prepend_blank: bool,
    activity_node: Option<&crate::tui::activity::ActivityNode>,
) -> Vec<TranscriptVisualLine> {
    let mut lines = Vec::new();
    if prepend_blank {
        lines.push(transcript_gap_visual_line(width, state.theme));
    }
    append_wide_card_lines(
        state,
        &mut lines,
        card,
        entry_index,
        active,
        width,
        activity_node,
    );
    lines
}

fn append_image_preview_rows(
    state: &MissionControlState,
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    width: u16,
) {
    if !state.images.borrow().enabled() || card.id.entry_index == usize::MAX {
        return;
    }
    let paths = match card.role {
        TranscriptCardRole::Assistant if card.status == TranscriptCardStatus::Success => {
            crate::rendering::markup::image_references(&card.body)
        }
        TranscriptCardRole::ViewImage => {
            // Parameters are references, not authority. The worker revalidates
            // every file against the current view_image policy before reading.
            state
                .transcript_absolute_index(card.id.entry_index)
                .and_then(|index| state.transcript.activity_links().get(&index))
                .and_then(|link| state.nodes.get(&link.activity_id))
                .and_then(|node| node.tool_detail.as_ref())
                .and_then(|detail| detail.params.get("path"))
                .and_then(serde_json::Value::as_str)
                .filter(|path| path.len() <= 4096)
                .map(|path| vec![path.to_string()])
                .unwrap_or_default()
        }
        _ => Vec::new(),
    };
    for path in paths
        .into_iter()
        .filter(|path| crate::tools::is_local_image_reference(path))
    {
        use crate::tui::images::{ImageRow, PREVIEW_PADDING, PREVIEW_ROWS};
        for padded_row in 0..PREVIEW_ROWS + 2 * PREVIEW_PADDING {
            let mut line = transcript_gap_visual_line(width, state.theme);
            line.copyable = false;
            line.image_row = padded_row
                .checked_sub(PREVIEW_PADDING)
                .filter(|row| *row < PREVIEW_ROWS)
                .map(|row| ImageRow {
                    path: path.clone(),
                    row,
                });
            // Replace the gap spans as well as the line style: span backgrounds
            // otherwise override the card background. Keep image rows text-free.
            line.line = Line::styled(
                " ".repeat(usize::from(width)),
                state
                    .theme
                    .pane()
                    .bg(card_body_background(card.role, state.theme)),
            );
            lines.push(line);
        }
    }
}

pub(crate) fn rendered_line_text(line: &Line<'static>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect::<String>()
}

pub(crate) fn visual_line_rows(line: &TranscriptVisualLine, width: u16) -> usize {
    #[cfg(test)]
    VISUAL_ROW_MEASUREMENTS.with(|count| count.set(count.get().saturating_add(1)));
    transcript::ratatui_wrapped_line_rows(vec![line.line.clone()], width)
}

fn card_header_title(card: &TranscriptCard) -> String {
    if card.role == TranscriptCardRole::SubagentBatch {
        return subagent_card_header_text(card);
    }

    let title = if card.role == TranscriptCardRole::Tool {
        format!("Tool • {}", card.title)
    } else {
        card.title.clone()
    };
    normalize_inline_separators(&title)
}

fn subagent_card_header_text(card: &TranscriptCard) -> String {
    let Some(subagent_card) = &card.subagent_card else {
        return "Subagents".to_string();
    };
    let mut parts = vec![format!(
        "Subagents • {}/{} settled",
        subagent_card.done + subagent_card.failed,
        subagent_card.total
    )];
    if subagent_card.running > 0 {
        parts.push(format!("RUN{}", subagent_card.running));
    }
    if subagent_card.failed > 0 {
        parts.push(format!("FAIL{}", subagent_card.failed));
    }
    let waiting = subagent_card
        .total
        .saturating_sub(subagent_card.done + subagent_card.failed + subagent_card.running);
    if waiting > 0 {
        parts.push(format!("WAIT{waiting}"));
    }
    parts.join(" • ")
}

fn transcript_timestamp_text(state: &MissionControlState, entry_index: usize) -> Option<String> {
    state
        .transcript_timestamp(entry_index)
        .map(|timestamp| timestamp.format("%H:%M:%S").to_string())
}

fn timestamp_header_style(
    role: TranscriptCardRole,
    active: bool,
    theme: MissionControlTheme,
) -> Style {
    theme
        .muted(active)
        .bg(card_header_background(role, theme))
        .add_modifier(Modifier::DIM)
}

fn append_wide_card_lines(
    state: &MissionControlState,
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    entry_index: usize,
    active: bool,
    width: u16,
    activity_node: Option<&crate::tui::activity::ActivityNode>,
) {
    let theme = state.theme;
    let timestamp = transcript_timestamp_text(state, entry_index);
    let body_style =
        role_body_style(card.role, active, theme).bg(card_body_background(card.role, theme));
    if card.role == TranscriptCardRole::UserPrompt {
        append_user_prompt_lines(
            lines,
            state,
            card,
            body_style,
            width,
            timestamp.as_deref(),
            active,
        );
        return;
    }

    let label_style =
        role_label_style(card.role, active, theme).bg(card_header_background(card.role, theme));
    let title = card_header_title(card);
    let status = display_status_mark(card);
    let display_width = usize::from(width);
    let timestamp_trailing_width = usize::from(display_width > 1);
    let timestamp_text = timestamp
        .as_deref()
        .map(|timestamp| {
            truncate_to_display_width(timestamp, display_width - timestamp_trailing_width)
        })
        .filter(|timestamp| !timestamp.is_empty());
    let timestamp_width = timestamp_text
        .as_deref()
        .map(UnicodeWidthStr::width)
        .unwrap_or(0);
    let timestamp_start = display_width
        .saturating_sub(timestamp_width)
        .saturating_sub(timestamp_trailing_width);
    let prefix_limit = if timestamp_width == 0 {
        display_width
    } else {
        timestamp_start.saturating_sub(usize::from(timestamp_start > 0))
    };
    let leading_width = usize::from(prefix_limit > 0);
    let content_width = prefix_limit.saturating_sub(leading_width);
    let status_width = UnicodeWidthStr::width(status);
    let status_visible = !status.is_empty() && content_width >= status_width;
    let title_width = if status_visible {
        content_width
            .saturating_sub(status_width)
            .saturating_sub(usize::from(content_width > status_width))
    } else {
        content_width
    };
    let title_text = truncate_to_display_width(&title, title_width);
    let header_background = card_header_background(card.role, theme);
    let copy_text = if timestamp_width > 0 {
        let mut copy_text = String::new();
        if status_visible {
            copy_text.push_str(status);
            if content_width > status_width {
                copy_text.push(' ');
            }
        }
        copy_text.push_str(&title_text);
        copy_text
    } else if status.is_empty() {
        title.clone()
    } else {
        format!("{status} {title}")
    };

    let mut header_spans = Vec::new();
    if leading_width > 0 {
        header_spans.push(Span::styled(
            " ".repeat(leading_width),
            Style::default().bg(header_background),
        ));
    }
    if status_visible {
        header_spans.push(Span::styled(
            status.to_string(),
            status_header_style(card.status, theme).bg(header_background),
        ));
        if content_width > status_width {
            header_spans.push(Span::styled(" ", label_style));
        }
    }
    if !title_text.is_empty() {
        header_spans.push(Span::styled(title_text, label_style));
    }
    let used = spans_display_width(&header_spans);
    if timestamp_width > 0 {
        let padding = timestamp_start.saturating_sub(used);
        if padding > 0 {
            header_spans.push(Span::styled(
                " ".repeat(padding),
                Style::default().bg(header_background),
            ));
        }
        header_spans.push(Span::styled(
            timestamp_text.expect("timestamp width implies timestamp text"),
            timestamp_header_style(card.role, active, theme),
        ));
        header_spans.push(Span::styled(
            " ".repeat(timestamp_trailing_width),
            Style::default().bg(header_background),
        ));
    } else {
        header_spans = pad_full_width_spans(header_spans, width);
    }
    lines.push(TranscriptVisualLine {
        image_row: None,
        status_indicators: if status_visible
            && matches!(
                card.status,
                TranscriptCardStatus::Running | TranscriptCardStatus::Success
            ) {
            vec![(
                display_width_to_u16(leading_width),
                state
                    .transcript
                    .activity_links()
                    .get(&card.id.entry_index)
                    .map(|link| link.activity_id.clone()),
            )]
        } else {
            Vec::new()
        },
        line: Line::from(header_spans),
        copy_text,
        copy_byte_range: None,
        copyable: true,
        copy_continuation: false,
        visual_copy_column_offset: display_width_to_u16(leading_width),
        visual_copy_byte_boundaries: Vec::new(),
        hit_regions: Vec::new(),
    });
    push_body_blank(lines, card, width, theme);
    append_card_body_lines(lines, state, card, active, body_style, width);
    append_image_preview_rows(state, lines, card, width);
    push_card_token_footer(lines, state, card, active, width, theme, activity_node);
}
fn push_body_blank(
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    width: u16,
    theme: MissionControlTheme,
) {
    push_styled_blank(lines, width, card_body_background(card.role, theme));
}

fn push_styled_blank(lines: &mut Vec<TranscriptVisualLine>, width: u16, background: Color) {
    lines.push(TranscriptVisualLine {
        image_row: None,
        status_indicators: Vec::new(),
        line: Line::from(Span::styled(
            " ".repeat(usize::from(width)),
            Style::default().bg(background),
        )),
        copy_text: String::new(),
        copy_byte_range: None,
        copyable: false,
        copy_continuation: false,
        visual_copy_column_offset: 0,
        visual_copy_byte_boundaries: Vec::new(),
        hit_regions: Vec::new(),
    });
}

fn push_card_token_footer(
    lines: &mut Vec<TranscriptVisualLine>,
    state: &MissionControlState,
    card: &TranscriptCard,
    active: bool,
    width: u16,
    theme: MissionControlTheme,
    activity_node: Option<&crate::tui::activity::ActivityNode>,
) {
    let Some(text) = card_token_footer(state, card, activity_node) else {
        push_body_blank(lines, card, width, theme);
        return;
    };
    let display_width = usize::from(width);
    let right_padding = usize::from(width >= 3);
    let text_width = UnicodeWidthStr::width(text.as_str());
    if text_width.saturating_add(right_padding) > display_width {
        push_body_blank(lines, card, width, theme);
        return;
    }
    let background = card_body_background(card.role, theme);
    let leading = display_width.saturating_sub(text_width + right_padding);
    let style = theme
        .muted(active)
        .bg(background)
        .add_modifier(Modifier::DIM);
    lines.push(TranscriptVisualLine {
        image_row: None,
        status_indicators: Vec::new(),
        line: Line::from(vec![
            Span::styled(" ".repeat(leading), Style::default().bg(background)),
            Span::styled(text, style),
            Span::styled(" ".repeat(right_padding), Style::default().bg(background)),
        ]),
        copy_text: String::new(),
        copy_byte_range: None,
        copyable: false,
        copy_continuation: false,
        visual_copy_column_offset: 0,
        visual_copy_byte_boundaries: Vec::new(),
        hit_regions: Vec::new(),
    });
}

fn card_token_footer(
    state: &MissionControlState,
    card: &TranscriptCard,
    activity_node: Option<&crate::tui::activity::ActivityNode>,
) -> Option<String> {
    let estimate =
        |text: &str| (!text.is_empty()).then(|| crate::context::estimate_text_tokens(text) as u64);
    match card.role {
        TranscriptCardRole::UserPrompt => estimate(&card.body)
            .map(|tokens| format!("≈{} in", crate::tui::usage_format::compact_tokens(tokens))),
        TranscriptCardRole::Assistant => estimate(&card.body)
            .map(|tokens| format!("≈{} out", crate::tui::usage_format::compact_tokens(tokens))),
        TranscriptCardRole::Bash
        | TranscriptCardRole::Read
        | TranscriptCardRole::Grep
        | TranscriptCardRole::AstGrep
        | TranscriptCardRole::Find
        | TranscriptCardRole::ListFiles
        | TranscriptCardRole::Web
        | TranscriptCardRole::MagiControl
        | TranscriptCardRole::Tool
        | TranscriptCardRole::Write
        | TranscriptCardRole::HashEdit
        | TranscriptCardRole::ViewImage => {
            let detail = activity_node
                .and_then(|node| node.tool_detail.as_ref())
                .or_else(|| {
                    state
                        .transcript_absolute_index(card.id.entry_index)
                        .and_then(|index| state.transcript.activity_links().get(&index))
                        .and_then(|link| state.nodes.get(&link.activity_id))
                        .and_then(|node| node.tool_detail.as_ref())
                })?;
            let input = estimate(detail.output.as_ref());
            let output = serde_json::to_string(&detail.params)
                .ok()
                .and_then(|params| estimate(&params));
            match (output, input) {
                (Some(output), Some(input)) => Some(format!(
                    "≈{} out · ≈{} in",
                    crate::tui::usage_format::compact_tokens(output),
                    crate::tui::usage_format::compact_tokens(input)
                )),
                (Some(tokens), None) => Some(format!(
                    "≈{} out",
                    crate::tui::usage_format::compact_tokens(tokens)
                )),
                (None, Some(tokens)) => Some(format!(
                    "≈{} in",
                    crate::tui::usage_format::compact_tokens(tokens)
                )),
                (None, None) => None,
            }
        }
        _ => None,
    }
}

fn horizontal_padding(width: u16) -> (usize, usize) {
    if width >= 3 { (1, 1) } else { (0, 0) }
}

fn user_prompt_horizontal_padding(width: u16) -> usize {
    usize::from(width.saturating_sub(1) / 2).min(2)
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

fn append_display_body_line(
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    line: &crate::rendering::DisplayLine,
    theme: MissionControlTheme,
    body_style: Style,
    width: u16,
) {
    if let Some(table) = &line.table {
        let available = body_wrap_width(width);
        let indent = available.saturating_sub(1).min(2);
        for mut row in tables::layout_table(table, available - indent, theme, card.role) {
            row.insert(
                0,
                AssistantVisualSpan::styled(" ".repeat(indent), body_style, None),
            );
            push_wide_assistant_spans(lines, card, row, true, width, body_style);
        }
        return;
    }
    let mut spans = Vec::with_capacity(line.spans.len().saturating_add(1));
    let assistant = card.role == TranscriptCardRole::Assistant;
    if assistant {
        spans.push(AssistantVisualSpan::styled(
            "  ",
            theme.pane().bg(card_body_background(card.role, theme)),
            None,
        ));
    }
    let body_style = if card.role == TranscriptCardRole::CodeMode {
        match line.spans.first().and_then(|span| span.text.chars().next()) {
            Some('✓') => body_style.fg(theme.activity_status_color(ActivityStatus::Success)),
            Some('✗') => body_style.fg(theme.activity_status_color(ActivityStatus::Failed)),
            Some('⚠' | '●') => {
                body_style.fg(theme.activity_status_color(ActivityStatus::Running))
            }
            Some('⊘') => body_style.fg(theme.activity_status_color(ActivityStatus::Canceled)),
            _ => body_style,
        }
    } else {
        body_style
    };
    spans.extend(line.spans.iter().enumerate().map(|(index, span)| {
        AssistantVisualSpan::styled(
            if !assistant && index == 0 {
                format!("  {}", span.text)
            } else {
                span.text.clone()
            },
            if span.role == DisplayRole::Plain && !assistant {
                body_style
            } else {
                theme
                    .display_role(span.role)
                    .bg(card_body_background(card.role, theme))
            },
            Some(span.role),
        )
    }));
    push_wide_assistant_spans(lines, card, spans, true, width, body_style);
}

fn push_box_visual_row(
    lines: &mut Vec<TranscriptVisualLine>,
    display: String,
    copy_text: String,
    copy_continuation: bool,
    style: Style,
    width: u16,
    body_style: Style,
) {
    let copyable = !copy_text.is_empty();
    lines.push(TranscriptVisualLine {
        image_row: None,
        status_indicators: Vec::new(),
        line: wide_body_line(vec![Span::styled(display, style)], width, body_style),
        copy_text,
        copy_byte_range: None,
        copyable,
        copy_continuation,
        visual_copy_column_offset: body_line_copy_offset(width, 2),
        visual_copy_byte_boundaries: Vec::new(),
        hit_regions: Vec::new(),
    });
}

fn push_bordered_text_box(
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    text_rows: impl IntoIterator<Item = String>,
    style: Style,
    width: u16,
    body_style: Style,
) {
    let available = body_wrap_width(width);
    if available < 5 {
        for text in text_rows {
            push_text_line(lines, card, text, style, false, width, body_style);
        }

        return;
    }
    push_box_visual_row(
        lines,
        format!("╭{}╮", "─".repeat(available - 2)),
        String::new(),
        false,
        style,
        width,
        body_style,
    );
    let inner_width = available - 4;
    for text in text_rows {
        for (index, wrapped) in wrap_spans_to_width(vec![Span::styled(text, style)], inner_width)
            .into_iter()
            .enumerate()
        {
            let text = spans_text(&wrapped);
            let padding = inner_width.saturating_sub(UnicodeWidthStr::width(text.as_str()));
            push_box_visual_row(
                lines,
                format!("│ {text}{} │", " ".repeat(padding)),
                text,
                index > 0,
                style,
                width,
                body_style,
            );
        }
    }
    push_box_visual_row(
        lines,
        format!("╰{}╯", "─".repeat(available - 2)),
        String::new(),
        false,
        style,
        width,
        body_style,
    );
}

fn card_has_bordered_intent(state: &MissionControlState, card: &TranscriptCard) -> bool {
    matches!(
        card.role,
        TranscriptCardRole::Bash | TranscriptCardRole::CodeMode
    ) && state
        .transcript_absolute_index(card.id.entry_index)
        .and_then(|index| state.transcript.activity_links().get(&index))
        .and_then(|link| state.nodes.get(&link.activity_id))
        .and_then(|node| node.tool_detail.as_ref())
        .and_then(|detail| detail.params.get(crate::tools::contract::arg_key::INTENT))
        .and_then(serde_json::Value::as_str)
        .is_some_and(|intent| !intent.trim().is_empty())
}

fn append_card_body_lines(
    lines: &mut Vec<TranscriptVisualLine>,
    state: &MissionControlState,
    card: &TranscriptCard,
    active: bool,
    body_style: Style,
    width: u16,
) {
    let theme = state.theme;
    if card.role == TranscriptCardRole::SubagentBatch {
        append_subagent_card_body_lines(lines, state, card, active, width, body_style);
        return;
    }
    let has_bordered_intent = card_has_bordered_intent(state, card);
    let metadata_style = theme.dim(active).bg(card_body_background(card.role, theme));
    let jev_metadata = card
        .metadata
        .iter()
        .filter(|metadata| metadata.starts_with("Jev:"))
        .cloned()
        .collect::<Vec<_>>();
    if !jev_metadata.is_empty() {
        push_bordered_text_box(lines, card, jev_metadata, metadata_style, width, body_style);
        if !has_bordered_intent {
            push_body_blank(lines, card, width, theme);
        }
    }
    for metadata in card
        .metadata
        .iter()
        .filter(|metadata| !metadata.starts_with("Jev:"))
    {
        push_text_line(
            lines,
            card,
            format!("  {metadata}"),
            metadata_style,
            false,
            width,
            body_style,
        );
    }
    if has_bordered_intent && let Some(intent) = card.body.lines().next() {
        let intent_style = theme
            .transcript_tool_body()
            .bg(card_body_background(card.role, theme));
        if card.role == TranscriptCardRole::CodeMode && activity_card_content_width(width) >= 5 {
            push_activity_card_text_box(
                lines,
                &format!("Intent: {intent}"),
                intent_style,
                width,
                body_style,
            );
        } else {
            push_bordered_text_box(
                lines,
                card,
                [format!("Intent: {intent}")],
                intent_style,
                width,
                body_style,
            );
            push_body_blank(lines, card, width, theme);
        }
    }
    if streaming::is_windowed(card) {
        return;
    }
    if !card.body_lines.is_empty() {
        let skip_intent = has_bordered_intent && card.role == TranscriptCardRole::CodeMode;
        for line in card.body_lines.iter().skip(usize::from(skip_intent)) {
            append_display_body_line(lines, card, line, theme, body_style, width);
        }
    } else {
        for body_line in card.body.lines().skip(usize::from(has_bordered_intent)) {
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
    if card.role == TranscriptCardRole::CodeMode && card.status == TranscriptCardStatus::Running {
        append_activity_feed_lines(lines, card, width, body_style, theme);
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
            theme
                .transcript_tool_body()
                .bg(card_body_background(card.role, theme)),
            true,
            width,
            body_style,
        );
    }
}

fn append_activity_feed_lines(
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    width: u16,
    body_style: Style,
    theme: MissionControlTheme,
) {
    push_body_blank(lines, card, width, theme);
    push_activity_card_box_edge(lines, width, body_style, theme, true, Vec::new());
    for row in &card.activity_rows {
        let segment = ActivityCardSegment::plain(
            format!("{} {}", activity_card_status_glyph(row.status), row.label),
            activity_card_status_style(row.status, theme).bg(theme.surface_background()),
        )
        .with_status_indicator(row.status, Some(0), Some(row.activity_id.clone()));
        push_activity_card_feed_row(lines, Some(segment), width, body_style, theme);
    }
    for index in card.activity_rows.len()..super::TOOL_PREVIEW_LINES {
        let placeholder = (index == 0)
            .then(|| ActivityCardSegment::plain("No tool calls yet", theme.muted(false)));
        push_activity_card_feed_row(lines, placeholder, width, body_style, theme);
    }
    push_activity_card_box_edge(lines, width, body_style, theme, false, Vec::new());
}

fn append_user_prompt_lines(
    lines: &mut Vec<TranscriptVisualLine>,
    state: &MissionControlState,
    card: &TranscriptCard,
    body_style: Style,
    width: u16,
    timestamp: Option<&str>,
    active: bool,
) {
    let theme = state.theme;
    push_body_blank(lines, card, width, theme);
    let timestamp_style = theme
        .muted(active)
        .bg(card_body_background(card.role, theme))
        .add_modifier(Modifier::DIM);
    let body_lines = if card.body.is_empty() {
        vec![""]
    } else {
        card.body.lines().collect::<Vec<_>>()
    };

    for (line_index, body_line) in body_lines.into_iter().enumerate() {
        let first = line_index == 0;
        let mut spans = Vec::new();
        if first {
            if let Some(timestamp) = timestamp {
                spans.push(UserPromptVisualSpan::styled(
                    timestamp,
                    timestamp_style,
                    false,
                ));
                spans.push(UserPromptVisualSpan::styled(" | ", timestamp_style, false));
            }
            let label = if card.title == "Steering injected" {
                "Steering injected: "
            } else {
                "User: "
            };
            spans.push(UserPromptVisualSpan::styled(label, body_style, true));
        }
        if !body_line.is_empty() {
            spans.push(UserPromptVisualSpan::styled(body_line, body_style, true));
        }

        let padding = user_prompt_horizontal_padding(width);
        let wrap_width = usize::from(width).saturating_sub(2 * padding).max(1);
        let wrapped = wrap_user_prompt_spans_to_width(spans, wrap_width);
        let mut copy_line_seen = false;
        for row in wrapped {
            let row_has_copy = row.iter().any(|span| span.copyable);
            let force_copyable = !first && !row_has_copy;
            let copyable = row_has_copy || force_copyable;
            push_user_prompt_row(
                lines,
                row,
                width,
                body_style,
                force_copyable,
                copy_line_seen,
            );
            if copyable {
                copy_line_seen = true;
            }
        }
    }
    push_card_token_footer(lines, state, card, active, width, theme, None);
}

struct UserPromptVisualSpan {
    display_text: String,
    copy_text: String,
    style: Style,
    copyable: bool,
}

impl UserPromptVisualSpan {
    fn styled(text: impl Into<String>, style: Style, copyable: bool) -> Self {
        let text = text.into();
        Self {
            copy_text: if copyable {
                text.clone()
            } else {
                String::new()
            },
            display_text: text,
            style,
            copyable,
        }
    }

    fn with_copy_text(
        display_text: impl Into<String>,
        copy_text: impl Into<String>,
        style: Style,
        copyable: bool,
    ) -> Self {
        Self {
            display_text: display_text.into(),
            copy_text: copy_text.into(),
            style,
            copyable,
        }
    }
}

fn copy_byte_boundaries_for_span(display_text: &str, copy_text: &str) -> Vec<usize> {
    if display_text != copy_text {
        let display_width = UnicodeWidthStr::width(display_text);
        let mut boundaries = vec![0; display_width.saturating_add(1)];
        if let Some(end) = boundaries.last_mut() {
            *end = copy_text.len();
        }
        return boundaries;
    }

    let mut boundaries = vec![0];
    let mut copy_byte = 0usize;
    let mut saw_positive_width = false;
    for grapheme in display_text.graphemes(true) {
        let width = UnicodeWidthStr::width(grapheme);
        if width == 0 {
            copy_byte = copy_byte.saturating_add(grapheme.len());
            if saw_positive_width && let Some(end) = boundaries.last_mut() {
                *end = copy_byte;
            }
            continue;
        }
        let grapheme_start = if saw_positive_width {
            copy_byte
        } else {
            boundaries.last().copied().unwrap_or_default()
        };
        for _ in 1..width {
            boundaries.push(grapheme_start);
        }
        copy_byte = copy_byte.saturating_add(grapheme.len());
        boundaries.push(copy_byte);
        saw_positive_width = true;
    }
    if !saw_positive_width && let Some(end) = boundaries.last_mut() {
        *end = copy_byte;
    }
    boundaries
}

fn append_copy_byte_boundaries(
    boundaries: &mut Vec<usize>,
    span_boundaries: &[usize],
    copy_byte_base: usize,
) {
    let Some((first, rest)) = span_boundaries.split_first() else {
        return;
    };
    let first = copy_byte_base.saturating_add(*first);
    if let Some(last) = boundaries.last_mut() {
        *last = first;
    } else {
        boundaries.push(first);
    }
    boundaries.extend(
        rest.iter()
            .map(|boundary| copy_byte_base.saturating_add(*boundary)),
    );
}

fn push_user_prompt_row(
    lines: &mut Vec<TranscriptVisualLine>,
    row: Vec<UserPromptVisualSpan>,
    width: u16,
    body_style: Style,
    force_copyable: bool,
    copy_continuation: bool,
) {
    let mut spans = Vec::with_capacity(row.len());
    let mut copy_text = String::new();
    let mut copy_byte_boundaries = Vec::new();
    let mut copy_column = None;
    let mut display_width = 0usize;
    for span in row {
        if span.copyable {
            copy_column.get_or_insert(display_width);
            let copy_byte_base = copy_text.len();
            copy_text.push_str(&span.copy_text);
            append_copy_byte_boundaries(
                &mut copy_byte_boundaries,
                &copy_byte_boundaries_for_span(&span.display_text, &span.copy_text),
                copy_byte_base,
            );
        }
        display_width =
            display_width.saturating_add(UnicodeWidthStr::width(span.display_text.as_str()));
        spans.push(Span::styled(span.display_text, span.style));
    }

    let copyable = copy_column.is_some() || force_copyable;
    let left = user_prompt_horizontal_padding(width);
    lines.push(TranscriptVisualLine {
        image_row: None,
        status_indicators: Vec::new(),
        line: padded_body_line(spans, width, body_style, (left, left)),
        copy_text,
        copy_byte_range: None,
        copyable,
        copy_continuation: copyable && copy_continuation,
        visual_copy_column_offset: copy_column
            .map(|column| display_width_to_u16(left.saturating_add(column)))
            .unwrap_or_default(),
        visual_copy_byte_boundaries: copy_byte_boundaries,
        hit_regions: Vec::new(),
    });
}

fn wrap_user_prompt_spans_to_width(
    spans: Vec<UserPromptVisualSpan>,
    max_width: usize,
) -> Vec<Vec<UserPromptVisualSpan>> {
    let max_width = max_width.max(1);
    let mut rows: Vec<Vec<UserPromptVisualSpan>> = Vec::new();
    let mut row = Vec::new();
    let mut row_width = 0usize;

    for span in spans {
        let mut segment = String::new();
        let mut copy_segment = String::new();
        let mut segment_has_positive_width = false;
        let mut trailing_zero_width_after_full_row = false;
        let mut index = 0usize;
        while let Some(unit) = next_display_width_unit(&span.display_text, index) {
            index = unit.end;
            let unit_width = unit.width;
            // Keep trailing zero-width units with the visible unit that filled
            // the previous row instead of treating them as leading pending text.
            if unit_width == 0
                && trailing_zero_width_after_full_row
                && segment.is_empty()
                && row.is_empty()
                && row_width == 0
                && let Some(last_row) = rows.last_mut()
            {
                last_row.push(UserPromptVisualSpan::with_copy_text(
                    unit.text,
                    if span.copyable { unit.text } else { "" },
                    span.style,
                    span.copyable,
                ));
                continue;
            }
            trailing_zero_width_after_full_row = false;
            // Keep an oversized grapheme intact in copied text while fitting a
            // deterministic replacement into the single available display cell.
            if unit_width > max_width {
                let carries_leading_zero_width = !segment.is_empty() && !segment_has_positive_width;
                if segment_has_positive_width && !segment.is_empty() {
                    row.push(UserPromptVisualSpan::with_copy_text(
                        std::mem::take(&mut segment),
                        std::mem::take(&mut copy_segment),
                        span.style,
                        span.copyable,
                    ));
                }
                if !row.is_empty() {
                    rows.push(std::mem::take(&mut row));
                }
                row_width = 0;

                let mut replacement_display = if carries_leading_zero_width {
                    std::mem::take(&mut segment)
                } else {
                    String::new()
                };
                replacement_display.push('�');
                let mut replacement_copy = if carries_leading_zero_width {
                    std::mem::take(&mut copy_segment)
                } else {
                    copy_segment.clear();
                    String::new()
                };
                if span.copyable {
                    replacement_copy.push_str(unit.text);
                } else {
                    replacement_copy.clear();
                }
                row.push(UserPromptVisualSpan::with_copy_text(
                    replacement_display,
                    replacement_copy,
                    span.style,
                    span.copyable,
                ));
                rows.push(std::mem::take(&mut row));
                trailing_zero_width_after_full_row = true;
                segment_has_positive_width = false;
                continue;
            }
            if row_width.saturating_add(unit_width) > max_width
                && (!row.is_empty() || !segment.is_empty())
            {
                // A zero-width segment before this unit belongs to the next
                // visible unit. A segment containing a visible unit already
                // owns its trailing zero-width units and stays on this row.
                if segment_has_positive_width && !segment.is_empty() {
                    row.push(UserPromptVisualSpan::with_copy_text(
                        std::mem::take(&mut segment),
                        std::mem::take(&mut copy_segment),
                        span.style,
                        span.copyable,
                    ));
                }
                rows.push(std::mem::take(&mut row));
                row_width = 0;
            }
            segment.push_str(unit.text);
            if span.copyable {
                copy_segment.push_str(unit.text);
            }
            if unit_width > 0 {
                segment_has_positive_width = true;
            }

            row_width = row_width.saturating_add(unit_width);
            if row_width >= max_width {
                row.push(UserPromptVisualSpan::with_copy_text(
                    std::mem::take(&mut segment),
                    std::mem::take(&mut copy_segment),
                    span.style,
                    span.copyable,
                ));
                rows.push(std::mem::take(&mut row));
                row_width = 0;
                segment_has_positive_width = false;
                trailing_zero_width_after_full_row = true;
            }
        }
        if !segment.is_empty() {
            row.push(UserPromptVisualSpan::with_copy_text(
                segment,
                copy_segment,
                span.style,
                span.copyable,
            ));
        }
    }

    if rows.is_empty() || !row.is_empty() {
        rows.push(row);
    }
    rows
}

fn push_activity_card_text_box(
    lines: &mut Vec<TranscriptVisualLine>,
    text: &str,
    style: Style,
    width: u16,
    body_style: Style,
) {
    let available = activity_card_content_width(width);
    if available < 5 {
        push_activity_card_row(
            lines,
            vec![ActivityCardSegment::plain(text, style)],
            width,
            body_style,
        );
        push_activity_card_row(lines, Vec::new(), width, body_style);
        return;
    }
    push_activity_card_row(
        lines,
        vec![ActivityCardSegment::plain(
            format!("╭{}╮", "─".repeat(available - 2)),
            style,
        )],
        width,
        body_style,
    );
    if let Some(line) = lines.last_mut() {
        line.copy_text.clear();
        line.copyable = false;
    }
    let inner_width = available - 4;
    for (index, wrapped) in
        wrap_spans_to_width(vec![Span::styled(text.to_string(), style)], inner_width)
            .into_iter()
            .enumerate()
    {
        let text = spans_text(&wrapped);
        let padding = inner_width.saturating_sub(UnicodeWidthStr::width(text.as_str()));
        push_activity_card_row(
            lines,
            vec![ActivityCardSegment::plain(
                format!("│ {text}{} │", " ".repeat(padding)),
                style,
            )],
            width,
            body_style,
        );
        if let Some(line) = lines.last_mut() {
            line.copy_text = text;
            line.copy_continuation = index > 0;
            line.visual_copy_column_offset =
                body_line_copy_offset(width, (ACTIVITY_CARD_CONTENT_INDENT + 2) as u16);
        }
    }
    push_activity_card_row(
        lines,
        vec![ActivityCardSegment::plain(
            format!("╰{}╯", "─".repeat(available - 2)),
            style,
        )],
        width,
        body_style,
    );
    if let Some(line) = lines.last_mut() {
        line.copy_text.clear();
        line.copyable = false;
    }
    push_activity_card_row(lines, Vec::new(), width, body_style);
    if let Some(line) = lines.last_mut() {
        line.copy_text.clear();
        line.copyable = false;
    }
}

fn append_subagent_card_body_lines(
    lines: &mut Vec<TranscriptVisualLine>,
    state: &MissionControlState,
    card: &TranscriptCard,
    active: bool,
    width: u16,
    body_style: Style,
) {
    let Some(subagent_card) = &card.subagent_card else {
        return;
    };
    let Some(batch_id) = subagent_card.batch_id.as_ref() else {
        return;
    };
    let theme = state.theme;
    let selected_id = subagent_card.selected_task_id.as_deref();
    let ordered = card.children.iter().collect::<Vec<_>>();
    append_subagent_card_roster(
        lines,
        &ordered,
        batch_id,
        selected_id,
        active,
        width,
        body_style,
        theme,
    );
    push_activity_card_row(lines, Vec::new(), width, body_style);

    let selected = selected_id
        .and_then(|selected| card.children.iter().find(|child| child.task_id == selected));
    if let Some(selected) = selected {
        push_activity_card_row(
            lines,
            vec![
                ActivityCardSegment::plain(
                    format!(
                        "{} {}{}{}",
                        activity_card_status_glyph(selected.status),
                        selected.task_id,
                        selected
                            .identity
                            .as_ref()
                            .map(|identity| format!(" · {identity}"))
                            .unwrap_or_default(),
                        selected
                            .model_line
                            .as_ref()
                            .map(|model| format!(" · {model}"))
                            .unwrap_or_default(),
                    ),
                    activity_card_status_style(selected.status, theme),
                )
                .with_status_indicator(
                    selected.status,
                    Some(0),
                    selected.activity_id.clone(),
                ),
            ],
            width,
            body_style,
        );
        let intent = if selected.intent.is_empty() {
            selected.label.as_str()
        } else {
            selected.intent.as_str()
        };
        let intent_style = theme
            .transcript_tool_body()
            .bg(card_body_background(card.role, theme));
        let intent = format!("Intent: {intent}");
        push_activity_card_text_box(lines, &intent, intent_style, width, body_style);
    } else {
        push_activity_card_row(lines, Vec::new(), width, body_style);
        push_activity_card_row(lines, Vec::new(), width, body_style);
    }

    let mut usage_title = Vec::new();
    if let Some(selected) = selected
        && (selected.usage.is_some()
            || selected.subagent_display.context.is_some()
            || selected.subagent_display.started.is_some())
    {
        usage_title = format_subagent_usage(
            selected.usage.unwrap_or_default(),
            selected,
            width,
            body_style,
            theme,
        );
    }
    push_activity_card_box_edge(lines, width, body_style, theme, true, usage_title);
    let mut activity_rows = selected
        .into_iter()
        .flat_map(|selected| &selected.live_tail)
        .map(|tail| {
            ActivityCardSegment::plain(tail, theme.muted(active).bg(theme.surface_background()))
        })
        .collect::<Vec<_>>();
    if activity_rows.is_empty()
        && let Some(body) = selected
            .map(|selected| selected.body.as_str())
            .filter(|body| !body.is_empty())
    {
        activity_rows.push(ActivityCardSegment::plain(
            format!("✗ {body}"),
            theme.transcript_error_body().bg(theme.surface_background()),
        ));
    }
    let activity_row_count = activity_rows.len().min(state.subagent_card_rows());
    for row in activity_rows.into_iter().take(state.subagent_card_rows()) {
        push_activity_card_feed_row(lines, Some(row), width, body_style, theme);
    }
    for _ in activity_row_count..state.subagent_card_rows() {
        push_activity_card_feed_row(lines, None, width, body_style, theme);
    }
    push_activity_card_box_edge(lines, width, body_style, theme, false, Vec::new());
    push_activity_card_row(lines, Vec::new(), width, body_style);

    let open = "[View Subagent ↗]";
    let open_target = selected
        .and_then(|selected| selected.activity_id.clone())
        .map(|task_id| {
            ActivityCardSegment::control(
                open,
                theme.accent(active).add_modifier(Modifier::BOLD),
                TranscriptHitTarget::OpenTranscript {
                    batch_id: batch_id.clone(),
                    task_id,
                },
            )
        });
    if let Some(open_target) = open_target {
        let spacer = " ".repeat(
            activity_card_content_width(width).saturating_sub(UnicodeWidthStr::width(open)),
        );
        push_activity_card_row(
            lines,
            vec![ActivityCardSegment::plain(spacer, body_style), open_target],
            width,
            body_style,
        );
    }
}

fn push_activity_card_box_edge(
    lines: &mut Vec<TranscriptVisualLine>,
    width: u16,
    body_style: Style,
    theme: MissionControlTheme,
    top: bool,
    title: Vec<ActivityCardSegment>,
) {
    let available = activity_card_content_width(width);
    if available < 4 {
        return;
    }
    let border_style = body_style.fg(theme.border_alternate());
    let (left, right) = if top { ("╭", "╮") } else { ("╰", "╯") };
    let mut segments = vec![ActivityCardSegment::plain(left, border_style)];
    let mut remaining = available - 2;
    if !title.is_empty() {
        segments.push(ActivityCardSegment::plain(" ", body_style));
        remaining -= 2;
        for segment in title {
            let text = truncate_to_display_width(&segment.text, remaining);
            remaining = remaining.saturating_sub(UnicodeWidthStr::width(text.as_str()));
            segments.push(ActivityCardSegment::plain(text, segment.style));
        }
        segments.push(ActivityCardSegment::plain(" ", body_style));
    }
    segments.push(ActivityCardSegment::plain(
        format!("{}{right}", "─".repeat(remaining)),
        border_style,
    ));
    push_activity_card_row(lines, segments, width, body_style);
}

fn push_activity_card_box_row(
    lines: &mut Vec<TranscriptVisualLine>,
    row: Vec<ActivityCardSegment>,
    width: u16,
    body_style: Style,
    row_style: Style,
    theme: MissionControlTheme,
) {
    let available = activity_card_content_width(width);
    if available < 4 {
        push_activity_card_row(lines, Vec::new(), width, body_style);
        return;
    }
    let border_style = body_style.fg(theme.border_alternate());
    let mut segments = vec![
        ActivityCardSegment::plain("│", border_style),
        ActivityCardSegment::plain(" ", row_style),
    ];
    let mut remaining = available - 4;
    for mut segment in row {
        segment.text = truncate_to_display_width(&segment.text, remaining);
        remaining = remaining.saturating_sub(UnicodeWidthStr::width(segment.text.as_str()));
        segments.push(segment);
    }
    segments.push(ActivityCardSegment::plain(
        " ".repeat(remaining + 1),
        row_style,
    ));
    segments.push(ActivityCardSegment::plain("│", border_style));
    push_activity_card_row(lines, segments, width, body_style);
    // Card padding uses the body background; shade only the box interior.
    if let Some(line) = lines.last_mut() {
        let interior_start = horizontal_padding(width).0 + ACTIVITY_CARD_CONTENT_INDENT + 1;
        let interior_end = interior_start + available - 2;
        let mut column = 0;
        for span in &mut line.line.spans {
            let end = column + span.width();
            if column >= interior_start && end <= interior_end {
                span.style.bg = row_style.bg;
            }
            column = end;
        }
    }
}

fn activity_card_status_style(status: TranscriptCardStatus, theme: MissionControlTheme) -> Style {
    let style = match status {
        TranscriptCardStatus::Running => Style::default().fg(theme.text_command()),
        TranscriptCardStatus::None => Style::default().fg(theme.text_status()),
        _ => child_status_style(status, theme),
    };
    style.add_modifier(Modifier::BOLD)
}

fn format_subagent_usage(
    usage: crate::output::NormalizedUsageAggregate,
    child: &TranscriptCardChild,
    width: u16,
    style: Style,
    theme: MissionControlTheme,
) -> Vec<ActivityCardSegment> {
    use crate::tui::{activity::cache_read_percent, usage_format::compact_tokens};

    let whole_run = cache_read_percent(usage.whole_run).or(child.last_known_cache_percent);
    let latest = usage
        .latest
        .and_then(cache_read_percent)
        .or(child.last_known_latest_cache_percent);
    let cache = |percent: Option<u64>| {
        percent.map_or_else(|| "—".to_string(), |percent| format!("{percent}%"))
    };
    let cache_style = style.fg(theme.activity_status_color(crate::output::ActivityStatus::Success));
    let context = child.subagent_display.context.map_or_else(
        || "—".to_string(),
        |context| {
            let percent = context
                .current_tokens
                .saturating_mul(100)
                .checked_div(context.max_tokens)
                .map_or_else(|| "—".to_string(), |percent| format!("{percent}%"));
            format!("{percent}/{}", compact_tokens(context.max_tokens as u64))
        },
    );
    let elapsed = child.subagent_display.started.map_or_else(
        || "—".to_string(),
        |_| {
            let seconds = child.subagent_display.elapsed.as_secs();
            if seconds >= 3600 {
                format!("{}h{}m{}s", seconds / 3600, seconds / 60 % 60, seconds % 60)
            } else if seconds >= 60 {
                format!("{}m{}s", seconds / 60, seconds % 60)
            } else {
                format!("{seconds}s")
            }
        },
    );
    let tokens = |value| {
        if child.usage.is_some() {
            compact_tokens(value)
        } else {
            "—".to_string()
        }
    };
    let fields = [
        (
            "Tks ",
            format!("{}(in)", tokens(usage.whole_run.effective_input)),
            style.fg(theme.transcript_user_color()),
        ),
        (
            "| ",
            format!("{}(out)", tokens(usage.whole_run.output)),
            style.fg(theme.text_accent()),
        ),
        (
            " • Cache ",
            format!("{}(total)", cache(whole_run)),
            cache_style,
        ),
        ("| ", format!("{}(latest)", cache(latest)), cache_style),
        (" • Ctx ", context, style),
        (" • Elapsed: ", elapsed, style),
    ];
    let mut remaining = activity_card_content_width(width).saturating_sub(4);
    let mut segments = Vec::new();
    for (label, value, field_style) in fields {
        let used = UnicodeWidthStr::width(label) + UnicodeWidthStr::width(value.as_str());
        if used > remaining {
            break;
        }
        segments.push(ActivityCardSegment::plain(
            label,
            style.fg(theme.text_muted()),
        ));
        segments.push(ActivityCardSegment::plain(value, field_style));
        remaining -= used;
    }
    segments
}

fn activity_card_status_glyph(status: TranscriptCardStatus) -> &'static str {
    match status {
        TranscriptCardStatus::Success => "✓",
        TranscriptCardStatus::Failed => "✗",
        TranscriptCardStatus::Running => "●",
        TranscriptCardStatus::Canceled => "⊘",
        TranscriptCardStatus::None => "○",
    }
}

fn subagent_card_chip_text(child: &TranscriptCardChild) -> String {
    let name = child
        .agent
        .as_deref()
        .filter(|name| !name.is_empty())
        .or_else(|| child.identity.as_deref().filter(|name| !name.is_empty()));
    name.map_or_else(
        || {
            format!(
                "[{} {}]",
                child.task_id,
                activity_card_status_glyph(child.status)
            )
        },
        |name| {
            format!(
                "[{} {} {}]",
                child.task_id,
                name,
                activity_card_status_glyph(child.status)
            )
        },
    )
}

#[expect(clippy::too_many_arguments)]
fn append_subagent_card_roster(
    lines: &mut Vec<TranscriptVisualLine>,
    ordered: &[&super::projection::TranscriptCardChild],
    batch_id: &crate::output::ActivityId,
    selected_id: Option<&str>,
    active: bool,
    width: u16,
    body_style: Style,
    theme: MissionControlTheme,
) {
    let available = activity_card_content_width(width);
    let mut rows: Vec<Vec<&super::projection::TranscriptCardChild>> = vec![Vec::new()];
    let mut row_width = 0usize;
    let mut omitted = 0usize;
    for child in ordered {
        let chip = subagent_card_chip_text(child);
        let chip_width = UnicodeWidthStr::width(chip.as_str());
        let separator = usize::from(!rows.last().is_none_or(Vec::is_empty));
        if row_width
            .saturating_add(separator)
            .saturating_add(chip_width)
            <= available
            || rows.last().is_some_and(Vec::is_empty)
        {
            rows.last_mut().expect("roster row").push(child);
            row_width = row_width
                .saturating_add(separator)
                .saturating_add(chip_width);
        } else if rows.len() < 2 {
            rows.push(vec![child]);
            row_width = chip_width;
        } else {
            omitted = omitted.saturating_add(1);
        }
    }
    if omitted > 0 {
        let marker_width = UnicodeWidthStr::width(format!("+{omitted} more").as_str());
        while rows.last().is_some_and(|row| {
            !row.is_empty() && row_width.saturating_add(1 + marker_width) > available
        }) {
            if let Some(removed) = rows.last_mut().and_then(Vec::pop) {
                let removed_width =
                    UnicodeWidthStr::width(subagent_card_chip_text(removed).as_str());
                row_width = row_width.saturating_sub(removed_width);
                if !rows.last().is_none_or(Vec::is_empty) {
                    row_width = row_width.saturating_sub(1);
                }
                omitted = omitted.saturating_add(1);
            }
        }
    }
    for (row_index, row) in rows.iter().enumerate().take(2) {
        let mut segments = Vec::new();
        for (index, child) in row.iter().enumerate() {
            if index > 0 {
                segments.push(ActivityCardSegment::plain(" ", body_style));
            }
            let selected = selected_id == Some(child.task_id.as_str());
            let style = activity_card_status_style(child.status, theme)
                .bg(card_body_background(
                    TranscriptCardRole::SubagentBatch,
                    theme,
                ))
                .add_modifier(if selected {
                    Modifier::BOLD | Modifier::REVERSED
                } else {
                    Modifier::empty()
                });
            if let Some(task_id) = child.activity_id.clone() {
                let chip_text = subagent_card_chip_text(child);
                let indicator_byte = chip_text.rfind(activity_card_status_glyph(child.status));
                segments.push(
                    ActivityCardSegment::control(
                        chip_text,
                        style,
                        TranscriptHitTarget::SelectTask {
                            batch_id: batch_id.clone(),
                            task_id,
                        },
                    )
                    .with_status_indicator(
                        child.status,
                        indicator_byte,
                        child.activity_id.clone(),
                    ),
                );
            }
        }
        if row_index + 1 == rows.len() && omitted > 0 {
            if !segments.is_empty() {
                segments.push(ActivityCardSegment::plain(" ", body_style));
            }
            segments.push(ActivityCardSegment::plain(
                format!("+{omitted} more"),
                theme.dim(active).bg(card_body_background(
                    TranscriptCardRole::SubagentBatch,
                    theme,
                )),
            ));
        }
        push_activity_card_row(lines, segments, width, body_style);
    }
}

struct ActivityCardSegment {
    text: String,
    style: Style,
    target: Option<TranscriptHitTarget>,
    status_indicator: Option<(usize, Option<crate::output::ActivityId>)>,
}

impl ActivityCardSegment {
    fn with_status_indicator(
        mut self,
        status: TranscriptCardStatus,
        byte: Option<usize>,
        id: Option<crate::output::ActivityId>,
    ) -> Self {
        if matches!(
            status,
            TranscriptCardStatus::Running | TranscriptCardStatus::Success
        ) {
            self.status_indicator = byte.map(|byte| (byte, id));
        }
        self
    }

    fn plain(text: impl Into<String>, style: Style) -> Self {
        Self {
            text: text.into(),
            style,
            target: None,
            status_indicator: None,
        }
    }

    fn control(text: impl Into<String>, style: Style, target: TranscriptHitTarget) -> Self {
        Self {
            text: text.into(),
            style,
            target: Some(target),
            status_indicator: None,
        }
    }
}

const ACTIVITY_CARD_CONTENT_INDENT: usize = 2;

fn activity_card_content_width(width: u16) -> usize {
    body_wrap_width(width).saturating_sub(ACTIVITY_CARD_CONTENT_INDENT)
}

fn push_activity_card_feed_row(
    lines: &mut Vec<TranscriptVisualLine>,
    segment: Option<ActivityCardSegment>,
    width: u16,
    body_style: Style,
    theme: MissionControlTheme,
) {
    push_activity_card_box_row(
        lines,
        segment.into_iter().collect(),
        width,
        body_style,
        body_style.bg(theme.surface_background()),
        theme,
    );
}

fn push_activity_card_row(
    lines: &mut Vec<TranscriptVisualLine>,
    segments: Vec<ActivityCardSegment>,
    width: u16,
    body_style: Style,
) {
    let available = body_wrap_width(width);
    let left = horizontal_padding(width).0;
    let mut spans = Vec::new();
    let mut hit_regions = Vec::new();
    let mut status_indicators = Vec::new();
    let indent = " ".repeat(ACTIVITY_CARD_CONTENT_INDENT.min(available));
    let mut used = UnicodeWidthStr::width(indent.as_str());
    if !indent.is_empty() {
        spans.push(Span::styled(indent, body_style));
    }
    for segment in segments {
        if used >= available {
            break;
        }
        let visible = truncate_to_display_width(&segment.text, available.saturating_sub(used));
        let visible_width = UnicodeWidthStr::width(visible.as_str());
        if visible_width == 0 {
            continue;
        }
        if let Some((byte, id)) = segment.status_indicator
            && visible
                .get(byte..)
                .is_some_and(|tail| tail.starts_with(['●', '✓']))
        {
            status_indicators.push((
                display_width_to_u16(left + used + UnicodeWidthStr::width(&visible[..byte])),
                id,
            ));
        }
        if let Some(target) = segment.target {
            hit_regions.push(TranscriptHitRegion {
                columns: display_width_to_u16(left.saturating_add(used))
                    ..display_width_to_u16(left.saturating_add(used).saturating_add(visible_width)),
                target,
            });
        }
        used = used.saturating_add(visible_width);
        spans.push(Span::styled(visible, segment.style));
    }
    let copy_text = spans_text(&spans);
    lines.push(TranscriptVisualLine {
        image_row: None,
        status_indicators,
        line: wide_body_line(spans, width, body_style),
        copy_text,
        copy_byte_range: None,
        copyable: true,
        copy_continuation: false,
        visual_copy_column_offset: display_width_to_u16(left),
        visual_copy_byte_boundaries: Vec::new(),
        hit_regions,
    });
}

fn child_status_style(status: TranscriptCardStatus, theme: MissionControlTheme) -> Style {
    match status {
        TranscriptCardStatus::Success => theme.accent(false),
        TranscriptCardStatus::Failed => theme.transcript_error_label(),
        TranscriptCardStatus::Running => theme.transcript_tool_body(),
        TranscriptCardStatus::Canceled => theme.muted(false),
        TranscriptCardStatus::None => theme.muted(false),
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
            image_row: None,
            status_indicators: Vec::new(),
            line: wide_body_line(row_spans, width, edge_style),
            copy_text,
            copy_byte_range: None,
            hit_regions: Vec::new(),
            copyable: true,
            copy_continuation: index > 0,
            visual_copy_column_offset: body_line_copy_offset(width, 0),
            visual_copy_byte_boundaries: Vec::new(),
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
            image_row: None,
            status_indicators: Vec::new(),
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
            hit_regions: Vec::new(),
            copy_continuation: index > 0,
            visual_copy_column_offset: body_line_copy_offset(width, gutter),
            visual_copy_byte_boundaries: Vec::new(),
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
    content_spans: Vec<Span<'static>>,
    width: u16,
    body_style: Style,
) -> Line<'static> {
    padded_body_line(content_spans, width, body_style, horizontal_padding(width))
}

fn padded_body_line(
    mut content_spans: Vec<Span<'static>>,
    width: u16,
    body_style: Style,
    (left, right): (usize, usize),
) -> Line<'static> {
    for span in &mut content_spans {
        span.style = span
            .style
            .bg(body_style.bg.unwrap_or(ratatui::style::Color::Reset));
    }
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

fn transcript_gap_visual_line(width: u16, theme: MissionControlTheme) -> TranscriptVisualLine {
    TranscriptVisualLine {
        image_row: None,
        status_indicators: Vec::new(),
        line: Line::from(Span::styled(
            " ".repeat(usize::from(width)),
            theme.pane().bg(theme.surface_background()),
        )),
        copy_text: String::new(),
        copy_byte_range: None,
        copyable: true,
        copy_continuation: false,
        visual_copy_column_offset: 0,
        visual_copy_byte_boundaries: Vec::new(),
        hit_regions: Vec::new(),
    }
}

fn transcript_bottom_padding_visual_line(
    width: u16,
    theme: MissionControlTheme,
) -> TranscriptVisualLine {
    let mut line = transcript_gap_visual_line(width, theme);
    line.copyable = false;
    line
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

fn pad_full_width_spans(mut spans: Vec<Span<'static>>, width: u16) -> Vec<Span<'static>> {
    let used = spans
        .iter()
        .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
        .sum::<usize>();
    let style = spans.last().map(|span| span.style).unwrap_or_default();
    let padding = usize::from(width).saturating_sub(used);
    if padding > 0 {
        spans.push(Span::styled(" ".repeat(padding), style));
    }
    spans
}

fn card_header_background(
    role: TranscriptCardRole,
    theme: MissionControlTheme,
) -> ratatui::style::Color {
    if role == TranscriptCardRole::Error {
        theme.surface_error()
    } else {
        theme.surface_panel_alt()
    }
}

fn status_header_style(status: TranscriptCardStatus, theme: MissionControlTheme) -> Style {
    match status {
        TranscriptCardStatus::Running => Style::new()
            .fg(theme.activity_status_color(ActivityStatus::Running))
            .add_modifier(Modifier::BOLD),
        TranscriptCardStatus::Success => {
            Style::new().fg(theme.activity_status_color(ActivityStatus::Success))
        }
        TranscriptCardStatus::Failed => Style::new()
            .fg(theme.activity_status_color(ActivityStatus::Failed))
            .add_modifier(Modifier::BOLD),
        TranscriptCardStatus::Canceled => Style::new()
            .fg(theme.activity_status_color(ActivityStatus::Canceled))
            .add_modifier(Modifier::DIM),
        TranscriptCardStatus::None => theme.muted(false),
    }
}

fn role_label_style(role: TranscriptCardRole, active: bool, theme: MissionControlTheme) -> Style {
    match role {
        TranscriptCardRole::Error => theme.transcript_error_label(),
        TranscriptCardRole::Session
        | TranscriptCardRole::Diagnostic
        | TranscriptCardRole::Compaction
        | TranscriptCardRole::Empty => theme.muted(active),
        TranscriptCardRole::Bash => theme.accent(active).add_modifier(Modifier::BOLD),
        TranscriptCardRole::Reasoning => theme.dim(active).add_modifier(Modifier::BOLD),
        TranscriptCardRole::Tool
        | TranscriptCardRole::CodeMode
        | TranscriptCardRole::MagiControl
        | TranscriptCardRole::HashEdit
        | TranscriptCardRole::Write
        | TranscriptCardRole::ViewImage
        | TranscriptCardRole::Read
        | TranscriptCardRole::Grep
        | TranscriptCardRole::AstGrep
        | TranscriptCardRole::Find
        | TranscriptCardRole::ListFiles
        | TranscriptCardRole::Web
        | TranscriptCardRole::SubagentBatch
        | TranscriptCardRole::UserPrompt
        | TranscriptCardRole::Assistant => theme.accent(active).add_modifier(Modifier::BOLD),
    }
}

fn role_body_style(role: TranscriptCardRole, _active: bool, theme: MissionControlTheme) -> Style {
    match role {
        TranscriptCardRole::UserPrompt | TranscriptCardRole::Bash => theme.transcript_user_body(),
        TranscriptCardRole::Tool
        | TranscriptCardRole::CodeMode
        | TranscriptCardRole::MagiControl
        | TranscriptCardRole::HashEdit
        | TranscriptCardRole::Write
        | TranscriptCardRole::ViewImage
        | TranscriptCardRole::Read
        | TranscriptCardRole::Grep
        | TranscriptCardRole::AstGrep
        | TranscriptCardRole::Find
        | TranscriptCardRole::ListFiles
        | TranscriptCardRole::Web
        | TranscriptCardRole::SubagentBatch => theme.transcript_tool_body(),
        TranscriptCardRole::Error => theme.transcript_error_body(),
        TranscriptCardRole::Session
        | TranscriptCardRole::Diagnostic
        | TranscriptCardRole::Compaction => theme.transcript_session_body(),
        TranscriptCardRole::Reasoning => theme.dim(false),
        TranscriptCardRole::Assistant | TranscriptCardRole::Empty => theme.pane(),
    }
}

fn card_body_background(
    role: TranscriptCardRole,
    theme: MissionControlTheme,
) -> ratatui::style::Color {
    if role == TranscriptCardRole::Error {
        theme.surface_error()
    } else {
        theme.surface_panel()
    }
}

fn display_status_mark(card: &TranscriptCard) -> &'static str {
    match card.role {
        TranscriptCardRole::Assistant
        | TranscriptCardRole::UserPrompt
        | TranscriptCardRole::Reasoning
        | TranscriptCardRole::SubagentBatch => "",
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
