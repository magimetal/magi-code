use crate::{
    output::{
        is_credential_like_key, redact_sensitive_text, ActivityEvent, ActivityId, ActivityKind,
        ActivityMetadata, ActivityStatus, OutputEvent,
    },
    rendering::{plain_projection, render, RenderInputKind},
};
use std::collections::{HashMap, HashSet, VecDeque};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

const MAX_TRANSCRIPT_LINES: usize = 500;
const MAX_PREVIEW_CHARS: usize = 4000;
pub(crate) const MOUSE_WHEEL_SCROLL_ROWS: u16 = 3;
pub(crate) const MAX_PROMPT_VISIBLE_ROWS: u16 = 5;
pub(crate) const MAX_AUTOCOMPLETE_VISIBLE_ROWS: usize = 6;
pub(crate) const PROMPT_CURSOR_GLYPH: char = '▏';
const KEYBOARD_DETAIL_SCROLL_ROWS: u16 = 5;

#[derive(Debug, Clone)]
pub(crate) struct ActivityNode {
    pub(crate) id: ActivityId,
    pub(crate) parent_id: Option<ActivityId>,
    pub(crate) kind: ActivityKind,
    pub(crate) status: ActivityStatus,
    pub(crate) metadata: ActivityMetadata,
    pub(crate) preview: String,
    pub(crate) preview_truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AutocompleteCandidate {
    pub(crate) name: String,
    pub(crate) description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AutocompleteState {
    pub(crate) candidates: Vec<AutocompleteCandidate>,
    pub(crate) selected: usize,
    pub(crate) token_start: usize,
    pub(crate) token_end: usize,
    pub(crate) token: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ContextUsageState {
    pub(crate) current_tokens: usize,
    pub(crate) max_tokens: usize,
}

#[derive(Debug, Default)]
pub(crate) struct MissionControlState {
    pub(crate) nodes: HashMap<ActivityId, ActivityNode>,
    pub(crate) roots: Vec<ActivityId>,
    pub(crate) children: HashMap<ActivityId, Vec<ActivityId>>,
    pub(crate) expanded: HashSet<ActivityId>,
    pub(crate) transcript: Vec<String>,
    pub(crate) context_usage: Option<ContextUsageState>,
    pub(crate) selected: usize,
    pub(crate) input: String,
    pub(crate) focus_input: bool,
    pub(crate) prompt_cursor_visible: bool,
    pub(crate) prompt_cursor: usize,
    pub(crate) prompt_scroll: u16,
    pub(crate) prompt_target_column: Option<usize>,
    pub(crate) transcript_scroll: u16,
    pub(crate) activity_scroll: u16,
    pub(crate) detail_scroll: u16,
    pub(crate) status: String,
    pub(crate) provider: String,
    pub(crate) model: String,
    pub(crate) show_help: bool,
    pub(crate) autocomplete: Option<AutocompleteState>,
    pub(crate) autocomplete_dismissed_token: Option<String>,
}

impl MissionControlState {
    pub(crate) fn selected_activity_text(&self) -> String {
        self.visible_nodes()
            .get(self.selected)
            .and_then(|(_, id)| self.nodes.get(id))
            .map(activity_detail_text)
            .unwrap_or_else(|| "No activity selected.".to_string())
    }

    pub(crate) fn scroll_transcript_mouse_up(
        &mut self,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        self.scroll_transcript_up_by(MOUSE_WHEEL_SCROLL_ROWS, visible_rows, wrap_width)
    }

    pub(crate) fn scroll_transcript_mouse_down(
        &mut self,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        self.scroll_transcript_down_by(MOUSE_WHEEL_SCROLL_ROWS, visible_rows, wrap_width)
    }

    pub(crate) fn scroll_transcript_up_by(
        &mut self,
        rows: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        let before = self.transcript_render_scroll(visible_rows, wrap_width);
        let overflow = self.transcript_scroll_overflow(visible_rows, wrap_width);
        self.transcript_scroll = self.transcript_scroll.saturating_add(rows).min(overflow);
        self.transcript_render_scroll(visible_rows, wrap_width) != before
    }

    pub(crate) fn scroll_transcript_down_by(
        &mut self,
        rows: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        let before = self.transcript_render_scroll(visible_rows, wrap_width);
        let overflow = self.transcript_scroll_overflow(visible_rows, wrap_width);
        self.transcript_scroll = self.transcript_scroll.saturating_sub(rows).min(overflow);
        self.transcript_render_scroll(visible_rows, wrap_width) != before
    }

    pub(crate) fn transcript_render_scroll(&self, visible_rows: u16, wrap_width: u16) -> u16 {
        let overflow = self.transcript_scroll_overflow(visible_rows, wrap_width);
        overflow.saturating_sub(self.transcript_scroll.min(overflow))
    }

    pub(crate) fn transcript_scroll_overflow(&self, visible_rows: u16, wrap_width: u16) -> u16 {
        usize_to_u16_saturating(
            self.transcript_visual_rows(wrap_width)
                .saturating_sub(visible_rows as usize),
        )
    }

    pub(crate) fn transcript_visual_rows(&self, wrap_width: u16) -> usize {
        ratatui_wrapped_visual_rows(&self.transcript_visual_text(), wrap_width)
    }

    pub(crate) fn transcript_visual_text(&self) -> String {
        if self.transcript.is_empty() {
            return "Transcript will appear here. Type a prompt below.".to_string();
        }
        self.transcript
            .iter()
            .map(|entry| transcript_entry_visual_text(entry))
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    pub(crate) fn scroll_activity_tree_mouse_up(&mut self, visible_rows: u16) -> bool {
        self.scroll_activity_tree_up_by(MOUSE_WHEEL_SCROLL_ROWS, visible_rows)
    }

    pub(crate) fn scroll_activity_tree_mouse_down(&mut self, visible_rows: u16) -> bool {
        self.scroll_activity_tree_down_by(MOUSE_WHEEL_SCROLL_ROWS, visible_rows)
    }

    pub(crate) fn scroll_activity_tree_up_by(&mut self, rows: u16, visible_rows: u16) -> bool {
        let before = self.activity_tree_render_scroll(visible_rows);
        let overflow = self.activity_tree_scroll_overflow(visible_rows);
        self.activity_scroll = self.activity_scroll.saturating_sub(rows).min(overflow);
        self.keep_activity_selection_in_scroll_window(visible_rows);
        self.activity_tree_render_scroll(visible_rows) != before
    }

    pub(crate) fn scroll_activity_tree_down_by(&mut self, rows: u16, visible_rows: u16) -> bool {
        let before = self.activity_tree_render_scroll(visible_rows);
        let overflow = self.activity_tree_scroll_overflow(visible_rows);
        self.activity_scroll = self.activity_scroll.saturating_add(rows).min(overflow);
        self.keep_activity_selection_in_scroll_window(visible_rows);
        self.activity_tree_render_scroll(visible_rows) != before
    }

    pub(crate) fn activity_tree_render_scroll(&self, visible_rows: u16) -> u16 {
        let overflow = self.activity_tree_scroll_overflow(visible_rows);
        let scroll = self.activity_scroll.min(overflow);
        let visible_rows = visible_rows.max(1);
        let selected = usize_to_u16_saturating(self.selected);
        if selected < scroll {
            selected
        } else if selected >= scroll.saturating_add(visible_rows) {
            selected
                .saturating_sub(visible_rows.saturating_sub(1))
                .min(overflow)
        } else {
            scroll
        }
    }

    pub(crate) fn activity_tree_scroll_overflow(&self, visible_rows: u16) -> u16 {
        usize_to_u16_saturating(
            self.visible_nodes()
                .len()
                .saturating_sub(visible_rows as usize),
        )
    }

    fn keep_activity_selection_in_scroll_window(&mut self, visible_rows: u16) {
        let visible_len = self.visible_nodes().len();
        if visible_len == 0 {
            self.selected = 0;
            return;
        }
        let visible_rows = usize::from(visible_rows.max(1));
        let scroll = usize::from(self.activity_scroll);
        let first = scroll.min(visible_len.saturating_sub(1));
        let last = first
            .saturating_add(visible_rows.saturating_sub(1))
            .min(visible_len.saturating_sub(1));
        let previous = self.selected;
        self.selected = self.selected.clamp(first, last);
        if self.selected != previous {
            self.reset_detail_scroll();
        }
    }

    pub(crate) fn scroll_detail_mouse_up(&mut self, visible_rows: u16, wrap_width: u16) -> bool {
        self.scroll_detail_up_by(MOUSE_WHEEL_SCROLL_ROWS, visible_rows, wrap_width)
    }

    pub(crate) fn scroll_detail_mouse_down(&mut self, visible_rows: u16, wrap_width: u16) -> bool {
        self.scroll_detail_down_by(MOUSE_WHEEL_SCROLL_ROWS, visible_rows, wrap_width)
    }

    pub(crate) fn scroll_detail_up_by(
        &mut self,
        rows: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        let before = self.detail_render_scroll(visible_rows, wrap_width);
        let overflow = self.detail_scroll_overflow(visible_rows, wrap_width);
        self.detail_scroll = self.detail_scroll.saturating_sub(rows).min(overflow);
        self.detail_render_scroll(visible_rows, wrap_width) != before
    }

    pub(crate) fn scroll_detail_down_by(
        &mut self,
        rows: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        let before = self.detail_render_scroll(visible_rows, wrap_width);
        let overflow = self.detail_scroll_overflow(visible_rows, wrap_width);
        self.detail_scroll = self.detail_scroll.saturating_add(rows).min(overflow);
        self.detail_render_scroll(visible_rows, wrap_width) != before
    }

    pub(crate) fn scroll_detail_up(&mut self) {
        self.detail_scroll = self
            .detail_scroll
            .saturating_sub(KEYBOARD_DETAIL_SCROLL_ROWS);
    }

    pub(crate) fn scroll_detail_down(&mut self) {
        self.detail_scroll = self
            .detail_scroll
            .saturating_add(KEYBOARD_DETAIL_SCROLL_ROWS);
    }

    pub(crate) fn detail_render_scroll(&self, visible_rows: u16, wrap_width: u16) -> u16 {
        self.detail_scroll
            .min(self.detail_scroll_overflow(visible_rows, wrap_width))
    }

    pub(crate) fn detail_scroll_overflow(&self, visible_rows: u16, wrap_width: u16) -> u16 {
        usize_to_u16_saturating(
            self.detail_visual_rows(wrap_width)
                .saturating_sub(visible_rows as usize),
        )
    }

    pub(crate) fn detail_visual_rows(&self, wrap_width: u16) -> usize {
        ratatui_wrapped_visual_rows(&self.selected_activity_text(), wrap_width)
    }

    pub(crate) fn prompt_text(&self) -> String {
        let mut prompt = self.input.clone();
        if self.focus_input {
            let cursor = clamp_char_boundary(&prompt, self.prompt_cursor);
            let cursor_glyph = if self.prompt_cursor_visible || !self.input.is_empty() {
                PROMPT_CURSOR_GLYPH
            } else {
                ' '
            };
            prompt.insert(cursor, cursor_glyph);
        }
        prompt
    }

    pub(crate) fn clamp_prompt_cursor(&mut self) {
        self.prompt_cursor = clamp_char_boundary(&self.input, self.prompt_cursor);
    }

    pub(crate) fn move_prompt_cursor_left(&mut self, visible_rows: u16, wrap_width: u16) {
        self.clamp_prompt_cursor();
        if self.prompt_cursor > 0 {
            self.prompt_cursor = self.input[..self.prompt_cursor]
                .char_indices()
                .last()
                .map(|(index, _)| index)
                .unwrap_or(0);
            self.prompt_target_column = None;
            self.ensure_prompt_cursor_visible(visible_rows, wrap_width);
        }
        self.prompt_cursor_visible = true;
    }

    pub(crate) fn move_prompt_cursor_right(&mut self, visible_rows: u16, wrap_width: u16) {
        self.clamp_prompt_cursor();
        if self.prompt_cursor < self.input.len() {
            let ch = self.input[self.prompt_cursor..].chars().next().unwrap();
            self.prompt_cursor += ch.len_utf8();
            self.prompt_target_column = None;
            self.ensure_prompt_cursor_visible(visible_rows, wrap_width);
        }
        self.prompt_cursor_visible = true;
    }

    pub(crate) fn move_prompt_cursor_up(&mut self, visible_rows: u16, wrap_width: u16) {
        self.move_prompt_cursor_vertical(-1, visible_rows, wrap_width);
    }

    pub(crate) fn move_prompt_cursor_down(&mut self, visible_rows: u16, wrap_width: u16) {
        self.move_prompt_cursor_vertical(1, visible_rows, wrap_width);
    }

    fn move_prompt_cursor_vertical(&mut self, delta: isize, visible_rows: u16, wrap_width: u16) {
        self.clamp_prompt_cursor();
        let (row, column) =
            prompt_cursor_visual_position(&self.input, self.prompt_cursor, wrap_width);
        let target_column = self.prompt_target_column.unwrap_or(column);
        let target_row = if delta.is_negative() {
            row.saturating_sub(delta.unsigned_abs())
        } else {
            row.saturating_add(delta as usize)
        };
        let max_row = prompt_input_visual_rows(&self.input, wrap_width).saturating_sub(1);
        let clamped_row = target_row.min(max_row);
        if clamped_row != row {
            self.prompt_cursor = prompt_byte_index_for_visual_position(
                &self.input,
                clamped_row,
                target_column,
                wrap_width,
            );
        }
        self.prompt_target_column = Some(target_column);
        self.ensure_prompt_cursor_visible(visible_rows, wrap_width);
        self.prompt_cursor_visible = true;
    }

    pub(crate) fn insert_prompt_char(&mut self, ch: char, visible_rows: u16, wrap_width: u16) {
        self.clamp_prompt_cursor();
        self.input.insert(self.prompt_cursor, ch);
        self.prompt_cursor += ch.len_utf8();
        self.prompt_target_column = None;
        self.ensure_prompt_cursor_visible(visible_rows, wrap_width);
        self.prompt_cursor_visible = true;
    }

    pub(crate) fn backspace_prompt_char(&mut self, visible_rows: u16, wrap_width: u16) {
        self.clamp_prompt_cursor();
        if self.prompt_cursor > 0 {
            let previous = self.input[..self.prompt_cursor]
                .char_indices()
                .last()
                .map(|(index, _)| index)
                .unwrap_or(0);
            self.input.drain(previous..self.prompt_cursor);
            self.prompt_cursor = previous;
            self.prompt_target_column = None;
        }
        self.clamp_prompt_scroll(visible_rows, wrap_width);
        self.ensure_prompt_cursor_visible(visible_rows, wrap_width);
        self.prompt_cursor_visible = true;
    }

    pub(crate) fn delete_prompt_char(&mut self, visible_rows: u16, wrap_width: u16) {
        self.clamp_prompt_cursor();
        if self.prompt_cursor < self.input.len() {
            let next = self.prompt_cursor
                + self.input[self.prompt_cursor..]
                    .chars()
                    .next()
                    .unwrap()
                    .len_utf8();
            self.input.drain(self.prompt_cursor..next);
            self.prompt_target_column = None;
        }
        self.clamp_prompt_scroll(visible_rows, wrap_width);
        self.ensure_prompt_cursor_visible(visible_rows, wrap_width);
        self.prompt_cursor_visible = true;
    }

    pub(crate) fn clear_prompt_input(&mut self) {
        self.input.clear();
        self.prompt_cursor = 0;
        self.prompt_scroll = 0;
        self.prompt_target_column = None;
        self.prompt_cursor_visible = true;
        self.clear_autocomplete();
    }

    pub(crate) fn take_prompt_for_submit(&mut self) -> String {
        let prompt = std::mem::take(&mut self.input);
        self.prompt_cursor = 0;
        self.prompt_scroll = 0;
        self.prompt_target_column = None;
        self.prompt_cursor_visible = true;
        self.clear_autocomplete();
        prompt
    }

    pub(crate) fn autocomplete_visible(&self) -> bool {
        self.autocomplete
            .as_ref()
            .is_some_and(|autocomplete| !autocomplete.candidates.is_empty())
    }

    pub(crate) fn clear_autocomplete(&mut self) {
        self.autocomplete = None;
        self.autocomplete_dismissed_token = None;
    }

    pub(crate) fn reset_for_new_session(&mut self) {
        self.nodes.clear();
        self.roots.clear();
        self.children.clear();
        self.expanded.clear();
        self.transcript.clear();
        self.context_usage = None;
        self.selected = 0;
        self.transcript_scroll = 0;
        self.activity_scroll = 0;
        self.detail_scroll = 0;
        self.clear_autocomplete();
    }

    pub(crate) fn hide_autocomplete(&mut self) {
        self.autocomplete = None;
    }

    pub(crate) fn recompute_autocomplete(&mut self, candidates: &[AutocompleteCandidate]) {
        let Some((token_start, token_end)) = self.active_slash_token_range() else {
            self.autocomplete = None;
            return;
        };
        let token = self.input[token_start..token_end].to_string();
        if self.autocomplete_dismissed_token.as_deref() == Some(token.as_str()) {
            self.autocomplete = None;
            return;
        }
        let prefix = &token[1..];
        let previous_name = self
            .autocomplete
            .as_ref()
            .and_then(|autocomplete| autocomplete.candidates.get(autocomplete.selected))
            .map(|candidate| candidate.name.as_str());
        let matches: Vec<_> = candidates
            .iter()
            .filter(|candidate| candidate.name.starts_with(prefix))
            .cloned()
            .collect();
        if matches.is_empty() {
            self.autocomplete = None;
            return;
        }
        let selected = previous_name
            .and_then(|name| matches.iter().position(|candidate| candidate.name == name))
            .unwrap_or(0)
            .min(matches.len().saturating_sub(1));
        self.autocomplete = Some(AutocompleteState {
            candidates: matches,
            selected,
            token_start,
            token_end,
            token,
        });
    }

    pub(crate) fn dismiss_autocomplete_for_current_token(&mut self) {
        if let Some(autocomplete) = self.autocomplete.take() {
            self.autocomplete_dismissed_token = Some(autocomplete.token);
        }
    }

    pub(crate) fn move_autocomplete_selection_up(&mut self) {
        if let Some(autocomplete) = &mut self.autocomplete {
            if autocomplete.candidates.is_empty() {
                autocomplete.selected = 0;
            } else {
                autocomplete.selected = autocomplete.selected.saturating_sub(1);
            }
        }
    }

    pub(crate) fn move_autocomplete_selection_down(&mut self) {
        if let Some(autocomplete) = &mut self.autocomplete {
            if autocomplete.candidates.is_empty() {
                autocomplete.selected = 0;
            } else {
                let max = autocomplete.candidates.len().saturating_sub(1);
                autocomplete.selected = (autocomplete.selected + 1).min(max);
            }
        }
    }

    pub(crate) fn accept_autocomplete(&mut self, visible_rows: u16, wrap_width: u16) -> bool {
        let Some(autocomplete) = self.autocomplete.take() else {
            return false;
        };
        let Some(candidate) = autocomplete.candidates.get(autocomplete.selected) else {
            return false;
        };
        let replacement = format!("/{}", candidate.name);
        self.input.replace_range(
            autocomplete.token_start..autocomplete.token_end,
            &replacement,
        );
        self.prompt_cursor = autocomplete.token_start + replacement.len();
        self.prompt_target_column = None;
        self.prompt_cursor_visible = true;
        self.autocomplete_dismissed_token = None;
        self.ensure_prompt_cursor_visible(visible_rows, wrap_width);
        true
    }

    fn active_slash_token_range(&self) -> Option<(usize, usize)> {
        if !self.input.starts_with('/') {
            return None;
        }
        let cursor = clamp_char_boundary(&self.input, self.prompt_cursor);
        let token_end = self
            .input
            .char_indices()
            .find_map(|(index, ch)| ch.is_whitespace().then_some(index))
            .unwrap_or(self.input.len());
        if cursor < token_end || (token_end == self.input.len() && cursor == token_end) {
            Some((0, token_end))
        } else {
            None
        }
    }

    pub(crate) fn scroll_prompt_up_by(
        &mut self,
        rows: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        let before = self.prompt_render_scroll(visible_rows, wrap_width);
        self.prompt_scroll = self.prompt_scroll.saturating_sub(rows);
        self.clamp_prompt_scroll(visible_rows, wrap_width);
        self.prompt_render_scroll(visible_rows, wrap_width) != before
    }

    pub(crate) fn scroll_prompt_down_by(
        &mut self,
        rows: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        let before = self.prompt_render_scroll(visible_rows, wrap_width);
        let overflow = self.prompt_scroll_overflow(visible_rows, wrap_width);
        self.prompt_scroll = self.prompt_scroll.saturating_add(rows).min(overflow);
        self.prompt_render_scroll(visible_rows, wrap_width) != before
    }

    pub(crate) fn prompt_scroll_overflow(&self, visible_rows: u16, wrap_width: u16) -> u16 {
        usize_to_u16_saturating(
            self.prompt_visual_rows(wrap_width)
                .saturating_sub(usize::from(visible_rows.max(1))),
        )
    }

    pub(crate) fn ensure_prompt_cursor_visible(&mut self, visible_rows: u16, wrap_width: u16) {
        let (cursor_row, _) =
            prompt_cursor_visual_position(&self.input, self.prompt_cursor, wrap_width);
        let visible_rows = usize::from(visible_rows.max(1));
        let top = usize::from(self.prompt_scroll);
        let new_top = if cursor_row < top {
            cursor_row
        } else if cursor_row >= top.saturating_add(visible_rows) {
            cursor_row.saturating_sub(visible_rows.saturating_sub(1))
        } else {
            top
        };
        self.prompt_scroll = usize_to_u16_saturating(new_top);
        self.clamp_prompt_scroll(visible_rows as u16, wrap_width);
    }

    fn clamp_prompt_scroll(&mut self, visible_rows: u16, wrap_width: u16) {
        self.prompt_scroll = self
            .prompt_scroll
            .min(self.prompt_scroll_overflow(visible_rows, wrap_width));
    }

    pub(crate) fn prompt_visible_rows(&self, wrap_width: u16) -> u16 {
        usize_to_u16_saturating(self.prompt_visual_rows(wrap_width))
            .clamp(1, MAX_PROMPT_VISIBLE_ROWS)
    }

    pub(crate) fn prompt_render_scroll(&self, visible_rows: u16, wrap_width: u16) -> u16 {
        self.prompt_scroll
            .min(self.prompt_scroll_overflow(visible_rows, wrap_width))
    }

    pub(crate) fn prompt_visual_rows(&self, wrap_width: u16) -> usize {
        wrapped_visual_rows(&self.prompt_text(), wrap_width)
    }

    pub(crate) fn reset_detail_scroll(&mut self) {
        self.detail_scroll = 0;
    }

    pub(crate) fn selected_activity_id(&self) -> Option<ActivityId> {
        self.visible_nodes()
            .get(self.selected)
            .map(|(_, id)| id.clone())
    }

    pub(crate) fn has_activity_children(&self, id: &ActivityId) -> bool {
        self.children
            .get(id)
            .is_some_and(|children| !children.is_empty())
    }

    pub(crate) fn toggle_prompt_cursor(&mut self) {
        if !self.focus_input {
            self.prompt_cursor_visible = false;
        } else if self.input.is_empty() {
            self.prompt_cursor_visible = !self.prompt_cursor_visible;
        } else {
            self.prompt_cursor_visible = true;
        }
    }

    pub(crate) fn normalize_selection_after_visible_change(
        &mut self,
        previous_selection: Option<ActivityId>,
    ) {
        let visible = self.visible_nodes();
        if visible.is_empty() {
            if previous_selection.is_some() || self.selected != 0 {
                self.reset_detail_scroll();
            }
            self.selected = 0;
            return;
        }

        let previous_index = self.selected;
        self.selected = self.selected.min(visible.len().saturating_sub(1));
        let current_selection = visible.get(self.selected).map(|(_, id)| id.clone());
        if previous_index != self.selected || previous_selection != current_selection {
            self.reset_detail_scroll();
        }
    }
}

impl MissionControlState {
    pub(crate) fn apply_output_event(&mut self, event: &OutputEvent) {
        match event {
            OutputEvent::SessionHeader { model, cwd, .. } => {
                self.push_transcript(format!("session: {model} · {}", cwd.display()))
            }
            OutputEvent::UserPrompt { text } => self.push_transcript(format!("you: {text}")),
            OutputEvent::ContextUsage {
                current_tokens,
                max_tokens,
            } => {
                self.context_usage = Some(ContextUsageState {
                    current_tokens: *current_tokens,
                    max_tokens: *max_tokens,
                });
            }
            OutputEvent::AssistantDelta { text } => self.append_assistant_delta(text),
            OutputEvent::AssistantComplete { text } => self.reconcile_assistant_text(text),
            OutputEvent::ToolResult {
                call,
                result,
                summary,
            } => {
                self.push_transcript(format!("tool: {}", summary.label));
                if !call.id.trim().is_empty() {
                    self.upsert_tool_result_preview(
                        ActivityId::new(call.id.clone()),
                        result.content.as_str(),
                        ActivityMetadata {
                            label: summary.label.clone(),
                            detail: Some(final_preview_detail(&summary.tool_name)),
                            fields: summary.metadata.clone(),
                        },
                        if result.success {
                            ActivityStatus::Success
                        } else {
                            ActivityStatus::Failed
                        },
                    );
                }
            }
        }
    }

    pub(crate) fn apply_activity_event(&mut self, event: ActivityEvent) {
        match event {
            ActivityEvent::Started {
                id,
                parent_id,
                kind,
                status,
                metadata,
            } => {
                if !self.nodes.contains_key(&id) {
                    self.attach(&id, parent_id.as_ref());
                    self.expanded.insert(id.clone());
                }
                let (preview, preview_truncated) = self
                    .nodes
                    .get(&id)
                    .map(|n| (n.preview.clone(), n.preview_truncated))
                    .unwrap_or_default();
                self.nodes.insert(
                    id.clone(),
                    ActivityNode {
                        id: id.clone(),
                        parent_id,
                        kind,
                        status,
                        metadata,
                        preview,
                        preview_truncated,
                    },
                );
            }
            ActivityEvent::Delta { id, preview } => {
                if !self.nodes.contains_key(&id) {
                    self.attach(&id, None);
                    self.nodes.insert(
                        id.clone(),
                        ActivityNode {
                            id: id.clone(),
                            parent_id: None,
                            kind: ActivityKind::Diagnostic,
                            status: ActivityStatus::Running,
                            metadata: ActivityMetadata::new(id.as_str()),
                            preview: String::new(),
                            preview_truncated: false,
                        },
                    );
                }
                if let Some(node) = self.nodes.get_mut(&id) {
                    append_preview(node, &preview);
                }
            }
            ActivityEvent::Finished {
                id,
                status,
                metadata,
            } => {
                if !self.nodes.contains_key(&id) {
                    self.attach(&id, None);
                    self.nodes.insert(
                        id.clone(),
                        ActivityNode {
                            id: id.clone(),
                            parent_id: None,
                            kind: ActivityKind::Diagnostic,
                            status,
                            metadata: metadata
                                .unwrap_or_else(|| ActivityMetadata::new(id.as_str())),
                            preview: String::new(),
                            preview_truncated: false,
                        },
                    );
                } else if let Some(node) = self.nodes.get_mut(&id) {
                    node.status = status;
                    if let Some(metadata) = metadata {
                        node.metadata = metadata;
                    }
                }
                self.aggregate_parent_status(&id);
            }
        }
    }

    fn attach(&mut self, id: &ActivityId, parent: Option<&ActivityId>) {
        match parent {
            Some(parent) => {
                let children = self.children.entry(parent.clone()).or_default();
                if !children.contains(id) {
                    children.push(id.clone());
                }
            }
            None => {
                if !self.roots.contains(id) {
                    self.roots.push(id.clone());
                }
            }
        }
    }

    fn aggregate_parent_status(&mut self, id: &ActivityId) {
        let mut parent = self.nodes.get(id).and_then(|node| node.parent_id.clone());
        while let Some(parent_id) = parent {
            let statuses = self.children.get(&parent_id).cloned().unwrap_or_default();
            let failed = statuses.iter().any(|child| {
                self.nodes.get(child).map(|n| n.status) == Some(ActivityStatus::Failed)
            });
            if failed {
                if let Some(node) = self.nodes.get_mut(&parent_id) {
                    node.status = ActivityStatus::Failed;
                }
            }
            parent = self
                .nodes
                .get(&parent_id)
                .and_then(|node| node.parent_id.clone());
        }
    }

    fn push_transcript(&mut self, line: String) {
        self.transcript.push(sanitize_preview(&line));
        self.truncate_transcript();
    }

    fn append_assistant_delta(&mut self, text: &str) {
        let text = sanitize_preview(text);
        if let Some(last) = self.transcript.last_mut() {
            if last.starts_with("assistant: ") {
                last.push_str(&text);
                return;
            }
        }
        self.transcript.push(format!("assistant: {text}"));
        self.truncate_transcript();
    }

    fn reconcile_assistant_text(&mut self, text: &str) {
        let text = sanitize_preview(text);
        if text.is_empty() {
            return;
        }
        let final_line = format!("assistant: {text}");
        if let Some(last) = self.transcript.last_mut() {
            if last.starts_with("assistant: ") {
                let streamed = last.trim_start_matches("assistant: ");
                if text.starts_with(streamed) || !streamed.ends_with(&text) {
                    *last = final_line;
                }
                return;
            }
        }
        self.transcript.push(final_line);
        self.truncate_transcript();
    }

    fn upsert_tool_result_preview(
        &mut self,
        id: ActivityId,
        preview: &str,
        metadata: ActivityMetadata,
        status: ActivityStatus,
    ) {
        if !self.nodes.contains_key(&id) {
            self.attach(&id, None);
            self.nodes.insert(
                id.clone(),
                ActivityNode {
                    id: id.clone(),
                    parent_id: None,
                    kind: ActivityKind::Tool,
                    status,
                    metadata: metadata.clone(),
                    preview: String::new(),
                    preview_truncated: false,
                },
            );
        }
        if let Some(node) = self.nodes.get_mut(&id) {
            node.status = status;
            node.metadata = metadata;
            node.preview.clear();
            node.preview_truncated = false;
            append_preview(node, preview);
        }
    }

    fn truncate_transcript(&mut self) {
        if self.transcript.len() > MAX_TRANSCRIPT_LINES {
            let drain = self.transcript.len() - MAX_TRANSCRIPT_LINES;
            self.transcript.drain(0..drain);
        }
    }

    pub(crate) fn visible_nodes(&self) -> Vec<(usize, ActivityId)> {
        let mut out = Vec::new();
        for root in &self.roots {
            self.collect_visible(root, 0, &mut out);
        }
        out
    }

    fn collect_visible(&self, id: &ActivityId, depth: usize, out: &mut Vec<(usize, ActivityId)>) {
        out.push((depth, id.clone()));
        if self.expanded.contains(id) {
            if let Some(children) = self.children.get(id) {
                for child in children {
                    self.collect_visible(child, depth + 1, out);
                }
            }
        }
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

fn activity_detail_text(node: &ActivityNode) -> String {
    let mut text = format!(
        "{} {}\n{} {}\n{} {}\n{} {}",
        activity_status_mark(node.status),
        activity_status_label(node.status),
        "id:",
        node.id.as_str(),
        "type:",
        activity_kind_label(&node.kind),
        "label:",
        redact_sensitive_text(&node.metadata.label)
    );

    if let Some(detail) = &node.metadata.detail {
        text.push_str("\nsummary: ");
        text.push_str(&redact_sensitive_text(detail));
    }

    if !node.metadata.fields.is_empty() {
        text.push_str("\n\nMetadata");
        for (key, value) in &node.metadata.fields {
            text.push_str("\n  ");
            text.push_str(&display_metadata_key(key));
            text.push_str(": ");
            text.push_str(&redact_activity_metadata_value(key, value));
        }
    }

    if node.preview_truncated {
        text.push_str("\n\nPreview truncated: showing latest sanitized output only.");
    }
    if !node.preview.is_empty() {
        text.push_str("\n\nSanitized output preview\n");
        text.push_str(&node.preview);
    }
    text
}

pub(crate) fn activity_status_mark(status: ActivityStatus) -> &'static str {
    match status {
        ActivityStatus::Queued => "○",
        ActivityStatus::Running => "●",
        ActivityStatus::Success => "✓",
        ActivityStatus::Failed => "✗",
        ActivityStatus::Canceled => "⊘",
    }
}

fn activity_status_label(status: ActivityStatus) -> &'static str {
    match status {
        ActivityStatus::Queued => "QUEUED",
        ActivityStatus::Running => "RUNNING",
        ActivityStatus::Success => "SUCCESS",
        ActivityStatus::Failed => "FAILED",
        ActivityStatus::Canceled => "CANCELED",
    }
}

fn activity_kind_label(kind: &ActivityKind) -> &'static str {
    match kind {
        ActivityKind::Tool => "tool",
        ActivityKind::SubagentBatch => "subagent batch",
        ActivityKind::SubagentTask => "subagent task",
        ActivityKind::Assistant => "assistant",
        ActivityKind::Diagnostic => "diagnostic",
    }
}

pub(crate) fn compact_activity_metadata(fields: &[(String, String)], max_fields: usize) -> String {
    fields
        .iter()
        .take(max_fields)
        .map(|(key, value)| {
            format!(
                "{} {}",
                display_metadata_key(key),
                redact_activity_metadata_value(key, value)
            )
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn display_metadata_key(key: &str) -> String {
    match key {
        "exit_code" => "exit".to_string(),
        "output_lines" => "lines".to_string(),
        "edit_count" => "edits".to_string(),
        "matches_returned" => "matches".to_string(),
        other => other.replace('_', " "),
    }
}

fn redact_activity_metadata_value(key: &str, value: &str) -> String {
    if is_credential_like_key(key) {
        "<redacted>".to_string()
    } else {
        redact_sensitive_text(value)
    }
}

pub(crate) fn transcript_entry_parts(entry: &str) -> Option<(&'static str, &'static str, &str)> {
    if let Some(body) = entry.strip_prefix("you: ") {
        Some(("◇ You", "you", body))
    } else if let Some(body) = entry.strip_prefix("assistant: ") {
        Some(("✦ Assistant", "assistant", body))
    } else if let Some(body) = entry.strip_prefix("tool: ") {
        Some(("⚙ Tool", "tool", body))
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

fn transcript_entry_visual_text(entry: &str) -> String {
    let Some((label, kind, body)) = transcript_entry_parts(entry) else {
        return entry.to_string();
    };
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

fn append_preview(node: &mut ActivityNode, preview: &str) {
    node.preview.push_str(&sanitize_preview(preview));
    if node.kind == ActivityKind::Assistant {
        return;
    }
    if truncate_front(&mut node.preview, MAX_PREVIEW_CHARS) {
        node.preview_truncated = true;
    }
}

fn clamp_char_boundary(text: &str, index: usize) -> usize {
    let index = index.min(text.len());
    if text.is_char_boundary(index) {
        return index;
    }
    text.char_indices()
        .map(|(byte, _)| byte)
        .take_while(|byte| *byte < index)
        .last()
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy)]
struct PromptVisualRow {
    start: usize,
    end: usize,
    columns: usize,
}

fn prompt_input_visual_rows(input: &str, wrap_width: u16) -> usize {
    prompt_visual_row_ranges(input, wrap_width).len()
}

fn prompt_cursor_visual_position(input: &str, cursor: usize, wrap_width: u16) -> (usize, usize) {
    let cursor = clamp_char_boundary(input, cursor);
    let rows = prompt_visual_row_ranges(input, wrap_width);
    for (row_index, row) in rows.iter().enumerate() {
        if cursor >= row.start && cursor <= row.end {
            let column = display_width(&input[row.start..cursor]).min(row.columns);
            return (row_index, column);
        }
    }
    rows.last()
        .map(|row| (rows.len().saturating_sub(1), row.columns))
        .unwrap_or((0, 0))
}

fn prompt_byte_index_for_visual_position(
    input: &str,
    row: usize,
    column: usize,
    wrap_width: u16,
) -> usize {
    let rows = prompt_visual_row_ranges(input, wrap_width);
    let selected = rows
        .get(row)
        .or_else(|| rows.last())
        .copied()
        .unwrap_or(PromptVisualRow {
            start: 0,
            end: 0,
            columns: 0,
        });
    let target = column.min(selected.columns);
    if target == 0 {
        return selected.start;
    }
    let mut width = 0usize;
    for (offset, ch) in input[selected.start..selected.end].char_indices() {
        let next_width = width.saturating_add(char_display_width(ch));
        if next_width > target {
            return selected.start + offset;
        }
        width = next_width;
        if width == target {
            return selected.start + offset + ch.len_utf8();
        }
    }
    selected.end
}

fn prompt_visual_row_ranges(input: &str, wrap_width: u16) -> Vec<PromptVisualRow> {
    let wrap_width = usize::from(wrap_width.max(1));
    let mut rows = Vec::new();
    let mut line_start = 0usize;
    let mut saw_segment = false;
    for segment in input.split_inclusive('\n') {
        saw_segment = true;
        let line = segment.strip_suffix('\n').unwrap_or(segment);
        push_prompt_line_rows(
            input,
            line_start,
            line_start + line.len(),
            wrap_width,
            &mut rows,
        );
        line_start += segment.len();
        if segment.ends_with('\n') && line_start == input.len() {
            rows.push(PromptVisualRow {
                start: line_start,
                end: line_start,
                columns: 0,
            });
        }
    }
    if !saw_segment {
        rows.push(PromptVisualRow {
            start: 0,
            end: 0,
            columns: 0,
        });
    } else if line_start < input.len() {
        push_prompt_line_rows(input, line_start, input.len(), wrap_width, &mut rows);
    }
    rows
}

fn push_prompt_line_rows(
    input: &str,
    line_start: usize,
    line_end: usize,
    wrap_width: usize,
    rows: &mut Vec<PromptVisualRow>,
) {
    if line_start == line_end {
        rows.push(PromptVisualRow {
            start: line_start,
            end: line_end,
            columns: 0,
        });
        return;
    }

    let mut row_start = line_start;
    let mut row_width = 0usize;
    for (offset, ch) in input[line_start..line_end].char_indices() {
        let byte = line_start + offset;
        let ch_width = char_display_width(ch);
        if row_width > 0 && row_width.saturating_add(ch_width) > wrap_width {
            rows.push(PromptVisualRow {
                start: row_start,
                end: byte,
                columns: row_width,
            });
            row_start = byte;
            row_width = 0;
        }
        row_width = row_width.saturating_add(ch_width).min(wrap_width);
    }
    rows.push(PromptVisualRow {
        start: row_start,
        end: line_end,
        columns: row_width,
    });
}

fn ratatui_wrapped_visual_rows(text: &str, wrap_width: u16) -> usize {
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

fn wrapped_visual_rows(text: &str, wrap_width: u16) -> usize {
    if text.is_empty() {
        return 0;
    }
    let wrap_width = usize::from(wrap_width.max(1));
    text.split('\n')
        .map(|line| display_width(line).div_ceil(wrap_width).max(1))
        .sum()
}

fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

fn char_display_width(ch: char) -> usize {
    UnicodeWidthChar::width(ch).unwrap_or(0)
}

fn usize_to_u16_saturating(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

fn final_preview_detail(tool_name: &str) -> String {
    match tool_name {
        "bash" | "shell" => "bash preview: final output only".to_string(),
        _ => "final tool output preview".to_string(),
    }
}

fn truncate_front(text: &mut String, max: usize) -> bool {
    if text.len() <= max {
        return false;
    }
    let keep_from = text
        .char_indices()
        .map(|(i, _)| i)
        .find(|i| *i >= text.len() - max)
        .unwrap_or(text.len());
    text.replace_range(0..keep_from, "…");
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_expansion_and_duplicate_start_are_stable() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("tool-1");
        let start = ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("bash echo"),
        };
        state.apply_activity_event(start.clone());
        state.expanded.remove(&id);
        state.apply_activity_event(start);
        assert_eq!(state.roots, vec![id.clone()]);
        assert!(!state.expanded.contains(&id));
    }

    #[test]
    fn reset_for_new_session_clears_previous_session_display_state() {
        let mut state = MissionControlState {
            selected: 1,
            transcript_scroll: 3,
            context_usage: Some(ContextUsageState {
                current_tokens: 12,
                max_tokens: 34,
            }),
            activity_scroll: 4,
            detail_scroll: 5,
            status: "keep status".to_string(),
            focus_input: true,
            show_help: true,
            autocomplete: Some(AutocompleteState {
                candidates: vec![AutocompleteCandidate {
                    name: "new".to_string(),
                    description: "start a new session".to_string(),
                }],
                selected: 0,
                token_start: 0,
                token_end: 2,
                token: "/n".to_string(),
            }),
            autocomplete_dismissed_token: Some("/n".to_string()),
            ..Default::default()
        };
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "old prompt".to_string(),
        });
        let root = ActivityId::new("root");
        let child = ActivityId::new("child");
        state.apply_activity_event(ActivityEvent::Started {
            id: root.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("root"),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: child,
            parent_id: Some(root),
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("child"),
        });

        state.reset_for_new_session();

        assert!(state.nodes.is_empty());
        assert!(state.roots.is_empty());
        assert!(state.children.is_empty());
        assert!(state.expanded.is_empty());
        assert!(state.transcript.is_empty());
        assert!(state.context_usage.is_none());
        assert_eq!(state.selected_activity_text(), "No activity selected.");
        assert_eq!(state.selected, 0);
        assert_eq!(state.transcript_scroll, 0);
        assert_eq!(state.activity_scroll, 0);
        assert_eq!(state.detail_scroll, 0);
        assert!(!state.autocomplete_visible());
        assert!(state.autocomplete_dismissed_token.is_none());
        assert_eq!(state.status, "keep status");
        assert!(state.focus_input);
        assert!(state.show_help);
    }

    #[test]
    fn context_usage_event_updates_state_without_transcript_line() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 12345,
            max_tokens: 128000,
        });

        assert_eq!(
            state.context_usage,
            Some(ContextUsageState {
                current_tokens: 12345,
                max_tokens: 128000,
            })
        );
        assert!(state.transcript.is_empty());
    }

    #[test]
    fn namespaced_sequential_prompt_activity_ids_render_as_distinct_roots() {
        let mut state = MissionControlState::default();
        for id in ["run-1/turn-0/tool-0-read", "run-2/turn-0/tool-0-read"] {
            state.apply_activity_event(ActivityEvent::Started {
                id: ActivityId::new(id),
                parent_id: None,
                kind: ActivityKind::Tool,
                status: ActivityStatus::Running,
                metadata: ActivityMetadata::new("read"),
            });
        }

        assert_eq!(state.roots.len(), 2);
        assert_ne!(state.roots[0], state.roots[1]);
        assert_eq!(state.visible_nodes().len(), 2);
    }

    #[test]
    fn finish_before_start_creates_minimal_node() {
        let mut state = MissionControlState::default();
        state.apply_activity_event(ActivityEvent::Finished {
            id: ActivityId::new("late"),
            status: ActivityStatus::Success,
            metadata: None,
        });
        assert_eq!(state.roots.len(), 1);
    }

    #[test]
    fn preview_is_sanitized_and_bounded() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("n");
        state.apply_activity_event(ActivityEvent::Delta {
            id: id.clone(),
            preview:
                "\u{1b}[31msecret=abc123456789012345678901234 bearer sk-test123456789\u{1b}[0m"
                    .to_string(),
        });
        let preview = &state.nodes.get(&id).unwrap().preview;
        assert!(!preview.contains("\u{1b}"));
        assert!(preview.contains("secret=<redacted>"));
        assert!(preview.contains("bearer <redacted>"));
        state.apply_activity_event(ActivityEvent::Delta {
            id: id.clone(),
            preview: "x".repeat(5000),
        });
        assert!(state.nodes.get(&id).unwrap().preview.len() <= MAX_PREVIEW_CHARS + 3);
    }

    #[test]
    fn selected_activity_detail_uses_human_status_metadata_and_sanitized_preview() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("tool-1");
        let mut metadata = ActivityMetadata::new("bash cargo test");
        metadata.detail = Some("bash preview: final output only".to_string());
        metadata.fields = vec![
            ("exit_code".to_string(), "101".to_string()),
            ("output_lines".to_string(), "2".to_string()),
            ("api_key".to_string(), "sk-test123456789".to_string()),
        ];
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Failed,
            metadata,
        });
        state.apply_activity_event(ActivityEvent::Delta {
            id,
            preview: "Authorization: Bearer abcdefghijklmnop\nfailed".to_string(),
        });

