mod cache;
mod control_sequences;
mod entry;
mod wrap;
pub(crate) use cache::CachedTranscriptCard;
pub(crate) use cache::CachedTranscriptHistoryIndex;
pub(crate) use cache::CachedTranscriptScrollbarRows;
pub(crate) use cache::CachedTranscriptVisualBlock;
pub(crate) use cache::CachedTranscriptVisualLines;
pub(crate) use cache::MAX_STREAMING_CACHE_BYTES;
pub(crate) use cache::TranscriptScrollAnchor;

pub(crate) use cache::TranscriptRenderCache;
pub(crate) use entry::TranscriptEntryKind;
pub(crate) use entry::TranscriptSubagentSummary;
pub(crate) use entry::TranscriptToolData;
pub(crate) use entry::TranscriptToolIdentity;

pub(crate) use control_sequences::StreamingControlSanitizer;
pub(crate) use entry::TranscriptEntry;
pub(crate) use entry::subagent_summary;

pub(crate) use control_sequences::sanitize_preview;

pub(crate) use wrap::ratatui_wrapped_line_rows;
pub(crate) use wrap::ratatui_wrapped_visual_rows;

#[cfg(test)]
pub(crate) use wrap::text_position_for_visual_cell;
pub(crate) use wrap::text_position_for_visual_cell_with_leading_columns;
#[cfg(test)]
use wrap::visual_row_ranges;

