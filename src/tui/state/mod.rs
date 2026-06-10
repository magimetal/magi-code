use super::{
    activity::{self, ActivityNode},
    input::{
        autocomplete,
        selection::{ActiveSelection, TextPosition},
    },
    prompt,
    toast::{COPIED_TO_CLIPBOARD, ToastSeverity, ToastState},
    transcript,
};
#[cfg(test)]
use crate::output::ActivityEvent;
use crate::output::{
    ActivityId, ActivityKind, ActivityMetadata, ActivityStatus, ContextUsageSource, OutputEvent,
    pending_tool_display_summary,
};
use crate::rendering::{DisplayLine, RenderInputKind, render};
use crate::tool_display::format_tool_activity_detail_block;
use crate::tui::{PADDED_INLINE_SEPARATOR, layout::TuiPane, normalize_inline_separators};
use crate::update_check::UpdateCheckResult;
#[cfg(test)]
use ratatui::text::Line;
use std::cell::{Ref, RefCell};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

pub(crate) use super::activity::{activity_status_mark, compact_activity_metadata};
pub(crate) use super::transcript::{TranscriptRenderCache, transcript_entry_parts};
#[cfg(test)]
use super::transcript::{ratatui_wrapped_visual_rows, sanitize_preview};
pub(crate) use super::transcript_cards::TranscriptActivityLink;
pub(crate) const MOUSE_WHEEL_SCROLL_ROWS: u16 = 3;
pub(crate) use super::input::autocomplete::{
    AutocompleteCandidate, AutocompleteKind, AutocompleteState,
};
#[cfg(test)]
pub(crate) const MAX_PROMPT_VISIBLE_ROWS: u16 = prompt::MAX_PROMPT_VISIBLE_ROWS;
pub(crate) const PROMPT_CURSOR_GLYPH: char = prompt::PROMPT_CURSOR_GLYPH;

pub(crate) use activity_state::{ActivityCompletionTrigger, ActivityMovementTrigger};
mod activity_state;
mod git_state;
mod modal;
mod primary_agent_state;
mod prompt_state;
mod transcript_state;

use activity_state::ActiveSubagentTranscript;
pub(crate) use activity_state::ActiveToolTranscript;
pub(crate) use git_state::{GitChangedFile, GitPaneState, GitPaneStatus, RightColumnTab};
use modal::ModalState;
pub(crate) use modal::{
    AuthPickerMode, CustomProviderSetupStep, LoginProviderEntry, PreviewMessage,
    SessionPickerFocus, SessionPickerRow, SessionPickerState, SessionPreview,
    SessionPreviewPartial, SessionPreviewState, SkillToggleRow,
};
#[cfg(test)]
pub(crate) use modal::{LoginPickerState, ModelPickerState, SkillsModalState};
pub(crate) use primary_agent_state::PrimaryAgentEntry;
pub(crate) use prompt_state::RunningPromptState;
#[cfg(test)]
pub(crate) use prompt_state::RunningPromptStatus;
pub(crate) use transcript_state::ContextUsageState;
#[cfg(test)]
use transcript_state::transcript_tool_metadata_part;
use transcript_state::{
    is_transient_status_error, merge_context_usage, transcript_tool_metadata, transcript_tool_row,
};

