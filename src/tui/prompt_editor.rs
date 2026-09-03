use ratatui::{
    Frame,
    layout::{Position, Rect},
    style::Style,
};
use std::{cell::RefCell, collections::VecDeque, sync::Arc};
use tui_textarea::{AtomicRange, CursorMove, CursorRenderMode, TextArea, WrapMode};

/// Maximum normalized UTF-8 bytes in the complete prompt.
pub(crate) const MAX_PROMPT_BYTES: usize = 1_048_576;
pub(crate) const MAX_VISIBLE_ROWS: u16 = 5;
const COMPACT_PASTE_MIN_LINES: usize = 5;
const COMPACT_PASTE_MIN_SINGLE_LINE_CHARS: usize = 1_001;
const PROMPT_HISTORY_LIMIT: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PromptEditOutcome {
    Changed,
    Unchanged,
    Failed,
    RejectedTooLarge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PromptMovementOutcome {
    Moved,
    Unchanged,
    Failed,
}

pub(crate) const PROMPT_MOVEMENT_FAILED_STATUS: &str =
    "Prompt editor could not reach that text position";

fn movement_outcome(result: Result<usize, ()>) -> PromptMovementOutcome {
    match result {
        Ok(0) => PromptMovementOutcome::Unchanged,
        Ok(_) => PromptMovementOutcome::Moved,
        Err(()) => PromptMovementOutcome::Failed,
    }
}

/// Compatibility name for existing prompt-edit callers.
pub(crate) type PromptEditResult = PromptEditOutcome;

pub(crate) const PROMPT_TOO_LARGE_STATUS: &str = "Prompt is limited to 1 MiB; edit rejected";

#[derive(Clone, Debug)]
struct PasteBlock {
    start: usize,
    end: usize,
    payload: Arc<str>,
}

#[derive(Clone, Debug)]
struct PromptSnapshot {
    textarea: TextArea<'static>,
    display: String,
    blocks: Vec<PasteBlock>,
    next_paste_id: u64,
}

/// Prompt adapter with a compact display projection and a full submission projection.
#[derive(Debug)]
pub(crate) struct PromptEditor {
    textarea: RefCell<TextArea<'static>>,
    paste_blocks: Vec<PasteBlock>,
    next_paste_id: u64,
    undo: VecDeque<PromptSnapshot>,
    redo: VecDeque<PromptSnapshot>,
    cursor_visible: bool,
    pending_submission: Option<PendingSubmission>,
    content_revision: u64,
}

#[derive(Debug)]
struct PendingSubmission {
    snapshot: PromptSnapshot,
}

impl Default for PromptEditor {
    fn default() -> Self {
        Self::new("", 0)
    }
}

impl PromptEditor {
    pub(crate) fn new(text: &str, cursor: usize) -> Self {
        let mut editor = Self::empty();
        if let Ok(normalized) = normalize_prompt_text_bounded(text) {
            let cursor = normalized_cursor_offset(text, cursor, &normalized);
            editor.set_canonical_text(&normalized, cursor);
        }
        editor
    }

    /// Construct an editor from text that has already passed canonical prompt
    /// normalization and the total-size check.
    pub(crate) fn from_canonical(text: &str, cursor: usize) -> Self {
        debug_assert!(text.len() <= MAX_PROMPT_BYTES);
        let mut editor = Self::empty();
        editor.set_canonical_text(text, cursor);
        editor
    }

    fn empty() -> Self {
        Self {
            textarea: RefCell::new(configured_textarea()),
            paste_blocks: Vec::new(),
            next_paste_id: 1,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            cursor_visible: true,
            pending_submission: None,
            content_revision: 0,
        }
    }

    fn set_canonical_text(&mut self, text: &str, cursor: usize) {
        let cursor = clamp_char_boundary(text, cursor).min(text.len());
        self.textarea
            .borrow_mut()
            .set_lines(split_lines(text), cursor_for_byte_offset(text, cursor));
    }

    #[cfg(test)]
    pub(crate) fn new_with_visibility(text: &str, cursor: usize, visible: bool) -> Self {
        let mut editor = Self::new(text, cursor);
        editor.set_cursor_visible(visible);
        editor
    }

    /// Full prompt content with compact paste labels expanded.
    pub(crate) fn text(&self) -> String {
        self.expand_range(0, self.display_text().len())
    }

    pub(crate) fn display_text(&self) -> String {
        self.textarea.borrow().lines().join("\n")
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.textarea.borrow().is_empty()
    }

    pub(crate) fn cursor(&self) -> usize {
        let textarea = self.textarea.borrow();
        byte_offset_for_cursor(textarea.lines(), textarea.cursor())
    }

    pub(crate) fn set_cursor_visible(&mut self, visible: bool) {
        self.cursor_visible = visible;
    }

    #[cfg(test)]
    pub(crate) fn cursor_visible(&self) -> bool {
        self.cursor_visible
    }

    pub(crate) fn toggle_cursor(&mut self) {
        if self.is_empty() {
            self.cursor_visible = !self.cursor_visible;
        } else {
            self.cursor_visible = true;
        }
    }

    pub(crate) fn content_revision(&self) -> u64 {
        self.content_revision
    }

    pub(crate) fn starts_with_bang(&self) -> bool {
        self.local_command_prefix() == Some('!')
    }

    pub(crate) fn allows_local_command(&self) -> bool {
        self.local_command_prefix().is_some()
    }

    fn content_equals(&self, text: &str) -> bool {
        self.paste_blocks.is_empty()
            && self
                .textarea
                .borrow()
                .lines()
                .iter()
                .map(String::as_str)
                .eq(text.split('\n'))
    }

    fn bump_content_revision(&mut self) {
        self.content_revision = self.content_revision.wrapping_add(1);
    }

    pub(crate) fn set_text(&mut self, text: &str, cursor: usize) -> PromptEditResult {
        let normalized = match normalize_prompt_text_bounded(text) {
            Ok(normalized) => normalized,
            Err(result) => return result,
        };
        let cursor = normalized_cursor_offset(text, cursor, &normalized);
        let content_changed = !self.content_equals(&normalized);
        let current_cursor = self.cursor();
        if !content_changed && current_cursor == cursor {
            return PromptEditResult::Unchanged;
        }
        if content_changed {
            self.record_undo_snapshot();
        }
        self.paste_blocks.clear();
        self.textarea.borrow_mut().set_lines(
            split_lines(&normalized),
            cursor_for_byte_offset(&normalized, cursor),
        );
        if content_changed {
            self.bump_content_revision();
        }
        self.pending_submission = None;
        self.cursor_visible = true;
        PromptEditResult::Changed
    }

    pub(crate) fn clear(&mut self) -> PromptEditResult {
        let content_changed = !self.is_empty();
        if !content_changed && !self.selection_active() {
            return PromptEditResult::Unchanged;
        }
        if content_changed {
            self.record_undo_snapshot();
        }
        self.paste_blocks.clear();
        self.textarea
            .borrow_mut()
            .set_lines(vec![String::new()], (0, 0));
        if content_changed {
            self.bump_content_revision();
        }
        self.pending_submission = None;
        self.cursor_visible = true;
        PromptEditResult::Changed
    }

    pub(crate) fn insert_char(
        &mut self,
        ch: char,
        _visible_rows: u16,
        _wrap_width: u16,
    ) -> PromptEditResult {
        let replacement = match normalize_prompt_text_bounded(&ch.to_string()) {
            Ok(replacement) => replacement,
            Err(result) => return result,
        };
        if replacement.is_empty() {
            return PromptEditResult::Unchanged;
        }
        self.replace_active_selection(&replacement)
    }

    pub(crate) fn insert_paste(
        &mut self,
        text: &str,
        _visible_rows: u16,
        _wrap_width: u16,
    ) -> PromptEditResult {
        let replacement = match normalize_prompt_text_bounded(text) {
            Ok(replacement) => replacement,
            Err(result) => return result,
        };
        if replacement.is_empty() {
            return PromptEditResult::Unchanged;
        }
        if should_compact_paste(&replacement) {
            self.insert_compact_paste(replacement)
        } else {
            self.replace_active_selection(&replacement)
        }
    }

    pub(crate) fn backspace(&mut self, _visible_rows: u16, _wrap_width: u16) -> PromptEditResult {
        self.edit(|textarea| textarea.delete_char())
    }

    pub(crate) fn delete_forward(
        &mut self,
        _visible_rows: u16,
        _wrap_width: u16,
    ) -> PromptEditResult {
        self.edit(|textarea| textarea.delete_next_char())
    }

    pub(crate) fn move_left(
        &mut self,
        _visible_rows: u16,
        _wrap_width: u16,
    ) -> PromptMovementOutcome {
        self.move_character_left()
    }

    pub(crate) fn move_right(
        &mut self,
        _visible_rows: u16,
        _wrap_width: u16,
    ) -> PromptMovementOutcome {
        self.move_cursor(CursorMove::Forward)
    }

    pub(crate) fn move_up(&mut self, _visible_rows: u16, _wrap_width: u16) {
        self.move_cursor(CursorMove::Up);
    }

    pub(crate) fn move_down(&mut self, _visible_rows: u16, _wrap_width: u16) {
        self.move_cursor(CursorMove::Down);
    }

    pub(crate) fn move_word_left(&mut self, _visible_rows: u16, _wrap_width: u16) {
        self.move_cursor(CursorMove::WordBack);
    }

    pub(crate) fn move_word_right(&mut self, _visible_rows: u16, _wrap_width: u16) {
        self.move_cursor(CursorMove::WordForward);
    }

    pub(crate) fn extend_selection_left(
        &mut self,
        _visible_rows: u16,
        _wrap_width: u16,
    ) -> PromptMovementOutcome {
        self.extend_character_left()
    }

    pub(crate) fn extend_selection_right(
        &mut self,
        _visible_rows: u16,
        _wrap_width: u16,
    ) -> PromptMovementOutcome {
        self.extend_cursor(CursorMove::Forward)
    }

    pub(crate) fn extend_selection_up(&mut self, _visible_rows: u16, _wrap_width: u16) {
        self.extend_cursor(CursorMove::Up);
    }

    pub(crate) fn extend_selection_down(&mut self, _visible_rows: u16, _wrap_width: u16) {
        self.extend_cursor(CursorMove::Down);
    }

    pub(crate) fn delete_word(&mut self) -> PromptEditResult {
        self.edit(|textarea| textarea.delete_word())
    }

    pub(crate) fn delete_next_word(&mut self) -> PromptEditResult {
        self.edit(|textarea| textarea.delete_next_word())
    }

    pub(crate) fn select_all(&mut self) {
        let mut textarea = self.textarea.borrow_mut();
        textarea.cancel_selection();
        textarea.move_cursor(CursorMove::Top);
        textarea.move_cursor(CursorMove::Head);
        textarea.start_selection();
        textarea.move_cursor(CursorMove::Bottom);
        textarea.move_cursor(CursorMove::End);
        drop(textarea);
        self.cursor_visible = true;
    }

    pub(crate) fn move_to_byte(
        &mut self,
        byte: usize,
        _visible_rows: u16,
        _wrap_width: u16,
    ) -> PromptMovementOutcome {
        let result = self.move_to_byte_inner(byte, false);
        self.cursor_visible = true;
        movement_outcome(result)
    }

    pub(crate) fn undo(&mut self, _visible_rows: u16, _wrap_width: u16) -> PromptEditResult {
        let Some(snapshot) = self.undo.pop_back() else {
            return PromptEditResult::Unchanged;
        };
        let current = self.snapshot();
        push_bounded(&mut self.redo, current);
        self.restore_snapshot(snapshot);
        self.bump_content_revision();
        PromptEditResult::Changed
    }

    pub(crate) fn redo(&mut self, _visible_rows: u16, _wrap_width: u16) -> PromptEditResult {
        let Some(snapshot) = self.redo.pop_back() else {
            return PromptEditResult::Unchanged;
        };
        let current = self.snapshot();
        push_bounded(&mut self.undo, current);
        self.restore_snapshot(snapshot);
        self.bump_content_revision();
        PromptEditResult::Changed
    }

    pub(crate) fn replace_byte_range(
        &mut self,
        start: usize,
        end: usize,
        replacement: &str,
        _visible_rows: u16,
        _wrap_width: u16,
    ) -> PromptEditResult {
        let replacement = match normalize_prompt_text_bounded(replacement) {
            Ok(replacement) => replacement,
            Err(result) => return result,
        };
        let display = self.display_text();
        let start = clamp_char_boundary(&display, start);
        let end = clamp_char_boundary(&display, end);
        if start > end || (start == end && replacement.is_empty()) {
            return PromptEditResult::Unchanged;
        }
        let selected_len = self.expanded_len_for_display_range(start, end);
        if !replacement_fits(self.text().len(), selected_len, replacement.len()) {
            return PromptEditResult::RejectedTooLarge;
        }
        let rollback = self.textarea.borrow().clone();
        if self.move_to_byte_inner(start, false).is_err() {
            *self.textarea.borrow_mut() = rollback;
            return PromptEditResult::Failed;
        }
        self.textarea.borrow_mut().start_selection();
        if self.move_to_byte_inner(end, true).is_err() {
            *self.textarea.borrow_mut() = rollback;
            return PromptEditResult::Failed;
        }
        self.replace_active_selection(&replacement)
    }
    /// Move the active prompt document out while retaining an atomic rollback snapshot.
    pub(crate) fn take_for_submit(&mut self) -> String {
        let prompt = self.text();
        let snapshot = self.snapshot();
        let content_changed = !self.is_empty();
        self.textarea
            .borrow_mut()
            .set_lines(vec![String::new()], (0, 0));
        self.paste_blocks.clear();
        self.pending_submission = Some(PendingSubmission { snapshot });
        if content_changed {
            self.bump_content_revision();
        }
        self.cursor_visible = true;
        prompt
    }

    pub(crate) fn restore_rejected_submit(&mut self, text: String) -> PromptEditResult {
        if let Some(submitted) = self.pending_submission.take() {
            let content_changed = self.display_text() != submitted.snapshot.display;
            self.restore_snapshot(submitted.snapshot);
            if content_changed {
                self.bump_content_revision();
            }
            PromptEditResult::Changed
        } else {
            self.set_text(&text, text.len())
        }
    }
    pub(crate) fn commit_submission(&mut self) {
        self.pending_submission = None;
        self.undo.clear();
        self.redo.clear();
    }

    pub(crate) fn selection_active(&self) -> bool {
        self.textarea.borrow().is_selecting()
    }

    pub(crate) fn selection_byte_range(&self) -> Option<(usize, usize)> {
        let ((start_row, start_col), (end_row, end_col)) =
            self.textarea.borrow().selection_range()?;
        let textarea = self.textarea.borrow();
        let start = byte_offset_for_cursor(textarea.lines(), (start_row, start_col));
        let end = byte_offset_for_cursor(textarea.lines(), (end_row, end_col));
        (start < end).then_some((start, end))
    }

    pub(crate) fn selection_text(&self) -> Option<String> {
        let (start, end) = self.selection_byte_range()?;
        Some(self.expand_range(start, end))
    }

    fn selection_byte_bounds(&self) -> Option<(usize, usize)> {
        let textarea = self.textarea.borrow();
        let ((start_row, start_col), (end_row, end_col)) = textarea.selection_range()?;
        Some((
            byte_offset_for_cursor(textarea.lines(), (start_row, start_col)),
            byte_offset_for_cursor(textarea.lines(), (end_row, end_col)),
        ))
    }

    pub(crate) fn start_selection_at(&mut self, byte: usize) -> PromptMovementOutcome {
        let result = self.move_to_byte_inner(byte, false);
        if result.is_err() {
            return PromptMovementOutcome::Failed;
        }
        self.textarea.borrow_mut().start_selection();
        movement_outcome(result)
    }

    pub(crate) fn update_selection_at(&mut self, byte: usize) -> PromptMovementOutcome {
        if !self.selection_active() {
            return PromptMovementOutcome::Unchanged;
        }
        movement_outcome(self.move_to_byte_inner(byte, true))
    }

    pub(crate) fn finish_selection(&mut self) -> Option<String> {
        let selected = self.selection_text().filter(|text| !text.is_empty());
        self.textarea.borrow_mut().cancel_selection();
        selected
    }

    pub(crate) fn cancel_selection(&mut self) -> bool {
        let active = self.selection_active();
        self.textarea.borrow_mut().cancel_selection();
        active
    }

    pub(crate) fn visible_rows(&self, wrap_width: u16) -> u16 {
        self.visual_rows(wrap_width)
            .min(usize::from(MAX_VISIBLE_ROWS))
            .max(1) as u16
    }

    pub(crate) fn visual_rows(&self, wrap_width: u16) -> usize {
        usize::from(
            self.textarea
                .borrow_mut()
                .measure(textarea_width_for_wrap(wrap_width))
                .content_rows,
        )
    }

    pub(crate) fn cursor_at_position(&self, position: Position) -> Option<usize> {
        let textarea = self.textarea.borrow();
        textarea
            .cursor_at_position(position)
            .map(|cursor| byte_offset_for_cursor(textarea.lines(), cursor))
    }

    #[cfg(test)]
    pub(crate) fn rendered_cursor_position(&self) -> Option<Position> {
        self.textarea.borrow().rendered_cursor_position()
    }

    pub(crate) fn render_with_focus(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        focused: bool,
        theme: crate::tui::theme::MissionControlTheme,
    ) {
        if area.is_empty() {
            return;
        }
        let cursor_position = {
            let mut textarea = self.textarea.borrow_mut();
            textarea.set_style(theme.pane());
            textarea.set_selection_style(theme.selection());
            textarea.set_cursor_line_style(Style::default());
            textarea.set_cursor_render_mode(CursorRenderMode::Hidden);
            frame.render_widget(&*textarea, area);
            textarea.rendered_cursor_position()
        };
        if focused
            && self.cursor_visible
            && let Some(position) = cursor_position
        {
            frame.set_cursor_position(position);
        }
    }

    fn replace_active_selection(&mut self, replacement: &str) -> PromptEditResult {
        let selected_len = self.selection_byte_range().map_or(0, |(start, end)| {
            self.expanded_len_for_display_range(start, end)
        });
        if replacement.is_empty() && selected_len == 0 {
            return PromptEditResult::Unchanged;
        }
        if !replacement_fits(self.text().len(), selected_len, replacement.len()) {
            return PromptEditResult::RejectedTooLarge;
        }
        self.edit(|textarea| textarea.insert_str(replacement))
    }

    fn edit<F>(&mut self, operation: F) -> PromptEditResult
    where
        F: FnOnce(&mut TextArea<'static>) -> bool,
    {
        self.apply_atomic_ranges();
        let before = self.snapshot();
        let old_display = before.display.clone();
        let modified = operation(&mut self.textarea.borrow_mut());
        if modified {
            let new_display = self.display_text();
            self.reconcile_blocks_after_edit(&old_display, &new_display);
            push_bounded(&mut self.undo, before);
            self.redo.clear();
            self.apply_atomic_ranges();
            self.bump_content_revision();
            self.pending_submission = None;
            self.cursor_visible = true;
            PromptEditResult::Changed
        } else {
            self.apply_atomic_ranges();
            PromptEditResult::Unchanged
        }
    }

    fn move_character_left(&mut self) -> PromptMovementOutcome {
        let collapse_to = self.selection_byte_bounds().map(|(start, _)| start);
        let result = if let Some(byte) = collapse_to {
            self.move_to_byte_inner(byte, false)
        } else {
            self.move_to_byte_inner(self.character_target_byte(false), false)
        };
        self.cursor_visible = true;
        movement_outcome(result)
    }

    fn extend_character_left(&mut self) -> PromptMovementOutcome {
        let target = self.character_target_byte(false);
        if !self.selection_active() {
            self.textarea.borrow_mut().start_selection();
        }
        let result = self.move_to_byte_inner(target, true);
        self.cursor_visible = true;
        movement_outcome(result)
    }

    fn extend_cursor(&mut self, movement: CursorMove) -> PromptMovementOutcome {
        if matches!(movement, CursorMove::Forward | CursorMove::Back) {
            let target = self.character_target_byte(matches!(movement, CursorMove::Forward));
            if !self.selection_active() {
                self.textarea.borrow_mut().start_selection();
            }
            self.cursor_visible = true;
            return movement_outcome(self.move_to_byte_inner(target, true));
        }
        let before = self.cursor();
        let mut textarea = self.textarea.borrow_mut();
        if !textarea.is_selecting() {
            textarea.start_selection();
        }
        textarea.move_cursor(movement);
        drop(textarea);
        self.cursor_visible = true;
        if self.cursor() == before {
            PromptMovementOutcome::Unchanged
        } else {
            PromptMovementOutcome::Moved
        }
    }

    fn move_cursor(&mut self, movement: CursorMove) -> PromptMovementOutcome {
        let collapse_to = match movement {
            CursorMove::Back | CursorMove::WordBack => {
                self.selection_byte_bounds().map(|(start, _)| start)
            }
            CursorMove::Forward | CursorMove::WordForward => {
                self.selection_byte_bounds().map(|(_, end)| end)
            }
            _ => None,
        };
        if let Some(byte) = collapse_to {
            return movement_outcome(self.move_to_byte_inner(byte, false));
        }
        let before = self.cursor();
        let result = if matches!(movement, CursorMove::Forward | CursorMove::Back) {
            self.move_to_byte_inner(
                self.character_target_byte(matches!(movement, CursorMove::Forward)),
                false,
            )
        } else {
            let mut textarea = self.textarea.borrow_mut();
            textarea.cancel_selection();
            textarea.move_cursor(movement);
            Ok(1)
        };
        self.cursor_visible = true;
        if result.is_err() {
            PromptMovementOutcome::Failed
        } else if self.cursor() == before {
            PromptMovementOutcome::Unchanged
        } else {
            PromptMovementOutcome::Moved
        }
    }

    fn move_to_byte_inner(&mut self, byte: usize, extend_selection: bool) -> Result<usize, ()> {
        let byte = self.snap_byte_out_of_block(byte);
        let target = {
            let textarea = self.textarea.borrow();
            cursor_for_byte_offset_lines(textarea.lines(), byte)
        };
        let mut textarea = self.textarea.borrow_mut();
        let snapshot = (!extend_selection && textarea.is_selecting()).then(|| textarea.clone());
        if !extend_selection {
            textarea.cancel_selection();
        }
        let result = move_textarea_cursor_to(&mut textarea, target);
        if result.is_err()
            && let Some(snapshot) = snapshot
        {
            *textarea = snapshot;
        }
        result
    }

    fn character_target_byte(&self, forward: bool) -> usize {
        let cursor = self.cursor();
        if forward {
            if let Some(block) = self.paste_blocks.iter().find(|block| block.start == cursor) {
                return block.end;
            }
            let display = self.display_text();
            display[cursor..]
                .chars()
                .next()
                .map_or(cursor, |ch| cursor + ch.len_utf8())
        } else {
            if let Some(block) = self.paste_blocks.iter().find(|block| block.end == cursor) {
                return block.start;
            }
            let display = self.display_text();
            display[..cursor]
                .char_indices()
                .next_back()
                .map_or(cursor, |(index, _)| index)
        }
    }

    fn snap_byte_out_of_block(&self, byte: usize) -> usize {
        let byte = byte.min(self.display_text().len());
        let cursor = self.cursor();
        self.paste_blocks
            .iter()
            .find(|block| block.start < byte && byte < block.end)
            .map_or(byte, |block| {
                if byte >= cursor {
                    block.end
                } else {
                    block.start
                }
            })
    }

    fn insert_compact_paste(&mut self, payload: String) -> PromptEditResult {
        let (start, end) = self
            .selection_byte_range()
            .unwrap_or_else(|| (self.cursor(), self.cursor()));
        let selected_len = self.expanded_len_for_display_range(start, end);
        if !replacement_fits(self.text().len(), selected_len, payload.len()) {
            return PromptEditResult::RejectedTooLarge;
        }
        let id = self.next_paste_id;
        let label = paste_label(id, &payload);
        let result = self.edit(|textarea| textarea.insert_str(&label));
        if result != PromptEditResult::Changed {
            return result;
        }
        self.next_paste_id = self.next_paste_id.wrapping_add(1).max(1);
        self.paste_blocks.push(PasteBlock {
            start,
            end: start + label.len(),
            payload: Arc::from(payload),
        });
        self.paste_blocks.sort_by_key(|block| block.start);
        self.apply_atomic_ranges();
        result
    }

    // Display text is the textarea projection; full text is produced by `text`.

    fn expand_range(&self, start: usize, end: usize) -> String {
        let display = self.display_text();
        let start = clamp_char_boundary(&display, start.min(display.len()));
        let end = clamp_char_boundary(&display, end.min(display.len()));
        let mut output = String::new();
        let mut cursor = start;
        for block in &self.paste_blocks {
            if block.end <= start || block.start >= end {
                continue;
            }
            let block_start = block.start.max(start);
            if cursor < block_start {
                output.push_str(&display[cursor..block_start]);
            }
            output.push_str(&block.payload);
            cursor = block.end.min(end);
        }
        if cursor < end {
            output.push_str(&display[cursor..end]);
        }
        output
    }

    fn expanded_len_for_display_range(&self, start: usize, end: usize) -> usize {
        self.expand_range(start, end).len()
    }

    fn local_command_prefix(&self) -> Option<char> {
        let display = self.display_text();
        let (index, ch) = display.char_indices().find(|(_, ch)| !ch.is_whitespace())?;
        if self
            .paste_blocks
            .iter()
            .any(|block| block.start <= index && index < block.end)
        {
            None
        } else {
            matches!(ch, '/' | '!').then_some(ch)
        }
    }

    fn snapshot(&self) -> PromptSnapshot {
        PromptSnapshot {
            textarea: self.textarea.borrow().clone(),
            display: self.display_text(),
            blocks: self.paste_blocks.clone(),
            next_paste_id: self.next_paste_id,
        }
    }

    fn restore_snapshot(&mut self, snapshot: PromptSnapshot) {
        self.next_paste_id = snapshot.next_paste_id;
        self.paste_blocks = snapshot.blocks;
        *self.textarea.borrow_mut() = snapshot.textarea;
        self.apply_atomic_ranges();
        self.pending_submission = None;
        self.cursor_visible = true;
    }

    fn record_undo_snapshot(&mut self) {
        let snapshot = self.snapshot();
        push_bounded(&mut self.undo, snapshot);
        self.redo.clear();
    }

    fn apply_atomic_ranges(&self) {
        let display = self.display_text();
        let ranges = self.paste_blocks.iter().filter_map(|block| {
            let (start_row, start_col) = cursor_for_byte_offset(&display, block.start);
            let (end_row, end_col) = cursor_for_byte_offset(&display, block.end);
            (start_row == end_row).then_some(AtomicRange {
                row: start_row,
                start_col,
                end_col,
            })
        });
        self.textarea.borrow_mut().set_atomic_ranges(ranges);
    }

    fn reconcile_blocks_after_edit(&mut self, old: &str, new: &str) {
        let (old_start, old_end, new_end) = changed_range(old, new);
        let removed = old_end.saturating_sub(old_start);
        let inserted = new_end.saturating_sub(old_start);
        self.paste_blocks.retain_mut(|block| {
            if block.end <= old_start {
                true
            } else if block.start >= old_end {
                block.start = block.start.saturating_sub(removed).saturating_add(inserted);
                block.end = block.end.saturating_sub(removed).saturating_add(inserted);
                true
            } else {
                false
            }
        });
    }
}

fn should_compact_paste(text: &str) -> bool {
    let lines = text.matches('\n').count().saturating_add(1);
    lines >= COMPACT_PASTE_MIN_LINES
        || (lines == 1 && text.chars().count() >= COMPACT_PASTE_MIN_SINGLE_LINE_CHARS)
}

fn paste_label(id: u64, text: &str) -> String {
    let lines = text.matches('\n').count().saturating_add(1);
    format!(
        "[Pasted text #{id} · {lines} {} · {}]",
        if lines == 1 { "line" } else { "lines" },
        compact_bytes(text.len())
    )
}

fn compact_bytes(bytes: usize) -> String {
    if bytes < 1_000 {
        format!("{bytes} B")
    } else {
        format!("{} KB", bytes.saturating_add(500) / 1_000)
    }
}

fn push_bounded(history: &mut VecDeque<PromptSnapshot>, snapshot: PromptSnapshot) {
    if history.len() == PROMPT_HISTORY_LIMIT {
        history.pop_front();
    }
    history.push_back(snapshot);
}

fn changed_range(old: &str, new: &str) -> (usize, usize, usize) {
    let mut prefix = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(left, right)| left == right)
        .count();
    while !old.is_char_boundary(prefix) || !new.is_char_boundary(prefix) {
        prefix = prefix.saturating_sub(1);
    }
    let max_suffix = old.len().min(new.len()).saturating_sub(prefix);
    let mut suffix = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(max_suffix)
        .take_while(|(left, right)| left == right)
        .count();
    while !old.is_char_boundary(old.len().saturating_sub(suffix))
        || !new.is_char_boundary(new.len().saturating_sub(suffix))
    {
        suffix = suffix.saturating_sub(1);
    }
    (prefix, old.len() - suffix, new.len() - suffix)
}

fn configured_textarea() -> TextArea<'static> {
    let mut textarea = TextArea::default();
    textarea.set_max_histories(0);
    let theme = crate::tui::theme::MissionControlTheme::default();
    textarea.set_style(theme.pane());
    textarea.set_selection_style(theme.selection());
    textarea.set_cursor_line_style(Style::default());
    textarea.set_cursor_render_mode(CursorRenderMode::Hidden);
    textarea.set_wrap_mode(WrapMode::WordOrGlyph);
    textarea
}