pub(crate) use wrap::usize_to_u16_saturating;
#[cfg(test)]
mod test_helpers;
use crate::{
    output::redact_sensitive_text,
    tui::{PADDED_INLINE_SEPARATOR, split_once_inline_separator},
};
use ratatui::{
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    ops::Index,
    sync::Arc,
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const MAX_TRANSCRIPT_LINES: usize = 500;

/// Stable identity within a transcript, distinct from a visible row offset.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) struct TranscriptRowId(usize);

impl TranscriptRowId {
    pub(crate) fn index(self) -> usize {
        self.0
    }
}

impl std::borrow::Borrow<usize> for TranscriptRowId {
    fn borrow(&self) -> &usize {
        &self.0
    }
}

/// Owns bounded rows and their metadata. Moving this store restores a transcript
/// without separating its rows from their identities, timestamps, or links.
#[derive(Debug, Clone, Default)]
pub(crate) struct TranscriptEntries {
    entries: VecDeque<TranscriptEntry>,
    index_base: TranscriptRowId,
    timestamps: HashMap<TranscriptRowId, chrono::DateTime<chrono::Local>>,
    activity_links: HashMap<TranscriptRowId, crate::tui::transcript_cards::TranscriptActivityLink>,
    revisions: std::cell::RefCell<HashMap<TranscriptRowId, u64>>,
    revision: std::cell::Cell<u64>,
}

impl TranscriptEntries {
    pub(crate) fn index_base(&self) -> usize {
        self.index_base.0
    }

    pub(crate) fn absolute_index(&self, local_index: usize) -> Option<usize> {
        (local_index < self.len()).then(|| self.index_base.0 + local_index)
    }

    pub(crate) fn local_index(&self, absolute_index: usize) -> Option<usize> {
        absolute_index
            .checked_sub(self.index_base.0)
            .filter(|index| *index < self.len())
    }

    pub(crate) fn timestamp(&self, local_index: usize) -> Option<chrono::DateTime<chrono::Local>> {
        self.absolute_index(local_index)
            .and_then(|id| self.timestamps.get(&id))
            .copied()
    }

    pub(crate) fn set_timestamp(
        &mut self,
        absolute_index: usize,
        timestamp: chrono::DateTime<chrono::Local>,
    ) {
        if self.local_index(absolute_index).is_some() {
            self.timestamps
                .insert(TranscriptRowId(absolute_index), timestamp);
            self.mark_changed(absolute_index);
        }
    }

    pub(crate) fn activity_links(
        &self,
    ) -> &HashMap<TranscriptRowId, crate::tui::transcript_cards::TranscriptActivityLink> {
        &self.activity_links
    }

    pub(crate) fn link_activity(
        &mut self,
        absolute_index: usize,
        link: crate::tui::transcript_cards::TranscriptActivityLink,
    ) {
        if self.local_index(absolute_index).is_some() {
            self.activity_links
                .insert(TranscriptRowId(absolute_index), link);
            self.mark_changed(absolute_index);
        }
    }

    pub(crate) fn mark_changed(&self, absolute_index: usize) {
        if self.local_index(absolute_index).is_some() {
            let revision = self.revision.get().wrapping_add(1);
            self.revision.set(revision);
            self.revisions
                .borrow_mut()
                .insert(TranscriptRowId(absolute_index), revision);
        }
    }

    pub(crate) fn entry_revision(&self, local_index: usize) -> u64 {
        self.absolute_index(local_index)
            .and_then(|id| self.revisions.borrow().get(&TranscriptRowId(id)).copied())
            .unwrap_or(0)
    }

    fn retain_metadata(&mut self) {
        let start = self.index_base.0;
        let end = start.saturating_add(self.len());
        self.timestamps.retain(|id, _| (start..end).contains(&id.0));
        self.activity_links
            .retain(|id, _| (start..end).contains(&id.0));
        self.revisions
            .get_mut()
            .retain(|id, _| (start..end).contains(&id.0));
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn push_back<T>(&mut self, entry: T)
    where
        T: Into<TranscriptEntry>,
    {
        self.push_back_bounded(entry);
    }

    pub(crate) fn push_back_bounded<T>(&mut self, entry: T) -> usize
    where
        T: Into<TranscriptEntry>,
    {
        self.entries.push_back(entry.into());
        self.truncate()
    }

    pub(crate) fn extend<T, I>(&mut self, entries: I)
    where
        T: Into<TranscriptEntry>,
        I: IntoIterator<Item = T>,
    {
        for entry in entries {
            self.push_back(entry);
        }
    }

    pub(crate) fn get(&self, index: usize) -> Option<&TranscriptEntry> {
        self.entries.get(index)
    }

    pub(crate) fn get_mut(&mut self, index: usize) -> Option<&mut TranscriptEntry> {
        if let Some(id) = self.absolute_index(index) {
            self.mark_changed(id);
        }
        self.entries.get_mut(index)
    }

    pub(crate) fn back_entry(&self) -> Option<&TranscriptEntry> {
        self.entries.back()
    }

    pub(crate) fn back(&self) -> Option<&String> {
        self.entries.back().map(TranscriptEntry::rendered_string)
    }

    pub(crate) fn pop_back(&mut self) -> Option<TranscriptEntry> {
        let entry = self.entries.pop_back();
        self.retain_metadata();
        entry
    }

    pub(crate) fn iter_entries(
        &self,
    ) -> impl DoubleEndedIterator<Item = &TranscriptEntry> + ExactSizeIterator + '_ {
        self.entries.iter()
    }

    pub(crate) fn iter(&self) -> impl DoubleEndedIterator<Item = &String> + ExactSizeIterator + '_ {
        self.entries.iter().map(TranscriptEntry::rendered_string)
    }

    pub(crate) fn replace<T>(&mut self, index: usize, entry: T) -> Option<TranscriptEntry>
    where
        T: Into<TranscriptEntry>,
    {
        self.get_mut(index)
            .map(|current| std::mem::replace(current, entry.into()))
    }

    fn truncate(&mut self) -> usize {
        let drained = self.entries.len().saturating_sub(MAX_TRANSCRIPT_LINES);
        for _ in 0..drained {
            self.entries.pop_front();
        }
        self.index_base.0 = self.index_base.0.saturating_add(drained);
        if drained > 0 {
            self.retain_metadata();
        }
        drained
    }
}

impl TranscriptEntry {
    fn rendered_string(&self) -> &String {
        &self.rendered
    }
}

impl<'a> IntoIterator for &'a TranscriptEntries {
    type Item = &'a String;
    type IntoIter = std::iter::Map<
        std::collections::vec_deque::Iter<'a, TranscriptEntry>,
        fn(&TranscriptEntry) -> &String,
    >;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter().map(TranscriptEntry::rendered_string)
    }
}

impl<T> From<Vec<T>> for TranscriptEntries
where
    T: Into<TranscriptEntry>,
{
    fn from(entries: Vec<T>) -> Self {
        let mut transcript = Self::default();
        transcript.extend(entries);
        transcript
    }
}

impl<T> From<VecDeque<T>> for TranscriptEntries
where
    T: Into<TranscriptEntry>,
{
    fn from(entries: VecDeque<T>) -> Self {
        let mut transcript = Self::default();
        transcript.extend(entries);
        transcript
    }
}

impl PartialEq for TranscriptEntries {
    fn eq(&self, other: &Self) -> bool {
        self.iter_entries().eq(other.iter_entries())
    }
}