pub(crate) const MAX_AUTOCOMPLETE_VISIBLE_ROWS: usize = 6;
#[cfg(test)]
const KEYBOARD_DETAIL_SCROLL_ROWS: u16 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum TuiFocusPane {
    Transcript,
    ActivityTree,
    ActivityDetail,
    #[default]
    Prompt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum TuiLayoutMode {
    #[default]
    TranscriptFocused,
    ActivityFocused,
}

#[derive(Debug, Default)]
pub(crate) struct ActivityRenderCache {
    visible_nodes: Option<Vec<(usize, ActivityId)>>,
    selected_detail: Option<ActivityDetailCache>,
}

#[derive(Debug, Clone)]
struct ActivityDetailCache {
    id: Option<ActivityId>,
    text: String,
    display_lines: Vec<DisplayLine>,
    visual_rows: HashMap<u16, usize>,
}

impl ActivityRenderCache {
    fn clear(&mut self) {
        self.visible_nodes = None;
        self.selected_detail = None;
    }

    fn invalidate_visible_nodes(&mut self) {
        self.visible_nodes = None;
    }

    fn invalidate_selected_detail(&mut self) {
        self.selected_detail = None;
    }
}

#[derive(Debug, Default)]
pub(crate) struct MissionControlState {
    pub(crate) layout_mode: TuiLayoutMode,
    pub(crate) nodes: HashMap<ActivityId, ActivityNode>,
    pub(crate) roots: Vec<ActivityId>,
    pub(crate) children: HashMap<ActivityId, Vec<ActivityId>>,
    pub(crate) expanded: HashSet<ActivityId>,
    pub(crate) transcript: Vec<String>,
    pub(crate) transcript_activity_links: HashMap<usize, TranscriptActivityLink>,
    pub(super) transcript_cache: RefCell<TranscriptRenderCache>,
    pub(super) activity_render_cache: RefCell<ActivityRenderCache>,
    pub(crate) right_column_tab: RightColumnTab,
    pub(crate) git_pane: GitPaneState,
    pub(crate) active_tool_transcripts: HashMap<ActivityId, ActiveToolTranscript>,
    pub(crate) assistant_streaming: bool,
    pub(crate) active_assistant_text: String,
    pub(crate) active_thinking_text: String,
    pub(crate) active_thinking_transcript_index: Option<usize>,
    pub(crate) assistant_reveal_transcript_baseline: Option<usize>,
    pub(crate) assistant_reveal_final_answer_seen: bool,
    pub(crate) context_usage: Option<ContextUsageState>,
    pub(crate) selected: usize,
    pub(crate) input: String,
    pub(crate) focus_pane: TuiFocusPane,
    pub(crate) last_standalone_ctrl: Option<Instant>,
    pub(crate) ignore_next_standalone_ctrl_release: bool,
    pub(crate) prompt_cursor_visible: bool,
    pub(crate) prompt_cursor: usize,
    pub(crate) prompt_scroll: usize,
    pub(crate) prompt_target_column: Option<usize>,
    pub(crate) transcript_scroll: usize,
    pub(crate) activity_scroll: usize,
    pub(crate) activity_follow_tail: bool,
    pub(crate) detail_scroll: usize,
    pub(crate) help_scroll: usize,
    pub(crate) status: String,
    pub(crate) update_notice: Option<String>,
    pub(crate) footer_session: String,
    pub(crate) footer_session_id: Option<String>,
    pub(crate) footer_cwd: String,
    pub(crate) footer_git_branch: Option<String>,
    pub(crate) provider: String,
    pub(crate) model: String,
    pub(crate) provider_ready: bool,
    pub(crate) thinking_level: crate::thinking::ThinkingLevel,
    pub(crate) effective_thinking_level: crate::thinking::ThinkingLevel,
    pub(crate) supports_reasoning_effort: bool,
    pub(crate) thinking_levels: Vec<crate::thinking::ThinkingLevel>,
    pub(crate) running_prompt: Option<RunningPromptState>,
    pub(crate) show_help: bool,
    pub(crate) autocomplete: Option<AutocompleteState>,
    pub(crate) autocomplete_dismissed_token: Option<String>,
    pub(crate) selection: Option<ActiveSelection>,
    pub(crate) toast: Option<ToastState>,
    pub(crate) modals: ModalState,
    pub(crate) primary_agents: Vec<PrimaryAgentEntry>,
    pub(crate) selected_primary_agent: Option<usize>,
}

impl MissionControlState {
    pub(crate) fn refresh_thinking_levels(&mut self, selected: crate::thinking::ThinkingLevel) {
        self.thinking_level = selected;
        self.thinking_levels =
            crate::thinking::available_thinking_levels_for_support(self.supports_reasoning_effort);
        self.effective_thinking_level = crate::thinking::resolve_thinking_level_for_support(
            self.supports_reasoning_effort,
            selected,
        );
    }

    pub(crate) fn next_thinking_level(&self) -> Option<crate::thinking::ThinkingLevel> {
        crate::thinking::next_thinking_level_for_support(
            self.supports_reasoning_effort,
            self.thinking_level,
        )
    }

    pub(crate) fn thinking_label(&self) -> &'static str {
        self.effective_thinking_level.label()
    }

    pub(crate) fn focus_activity_layout(&mut self) {
        self.layout_mode = TuiLayoutMode::ActivityFocused;
    }

    pub(crate) fn focus_transcript_layout(&mut self) {
        self.layout_mode = TuiLayoutMode::TranscriptFocused;
    }

    pub(crate) fn is_prompt_focused(&self) -> bool {
        self.focus_pane == TuiFocusPane::Prompt
    }

    pub(crate) fn is_transcript_focused(&self) -> bool {
        self.focus_pane == TuiFocusPane::Transcript
    }

    pub(crate) fn is_activity_tree_focused(&self) -> bool {
        self.focus_pane == TuiFocusPane::ActivityTree
    }

    pub(crate) fn is_activity_detail_focused(&self) -> bool {
        self.focus_pane == TuiFocusPane::ActivityDetail
    }

    pub(crate) fn right_column_tab(&self) -> RightColumnTab {
        self.right_column_tab
    }

    pub(crate) fn set_right_column_tab(&mut self, tab: RightColumnTab) -> bool {
        let changed = self.right_column_tab != tab;
        self.right_column_tab = tab;
        changed
    }

    pub(crate) fn cycle_right_column_tab(&mut self) -> RightColumnTab {
        self.right_column_tab = self.right_column_tab.next();
        self.right_column_tab
    }

    pub(crate) fn git_changed_count(&self) -> usize {
        self.git_pane.changed_count()
    }

    pub(crate) fn clear_git_pane(&mut self) {
        self.git_pane.clear();
    }

    pub(crate) fn replace_git_status(&mut self, status: GitPaneStatus, rows: Vec<GitChangedFile>) {
        self.git_pane.replace_status(status, rows);
    }

    pub(crate) fn replace_git_diff_text(&mut self, text: String) {
        self.git_pane.replace_diff_text(text);
    }

    pub(crate) fn selected_git_file(&self) -> Option<&GitChangedFile> {
        self.git_pane.selected_file()
    }

    pub(crate) fn select_previous_git_file(&mut self) -> bool {
        self.git_pane.select_previous()
    }

    pub(crate) fn select_next_git_file(&mut self) -> bool {
        self.git_pane.select_next()
    }

    pub(crate) fn click_git_file_row(&mut self, row: u16, visible_rows: u16) -> bool {
        self.git_pane.click_visible_row(row, visible_rows)
    }

    pub(crate) fn scroll_git_files_up_by(&mut self, rows: u16, visible_rows: u16) -> bool {
        self.git_pane.scroll_files_up_by(rows, visible_rows)
    }

    pub(crate) fn scroll_git_files_down_by(&mut self, rows: u16, visible_rows: u16) -> bool {
        self.git_pane.scroll_files_down_by(rows, visible_rows)
    }

    pub(crate) fn scroll_git_diff_up_by(
        &mut self,
        rows: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        self.git_pane
            .scroll_diff_up_by(rows, visible_rows, wrap_width)
    }

    pub(crate) fn scroll_git_diff_down_by(
        &mut self,
        rows: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        self.git_pane
            .scroll_diff_down_by(rows, visible_rows, wrap_width)
    }

    pub(crate) fn focus_prompt(&mut self) {
        self.focus_pane = TuiFocusPane::Prompt;
        self.prompt_cursor_visible = true;
    }

    pub(crate) fn focus_activity_tree(&mut self) {
        self.focus_pane = TuiFocusPane::ActivityTree;
        self.prompt_cursor_visible = false;
    }

    pub(crate) fn focus_activity_detail(&mut self) {
        self.focus_pane = TuiFocusPane::ActivityDetail;
        self.prompt_cursor_visible = false;
    }

    pub(crate) fn clear_pending_standalone_ctrl(&mut self) {
        self.last_standalone_ctrl = None;
        self.ignore_next_standalone_ctrl_release = false;
    }

    pub(crate) fn arm_standalone_ctrl(&mut self, now: Instant) {
        self.last_standalone_ctrl = Some(now);
    }

    pub(crate) fn suppress_next_standalone_ctrl_release(&mut self) {
        self.ignore_next_standalone_ctrl_release = true;
    }

    pub(crate) fn take_suppressed_standalone_ctrl_release(&mut self) -> bool {
        let suppressed = self.ignore_next_standalone_ctrl_release;
        self.ignore_next_standalone_ctrl_release = false;
        suppressed
    }

    pub(crate) fn invalidate_transcript_cache(&self) {
        self.transcript_cache.borrow_mut().clear();
    }

    fn invalidate_transcript_visual_projection_cache(&self) {
        self.transcript_cache.borrow_mut().clear_visual_projection();
    }

    fn invalidate_transcript_entry_cache(&self, entry_index: usize) {
        self.transcript_cache.borrow_mut().evict_card(entry_index);
    }

    fn invalidate_transcript_entries_cache(&self, entry_indices: impl IntoIterator<Item = usize>) {
        self.transcript_cache
            .borrow_mut()
            .evict_cards(entry_indices);
    }

    fn invalidate_transcript_append_cache(&self, drained: usize) {
        if drained > 0 {
            self.invalidate_transcript_cache();
        } else {
            self.invalidate_transcript_visual_projection_cache();
        }
    }

    fn invalidate_transcript_changed_entry_cache(
        &self,
        drained: usize,
        entry_index: Option<usize>,
    ) {
        if drained > 0 {
            self.invalidate_transcript_cache();
        } else if let Some(entry_index) = entry_index {
            self.invalidate_transcript_entry_cache(entry_index);
        } else {
            self.invalidate_transcript_visual_projection_cache();
        }
    }

    #[cfg(test)]
    pub(crate) fn cached_transcript_lines(&self, width: u16) -> Vec<Line<'static>> {
        let selection_active = self
            .selection
            .as_ref()
            .is_some_and(|selection| selection.pane == TuiPane::Transcript);
        if selection_active {
            return super::render::transcript::uncached_transcript_lines(self, width);
        }
        super::transcript_cards::cached_visual_lines_ref(self, width)
            .iter()
            .map(|line| line.line.clone())
            .collect()
    }

    pub(crate) fn visible_transcript_lines(
        &self,
        width: u16,
        visible_rows: u16,
    ) -> super::transcript_cards::VisibleTranscriptLines {
        let selection_active = self
            .selection
            .as_ref()
            .is_some_and(|selection| selection.pane == TuiPane::Transcript);
        if !selection_active {
            if self.transcript_scroll == 0 {
                return super::transcript_cards::visible_tail_lines(self, width, visible_rows);
            }
            return super::transcript_cards::visible_scrollback_lines(
                self,
                width,
                visible_rows,
                self.transcript_scroll,
            );
        }

        let render_scroll = self.transcript_render_scroll(visible_rows, width);
        super::transcript_cards::visible_uncached_lines(self, width, render_scroll, visible_rows)
    }

    pub(crate) fn update_context_window(&mut self, max_tokens: usize) {
        let current_tokens = self
            .context_usage
            .map(|usage| usage.current_tokens)
            .unwrap_or(0);
        let reasoning_tokens = self.context_usage.and_then(|usage| usage.reasoning_tokens);
        let source = self
            .context_usage
            .map(|usage| usage.source)
            .unwrap_or(ContextUsageSource::FallbackEstimate);
        let request_sequence = self
            .context_usage
            .map(|usage| usage.request_sequence)
            .unwrap_or(0);
        self.context_usage = Some(ContextUsageState {
            current_tokens,
            max_tokens,
            reasoning_tokens,
            source,
            request_sequence,
        });
    }

    pub(crate) fn invalidate_activity_render_cache(&self) {
        self.activity_render_cache.borrow_mut().clear();
    }

    pub(crate) fn invalidate_activity_visible_nodes_cache(&self) {
        self.activity_render_cache
            .borrow_mut()
            .invalidate_visible_nodes();
    }

    pub(crate) fn invalidate_selected_activity_detail_cache(&self) {
        self.activity_render_cache
            .borrow_mut()
            .invalidate_selected_detail();
    }

    #[cfg(test)]
    pub(crate) fn selected_activity_text(&self) -> String {
        self.ensure_selected_activity_detail_cache();
        self.activity_render_cache
            .borrow()
            .selected_detail
            .as_ref()
            .map(|detail| detail.text.clone())
            .unwrap_or_else(|| no_activity_selected_text().to_string())
    }

    pub(crate) fn selected_activity_display_lines(&self) -> Vec<DisplayLine> {
        self.ensure_selected_activity_detail_cache();
        self.activity_render_cache
            .borrow()
            .selected_detail
            .as_ref()
            .map(|detail| detail.display_lines.clone())
            .unwrap_or_else(|| render_activity_detail_display_lines(no_activity_selected_text()))
    }

    fn ensure_selected_activity_detail_cache(&self) {
        let selected_id = self.selected_activity_id();
        if self
            .activity_render_cache
            .borrow()
            .selected_detail
            .as_ref()
            .is_some_and(|detail| detail.id == selected_id)
        {
            return;
        }

        let text = selected_id
            .as_ref()
            .and_then(|id| self.nodes.get(id))
            .map(activity::activity_detail_text)
            .unwrap_or_else(|| no_activity_selected_text().to_string());
        let display_lines = render_activity_detail_display_lines(&text);
        self.activity_render_cache.borrow_mut().selected_detail = Some(ActivityDetailCache {
            id: selected_id,
            text,
            display_lines,
            visual_rows: HashMap::new(),
        });
    }

    pub(crate) fn start_selection(&mut self, pane: TuiPane, position: TextPosition) {
        self.selection = Some(ActiveSelection::new(pane, position));
    }

    pub(crate) fn update_selection(&mut self, pane: TuiPane, position: TextPosition) -> bool {
        let Some(selection) = &mut self.selection else {
            return false;
        };
        if selection.pane != pane {
            self.selection = None;
            return true;
        }
        let before = selection.current;
        selection.set_current(position);
        before != position
    }

    pub(crate) fn finish_selection(&mut self, pane: TuiPane) -> Option<String> {
        let selection = self.selection.take()?;
        if selection.pane != pane {
            return None;
        }
        let (start, end) = selection.byte_range()?;
        match pane {
            TuiPane::Prompt => self.input.get(start..end).map(ToOwned::to_owned),
            TuiPane::Transcript => self
                .transcript_visual_text()
                .get(start..end)
                .map(ToOwned::to_owned),
            _ => None,
        }
        .filter(|text| !text.is_empty())
    }

    pub(crate) fn clear_selection(&mut self) -> bool {
        self.selection.take().is_some()
    }

    pub(crate) fn transcript_text_position_for_cell(
        &self,
        row: u16,
        column: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> Option<TextPosition> {
        let render_scroll = self.transcript_render_scroll(visible_rows, wrap_width);
        super::transcript_cards::text_position_for_visual_cell(
            self,
            render_scroll.saturating_add(usize::from(row)),
            usize::from(column),
            wrap_width,
        )
    }

    pub(crate) fn transcript_activity_button_for_cell(
        &self,
        row: u16,
        column: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> Option<ActivityId> {
        let render_scroll = self.transcript_render_scroll(visible_rows, wrap_width);
        super::transcript_cards::activity_button_for_visual_cell(
            self,
            render_scroll.saturating_add(usize::from(row)),
            usize::from(column),
            wrap_width,
        )
    }

    pub(crate) fn select_activity_id(&mut self, id: &ActivityId) -> bool {
        if !self.nodes.contains_key(id) {
            return false;
        }

        let previous_selection = self.selected_activity_id();
        let mut parent = self.nodes.get(id).and_then(|node| node.parent_id.clone());
        let mut expanded_changed = false;
        while let Some(parent_id) = parent {
            expanded_changed |= self.expanded.insert(parent_id.clone());
            parent = self
                .nodes
                .get(&parent_id)
                .and_then(|node| node.parent_id.clone());
        }
        if expanded_changed {
            self.invalidate_activity_render_cache();
        }

        let Some(index) = self.visible_node_index(id) else {
            return expanded_changed;
        };
        let visible_len = self.visible_node_count();
        let selected_changed = self.selected != index;
        self.selected = index;
        self.activity_follow_tail = index >= visible_len.saturating_sub(1);
        if selected_changed || previous_selection.as_ref() != Some(id) {
            self.reset_detail_scroll();
        }
        expanded_changed || selected_changed
    }

    pub(crate) fn show_copy_success_toast(&mut self, now: Instant) {
        self.toast = Some(ToastState::new(
            COPIED_TO_CLIPBOARD,
            ToastSeverity::Success,
            now,
        ));
    }

    pub(crate) fn show_copy_failure_toast(&mut self, now: Instant) {
        self.toast = Some(ToastState::new(
            "Clipboard copy failed",
            ToastSeverity::Error,
            now,
        ));
    }

    pub(crate) fn apply_update_check_result(&mut self, result: UpdateCheckResult, now: Instant) {
        if let UpdateCheckResult::Available(notice) = result {
            let message = format!("Update available: {}", notice.tag);
            self.update_notice = Some(message.clone());
            self.toast = Some(ToastState::new(
                format!(
                    "Update available: {} ({}). Run: {}",
                    notice.tag, notice.version, notice.command
                ),
                ToastSeverity::Success,
                now,
            ));
        }
    }

    pub(crate) fn expire_toast(&mut self, now: Instant) -> bool {
        if self.toast.as_ref().is_some_and(|toast| toast.expired(now)) {
            self.toast = None;
            true
        } else {
            false
        }
    }

    #[cfg(test)]
    pub(crate) fn scroll_transcript_mouse_up(
        &mut self,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        self.scroll_transcript_up_by(MOUSE_WHEEL_SCROLL_ROWS, visible_rows, wrap_width)
    }

    #[cfg(test)]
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
        self.transcript_scroll = self
            .transcript_scroll
            .saturating_add(usize::from(rows))
            .min(overflow);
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
        self.transcript_scroll = self
            .transcript_scroll
            .saturating_sub(usize::from(rows))
            .min(overflow);
        self.transcript_render_scroll(visible_rows, wrap_width) != before
    }

    pub(crate) fn transcript_render_scroll(&self, visible_rows: u16, wrap_width: u16) -> usize {
        let overflow = self.transcript_scroll_overflow(visible_rows, wrap_width);
        overflow.saturating_sub(self.transcript_scroll.min(overflow))
    }

    pub(crate) fn transcript_scroll_overflow(&self, visible_rows: u16, wrap_width: u16) -> usize {
        self.transcript_visual_rows(wrap_width)
            .saturating_sub(visible_rows as usize)
    }

    pub(crate) fn transcript_visual_rows(&self, wrap_width: u16) -> usize {
        let wrap_width = wrap_width.max(1);
        if let Some(rows) = self
            .transcript_cache
            .borrow()
            .visual_rows
            .get(&wrap_width)
            .copied()
        {
            return rows;
        }
        let rows = {
            let lines = super::transcript_cards::cached_visual_lines_ref(self, wrap_width);
            lines
                .iter()
                .map(|line| super::transcript_cards::visual_line_rows(line, wrap_width))
                .sum()
        };
        self.transcript_cache
            .borrow_mut()
            .visual_rows
            .insert(wrap_width, rows);
        rows
    }

    pub(crate) fn transcript_visual_text(&self) -> String {
        if let Some(text) = self.transcript_cache.borrow().visual_text.clone() {
            return text;
        }
        let text = if self.transcript.is_empty() {
            "Transcript will appear here. Type a prompt below.".to_string()
        } else {
            super::transcript_cards::visual_text(self)
        };
        self.transcript_cache.borrow_mut().visual_text = Some(text.clone());
        text
    }

    pub(crate) fn active_assistant_transcript_index(&self) -> Option<usize> {
        if !self.assistant_streaming {
            return None;
        }
        self.latest_transcript_index_for_kind("assistant")
    }

    fn latest_transcript_index_for_kind(&self, target_kind: &str) -> Option<usize> {
        self.transcript.iter().rposition(|entry| {
            transcript_entry_parts(entry).is_some_and(|(_, kind, _)| kind == target_kind)
        })
    }

    pub(crate) fn scroll_activity_tree_up_by(&mut self, rows: u16, visible_rows: u16) -> bool {
        let before = self.activity_tree_render_scroll(visible_rows);
        let overflow = self.activity_tree_scroll_overflow(visible_rows);
        self.activity_scroll = before.saturating_sub(usize::from(rows)).min(overflow);
        self.activity_follow_tail = false;
        self.activity_tree_render_scroll(visible_rows) != before
    }

    pub(crate) fn scroll_activity_tree_down_by(&mut self, rows: u16, visible_rows: u16) -> bool {
        let before = self.activity_tree_render_scroll(visible_rows);
        let overflow = self.activity_tree_scroll_overflow(visible_rows);
        self.activity_scroll = before.saturating_add(usize::from(rows)).min(overflow);
        self.activity_follow_tail = self.activity_scroll >= overflow;
        self.activity_tree_render_scroll(visible_rows) != before
    }

    pub(crate) fn click_activity_tree_row(&mut self, row: u16, visible_rows: u16) -> bool {
        let visible_len = self.visible_node_count();
        if visible_len == 0 {
            return false;
        }

        let index = self
            .activity_tree_render_scroll(visible_rows)
            .saturating_add(usize::from(row));
        let Some(id) = self.visible_node_id_at(index) else {
            return false;
        };

        if self.selected == index {
            if !self.has_activity_children(&id) {
                return false;
            }
            let previous_selection = Some(id.clone());
            if self.expanded.remove(&id) {
                self.invalidate_activity_render_cache();
                self.normalize_selection_after_visible_change(previous_selection);
            } else {
                self.expanded.insert(id);
                self.invalidate_activity_render_cache();
            }
            return true;
        }

        self.selected = index;
        self.activity_follow_tail = self.selected >= visible_len.saturating_sub(1);
        self.reset_detail_scroll();
        true
    }

    pub(crate) fn activity_tree_render_scroll(&self, visible_rows: u16) -> usize {
        let overflow = self.activity_tree_scroll_overflow(visible_rows);
        self.activity_scroll.min(overflow)
    }

    pub(crate) fn activity_tree_scroll_overflow(&self, visible_rows: u16) -> usize {
        self.visible_node_count()
            .saturating_sub(visible_rows as usize)
    }

    pub(crate) fn ensure_activity_selection_visible(&mut self, visible_rows: u16) {
        let visible_len = self.visible_node_count();
        if visible_len == 0 {
            self.selected = 0;
            self.activity_scroll = 0;
            return;
        }
        self.selected = self.selected.min(visible_len - 1);
        let visible_rows = usize::from(visible_rows.max(1));
        let overflow = self.activity_tree_scroll_overflow(visible_rows as u16);
        let scroll = self.activity_scroll.min(overflow);
        self.activity_scroll = if self.selected < scroll {
            self.selected
        } else if self.selected >= scroll.saturating_add(visible_rows) {
            self.selected
                .saturating_add(1)
                .saturating_sub(visible_rows)
                .min(overflow)
        } else {
            scroll
        };
    }

    #[cfg(test)]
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
        self.detail_scroll = self
            .detail_scroll
            .saturating_sub(usize::from(rows))
            .min(overflow);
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
        self.detail_scroll = self
            .detail_scroll
            .saturating_add(usize::from(rows))
            .min(overflow);
        self.detail_render_scroll(visible_rows, wrap_width) != before
    }

    #[cfg(test)]
    pub(crate) fn scroll_detail_up(&mut self) {
        self.detail_scroll = self
            .detail_scroll
            .saturating_sub(usize::from(KEYBOARD_DETAIL_SCROLL_ROWS));
    }

    #[cfg(test)]
    pub(crate) fn scroll_detail_down(&mut self) {
        self.detail_scroll = self
            .detail_scroll
            .saturating_add(usize::from(KEYBOARD_DETAIL_SCROLL_ROWS));
    }

    pub(crate) fn detail_render_scroll(&self, visible_rows: u16, wrap_width: u16) -> usize {
        self.detail_scroll
            .min(self.detail_scroll_overflow(visible_rows, wrap_width))
    }

    pub(crate) fn detail_scroll_overflow(&self, visible_rows: u16, wrap_width: u16) -> usize {
        self.detail_visual_rows(wrap_width)
            .saturating_sub(visible_rows as usize)
    }

    pub(crate) fn detail_visual_rows(&self, wrap_width: u16) -> usize {
        let wrap_width = wrap_width.max(1);
        self.ensure_selected_activity_detail_cache();
        if let Some(rows) = self
            .activity_render_cache
            .borrow()
            .selected_detail
            .as_ref()
            .and_then(|detail| detail.visual_rows.get(&wrap_width).copied())
        {
            return rows;
        }
        let text = self
            .activity_render_cache
            .borrow()
            .selected_detail
            .as_ref()
            .map(|detail| detail.text.clone())
            .unwrap_or_else(|| no_activity_selected_text().to_string());
        let rows = transcript::ratatui_wrapped_visual_rows(&text, wrap_width);
        if let Some(detail) = self
            .activity_render_cache
            .borrow_mut()
            .selected_detail
            .as_mut()
        {
            detail.visual_rows.insert(wrap_width, rows);
        }
        rows
    }

    pub(crate) fn scroll_help_up_by(
        &mut self,
        rows: u16,
        visible_rows: u16,
        wrap_width: u16,
        help_text: &str,
    ) -> bool {
        let before = self.help_render_scroll(visible_rows, wrap_width, help_text);
        let overflow = self.help_scroll_overflow(visible_rows, wrap_width, help_text);
        self.help_scroll = self
            .help_scroll
            .saturating_sub(usize::from(rows))
            .min(overflow);
        self.help_render_scroll(visible_rows, wrap_width, help_text) != before
    }

    pub(crate) fn scroll_help_down_by(
        &mut self,
        rows: u16,
        visible_rows: u16,
        wrap_width: u16,
        help_text: &str,
    ) -> bool {
        let before = self.help_render_scroll(visible_rows, wrap_width, help_text);
        let overflow = self.help_scroll_overflow(visible_rows, wrap_width, help_text);
        self.help_scroll = self
            .help_scroll
            .saturating_add(usize::from(rows))
            .min(overflow);
        self.help_render_scroll(visible_rows, wrap_width, help_text) != before
    }

    pub(crate) fn help_render_scroll(
        &self,
        visible_rows: u16,
        wrap_width: u16,
        help_text: &str,
    ) -> usize {
        self.help_scroll
            .min(self.help_scroll_overflow(visible_rows, wrap_width, help_text))
    }

    pub(crate) fn help_scroll_overflow(
        &self,
        visible_rows: u16,
        wrap_width: u16,
        help_text: &str,
    ) -> usize {
        transcript::ratatui_wrapped_visual_rows(help_text, wrap_width)
            .saturating_sub(visible_rows as usize)
    }

    pub(crate) fn prompt_text(&self) -> String {
        prompt::prompt_text(
            &self.input,
            self.is_prompt_focused(),
            self.prompt_cursor,
            self.prompt_cursor_visible,
        )
    }

    pub(crate) fn prompt_text_position_for_cell(
        &self,
        row: u16,
        column: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> TextPosition {
        let visual_row = usize::from(self.prompt_render_scroll(visible_rows, wrap_width))
            .saturating_add(usize::from(row));
        let byte = prompt::prompt_byte_index_for_visual_position_with_cursor(
            &self.input,
            visual_row,
            usize::from(column),
            wrap_width,
            (self.is_prompt_focused() && self.prompt_cursor_visible).then_some(self.prompt_cursor),
        );
        TextPosition::new(byte, visual_row, usize::from(column))
    }

    pub(crate) fn move_prompt_cursor_to(
        &mut self,
        byte: usize,
        visible_rows: u16,
        wrap_width: u16,
    ) {
        self.prompt_cursor = prompt::clamped_byte_index(&self.input, byte);
        self.prompt_target_column = None;
        self.focus_prompt();
        prompt::ensure_cursor_visible(
            &self.input,
            self.prompt_cursor,
            &mut self.prompt_scroll,
            visible_rows,
            wrap_width,
        );
        self.clear_autocomplete();
    }

    fn prompt_edit(&mut self) -> prompt::PromptEdit<'_> {
        prompt::PromptEdit {
            input: &mut self.input,
            cursor: &mut self.prompt_cursor,
            target_column: &mut self.prompt_target_column,
            scroll: &mut self.prompt_scroll,
            cursor_visible: &mut self.prompt_cursor_visible,
        }
    }

    pub(crate) fn move_prompt_cursor_left(&mut self, visible_rows: u16, wrap_width: u16) {
        prompt::move_cursor_left(
            &self.input,
            &mut self.prompt_cursor,
            &mut self.prompt_target_column,
            &mut self.prompt_scroll,
            &mut self.prompt_cursor_visible,
            visible_rows,
            wrap_width,
        );
    }

    pub(crate) fn move_prompt_cursor_right(&mut self, visible_rows: u16, wrap_width: u16) {
        prompt::move_cursor_right(
            &self.input,
            &mut self.prompt_cursor,
            &mut self.prompt_target_column,
            &mut self.prompt_scroll,
            &mut self.prompt_cursor_visible,
            visible_rows,
            wrap_width,
        );
    }

    pub(crate) fn move_prompt_cursor_up(&mut self, visible_rows: u16, wrap_width: u16) {
        let mut edit = self.prompt_edit();
        prompt::move_cursor_vertical(&mut edit, -1, visible_rows, wrap_width);
    }

    pub(crate) fn move_prompt_cursor_down(&mut self, visible_rows: u16, wrap_width: u16) {
        let mut edit = self.prompt_edit();
        prompt::move_cursor_vertical(&mut edit, 1, visible_rows, wrap_width);
    }

    pub(crate) fn insert_prompt_char(&mut self, ch: char, visible_rows: u16, wrap_width: u16) {
        let mut edit = self.prompt_edit();
        prompt::insert_char(&mut edit, ch, visible_rows, wrap_width);
    }

    pub(crate) fn insert_prompt_str(&mut self, text: &str, visible_rows: u16, wrap_width: u16) {
        let mut edit = self.prompt_edit();
        prompt::insert_str(&mut edit, text, visible_rows, wrap_width);
    }

    pub(crate) fn backspace_prompt_char(&mut self, visible_rows: u16, wrap_width: u16) {
        prompt::backspace_char(
            &mut self.input,
            &mut self.prompt_cursor,
            &mut self.prompt_target_column,
            &mut self.prompt_scroll,
            &mut self.prompt_cursor_visible,
            visible_rows,
            wrap_width,
        );
    }

    pub(crate) fn delete_prompt_char(&mut self, visible_rows: u16, wrap_width: u16) {
        prompt::delete_char(
            &mut self.input,
            &mut self.prompt_cursor,
            &mut self.prompt_target_column,
            &mut self.prompt_scroll,
            &mut self.prompt_cursor_visible,
            visible_rows,
            wrap_width,
        );
    }

    pub(crate) fn clear_prompt_input(&mut self) {
        prompt::reset_input(
            &mut self.input,
            &mut self.prompt_cursor,
            &mut self.prompt_scroll,
            &mut self.prompt_target_column,
            &mut self.prompt_cursor_visible,
        );
        self.clear_autocomplete();
    }

    pub(crate) fn take_prompt_for_submit(&mut self) -> String {
        let submitted = prompt::take_for_submit(
            &mut self.input,
            &mut self.prompt_cursor,
            &mut self.prompt_scroll,
            &mut self.prompt_target_column,
            &mut self.prompt_cursor_visible,
        );
        self.clear_autocomplete();
        submitted
    }

    pub(crate) fn autocomplete_visible(&self) -> bool {
        autocomplete::visible(&self.autocomplete)
    }

    pub(crate) fn clear_autocomplete(&mut self) {
        autocomplete::clear(
            &mut self.autocomplete,
            &mut self.autocomplete_dismissed_token,
        );
    }

    pub(crate) fn reset_for_new_session(&mut self) {
        self.nodes.clear();
        self.roots.clear();
        self.children.clear();
        self.expanded.clear();
        self.transcript.clear();
        self.transcript_activity_links.clear();
        self.active_tool_transcripts.clear();
        self.running_prompt = None;
        self.assistant_streaming = false;
        self.active_assistant_text.clear();
        self.active_thinking_text.clear();
        self.active_thinking_transcript_index = None;
        self.assistant_reveal_transcript_baseline = None;
        self.assistant_reveal_final_answer_seen = false;
        self.context_usage = None;
        self.selected = 0;
        self.transcript_scroll = 0;
        self.activity_scroll = 0;
        self.activity_follow_tail = false;
        self.detail_scroll = 0;
        self.clear_git_pane();
        self.help_scroll = 0;
        self.modals.system_prompt_modal = None;
        self.modals.skills_modal = None;
        self.modals.session_picker = None;
        self.selection = None;
        self.toast = None;
        self.clear_autocomplete();
        self.invalidate_transcript_cache();
        self.invalidate_activity_render_cache();
    }

    pub(crate) fn hide_autocomplete(&mut self) {
        autocomplete::hide(&mut self.autocomplete);
    }

    pub(crate) fn recompute_autocomplete(&mut self, candidates: &[AutocompleteCandidate]) {
        autocomplete::recompute(
            &self.input,
            self.prompt_cursor,
            &mut self.autocomplete,
            &self.autocomplete_dismissed_token,
            candidates,
        );
    }

    pub(crate) fn dismiss_autocomplete_for_current_token(&mut self) {
        autocomplete::dismiss_for_current_token(
            &mut self.autocomplete,
            &mut self.autocomplete_dismissed_token,
        );
    }

    pub(crate) fn move_autocomplete_selection_up(&mut self) {
        autocomplete::move_selection_up(&mut self.autocomplete);
    }

    pub(crate) fn move_autocomplete_selection_down(&mut self) {
        autocomplete::move_selection_down(&mut self.autocomplete);
    }

    pub(crate) fn accept_autocomplete(&mut self, visible_rows: u16, wrap_width: u16) -> bool {
        let mut edit = prompt::PromptEdit {
            input: &mut self.input,
            cursor: &mut self.prompt_cursor,
            target_column: &mut self.prompt_target_column,
            scroll: &mut self.prompt_scroll,
            cursor_visible: &mut self.prompt_cursor_visible,
        };
        autocomplete::accept(
            &mut edit,
            &mut self.autocomplete,
            &mut self.autocomplete_dismissed_token,
            visible_rows,
            wrap_width,
        )
    }

    pub(crate) fn scroll_prompt_up_by(
        &mut self,
        rows: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        let prompt_text = self.prompt_text();
        prompt::scroll_up_by(
            &prompt_text,
            &mut self.prompt_scroll,
            rows,
            visible_rows,
            wrap_width,
        )
    }

    pub(crate) fn scroll_prompt_down_by(
        &mut self,
        rows: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        let prompt_text = self.prompt_text();
        prompt::scroll_down_by(
            &prompt_text,
            &mut self.prompt_scroll,
            rows,
            visible_rows,
            wrap_width,
        )
    }

    #[cfg(test)]
    pub(crate) fn ensure_prompt_cursor_visible(&mut self, visible_rows: u16, wrap_width: u16) {
        prompt::ensure_cursor_visible(
            &self.input,
            self.prompt_cursor,
            &mut self.prompt_scroll,
            visible_rows,
            wrap_width,
        );
    }

    pub(crate) fn prompt_visible_rows(&self, wrap_width: u16) -> u16 {
        let prompt_text = self.prompt_text();
        prompt::visible_rows(&prompt_text, wrap_width)
    }

    pub(crate) fn prompt_render_scroll(&self, visible_rows: u16, wrap_width: u16) -> u16 {
        let prompt_text = self.prompt_text();
        prompt::render_scroll(&prompt_text, self.prompt_scroll, visible_rows, wrap_width)
    }

    #[cfg(test)]
    pub(crate) fn prompt_visual_rows(&self, wrap_width: u16) -> usize {
        let prompt_text = self.prompt_text();
        prompt::visual_rows(&prompt_text, wrap_width)
    }

    pub(crate) fn reset_detail_scroll(&mut self) {
        self.detail_scroll = 0;
    }

    pub(crate) fn selected_activity_id(&self) -> Option<ActivityId> {
        self.cached_visible_nodes()
            .get(self.selected)
            .map(|(_, id)| id.clone())
    }

    pub(crate) fn has_activity_children(&self, id: &ActivityId) -> bool {
        self.children
            .get(id)
            .is_some_and(|children| !children.is_empty())
    }

    pub(crate) fn toggle_prompt_cursor(&mut self) {
        if !self.is_prompt_focused() {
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
        let visible_len = self.visible_node_count();
        if visible_len == 0 {
            if previous_selection.is_some() || self.selected != 0 {
                self.reset_detail_scroll();
            }
            self.selected = 0;
            self.activity_scroll = 0;
            return;
        }

        let previous_index = self.selected;
        self.selected = self.selected.min(visible_len.saturating_sub(1));
        let current_selection = self.visible_node_id_at(self.selected);
        if previous_index != self.selected || previous_selection != current_selection {
            self.reset_detail_scroll();
        }
    }
}