fn split_lines(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_owned).collect()
}

pub(crate) struct PromptTextNormalizer {
    normalized: String,
    max_bytes: usize,
    pending_cr: bool,
    overflowed: bool,
}

impl PromptTextNormalizer {
    pub(crate) fn new() -> Self {
        Self::with_limit(MAX_PROMPT_BYTES)
    }

    fn with_limit(max_bytes: usize) -> Self {
        Self {
            normalized: String::new(),
            max_bytes,
            pending_cr: false,
            overflowed: false,
        }
    }

    pub(crate) fn push_str(&mut self, text: &str) {
        for ch in text.chars() {
            self.push_char(ch);
        }
    }

    pub(crate) fn push_char(&mut self, ch: char) {
        if self.pending_cr {
            self.pending_cr = false;
            if ch == '\n' {
                return;
            }
        }

        if ch == '\r' {
            self.pending_cr = true;
            self.push_normalized_char('\n');
        } else if ch == '\t'
            || ch == '\n'
            || !(('\u{0}'..='\u{1f}').contains(&ch) || ch == '\u{7f}')
        {
            self.push_normalized_char(ch);
        }
    }

    fn push_normalized_char(&mut self, ch: char) {
        if self.overflowed {
            return;
        }
        let Some(new_len) = self.normalized.len().checked_add(ch.len_utf8()) else {
            self.overflowed = true;
            return;
        };
        if new_len > self.max_bytes {
            self.overflowed = true;
        } else {
            self.normalized.push(ch);
        }
    }