impl Eq for TranscriptEntries {}

impl<T> PartialEq<Vec<T>> for TranscriptEntries
where
    T: AsRef<str>,
{
    fn eq(&self, other: &Vec<T>) -> bool {
        self.len() == other.len()
            && self
                .iter()
                .zip(other)
                .all(|(left, right)| left == right.as_ref())
    }
}

impl Index<usize> for TranscriptEntries {
    type Output = String;

    fn index(&self, index: usize) -> &Self::Output {
        self.entries[index].rendered_string()
    }
}

pub(crate) fn push_transcript(transcript: &mut TranscriptEntries, entry: TranscriptEntry) -> usize {
    transcript.push_back_bounded(entry)
}

pub(crate) fn push_error_transcript(transcript: &mut TranscriptEntries, message: &str) -> usize {
    let message = compact_error_message(&sanitize_preview(message));
    if message.is_empty() {
        return 0;
    }

    let entry = TranscriptEntry::error(&message);
    if transcript
        .back_entry()
        .is_some_and(|last| last.rendered() == entry.rendered())
    {
        return 0;
    }

    transcript.push_back_bounded(entry)
}

fn compact_error_message(message: &str) -> String {
    message
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(3)
        .collect::<Vec<_>>()
        .join(PADDED_INLINE_SEPARATOR)
}

pub(crate) fn reconcile_assistant_text(
    transcript: &mut TranscriptEntries,
    text: &str,
    active_index: Option<usize>,
) -> (usize, Option<usize>) {
    let text = sanitize_preview(text);
    if text.trim().is_empty() {
        return (0, active_index);
    }
    let final_entry = TranscriptEntry::assistant(&text);
    if let Some(index) = active_index
        && let Some(entry) = transcript.get_mut(index)
        && entry.kind().is_assistant()
    {
        reconcile_entry_body(entry, &text, final_entry);
        return (0, Some(index));
    }
    if let Some(index) = latest_current_segment_assistant_entry(transcript)
        && let Some(entry) = transcript.get_mut(index)
        && entry.kind().is_assistant()
        && body_matches(entry.body(), &text)
    {
        reconcile_entry_body(entry, &text, final_entry);
        return (0, Some(index));
    }
    let original_index = transcript.len();
    let drained = transcript.push_back_bounded(final_entry);
    let index = original_index
        .checked_sub(drained)
        .filter(|index| *index < transcript.len());
    (drained, index)
}

pub(crate) fn body_matches(streamed: &str, text: &str) -> bool {
    text.starts_with(streamed) || streamed.ends_with(text) || streamed == text
}

fn reconcile_entry_body(entry: &mut TranscriptEntry, text: &str, final_entry: TranscriptEntry) {
    if text.starts_with(entry.body()) || !entry.body().ends_with(text) {
        *entry = final_entry;
    }
}

pub(crate) fn latest_current_segment_assistant_entry(
    transcript: &TranscriptEntries,
) -> Option<usize> {
    for (index, entry) in transcript.iter_entries().enumerate().rev() {
        if !entry.kind().is_assistant() && !entry.kind().is_thinking() {
            break;
        }
        if entry.kind().is_assistant() {
            return Some(index);
        }
    }
    None
}

pub(crate) fn latest_current_segment_thinking_entry(
    transcript: &TranscriptEntries,
) -> Option<usize> {
    for (index, entry) in transcript.iter_entries().enumerate().rev() {
        if !entry.kind().is_assistant() && !entry.kind().is_thinking() {
            break;
        }
        if entry.kind().is_thinking() {
            return Some(index);
        }
    }
    None
}

// Test adapters need access to private runtime state and constructors.
#[cfg(test)]
impl TranscriptEntries {
    pub(crate) fn timestamps(&self) -> &HashMap<TranscriptRowId, chrono::DateTime<chrono::Local>> {
        &self.timestamps
    }

    pub(crate) fn set_index_base_for_test(&mut self, base: usize) {
        self.index_base = TranscriptRowId(base);
        self.retain_metadata();
    }

    pub(crate) fn front(&self) -> Option<&String> {
        self.entries.front().map(TranscriptEntry::rendered_string)
    }
}

#[cfg(test)]
mod visual_row_tests {
    use super::*;