impl MissionControlState {
    pub(crate) fn apply_output_event(&mut self, event: &OutputEvent) {
        match event {
            OutputEvent::SessionHeader { model, cwd, .. } => {
                self.finish_assistant_live_redaction();
                self.finish_thinking_live_redaction();
                self.assistant_streaming = false;
                self.push_transcript(format!(
                    "session: {model}{PADDED_INLINE_SEPARATOR}{}",
                    cwd.display()
                ))
            }
            OutputEvent::UserPrompt { text } => {
                self.finish_assistant_live_redaction();
                self.finish_thinking_live_redaction();
                self.assistant_streaming = false;
                self.assistant_reveal_transcript_baseline = Some(self.transcript.len());
                self.assistant_reveal_final_answer_seen = false;
                self.context_usage = None;
                self.push_transcript(format!("you: {text}"));
            }
            OutputEvent::BashCommand { command } => {
                self.finish_assistant_live_redaction();
                self.finish_thinking_live_redaction();
                self.assistant_streaming = false;
                self.assistant_reveal_transcript_baseline = None;
                self.assistant_reveal_final_answer_seen = false;
                self.context_usage = None;
                self.push_transcript(format!("bash: {command}"));
            }
            OutputEvent::ContextUsage {
                current_tokens,
                max_tokens,
                reasoning_tokens,
                source,
                request_sequence,
            } => {
                self.update_context_usage_from_event(
                    *current_tokens,
                    *max_tokens,
                    *reasoning_tokens,
                    *source,
                    *request_sequence,
                );
            }
            OutputEvent::ThinkingSummaryDelta { text } => {
                self.finish_assistant_live_redaction();
                self.assistant_streaming = false;
                self.append_thinking_delta(text);
            }
            OutputEvent::ThinkingSummaryComplete { text } => {
                self.finish_assistant_live_redaction();
                self.assistant_streaming = false;
                self.reconcile_thinking_summary(text);
            }
            OutputEvent::AssistantDelta { text } => {
                self.finish_thinking_live_redaction();
                self.assistant_streaming = true;
                self.append_assistant_delta(text);
            }
            OutputEvent::AssistantComplete { text } => {
                self.assistant_streaming = false;
                self.finish_assistant_live_redaction();
                if !text.trim().is_empty() {
                    self.assistant_reveal_final_answer_seen = true;
                }
                self.reconcile_assistant_text(text);
            }
            OutputEvent::Diagnostic { level, message } => {
                self.finish_assistant_live_redaction();
                self.finish_thinking_live_redaction();
                self.assistant_streaming = false;
                self.push_transcript(format!(
                    "{}: {}",
                    level,
                    crate::output::redact_sensitive_text(message)
                ));
            }
            OutputEvent::HookDiagnostic { diagnostic } => {
                self.finish_assistant_live_redaction();
                self.finish_thinking_live_redaction();
                self.assistant_streaming = false;
                self.push_transcript(format!("hook: {}", diagnostic.sanitized_message()));
            }
            OutputEvent::ToolStarted { call, label } => {
                self.finish_assistant_live_redaction();
                self.finish_thinking_live_redaction();
                if !call.id.trim().is_empty() {
                    self.start_tool_transcript(call, label);
                }
            }
            OutputEvent::ToolResult {
                call,
                result,
                summary,
            } => {
                self.finish_assistant_live_redaction();
                self.finish_thinking_live_redaction();
                self.finish_tool_transcript(
                    ActivityId::new(call.id.clone()),
                    call.name.clone(),
                    transcript_tool_row(call, summary),
                );
                if !call.id.trim().is_empty() {
                    let preview = format_tool_activity_detail_block(call, result);
                    self.upsert_tool_result_preview(
                        ActivityId::new(call.id.clone()),
                        &preview,
                        ActivityMetadata {
                            label: summary.label.clone(),
                            detail: Some(activity::final_preview_detail(&summary.tool_name)),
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

    pub(crate) fn apply_session_title_update(&mut self, session_id: &str, title: &str) {
        let label = format!("{}  [{}]", title, short_session_id(session_id));
        if self.footer_session_id.as_deref() == Some(session_id) {
            self.footer_session = label.clone();
        }
        if let Some(picker) = &mut self.modals.session_picker
            && let Some(row) = picker.rows.iter_mut().find(|row| row.id == session_id)
        {
            row.label = label;
        }
    }

    pub(crate) fn finish_assistant_streaming(&mut self) {
        if self.assistant_streaming {
            let changed_index = self.latest_transcript_index_for_kind("assistant");
            self.finish_assistant_live_redaction();
            self.assistant_streaming = false;
            self.invalidate_transcript_changed_entry_cache(0, changed_index);
        }
    }

    pub(crate) fn record_error_transcript(&mut self, message: &str) {
        if is_transient_status_error(message) {
            return;
        }
        let before = self.transcript.len();
        let last = self.transcript.last().cloned();
        let drained = transcript::push_error_transcript(&mut self.transcript, message);
        self.normalize_transcript_indices_after_drain(drained);
        if self.transcript.len() != before || self.transcript.last() != last.as_ref() {
            self.invalidate_transcript_append_cache(drained);
        }
    }

    pub(crate) fn record_canceled_transcript(&mut self, prompt_preview: &str) {
        let preview = transcript::sanitize_preview(prompt_preview);
        let line = if preview.trim().is_empty() {
            "canceled: prompt".to_string()
        } else {
            format!("canceled: {preview}")
        };
        if self.transcript.last().is_some_and(|last| last == &line) {
            return;
        }
        self.push_transcript(line);
    }

    fn update_context_usage_from_event(
        &mut self,
        current_tokens: usize,
        max_tokens: usize,
        reasoning_tokens: Option<usize>,
        source: ContextUsageSource,
        request_sequence: u64,
    ) {
        let incoming = ContextUsageState {
            current_tokens,
            max_tokens,
            reasoning_tokens,
            source,
            request_sequence,
        };
        self.context_usage = Some(merge_context_usage(self.context_usage, incoming));
    }

    fn push_transcript(&mut self, line: String) {
        self.active_thinking_transcript_index = None;
        let drained = transcript::push_transcript(&mut self.transcript, line);
        self.normalize_transcript_indices_after_drain(drained);
        self.retain_valid_active_tool_transcripts();
        self.invalidate_transcript_append_cache(drained);
    }

    fn start_tool_transcript(&mut self, call: &crate::providers::ToolCall, label: &str) {
        self.active_thinking_transcript_index = None;
        let id = ActivityId::new(call.id.clone());
        let label = normalize_inline_separators(&transcript::sanitize_preview(label));
        let activity = pending_tool_display_summary(call)
            .map(|summary| {
                let parts = transcript_tool_metadata(&summary);
                let status = crate::output::tool_status_label(summary.status);
                if parts.is_empty() {
                    status.to_string()
                } else {
                    format!(
                        "{status}{PADDED_INLINE_SEPARATOR}{}",
                        parts.join(PADDED_INLINE_SEPARATOR)
                    )
                }
            })
            .unwrap_or_else(|| "starting".to_string());
        let subagents = (call.name == "parallel_subagents")
            .then(|| ActiveSubagentTranscript::from_tool_call(&id, &call.arguments));
        let active = ActiveToolTranscript {
            index: self.transcript.len(),
            label,
            activity,
            subagents,
        };
        let line = active.render_line();
        let drained = transcript::push_transcript(&mut self.transcript, line);
        self.normalize_transcript_indices_after_drain(drained);
        let index = active
            .index
            .saturating_sub(drained)
            .min(self.transcript.len().saturating_sub(1));
        let mut active = active;
        active.index = index;
        self.transcript_activity_links.insert(
            index,
            TranscriptActivityLink {
                activity_id: id.clone(),
                tool_name: call.name.clone(),
            },
        );
        self.active_tool_transcripts.insert(id, active);
        self.invalidate_transcript_append_cache(drained);
    }

    fn update_tool_transcript(&mut self, id: &ActivityId, activity: &str) {
        self.retain_valid_active_tool_transcripts();
        let Some(active) = self.active_tool_transcripts.get_mut(id) else {
            return;
        };
        active.activity = normalize_inline_separators(&transcript::sanitize_preview(activity));
        let index = active.index;
        let line = active.render_line();
        if let Some(transcript_line) = self.transcript.get_mut(index) {
            *transcript_line = line;
            self.invalidate_transcript_entry_cache(index);
        }
    }
    fn finish_tool_transcript(&mut self, id: ActivityId, tool_name: String, final_row: String) {
        self.active_thinking_transcript_index = None;
        self.retain_valid_active_tool_transcripts();
        if let Some(active) = self.active_tool_transcripts.remove(&id)
            && let Some(line) = self.transcript.get_mut(active.index)
        {
            *line = normalize_inline_separators(&transcript::sanitize_preview(&format!(
                "tool: {final_row}"
            )));
            self.invalidate_transcript_entry_cache(active.index);
            return;
        }
        let index = self.transcript.len();
        self.push_transcript(normalize_inline_separators(&format!("tool: {final_row}")));
        if !id.as_str().trim().is_empty() {
            let normalized_index = index.min(self.transcript.len().saturating_sub(1));
            self.transcript_activity_links.insert(
                normalized_index,
                TranscriptActivityLink {
                    activity_id: id,
                    tool_name,
                },
            );
            self.invalidate_transcript_visual_projection_cache();
        }
    }

    fn retain_valid_active_tool_transcripts(&mut self) {
        let len = self.transcript.len();
        self.active_tool_transcripts
            .retain(|_, active| active.index < len);
        self.transcript_activity_links
            .retain(|index, _| *index < len);
    }

    fn normalize_transcript_indices_after_drain(&mut self, drained: usize) {
        if drained == 0 {
            return;
        }
        self.transcript_activity_links = self
            .transcript_activity_links
            .drain()
            .filter_map(|(index, link)| index.checked_sub(drained).map(|index| (index, link)))
            .collect();
        self.active_tool_transcripts.retain(|_, active| {
            if let Some(index) = active.index.checked_sub(drained) {
                active.index = index;
                true
            } else {
                false
            }
        });
        self.active_thinking_transcript_index = self
            .active_thinking_transcript_index
            .and_then(|index| index.checked_sub(drained));
        self.assistant_reveal_transcript_baseline = self
            .assistant_reveal_transcript_baseline
            .map(|index| index.saturating_sub(drained));
    }

    fn finish_assistant_live_redaction(&mut self) {
        self.active_assistant_text.clear();
    }

    fn finish_thinking_live_redaction(&mut self) {
        self.active_thinking_text.clear();
        self.active_thinking_transcript_index = None;
    }

    fn append_assistant_delta(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.active_thinking_transcript_index = None;
        self.active_assistant_text.push_str(text);
        let drained = transcript::reconcile_assistant_text(
            &mut self.transcript,
            self.active_assistant_text.as_str(),
        );
        self.normalize_transcript_indices_after_drain(drained);
        self.invalidate_transcript_changed_entry_cache(
            drained,
            self.latest_transcript_index_for_kind("assistant"),
        );
    }

    fn reconcile_assistant_text(&mut self, text: &str) {
        if text.trim().is_empty() {
            self.active_assistant_text.clear();
            self.active_thinking_transcript_index = None;
            self.invalidate_transcript_changed_entry_cache(
                0,
                self.latest_transcript_index_for_kind("assistant"),
            );
            return;
        }
        self.active_assistant_text.clear();
        self.active_thinking_transcript_index = None;
        let drained = transcript::reconcile_assistant_text(&mut self.transcript, text);
        self.normalize_transcript_indices_after_drain(drained);
        self.invalidate_transcript_changed_entry_cache(
            drained,
            self.latest_transcript_index_for_kind("assistant"),
        );
    }

    fn append_thinking_delta(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.active_thinking_text.push_str(text);
        self.reconcile_active_thinking_summary();
    }

    fn reconcile_active_thinking_summary(&mut self) {
        let text = transcript::sanitize_preview(&self.active_thinking_text);
        if text.is_empty() {
            return;
        }
        let line = format!("thinking: {text}");
        if let Some(index) = self.active_thinking_transcript_index
            && let Some(transcript_line) = self.transcript.get_mut(index)
            && transcript_line.starts_with("thinking: ")
        {
            *transcript_line = line;
            self.invalidate_transcript_entry_cache(index);
            return;
        }
        let index = self.transcript.len();
        let drained = transcript::push_transcript(&mut self.transcript, line);
        self.normalize_transcript_indices_after_drain(drained);
        self.active_thinking_transcript_index = Some(
            index
                .saturating_sub(drained)
                .min(self.transcript.len().saturating_sub(1)),
        );
        self.retain_valid_active_tool_transcripts();
        self.invalidate_transcript_append_cache(drained);
    }

    fn reconcile_thinking_summary(&mut self, text: &str) {
        self.active_thinking_text.clear();
        let text = transcript::sanitize_preview(text);
        if text.is_empty() {
            self.active_thinking_transcript_index = None;
            return;
        }
        let final_line = format!("thinking: {text}");
        if let Some(index) = self.active_thinking_transcript_index
            && let Some(line) = self.transcript.get_mut(index)
            && line.starts_with("thinking: ")
        {
            *line = final_line;
            self.active_thinking_transcript_index = None;
            self.invalidate_transcript_entry_cache(index);
            return;
        }
        if self
            .transcript
            .last()
            .is_some_and(|last| last == &final_line)
        {
            self.active_thinking_transcript_index = None;
            return;
        }
        self.push_transcript(final_line);
        self.active_thinking_transcript_index = None;
    }

    fn upsert_activity_final_preview(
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
                    kind: ActivityKind::Diagnostic,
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
            activity::append_preview(node, preview);
        }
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
            activity::append_preview(node, preview);
        }
        self.invalidate_activity_render_cache();
    }

    #[cfg(test)]
    pub(crate) fn visible_nodes(&self) -> Vec<(usize, ActivityId)> {
        self.cached_visible_nodes().clone()
    }

    pub(crate) fn visible_node_count(&self) -> usize {
        self.cached_visible_nodes().len()
    }

    pub(crate) fn visible_node_id_at(&self, index: usize) -> Option<ActivityId> {
        self.cached_visible_nodes()
            .get(index)
            .map(|(_, id)| id.clone())
    }

    pub(crate) fn visible_node_index(&self, target: &ActivityId) -> Option<usize> {
        self.cached_visible_nodes()
            .iter()
            .position(|(_, id)| id == target)
    }

    pub(crate) fn visible_activity_ids(&self) -> Vec<ActivityId> {
        self.cached_visible_nodes()
            .iter()
            .map(|(_, id)| id.clone())
            .collect()
    }

    pub(crate) fn cached_visible_nodes(&self) -> Ref<'_, Vec<(usize, ActivityId)>> {
        if self.activity_render_cache.borrow().visible_nodes.is_none() {
            let mut out = Vec::new();
            for root in &self.roots {
                self.collect_visible(root, 0, &mut out);
            }
            self.activity_render_cache.borrow_mut().visible_nodes = Some(out);
        }
        Ref::map(self.activity_render_cache.borrow(), |cache| {
            cache.visible_nodes.as_ref().expect("visible nodes cached")
        })
    }

    fn collect_visible(&self, id: &ActivityId, depth: usize, out: &mut Vec<(usize, ActivityId)>) {
        out.push((depth, id.clone()));
        if self.expanded.contains(id)
            && let Some(children) = self.children.get(id)
        {
            for child in children {
                self.collect_visible(child, depth + 1, out);
            }
        }
    }
}

fn no_activity_selected_text() -> &'static str {
    "No activity selected."
}

pub(crate) fn render_activity_detail_display_lines(detail_text: &str) -> Vec<DisplayLine> {
    let detail_kind = if looks_like_git_diff(detail_text) {
        RenderInputKind::Diff
    } else {
        RenderInputKind::Plain
    };
    render(detail_text, detail_kind)
}

fn looks_like_git_diff(text: &str) -> bool {
    text.lines().any(|line| {
        line.starts_with("diff --git ") || line.starts_with("@@ ") || line.starts_with("--- ")
    })
}

fn short_session_id(session_id: &str) -> String {
    let char_count = session_id.chars().count();
    if char_count <= 8 {
        return session_id.to_string();
    }
    let prefix: String = session_id.chars().take(4).collect();
    let suffix: String = session_id
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{prefix}...{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::transcript_cards::{
        project_entry_count_for_test, projected_card_status, reset_project_entry_count_for_test,
    };

    fn cached_render_line_text(lines: &[Line<'static>]) -> String {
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

    fn login_entry(id: &str) -> LoginProviderEntry {
        LoginProviderEntry {
            id: id.to_string(),
            label: id.to_string(),
            description: String::new(),
            status: String::new(),
        }
    }

    fn session_row(id: &str) -> SessionPickerRow {
        SessionPickerRow {
            id: id.to_string(),
            label: id.to_string(),
            is_current: false,
            preview: None,
        }
    }

    fn skill_row(name: &str) -> SkillToggleRow {
        SkillToggleRow {
            name: name.to_string(),
            enabled: true,
        }
    }

    #[test]
    fn transcript_skips_whitespace_only_assistant_output() {
        let mut state = MissionControlState::default();

        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "\n\n".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "\n\n".to_string(),
        });

        assert!(state.transcript.is_empty());

        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "\nvisible\n".to_string(),
        });

        assert_eq!(state.transcript, vec!["assistant: \nvisible\n"]);
    }

    #[test]
    fn layout_mode_defaults_and_switches_without_touching_display_state() {
        let mut state = MissionControlState {
            input: "draft".to_string(),
            focus_pane: crate::tui::state::TuiFocusPane::ActivityTree,
            prompt_cursor: 3,
            transcript_scroll: 4,
            activity_scroll: 5,
            detail_scroll: 6,
            show_help: true,
            ..Default::default()
        };

        assert_eq!(state.layout_mode, TuiLayoutMode::TranscriptFocused);
        state.focus_activity_layout();
        state.focus_activity_layout();
        assert_eq!(state.layout_mode, TuiLayoutMode::ActivityFocused);
        assert_eq!(state.input, "draft");
        assert!(state.is_activity_tree_focused());
        assert_eq!(state.prompt_cursor, 3);
        assert_eq!(state.transcript_scroll, 4);
        assert_eq!(state.activity_scroll, 5);
        assert_eq!(state.detail_scroll, 6);
        assert!(state.show_help);

        state.focus_transcript_layout();
        state.focus_transcript_layout();
        assert_eq!(state.layout_mode, TuiLayoutMode::TranscriptFocused);
        assert_eq!(state.input, "draft");
        assert!(state.is_activity_tree_focused());
        assert_eq!(state.prompt_cursor, 3);
        assert_eq!(state.transcript_scroll, 4);
        assert_eq!(state.activity_scroll, 5);
        assert_eq!(state.detail_scroll, 6);
        assert!(state.show_help);
    }

    #[test]
    fn pane_focus_defaults_and_switches_without_touching_display_state() {
        let mut state = MissionControlState {
            input: "draft".to_string(),
            prompt_cursor: 3,
            transcript_scroll: 4,
            activity_scroll: 5,
            detail_scroll: 6,
            prompt_cursor_visible: false,
            ..Default::default()
        };

        assert!(state.is_prompt_focused());
        state.focus_pane = TuiFocusPane::Transcript;
        state.prompt_cursor_visible = false;
        assert!(state.is_transcript_focused());
        state.focus_activity_tree();
        assert!(state.is_activity_tree_focused());
        state.focus_activity_detail();
        assert!(state.is_activity_detail_focused());
        state.focus_prompt();
        assert!(state.is_prompt_focused());
        assert!(state.prompt_cursor_visible);
        assert_eq!(state.input, "draft");
        assert_eq!(state.prompt_cursor, 3);
        assert_eq!(state.transcript_scroll, 4);
        assert_eq!(state.activity_scroll, 5);
        assert_eq!(state.detail_scroll, 6);
    }

    fn assert_all_picker_clamps(
        selected: usize,
        scroll: usize,
        visible_rows: usize,
        expected: (usize, usize),
    ) {
        let mut login = LoginPickerState {
            entries: vec![login_entry("a"), login_entry("b"), login_entry("c")],
            selected,
            scroll,
            notice: None,
            mode: AuthPickerMode::Login,
        };
        login.clamp(visible_rows);
        assert_eq!((login.selected, login.scroll), expected);

        let mut model = ModelPickerState {
            entries: vec![
                crate::model_catalog::ModelCatalogEntry::new_codex("a"),
                crate::model_catalog::ModelCatalogEntry::new_codex("b"),
                crate::model_catalog::ModelCatalogEntry::new_codex("c"),
            ],
            selected,
            scroll,
            current_model_id: String::new(),
            notice: None,
        };
        model.clamp(visible_rows);
        assert_eq!((model.selected, model.scroll), expected);

        let mut session = SessionPickerState {
            rows: vec![session_row("a"), session_row("b"), session_row("c")],
            selected,
            scroll,
            focus: SessionPickerFocus::List,
            preview_scroll: 0,
        };
        session.clamp(visible_rows);
        assert_eq!((session.selected, session.scroll), expected);

        let mut skills = SkillsModalState {
            rows: vec![skill_row("a"), skill_row("b"), skill_row("c")],
            selected,
            scroll,
        };
        skills.clamp(visible_rows);
        assert_eq!((skills.selected, skills.scroll), expected);
    }

    #[test]
    fn picker_clamp_resets_empty_lists() {
        let mut login = LoginPickerState {
            entries: Vec::new(),
            selected: 4,
            scroll: 3,
            notice: None,
            mode: AuthPickerMode::Login,
        };
        login.clamp(5);
        assert_eq!((login.selected, login.scroll), (0, 0));

        let mut model = ModelPickerState {
            entries: Vec::new(),
            selected: 4,
            scroll: 3,
            current_model_id: String::new(),
            notice: None,
        };
        model.clamp(5);
        assert_eq!((model.selected, model.scroll), (0, 0));

        let mut session = SessionPickerState {
            rows: Vec::new(),
            selected: 4,
            scroll: 3,
            focus: SessionPickerFocus::List,
            preview_scroll: 0,
        };
        session.clamp(5);
        assert_eq!((session.selected, session.scroll), (0, 0));

        let mut skills = SkillsModalState {
            rows: Vec::new(),
            selected: 4,
            scroll: 3,
        };
        skills.clamp(5);
        assert_eq!((skills.selected, skills.scroll), (0, 0));
    }

    #[test]
    fn picker_clamp_bounds_selected_past_end_for_all_pickers() {
        assert_all_picker_clamps(9, 0, 2, (2, 1));
    }

    #[test]
    fn picker_clamp_moves_scroll_up_when_selected_is_above_visible_window_for_all_pickers() {
        assert_all_picker_clamps(1, 2, 2, (1, 1));
    }

    #[test]
    fn picker_clamp_moves_scroll_up_when_selected_is_below_visible_window_for_all_pickers() {
        assert_all_picker_clamps(2, 0, 2, (2, 1));
    }

    #[test]
    fn picker_clamp_treats_zero_visible_rows_as_one_for_all_pickers() {
        assert_all_picker_clamps(1, 0, 0, (1, 1));
    }

    #[test]
    fn matching_session_title_update_updates_footer_and_picker() {
        let mut state = MissionControlState {
            footer_session_id: Some("session-abcdef12".to_string()),
            footer_session: "abcd...ef12".to_string(),
            ..MissionControlState::default()
        };
        state.open_session_picker(
            vec![
                SessionPickerRow {
                    id: "session-abcdef12".to_string(),
                    label: "abcd...ef12".to_string(),
                    is_current: true,
                    preview: None,
                },
                SessionPickerRow {
                    id: "session-other99".to_string(),
                    label: "othe...er99".to_string(),
                    is_current: false,
                    preview: None,
                },
            ],
            crate::tui::input::DEFAULT_PICKER_VISIBLE_ROWS as usize,
        );

        state.apply_session_title_update("session-abcdef12", "Friendly title");

        assert_eq!(state.footer_session, "Friendly title  [sess...ef12]");
        let rows = &state.modals.session_picker.as_ref().unwrap().rows;
        assert_eq!(rows[0].label, "Friendly title  [sess...ef12]");
        assert_eq!(rows[1].label, "othe...er99");
    }

    #[test]
    fn stale_session_title_update_does_not_update_active_footer() {
        let mut state = MissionControlState {
            footer_session_id: Some("session-active1".to_string()),
            footer_session: "acti...ive1".to_string(),
            ..MissionControlState::default()
        };
        state.open_session_picker(
            vec![SessionPickerRow {
                id: "session-stale99".to_string(),
                label: "stal...le99".to_string(),
                is_current: false,
                preview: None,
            }],
            crate::tui::input::DEFAULT_PICKER_VISIBLE_ROWS as usize,
        );

        state.apply_session_title_update("session-stale99", "Old run title");

        assert_eq!(state.footer_session, "acti...ive1");
        assert_eq!(
            state.modals.session_picker.as_ref().unwrap().rows[0].label,
            "Old run title  [sess...le99]"
        );
    }

    #[test]
    fn transcript_cache_invalidates_after_assistant_delta_and_label_change() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "**hello**".to_string(),
        });
        let visual = state.transcript_visual_text();
        assert!(visual.contains("🤖Assistant …"));
        assert!(state.transcript_cache.borrow().visual_text.is_some());

        state.finish_assistant_streaming();
        assert!(state.transcript_cache.borrow().visual_text.is_none());
        assert!(state.transcript_visual_text().contains("🤖Assistant\n"));
        assert!(!state.transcript_visual_text().contains("🤖Assistant …"));
    }

    #[test]
    fn transcript_cache_invalidates_after_tool_error_and_reset_entries() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "hi".to_string(),
        });
        let _ = state.cached_transcript_lines(80);
        let _ = state.transcript_visual_rows(8);
        assert!(
            state
                .transcript_cache
                .borrow()
                .visual_lines
                .contains_key(&80)
        );
        assert!(state.transcript_cache.borrow().visual_rows.contains_key(&8));

        apply_tool_started(
            &mut state,
            test_tool_call(
                "call_write",
                "write",
                serde_json::json!({"path":"file.txt","content":"hi"}),
            ),
            "write file.txt",
        );
        assert!(state.transcript_cache.borrow().visual_lines.is_empty());

        let _ = state.transcript_visual_text();
        state.record_error_transcript("boom");
        assert!(state.transcript_cache.borrow().visual_text.is_none());

        let _ = state.transcript_visual_rows(8);
        state.reset_for_new_session();
        assert!(state.transcript_cache.borrow().visual_rows.is_empty());
    }

    #[test]
    fn activity_preview_delta_is_bounded() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("tool-large");
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("large preview"),
        });
        state.apply_activity_event(ActivityEvent::Delta {
            id: id.clone(),
            preview: "x".repeat(activity::MAX_ACTIVITY_PREVIEW_BYTES * 2),
        });

        let node = state.nodes.get(&id).unwrap();
        assert!(node.preview.len() <= activity::MAX_ACTIVITY_PREVIEW_BYTES);
        assert!(node.preview_truncated);
        assert!(!node.preview.contains("[… activity preview truncated …]"));
    }

    #[test]
    fn activity_final_preview_is_bounded_and_replaces_delta() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("tool-final-large");
        state.apply_activity_event(ActivityEvent::Delta {
            id: id.clone(),
            preview: "old delta".to_string(),
        });
        state.apply_activity_event(ActivityEvent::FinalPreview {
            id: id.clone(),
            preview: "line\n".repeat(activity::MAX_ACTIVITY_PREVIEW_LINES + 20),
            metadata: Some(ActivityMetadata::new("final preview")),
            status: Some(ActivityStatus::Success),
        });

        let node = state.nodes.get(&id).unwrap();
        assert!(!node.preview.contains("old delta"));
        assert!(node.preview.len() <= activity::MAX_ACTIVITY_PREVIEW_BYTES);
        assert!(node.preview_truncated);
        assert!(!node.preview.contains("[… activity preview truncated …]"));
    }

    #[test]
    fn activity_detail_omits_visible_preview_truncation_marker() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("tool-detail-large");
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("detail preview"),
        });
        state.apply_activity_event(ActivityEvent::Delta {
            id: id.clone(),
            preview: "x".repeat(activity::MAX_ACTIVITY_PREVIEW_BYTES + 1),
        });

        let node = state.nodes.get(&id).unwrap();
        assert!(node.preview_truncated);
        let detail = state.selected_activity_text();
        assert!(
            !detail.contains("[… activity preview truncated …]"),
            "{detail}"
        );
        assert!(!detail.contains("preview truncated"), "{detail}");
    }

    #[test]
    fn activity_detail_renders_subagent_prompt_detail() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("call_subagents/g1");
        let secret = "sk-testSecret123456";
        let prompt = format!(
            "Subagent g1 task intent:\ninspect detail\n\nAgent label/persona: issue-43-plan\n\nTask context:\nvisible context line\napi_key={secret}\nfinal context line\n"
        );
        state.apply_activity_event(ActivityEvent::Started {
            id,
            parent_id: None,
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata {
                label: "g1 • inspect detail".to_string(),
                detail: Some(prompt),
                fields: Vec::new(),
            },
        });

        let detail = state.selected_activity_text();
        assert!(detail.contains("type: subagent task"), "{detail}");
        assert!(
            detail.contains("summary: Subagent g1 task intent:"),
            "{detail}"
        );
        assert!(detail.contains("visible context line"), "{detail}");
        assert!(detail.contains("final context line"), "{detail}");
        assert!(!detail.contains(secret), "{detail}");
        assert!(detail.contains("api_key=<redacted>"), "{detail}");
    }

    #[test]
    fn activity_detail_cache_invalidates_after_preview_append() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("tool-1");
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("read file"),
        });
        assert!(!state.selected_activity_text().contains("line 1"));
        assert!(
            state
                .activity_render_cache
                .borrow()
                .selected_detail
                .is_some()
        );

        state.apply_activity_event(ActivityEvent::Delta {
            id,
            preview: "line 1".to_string(),
        });

        assert!(state.selected_activity_text().contains("line 1"));
    }

    #[test]
    fn activity_detail_cache_invalidates_after_status_change() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("tool-1");
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("read file"),
        });
        assert!(state.selected_activity_text().contains("RUNNING"));

        state.apply_activity_event(ActivityEvent::Finished {
            id,
            status: ActivityStatus::Success,
            metadata: None,
        });

        assert!(state.selected_activity_text().contains("SUCCESS"));
    }

    #[test]
    fn hook_activity_child_rows_attach_without_overriding_successful_tool() {
        let mut state = MissionControlState::default();
        let tool = ActivityId::new("tool-1");
        let hook = ActivityId::new("tool-1/before_tool-hook-0");
        state.apply_activity_event(ActivityEvent::Started {
            id: tool.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("bash test"),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: hook.clone(),
            parent_id: Some(tool.clone()),
            kind: ActivityKind::Hook,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata {
                label: "before_tool hook audit on bash".to_string(),
                detail: Some("before_tool hook audit for tool bash running".to_string()),
                fields: vec![
                    ("phase".to_string(), "before_tool".to_string()),
                    ("hook_label".to_string(), "audit".to_string()),
                    ("target_tool".to_string(), "bash".to_string()),
                    ("status".to_string(), "running".to_string()),
                    ("policy".to_string(), "warn".to_string()),
                ],
            },
        });
        state.apply_activity_event(ActivityEvent::Finished {
            id: hook.clone(),
            status: ActivityStatus::Failed,
            metadata: Some(ActivityMetadata {
                label: "before_tool hook audit on bash".to_string(),
                detail: Some(
                    "before_tool hook audit for tool bash failed category=exit policy=warn"
                        .to_string(),
                ),
                fields: vec![
                    ("phase".to_string(), "before_tool".to_string()),
                    ("hook_label".to_string(), "audit".to_string()),
                    ("target_tool".to_string(), "bash".to_string()),
                    ("status".to_string(), "failed".to_string()),
                    ("policy".to_string(), "warn".to_string()),
                    ("category".to_string(), "exit".to_string()),
                ],
            }),
        });
        state.apply_activity_event(ActivityEvent::Finished {
            id: tool.clone(),
            status: ActivityStatus::Success,
            metadata: Some(ActivityMetadata::new("bash test")),
        });

        assert_eq!(state.children.get(&tool).unwrap(), &vec![hook.clone()]);
        assert_eq!(
            state.nodes.get(&tool).unwrap().status,
            ActivityStatus::Success
        );
        assert_eq!(state.nodes.get(&hook).unwrap().kind, ActivityKind::Hook);
        state.selected = 1;
        let detail = state.selected_activity_text();
        assert!(detail.contains("type: hook"), "{detail}");
        assert!(detail.contains("phase: before_tool"), "{detail}");
        assert!(detail.contains("category: exit"), "{detail}");
    }

    #[test]
    fn activity_finished_skips_canceled_completion_trigger() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("tool-1");
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("read file"),
        });

        let trigger = state.apply_activity_event(ActivityEvent::Finished {
            id: id.clone(),
            status: ActivityStatus::Canceled,
            metadata: None,
        });
        let duplicate = state.apply_activity_event(ActivityEvent::Finished {
            id: id.clone(),
            status: ActivityStatus::Canceled,
            metadata: None,
        });

        assert_eq!(trigger, None);
        assert_eq!(duplicate, None);
    }

    #[test]
    fn activity_final_preview_emits_completion_trigger_for_failure_transition() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("tool-1");
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Writing,
            metadata: ActivityMetadata::new("write file"),
        });

        let trigger = state.apply_activity_event(ActivityEvent::FinalPreview {
            id: id.clone(),
            preview: "failed".to_string(),
            metadata: None,
            status: Some(ActivityStatus::Failed),
        });
        let duplicate = state.apply_activity_event(ActivityEvent::FinalPreview {
            id: id.clone(),
            preview: "failed again".to_string(),
            metadata: None,
            status: Some(ActivityStatus::Failed),
        });

        assert_eq!(
            trigger,
            Some(ActivityCompletionTrigger {
                id,
                status: ActivityStatus::Failed,
            })
        );
        assert_eq!(duplicate, None);
    }

    #[test]
    fn activity_completion_trigger_skips_missing_or_non_terminal_updates() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("tool-1");

        assert_eq!(
            state.apply_activity_event(ActivityEvent::Finished {
                id: id.clone(),
                status: ActivityStatus::Success,
                metadata: None,
            }),
            None
        );
        assert_eq!(
            state.apply_activity_event(ActivityEvent::FinalPreview {
                id,
                preview: "still running".to_string(),
                metadata: None,
                status: Some(ActivityStatus::Running),
            }),
            None
        );
    }

    #[test]
    fn activity_detail_cache_updates_after_selected_node_changes() {
        let mut state = MissionControlState::default();
        for label in ["first", "second"] {
            state.apply_activity_event(ActivityEvent::Started {
                id: ActivityId::new(label),
                parent_id: None,
                kind: ActivityKind::Tool,
                status: ActivityStatus::Running,
                metadata: ActivityMetadata::new(label),
            });
        }
        state.selected = 0;
        assert!(state.selected_activity_text().contains("label: first"));

        state.selected = 1;

        assert!(state.selected_activity_text().contains("label: second"));
    }

    #[test]
    fn activity_render_cache_clears_on_reset() {
        let mut state = MissionControlState::default();
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("tool-1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("read file"),
        });
        let _ = state.visible_nodes();
        let _ = state.selected_activity_display_lines();
        assert!(state.activity_render_cache.borrow().visible_nodes.is_some());
        assert!(
            state
                .activity_render_cache
                .borrow()
                .selected_detail
                .is_some()
        );

        state.reset_for_new_session();

        assert!(state.nodes.is_empty());
        assert!(state.activity_render_cache.borrow().visible_nodes.is_none());
        assert!(
            state
                .activity_render_cache
                .borrow()
                .selected_detail
                .is_none()
        );
    }

    #[test]
    fn activity_tree_cache_invalidates_after_expansion_change() {
        let mut state = MissionControlState::default();
        let parent = ActivityId::new("parent");
        state.apply_activity_event(ActivityEvent::Started {
            id: parent.clone(),
            parent_id: None,
            kind: ActivityKind::SubagentBatch,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("parent"),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("child"),
            parent_id: Some(parent.clone()),
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("child"),
        });
        assert_eq!(state.visible_nodes().len(), 2);
        state.selected = 0;

        assert!(state.click_activity_tree_row(0, 5));

        assert_eq!(state.visible_nodes().len(), 1);
    }

    #[test]
    fn activity_tree_shows_subagent_reasoning_lines_as_children() {
        let mut state = MissionControlState::default();
        let task = ActivityId::new("subagents/g1");
        state.apply_activity_event(ActivityEvent::Started {
            id: task.clone(),
            parent_id: None,
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("g1 · inspect"),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("subagents/g1/reasoning/1"),
            parent_id: Some(task.clone()),
            kind: ActivityKind::Assistant,
            status: ActivityStatus::Success,
            metadata: ActivityMetadata {
                label: "reasoning: checked inputs".to_string(),
                detail: Some("checked inputs".to_string()),
                fields: Vec::new(),
            },
        });

        let visible = state.visible_nodes();
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0], (0, task));
        assert_eq!(visible[1].0, 1);
        state.selected = 1;
        let detail = state.selected_activity_text();
        assert!(
            detail.contains("label: reasoning: checked inputs"),
            "{detail}"
        );
        assert!(detail.contains("summary: checked inputs"), "{detail}");
    }

    #[test]
    fn cached_transcript_lines_match_uncached_projection() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "show markdown".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "# Title\n\n- item".to_string(),
        });

        let cached = state.cached_transcript_lines(80);
        let uncached = super::super::render::transcript::uncached_transcript_lines(&state, 80);
        assert_eq!(
            cached_render_line_text(&cached),
            cached_render_line_text(&uncached)
        );
    }

    #[test]
    fn cached_transcript_lines_reuses_width_cache() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "first".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "one".to_string(),
        });
        let first = state.cached_transcript_lines(80);
        assert!(
            state
                .transcript_cache
                .borrow()
                .visual_lines
                .contains_key(&80)
        );

        let second = state.cached_transcript_lines(80);
        assert_eq!(
            cached_render_line_text(&first),
            cached_render_line_text(&second)
        );

        let narrow = state.cached_transcript_lines(20);
        assert!(
            state
                .transcript_cache
                .borrow()
                .visual_lines
                .contains_key(&20)
        );
        assert_ne!(
            cached_render_line_text(&second),
            cached_render_line_text(&narrow)
        );
        assert!(cached_render_line_text(&second).contains('╭'));
        assert!(!cached_render_line_text(&narrow).contains('╭'));
    }

    #[test]
    fn activity_events_reproject_only_affected_linked_transcript_card() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "first".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "historical answer".to_string(),
        });
        let call = test_tool_call(
            "call_read",
            "read",
            serde_json::json!({"path":"src/lib.rs"}),
        );
        let id = ActivityId::new(call.id.clone());
        apply_tool_started(&mut state, call, "read src/lib.rs");
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("read src/lib.rs"),
        });
        state.apply_activity_event(ActivityEvent::Delta {
            id: id.clone(),
            preview: "initial preview".to_string(),
        });
        let _ = state.cached_transcript_lines(80);

        reset_project_entry_count_for_test();
        state.apply_activity_event(ActivityEvent::Delta {
            id: id.clone(),
            preview: "\nfresh preview".to_string(),
        });
        let rendered = cached_render_line_text(&state.cached_transcript_lines(80));

        assert_eq!(project_entry_count_for_test(), 1);
        assert!(rendered.contains("historical answer"), "{rendered}");
        assert!(rendered.contains("fresh preview"), "{rendered}");

        reset_project_entry_count_for_test();
        state.apply_activity_event(ActivityEvent::Finished {
            id: id.clone(),
            status: ActivityStatus::Success,
            metadata: None,
        });
        let _ = state.cached_transcript_lines(80);

        assert_eq!(project_entry_count_for_test(), 1);
        assert_eq!(
            projected_card_status(&state, 2),
            Some(super::super::transcript_cards::TranscriptCardStatus::Success)
        );

        reset_project_entry_count_for_test();
        state.apply_activity_event(ActivityEvent::Delta {
            id: ActivityId::new("unrelated"),
            preview: "noise".to_string(),
        });
        let rendered = cached_render_line_text(&state.cached_transcript_lines(80));

        assert_eq!(project_entry_count_for_test(), 0);
        assert!(rendered.contains("historical answer"), "{rendered}");
        assert!(rendered.contains("fresh preview"), "{rendered}");
    }

    #[test]
    fn descendant_activity_event_reprojects_only_parent_linked_transcript_card() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "historical answer".to_string(),
        });
        let call = parallel_subagents_call();
        let parent = ActivityId::new(call.id.clone());
        let child = ActivityId::new("call_subagents/g1");
        apply_tool_started(&mut state, call, "parallel_subagents • 2 tasks");
        state.apply_activity_event(ActivityEvent::Started {
            id: parent.clone(),
            parent_id: None,
            kind: ActivityKind::SubagentBatch,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("parallel_subagents • 2 tasks"),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: child.clone(),
            parent_id: Some(parent),
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("g1 inspect"),
        });
        let _ = state.cached_transcript_lines(80);

        reset_project_entry_count_for_test();
        state.apply_activity_event(ActivityEvent::Delta {
            id: child,
            preview: "child preview".to_string(),
        });
        let rendered = cached_render_line_text(&state.cached_transcript_lines(80));

        assert_eq!(project_entry_count_for_test(), 1);
        assert!(rendered.contains("historical answer"), "{rendered}");
        assert!(rendered.contains("child preview"), "{rendered}");
    }

    #[test]
    fn cached_transcript_lines_reprojects_only_changed_transcript_card() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "first".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "historical answer".to_string(),
        });
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "second".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "draft".to_string(),
        });
        let _ = state.cached_transcript_lines(80);

        reset_project_entry_count_for_test();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: " update".to_string(),
        });
        let rendered = cached_render_line_text(&state.cached_transcript_lines(80));

        assert_eq!(project_entry_count_for_test(), 1);
        assert!(rendered.contains("historical answer"));
        assert!(rendered.contains("draft update"));

        let call = test_tool_call(
            "call_read",
            "read",
            serde_json::json!({"path":"src/lib.rs"}),
        );
        apply_tool_started(&mut state, call.clone(), "read src/lib.rs");
        let _ = state.cached_transcript_lines(80);

        reset_project_entry_count_for_test();
        apply_tool_result(
            &mut state,
            call,
            test_tool_result("read", true, "done", serde_json::json!({"bytes":4})),
        );
        let rendered = cached_render_line_text(&state.cached_transcript_lines(80));

        assert_eq!(project_entry_count_for_test(), 1);
        assert!(rendered.contains("historical answer"));
        assert!(rendered.contains("read"));
    }

    #[test]
    fn transcript_selection_uses_cached_visual_text() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "hello world".to_string(),
        });
        let text = state.transcript_visual_text();
        let start = text.find("hello").unwrap();
        let end = start + "hello".len();
        state.start_selection(TuiPane::Transcript, TextPosition::new(start, 0, 0));
        state.update_selection(TuiPane::Transcript, TextPosition::new(end, 0, 5));

        assert_eq!(
            state.finish_selection(TuiPane::Transcript).as_deref(),
            Some("hello")
        );
    }

    #[test]
    fn activity_tree_selects_new_tail_when_following_tail() {
        let mut state = MissionControlState::default();
        for index in 0..6 {
            state.apply_activity_event(ActivityEvent::Started {
                id: ActivityId::new(format!("tool-{index}")),
                parent_id: None,
                kind: ActivityKind::Tool,
                status: ActivityStatus::Running,
                metadata: ActivityMetadata::new(format!("tool {index}")),
            });
        }

        assert_eq!(state.selected, 5);
        assert_eq!(state.activity_tree_render_scroll(3), 3);
    }

    #[test]
    fn optimization_harness_projects_large_activity_tree_without_dropping_nodes() {
        // Large count is fixture data for optimization measurement, not a runtime ceiling.
        let mut state = MissionControlState::default();
        let root_id = ActivityId::new("root");
        state.apply_activity_event(ActivityEvent::Started {
            id: root_id.clone(),
            parent_id: None,
            kind: ActivityKind::SubagentBatch,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("root"),
        });
        let child_count = 512;
        for index in 0..child_count {
            state.apply_activity_event(ActivityEvent::Started {
                id: ActivityId::new(format!("child-{index}")),
                parent_id: Some(root_id.clone()),
                kind: ActivityKind::Tool,
                status: ActivityStatus::Running,
                metadata: ActivityMetadata {
                    label: format!("child {index}"),
                    detail: Some(format!("detail {index}")),
                    fields: vec![("index".to_string(), index.to_string())],
                },
            });
        }

        let visible = state.visible_nodes();
        state.selected = child_count;
        let selected_text = state.selected_activity_text();

        assert_eq!(visible.len(), child_count + 1);
        assert_eq!(visible[0], (0, root_id));
        assert_eq!(visible[child_count].0, 1);
        assert!(selected_text.contains(&format!("child {}", child_count - 1)));
        assert!(selected_text.contains(&format!("detail {}", child_count - 1)));
    }

    #[test]
    fn activity_tree_auto_scrolls_to_new_tail_on_append() {
        let mut state = MissionControlState::default();
        for index in 0..4 {
            state.apply_activity_event(ActivityEvent::Started {
                id: ActivityId::new(format!("tool-{index}")),
                parent_id: None,
                kind: ActivityKind::Tool,
                status: ActivityStatus::Running,
                metadata: ActivityMetadata::new(format!("tool {index}")),
            });
        }
        assert_eq!(state.activity_tree_render_scroll(3), 1);

        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("tool-4"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("tool 4"),
        });

        assert_eq!(state.selected, 4);
        assert_eq!(state.activity_scroll, usize::MAX);
        assert_eq!(state.activity_tree_render_scroll(3), 2);
    }

    #[test]
    fn activity_tree_follows_after_manual_scroll_returns_to_bottom() {
        let mut state = MissionControlState::default();
        for index in 0..10 {
            state.apply_activity_event(ActivityEvent::Started {
                id: ActivityId::new(format!("tool-{index}")),
                parent_id: None,
                kind: ActivityKind::Tool,
                status: ActivityStatus::Running,
                metadata: ActivityMetadata::new(format!("tool {index}")),
            });
        }
        assert_eq!(state.activity_tree_render_scroll(3), 7);

        assert!(state.scroll_activity_tree_up_by(5, 3));
        assert_eq!(state.activity_tree_render_scroll(3), 2);
        assert_eq!(state.selected, 9);
        assert!(!state.activity_follow_tail);

        assert!(state.scroll_activity_tree_down_by(5, 3));
        assert_eq!(state.activity_tree_render_scroll(3), 7);
        assert_eq!(state.selected, 9);
        assert!(state.activity_follow_tail);

        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("tool-10"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("tool 10"),
        });

        assert_eq!(state.selected, 10);
        assert_eq!(state.activity_tree_render_scroll(3), 8);
    }

    #[test]
    fn activity_tree_render_scroll_keeps_viewport_when_selection_is_offscreen() {
        let mut state = MissionControlState::default();
        for index in 0..10 {
            state.apply_activity_event(ActivityEvent::Started {
                id: ActivityId::new(format!("tool-{index}")),
                parent_id: None,
                kind: ActivityKind::Tool,
                status: ActivityStatus::Running,
                metadata: ActivityMetadata::new(format!("tool {index}")),
            });
        }
        state.selected = 0;
        state.activity_scroll = 5;

        assert_eq!(state.activity_tree_render_scroll(3), 5);
        assert_eq!(state.selected_activity_id().unwrap().as_str(), "tool-0");
    }

    #[test]
    fn activity_tree_append_preserves_manual_selection() {
        let mut state = MissionControlState::default();
        for index in 0..4 {
            state.apply_activity_event(ActivityEvent::Started {
                id: ActivityId::new(format!("tool-{index}")),
                parent_id: None,
                kind: ActivityKind::Tool,
                status: ActivityStatus::Running,
                metadata: ActivityMetadata::new(format!("tool {index}")),
            });
        }
        state.selected = 1;

        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("tool-4"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("tool 4"),
        });

        assert_eq!(state.selected, 1);
    }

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

    fn test_tool_call(
        id: &str,
        name: &str,
        arguments: serde_json::Value,
    ) -> crate::providers::ToolCall {
        crate::providers::ToolCall {
            id: id.to_string(),
            name: name.to_string(),
            arguments,
        }
    }

    fn test_tool_result(
        name: &str,
        success: bool,
        content: &str,
        metadata: serde_json::Value,
    ) -> crate::tools::ToolResult {
        crate::tools::ToolResult {
            tool_name: name.to_string(),
            success,
            content: content.to_string(),
            metadata,
            display: crate::tools::ToolResultDisplay::default(),
        }
    }

    fn apply_tool_result(
        state: &mut MissionControlState,
        call: crate::providers::ToolCall,
        result: crate::tools::ToolResult,
    ) {
        let summary = crate::output::tool_display_summary(&call, &result);
        state.apply_output_event(&OutputEvent::ToolResult {
            call: Box::new(call),
            result: Box::new(result),
            summary: Box::new(summary),
        });
    }

    fn apply_tool_started(
        state: &mut MissionControlState,
        call: crate::providers::ToolCall,
        label: &str,
    ) {
        state.apply_output_event(&OutputEvent::ToolStarted {
            call: Box::new(call),
            label: label.to_string(),
        });
    }

    fn parallel_subagents_call() -> crate::providers::ToolCall {
        test_tool_call(
            "call_subagents",
            "parallel_subagents",
            serde_json::json!({
                "tasks": [
                    {"identity":"frontend-dev"},
                    {"agent":"reviewer"}
                ]
            }),
        )
    }

    #[test]
    fn write_tool_transcript_pending_row_resolves_to_success_without_duplicate() {
        let mut state = MissionControlState::default();
        let call = test_tool_call(
            "call_write",
            "write",
            serde_json::json!({"path":"file.txt","content":"secret payload"}),
        );

        apply_tool_started(&mut state, call.clone(), "write file.txt");
        assert_eq!(state.transcript.len(), 1);
        assert!(state.transcript[0].contains("tool: ⟳ write file.txt • writing • 14 bytes"));
        assert!(!state.transcript[0].contains("secret payload"));

        apply_tool_result(
            &mut state,
            call,
            test_tool_result(
                "write",
                true,
                "wrote 14 bytes",
                serde_json::json!({"bytes":14}),
            ),
        );
        assert_eq!(state.transcript.len(), 1);
        assert!(state.transcript[0].contains("tool: ✓ write file.txt • 14 bytes"));
        assert!(state.active_tool_transcripts.is_empty());
    }

    #[test]
    fn edit_tool_transcript_pending_row_resolves_to_failure_without_duplicate() {
        let mut state = MissionControlState::default();
        let call = test_tool_call(
            "call_edit",
            "edit",
            serde_json::json!({"path":"file.txt","edits":[{"oldText":"secret","newText":"other"}]}),
        );

        apply_tool_started(&mut state, call.clone(), "edit file.txt");
        assert_eq!(state.transcript.len(), 1);
        assert!(state.transcript[0].contains("tool: ⟳ edit file.txt • running • 1 edit"));
        assert!(!state.transcript[0].contains("oldText"));
        assert!(!state.transcript[0].contains("newText"));
        assert!(!state.transcript[0].contains("secret"));

        apply_tool_result(
            &mut state,
            call,
            test_tool_result("edit", false, "missing text", serde_json::json!({})),
        );
        assert_eq!(state.transcript.len(), 1);
        assert!(state.transcript[0].contains("tool: ✗ edit file.txt • 1 edit"));
        assert!(state.active_tool_transcripts.is_empty());
    }

    #[test]
    fn skill_reference_tool_started_transcript_includes_reference_path() {
        let mut state = MissionControlState::default();
        let call = test_tool_call(
            "call_skill_ref",
            "skill",
            serde_json::json!({"name":"rust-dev","reference":"references/checklist.md"}),
        );

        apply_tool_started(&mut state, call, "skill rust-dev");

        assert_eq!(state.transcript.len(), 1);
        assert_eq!(
            state.transcript[0],
            "tool: ⟳ skill rust-dev • running • reference references/checklist.md"
        );
    }

    #[test]
    fn skill_reference_tool_result_transcript_includes_reference_path() {
        let mut state = MissionControlState::default();
        let call = test_tool_call(
            "call_skill_ref",
            "skill",
            serde_json::json!({"name":"rust-dev","reference":"references/checklist.md"}),
        );

        apply_tool_result(
            &mut state,
            call,
            test_tool_result(
                "skill",
                true,
                "# Checklist",
                serde_json::json!({"kind":"reference","reference":"references/checklist.md"}),
            ),
        );

        assert_eq!(
            state.transcript,
            vec!["tool: ✓ skill rust-dev • reference references/checklist.md".to_string()]
        );
    }

    #[test]
    fn skill_reference_activity_start_keeps_running_transcript_metadata() {
        let mut state = MissionControlState::default();
        let call = test_tool_call(
            "call_skill_ref",
            "skill",
            serde_json::json!({"name":"rust-dev","reference":"references/checklist.md"}),
        );
        let id = ActivityId::new("call_skill_ref");

        apply_tool_started(&mut state, call, "skill rust-dev");
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata {
                label: "skill rust-dev".to_string(),
                detail: None,
                fields: vec![(
                    "reference".to_string(),
                    "references/checklist.md".to_string(),
                )],
            },
        });

        assert_eq!(
            state.transcript[0],
            "tool: ⟳ skill rust-dev • running • reference references/checklist.md"
        );
        assert_eq!(
            state.nodes[&id].metadata.fields,
            vec![(
                "reference".to_string(),
                "references/checklist.md".to_string()
            )]
        );
        let detail = state.selected_activity_text();
        assert!(
            detail.contains("reference: references/checklist.md"),
            "{detail}"
        );
    }

    #[test]
    fn skill_reference_activity_metadata_includes_reference_path_after_result() {
        let mut state = MissionControlState::default();
        let call = test_tool_call(
            "call_skill_ref",
            "skill",
            serde_json::json!({"name":"rust-dev","reference":"references/checklist.md"}),
        );
        let id = ActivityId::new("call_skill_ref");

        apply_tool_result(
            &mut state,
            call,
            test_tool_result(
                "skill",
                true,
                "# Checklist",
                serde_json::json!({"kind":"reference","reference":"references/checklist.md"}),
            ),
        );

        let node = state.nodes.get(&id).unwrap();
        assert_eq!(
            node.metadata.fields,
            vec![(
                "reference".to_string(),
                "references/checklist.md".to_string()
            )]
        );
        let detail = state.selected_activity_text();
        assert!(
            detail.contains("reference: references/checklist.md"),
            "{detail}"
        );
        assert!(
            detail.contains("REFERENCE: references/checklist.md"),
            "{detail}"
        );
        assert!(!detail.contains("TOOL START"), "{detail}");
        assert!(!detail.contains("KIND: reference"), "{detail}");
    }

    #[test]
    fn skill_tool_transcript_card_omits_duplicate_metadata_prefix_and_truncation_marker() {
        let mut state = MissionControlState::default();
        let call = test_tool_call(
            "call_skill_ref",
            "skill",
            serde_json::json!({"name":"cli-defuddle","reference":"SKILL.md"}),
        );

        apply_tool_result(
            &mut state,
            call,
            test_tool_result(
                "skill",
                true,
                &"# Skill body\n".repeat(300),
                serde_json::json!({"kind":"skill","reference":"SKILL.md"}),
            ),
        );

        let visual = state.transcript_visual_text();
        assert!(
            visual.contains("STATUS: success\n  SKILL: cli-defuddle\n  REFERENCE: SKILL.md"),
            "{visual}"
        );
        assert!(!visual.contains("reference SKILL.md\n  STATUS"), "{visual}");
        assert!(!visual.contains("TOOL START"), "{visual}");
        assert!(!visual.contains("activity preview truncated"), "{visual}");
        assert!(!visual.contains("# Skill body"), "{visual}");
    }

    #[test]
    fn write_activity_node_starts_writing_and_finishes_success_with_same_id() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("call_write");
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Writing,
            metadata: ActivityMetadata {
                label: "write file.txt".to_string(),
                detail: None,
                fields: vec![("bytes".to_string(), "14".to_string())],
            },
        });

        assert_eq!(state.roots, vec![id.clone()]);
        assert_eq!(state.nodes[&id].status, ActivityStatus::Writing);
        assert_eq!(state.nodes[&id].metadata.fields[0].1, "14");
        assert!(state.selected_activity_text().contains("WRITING"));

        state.apply_activity_event(ActivityEvent::Finished {
            id: id.clone(),
            status: ActivityStatus::Success,
            metadata: Some(ActivityMetadata {
                label: "write file.txt".to_string(),
                detail: None,
                fields: vec![("bytes".to_string(), "14".to_string())],
            }),
        });

        assert_eq!(state.roots, vec![id.clone()]);
        assert_eq!(state.nodes.len(), 1);
        assert_eq!(state.nodes[&id].status, ActivityStatus::Success);
    }

    #[test]
    fn edit_activity_node_starts_running_and_finishes_failed_with_same_id() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("call_edit");
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata {
                label: "edit file.txt".to_string(),
                detail: None,
                fields: vec![("edit_count".to_string(), "1".to_string())],
            },
        });
        state.apply_activity_event(ActivityEvent::Finished {
            id: id.clone(),
            status: ActivityStatus::Failed,
            metadata: Some(ActivityMetadata {
                label: "edit file.txt".to_string(),
                detail: None,
                fields: vec![("edit_count".to_string(), "1".to_string())],
            }),
        });

        assert_eq!(state.roots, vec![id.clone()]);
        assert_eq!(state.nodes.len(), 1);
        assert_eq!(state.nodes[&id].status, ActivityStatus::Failed);
        let debug = format!("{:?}", state.nodes[&id].metadata);
        assert!(!debug.contains("oldText"));
        assert!(!debug.contains("newText"));
    }

    #[test]
    fn parallel_subagents_transcript_start_creates_live_task_rows() {
        let mut state = MissionControlState::default();

        apply_tool_started(
            &mut state,
            parallel_subagents_call(),
            "parallel_subagents • 2 tasks",
        );

        assert_eq!(state.transcript.len(), 1);
        let entry = &state.transcript[0];
        assert!(entry.contains("tool: ⟳ parallel_subagents • 2 tasks • starting"));
        assert!(entry.contains("├─ g1 • identity frontend-dev • queued"));
        assert!(entry.contains("└─ g2 • agent reviewer • queued"));
    }

    #[test]
    fn parallel_subagents_transcript_usage_update_renders_live_task_context() {
        let mut state = MissionControlState::default();
        apply_tool_started(
            &mut state,
            parallel_subagents_call(),
            "parallel_subagents • 2 tasks",
        );
        let task = ActivityId::new("call_subagents/g1");
        state.apply_activity_event(ActivityEvent::Started {
            id: task.clone(),
            parent_id: Some(ActivityId::new("call_subagents")),
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("g1 inspect"),
        });

        state.apply_activity_event(ActivityEvent::UsageUpdate {
            id: task.clone(),
            current_tokens: 13_000,
            max_tokens: 128_000,
            reasoning_tokens: Some(99),
            source: ContextUsageSource::ProviderExact,
            request_sequence: 1,
        });
        state.apply_activity_event(ActivityEvent::UsageUpdate {
            id: task,
            current_tokens: 10,
            max_tokens: 128_000,
            reasoning_tokens: None,
            source: ContextUsageSource::FallbackProjection,
            request_sequence: 1,
        });

        let entry = &state.transcript[0];
        assert!(
            entry.contains("g1 • identity frontend-dev • running • ctx 10%/128k • thinking 99")
        );
        assert!(entry.contains("g2 • agent reviewer • queued"));
    }

    #[test]
    fn parallel_subagents_result_transcript_includes_total_tokens() {
        let mut state = MissionControlState::default();
        let call = parallel_subagents_call();
        apply_tool_started(&mut state, call.clone(), "parallel_subagents • 2 tasks");
        apply_tool_result(
            &mut state,
            call,
            test_tool_result(
                "parallel_subagents",
                true,
                "child output sk-childSecret123456",
                serde_json::json!({"summary":{"total":2,"completed":2,"failed":0,"total_tokens":12345}}),
            ),
        );

        let entry = &state.transcript[0];
        assert!(entry.contains("12345 tokens"), "{entry}");
        assert!(!entry.contains("sk-childSecret123456"), "{entry}");
    }

    #[test]
    fn parallel_subagents_transcript_read_start_stays_single_line() {
        let mut state = MissionControlState::default();

        apply_tool_started(
            &mut state,
            test_tool_call(
                "call_read",
                "read",
                serde_json::json!({"path":"src/lib.rs"}),
            ),
            "read src/lib.rs",
        );

        assert_eq!(state.transcript, vec!["tool: ⟳ read src/lib.rs • starting"]);
    }

    #[test]
    fn parallel_subagents_transcript_tracks_recent_activity_and_bounds_to_three() {
        let mut state = MissionControlState::default();
        apply_tool_started(
            &mut state,
            parallel_subagents_call(),
            "parallel_subagents • 2 tasks",
        );
        let parent = ActivityId::new("call_subagents");
        let task = ActivityId::new("call_subagents/g1");
        state.apply_activity_event(ActivityEvent::Started {
            id: task.clone(),
            parent_id: Some(parent),
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("g1 inspect"),
        });

        for (index, label) in ["read a", "bash b", "assistant", "read d"]
            .iter()
            .enumerate()
        {
            state.apply_activity_event(ActivityEvent::Started {
                id: ActivityId::new(format!("call_subagents/g1/activity-{index}")),
                parent_id: Some(task.clone()),
                kind: if *label == "assistant" {
                    ActivityKind::Assistant
                } else {
                    ActivityKind::Tool
                },
                status: ActivityStatus::Running,
                metadata: ActivityMetadata::new(*label),
            });
        }

        let entry = &state.transcript[0];
        assert!(entry.contains("g1 • identity frontend-dev • running"));
        assert!(!entry.contains("started g1 inspect"));
        assert!(!entry.contains("tool: read a"));
        assert!(entry.contains("tool: bash b"));
        assert!(entry.contains("assistant: assistant"));
        assert!(entry.contains("tool: read d"));
        assert_eq!(entry.matches("  │  • ").count(), 3);
    }

    #[test]
    fn parallel_subagents_transcript_maps_parent_id_child_activity_to_owner_task() {
        let mut state = MissionControlState::default();
        apply_tool_started(
            &mut state,
            parallel_subagents_call(),
            "parallel_subagents • 2 tasks",
        );
        let parent = ActivityId::new("call_subagents");
        let task = ActivityId::new("call_subagents/g1");
        state.apply_activity_event(ActivityEvent::Started {
            id: task.clone(),
            parent_id: Some(parent),
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("g1 inspect"),
        });

        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("write_1"),
            parent_id: Some(task),
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("write src/lib.rs"),
        });

        let entry = &state.transcript[0];
        assert!(entry.contains("g1 • identity frontend-dev • running"));
        assert!(entry.contains("tool: write src/lib.rs"));
        assert!(!entry.contains("g2 • agent reviewer • running"));
    }

    #[test]
    fn parallel_subagents_transcript_failed_task_updates_row_and_keeps_recent_bounded() {
        let mut state = MissionControlState::default();
        apply_tool_started(
            &mut state,
            parallel_subagents_call(),
            "parallel_subagents • 2 tasks",
        );
        let task = ActivityId::new("call_subagents/g1");
        state.apply_activity_event(ActivityEvent::Started {
            id: task.clone(),
            parent_id: Some(ActivityId::new("call_subagents")),
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("g1 inspect"),
        });
        for index in 0..3 {
            state.apply_activity_event(ActivityEvent::FinalPreview {
                id: ActivityId::new(format!("call_subagents/g1/final-{index}")),
                preview: "secret child output should not be used here".to_string(),
                metadata: Some(ActivityMetadata {
                    label: format!("child {index}"),
                    detail: Some(format!("detail {index}")),
                    fields: Vec::new(),
                }),
                status: Some(ActivityStatus::Success),
            });
        }
        state.apply_activity_event(ActivityEvent::Finished {
            id: task,
            status: ActivityStatus::Failed,
            metadata: None,
        });

        let entry = &state.transcript[0];
        assert!(entry.contains("g1 • identity frontend-dev • failed"));
        assert!(entry.contains("finished: failed"));
        assert!(!entry.contains("secret child output"));
        assert!(entry.matches("  │  • ").count() <= 3);
    }

    #[test]
    fn parallel_subagents_transcript_tool_result_replaces_live_rows() {
        let mut state = MissionControlState::default();
        apply_tool_started(
            &mut state,
            parallel_subagents_call(),
            "parallel_subagents • 2 tasks",
        );
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("call_subagents/g1"),
            parent_id: Some(ActivityId::new("call_subagents")),
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("g1 inspect"),
        });

        apply_tool_result(
            &mut state,
            parallel_subagents_call(),
            test_tool_result(
                "parallel_subagents",
                true,
                "safe aggregate",
                serde_json::json!({"completed":2}),
            ),
        );

        assert_eq!(state.transcript.len(), 1);
        let entry = &state.transcript[0];
        assert!(entry.starts_with("tool: ✓ parallel_subagents"));
        assert!(!entry.contains("queued"));
        assert!(!entry.contains("running"));
        assert!(!entry.contains("g1 inspect"));
    }

    #[test]
    fn tool_result_detail_uses_formatted_success_output() {
        let mut state = MissionControlState::default();
        let call = test_tool_call(
            "call_read",
            "read",
            serde_json::json!({"path":"file.txt","offset":2,"limit":3}),
        );
        let id = ActivityId::new(call.id.clone());
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("read file.txt"),
        });

        apply_tool_result(
            &mut state,
            call,
            test_tool_result("read", true, "hello", serde_json::json!({})),
        );

        let detail = state.selected_activity_text();
        assert!(!detail.contains("TOOL START"));
        assert!(detail.contains("STATUS: success"));
        assert!(detail.contains("PATH: file.txt"));
        assert!(detail.contains("OUTPUT:\nhello"));
        assert!(!detail.contains("TOOL END"));
        assert_eq!(
            state.nodes.get(&id).unwrap().status,
            ActivityStatus::Success
        );
    }

    #[test]
    fn multi_file_read_result_detail_and_transcript_show_path_values() {
        let mut state = MissionControlState::default();
        let call = test_tool_call(
            "call_read_multi",
            "read",
            serde_json::json!({"paths":["a.txt", "b.txt"],"limit":2}),
        );

        apply_tool_result(
            &mut state,
            call,
            test_tool_result(
                "read",
                true,
                "--- FILE: a.txt ---\na\n--- FILE: b.txt ---\nb",
                serde_json::json!({}),
            ),
        );

        let detail = state.selected_activity_text();
        assert!(detail.contains("STATUS: success"), "{detail}");
        assert!(detail.contains("PATHS: a.txt, b.txt"), "{detail}");
        assert!(detail.contains("LIMIT: 2"), "{detail}");
        assert!(!detail.contains("TOOL START"), "{detail}");
        assert!(!detail.contains("TOOL END"), "{detail}");
        assert!(!detail.contains("activity preview truncated"), "{detail}");

        let visual = state.transcript_visual_text();
        assert!(visual.contains("PATHS: a.txt, b.txt"), "{visual}");
        assert!(!visual.contains("TOOL START"), "{visual}");
        assert!(!visual.contains("activity preview truncated"), "{visual}");
    }

    #[test]
    fn write_tool_result_detail_includes_destination_path_and_written_data() {
        let mut state = MissionControlState::default();
        let call = test_tool_call(
            "call_write",
            "write",
            serde_json::json!({"path":"file.txt","content":"hello\nworld"}),
        );
        apply_tool_result(
            &mut state,
            call,
            test_tool_result(
                "write",
                true,
                "wrote 11 bytes",
                serde_json::json!({"bytes":11}),
            ),
        );

        let detail = state.selected_activity_text();
        assert!(detail.contains("PATH: file.txt"));
        assert!(detail.contains("DESTINATION_FILE: file.txt"));
        assert!(
            detail.contains("WRITTEN_DATA:\nhello\nworld\nOUTPUT:"),
            "{detail}"
        );
        assert!(detail.contains("OUTPUT:\nwrote 11 bytes"));
    }

    #[test]
    fn edit_tool_result_detail_includes_display_diff() {
        let mut state = MissionControlState::default();
        let call = test_tool_call(
            "call_edit_diff",
            "edit",
            serde_json::json!({"path":"a.txt","edits":[{"oldText":"old","newText":"new"}]}),
        );
        let mut result = test_tool_result(
            "edit",
            true,
            "applied 1 edits",
            serde_json::json!({"path":"a.txt","edits":1}),
        );
        result.display.edit_diff = Some(
            "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1,1 +1,1 @@\n-old\n+new"
                .to_string(),
        );
        apply_tool_result(&mut state, call, result);

        let detail = state.selected_activity_text();
        assert!(detail.contains("EDIT_COUNT: 1"), "{detail}");
        assert!(
            detail.contains("DIFF:\ndiff --git a/a.txt b/a.txt"),
            "{detail}"
        );
        assert!(detail.contains("-old"), "{detail}");
        assert!(detail.contains("+new"), "{detail}");
    }

    #[test]
    fn write_tool_result_detail_redacts_sensitive_written_data() {
        let mut state = MissionControlState::default();
        let secret = "sk-testSecret123456";
        let call = test_tool_call(
            "call_write",
            "write",
            serde_json::json!({"path":"file.txt","content":format!("token={secret}")}),
        );
        apply_tool_result(
            &mut state,
            call,
            test_tool_result("write", true, "wrote", serde_json::json!({"bytes":27})),
        );

        let detail = state.selected_activity_text();
        assert!(
            detail.contains("WRITTEN_DATA:\ntoken=<redacted>"),
            "{detail}"
        );
        assert!(!detail.contains(secret), "{detail}");
    }

    #[test]
    fn tool_result_detail_uses_formatted_failure_output_and_redacts_secrets() {
        let mut state = MissionControlState::default();
        let secret = "sk-testSecret123456";
        let call = test_tool_call(
            "call_bash",
            "bash",
            serde_json::json!({"command":format!("echo {secret}"),"timeout":9}),
        );
        apply_tool_result(
            &mut state,
            call,
            test_tool_result(
                "bash",
                false,
                &format!("token={secret}\nboom"),
                serde_json::json!({"exit_code":1}),
            ),
        );

        let detail = state.selected_activity_text();
        assert!(!detail.contains("TOOL START"));
        assert!(detail.contains("STATUS: failure"));
        assert!(detail.contains("OUTPUT:\ntoken=<redacted>\nboom"));
        assert!(!detail.contains(secret));
    }

    #[test]
    fn activity_final_preview_updates_selected_child_detail() {
        let mut state = MissionControlState::default();
        let parent = ActivityId::new("parent");
        let child = ActivityId::new("child_tool");
        state.apply_activity_event(ActivityEvent::Started {
            id: parent.clone(),
            parent_id: None,
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("g1"),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: child.clone(),
            parent_id: Some(parent.clone()),
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("bash old"),
        });
        state.apply_activity_event(ActivityEvent::Delta {
            id: child.clone(),
            preview: "stale preview".to_string(),
        });
        state.apply_activity_event(ActivityEvent::Finished {
            id: child.clone(),
            status: ActivityStatus::Failed,
            metadata: None,
        });
        state.selected = 1;

        state.apply_activity_event(ActivityEvent::FinalPreview {
            id: child.clone(),
            preview: "STATUS: failure\nOUTPUT:\nerror detail\n".to_string(),
            metadata: Some(ActivityMetadata {
                label: "bash failing-command".to_string(),
                detail: Some("bash preview: final output only".to_string()),
                fields: vec![("exit_code".to_string(), "2".to_string())],
            }),
            status: Some(ActivityStatus::Failed),
        });

        let detail = state.selected_activity_text();
        assert!(detail.contains("label: bash failing-command"));
        assert!(detail.contains("STATUS: failure"));
        assert!(detail.contains("OUTPUT:\nerror detail"));
        assert!(!detail.contains("stale preview"));
        assert_eq!(
            state.nodes.get(&parent).unwrap().status,
            ActivityStatus::Failed
        );
        assert_eq!(state.nodes.get(&child).unwrap().kind, ActivityKind::Tool);
    }

    #[test]
    fn final_preview_replaces_previous_preview() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("tool_replace");
        state.apply_activity_event(ActivityEvent::FinalPreview {
            id: id.clone(),
            preview: "first".to_string(),
            metadata: Some(ActivityMetadata::new("tool")),
            status: Some(ActivityStatus::Success),
        });
        state.apply_activity_event(ActivityEvent::FinalPreview {
            id,
            preview: "second".to_string(),
            metadata: None,
            status: None,
        });

        let detail = state.selected_activity_text();
        assert!(detail.contains("second"));
        assert!(!detail.contains("first"));
    }

    #[test]
    fn session_picker_open_hides_autocomplete_and_clamps_empty_state() {
        let mut state = MissionControlState {
            autocomplete: Some(AutocompleteState {
                candidates: vec![AutocompleteCandidate::slash_command("sessions", "switch")],
                selected: 0,
                token_start: 0,
                token_end: 2,
                token: "/s".into(),
            }),
            ..Default::default()
        };
        state.open_session_picker(Vec::new(), 3);
        let picker = state.modals.session_picker.as_ref().unwrap();
        assert_eq!(picker.selected, 0);
        assert_eq!(picker.scroll, 0);
        assert_eq!(state.selected_session_id(), None);
        assert!(!state.autocomplete_visible());
    }

    #[test]
    fn session_picker_keyboard_navigation_keeps_selection_visible() {
        let mut state = MissionControlState::default();
        state.open_session_picker(
            (0..5)
                .map(|index| SessionPickerRow {
                    id: format!("session-{index}"),
                    label: format!("session-{index}"),
                    is_current: false,
                    preview: None,
                })
                .collect(),
            2,
        );
        for _ in 0..3 {
            state.session_picker_down(2);
        }
        let picker = state.modals.session_picker.as_ref().unwrap();
        assert_eq!(picker.selected, 3);
        assert!(picker.selected >= picker.scroll);
        assert!(picker.selected < picker.scroll + 2);
    }

    #[test]
    fn session_picker_scroll_clamps_at_bounds() {
        let mut state = MissionControlState::default();
        state.open_session_picker(
            (0..2)
                .map(|index| SessionPickerRow {
                    id: format!("session-{index}"),
                    label: format!("session-{index}"),
                    is_current: false,
                    preview: None,
                })
                .collect(),
            1,
        );
        assert!(!state.session_picker_up(1));
        state.session_picker_down(1);
        assert!(!state.session_picker_down(1));
        let picker = state.modals.session_picker.as_ref().unwrap();
        assert_eq!((picker.selected, picker.scroll), (1, 1));
    }

    #[test]
    fn reset_for_new_session_closes_session_picker() {
        let mut state = MissionControlState::default();
        state.open_session_picker(
            vec![SessionPickerRow {
                id: "abc".into(),
                label: "abc".into(),
                is_current: false,
                preview: None,
            }],
            1,
        );
        state.reset_for_new_session();
        assert!(!state.session_picker_visible());
    }

    #[test]
    fn reset_for_new_session_clears_previous_session_display_state() {
        let mut state = MissionControlState {
            selected: 1,
            transcript_scroll: 3,
            context_usage: Some(ContextUsageState {
                current_tokens: 12,
                max_tokens: 34,
                reasoning_tokens: None,
                source: ContextUsageSource::FallbackEstimate,
                request_sequence: 0,
            }),
            activity_scroll: 4,
            detail_scroll: 5,
            help_scroll: 6,
            status: "keep status".to_string(),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            show_help: true,
            autocomplete: Some(AutocompleteState {
                candidates: vec![AutocompleteCandidate::slash_command(
                    "new",
                    "start a new session",
                )],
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
        assert_eq!(state.help_scroll, 0);
        assert!(!state.autocomplete_visible());
        assert!(state.autocomplete_dismissed_token.is_none());
        assert_eq!(state.status, "keep status");
        assert!(state.is_prompt_focused());
        assert!(state.show_help);
    }

    #[test]
    fn thinking_summary_event_appends_distinct_transcript_entry() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
            text: "provider summary".to_string(),
        });

        assert_eq!(
            state.transcript,
            vec!["thinking: provider summary".to_string()]
        );
        assert!(
            state
                .transcript_visual_text()
                .contains("🧠Reasoning Summary")
        );
    }

    #[test]
    fn thinking_summary_deltas_redact_split_secret_preview() {
        let secret = "sentinelThinkingPreview123";
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
            text: "Bear".to_string(),
        });
        state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
            text: "er ".to_string(),
        });
        state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
            text: format!("{secret}\n"),
        });

        let joined = state.transcript.join("\n");
        assert!(joined.contains("Bearer <redacted>"), "{joined}");
        assert!(!joined.contains(secret), "{joined}");
    }

    #[test]
    fn thinking_summary_deltas_update_one_active_transcript_entry() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
            text: "think".to_string(),
        });
        state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
            text: "ing".to_string(),
        });
        state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
            text: "thinking".to_string(),
        });

        assert_eq!(state.transcript, vec!["thinking: thinking".to_string()]);
    }

    #[test]
    fn context_usage_event_stores_reasoning_tokens_when_present() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 12,
            max_tokens: 128,
            reasoning_tokens: Some(34),
            source: ContextUsageSource::ProviderExact,
            request_sequence: 0,
        });

        assert_eq!(
            state.context_usage,
            Some(ContextUsageState {
                current_tokens: 12,
                max_tokens: 128,
                reasoning_tokens: Some(34),
                source: ContextUsageSource::ProviderExact,
                request_sequence: 0,
            })
        );
    }

    #[test]
    fn context_usage_event_updates_state_without_transcript_line() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 12345,
            max_tokens: 128000,
            reasoning_tokens: None,
            source: ContextUsageSource::FallbackEstimate,
            request_sequence: 0,
        });

        assert_eq!(
            state.context_usage,
            Some(ContextUsageState {
                current_tokens: 12345,
                max_tokens: 128000,
                reasoning_tokens: None,
                source: ContextUsageSource::FallbackEstimate,
                request_sequence: 0,
            })
        );
        assert!(state.transcript.is_empty());
    }

    #[test]
    fn update_context_window_preserves_current_token_estimate() {
        let mut state = MissionControlState {
            context_usage: Some(ContextUsageState {
                current_tokens: 12345,
                max_tokens: 128000,
                reasoning_tokens: None,
                source: ContextUsageSource::FallbackEstimate,
                request_sequence: 0,
            }),
            ..Default::default()
        };

        state.update_context_window(196000);

        assert_eq!(
            state.context_usage,
            Some(ContextUsageState {
                current_tokens: 12345,
                max_tokens: 196000,
                reasoning_tokens: None,
                source: ContextUsageSource::FallbackEstimate,
                request_sequence: 0,
            })
        );
    }

    #[test]
    fn context_usage_preserves_nonzero_count_after_tool_result_before_continuation_usage() {
        let call = crate::providers::ToolCall {
            id: "call_read".to_string(),
            name: "read".to_string(),
            arguments: serde_json::json!({"path":"src/lib.rs"}),
        };
        let result = crate::tools::ToolResult {
            tool_name: "read".to_string(),
            success: true,
            content: "contents".to_string(),
            metadata: serde_json::json!({}),
            display: crate::tools::ToolResultDisplay::default(),
        };
        let summary = crate::output::tool_display_summary(&call, &result);
        let mut state = MissionControlState {
            context_usage: Some(ContextUsageState {
                current_tokens: 12345,
                max_tokens: 128000,
                reasoning_tokens: None,
                source: ContextUsageSource::FallbackEstimate,
                request_sequence: 0,
            }),
            ..Default::default()
        };

        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("call_read"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("read src/lib.rs"),
        });
        state.apply_activity_event(ActivityEvent::Finished {
            id: ActivityId::new("call_read"),
            status: ActivityStatus::Success,
            metadata: Some(ActivityMetadata::new("read src/lib.rs")),
        });
        state.apply_output_event(&OutputEvent::ToolResult {
            call: Box::new(call),
            result: Box::new(result),
            summary: Box::new(summary),
        });
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 0,
            max_tokens: 128000,
            reasoning_tokens: None,
            source: ContextUsageSource::FallbackEstimate,
            request_sequence: 0,
        });

        assert_eq!(
            state.context_usage,
            Some(ContextUsageState {
                current_tokens: 12345,
                max_tokens: 128000,
                reasoning_tokens: None,
                source: ContextUsageSource::FallbackEstimate,
                request_sequence: 0,
            })
        );

        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 13000,
            max_tokens: 128000,
            reasoning_tokens: None,
            source: ContextUsageSource::FallbackEstimate,
            request_sequence: 0,
        });

        assert_eq!(
            state.context_usage,
            Some(ContextUsageState {
                current_tokens: 13000,
                max_tokens: 128000,
                reasoning_tokens: None,
                source: ContextUsageSource::FallbackEstimate,
                request_sequence: 0,
            })
        );
    }

    #[test]
    fn context_usage_accepts_initial_zero_without_prior_estimate() {
        let mut state = MissionControlState::default();
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("tool-1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("read"),
        });

        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 0,
            max_tokens: 128000,
            reasoning_tokens: None,
            source: ContextUsageSource::FallbackEstimate,
            request_sequence: 0,
        });

        assert_eq!(
            state.context_usage,
            Some(ContextUsageState {
                current_tokens: 0,
                max_tokens: 128000,
                reasoning_tokens: None,
                source: ContextUsageSource::FallbackEstimate,
                request_sequence: 0,
            })
        );
    }

    #[test]
    fn context_usage_exact_provider_replaces_tokenizer_projection() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 120,
            max_tokens: 1000,
            reasoning_tokens: None,
            source: ContextUsageSource::TokenizerProjection,
            request_sequence: 7,
        });
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 100,
            max_tokens: 1000,
            reasoning_tokens: Some(5),
            source: ContextUsageSource::ProviderExact,
            request_sequence: 7,
        });

        assert_eq!(
            state.context_usage,
            Some(ContextUsageState {
                current_tokens: 100,
                max_tokens: 1000,
                reasoning_tokens: Some(5),
                source: ContextUsageSource::ProviderExact,
                request_sequence: 7,
            })
        );
    }

    #[test]
    fn context_usage_partial_zero_preserves_known_nonzero_count() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 120,
            max_tokens: 1000,
            reasoning_tokens: None,
            source: ContextUsageSource::TokenizerProjection,
            request_sequence: 1,
        });
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 0,
            max_tokens: 1000,
            reasoning_tokens: Some(9),
            source: ContextUsageSource::ProviderPartial,
            request_sequence: 1,
        });

        assert_eq!(
            state.context_usage,
            Some(ContextUsageState {
                current_tokens: 120,
                max_tokens: 1000,
                reasoning_tokens: Some(9),
                source: ContextUsageSource::TokenizerProjection,
                request_sequence: 1,
            })
        );
    }

    #[test]
    fn context_usage_fallback_same_sequence_does_not_replace_exact() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 100,
            max_tokens: 1000,
            reasoning_tokens: None,
            source: ContextUsageSource::ProviderExact,
            request_sequence: 1,
        });
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 130,
            max_tokens: 1000,
            reasoning_tokens: None,
            source: ContextUsageSource::FallbackEstimate,
            request_sequence: 1,
        });

        assert_eq!(state.context_usage.unwrap().current_tokens, 100);
        assert_eq!(
            state.context_usage.unwrap().source,
            ContextUsageSource::ProviderExact
        );
    }

    #[test]
    fn context_usage_resets_freshness_for_new_prompt_run() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 500,
            max_tokens: 1000,
            reasoning_tokens: Some(9),
            source: ContextUsageSource::ProviderExact,
            request_sequence: 1,
        });
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "next prompt".to_string(),
        });
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 700,
            max_tokens: 1000,
            reasoning_tokens: None,
            source: ContextUsageSource::TokenizerEstimate,
            request_sequence: 0,
        });

        assert_eq!(
            state.context_usage,
            Some(ContextUsageState {
                current_tokens: 700,
                max_tokens: 1000,
                reasoning_tokens: None,
                source: ContextUsageSource::TokenizerEstimate,
                request_sequence: 0,
            })
        );
    }

    #[test]
    fn context_usage_new_sequence_estimate_can_replace_previous_exact() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 100,
            max_tokens: 1000,
            reasoning_tokens: Some(3),
            source: ContextUsageSource::ProviderExact,
            request_sequence: 1,
        });
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 150,
            max_tokens: 1000,
            reasoning_tokens: None,
            source: ContextUsageSource::TokenizerEstimate,
            request_sequence: 2,
        });

        assert_eq!(
            state.context_usage,
            Some(ContextUsageState {
                current_tokens: 150,
                max_tokens: 1000,
                reasoning_tokens: Some(3),
                source: ContextUsageSource::TokenizerEstimate,
                request_sequence: 2,
            })
        );
    }

    #[test]
    fn context_usage_reasoning_tokens_remain_optional() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 100,
            max_tokens: 1000,
            reasoning_tokens: Some(3),
            source: ContextUsageSource::ProviderExact,
            request_sequence: 1,
        });
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 101,
            max_tokens: 1000,
            reasoning_tokens: None,
            source: ContextUsageSource::ProviderExact,
            request_sequence: 2,
        });

        assert_eq!(state.context_usage.unwrap().reasoning_tokens, None);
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
    fn preview_is_sanitized_without_truncating_detail_content() {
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

        let long_output = "x".repeat(5000);
        state.apply_activity_event(ActivityEvent::Delta {
            id: id.clone(),
            preview: long_output.clone(),
        });
        let node = state.nodes.get(&id).unwrap();
        assert!(node.preview.ends_with(&long_output));
        assert!(!node.preview_truncated);
        assert!(state.selected_activity_text().contains(&long_output));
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
    fn selected_subagent_activity_detail_includes_identity_and_agent_metadata() {
        let mut state = MissionControlState::default();
        let mut metadata = ActivityMetadata::new("g1 • inspect UI");
        metadata.fields = vec![
            ("identity".to_string(), "frontend-dev".to_string()),
            ("agent".to_string(), "reviewer".to_string()),
        ];
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("subagents/g1"),
            parent_id: None,
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Running,
            metadata,
        });

        let detail = state.selected_activity_text();
        assert!(detail.contains("type: subagent task"));
        assert!(detail.contains("label: g1 • inspect UI"));
        assert!(detail.contains("  identity: frontend-dev"));
        assert!(detail.contains("  agent: reviewer"));
    }

    #[test]
    fn compact_activity_metadata_uses_readable_labels_and_limits_fields() {
        let metadata = vec![
            ("exit_code".to_string(), "1".to_string()),
            ("output_lines".to_string(), "8".to_string()),
            ("timed_out".to_string(), "false".to_string()),
        ];

        assert_eq!(compact_activity_metadata(&metadata, 2), "exit 1 • lines 8");

        let subagent_metadata = vec![
            ("identity".to_string(), "frontend-dev".to_string()),
            ("agent".to_string(), "reviewer".to_string()),
        ];
        assert_eq!(
            compact_activity_metadata(&subagent_metadata, 2),
            "identity: frontend-dev • agent reviewer"
        );
    }

    #[test]
    fn assistant_activity_preview_is_not_truncated_in_detail_panel() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("assistant-1");
        let long_output = "x".repeat(5000);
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
    fn error_transcript_rows_are_sanitized_compact_and_deduplicated() {
        let mut state = MissionControlState::default();
        state.record_error_transcript(
            "\u{1b}[31mprovider failed\u{1b}[0m\ntoken=tokensecret\napi_key='secret-value'\nignored detail",
        );
        state.record_error_transcript(
            "provider failed\ntoken=tokensecret\napi_key='secret-value'\nignored detail",
        );

        assert_eq!(state.transcript.len(), 1);
        assert_eq!(
            state.transcript[0],
            "error: provider failed • token=<redacted> • api_key=<redacted>"
        );
        assert!(!state.transcript[0].contains('\u{1b}'));
        assert!(!state.transcript[0].contains("tokensecret"));
        assert!(!state.transcript[0].contains("secret-value"));
        assert!(!state.transcript[0].contains("ignored detail"));
    }

    #[test]
    fn transient_running_status_does_not_add_error_transcript_spam() {
        let mut state = MissionControlState::default();
        state.record_error_transcript("running prompt…");
        assert!(state.transcript.is_empty());
    }

    #[test]
    fn unicode_width_drives_wrapping_and_prompt_vertical_movement() {
        assert_eq!(prompt::visual_rows("🙂🙂a", 4), 2);
        assert_eq!(prompt::visual_rows("e\u{301}e", 2), 1);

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
    fn assistant_deltas_redact_split_secret_preview_without_buffering_safe_text() {
        let secret = "sentinelAssistantPreview123";
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "Answer: ".to_string(),
        });

        assert_eq!(state.transcript, vec!["assistant: Answer: ".to_string()]);

        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "api_".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "key=".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: format!("{secret}\n"),
        });

        let joined = state.transcript.join("\n");
        assert!(joined.contains("api_key=<redacted>"), "{joined}");
        assert!(!joined.contains(secret), "{joined}");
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
            "👤You\n  inspect\n  then summarize\n\n🤖Assistant …\n  I'll read."
        );
    }

    #[test]
    fn assistant_complete_restores_normal_transcript_label() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "Streaming".to_string(),
        });

        assert!(state.assistant_streaming);
        assert_eq!(state.transcript_visual_text(), "🤖Assistant …\n  Streaming");

        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "Streaming done".to_string(),
        });

        assert!(!state.assistant_streaming);
        assert_eq!(
            state.transcript_visual_text(),
            "🤖Assistant\n  Streaming done"
        );
    }

    #[test]
    fn transcript_run_finish_reset_clears_streaming_assistant_label() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "Still running".to_string(),
        });

        state.finish_assistant_streaming();

        assert!(!state.assistant_streaming);
        assert_eq!(
            state.transcript_visual_text(),
            "🤖Assistant\n  Still running"
        );
    }

    #[test]
    fn transcript_visual_text_adds_separator_before_later_user_turns() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "first".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "answer".to_string(),
        });
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "second".to_string(),
        });

        assert_eq!(
            state.transcript_visual_text(),
            "👤You\n  first\n\n🤖Assistant\n  answer\n\n── user turn ──\n👤You\n  second"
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
            display: crate::tools::ToolResultDisplay::default(),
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
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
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

        state.focus_activity_tree();
        state.toggle_prompt_cursor();
        assert!(!state.prompt_cursor_visible);
    }

    #[test]
    fn prompt_text_renders_cursor_only_when_focused_and_visible() {
        let mut state = MissionControlState {
            input: "abcd".to_string(),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            prompt_cursor_visible: true,
            prompt_cursor: 2,
            ..Default::default()
        };
        assert_eq!(state.prompt_text(), "ab█cd");

        state.prompt_cursor_visible = false;
        assert_eq!(state.prompt_text(), "abcd");
        assert_eq!(state.prompt_visual_rows(3), 2);

        state.focus_activity_tree();
        state.prompt_cursor_visible = true;
        assert_eq!(state.prompt_text(), "abcd");

        state.focus_prompt();
        state.input.clear();
        state.prompt_cursor = 0;
        state.prompt_cursor_visible = false;
        assert_eq!(state.prompt_text(), "");
        state.prompt_cursor_visible = true;
        assert_eq!(state.prompt_text(), "█");
    }

    #[test]
    fn prompt_cell_mapping_accounts_for_visible_cursor_before_text() {
        let state = MissionControlState {
            input: "abcd".to_string(),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            prompt_cursor_visible: true,
            prompt_cursor: 1,
            ..Default::default()
        };

        assert_eq!(state.prompt_text(), "a█bcd");
        assert_eq!(state.prompt_text_position_for_cell(0, 1, 1, 20).byte, 1);
        assert_eq!(state.prompt_text_position_for_cell(0, 2, 1, 20).byte, 1);
        assert_eq!(state.prompt_text_position_for_cell(0, 3, 1, 20).byte, 2);

        let hidden = MissionControlState {
            prompt_cursor_visible: false,
            ..state
        };
        assert_eq!(hidden.prompt_text(), "abcd");
        assert_eq!(hidden.prompt_text_position_for_cell(0, 2, 1, 20).byte, 2);
    }

    #[test]
    fn prompt_visible_rows_grow_to_five_and_then_tail_scroll() {
        let state = MissionControlState {
            input: "x".repeat(16),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        assert_eq!(state.prompt_visual_rows(10), 2);
        assert_eq!(state.prompt_visible_rows(10), 2);
        assert_eq!(state.prompt_render_scroll(2, 10), 0);

        let state = MissionControlState {
            input: "x".repeat(64),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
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
            focus_pane: crate::tui::state::TuiFocusPane::ActivityTree,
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
            prompt_cursor: 2,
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

        let expected_overflow = state.transcript_visual_rows(80).saturating_sub(4);

        assert_eq!(state.transcript_render_scroll(4, 80), expected_overflow);

        assert!(state.scroll_transcript_mouse_up(4, 80));
        assert_eq!(
            state.transcript_scroll,
            usize::from(MOUSE_WHEEL_SCROLL_ROWS)
        );
        assert_eq!(
            state.transcript_render_scroll(4, 80),
            expected_overflow.saturating_sub(usize::from(MOUSE_WHEEL_SCROLL_ROWS))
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

        let raw_rows = prompt::visual_rows(&state.transcript.join("\n"), 18);
        let display_rows = state.transcript_visual_rows(18);
        let expected_overflow = display_rows.saturating_sub(3);

        assert_eq!(raw_rows, 4);
        assert!(display_rows > raw_rows);
        assert_eq!(state.transcript_scroll_overflow(3, 18), expected_overflow);
        assert_eq!(state.transcript_render_scroll(3, 18), expected_overflow);
    }

    #[test]
    fn transcript_render_scroll_keeps_usize_offsets_above_u16_max() {
        let state = MissionControlState {
            transcript: vec![format!("error: {}", "x".repeat(70_000))],
            ..Default::default()
        };

        let scroll = state.transcript_render_scroll(1, 1);

        assert!(scroll > usize::from(u16::MAX), "scroll was {scroll}");
    }

    #[test]
    fn transcript_mouse_hit_testing_uses_word_wrap_for_spaces_and_long_words() {
        let state = MissionControlState {
            transcript: vec!["assistant: alpha beta supercalifragilistic".to_string()],
            ..Default::default()
        };
        let visual = state.transcript_visual_text();

        assert_eq!(state.transcript_visual_rows(8), 7);
        assert_eq!(
            state
                .transcript_text_position_for_cell(2, 0, 10, 8)
                .map(|position| position.byte),
            Some(visual.find("alpha").unwrap().saturating_sub(2))
        );
        assert_eq!(
            state
                .transcript_text_position_for_cell(2, 2, 10, 8)
                .map(|position| position.byte),
            visual.find("alpha")
        );
        assert_eq!(
            state
                .transcript_text_position_for_cell(3, 0, 10, 8)
                .map(|position| position.byte),
            visual.find("beta")
        );
        assert_eq!(
            state
                .transcript_text_position_for_cell(4, 0, 10, 8)
                .map(|position| position.byte),
            visual.find("superca")
        );
        assert_eq!(
            state
                .transcript_text_position_for_cell(5, 0, 10, 8)
                .map(|position| position.byte),
            Some(visual.find("superca").unwrap() + 8)
        );
    }

    #[test]
    fn transcript_mouse_scroll_clamps_stored_scroll_and_reports_boundaries() {
        let mut state = MissionControlState::default();
        for line in 0..6 {
            state.push_transcript(format!("line {line}"));
        }

        let expected_overflow = state.transcript_visual_rows(80).saturating_sub(4);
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
        assert!(overflow >= usize::from(MOUSE_WHEEL_SCROLL_ROWS));
        assert!(state.scroll_detail_mouse_down(3, 10));
        assert_eq!(state.detail_scroll, usize::from(MOUSE_WHEEL_SCROLL_ROWS));
        while state.scroll_detail_mouse_down(3, 10) {}
        assert_eq!(state.detail_scroll, overflow);
        assert!(!state.scroll_detail_mouse_down(3, 10));
        assert_eq!(state.detail_render_scroll(3, 10), overflow);
        assert!(state.scroll_detail_up_by(MOUSE_WHEEL_SCROLL_ROWS, 3, 10));
    }

    #[test]
    fn help_scroll_clamps_to_wrapped_overflow() {
        let mut state = MissionControlState::default();
        let help_text = (0..12)
            .map(|line| format!("help line {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let overflow = state.help_scroll_overflow(4, 80, &help_text);
        assert!(overflow >= usize::from(MOUSE_WHEEL_SCROLL_ROWS));

        assert_eq!(state.help_render_scroll(4, 80, &help_text), 0);
        assert!(state.scroll_help_down_by(MOUSE_WHEEL_SCROLL_ROWS, 4, 80, &help_text));
        assert_eq!(state.help_scroll, usize::from(MOUSE_WHEEL_SCROLL_ROWS));
        assert_eq!(
            state.help_render_scroll(4, 80, &help_text),
            usize::from(MOUSE_WHEEL_SCROLL_ROWS)
        );
        while state.scroll_help_down_by(MOUSE_WHEEL_SCROLL_ROWS, 4, 80, &help_text) {}
        assert_eq!(state.help_scroll, overflow);
        assert!(!state.scroll_help_down_by(MOUSE_WHEEL_SCROLL_ROWS, 4, 80, &help_text));
        assert!(state.scroll_help_up_by(MOUSE_WHEEL_SCROLL_ROWS, 4, 80, &help_text));
        assert_eq!(
            state.help_scroll,
            overflow.saturating_sub(usize::from(MOUSE_WHEEL_SCROLL_ROWS))
        );
    }

    #[test]
    fn help_scroll_stays_zero_without_overflow() {
        let mut state = MissionControlState::default();
        let help_text = "short help";

        assert_eq!(state.help_scroll_overflow(10, 80, help_text), 0);
        assert!(!state.scroll_help_down_by(MOUSE_WHEEL_SCROLL_ROWS, 10, 80, help_text));
        assert_eq!(state.help_scroll, 0);
        assert_eq!(state.help_render_scroll(10, 80, help_text), 0);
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
        assert_eq!(
            state.detail_scroll,
            usize::from(KEYBOARD_DETAIL_SCROLL_ROWS)
        );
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
                display: crate::tools::ToolResultDisplay::default(),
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
    fn bash_tool_result_transcript_uses_compact_label_but_detail_keeps_command() {
        let mut state = MissionControlState::default();
        let command = "printf 'a very long command that belongs in detail, not transcript'";
        let call = crate::providers::ToolCall {
            id: "call_bash_long".to_string(),
            name: "bash".to_string(),
            arguments: serde_json::json!({"command": command}),
        };
        let result = crate::tools::ToolResult {
            tool_name: "bash".to_string(),
            success: true,
            content: "ok\n".to_string(),
            metadata: serde_json::json!({"exit_code":0}),
            display: crate::tools::ToolResultDisplay::default(),
        };
        let summary = crate::output::tool_display_summary(&call, &result);

        state.apply_output_event(&OutputEvent::ToolResult {
            call: Box::new(call),
            result: Box::new(result),
            summary: Box::new(summary),
        });

        assert_eq!(
            state.transcript,
            vec!["tool: ✓ bash • exit 0 • 1 line".to_string()]
        );
        assert!(!state.transcript[0].contains(command));

        let node = state
            .nodes
            .get(&ActivityId::new("call_bash_long"))
            .expect("tool result should upsert an activity node");
        assert_eq!(node.metadata.label, format!("bash {command}"));

        let detail = state.selected_activity_text();
        assert!(detail.contains(&format!("label: bash {command}")));
        assert!(detail.contains("ok"));
    }

    #[test]
    fn successful_read_tool_result_transcript_shows_status_label_and_lines() {
        let mut state = MissionControlState::default();
        let call = crate::providers::ToolCall {
            id: "call_read_lines".to_string(),
            name: "read".to_string(),
            arguments: serde_json::json!({"path":"src/lib.rs"}),
        };
        let result = crate::tools::ToolResult {
            tool_name: "read".to_string(),
            success: true,
            content: "one\ntwo\n".to_string(),
            metadata: serde_json::json!({}),
            display: crate::tools::ToolResultDisplay::default(),
        };
        let summary = crate::output::tool_display_summary(&call, &result);

        state.apply_output_event(&OutputEvent::ToolResult {
            call: Box::new(call),
            result: Box::new(result),
            summary: Box::new(summary),
        });

        assert_eq!(
            state.transcript,
            vec!["tool: ✓ read src/lib.rs • 2 lines".to_string()]
        );
    }

    #[test]
    fn transcript_tool_metadata_uses_singular_and_plural_count_labels() {
        assert_eq!(
            transcript_tool_metadata_part("output_lines", "1"),
            Some("1 line".to_string())
        );
        assert_eq!(
            transcript_tool_metadata_part("output_lines", "2"),
            Some("2 lines".to_string())
        );
        assert_eq!(
            transcript_tool_metadata_part("edit_count", "1"),
            Some("1 edit".to_string())
        );
        assert_eq!(
            transcript_tool_metadata_part("edit_count", "3"),
            Some("3 edits".to_string())
        );
        assert_eq!(
            transcript_tool_metadata_part("matches_returned", "1"),
            Some("1 match".to_string())
        );
        assert_eq!(
            transcript_tool_metadata_part("matches_returned", "4"),
            Some("4 matches".to_string())
        );
        assert_eq!(
            transcript_tool_metadata_part("tasks", "1"),
            Some("1 task".to_string())
        );
        assert_eq!(
            transcript_tool_metadata_part("tasks", "5"),
            Some("5 tasks".to_string())
        );
        assert_eq!(
            transcript_tool_metadata_part("reference", "references/checklist.md"),
            Some("reference references/checklist.md".to_string())
        );
    }

    #[test]
    fn parallel_subagents_transcript_omits_duplicate_task_metadata() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ToolResult {
            call: Box::new(crate::providers::ToolCall {
                id: "call_subagents".to_string(),
                name: "parallel_subagents".to_string(),
                arguments: serde_json::json!({}),
            }),
            result: Box::new(crate::tools::ToolResult {
                tool_name: "parallel_subagents".to_string(),
                success: true,
                content: "done".to_string(),
                metadata: serde_json::json!({}),
                display: crate::tools::ToolResultDisplay::default(),
            }),
            summary: Box::new(crate::output::ToolDisplaySummary {
                tool_name: "parallel_subagents".to_string(),
                status: crate::output::ToolStatus::Success,
                unicode_mark: "✓",
                ascii_mark: "OK",
                label: "parallel_subagents • 2 tasks".to_string(),
                metadata: vec![
                    ("tasks".to_string(), "2".to_string()),
                    ("completed".to_string(), "2".to_string()),
                ],
            }),
        });

        assert_eq!(
            state.transcript,
            vec!["tool: ✓ parallel_subagents • 2 tasks • 2 completed".to_string()]
        );
    }

    #[test]
    fn parallel_subagents_transcript_includes_selected_task_identities() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ToolResult {
            call: Box::new(crate::providers::ToolCall {
                id: "call_subagents_identity".to_string(),
                name: "parallel_subagents".to_string(),
                arguments: serde_json::json!({}),
            }),
            result: Box::new(crate::tools::ToolResult {
                tool_name: "parallel_subagents".to_string(),
                success: true,
                content: "done".to_string(),
                metadata: serde_json::json!({}),
                display: crate::tools::ToolResultDisplay::default(),
            }),
            summary: Box::new(crate::output::ToolDisplaySummary {
                tool_name: "parallel_subagents".to_string(),
                status: crate::output::ToolStatus::Success,
                unicode_mark: "✓",
                ascii_mark: "OK",
                label: "parallel_subagents • 2 tasks".to_string(),
                metadata: vec![
                    ("tasks".to_string(), "2".to_string()),
                    ("identities".to_string(), "g1=frontend-dev".to_string()),
                    ("completed".to_string(), "2".to_string()),
                ],
            }),
        });

        assert_eq!(
            state.transcript,
            vec![
                "tool: ✓ parallel_subagents • 2 tasks • identities g1=frontend-dev • 2 completed"
                    .to_string()
            ]
        );
    }

    #[test]
    fn parallel_subagents_transcript_uses_singular_task_label_without_duplicate_metadata() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ToolResult {
            call: Box::new(crate::providers::ToolCall {
                id: "call_subagents_one".to_string(),
                name: "parallel_subagents".to_string(),
                arguments: serde_json::json!({}),
            }),
            result: Box::new(crate::tools::ToolResult {
                tool_name: "parallel_subagents".to_string(),
                success: true,
                content: "done".to_string(),
                metadata: serde_json::json!({}),
                display: crate::tools::ToolResultDisplay::default(),
            }),
            summary: Box::new(crate::output::ToolDisplaySummary {
                tool_name: "parallel_subagents".to_string(),
                status: crate::output::ToolStatus::Success,
                unicode_mark: "✓",
                ascii_mark: "OK",
                label: "parallel_subagents • 1 task".to_string(),
                metadata: vec![
                    ("tasks".to_string(), "1".to_string()),
                    ("completed".to_string(), "1".to_string()),
                ],
            }),
        });

        assert_eq!(
            state.transcript,
            vec!["tool: ✓ parallel_subagents • 1 task • 1 completed".to_string()]
        );
    }

    #[test]
    fn failed_bash_tool_result_transcript_shows_status_exit_and_lines_without_command() {
        let mut state = MissionControlState::default();
        let command = "cargo test super_secret_token=sk-testcredential";
        let call = crate::providers::ToolCall {
            id: "call_bash_fail".to_string(),
            name: "bash".to_string(),
            arguments: serde_json::json!({"command": command, "timeout": 10}),
        };
        let result = crate::tools::ToolResult {
            tool_name: "bash".to_string(),
            success: false,
            content: "error\nmore\n".to_string(),
            metadata: serde_json::json!({"exit_code":101,"timed_out":false}),
            display: crate::tools::ToolResultDisplay::default(),
        };
        let summary = crate::output::tool_display_summary(&call, &result);

        state.apply_output_event(&OutputEvent::ToolResult {
            call: Box::new(call),
            result: Box::new(result),
            summary: Box::new(summary),
        });

        assert_eq!(
            state.transcript,
            vec!["tool: ✗ bash • exit 101 • 2 lines".to_string()]
        );
        assert!(!state.transcript[0].contains(command));
        assert!(!state.transcript[0].contains("sk-testcredential"));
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
                display: crate::tools::ToolResultDisplay::default(),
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
                "tool: ✓ read file.txt".to_string(),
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
                display: crate::tools::ToolResultDisplay::default(),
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
                "tool: ✓ read file.txt".to_string(),
                "assistant: Done.".to_string(),
            ]
        );
    }

    fn autocomplete_candidates() -> Vec<AutocompleteCandidate> {
        vec![
            AutocompleteCandidate::slash_command("new", "start a new session"),
            AutocompleteCandidate::slash_command("quit", "exit magi-code"),
        ]
    }

    #[test]
    fn autocomplete_filters_prefix_for_first_slash_token() {
        let mut state = MissionControlState {
            input: "/n".to_string(),
            prompt_cursor: 2,
            ..Default::default()
        };
        state.recompute_autocomplete(&autocomplete_candidates());
        let autocomplete = state.autocomplete.as_ref().unwrap();
        assert_eq!(autocomplete.token_start, 0);
        assert_eq!(autocomplete.token_end, 2);
        assert_eq!(autocomplete.candidates.len(), 1);
        assert_eq!(autocomplete.candidates[0].name, "new");
    }

    #[test]
    fn autocomplete_hides_at_first_whitespace_delimiter_but_shows_at_token_eof() {
        let candidates = autocomplete_candidates();
        let input = "/mo extra";
        let mut state = MissionControlState {
            input: input.to_string(),
            prompt_cursor: "/n".len(),
            ..Default::default()
        };
        state.recompute_autocomplete(&candidates);
        assert!(state.autocomplete.is_none());

        state.input = "/n".to_string();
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
            prompt_cursor: 2,
            ..Default::default()
        };
        state.recompute_autocomplete(&candidates);
        assert!(state.autocomplete.is_none());

        let mut state = MissionControlState {
            input: "/q".to_string(),
            prompt_cursor: 2,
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
            input: "/ne café".to_string(),
            prompt_cursor: 2,
            ..Default::default()
        };
        state.recompute_autocomplete(&autocomplete_candidates());
        assert!(state.accept_autocomplete(1, 80));
        assert_eq!(state.input, "/new café");
        assert_eq!(state.prompt_cursor, "/new".len());
        assert!(state.autocomplete.is_none());
    }

    #[test]
    fn autocomplete_selection_clamps_or_resets_after_filtering_changes() {
        let candidates = autocomplete_candidates();
        let mut state = MissionControlState {
            input: "/q".to_string(),
            prompt_cursor: 2,
            ..Default::default()
        };
        state.recompute_autocomplete(&candidates);
        state.move_autocomplete_selection_down();
        assert_eq!(state.autocomplete.as_ref().unwrap().selected, 0);

        state.input = "/n".to_string();
        state.prompt_cursor = 2;
        state.recompute_autocomplete(&candidates);
        let autocomplete = state.autocomplete.as_ref().unwrap();
        assert_eq!(autocomplete.candidates.len(), 1);
        assert_eq!(autocomplete.candidates[0].name, "new");
        assert_eq!(autocomplete.selected, 0);
    }

    #[test]
    fn autocomplete_clears_on_prompt_clear_and_submit() {
        let candidates = autocomplete_candidates();
        let mut state = MissionControlState {
            input: "/n".to_string(),
            prompt_cursor: 2,
            ..Default::default()
        };
        state.recompute_autocomplete(&candidates);
        assert!(state.autocomplete_visible());
        state.clear_prompt_input();
        assert!(state.autocomplete.is_none());

        state.input = "/n".to_string();
        state.prompt_cursor = 3;
        state.recompute_autocomplete(&candidates);
        assert!(state.autocomplete_visible());
        assert_eq!(state.take_prompt_for_submit(), "/n");
        assert!(state.autocomplete.is_none());
    }

    fn file_autocomplete_candidates() -> Vec<AutocompleteCandidate> {
        vec![
            AutocompleteCandidate::slash_command("new", "start a new session"),
            AutocompleteCandidate::file_tag("README.md"),
            AutocompleteCandidate::file_tag("src/tui/input/autocomplete.rs"),
            AutocompleteCandidate::file_tag("src/main.rs"),
        ]
    }

    #[test]
    fn autocomplete_fuzzy_matches_file_tokens_anywhere_in_prompt() {
        let mut state = MissionControlState {
            input: "please inspect @tuiac".to_string(),
            prompt_cursor: "please inspect @tuiac".len(),
            ..Default::default()
        };
        state.recompute_autocomplete(&file_autocomplete_candidates());
        let autocomplete = state.autocomplete.as_ref().unwrap();
        assert_eq!(autocomplete.token_start, "please inspect ".len());
        assert_eq!(autocomplete.token_end, state.input.len());
        assert_eq!(
            autocomplete.candidates[0].name,
            "src/tui/input/autocomplete.rs"
        );
        assert_eq!(autocomplete.candidates[0].kind, AutocompleteKind::FileTag);
    }

    #[test]
    fn autocomplete_file_token_accepts_with_trailing_space_only_at_end() {
        let candidates = file_autocomplete_candidates();
        let mut state = MissionControlState {
            input: "see @read".to_string(),
            prompt_cursor: "see @read".len(),
            ..Default::default()
        };
        state.recompute_autocomplete(&candidates);
        assert!(state.accept_autocomplete(1, 80));
        assert_eq!(state.input, "see @README.md ");
        assert_eq!(state.prompt_cursor, "see @README.md ".len());

        let mut state = MissionControlState {
            input: "see @read, please".to_string(),
            prompt_cursor: "see @read".len(),
            ..Default::default()
        };
        state.recompute_autocomplete(&candidates);
        assert!(state.accept_autocomplete(1, 80));
        assert_eq!(state.input, "see @README.md, please");
        assert_eq!(state.prompt_cursor, "see @README.md".len());
    }

    #[test]
    fn autocomplete_file_token_terminators_preserve_slash_dot_underscore_and_dash() {
        let candidates = vec![AutocompleteCandidate::file_tag("src/foo_bar-baz.rs")];
        let input = "open (@src/foo_bar-baz.rs)";
        let mut state = MissionControlState {
            input: input.to_string(),
            prompt_cursor: "open (@src/foo_bar".len(),
            ..Default::default()
        };
        state.recompute_autocomplete(&candidates);
        let autocomplete = state.autocomplete.as_ref().unwrap();
        assert_eq!(autocomplete.token_start, "open (".len());
        assert_eq!(autocomplete.token_end, input.len() - 1);
        assert_eq!(autocomplete.candidates[0].name, "src/foo_bar-baz.rs");
    }

    #[test]
    fn system_prompt_modal_open_scroll_and_close_preserves_unrelated_state() {
        let mut state = MissionControlState {
            input: "draft".to_string(),
            prompt_cursor: 5,
            prompt_scroll: 2,
            transcript: vec!["transcript".to_string()],
            transcript_scroll: 3,
            activity_scroll: 4,
            detail_scroll: 5,
            provider: "provider".to_string(),
            model: "model".to_string(),
            provider_ready: true,
            footer_session: "sess".to_string(),
            footer_session_id: Some("sess".to_string()),
            footer_cwd: "/tmp".to_string(),
            ..Default::default()
        };

        state.open_system_prompt_modal("one two three four five six".to_string());
        assert_eq!(state.modals.system_prompt_modal.as_ref().unwrap().scroll, 0);
        state.scroll_system_prompt_down_by(10, 1, 5);
        assert!(state.modals.system_prompt_modal.as_ref().unwrap().scroll > 0);
        state.scroll_system_prompt_up_by(u16::MAX, 1, 5);
        assert_eq!(state.modals.system_prompt_modal.as_ref().unwrap().scroll, 0);
        assert!(state.close_system_prompt_modal());

        assert_eq!(state.input, "draft");
        assert_eq!(state.prompt_cursor, 5);
        assert_eq!(state.prompt_scroll, 2);
        assert_eq!(state.transcript, vec!["transcript"]);
        assert_eq!(state.transcript_scroll, 3);
        assert_eq!(state.activity_scroll, 4);
        assert_eq!(state.detail_scroll, 5);
        assert_eq!(state.provider, "provider");
        assert_eq!(state.model, "model");
        assert!(state.provider_ready);
        assert_eq!(state.footer_session, "sess");
        assert_eq!(state.footer_cwd, "/tmp");
    }
}