    pub(crate) fn finish(self) -> Result<String, PromptEditResult> {
        if self.overflowed {
            Err(PromptEditResult::RejectedTooLarge)
        } else {
            Ok(self.normalized)
        }
    }
}

pub(crate) fn normalize_prompt_text_bounded(text: &str) -> Result<String, PromptEditResult> {
    let mut normalizer = PromptTextNormalizer::new();
    normalizer.push_str(text);
    normalizer.finish()
}

fn normalize_prompt_text(text: &str) -> String {
    let mut normalizer = PromptTextNormalizer::with_limit(usize::MAX);
    normalizer.push_str(text);
    normalizer
        .finish()
        .expect("unbounded prompt normalization cannot exceed usize::MAX")
}

fn normalized_cursor_offset(original: &str, cursor: usize, normalized: &str) -> usize {
    if cursor >= original.len() {
        return normalized.len();
    }
    let cursor = clamp_char_boundary(original, cursor);
    normalize_prompt_text(&original[..cursor]).len()
}

fn replacement_fits(current_len: usize, removed_len: usize, replacement_len: usize) -> bool {
    current_len
        .checked_sub(removed_len)
        .and_then(|len| len.checked_add(replacement_len))
        .is_some_and(|len| len <= MAX_PROMPT_BYTES)
}

