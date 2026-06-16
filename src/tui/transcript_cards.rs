use crate::{
    output::{ActivityId, ActivityStatus, redact_sensitive_text},
    rendering::{DisplayLine, DisplayRole, RenderInputKind, plain_projection, render},
    tui::{
        INLINE_SEPARATOR_CHAR, normalize_inline_separators, rsplit_once_inline_separator,
        state::{MissionControlState, activity_status_mark, compact_activity_metadata},
        theme::MATRIX_GREEN,
        transcript::{self, TRANSCRIPT_TURN_SEPARATOR},
    },
};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
#[cfg(test)]
use std::cell::Cell;
use std::cell::Ref;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub(crate) const CARD_LAYOUT_MIN_WIDTH: u16 = 48;
const TOOL_PREVIEW_LINES: usize = 4;
const CHILD_PREVIEW_LINES: usize = 2;
const BASH_MODE_RESPONSE_TITLE: &str = "Bash Mode Response";
const ACTIVITY_BUTTON_LABEL: &str = "[view-activity]";
const STREAMING_ASSISTANT_MARKDOWN_PREVIEW_BYTES: usize = 24 * 1024;
const STREAMING_ASSISTANT_MARKDOWN_PREVIEW_LINES: usize = 240;
const TRANSCRIPT_VIEWPORT_OVERSCAN_ROWS: usize = 2;
const PREVIEW_LINE_MAX_DISPLAY_WIDTH: usize = 240;
pub(crate) const STREAMING_ASSISTANT_PREVIEW_MARKER: &str =
    "[… streaming preview truncated; final message will render fully …]";