#[cfg(test)]
mod primary_agent_state_tests {
    use super::*;

    fn entry(id: &str, name: &str) -> PrimaryAgentEntry {
        PrimaryAgentEntry {
            id: id.to_string(),
            name: name.to_string(),
            description: String::new(),
            prompt: format!("{name} prompt"),
        }
    }

    #[test]
    fn tui_primary_agent_initial_selection_is_none() {
        let mut state = MissionControlState::default();
        state.set_primary_agents(vec![entry("alpha", "Alpha")]);
        assert_eq!(state.selected_primary_agent_name(), "None");
        assert!(state.selected_primary_agent_profile().is_none());
    }

    #[test]
    fn tui_primary_agent_cycle_order_includes_none_and_profiles() {
        let mut state = MissionControlState::default();
        state.set_primary_agents(vec![entry("alpha", "Alpha"), entry("zeta", "Zeta")]);
        assert_eq!(state.selected_primary_agent_name(), "None");
        state.cycle_primary_agent();
        assert_eq!(state.selected_primary_agent_name(), "Alpha");
        state.cycle_primary_agent();
        assert_eq!(state.selected_primary_agent_name(), "Zeta");
    }

    #[test]
    fn tui_primary_agent_cycle_wraps_to_none() {
        let mut state = MissionControlState::default();
        state.set_primary_agents(vec![entry("alpha", "Alpha")]);
        state.cycle_primary_agent();
        state.cycle_primary_agent();
        assert_eq!(state.selected_primary_agent_name(), "None");
    }