fn textarea_width_for_wrap(wrap_width: u16) -> u16 {
    wrap_width.saturating_add(1).max(1)
}

fn move_textarea_cursor_to(
    textarea: &mut TextArea<'_>,
    target: (usize, usize),
) -> Result<usize, ()> {
    if textarea.cursor() == target {
        return Ok(0);
    }
    let max = usize::from(u16::MAX);
    // PromptEditor owns no persistent atomic/search state.
    if target.0 <= max
        && target.1 <= max
        && textarea.atomic_ranges().is_empty()
        && textarea.search_pattern().is_none()
    {
        textarea.move_cursor(CursorMove::Jump(target.0 as u16, target.1 as u16));
        if textarea.cursor() == target {
            return Ok(1);
        }
    }
    let snapshot = textarea.clone();
    let end = {
        let lines = textarea.lines();
        (
            lines.len().saturating_sub(1),
            lines.last().map_or(0, |line| line.chars().count()),
        )
    };
    if target.0 <= max && target.1 > max && textarea.cursor().0 != target.0 {
        textarea.move_cursor(CursorMove::Jump(target.0 as u16, u16::MAX));
        if textarea.cursor().0 != target.0 {
            *textarea = snapshot.clone();
        }
    }
    if target > (max, max) {
        let distance_from_end = {
            let lines = textarea.lines();
            logical_cursor_offset(lines, end).saturating_sub(logical_cursor_offset(lines, target))
        };
        if distance_from_end <= 16 {
            textarea.move_cursor(CursorMove::Bottom);
            textarea.move_cursor(CursorMove::End);
            let mut remaining = distance_from_end;
            while textarea.cursor() != target && remaining > 0 {
                let before = textarea.cursor();
                textarea.move_cursor(CursorMove::Back);
                if textarea.cursor() >= before {
                    break;
                }
                remaining -= 1;
            }
            if textarea.cursor() == target {
                return Ok(distance_from_end.saturating_add(2));
            }
            *textarea = snapshot.clone();
        }
    }
    let current = textarea.cursor();
    let forward = current < target;
    if textarea.atomic_ranges().is_empty()
        && current.0 == target.0
        && current.1.abs_diff(target.1) > 1
    {
        let selection = textarea.selection_range();
        let was_selecting = textarea.is_selecting();
        let selection_collapsed = selection == Some((current, current));
        let anchor = match selection {
            Some((start, end)) if start != end => {
                if current == start {
                    end
                } else if current == end {
                    start
                } else {
                    return move_textarea_cursor_with_snapshot(textarea, target, snapshot);
                }
            }
            _ => current,
        };
        let range_start = current.1.min(target.1);
        let range_end = current.1.max(target.1);
        let anchor_inside = anchor.0 == current.0 && range_start < anchor.1 && anchor.1 < range_end;
        let restore_collapsed = was_selecting && !selection_collapsed && target == anchor;
        if anchor_inside {
            let split_result: Result<usize, ()> = (|| {
                let first = move_textarea_cursor_to(textarea, anchor)?;
                let second = move_textarea_cursor_to(textarea, target)?;
                Ok(first.saturating_add(second))
            })();
            textarea.clear_atomic_ranges();
            if let Ok(calls) = split_result {
                return Ok(calls);
            }
            *textarea = snapshot;
            return Err(());
        }
        if !anchor_inside {
            let distance = current.1.abs_diff(target.1);
            let atomic_result = (|| {
                if forward {
                    search_one_boundary(textarea, true)?;
                    textarea
                        .try_set_atomic_ranges([tui_textarea::AtomicRange {
                            row: current.0,
                            start_col: range_start,
                            end_col: range_end,
                        }])
                        .map_err(|_| ())?;
                    textarea.normalize_cursor_around_atomic_ranges(
                        tui_textarea::AtomicCursorBias::Forward,
                    );
                } else if was_selecting && selection_collapsed {
                    search_one_boundary(textarea, false)?;
                    if distance == 2 {
                        search_one_boundary(textarea, false)?;
                    } else {
                        textarea
                            .try_set_atomic_ranges([tui_textarea::AtomicRange {
                                row: current.0,
                                start_col: target.1,
                                end_col: current.1 - 1,
                            }])
                            .map_err(|_| ())?;
                        search_one_boundary(textarea, false)?;
                        textarea.normalize_cursor_around_atomic_ranges(
                            tui_textarea::AtomicCursorBias::Backward,
                        );
                    }
                } else {
                    textarea
                        .try_set_atomic_ranges([tui_textarea::AtomicRange {
                            row: current.0,
                            start_col: range_start,
                            end_col: range_end,
                        }])
                        .map_err(|_| ())?;
                    search_one_boundary(textarea, false)?;
                    textarea.normalize_cursor_around_atomic_ranges(
                        tui_textarea::AtomicCursorBias::Backward,
                    );
                }
                (textarea.cursor() == target).then_some(1).ok_or(())
            })();
            textarea.clear_atomic_ranges();
            if atomic_result.is_ok() {
                if restore_collapsed {
                    textarea.start_selection();
                }
                return atomic_result;
            }
            *textarea = snapshot.clone();
        }
    }
    move_textarea_cursor_with_snapshot(textarea, target, snapshot)
}