    #[test]
    fn visual_row_ranges_filters_tabs_like_ratatui() {
        for text in ["a\tb", "\tab", "a\t b", "a\tb\tc", "a\u{0007}\tb"] {
            for width in 1..=6 {
                assert_eq!(
                    visual_row_ranges(text, width).len(),
                    ratatui_wrapped_visual_rows(text, width),
                    "text={text:?} width={width}"
                );
            }
        }
    }

    #[test]
    fn text_position_for_visual_cell_filters_tabs_like_ratatui() {
        let text = "a\tb";
        assert_eq!(
            visual_row_ranges(text, 2).len(),
            ratatui_wrapped_visual_rows(text, 2)
        );
        assert_eq!(
            text_position_for_visual_cell(text, 0, 0, 2).unwrap().byte,
            0
        );
        assert_eq!(
            text_position_for_visual_cell(text, 0, 1, 2).unwrap().byte,
            1
        );
        assert_eq!(
            text_position_for_visual_cell(text, 0, 2, 2).unwrap().byte,
            text.len()
        );
    }

    #[test]
    fn text_position_with_leading_columns_matches_padded_text() {
        for text in ["alpha beta", "alpha\nbeta", "a界界e\u{0301}z", "a\tb", ""] {
            for leading_columns in 1..=5 {
                let padded = format!("{}{}", " ".repeat(leading_columns), text);
                for width in 1..=8 {
                    for row in 0..=8 {
                        for column in 0..=8 {
                            let padded = text_position_for_visual_cell(&padded, row, column, width)
                                .map(|position| position.byte.saturating_sub(leading_columns));
                            let virtual_position =
                                text_position_for_visual_cell_with_leading_columns(
                                    text,
                                    leading_columns,
                                    row,
                                    column,
                                    width,
                                )
                                .map(|position| position.byte);
                            assert_eq!(
                                virtual_position, padded,
                                "text={text:?} leading={leading_columns} width={width} row={row} column={column}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn text_position_for_visual_cell_keeps_grapheme_boundaries() {
        let text = "a界界e\u{0301}z";
        for column in 0..=10 {
            let position = text_position_for_visual_cell(text, 0, column, 40).unwrap();
            assert!(
                text.is_char_boundary(position.byte),
                "byte {} must be utf8 boundary",
                position.byte
            );
            assert!(
                position.byte == 0
                    || text.grapheme_indices(true).any(|(index, grapheme)| {
                        index == position.byte || index + grapheme.len() == position.byte
                    })
                    || position.byte == text.len(),
                "byte {} must be grapheme boundary in {text:?}",
                position.byte
            );
        }
        assert_eq!(
            visual_row_ranges(text, 4).len(),
            ratatui_wrapped_visual_rows(text, 4)
        );
    }

    #[test]
    fn oversized_graphemes_remain_addressable_at_width_one() {
        for text in ["界", "e\u{0301}"] {
            let rows = visual_row_ranges(text, 1);
            assert_eq!(rows.len(), 1, "text={text:?}");
            assert_eq!(rows[0].start, 0);
            assert_eq!(rows[0].end, text.len());
            assert_eq!(rows[0].columns, UnicodeWidthStr::width(text));
            let position = text_position_for_visual_cell(text, 0, 0, 1).unwrap();
            assert_eq!(position.byte, 0);
            let end = text_position_for_visual_cell(text, 0, rows[0].columns, 1).unwrap();
            assert_eq!(end.byte, text.len());
        }
    }
}

#[cfg(test)]
mod sanitizer_tests {
    use super::sanitize_preview;

    #[test]
    fn sanitizer_strips_osc52_osc8_and_window_title() {
        let input = concat!(
            "safe\tspace\n",
            "\u{1b}]52;c;c2VjcmV0\u{7}",
            "\u{1b}]8;;https://example.test\u{1b}\\link\u{1b}]8;;\u{1b}\\",
            "\u{1b}]0;secret title\u{7}",
            "done"
        );

        let sanitized = sanitize_preview(input);

        assert_eq!(sanitized, "safe\tspace\nlinkdone");
    }

    #[test]
    fn sanitizer_strips_dcs_pm_apc_sos_and_single_char_escape() {
        let input = concat!(
            "a",
            "\u{1b}Pignored\u{1b}\\",
            "b",
            "\u{1b}^ignored\u{7}",
            "c",
            "\u{1b}_ignored\u{7}",
            "d",
            "\u{1b}Xignored\u{7}",
            "e",
            "\u{1b}7",
            "f"
        );

        assert_eq!(sanitize_preview(input), "abcdef");
    }
}

#[cfg(test)]
mod typed_entry_tests {
    use super::*;

    #[test]
    fn row_metadata_follows_replacement_front_pruning_and_tail_removal() {
        let mut store = TranscriptEntries::default();
        store.push_back(TranscriptEntry::assistant("draft"));
        let timestamp = chrono::Local::now();
        store.set_timestamp(0, timestamp);
        store.link_activity(
            0,
            crate::tui::transcript_cards::TranscriptActivityLink {
                activity_id: crate::output::ActivityId::new("first"),
                tool_name: "read".to_string(),
            },
        );
        let revision = store.entry_revision(0);
        store.replace(0, TranscriptEntry::assistant("final"));
        assert_eq!(store.timestamp(0), Some(timestamp));
        assert_eq!(store.activity_links().len(), 1);
        assert!(store.entry_revision(0) > revision);

        for _ in 0..MAX_TRANSCRIPT_LINES {
            store.push_back(TranscriptEntry::assistant("next"));
        }
        assert_eq!(store.len(), MAX_TRANSCRIPT_LINES);
        assert_eq!(store.index_base(), 1);
        assert!(store.timestamps.is_empty());
        assert!(store.activity_links.is_empty());
        assert!(store.revisions.borrow().is_empty());

        let last = store.absolute_index(store.len() - 1).unwrap();
        store.set_timestamp(last, timestamp);
        store.link_activity(
            last,
            crate::tui::transcript_cards::TranscriptActivityLink {
                activity_id: crate::output::ActivityId::new("tail"),
                tool_name: "read".to_string(),
            },
        );
        store.pop_back();
        assert!(store.timestamps.is_empty());
        assert!(store.activity_links.is_empty());
        assert!(store.revisions.borrow().is_empty());
    }

    #[test]
    fn legacy_conversion_preserves_automatic_prompt_provenance() {
        let automatic = TranscriptEntry::from_legacy("you [automatic]: continue".to_string());
        assert_eq!(
            automatic.kind(),
            &TranscriptEntryKind::UserPrompt { automatic: true }
        );
        assert_eq!(automatic.body(), "continue");

        let ordinary = TranscriptEntry::from_legacy("you: continue".to_string());
        assert_eq!(
            ordinary.kind(),
            &TranscriptEntryKind::UserPrompt { automatic: false }
        );
    }

    #[test]
    fn transcript_equality_includes_entry_kind() {
        let rendered = "same rendered text".to_string();
        let user = TranscriptEntry::from_parts(
            TranscriptEntryKind::UserPrompt { automatic: false },
            rendered.clone(),
            rendered.clone(),
        );
        let diagnostic = TranscriptEntry::from_parts(
            TranscriptEntryKind::LegacyDiagnostic,
            rendered.clone(),
            rendered,
        );

        assert_ne!(
            TranscriptEntries::from(vec![user]),
            TranscriptEntries::from(vec![diagnostic])
        );
    }

    #[test]
    fn semantic_constructors_keep_bodies_without_prefix_reparsing() {
        let tool = TranscriptEntry::tool(
            "tool: nested body".to_string(),
            TranscriptToolData {
                identity: TranscriptToolIdentity::Named {
                    name: "read".to_string(),
                    status: Some(crate::output::ActivityStatus::Success),
                },
                children: Vec::new(),
            },
        );
        assert_eq!(tool.rendered(), "tool: tool: nested body");
        assert_eq!(tool.body(), "tool: nested body");
        assert_eq!(tool.kind(), &TranscriptEntryKind::Tool);
        let data = tool.tool_data().unwrap();
        assert_eq!(data.identity.name(), "read");
        assert_eq!(
            data.identity.status(),
            Some(crate::output::ActivityStatus::Success)
        );

        let diagnostic = TranscriptEntry::diagnostic("info: nested level", "diagnostic body");
        assert_eq!(diagnostic.rendered(), "info: nested level: diagnostic body");
        assert_eq!(diagnostic.body(), "diagnostic body");
        assert_eq!(diagnostic.kind(), &TranscriptEntryKind::LegacyDiagnostic);
    }

    #[test]
    fn streaming_entry_mutation_keeps_assistant_kind() {
        let mut entry = TranscriptEntry::assistant("draft");
        entry.append_assistant_text(" update");

        assert_eq!(entry.rendered(), "assistant: draft update");
        assert_eq!(entry.body(), "draft update");
        assert_eq!(entry.kind(), &TranscriptEntryKind::Assistant);
    }
}