    #[test]
    fn tui_primary_agent_can_select_by_id() {
        let mut state = MissionControlState::default();
        state.set_primary_agents(vec![entry("alpha", "Alpha"), entry("zeta", "Zeta")]);
        assert!(state.set_selected_primary_agent_id(Some("zeta")));
        assert_eq!(state.selected_primary_agent_id(), Some("zeta"));
        assert_eq!(state.selected_primary_agent_name(), "Zeta");
        assert!(state.set_selected_primary_agent_id(None));
        assert_eq!(state.selected_primary_agent_id(), None);
    }

    #[test]
    fn tui_primary_agent_unknown_id_falls_back_to_none() {
        let mut state = MissionControlState::default();
        state.set_primary_agents(vec![entry("alpha", "Alpha")]);
        assert!(!state.set_selected_primary_agent_id(Some("missing")));
        assert_eq!(state.selected_primary_agent_id(), None);
        assert_eq!(state.selected_primary_agent_name(), "None");
    }

    #[test]
    fn tui_primary_agent_none_is_not_fake_profile() {
        let state = MissionControlState::default();
        assert_eq!(state.selected_primary_agent_name(), "None");
        assert!(state.selected_primary_agent_profile().is_none());
    }

    #[test]
    fn running_prompt_lifecycle_tracks_cancelability_and_clear() {
        let mut state = MissionControlState::default();
        assert!(!state.running_prompt_cancelable());

        state.start_running_prompt("inspect repo".to_string());
        assert!(state.running_prompt_cancelable());

        assert_eq!(
            state.request_running_prompt_cancel().as_deref(),
            Some("inspect repo")
        );
        assert!(!state.running_prompt_cancelable());
        assert_eq!(
            state.running_prompt.as_ref().map(|prompt| prompt.status),
            Some(RunningPromptStatus::Canceling)
        );

        assert_eq!(
            state.mark_running_prompt_canceled().as_deref(),
            Some("inspect repo")
        );
        assert_eq!(
            state.running_prompt.as_ref().map(|prompt| prompt.status),
            Some(RunningPromptStatus::Canceled)
        );

        state.clear_running_prompt();
        assert!(state.running_prompt.is_none());
    }

    #[test]
    fn reset_for_new_session_clears_running_prompt_state() {
        let mut state = MissionControlState::default();
        state.start_running_prompt("old prompt".to_string());

        state.reset_for_new_session();

        assert!(state.running_prompt.is_none());
        assert!(!state.running_prompt_cancelable());
    }
}