fn move_textarea_cursor_with_snapshot<'a>(
    textarea: &mut TextArea<'a>,
    target: (usize, usize),
    snapshot: TextArea<'a>,
) -> Result<usize, ()> {
    let result = move_textarea_cursor_with_retry(textarea, target);
    if result.is_err() {
        *textarea = snapshot;
    }
    textarea.clear_atomic_ranges();
    result
}

fn search_one_boundary(textarea: &mut TextArea<'_>, forward: bool) -> Result<(), ()> {
    let before = logical_cursor_offset(textarea.lines(), textarea.cursor());
    textarea.set_search_pattern("(?:)").map_err(|_| ())?;
    let moved = if forward {
        textarea.search_forward(false)
    } else {
        textarea.search_back(false)
    };
    let after = logical_cursor_offset(textarea.lines(), textarea.cursor());
    let _ = textarea.set_search_pattern("");
    if moved && after == before.saturating_add_signed(if forward { 1 } else { -1 }) {
        Ok(())
    } else {
        Err(())
    }
}
fn move_textarea_cursor_with_retry(
    textarea: &mut TextArea<'_>,
    target: (usize, usize),
) -> Result<usize, ()> {
    let mut calls = 0;
    if move_textarea_cursor_until(textarea, target, &mut calls) {
        return Ok(calls);
    }
    if textarea.set_search_pattern("(?:)").is_err() {
        return Err(());
    }
    let result = (|| {
        let target_offset = logical_cursor_offset(textarea.lines(), target);
        let mut remaining = target_offset
            .abs_diff(logical_cursor_offset(textarea.lines(), textarea.cursor()))
            .saturating_add(1);
        while textarea.cursor() != target && remaining > 0 {
            let before = textarea.cursor();
            let forward = before < target;
            let moved = if forward {
                textarea.search_forward(false)
            } else {
                textarea.search_back(false)
            };
            calls += 1;
            let after = textarea.cursor();
            if !moved
                || after == before
                || (forward && (after <= before || after > target))
                || (!forward && (after >= before || after < target))
            {
                return Err(());
            }
            remaining -= 1;
        }
        (textarea.cursor() == target).then_some(calls).ok_or(())
    })();
    let _ = textarea.set_search_pattern("");
    result
}