#[cfg(test)]
thread_local! {
    static PROJECT_ENTRY_COUNT: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_project_entry_count_for_test() {
    PROJECT_ENTRY_COUNT.with(|count| count.set(0));
}

#[cfg(test)]
pub(crate) fn project_entry_count_for_test() -> usize {
    PROJECT_ENTRY_COUNT.with(Cell::get)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct TranscriptCardId {
    pub(crate) entry_index: usize,
    pub(crate) activity_id: Option<ActivityId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TranscriptCardRole {
    UserPrompt,
    Bash,
    Reasoning,
    Tool,
    SubagentBatch,
    Assistant,
    Session,
    Diagnostic,
    Error,
    Empty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TranscriptCardStatus {
    Running,
    Success,
    Failed,
    Canceled,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranscriptActivityLink {
    pub(crate) activity_id: ActivityId,
    pub(crate) tool_name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TranscriptCard {
    pub(crate) id: TranscriptCardId,
    pub(crate) role: TranscriptCardRole,
    pub(crate) status: TranscriptCardStatus,
    pub(crate) title: String,
    pub(crate) metadata: Vec<String>,
    pub(crate) body: String,
    pub(crate) assistant_lines: Vec<DisplayLine>,
    pub(crate) children: Vec<TranscriptCardChild>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranscriptCardChild {
    pub(crate) label: String,
    pub(crate) status: TranscriptCardStatus,
    pub(crate) metadata: Vec<String>,
    pub(crate) body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranscriptActivityButton {
    pub(crate) activity_id: ActivityId,
    pub(crate) start_column: u16,
    pub(crate) end_column: u16,
}

#[derive(Debug, Clone)]
pub(crate) struct TranscriptVisualLine {
    pub(crate) line: Line<'static>,
    pub(crate) copy_text: String,
    pub(crate) copyable: bool,
    pub(crate) copy_continuation: bool,
    pub(crate) visual_copy_column_offset: u16,
    pub(crate) activity_button: Option<TranscriptActivityButton>,
}

pub(crate) fn project_cards(state: &MissionControlState) -> Vec<TranscriptCard> {
    if state.transcript.is_empty() {
        return vec![TranscriptCard {
            id: TranscriptCardId {
                entry_index: 0,
                activity_id: None,
            },
            role: TranscriptCardRole::Empty,
            status: TranscriptCardStatus::None,
            title: "Transcript".to_string(),
            metadata: Vec::new(),
            body: "Transcript will appear here. Type a prompt below.".to_string(),
            assistant_lines: Vec::new(),
            children: Vec::new(),
        }];
    }

    state
        .transcript
        .iter()
        .enumerate()
        .map(|(entry_index, entry)| cached_project_entry(state, entry_index, entry))
        .collect()
}

fn cached_project_entry(
    state: &MissionControlState,
    entry_index: usize,
    entry: &str,
) -> TranscriptCard {
    let content_marker = transcript_card_content_marker(state, entry_index, entry);
    if let Some(cached) = state.transcript_cache.borrow().cards.get(&entry_index)
        && cached.content_marker == content_marker
    {
        return cached.card.clone();
    }

    let card = project_entry(state, entry_index, entry);
    state.transcript_cache.borrow_mut().cards.insert(
        entry_index,
        transcript::CachedTranscriptCard {
            content_marker,
            card: card.clone(),
        },
    );
    card
}

fn transcript_card_content_marker(
    state: &MissionControlState,
    entry_index: usize,
    entry: &str,
) -> u64 {
    let mut hash = stable_hash(entry.as_bytes());
    if state.active_assistant_transcript_index() == Some(entry_index) {
        hash ^= 0x9e37_79b9_7f4a_7c15;
    }
    if let Some(link) = state.transcript_activity_links.get(&entry_index) {
        hash = hash_combine(hash, stable_hash(link.activity_id.as_str().as_bytes()));
        hash = hash_combine(hash, stable_hash(link.tool_name.as_bytes()));
    }
    hash
}

fn stable_hash(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn hash_combine(left: u64, right: u64) -> u64 {
    left ^ right
        .wrapping_add(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(left << 6)
        .wrapping_add(left >> 2)
}

pub(crate) fn visual_lines(state: &MissionControlState, width: u16) -> Vec<TranscriptVisualLine> {
    if width >= CARD_LAYOUT_MIN_WIDTH {
        wide_visual_lines(state, width)
    } else {
        compact_visual_lines(state)
    }
}

pub(crate) fn cached_visual_lines_ref(
    state: &MissionControlState,
    width: u16,
) -> Ref<'_, Vec<TranscriptVisualLine>> {
    let width = width.max(1);
    let cards_marker = transcript_cards_marker(state);
    let active = state.is_transcript_focused();
    let needs_refresh = state
        .transcript_cache
        .borrow()
        .visual_lines
        .get(&width)
        .is_none_or(|cached| cached.cards_marker != cards_marker || cached.active != active);

    if needs_refresh {
        let lines = visual_lines(state, width);
        state.transcript_cache.borrow_mut().visual_lines.insert(
            width,
            transcript::CachedTranscriptVisualLines {
                cards_marker,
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

pub(crate) fn visible_uncached_lines(
    state: &MissionControlState,
    width: u16,
    visible_start: usize,
    visible_rows: u16,
) -> VisibleTranscriptLines {
    let lines = crate::tui::render::transcript::uncached_transcript_visual_lines(state, width);
    visible_lines_from_visual_lines(&lines, width, visible_start, visible_rows)
}

#[derive(Debug, Clone)]
pub(crate) struct VisibleTranscriptLines {
    pub(crate) lines: Vec<Line<'static>>,
    pub(crate) scroll_offset: usize,
    pub(crate) has_overflow_above: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct VisibleTranscriptVisualLines {
    pub(crate) lines: Vec<TranscriptVisualLine>,
    pub(crate) scroll_offset: usize,
    pub(crate) has_overflow_above: bool,
}

impl VisibleTranscriptVisualLines {
    fn into_visible_lines(self) -> VisibleTranscriptLines {
        VisibleTranscriptLines {
            lines: self.lines.into_iter().map(|line| line.line).collect(),
            scroll_offset: self.scroll_offset,
            has_overflow_above: self.has_overflow_above,
        }
    }
}

pub(crate) fn visible_visual_lines_windowed(
    state: &MissionControlState,
    width: u16,
    visible_start: usize,
    visible_rows: u16,
) -> VisibleTranscriptVisualLines {
    let width = width.max(1);
    let visible_end = visible_start.saturating_add(usize::from(visible_rows));
    let stop_row = visible_end.saturating_add(TRANSCRIPT_VIEWPORT_OVERSCAN_ROWS);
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
        };
    }

    let mut user_turn_seen = false;
    for (entry_index, entry) in state.transcript.iter().enumerate() {
        let card = cached_project_entry(state, entry_index, entry);
        let prepend_separator = card.role == TranscriptCardRole::UserPrompt && user_turn_seen;
        let block = card_visual_lines(
            &card,
            state.is_transcript_focused(),
            width,
            entry_index > 0,
            prepend_separator,
        );
        if card.role == TranscriptCardRole::UserPrompt {
            user_turn_seen = true;
        }
        for line in block {
            if current_row >= stop_row {
                return VisibleTranscriptVisualLines {
                    lines: visible_lines,
                    scroll_offset,
                    has_overflow_above: visible_start > 0,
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
        .saturating_add(TRANSCRIPT_VIEWPORT_OVERSCAN_ROWS);
    if state.transcript.is_empty() {
        return visible_visual_lines_windowed(state, width, 0, visible_rows as u16);
    }

    let mut blocks = Vec::new();
    let mut collected_rows = 0usize;
    let mut reached_start = false;
    for entry_index in (0..state.transcript.len()).rev() {
        let entry = &state.transcript[entry_index];
        let card = cached_project_entry(state, entry_index, entry);
        let prepend_separator = card.role == TranscriptCardRole::UserPrompt
            && has_user_prompt_before(state, entry_index);
        let block = card_visual_lines(
            &card,
            state.is_transcript_focused(),
            width,
            entry_index > 0,
            prepend_separator,
        );
        collected_rows = collected_rows.saturating_add(visual_rows_for_lines(&block, width));
        blocks.push(block);
        if entry_index == 0 {
            reached_start = true;
            break;
        }
        if collected_rows >= target_rows {
            break;
        }
    }

    let lines = blocks.into_iter().rev().flatten().collect::<Vec<_>>();
    let visible_start = collected_rows
        .saturating_sub(visible_rows)
        .saturating_sub(scrollback_rows);
    let mut visible =
        visible_visual_lines_from_visual_lines(&lines, width, visible_start, visible_rows as u16);
    visible.has_overflow_above = !reached_start || visible_start > 0;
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

fn visible_lines_from_visual_lines(
    lines: &[TranscriptVisualLine],
    width: u16,
    visible_start: usize,
    visible_rows: u16,
) -> VisibleTranscriptLines {
    visible_visual_lines_from_visual_lines(lines, width, visible_start, visible_rows)
        .into_visible_lines()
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
    }
}

fn transcript_cards_marker(state: &MissionControlState) -> u64 {
    if state.transcript.is_empty() {
        return 0;
    }
    state
        .transcript
        .iter()
        .enumerate()
        .fold(0u64, |marker, (entry_index, entry)| {
            hash_combine(
                marker,
                transcript_card_content_marker(state, entry_index, entry),
            )
        })
}

fn compact_visual_lines(state: &MissionControlState) -> Vec<TranscriptVisualLine> {
    transcript_visual_lines_for_width(state, CARD_LAYOUT_MIN_WIDTH.saturating_sub(1))
}

fn wide_visual_lines(state: &MissionControlState, width: u16) -> Vec<TranscriptVisualLine> {
    transcript_visual_lines_for_width(state, width)
}

fn transcript_visual_lines_for_width(
    state: &MissionControlState,
    width: u16,
) -> Vec<TranscriptVisualLine> {
    let cards = project_cards(state);
    let mut lines = Vec::new();
    let mut user_turn_seen = false;
    for (index, card) in cards.iter().enumerate() {
        let prepend_separator = card.role == TranscriptCardRole::UserPrompt && user_turn_seen;
        append_card_visual_lines(
            &mut lines,
            card,
            state.is_transcript_focused(),
            width,
            index > 0,
            prepend_separator,
        );
        if card.role == TranscriptCardRole::UserPrompt {
            user_turn_seen = true;
        }
    }
    lines
}

fn card_visual_lines(
    card: &TranscriptCard,
    active: bool,
    width: u16,
    prepend_blank: bool,
    prepend_separator: bool,
) -> Vec<TranscriptVisualLine> {
    let mut lines = Vec::new();
    append_card_visual_lines(
        &mut lines,
        card,
        active,
        width,
        prepend_blank,
        prepend_separator,
    );
    lines
}

fn append_card_visual_lines(
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    active: bool,
    width: u16,
    prepend_blank: bool,
    prepend_separator: bool,
) {
    if prepend_blank {
        lines.push(blank_visual_line(card));
    }
    if prepend_separator {
        if width >= CARD_LAYOUT_MIN_WIDTH {
            lines.push(wide_separator_visual_line(card, width));
        } else {
            lines.push(separator_visual_line(card));
        }
    }
    if width >= CARD_LAYOUT_MIN_WIDTH {
        append_wide_card_lines(lines, card, active, width);
    } else {
        append_compact_card_lines(lines, card, active);
    }
}

fn visual_rows_for_lines(lines: &[TranscriptVisualLine], width: u16) -> usize {
    lines.iter().map(|line| visual_line_rows(line, width)).sum()
}

fn has_user_prompt_before(state: &MissionControlState, entry_index: usize) -> bool {
    state.transcript[..entry_index].iter().any(|entry| {
        transcript::transcript_entry_parts(entry).is_some_and(|(_, kind, _)| kind == "you")
    })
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

fn copy_position_for_visual_cell(
    line: &TranscriptVisualLine,
    row: usize,
    column: usize,
    wrap_width: u16,
) -> Option<crate::tui::input::selection::TextPosition> {
    let column_offset = usize::from(line.visual_copy_column_offset);
    let aligned_copy_text = if column_offset == 0 {
        line.copy_text.clone()
    } else {
        format!("{}{}", " ".repeat(column_offset), line.copy_text)
    };
    let position =
        transcript::text_position_for_visual_cell(&aligned_copy_text, row, column, wrap_width)?;
    Some(crate::tui::input::selection::TextPosition::new(
        position
            .byte
            .saturating_sub(column_offset)
            .min(line.copy_text.len()),
        row,
        column,
    ))
}

pub(crate) fn text_position_for_visual_cell(
    state: &MissionControlState,
    visual_row: usize,
    column: usize,
    wrap_width: u16,
) -> Option<crate::tui::input::selection::TextPosition> {
    let lines = visual_lines(state, wrap_width);
    let mut current_row = 0usize;
    let mut byte_base = 0usize;
    let mut copy_line_seen = false;
    for line in &lines {
        if line.copyable && !line.copy_continuation && copy_line_seen {
            byte_base = byte_base.saturating_add(1);
        }
        if line.copyable {
            copy_line_seen = true;
        }

        let rows = visual_line_rows(line, wrap_width);
        let next_row = current_row.saturating_add(rows);
        if visual_row < next_row {
            if !line.copyable {
                return None;
            }
            let row_in_line = visual_row.saturating_sub(current_row);
            let position = copy_position_for_visual_cell(line, row_in_line, column, wrap_width)?;
            return Some(crate::tui::input::selection::TextPosition::new(
                byte_base.saturating_add(position.byte),
                visual_row,
                column,
            ));
        }
        current_row = next_row;
        if line.copyable {
            byte_base = byte_base.saturating_add(line.copy_text.len());
        }
    }
    None
}

pub(crate) fn activity_button_for_visual_cell(
    state: &MissionControlState,
    visual_row: usize,
    column: usize,
    wrap_width: u16,
) -> Option<ActivityId> {
    let lines = visual_lines(state, wrap_width);
    let mut current_row = 0usize;
    for line in &lines {
        let rows = visual_line_rows(line, wrap_width);
        let next_row = current_row.saturating_add(rows);
        if visual_row < next_row {
            let button = line.activity_button.as_ref()?;
            let row_in_line = visual_row.saturating_sub(current_row);
            return (row_in_line == 0
                && column >= usize::from(button.start_column)
                && column < usize::from(button.end_column))
            .then(|| button.activity_id.clone());
        }
        current_row = next_row;
    }
    None
}

pub(crate) fn visual_text(state: &MissionControlState) -> String {
    let mut text = String::new();
    let mut copy_line_seen = false;
    for line in visual_lines(state, CARD_LAYOUT_MIN_WIDTH)
        .into_iter()
        .filter(|line| line.copyable)
    {
        if !line.copy_continuation {
            if copy_line_seen {
                text.push('\n');
            }
            copy_line_seen = true;
        }
        text.push_str(&line.copy_text);
    }
    text
}

fn project_entry(state: &MissionControlState, entry_index: usize, entry: &str) -> TranscriptCard {
    #[cfg(test)]
    PROJECT_ENTRY_COUNT.with(|count| count.set(count.get().saturating_add(1)));

    let link = state.transcript_activity_links.get(&entry_index).cloned();
    let activity_id = link.as_ref().map(|link| link.activity_id.clone());
    let id = TranscriptCardId {
        entry_index,
        activity_id,
    };
    let active_assistant = state.active_assistant_transcript_index() == Some(entry_index);

    if let Some((_, kind, body)) = transcript::transcript_entry_parts(entry) {
        return match kind {
            "you" => basic_card(id, TranscriptCardRole::UserPrompt, "👤You", body),
            "bash" => basic_card(id, TranscriptCardRole::Bash, "⌘ Bash", body),
            "thinking" => basic_card(
                id,
                TranscriptCardRole::Reasoning,
                "🧠Reasoning Summary",
                body,
            ),
            "assistant" => assistant_card(id, body, active_assistant),
            "tool" => tool_card(state, id, link, body),
            "error" => basic_card(id, TranscriptCardRole::Error, "Error", body),
            "session" => basic_card(id, TranscriptCardRole::Session, "Session", body),
            _ => legacy_diagnostic_card(id, entry),
        };
    }

    if let Some(body) = entry.strip_prefix("hook: ") {
        return basic_card(id, TranscriptCardRole::Diagnostic, "Hook diagnostic", body);
    }
    if let Some(body) = entry.strip_prefix("canceled: ") {
        return TranscriptCard {
            status: TranscriptCardStatus::Canceled,
            ..basic_card(id, TranscriptCardRole::Diagnostic, "Canceled", body)
        };
    }
    if let Some((level, body)) = entry.split_once(": ") {
        let normalized = level.trim().to_ascii_lowercase();
        if matches!(normalized.as_str(), "info" | "warn" | "warning") {
            return basic_card(id, TranscriptCardRole::Diagnostic, level.trim(), body);
        }
        if normalized == "error" {
            return basic_card(id, TranscriptCardRole::Error, "Error", body);
        }
    }
    legacy_diagnostic_card(id, entry)
}

fn basic_card(
    id: TranscriptCardId,
    role: TranscriptCardRole,
    title: impl Into<String>,
    body: &str,
) -> TranscriptCard {
    let body = transcript::sanitize_preview(body.trim_end_matches('\n'));
    let body = if matches!(
        role,
        TranscriptCardRole::Session | TranscriptCardRole::Error
    ) {
        normalize_inline_separators(&body)
    } else {
        body
    };
    TranscriptCard {
        id,
        role,
        status: TranscriptCardStatus::None,
        title: title.into(),
        metadata: Vec::new(),
        body,
        assistant_lines: Vec::new(),
        children: Vec::new(),
    }
}

fn assistant_card(id: TranscriptCardId, body: &str, streaming: bool) -> TranscriptCard {
    let body = transcript::sanitize_preview(body.trim_end_matches('\n'));
    let rendered_body = streaming_assistant_render_body(&body, streaming);
    let assistant_lines = render(&rendered_body, RenderInputKind::Markdown);
    TranscriptCard {
        id,
        role: TranscriptCardRole::Assistant,
        status: if streaming {
            TranscriptCardStatus::Running
        } else {
            TranscriptCardStatus::Success
        },
        title: if streaming {
            "🤖Assistant …".to_string()
        } else {
            "🤖Assistant".to_string()
        },
        metadata: Vec::new(),
        body,
        assistant_lines,
        children: Vec::new(),
    }
}

fn tool_card(
    state: &MissionControlState,
    id: TranscriptCardId,
    link: Option<TranscriptActivityLink>,
    body: &str,
) -> TranscriptCard {
    let activity = link
        .as_ref()
        .and_then(|link| state.nodes.get(&link.activity_id).map(|node| (link, node)));
    let role = if link
        .as_ref()
        .is_some_and(|link| link.tool_name == "parallel_subagents")
        || body.contains("parallel_subagents")
    {
        TranscriptCardRole::SubagentBatch
    } else {
        TranscriptCardRole::Tool
    };
    let bash_mode_response = is_bash_mode_response_card(state, id.entry_index, link.as_ref());
    let title = if bash_mode_response {
        BASH_MODE_RESPONSE_TITLE.to_string()
    } else {
        tool_title(
            link.as_ref().map(|link| link.tool_name.as_str()),
            activity.map(|(_, node)| node.metadata.label.as_str()),
            role,
            body,
        )
    };
    let mut status = status_from_tool_body(body);
    let mut metadata = Vec::new();
    let mut preview = String::new();
    if let Some((_, node)) = activity {
        status = transcript_status_from_activity(node.status);
        if role == TranscriptCardRole::SubagentBatch {
            let compact = compact_activity_metadata(&node.metadata.fields, 4);
            if !compact.is_empty() {
                metadata.push(compact);
            }
        }
        preview = if bash_mode_response {
            full_activity_preview(&node.preview)
        } else {
            bounded_lines(&node.preview, TOOL_PREVIEW_LINES)
        };
    }
    let body =
        normalize_inline_separators(&transcript::sanitize_preview(body.trim_end_matches('\n')));
    if preview.is_empty() {
        preview = body.clone();
    }
    let children = if role == TranscriptCardRole::SubagentBatch {
        subagent_children(state, link.as_ref().map(|link| &link.activity_id), &body)
    } else {
        Vec::new()
    };
    TranscriptCard {
        id,
        role,
        status,
        title: transcript::sanitize_preview(&title),
        metadata,
        body: preview,
        assistant_lines: Vec::new(),
        children,
    }
}

fn is_bash_mode_response_card(
    state: &MissionControlState,
    entry_index: usize,
    link: Option<&TranscriptActivityLink>,
) -> bool {
    link.is_some_and(|link| matches!(link.tool_name.as_str(), "bash" | "shell"))
        && entry_index
            .checked_sub(1)
            .and_then(|index| state.transcript.get(index))
            .and_then(|entry| transcript::transcript_entry_parts(entry))
            .is_some_and(|(_, kind, _)| kind == "bash")
}

fn full_activity_preview(text: &str) -> String {
    redact_sensitive_text(text.trim_end_matches('\n'))
}

fn tool_title(
    linked_tool_name: Option<&str>,
    activity_label: Option<&str>,
    role: TranscriptCardRole,
    body: &str,
) -> String {
    linked_tool_name
        .and_then(nonempty_trimmed)
        .or_else(|| tool_name_from_status_body(body))
        .or_else(|| activity_label.and_then(tool_name_from_activity_label))
        .map(str::to_string)
        .unwrap_or_else(|| {
            if role == TranscriptCardRole::SubagentBatch {
                "parallel_subagents".to_string()
            } else {
                "Tool".to_string()
            }
        })
}

fn nonempty_trimmed(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn tool_name_from_status_body(body: &str) -> Option<&str> {
    let mut text = body.trim_start();
    if let Some(rest) = text
        .strip_prefix('✓')
        .or_else(|| text.strip_prefix('✗'))
        .or_else(|| text.strip_prefix('⟳'))
    {
        text = rest.trim_start();
    }
    tool_name_from_activity_label(text)
}

fn tool_name_from_activity_label(label: &str) -> Option<&str> {
    let first_segment = label.split([INLINE_SEPARATOR_CHAR, '·']).next()?.trim();
    first_segment
        .split_whitespace()
        .next()
        .and_then(nonempty_trimmed)
}

fn subagent_children(
    state: &MissionControlState,
    activity_id: Option<&ActivityId>,
    body: &str,
) -> Vec<TranscriptCardChild> {
    let from_activity = activity_id
        .and_then(|id| state.children.get(id))
        .map(|children| {
            children
                .iter()
                .filter_map(|child_id| {
                    let node = state.nodes.get(child_id)?;
                    Some(TranscriptCardChild {
                        label: normalize_inline_separators(&node.metadata.label),
                        status: transcript_status_from_activity(node.status),
                        metadata: vec![compact_activity_metadata(&node.metadata.fields, 3)]
                            .into_iter()
                            .filter(|value| !value.is_empty())
                            .collect(),
                        body: bounded_lines(&node.preview, CHILD_PREVIEW_LINES),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if !from_activity.is_empty() {
        return from_activity;
    }

    body.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            let rest = trimmed
                .strip_prefix("├─ ")
                .or_else(|| trimmed.strip_prefix("└─ "))?;
            let (label, status) = rsplit_once_inline_separator(rest)
                .map(|(label, status)| (label, status_from_text(status)))
                .unwrap_or((rest, TranscriptCardStatus::None));
            Some(TranscriptCardChild {
                label: transcript::sanitize_preview(label),
                status,
                metadata: Vec::new(),
                body: String::new(),
            })
        })
        .collect()
}

fn legacy_diagnostic_card(id: TranscriptCardId, entry: &str) -> TranscriptCard {
    basic_card(
        id,
        TranscriptCardRole::Diagnostic,
        "Legacy diagnostic",
        entry,
    )
}

fn card_header_title(card: &TranscriptCard) -> String {
    if matches!(
        card.role,
        TranscriptCardRole::Tool | TranscriptCardRole::SubagentBatch
    ) {
        return format!("🔧Tool: {}", card.title);
    }

    let status = display_status_mark(card);
    if status.is_empty() {
        card.title.clone()
    } else {
        format!("{status} {}", card.title)
    }
}

fn append_compact_card_lines(
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    active: bool,
) {
    let label_style = role_label_style(card.role, active);
    let body_style = role_body_style(card.role, active);
    let title = card_header_title(card);
    lines.push(TranscriptVisualLine {
        line: Line::from(Span::styled(title.clone(), label_style)),
        copy_text: title,
        copyable: true,
        copy_continuation: false,
        visual_copy_column_offset: 0,
        activity_button: None,
    });

    append_card_body_lines(lines, card, active, body_style, None, label_style);
}

fn append_wide_card_lines(
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    active: bool,
    width: u16,
) {
    let label_style = role_label_style(card.role, active);
    let body_style = role_body_style(card.role, active);
    let title = card_header_title(card);
    let title_text = format!("┌─ {title}");
    lines.push(TranscriptVisualLine {
        line: Line::from(Span::styled(
            pad_wide_edge(title_text, width, '┐'),
            label_style,
        )),
        copy_text: title,
        copyable: true,
        copy_continuation: false,
        visual_copy_column_offset: 3,
        activity_button: None,
    });

    append_card_body_lines(lines, card, active, body_style, Some(width), label_style);
    lines.push(wide_bottom_visual_line(card, width, label_style, active));
}

fn append_card_body_lines(
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    active: bool,
    body_style: Style,
    wide_width: Option<u16>,
    border_style: Style,
) {
    for metadata in &card.metadata {
        push_text_line(
            lines,
            card,
            format!("  {metadata}"),
            MATRIX_GREEN.dim(active),
            false,
            wide_width,
            border_style,
        );
    }

    if wide_width.is_none() {
        push_activity_button_line(lines, card, active);
    }

    if card.role == TranscriptCardRole::Assistant {
        for line in &card.assistant_lines {
            let copy_text = assistant_copy_projection(line);
            if let Some(width) = wide_width {
                let mut spans = Vec::with_capacity(line.spans.len().saturating_add(1));
                spans.push(AssistantVisualSpan::styled("  ", MATRIX_GREEN.pane(), None));
                spans.extend(line.spans.iter().cloned().map(|span| {
                    AssistantVisualSpan::styled(
                        span.text,
                        MATRIX_GREEN.display_role(span.role),
                        Some(span.role),
                    )
                }));
                push_wide_assistant_spans(lines, card, spans, true, width, border_style);
            } else {
                lines.push(TranscriptVisualLine {
                    line: indent_display_line(line.clone(), "  "),
                    copy_text: format!("  {copy_text}"),
                    copyable: true,
                    copy_continuation: false,
                    visual_copy_column_offset: code_block_gutter_copy_offset(line),
                    activity_button: None,
                });
            }
        }
    } else {
        for body_line in card.body.lines() {
            push_text_line(
                lines,
                card,
                format!("  {body_line}"),
                body_style,
                true,
                wide_width,
                border_style,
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
            MATRIX_GREEN.transcript_tool_body(),
            true,
            wide_width,
            border_style,
        );
        for metadata in &child.metadata {
            push_text_line(
                lines,
                card,
                format!("    {metadata}"),
                MATRIX_GREEN.dim(active),
                true,
                wide_width,
                border_style,
            );
        }
        for body_line in child.body.lines() {
            push_text_line(
                lines,
                card,
                format!("    {body_line}"),
                MATRIX_GREEN.transcript_tool_body(),
                true,
                wide_width,
                border_style,
            );
        }
    }
}

fn push_text_line(
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    text: String,
    style: Style,
    is_body: bool,
    wide_width: Option<u16>,
    wide_edge_style: Style,
) {
    if let Some(width) = wide_width {
        push_wide_spans(
            lines,
            card,
            vec![Span::styled(text, style)],
            is_body,
            width,
            wide_edge_style,
        );
        return;
    }

    lines.push(TranscriptVisualLine {
        line: Line::from(Span::styled(text.clone(), style)),
        copy_text: text,
        copyable: true,
        copy_continuation: false,
        visual_copy_column_offset: 0,
        activity_button: None,
    });
}

fn push_activity_button_line(
    lines: &mut Vec<TranscriptVisualLine>,
    card: &TranscriptCard,
    active: bool,
) {
    let Some(activity_id) = card_activity_button_id(card) else {
        return;
    };
    let button = ACTIVITY_BUTTON_LABEL;
    let button_style = MATRIX_GREEN
        .accent(active)
        .add_modifier(Modifier::UNDERLINED);
    let edge_style = MATRIX_GREEN.transcript_tool_body();
    let activity_button = |start_column: u16| TranscriptActivityButton {
        activity_id: activity_id.clone(),
        start_column,
        end_column: start_column.saturating_add(button.len() as u16),
    };

    lines.push(TranscriptVisualLine {
        line: Line::from(vec![
            Span::styled("  ", edge_style),
            Span::styled(button.to_string(), button_style),
        ]),
        copy_text: String::new(),
        copyable: true,
        copy_continuation: true,
        visual_copy_column_offset: 0,
        activity_button: Some(activity_button(2)),
    });
}

fn card_activity_button_id(card: &TranscriptCard) -> Option<ActivityId> {
    matches!(
        card.role,
        TranscriptCardRole::Tool | TranscriptCardRole::SubagentBatch
    )
    .then(|| card.id.activity_id.clone())
    .flatten()
}

fn push_wide_spans(
    lines: &mut Vec<TranscriptVisualLine>,
    _card: &TranscriptCard,
    spans: Vec<Span<'static>>,
    _is_body: bool,
    width: u16,
    edge_style: Style,
) {
    for (index, row_spans) in wrap_spans_to_width(spans, wide_content_width(width))
        .into_iter()
        .enumerate()
    {
        let copy_text = spans_text(&row_spans);
        lines.push(TranscriptVisualLine {
            line: wide_body_line(row_spans, width, edge_style),
            copy_text,
            copyable: true,
            copy_continuation: index > 0,
            visual_copy_column_offset: 2,
            activity_button: None,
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
    for (index, row_spans) in wrap_assistant_spans_to_width(spans, wide_content_width(width))
        .into_iter()
        .enumerate()
    {
        let copy_text = assistant_wide_copy_text(&row_spans);
        let visual_copy_column_offset =
            2u16.saturating_add(assistant_code_gutter_width(&row_spans));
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
            copyable: true,
            copy_continuation: index > 0,
            visual_copy_column_offset,
            activity_button: None,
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

fn assistant_copy_projection(line: &DisplayLine) -> String {
    if line
        .spans
        .iter()
        .all(|span| span.role != DisplayRole::CodeBlockGutter)
    {
        return plain_projection(std::slice::from_ref(line));
    }

    line.spans
        .iter()
        .filter(|span| span.role != DisplayRole::CodeBlockGutter)
        .map(|span| span.text.as_str())
        .collect()
}

fn code_block_gutter_copy_offset(line: &DisplayLine) -> u16 {
    display_width_to_u16(
        line.spans
            .iter()
            .filter(|span| span.role == DisplayRole::CodeBlockGutter)
            .map(|span| UnicodeWidthStr::width(span.text.as_str()))
            .sum(),
    )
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
    edge_style: Style,
) -> Line<'static> {
    let mut spans = Vec::with_capacity(content_spans.len().saturating_add(3));
    spans.push(Span::styled("│ ", edge_style));
    let content_width = spans_display_width(&content_spans);
    spans.append(&mut content_spans);
    let total_without_padding = 2usize.saturating_add(content_width).saturating_add(1);
    let padding = usize::from(width).saturating_sub(total_without_padding);
    if padding > 0 {
        spans.push(Span::styled(" ".repeat(padding), edge_style));
    }
    spans.push(Span::styled("│", edge_style));
    Line::from(spans)
}

fn wrap_spans_to_width(spans: Vec<Span<'static>>, max_width: usize) -> Vec<Vec<Span<'static>>> {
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
            if unit_width > max_width {
                continue;
            }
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
            if row_width == max_width {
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
            if unit_width > max_width {
                continue;
            }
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
            if row_width == max_width {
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

fn wide_content_width(width: u16) -> usize {
    usize::from(width).saturating_sub(3).max(1)
}

fn spans_text(spans: &[Span<'static>]) -> String {
    spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect::<String>()
}

fn spans_display_width(spans: &[Span<'static>]) -> usize {
    spans
        .iter()
        .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
        .sum()
}

fn blank_visual_line(_card: &TranscriptCard) -> TranscriptVisualLine {
    TranscriptVisualLine {
        line: Line::from(""),
        copy_text: String::new(),
        copyable: true,
        copy_continuation: false,
        visual_copy_column_offset: 0,
        activity_button: None,
    }
}

fn separator_visual_line(_card: &TranscriptCard) -> TranscriptVisualLine {
    TranscriptVisualLine {
        line: Line::from(Span::styled(
            TRANSCRIPT_TURN_SEPARATOR,
            MATRIX_GREEN.dim(false).add_modifier(Modifier::DIM),
        )),
        copy_text: TRANSCRIPT_TURN_SEPARATOR.to_string(),
        copyable: true,
        copy_continuation: false,
        visual_copy_column_offset: 0,
        activity_button: None,
    }
}

fn wide_separator_visual_line(_card: &TranscriptCard, width: u16) -> TranscriptVisualLine {
    TranscriptVisualLine {
        line: Line::from(Span::styled(
            pad_wide_edge("├─ user turn ".to_string(), width, '┤'),
            MATRIX_GREEN.dim(false).add_modifier(Modifier::DIM),
        )),
        copy_text: TRANSCRIPT_TURN_SEPARATOR.to_string(),
        copyable: true,
        copy_continuation: false,
        visual_copy_column_offset: 0,
        activity_button: None,
    }
}

fn wide_bottom_visual_line(
    card: &TranscriptCard,
    width: u16,
    style: Style,
    active: bool,
) -> TranscriptVisualLine {
    let width = usize::from(width.max(2));
    let button = card_activity_button_id(card).map(|activity_id| {
        let button_width = UnicodeWidthStr::width(ACTIVITY_BUTTON_LABEL);
        let start_column = width.saturating_sub(1 + button_width) as u16;
        TranscriptActivityButton {
            activity_id,
            start_column,
            end_column: start_column.saturating_add(button_width as u16),
        }
    });
    let line = if button.is_some() {
        let button_style = MATRIX_GREEN
            .accent(active)
            .add_modifier(Modifier::UNDERLINED);
        let button_width = UnicodeWidthStr::width(ACTIVITY_BUTTON_LABEL);
        let left_edge_width = width.saturating_sub(1 + button_width + 1);
        Line::from(vec![
            Span::styled("└", style),
            Span::styled("─".repeat(left_edge_width), style),
            Span::styled(ACTIVITY_BUTTON_LABEL.to_string(), button_style),
            Span::styled("┘", style),
        ])
    } else {
        Line::from(Span::styled(
            format!("└{}┘", "─".repeat(width.saturating_sub(2))),
            style,
        ))
    };

    TranscriptVisualLine {
        line,
        copy_text: String::new(),
        copyable: false,
        copy_continuation: false,
        visual_copy_column_offset: 0,
        activity_button: button,
    }
}

fn pad_wide_edge(text: String, width: u16, end: char) -> String {
    let width = usize::from(width.max(1));
    let target_width = width.saturating_sub(1);
    let mut text = truncate_to_display_width(&text, target_width);
    let current = UnicodeWidthStr::width(text.as_str());
    if current < target_width {
        text.push_str(&"─".repeat(target_width - current));
    }
    text.push(end);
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
        | TranscriptCardRole::Empty => MATRIX_GREEN.muted(active),
        TranscriptCardRole::Reasoning => MATRIX_GREEN.dim(active).add_modifier(Modifier::BOLD),
        TranscriptCardRole::Tool | TranscriptCardRole::SubagentBatch => {
            MATRIX_GREEN.accent(active).add_modifier(Modifier::BOLD)
        }
        TranscriptCardRole::UserPrompt | TranscriptCardRole::Assistant => {
            MATRIX_GREEN.accent(active).add_modifier(Modifier::BOLD)
        }
    }
}

fn role_body_style(role: TranscriptCardRole, _active: bool) -> Style {
    match role {
        TranscriptCardRole::UserPrompt | TranscriptCardRole::Bash => {
            MATRIX_GREEN.transcript_user_body()
        }
        TranscriptCardRole::Tool | TranscriptCardRole::SubagentBatch => {
            MATRIX_GREEN.transcript_tool_body()
        }
        TranscriptCardRole::Error => MATRIX_GREEN.transcript_error_body(),
        TranscriptCardRole::Session | TranscriptCardRole::Diagnostic => {
            MATRIX_GREEN.transcript_session_body()
        }
        TranscriptCardRole::Reasoning => MATRIX_GREEN.dim(false),
        TranscriptCardRole::Assistant | TranscriptCardRole::Empty => MATRIX_GREEN.pane(),
    }
}

fn transcript_status_from_activity(status: ActivityStatus) -> TranscriptCardStatus {
    match status {
        ActivityStatus::Queued | ActivityStatus::Running | ActivityStatus::Writing => {
            TranscriptCardStatus::Running
        }
        ActivityStatus::Success => TranscriptCardStatus::Success,
        ActivityStatus::Failed => TranscriptCardStatus::Failed,
        ActivityStatus::Canceled => TranscriptCardStatus::Canceled,
    }
}

fn status_from_tool_body(body: &str) -> TranscriptCardStatus {
    let trimmed = body.trim_start();
    if trimmed.starts_with('✓') {
        TranscriptCardStatus::Success
    } else if trimmed.starts_with('✗') {
        TranscriptCardStatus::Failed
    } else if trimmed.starts_with('⟳') {
        TranscriptCardStatus::Running
    } else {
        TranscriptCardStatus::None
    }
}

fn status_from_text(text: &str) -> TranscriptCardStatus {
    match text.trim() {
        "queued" | "running" | "writing" => TranscriptCardStatus::Running,
        "completed" | "success" => TranscriptCardStatus::Success,
        "failed" | "failure" => TranscriptCardStatus::Failed,
        "canceled" => TranscriptCardStatus::Canceled,
        _ => TranscriptCardStatus::None,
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

fn status_mark(status: TranscriptCardStatus) -> &'static str {
    match status {
        TranscriptCardStatus::Running => activity_status_mark(ActivityStatus::Running),
        TranscriptCardStatus::Success => activity_status_mark(ActivityStatus::Success),
        TranscriptCardStatus::Failed => activity_status_mark(ActivityStatus::Failed),
        TranscriptCardStatus::Canceled => activity_status_mark(ActivityStatus::Canceled),
        TranscriptCardStatus::None => "",
    }
}

fn bounded_lines(text: &str, max_lines: usize) -> String {
    let text = redact_sensitive_text(text.trim_end_matches('\n'));
    if text.is_empty() {
        return String::new();
    }
    text.lines()
        .take(max_lines)
        .map(|line| truncate_preview_line(line, PREVIEW_LINE_MAX_DISPLAY_WIDTH))
        .collect::<Vec<_>>()
        .join("\n")
}

fn truncate_preview_line(line: &str, max_width: usize) -> String {
    const MARKER: &str = "… [truncated]";
    if UnicodeWidthStr::width(line) <= max_width {
        return line.to_string();
    }
    let marker_width = UnicodeWidthStr::width(MARKER);
    let content_width = max_width.saturating_sub(marker_width);
    let mut out = String::new();
    let mut width = 0usize;
    for grapheme in line.graphemes(true) {
        let next_width = width.saturating_add(UnicodeWidthStr::width(grapheme));
        if next_width > content_width {
            break;
        }
        out.push_str(grapheme);
        width = next_width;
    }
    out.push_str(MARKER);
    out
}

fn streaming_assistant_render_body(body: &str, streaming: bool) -> std::borrow::Cow<'_, str> {
    if !streaming
        || (body.len() <= STREAMING_ASSISTANT_MARKDOWN_PREVIEW_BYTES
            && !exceeds_line_limit(body, STREAMING_ASSISTANT_MARKDOWN_PREVIEW_LINES))
    {
        return std::borrow::Cow::Borrowed(body);
    }

    let suffix = utf8_suffix(body, STREAMING_ASSISTANT_MARKDOWN_PREVIEW_BYTES);
    let recent = recent_lines_suffix(suffix, STREAMING_ASSISTANT_MARKDOWN_PREVIEW_LINES);
    std::borrow::Cow::Owned(format!("{STREAMING_ASSISTANT_PREVIEW_MARKER}\n{recent}"))
}

fn exceeds_line_limit(text: &str, max_lines: usize) -> bool {
    text.lines().nth(max_lines).is_some()
}

fn recent_lines_suffix(text: &str, max_lines: usize) -> &str {
    if max_lines == 0 {
        return "";
    }
    text.match_indices('\n')
        .rev()
        .nth(max_lines - 1)
        .map(|(index, _)| &text[index + 1..])
        .unwrap_or(text)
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
    use crate::output::{
        ActivityEvent, ActivityKind, ActivityMetadata, ActivityStatus, OutputEvent,
    };

    fn roles(state: &MissionControlState) -> Vec<TranscriptCardRole> {
        project_cards(state)
            .into_iter()
            .map(|card| card.role)
            .collect()
    }

    fn linked_tool_state(
        id: &str,
        tool_name: &str,
        activity_label: &str,
        status: ActivityStatus,
        fields: Vec<(String, String)>,
        preview: &str,
    ) -> MissionControlState {
        let mut state = MissionControlState::default();
        let id = ActivityId::new(id);
        state.transcript.push(format!(
            "tool: {} {activity_label}",
            status_mark(transcript_status_from_activity(status))
        ));
        state.transcript_activity_links.insert(
            0,
            TranscriptActivityLink {
                activity_id: id.clone(),
                tool_name: tool_name.to_string(),
            },
        );
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: if tool_name == "parallel_subagents" {
                ActivityKind::SubagentBatch
            } else {
                ActivityKind::Tool
            },
            status,
            metadata: ActivityMetadata {
                label: activity_label.to_string(),
                detail: None,
                fields,
            },
        });
        state.apply_activity_event(ActivityEvent::Delta {
            id,
            preview: preview.to_string(),
        });
        state
    }

    #[test]
    fn projects_core_transcript_roles_and_stable_ids() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "prompt".into(),
        });
        state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
            text: "summary".into(),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "answer".into(),
        });
        state.record_error_transcript("boom");

        let cards = project_cards(&state);
        assert_eq!(
            cards.iter().map(|card| card.role).collect::<Vec<_>>(),
            vec![
                TranscriptCardRole::UserPrompt,
                TranscriptCardRole::Reasoning,
                TranscriptCardRole::Assistant,
                TranscriptCardRole::Error,
            ]
        );
        assert_eq!(cards[0].id.entry_index, 0);
        assert_eq!(cards[2].id.entry_index, 2);
        assert_eq!(cards[0].title, "👤You");
        assert_eq!(cards[1].title, "🧠Reasoning Summary");
        assert_eq!(cards[2].title, "🤖Assistant");
    }

    #[test]
    fn projects_bash_command_as_bash_card_not_user_turn() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::BashCommand {
            command: "printf hi".into(),
        });

        let cards = project_cards(&state);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].role, TranscriptCardRole::Bash);
        assert_eq!(cards[0].title, "⌘ Bash");
        assert_eq!(cards[0].body, "printf hi");
    }

    #[test]
    fn bash_mode_tool_card_uses_full_activity_preview_inline() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("bash_mode_1");
        state.apply_output_event(&OutputEvent::BashCommand {
            command: "printf 'one\\ntwo\\nthree\\nfour\\nfive\\n'".into(),
        });
        state.transcript.push("tool: ✓ bash • exit 0".to_string());
        state.transcript_activity_links.insert(
            1,
            TranscriptActivityLink {
                activity_id: id.clone(),
                tool_name: "bash".to_string(),
            },
        );
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Success,
            metadata: ActivityMetadata::new("bash"),
        });
        state.apply_activity_event(ActivityEvent::Delta {
            id,
            preview: "STATUS: success\nCOMMAND: printf\nEXIT_CODE: 0\nOUTPUT:\none\ntwo\nthree\nfour\nfive\n".to_string(),
        });

        let cards = project_cards(&state);
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].role, TranscriptCardRole::Bash);
        assert_eq!(cards[1].role, TranscriptCardRole::Tool);
        assert_eq!(cards[1].title, BASH_MODE_RESPONSE_TITLE);
        assert!(cards[1].body.contains("OUTPUT:"), "{}", cards[1].body);
        assert!(cards[1].body.contains("five"), "{}", cards[1].body);
        assert!(cards[1].body.lines().count() > TOOL_PREVIEW_LINES);

        let visual = state.transcript_visual_text();
        assert!(visual.contains("⌘ Bash\n  printf"), "{visual}");
        assert!(
            visual.contains("🔧Tool: Bash Mode Response\n  STATUS: success"),
            "{visual}"
        );
        assert!(visual.contains("OUTPUT:\n  one"), "{visual}");
        assert!(visual.contains("five"), "{visual}");
    }

    #[test]
    fn normal_bash_tool_card_keeps_compact_preview() {
        let state = linked_tool_state(
            "call_bash",
            "bash",
            "bash printf",
            ActivityStatus::Success,
            Vec::new(),
            "STATUS: success\nCOMMAND: printf\nEXIT_CODE: 0\nOUTPUT:\none\ntwo\nthree\nfour\nfive\n",
        );

        let cards = project_cards(&state);
        assert_eq!(cards[0].title, "bash");
        assert_eq!(cards[0].body.lines().count(), TOOL_PREVIEW_LINES);
        assert!(cards[0].body.contains("OUTPUT:"), "{}", cards[0].body);
        assert!(!cards[0].body.contains("one"), "{}", cards[0].body);

        let visual = state.transcript_visual_text();
        assert!(
            visual.contains("🔧Tool: bash\n  STATUS: success"),
            "{visual}"
        );
        assert!(!visual.contains("five"), "{visual}");
    }

    #[test]
    fn projects_empty_state() {
        let state = MissionControlState::default();
        let cards = project_cards(&state);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].role, TranscriptCardRole::Empty);
        assert!(cards[0].body.contains("Transcript will appear here"));
    }

    #[test]
    fn maps_local_diagnostics_sessions_canceled_and_legacy_safely() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::Diagnostic {
            level: "info".into(),
            message: "note".into(),
        });
        state.apply_output_event(&OutputEvent::Diagnostic {
            level: "warning".into(),
            message: "careful".into(),
        });
        state.apply_output_event(&OutputEvent::Diagnostic {
            level: "error".into(),
            message: "bad".into(),
        });
        state.record_canceled_transcript("prompt text");
        state.transcript.push("session • restored".to_string());
        state.transcript.push("weird legacy prefix".to_string());
        state.invalidate_transcript_cache();

        let cards = project_cards(&state);
        assert_eq!(
            cards.iter().map(|card| card.role).collect::<Vec<_>>(),
            vec![
                TranscriptCardRole::Diagnostic,
                TranscriptCardRole::Diagnostic,
                TranscriptCardRole::Error,
                TranscriptCardRole::Diagnostic,
                TranscriptCardRole::Session,
                TranscriptCardRole::Diagnostic,
            ]
        );
        assert_eq!(cards[3].title, "Canceled");
        assert_eq!(cards[3].body, "prompt text");
        assert_eq!(cards[5].title, "Legacy diagnostic");
    }

    #[test]
    fn maps_hook_diagnostic_without_raw_prefix_in_body() {
        let mut state = MissionControlState::default();
        state.transcript.push("hook: tool warning".to_string());
        let cards = project_cards(&state);
        assert_eq!(cards[0].role, TranscriptCardRole::Diagnostic);
        assert_eq!(cards[0].title, "Hook diagnostic");
        assert_eq!(cards[0].body, "tool warning");
        assert!(!cards[0].body.contains("hook:"));
    }

    #[test]
    fn detects_parallel_subagents_and_child_rows_from_activity() {
        let mut state = MissionControlState::default();
        let parent = ActivityId::new("call_parallel");
        state
            .transcript
            .push("tool: ⟳ parallel_subagents • running".to_string());
        state.transcript_activity_links.insert(
            0,
            TranscriptActivityLink {
                activity_id: parent.clone(),
                tool_name: "parallel_subagents".to_string(),
            },
        );
        state.apply_activity_event(ActivityEvent::Started {
            id: parent.clone(),
            parent_id: None,
            kind: ActivityKind::SubagentBatch,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("parallel_subagents • 2 tasks"),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("call_parallel/g1"),
            parent_id: Some(parent.clone()),
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Success,
            metadata: ActivityMetadata::new("g1 identity rust-dev"),
        });

        let cards = project_cards(&state);
        assert_eq!(cards[0].role, TranscriptCardRole::SubagentBatch);
        assert_eq!(cards[0].children.len(), 1);
        assert_eq!(cards[0].children[0].status, TranscriptCardStatus::Success);
    }

    #[test]
    fn tool_card_headers_show_tool_label_while_body_keeps_metadata() {
        let mut state = linked_tool_state(
            "call_read",
            "read",
            "read src/tui/transcript_cards.rs",
            ActivityStatus::Success,
            vec![(
                "path".to_string(),
                "src/tui/transcript_cards.rs".to_string(),
            )],
            "STATUS: success\nPATH: src/tui/transcript_cards.rs\nOUTPUT:\ncontents",
        );

        let cards = project_cards(&state);
        assert_eq!(cards[0].title, "read");
        assert!(cards[0].body.contains("STATUS: success"));
        assert!(cards[0].body.contains("PATH: src/tui/transcript_cards.rs"));

        let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
        let wide_header = line_text(&wide_lines[0].line);
        assert!(wide_header.starts_with("┌─ 🔧Tool: read"), "{wide_header}");
        assert!(!wide_header.starts_with("┌─ read"), "{wide_header}");
        assert!(!wide_header.contains('✓'), "{wide_header}");
        assert!(
            !wide_header.contains("src/tui/transcript_cards.rs"),
            "{wide_header}"
        );
        assert!(!wide_header.contains("STATUS"), "{wide_header}");

        let compact_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH - 1);
        let compact_header = line_text(&compact_lines[0].line);
        assert_eq!(compact_header, "🔧Tool: read");

        let visual = state.transcript_visual_text();
        assert!(
            visual.contains("🔧Tool: read\n  STATUS: success"),
            "{visual}"
        );
        assert!(
            visual.contains("PATH: src/tui/transcript_cards.rs"),
            "{visual}"
        );
        assert!(
            !visual.contains("🔧Tool: read src/tui/transcript_cards.rs\n  STATUS"),
            "{visual}"
        );

        state.start_selection(
            crate::tui::layout::TuiPane::Transcript,
            crate::tui::input::selection::TextPosition::new(0, 0, 0),
        );
        state.update_selection(
            crate::tui::layout::TuiPane::Transcript,
            crate::tui::input::selection::TextPosition::new(visual.len(), 0, visual.len()),
        );
        let copied = state
            .finish_selection(crate::tui::layout::TuiPane::Transcript)
            .expect("copied text");
        assert!(
            copied.contains("🔧Tool: read\n  STATUS: success"),
            "{copied}"
        );
        assert!(!copied.contains('┌'), "{copied}");
    }

    #[test]
    fn bash_and_skill_tool_card_headers_omit_metadata_kept_in_body() {
        let state = linked_tool_state(
            "call_bash",
            "bash",
            "bash cargo check",
            ActivityStatus::Success,
            vec![("exit_code".to_string(), "0".to_string())],
            "STATUS: success\nCOMMAND: cargo check\nEXIT_CODE: 0\nOUTPUT:\nok",
        );

        let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
        let wide_header = line_text(&wide_lines[0].line);
        assert!(wide_header.starts_with("┌─ 🔧Tool: bash"), "{wide_header}");
        assert!(!wide_header.starts_with("┌─ bash"), "{wide_header}");
        assert!(!wide_header.contains("cargo check"), "{wide_header}");

        let visual = state.transcript_visual_text();
        assert!(
            visual.contains("🔧Tool: bash\n  STATUS: success"),
            "{visual}"
        );
        assert!(visual.contains("COMMAND: cargo check"), "{visual}");

        let state = linked_tool_state(
            "call_skill",
            "skill",
            "skill ratatui-rust-development",
            ActivityStatus::Success,
            vec![("reference".to_string(), "SKILL.md".to_string())],
            "STATUS: success\nSKILL: ratatui-rust-development\nREFERENCE: SKILL.md",
        );
        let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
        let wide_header = line_text(&wide_lines[0].line);
        assert!(wide_header.starts_with("┌─ 🔧Tool: skill"), "{wide_header}");
        assert!(!wide_header.starts_with("┌─ skill"), "{wide_header}");
        assert!(
            !wide_header.contains("ratatui-rust-development"),
            "{wide_header}"
        );
        assert!(!wide_header.contains("SKILL.md"), "{wide_header}");

        let visual = state.transcript_visual_text();
        assert!(
            visual.contains("🔧Tool: skill\n  STATUS: success"),
            "{visual}"
        );
        assert!(
            visual.contains("SKILL: ratatui-rust-development"),
            "{visual}"
        );
        assert!(visual.contains("REFERENCE: SKILL.md"), "{visual}");
    }

    #[test]
    fn parallel_subagents_card_header_uses_dispatch_name_without_task_metadata() {
        let state = linked_tool_state(
            "call_parallel",
            "parallel_subagents",
            "parallel_subagents • 2 tasks",
            ActivityStatus::Running,
            vec![("tasks".to_string(), "2".to_string())],
            "STATUS: running\nTASK_COUNT: 2\nTASK_IDS: g1, g2\nsummary: total=2 completed=0 failed=0",
        );

        let cards = project_cards(&state);
        assert_eq!(cards[0].role, TranscriptCardRole::SubagentBatch);
        assert_eq!(cards[0].title, "parallel_subagents");
        assert!(
            cards[0]
                .metadata
                .iter()
                .any(|value| value.contains("tasks 2"))
        );

        let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
        let wide_header = line_text(&wide_lines[0].line);
        assert!(
            wide_header.starts_with("┌─ 🔧Tool: parallel_subagents"),
            "{wide_header}"
        );
        assert!(!wide_header.contains("2 tasks"), "{wide_header}");
        assert!(!wide_header.contains('⟳'), "{wide_header}");

        let rendered = wide_lines
            .iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains(ACTIVITY_BUTTON_LABEL), "{rendered}");
        assert!(rendered.contains("TASK_COUNT: 2"), "{rendered}");
    }

    #[test]
    fn tool_and_subagent_cards_expose_activity_button_without_copy_text() {
        let mut state = MissionControlState::default();
        let tool_id = ActivityId::new("call_read");
        let batch_id = ActivityId::new("call_parallel");
        state.transcript.push("tool: ✓ read • done".to_string());
        state
            .transcript
            .push("tool: ⟳ parallel_subagents • running".to_string());
        state.transcript_activity_links.insert(
            0,
            TranscriptActivityLink {
                activity_id: tool_id.clone(),
                tool_name: "read".to_string(),
            },
        );
        state.transcript_activity_links.insert(
            1,
            TranscriptActivityLink {
                activity_id: batch_id.clone(),
                tool_name: "parallel_subagents".to_string(),
            },
        );
        state.invalidate_transcript_cache();

        for width in [CARD_LAYOUT_MIN_WIDTH - 1, CARD_LAYOUT_MIN_WIDTH] {
            let lines = visual_lines(&state, width);
            let rendered = lines
                .iter()
                .map(|line| line_text(&line.line))
                .collect::<Vec<_>>()
                .join("\n");
            assert_eq!(
                rendered.matches(ACTIVITY_BUTTON_LABEL).count(),
                2,
                "width {width}"
            );
            assert!(!rendered.contains("[activity]"), "width {width}");
            assert!(
                lines.iter().any(|line| line
                    .activity_button
                    .as_ref()
                    .map(|button| &button.activity_id)
                    == Some(&tool_id)),
                "tool button missing at width {width}"
            );
            assert!(
                lines.iter().any(|line| line
                    .activity_button
                    .as_ref()
                    .map(|button| &button.activity_id)
                    == Some(&batch_id)),
                "subagent batch button missing at width {width}"
            );
        }

        let copy_text = visual_text(&state);
        assert!(!copy_text.contains(ACTIVITY_BUTTON_LABEL), "{copy_text}");
        assert!(!copy_text.contains("[activity]"), "{copy_text}");
    }

    #[test]
    fn wide_activity_button_renders_on_bottom_right_border_line() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("call_read");
        state.transcript.push("tool: ✓ read • done".to_string());
        state.transcript_activity_links.insert(
            0,
            TranscriptActivityLink {
                activity_id: id.clone(),
                tool_name: "read".to_string(),
            },
        );
        state.invalidate_transcript_cache();

        let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
        let wide_button_line = wide_lines
            .iter()
            .find(|line| line_text(&line.line).contains(ACTIVITY_BUTTON_LABEL))
            .expect("wide activity button");
        let wide_text = line_text(&wide_button_line.line);
        let label_byte_start = wide_text
            .find(ACTIVITY_BUTTON_LABEL)
            .expect("right-aligned activity label");
        let label_column = UnicodeWidthStr::width(&wide_text[..label_byte_start]);
        assert_eq!(
            label_column,
            usize::from(CARD_LAYOUT_MIN_WIDTH) - 1 - ACTIVITY_BUTTON_LABEL.len(),
            "{wide_text}"
        );
        assert!(wide_text.starts_with('└'), "{wide_text}");
        assert!(
            wide_text.ends_with(&format!("{ACTIVITY_BUTTON_LABEL}┘")),
            "{wide_text}"
        );
        assert_eq!(
            wide_text.chars().count(),
            usize::from(CARD_LAYOUT_MIN_WIDTH)
        );
        assert_eq!(
            wide_button_line.activity_button.as_ref().map(|button| (
                button.activity_id.clone(),
                button.start_column,
                button.end_column,
            )),
            Some((
                id.clone(),
                (usize::from(CARD_LAYOUT_MIN_WIDTH) - 1 - ACTIVITY_BUTTON_LABEL.len()) as u16,
                (usize::from(CARD_LAYOUT_MIN_WIDTH) - 1) as u16,
            ))
        );
        assert!(!wide_text.contains("[activity]"));

        let compact_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH - 1);
        let compact_text = compact_lines
            .iter()
            .map(|line| line_text(&line.line))
            .find(|text| text.contains(ACTIVITY_BUTTON_LABEL))
            .expect("compact activity button");
        assert!(
            compact_text.starts_with(&format!("  {ACTIVITY_BUTTON_LABEL}")),
            "{compact_text}"
        );
        assert!(!compact_text.contains('└'));
    }

    #[test]
    fn wide_assistant_card_border_spans_use_header_style_without_coloring_body() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "plain answer".into(),
        });

        let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
        let header_style = wide_lines[0].line.spans[0].style;
        let body_line = wide_lines
            .iter()
            .find(|line| line_text(&line.line).starts_with('│'))
            .expect("assistant body line");
        let bottom_line = wide_lines.last().expect("assistant bottom line");

        assert_eq!(body_line.line.spans.first().unwrap().style, header_style);
        assert_eq!(body_line.line.spans.last().unwrap().style, header_style);
        assert_eq!(bottom_line.line.spans.first().unwrap().style, header_style);

        let body_span = body_line
            .line
            .spans
            .iter()
            .find(|span| span.content.as_ref().contains("plain answer"))
            .expect("assistant body span");
        assert_ne!(body_span.style, header_style);
        assert_eq!(body_span.style, MATRIX_GREEN.pane());
    }

    #[test]
    fn wide_tool_card_border_spans_match_header_and_keep_button_hit_target() {
        let state = linked_tool_state(
            "call_read",
            "read",
            "read src/lib.rs",
            ActivityStatus::Success,
            Vec::new(),
            "STATUS: success\nOUTPUT:\ncontents",
        );

        let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
        let header_style = wide_lines[0].line.spans[0].style;
        let body_line = wide_lines
            .iter()
            .find(|line| line_text(&line.line).contains("STATUS: success"))
            .expect("tool body line");
        assert_eq!(body_line.line.spans.first().unwrap().style, header_style);
        assert_eq!(body_line.line.spans.last().unwrap().style, header_style);
        let body_span = body_line
            .line
            .spans
            .iter()
            .find(|span| span.content.as_ref().contains("STATUS: success"))
            .expect("tool body span");
        assert_ne!(body_span.style, header_style);
        assert_eq!(body_span.style, MATRIX_GREEN.transcript_tool_body());

        let button_line = wide_lines
            .iter()
            .find(|line| line.activity_button.is_some())
            .expect("activity button line");
        assert_eq!(button_line.line.spans.first().unwrap().style, header_style);
        assert_eq!(button_line.line.spans.last().unwrap().style, header_style);
        let button_span = button_line
            .line
            .spans
            .iter()
            .find(|span| span.content.as_ref() == ACTIVITY_BUTTON_LABEL)
            .expect("button span");
        assert_ne!(button_span.style, header_style);
        assert!(
            button_span
                .style
                .add_modifier
                .contains(Modifier::UNDERLINED)
        );
        assert_eq!(
            button_line.activity_button.as_ref().map(|button| (
                &button.activity_id,
                button.start_column,
                button.end_column
            )),
            Some((
                &ActivityId::new("call_read"),
                (usize::from(CARD_LAYOUT_MIN_WIDTH) - 1 - ACTIVITY_BUTTON_LABEL.len()) as u16,
                (usize::from(CARD_LAYOUT_MIN_WIDTH) - 1) as u16,
            ))
        );
    }

    #[test]
    fn activity_button_hit_testing_only_matches_button_columns() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("call_read");
        state.transcript.push("tool: ✓ read • done".to_string());
        state.transcript_activity_links.insert(
            0,
            TranscriptActivityLink {
                activity_id: id.clone(),
                tool_name: "read".to_string(),
            },
        );
        state.invalidate_transcript_cache();

        for width in [CARD_LAYOUT_MIN_WIDTH - 1, CARD_LAYOUT_MIN_WIDTH] {
            let lines = visual_lines(&state, width);
            let (row, button) = lines
                .iter()
                .enumerate()
                .find_map(|(row, line)| line.activity_button.as_ref().map(|button| (row, button)))
                .expect("activity button");

            assert_eq!(
                activity_button_for_visual_cell(
                    &state,
                    row,
                    usize::from(button.start_column),
                    width,
                ),
                Some(id.clone()),
                "width {width}"
            );
            assert_eq!(
                activity_button_for_visual_cell(
                    &state,
                    row,
                    usize::from(button.start_column.saturating_sub(1)),
                    width,
                ),
                None,
                "width {width}"
            );
            assert_eq!(
                activity_button_for_visual_cell(&state, row, usize::from(button.end_column), width),
                None,
                "width {width}"
            );
        }
    }

    #[test]
    fn tool_card_without_activity_link_has_no_activity_button() {
        let state = MissionControlState {
            transcript: vec!["tool: ✓ read • done".to_string()],
            ..Default::default()
        };

        let rendered = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH)
            .iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>()
            .join("\n");

        assert!(!rendered.contains(ACTIVITY_BUTTON_LABEL));
        assert!(!rendered.contains("[activity]"));
        assert!(
            visual_lines(&state, CARD_LAYOUT_MIN_WIDTH)
                .iter()
                .all(|line| line.activity_button.is_none())
        );
    }

    #[test]
    fn visual_text_excludes_card_decoration_and_keeps_labels() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "hello".into(),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "**world**".into(),
        });

        let text = visual_text(&state);
        assert!(text.contains("👤You\n  hello"));
        assert!(text.contains("🤖Assistant\n  world"));
        assert!(!text.contains('┌'));
        assert!(!text.contains('│'));
    }

    fn line_text(line: &Line<'static>) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>()
    }

    #[test]
    fn wraps_warning_emoji_sequence_by_display_width() {
        let text = "- ⚠️ Existing worktree changes remain";
        let max_width = UnicodeWidthStr::width(text) - 1;

        let rows = wrap_spans_to_width(vec![Span::raw(text.to_string())], max_width);

        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows.iter().map(|row| spans_text(row)).collect::<String>(),
            text
        );
        assert!(
            rows.iter().all(|row| spans_display_width(row) <= max_width),
            "rows exceeded {max_width}: {rows:?}"
        );
    }

    #[test]
    fn wide_card_borders_hold_with_grapheme_clusters() {
        let state = linked_tool_state(
            "call_read",
            "read",
            "read emoji",
            ActivityStatus::Success,
            Vec::new(),
            "👨‍👩‍👧‍👦 ⌨️ e\u{0301}".repeat(8).as_str(),
        );

        for line in visual_lines(&state, CARD_LAYOUT_MIN_WIDTH) {
            let text = line_text(&line.line);
            assert_eq!(
                UnicodeWidthStr::width(text.as_str()),
                usize::from(CARD_LAYOUT_MIN_WIDTH),
                "{text}"
            );
            if text.starts_with('│') {
                assert!(text.ends_with('│'), "{text}");
            }
        }
    }

    #[test]
    fn bounded_lines_truncates_long_display_width_without_breaking_graphemes() {
        let input = format!("{}\nkept", "👨‍👩‍👧‍👦".repeat(140));
        let bounded = bounded_lines(&input, 2);
        let first = bounded.lines().next().unwrap();

        assert!(first.ends_with("… [truncated]"), "{first}");
        assert!(UnicodeWidthStr::width(first) <= PREVIEW_LINE_MAX_DISPLAY_WIDTH);
        assert!(first.is_char_boundary(first.trim_end_matches("… [truncated]").len()));
        assert!(bounded.contains("\nkept"), "{bounded}");
    }

    #[test]
    fn wide_visual_lines_draw_full_borders_and_wrap_body_rows() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu".into(),
        });

        let rendered = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH)
            .into_iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>();

        assert!(rendered.first().is_some_and(|line| line.starts_with('┌')));
        assert!(rendered.first().is_some_and(|line| line.ends_with('┐')));
        assert!(rendered.last().is_some_and(|line| line.starts_with('└')));
        assert!(rendered.last().is_some_and(|line| line.ends_with('┘')));
        for line in &rendered {
            assert_eq!(
                UnicodeWidthStr::width(line.as_str()),
                usize::from(CARD_LAYOUT_MIN_WIDTH),
                "{line}"
            );
        }
        let body_rows = rendered
            .iter()
            .filter(|line| line.starts_with('│'))
            .collect::<Vec<_>>();
        assert!(
            body_rows.len() > 1,
            "body should wrap into bordered rows: {rendered:?}"
        );
        for row in body_rows {
            assert!(row.ends_with('│'), "{row}");
        }
    }

    #[test]
    fn assistant_markdown_code_gutter_stays_visual_but_not_copy_text() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "```rust\nfn main() {}\n```".into(),
        });

        let rendered = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH)
            .into_iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains("│ fn main() {}"), "{rendered}");

        let copy_text = state.transcript_visual_text();
        assert!(copy_text.contains("fn main() {}"), "{copy_text}");
        assert!(!copy_text.contains("│ fn main() {}"), "{copy_text}");
    }

    #[test]
    fn compact_assistant_markdown_code_gutter_stays_visual_but_not_copy_text() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "```text\nalpha\n```".into(),
        });

        let compact_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH - 1);
        let rendered = compact_lines
            .iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains("  │ alpha"), "{rendered}");

        let copy_text = compact_lines
            .iter()
            .filter(|line| line.copyable)
            .map(|line| line.copy_text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(copy_text.contains("alpha"), "{copy_text}");
        assert!(!copy_text.contains("│ alpha"), "{copy_text}");
    }

    #[test]
    fn compact_code_gutter_visual_selection_copy_starts_at_visible_code_text() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "```text\nalpha\n```".into(),
        });

        let width = CARD_LAYOUT_MIN_WIDTH - 1;
        let rendered = visual_lines(&state, width)
            .iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains("  │ alpha"), "{rendered}");

        let alpha_row = visual_lines(&state, width)
            .iter()
            .position(|line| line_text(&line.line).contains("  │ alpha"))
            .expect("alpha row");
        let start =
            text_position_for_visual_cell(&state, alpha_row, 4, width).expect("alpha start");
        let end = text_position_for_visual_cell(&state, alpha_row, 9, width).expect("alpha end");
        state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
        state.update_selection(crate::tui::layout::TuiPane::Transcript, end);

        assert_eq!(
            state.finish_selection(crate::tui::layout::TuiPane::Transcript),
            Some("alpha".to_string())
        );
    }

    #[test]
    fn wide_code_gutter_visual_selection_copy_starts_at_visible_code_text() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "```text\nalpha\n```".into(),
        });

        let width = CARD_LAYOUT_MIN_WIDTH;
        let rendered = visual_lines(&state, width)
            .iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains("│   │ alpha"), "{rendered}");

        let alpha_row = visual_lines(&state, width)
            .iter()
            .position(|line| line_text(&line.line).contains("│   │ alpha"))
            .expect("alpha row");
        let start =
            text_position_for_visual_cell(&state, alpha_row, 6, width).expect("alpha start");
        let end = text_position_for_visual_cell(&state, alpha_row, 11, width).expect("alpha end");
        state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
        state.update_selection(crate::tui::layout::TuiPane::Transcript, end);

        assert_eq!(
            state.finish_selection(crate::tui::layout::TuiPane::Transcript),
            Some("alpha".to_string())
        );
    }

    #[test]
    fn wide_assistant_literal_pipe_copy_selection_preserves_authored_text() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "│ literal".into(),
        });

        let width = CARD_LAYOUT_MIN_WIDTH;
        let rendered = visual_lines(&state, width)
            .iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(rendered.contains("│   │ literal"), "{rendered}");

        let start = text_position_for_visual_cell(&state, 1, 4, width).expect("pipe start");
        let end = text_position_for_visual_cell(&state, 1, 13, width).expect("literal end");
        state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
        state.update_selection(crate::tui::layout::TuiPane::Transcript, end);

        assert_eq!(
            state.finish_selection(crate::tui::layout::TuiPane::Transcript),
            Some("│ literal".to_string())
        );
    }

    #[test]
    fn wide_visual_text_copy_excludes_full_card_border_glyphs() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "copy text without decoration".into(),
        });

        let copy_text = visual_text(&state);

        assert!(copy_text.contains("👤You"));
        assert!(copy_text.contains("copy text without decoration"));
        for border in ['┌', '┐', '└', '┘', '│', '─'] {
            assert!(
                !copy_text.contains(border),
                "copy text leaked {border}: {copy_text}"
            );
        }
    }

    #[test]
    fn compact_visual_lines_at_narrow_widths_have_no_card_border_and_copy_has_no_artifacts() {
        for width in [20, 32, CARD_LAYOUT_MIN_WIDTH - 1] {
            let mut state = MissionControlState::default();
            state.apply_output_event(&OutputEvent::UserPrompt {
                text: "hello compact copy".into(),
            });
            state.apply_output_event(&OutputEvent::AssistantComplete {
                text: "plain assistant answer".into(),
            });

            let rendered = visual_lines(&state, width)
                .iter()
                .map(|line| line_text(&line.line))
                .collect::<Vec<_>>()
                .join("\n");
            assert!(!rendered.contains('┌'), "width {width}");
            assert!(!rendered.contains('│'), "width {width}");
            assert!(!rendered.contains('─'), "width {width}");

            let copy_text = state.transcript_visual_text();
            let copy_len = copy_text.len();
            state.start_selection(
                crate::tui::layout::TuiPane::Transcript,
                crate::tui::input::selection::TextPosition::new(0, 0, 0),
            );
            state.update_selection(
                crate::tui::layout::TuiPane::Transcript,
                crate::tui::input::selection::TextPosition::new(copy_len, 0, copy_len),
            );
            let copied = state
                .finish_selection(crate::tui::layout::TuiPane::Transcript)
                .expect("copied text");
            assert!(copied.contains("hello compact copy"));
            assert!(copied.contains("plain assistant answer"));
            assert!(!copied.contains('┌'));
            assert!(!copied.contains('│'));
            assert!(!copied.contains('─'));
            assert!(!copied.contains(STREAMING_ASSISTANT_PREVIEW_MARKER));
        }
    }

    #[test]
    fn wide_and_compact_visual_lines_branch_at_card_layout_threshold() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "hello".into(),
        });
        state.transcript.push("tool: ⟳ bash • running".to_string());
        let compact = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH - 1);
        let threshold = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
        let wide = visual_lines(&state, 80);

        assert!(compact.iter().any(|line| line.copy_text == "👤You"));
        assert!(threshold.iter().any(|line| line.copy_text == "👤You"));
        assert!(
            threshold
                .iter()
                .map(|line| line_text(&line.line))
                .any(|text| text.starts_with('┌'))
        );
        assert!(
            wide.iter()
                .map(|line| line_text(&line.line))
                .any(|text| text.starts_with('┌'))
        );
        assert!(
            compact
                .iter()
                .map(|line| line_text(&line.line))
                .all(|text| !text.starts_with('┌') && !text.starts_with('│'))
        );
        assert_ne!(
            compact
                .iter()
                .map(|line| line_text(&line.line))
                .collect::<Vec<_>>(),
            threshold
                .iter()
                .map(|line| line_text(&line.line))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            compact
                .iter()
                .filter(|line| !line.copy_text.is_empty())
                .map(|line| line.copy_text.as_str())
                .collect::<Vec<_>>(),
            wide.iter()
                .filter(|line| !line.copy_text.is_empty())
                .map(|line| line.copy_text.as_str())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn wide_visual_text_position_maps_decorated_body_to_copy_text() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "hello".into(),
        });

        let start =
            text_position_for_visual_cell(&state, 1, 4, CARD_LAYOUT_MIN_WIDTH).expect("body start");
        let end =
            text_position_for_visual_cell(&state, 1, 9, CARD_LAYOUT_MIN_WIDTH).expect("body end");

        assert_eq!(
            state.transcript_visual_text().get(start.byte..end.byte),
            Some("hello")
        );
        state.start_selection(crate::tui::layout::TuiPane::Transcript, start);
        state.update_selection(crate::tui::layout::TuiPane::Transcript, end);
        assert_eq!(
            state.finish_selection(crate::tui::layout::TuiPane::Transcript),
            Some("hello".to_string())
        );
    }

    #[test]
    fn activity_preview_updates_invalidate_transcript_card_projection() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("call_read");
        state
            .transcript
            .push("tool: ⟳ read src/lib.rs • running".to_string());
        state.transcript_activity_links.insert(
            0,
            TranscriptActivityLink {
                activity_id: id.clone(),
                tool_name: "read".to_string(),
            },
        );
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("read src/lib.rs"),
        });
        let before = state.transcript_visual_text();
        assert!(!before.contains("fresh preview"));

        state.apply_activity_event(ActivityEvent::Delta {
            id,
            preview: "fresh preview".to_string(),
        });

        assert!(state.transcript_visual_text().contains("fresh preview"));
    }

    #[test]
    fn streaming_large_assistant_projection_is_bounded() {
        let large = format!(
            "old-start\n{}\nrecent-end",
            "middle line\n".repeat(STREAMING_ASSISTANT_MARKDOWN_PREVIEW_LINES + 20)
        );
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta { text: large });
        let cards = project_cards(&state);
        let text = plain_projection(&cards[0].assistant_lines);
        assert!(text.contains(STREAMING_ASSISTANT_PREVIEW_MARKER));
        assert!(text.contains("recent-end"));
        assert!(!text.contains("old-start"));
    }

    #[test]
    fn tool_preview_card_body_is_line_bounded_without_visible_truncation_marker() {
        let marker = "[… activity preview truncated …]";
        let body = bounded_lines("one\ntwo\nthree\nfour\nfive", 4);

        assert_eq!(body, "one\ntwo\nthree\nfour");
        assert_eq!(body.lines().count(), 4);
        assert!(!body.contains(marker));
    }

    #[test]
    fn unknown_legacy_prefix_is_diagnostic_not_empty() {
        let state = MissionControlState {
            transcript: vec!["mystery: value".to_string()],
            ..Default::default()
        };
        assert_eq!(roles(&state), vec![TranscriptCardRole::Diagnostic]);
    }
}