        let detail = state.selected_activity_text();
        assert!(detail.contains("✗ FAILED"));
        assert!(detail.contains("type: tool"));
        assert!(detail.contains("summary: bash preview: final output only"));
        assert!(detail.contains("  exit: 101"));
        assert!(detail.contains("  lines: 2"));
        assert!(detail.contains("api key: <redacted>"));
        assert!(detail.contains("Authorization: <redacted>"));
        assert!(detail.contains("Sanitized output preview"));
    }

    #[test]
    fn compact_activity_metadata_uses_readable_labels_and_limits_fields() {
        let metadata = vec![
            ("exit_code".to_string(), "1".to_string()),
            ("output_lines".to_string(), "8".to_string()),
            ("timed_out".to_string(), "false".to_string()),
        ];

        assert_eq!(compact_activity_metadata(&metadata, 2), "exit 1 · lines 8");
    }

    #[test]
    fn assistant_activity_preview_is_not_truncated_in_detail_panel() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("assistant-1");
        let long_output = "x".repeat(MAX_PREVIEW_CHARS + 1000);
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Assistant,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("assistant"),
        });
        state.apply_activity_event(ActivityEvent::Delta {
            id: id.clone(),
            preview: long_output.clone(),
        });

        let detail = state.selected_activity_text();
        let node = state.nodes.get(&id).unwrap();
        assert_eq!(node.preview, long_output);
        assert!(detail.contains(&long_output));
        assert_eq!(
            state.detail_visual_rows(80),
            ratatui_wrapped_visual_rows(&detail, 80)
        );
        assert!(!node.preview_truncated);
        assert!(!detail.contains("preview truncated"));
    }

    #[test]
    fn preview_sanitization_reuses_shared_redaction_without_hiding_counts() {
        let sanitized = sanitize_preview(
            "\u{1b}[33mAuthorization: Bearer abcdefghijklmnop input_tokens=42 api_key='secret-value'\u{1b}[0m",
        );

        assert!(!sanitized.contains('\u{1b}'));
        assert!(sanitized.contains("Authorization: <redacted>"));
        assert!(sanitized.contains("input_tokens=42"));
        assert!(sanitized.contains("api_key=<redacted>"));
    }

    #[test]
    fn unicode_width_drives_wrapping_and_prompt_vertical_movement() {
        assert_eq!(wrapped_visual_rows("🙂🙂a", 4), 2);
        assert_eq!(wrapped_visual_rows("e\u{301}e", 2), 1);

        let mut state = MissionControlState {
            input: "a🙂b".to_string(),
            prompt_cursor: "a".len(),
            ..Default::default()
        };
        state.move_prompt_cursor_down(2, 3);
        assert_eq!(state.prompt_cursor, "a🙂b".len());
        assert!(state.input.is_char_boundary(state.prompt_cursor));
    }

    #[test]
    fn consecutive_assistant_deltas_append_to_one_transcript_message() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "Hel".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "lo".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: " world".to_string(),
        });

        assert_eq!(state.transcript, vec!["assistant: Hello world".to_string()]);
    }

    #[test]
    fn transcript_visual_text_adds_scannable_role_blocks() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "inspect\nthen summarize".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "I'll read.".to_string(),
        });

        assert_eq!(
            state.transcript_visual_text(),
            "◇ You\n  inspect\n  then summarize\n\n✦ Assistant\n  I'll read."
        );
    }

    #[test]
    fn user_prompt_starts_new_transcript_boundary_after_assistant_delta() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "First".to_string(),
        });
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "Next prompt".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "Second".to_string(),
        });

        assert_eq!(
            state.transcript,
            vec![
                "assistant: First".to_string(),
                "you: Next prompt".to_string(),
                "assistant: Second".to_string(),
            ]
        );
    }

    #[test]
    fn assistant_complete_reconciles_dropped_deltas_without_duplication() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "Hel".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "Hello world".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "Hello world".to_string(),
        });

        assert_eq!(state.transcript, vec!["assistant: Hello world".to_string()]);
    }

    #[test]
    fn tool_result_reconciles_final_preview_and_metadata_when_delta_dropped() {
        let call = crate::providers::ToolCall {
            id: "call_bash".to_string(),
            name: "bash".to_string(),
            arguments: serde_json::json!({"command":"printf hi", "timeout": 5}),
        };
        let result = crate::tools::ToolResult {
            tool_name: "bash".to_string(),
            success: true,
            content: "hi\n".to_string(),
            metadata: serde_json::json!({"exit_code":0,"timed_out":false}),
        };
        let summary = crate::output::tool_display_summary(&call, &result);
        let mut state = MissionControlState::default();
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("call_bash"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("bash printf hi"),
        });
        state.apply_output_event(&OutputEvent::ToolResult {
            call: Box::new(call),
            result: Box::new(result),
            summary: Box::new(summary),
        });

        let detail = state.selected_activity_text();
        assert!(detail.contains("✓ SUCCESS"));
        assert!(detail.contains("label: bash printf hi"));
        assert!(detail.contains("summary: bash preview: final output only"));
        assert!(detail.contains("exit: 0"));
        assert!(detail.contains("hi"));
    }

    #[test]
    fn prompt_cursor_toggle_only_blinks_when_prompt_focused_and_empty() {
        let mut state = MissionControlState {
            focus_input: true,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        state.toggle_prompt_cursor();
        assert!(!state.prompt_cursor_visible);
        state.toggle_prompt_cursor();
        assert!(state.prompt_cursor_visible);

        state.input = "hello".to_string();
        state.toggle_prompt_cursor();
        assert!(state.prompt_cursor_visible);

        state.focus_input = false;
        state.toggle_prompt_cursor();
        assert!(!state.prompt_cursor_visible);
    }

    #[test]
    fn prompt_text_keeps_non_empty_cursor_stable_across_blink_ticks() {
        let mut state = MissionControlState {
            input: "abcd".to_string(),
            focus_input: true,
            prompt_cursor_visible: true,
            prompt_cursor: 2,
            ..Default::default()
        };
        assert_eq!(state.prompt_text(), "ab▏cd");

        state.prompt_cursor_visible = false;
        assert_eq!(state.prompt_text(), "ab▏cd");
        assert_eq!(state.prompt_visual_rows(3), 2);

        state.input.clear();
        state.prompt_cursor = 0;
        assert_eq!(state.prompt_text(), " ");
        state.prompt_cursor_visible = true;
        assert_eq!(state.prompt_text(), "▏");
    }

    #[test]
    fn prompt_visible_rows_grow_to_five_and_then_tail_scroll() {
        let state = MissionControlState {
            input: "x".repeat(16),
            focus_input: true,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        assert_eq!(state.prompt_visual_rows(10), 2);
        assert_eq!(state.prompt_visible_rows(10), 2);
        assert_eq!(state.prompt_render_scroll(2, 10), 0);

        let state = MissionControlState {
            input: "x".repeat(64),
            focus_input: true,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        assert_eq!(state.prompt_visual_rows(10), 7);
        assert_eq!(state.prompt_visible_rows(10), MAX_PROMPT_VISIBLE_ROWS);
        assert_eq!(state.prompt_render_scroll(MAX_PROMPT_VISIBLE_ROWS, 10), 0);
    }

    #[test]
    fn prompt_left_right_move_by_char_boundaries() {
        let mut state = MissionControlState {
            input: "aé🙂".to_string(),
            prompt_cursor: "aé🙂".len(),
            ..Default::default()
        };

        state.move_prompt_cursor_left(3, 10);
        assert_eq!(state.prompt_cursor, "aé".len());
        state.move_prompt_cursor_left(3, 10);
        assert_eq!(state.prompt_cursor, "a".len());
        state.move_prompt_cursor_right(3, 10);
        assert_eq!(state.prompt_cursor, "aé".len());
        assert!(state.input.is_char_boundary(state.prompt_cursor));
    }

    #[test]
    fn prompt_insert_backspace_delete_at_cursor() {
        let mut state = MissionControlState {
            input: "ac🙂".to_string(),
            prompt_cursor: "a".len(),
            ..Default::default()
        };

        state.insert_prompt_char('é', 3, 10);
        assert_eq!(state.input, "aéc🙂");
        assert_eq!(state.prompt_cursor, "aé".len());
        state.delete_prompt_char(3, 10);
        assert_eq!(state.input, "aé🙂");
        state.backspace_prompt_char(3, 10);
        assert_eq!(state.input, "a🙂");
        assert_eq!(state.prompt_cursor, "a".len());
    }

    #[test]
    fn prompt_up_down_move_between_wrapped_rows_and_clamp_column() {
        let mut state = MissionControlState {
            input: "abcdefghijkl".to_string(),
            prompt_cursor: 2,
            ..Default::default()
        };

        state.move_prompt_cursor_down(2, 4);
        assert_eq!(state.prompt_cursor, 6);
        state.move_prompt_cursor_down(2, 4);
        assert_eq!(state.prompt_cursor, 10);
        state.move_prompt_cursor_down(2, 4);
        assert_eq!(state.prompt_cursor, 10);
        state.move_prompt_cursor_up(2, 4);
        assert_eq!(state.prompt_cursor, 6);
    }

    #[test]
    fn prompt_visual_rows_count_explicit_newlines_and_trailing_empty_row() {
        let state = MissionControlState {
            input: "ab\ncd\n".to_string(),
            focus_input: false,
            ..Default::default()
        };

        assert_eq!(state.prompt_visual_rows(10), 3);
        assert_eq!(state.prompt_visible_rows(10), 3);
    }

    #[test]
    fn prompt_cursor_auto_reveal_supports_explicit_newlines() {
        let mut state = MissionControlState {
            input: "a\nb\nc".to_string(),
            prompt_cursor: "a\nb\nc".len(),
            ..Default::default()
        };

        state.ensure_prompt_cursor_visible(2, 10);
        assert_eq!(state.prompt_scroll, 1);
    }

    #[test]
    fn prompt_manual_scroll_clamps_without_changing_cursor_or_input() {
        let mut state = MissionControlState {
            input: "x".repeat(20),
            prompt_cursor: 2,
            ..Default::default()
        };

        assert!(state.scroll_prompt_down_by(10, 2, 4));
        assert_eq!(state.prompt_scroll, 3);
        assert_eq!(state.prompt_cursor, 2);
        assert_eq!(state.input, "x".repeat(20));
        assert!(!state.scroll_prompt_down_by(10, 2, 4));
        assert!(state.scroll_prompt_up_by(10, 2, 4));
        assert_eq!(state.prompt_scroll, 0);
    }

    #[test]
    fn prompt_cursor_auto_reveal_scrolls_above_and_below_fold() {
        let mut state = MissionControlState {
            input: "x".repeat(20),
            prompt_cursor: 0,
            prompt_scroll: 3,
            ..Default::default()
        };

        state.ensure_prompt_cursor_visible(2, 4);
        assert_eq!(state.prompt_scroll, 0);
        state.prompt_cursor = 18;
        state.ensure_prompt_cursor_visible(2, 4);
        assert_eq!(state.prompt_scroll, 3);
    }

    #[test]
    fn prompt_submit_or_clear_resets_display_only_editor_state() {
        let mut state = MissionControlState {
            input: "hello".to_string(),
            prompt_cursor: 3,
            prompt_scroll: 2,
            prompt_target_column: Some(1),
            ..Default::default()
        };
        assert_eq!(state.take_prompt_for_submit(), "hello");
        assert_eq!(state.prompt_cursor, 0);
        assert_eq!(state.prompt_scroll, 0);
        assert_eq!(state.prompt_target_column, None);

        state.input = "again".to_string();
        state.prompt_cursor = 4;
        state.prompt_scroll = 1;
        state.prompt_target_column = Some(2);
        state.clear_prompt_input();
        assert!(state.input.is_empty());
        assert_eq!(state.prompt_cursor, 0);
        assert_eq!(state.prompt_scroll, 0);
        assert_eq!(state.prompt_target_column, None);
    }

    #[test]
    fn transcript_render_scroll_tails_overflow_and_supports_manual_scrollback() {
        let mut state = MissionControlState::default();
        for line in 0..10 {
            state.push_transcript(format!("line {line}"));
        }

        let expected_overflow =
            usize_to_u16_saturating(state.transcript_visual_rows(80).saturating_sub(4));

        assert_eq!(state.transcript_render_scroll(4, 80), expected_overflow);

        assert!(state.scroll_transcript_mouse_up(4, 80));
        assert_eq!(state.transcript_scroll, MOUSE_WHEEL_SCROLL_ROWS);
        assert_eq!(
            state.transcript_render_scroll(4, 80),
            expected_overflow.saturating_sub(MOUSE_WHEEL_SCROLL_ROWS)
        );

        assert!(state.scroll_transcript_mouse_down(4, 80));
        assert_eq!(state.transcript_scroll, 0);
        assert_eq!(state.transcript_render_scroll(4, 80), expected_overflow);
    }

    #[test]
    fn transcript_render_scroll_counts_wrapped_visual_rows() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "abcdefghijabcdefghijabcdefghijabcdefghij".to_string(),
        });

        let visual_rows = state.transcript_visual_rows(10);
        let initial_scroll = state.transcript_render_scroll(3, 10);
        assert!(visual_rows > 5);
        assert!(initial_scroll > 0);

        assert!(state.scroll_transcript_mouse_up(3, 10));
        assert!(state.transcript_render_scroll(3, 10) < initial_scroll);
    }

    #[test]
    fn transcript_render_scroll_counts_word_wrapped_rows() {
        let state = MissionControlState {
            transcript: vec![
                "assistant: alpha beta gamma delta epsilon zeta eta theta iota SENTINEL"
                    .to_string(),
            ],
            ..Default::default()
        };

        let raw_rows = wrapped_visual_rows(&state.transcript.join("\n"), 18);
        let display_rows = state.transcript_visual_rows(18);
        let expected_overflow = usize_to_u16_saturating(display_rows.saturating_sub(3));

        assert_eq!(raw_rows, 4);
        assert!(display_rows > raw_rows);
        assert_eq!(state.transcript_scroll_overflow(3, 18), expected_overflow);
        assert_eq!(state.transcript_render_scroll(3, 18), expected_overflow);
    }

    #[test]
    fn transcript_mouse_scroll_clamps_stored_scroll_and_reports_boundaries() {
        let mut state = MissionControlState::default();
        for line in 0..6 {
            state.push_transcript(format!("line {line}"));
        }

        let expected_overflow =
            usize_to_u16_saturating(state.transcript_visual_rows(80).saturating_sub(4));
        assert_eq!(state.transcript_scroll_overflow(4, 80), expected_overflow);

        while state.scroll_transcript_mouse_up(4, 80) {}
        assert_eq!(state.transcript_scroll, expected_overflow);
        assert!(!state.scroll_transcript_mouse_up(4, 80));
        assert_eq!(state.transcript_scroll, expected_overflow);

        while state.scroll_transcript_mouse_down(4, 80) {}
        assert_eq!(state.transcript_scroll, 0);
        assert!(!state.scroll_transcript_mouse_down(4, 80));
    }

    #[test]
    fn detail_mouse_scroll_clamps_to_wrapped_overflow() {
        let mut state = MissionControlState::default();
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("tool-1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("long detail"),
        });
        state.apply_activity_event(ActivityEvent::Delta {
            id: ActivityId::new("tool-1"),
            preview: "abcdefghijabcdefghij".to_string(),
        });

        let overflow = state.detail_scroll_overflow(3, 10);
        assert!(overflow >= MOUSE_WHEEL_SCROLL_ROWS);
        assert!(state.scroll_detail_mouse_down(3, 10));
        assert_eq!(state.detail_scroll, MOUSE_WHEEL_SCROLL_ROWS);
        while state.scroll_detail_mouse_down(3, 10) {}
        assert_eq!(state.detail_scroll, overflow);
        assert!(!state.scroll_detail_mouse_down(3, 10));
        assert_eq!(state.detail_render_scroll(3, 10), overflow);
        assert!(state.scroll_detail_mouse_up(3, 10));
    }

    #[test]
    fn keyboard_detail_scroll_keeps_five_row_step_and_render_clamps() {
        let mut state = MissionControlState::default();
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("tool-1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("detail"),
        });

        state.scroll_detail_down();
        assert_eq!(state.detail_scroll, KEYBOARD_DETAIL_SCROLL_ROWS);
        assert_eq!(state.detail_render_scroll(20, 80), 0);
        state.scroll_detail_up();
        assert_eq!(state.detail_scroll, 0);
    }

    #[test]
    fn selected_activity_text_uses_namespaced_tool_result_id() {
        let mut state = MissionControlState::default();
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("run-1/call_bash"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("bash old"),
        });
        state.apply_output_event(&OutputEvent::ToolResult {
            call: Box::new(crate::providers::ToolCall {
                id: "run-1/call_bash".to_string(),
                name: "bash".to_string(),
                arguments: serde_json::json!({"command":"printf hi"}),
            }),
            result: Box::new(crate::tools::ToolResult {
                tool_name: "bash".to_string(),
                success: true,
                content: "hi\n".to_string(),
                metadata: serde_json::json!({"exit_code":0}),
            }),
            summary: Box::new(crate::output::ToolDisplaySummary {
                tool_name: "bash".to_string(),
                status: crate::output::ToolStatus::Success,
                unicode_mark: "✓",
                ascii_mark: "OK",
                label: "bash printf hi".to_string(),
                metadata: vec![("exit_code".to_string(), "0".to_string())],
            }),
        });

        let detail = state.selected_activity_text();
        assert!(detail.contains("id: run-1/call_bash"));
        assert!(detail.contains("✓ SUCCESS"));
        assert!(detail.contains("label: bash printf hi"));
        assert!(detail.contains("hi"));
    }

    #[test]
    fn dropped_pre_tool_delta_complete_preserves_readable_ordering() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "inspect".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "I'll read.".to_string(),
        });
        state.apply_output_event(&OutputEvent::ToolResult {
            call: Box::new(crate::providers::ToolCall {
                id: "call_read".to_string(),
                name: "read".to_string(),
                arguments: serde_json::json!({"path":"file.txt"}),
            }),
            result: Box::new(crate::tools::ToolResult {
                tool_name: "read".to_string(),
                success: true,
                content: "file contents".to_string(),
                metadata: serde_json::json!({}),
            }),
            summary: Box::new(crate::output::ToolDisplaySummary {
                tool_name: "read".to_string(),
                status: crate::output::ToolStatus::Success,
                unicode_mark: "✓",
                ascii_mark: "OK",
                label: "read file.txt".to_string(),
                metadata: vec![],
            }),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "Done.".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "Done.".to_string(),
        });

        assert_eq!(
            state.transcript,
            vec![
                "you: inspect".to_string(),
                "assistant: I'll read.".to_string(),
                "tool: read file.txt".to_string(),
                "assistant: Done.".to_string(),
            ]
        );
    }

    #[test]
    fn interleaved_assistant_tool_assistant_ordering_is_readable() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "inspect".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "I'll read.".to_string(),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("call_read"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("read file.txt"),
        });
        state.apply_activity_event(ActivityEvent::Finished {
            id: ActivityId::new("call_read"),
            status: ActivityStatus::Success,
            metadata: None,
        });
        state.apply_output_event(&OutputEvent::ToolResult {
            call: Box::new(crate::providers::ToolCall {
                id: "call_read".to_string(),
                name: "read".to_string(),
                arguments: serde_json::json!({"path":"file.txt"}),
            }),
            result: Box::new(crate::tools::ToolResult {
                tool_name: "read".to_string(),
                success: true,
                content: "file contents".to_string(),
                metadata: serde_json::json!({}),
            }),
            summary: Box::new(crate::output::ToolDisplaySummary {
                tool_name: "read".to_string(),
                status: crate::output::ToolStatus::Success,
                unicode_mark: "✓",
                ascii_mark: "OK",
                label: "read file.txt".to_string(),
                metadata: vec![],
            }),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "Done.".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "Done.".to_string(),
        });

        assert_eq!(
            state.transcript,
            vec![
                "you: inspect".to_string(),
                "assistant: I'll read.".to_string(),
                "tool: read file.txt".to_string(),
                "assistant: Done.".to_string(),
            ]
        );
    }

    fn autocomplete_candidates() -> Vec<AutocompleteCandidate> {
        vec![
            AutocompleteCandidate {
                name: "model".to_string(),
                description: "show or change model".to_string(),
            },
            AutocompleteCandidate {
                name: "login".to_string(),
                description: "auth".to_string(),
            },
            AutocompleteCandidate {
                name: "logout".to_string(),
                description: "auth".to_string(),
            },
        ]
    }

    #[test]
    fn autocomplete_filters_prefix_for_first_slash_token() {
        let mut state = MissionControlState {
            input: "/mo".to_string(),
            prompt_cursor: 3,
            ..Default::default()
        };
        state.recompute_autocomplete(&autocomplete_candidates());
        let autocomplete = state.autocomplete.as_ref().unwrap();
        assert_eq!(autocomplete.token_start, 0);
        assert_eq!(autocomplete.token_end, 3);
        assert_eq!(autocomplete.candidates.len(), 1);
        assert_eq!(autocomplete.candidates[0].name, "model");
    }

    #[test]
    fn autocomplete_hides_at_first_whitespace_delimiter_but_shows_at_token_eof() {
        let candidates = autocomplete_candidates();
        let input = "/mo extra";
        let mut state = MissionControlState {
            input: input.to_string(),
            prompt_cursor: "/mo".len(),
            ..Default::default()
        };
        state.recompute_autocomplete(&candidates);
        assert!(state.autocomplete.is_none());

        state.input = "/mo".to_string();
        state.prompt_cursor = state.input.len();
        state.recompute_autocomplete(&candidates);
        assert!(state.autocomplete_visible());
    }

    #[test]
    fn autocomplete_hides_for_non_slash_leading_space_later_token_no_matches_and_dismissed() {
        let candidates = autocomplete_candidates();
        for input in ["mo", " /mo", "/mo extra"] {
            let mut state = MissionControlState {
                input: input.to_string(),
                prompt_cursor: input.len(),
                ..Default::default()
            };
            state.recompute_autocomplete(&candidates);
            assert!(state.autocomplete.is_none(), "input should hide: {input}");
        }

        let mut state = MissionControlState {
            input: "/zz".to_string(),
            prompt_cursor: 3,
            ..Default::default()
        };
        state.recompute_autocomplete(&candidates);
        assert!(state.autocomplete.is_none());

        let mut state = MissionControlState {
            input: "/lo".to_string(),
            prompt_cursor: 3,
            ..Default::default()
        };
        state.recompute_autocomplete(&candidates);
        assert!(state.autocomplete_visible());
        state.dismiss_autocomplete_for_current_token();
        state.recompute_autocomplete(&candidates);
        assert!(state.autocomplete.is_none());
    }

    #[test]
    fn autocomplete_accept_replaces_token_byte_safely_and_preserves_surrounding_text() {
        let mut state = MissionControlState {
            input: "/mo café".to_string(),
            prompt_cursor: 2,
            ..Default::default()
        };
        state.recompute_autocomplete(&autocomplete_candidates());
        assert!(state.accept_autocomplete(1, 80));
        assert_eq!(state.input, "/model café");
        assert_eq!(state.prompt_cursor, "/model".len());
        assert!(state.autocomplete.is_none());
    }

    #[test]
    fn autocomplete_selection_clamps_or_resets_after_filtering_changes() {
        let candidates = autocomplete_candidates();
        let mut state = MissionControlState {
            input: "/lo".to_string(),
            prompt_cursor: 3,
            ..Default::default()
        };
        state.recompute_autocomplete(&candidates);
        state.move_autocomplete_selection_down();
        assert_eq!(state.autocomplete.as_ref().unwrap().selected, 1);

        state.input = "/logi".to_string();
        state.prompt_cursor = 5;
        state.recompute_autocomplete(&candidates);
        let autocomplete = state.autocomplete.as_ref().unwrap();
        assert_eq!(autocomplete.candidates.len(), 1);
        assert_eq!(autocomplete.candidates[0].name, "login");
        assert_eq!(autocomplete.selected, 0);
    }

    #[test]
    fn autocomplete_clears_on_prompt_clear_and_submit() {
        let candidates = autocomplete_candidates();
        let mut state = MissionControlState {
            input: "/mo".to_string(),
            prompt_cursor: 3,
            ..Default::default()
        };
        state.recompute_autocomplete(&candidates);
        assert!(state.autocomplete_visible());
        state.clear_prompt_input();
        assert!(state.autocomplete.is_none());

        state.input = "/mo".to_string();
        state.prompt_cursor = 3;
        state.recompute_autocomplete(&candidates);
        assert!(state.autocomplete_visible());
        assert_eq!(state.take_prompt_for_submit(), "/mo");
        assert!(state.autocomplete.is_none());
    }
}