fn move_textarea_cursor_until(
    textarea: &mut TextArea<'_>,
    target: (usize, usize),
    calls: &mut usize,
) -> bool {
    let current = textarea.cursor();
    let max = usize::from(u16::MAX);
    if current.0 > max || current.1 > max || target.0 > max || target.1 > max {
        return false;
    }
    let current_offset = logical_cursor_offset(textarea.lines(), current);
    let target_offset = logical_cursor_offset(textarea.lines(), target);
    let mut remaining = target_offset.abs_diff(current_offset).saturating_add(1);
    loop {
        let before = textarea.cursor();
        if before == target {
            return true;
        }
        if remaining == 0 {
            return false;
        }
        textarea.move_cursor(if before < target {
            CursorMove::Forward
        } else {
            CursorMove::Back
        });
        *calls += 1;
        let after = textarea.cursor();
        if after == target {
            return true;
        }
        if after == before
            || (before < target && (after <= before || after > target))
            || (before > target && (after >= before || after < target))
        {
            return false;
        }
        remaining -= 1;
    }
}

fn byte_offset_for_cursor(lines: &[String], (row, column): (usize, usize)) -> usize {
    let row = row.min(lines.len().saturating_sub(1));
    let mut offset = lines[..row].iter().map(|line| line.len() + 1).sum();
    let line = &lines[row];
    offset += line
        .char_indices()
        .nth(column)
        .map(|(index, _)| index)
        .unwrap_or(line.len());
    offset
}

fn logical_cursor_offset(lines: &[String], (row, column): (usize, usize)) -> usize {
    let row = row.min(lines.len().saturating_sub(1));
    let preceding = lines[..row]
        .iter()
        .map(|line| line.chars().count().saturating_add(1))
        .sum::<usize>();
    preceding.saturating_add(column.min(lines[row].chars().count()))
}

fn cursor_for_byte_offset_lines(lines: &[String], byte: usize) -> (usize, usize) {
    let mut line_start: usize = 0;
    for (row, line) in lines.iter().enumerate() {
        let line_end = line_start.saturating_add(line.len());
        if byte <= line_end {
            let local = clamp_line_char_boundary(line, byte.saturating_sub(line_start));
            return (row, line[..local].chars().count());
        }
        line_start = line_end.saturating_add(1);
    }
    let last_row = lines.len().saturating_sub(1);
    (last_row, lines[last_row].chars().count())
}

fn clamp_line_char_boundary(line: &str, byte: usize) -> usize {
    let mut byte = byte.min(line.len());
    while byte > 0 && !line.is_char_boundary(byte) {
        byte -= 1;
    }
    byte
}

fn cursor_for_byte_offset(text: &str, byte: usize) -> (usize, usize) {
    let byte = clamp_char_boundary(text, byte);
    let mut row = 0;
    let mut line_start = 0;
    for segment in text.split_inclusive('\n') {
        let line_end = line_start + segment.trim_end_matches('\n').len();
        if byte <= line_end {
            return (row, text[line_start..byte].chars().count());
        }
        line_start += segment.len();
        row += 1;
    }
    (row, text[line_start..byte].chars().count())
}

pub(crate) fn clamp_char_boundary(text: &str, byte: usize) -> usize {
    let mut byte = byte.min(text.len());
    while byte > 0 && !text.is_char_boundary(byte) {
        byte -= 1;
    }
    byte
}

#[cfg(test)]
mod tests;
