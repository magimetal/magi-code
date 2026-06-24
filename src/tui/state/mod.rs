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
    ProviderContextInjectionDisplay, pending_tool_display_summary,
};
use crate::rendering::{DisplayLine, plain_projection};
use crate::tool_display::format_tool_activity_detail_block;
use crate::tui::{PADDED_INLINE_SEPARATOR, layout::TuiPane, normalize_inline_separators};
use crate::update_check::UpdateCheckResult;
#[cfg(test)]
use ratatui::text::Line;
use std::cell::{Ref, RefCell};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

pub(crate) use super::activity::{activity_status_mark, compact_activity_metadata};
pub(crate) use super::transcript::TranscriptRenderCache;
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
    summary_lines: Vec<DisplayLine>,
    body_lines: Vec<DisplayLine>,
    body_visual_rows: HashMap<u16, usize>,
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
    // layout/activity tree
    pub(crate) layout_mode: TuiLayoutMode,
    pub(crate) nodes: HashMap<ActivityId, ActivityNode>,
    pub(crate) roots: Vec<ActivityId>,
    pub(crate) children: HashMap<ActivityId, Vec<ActivityId>>,
    pub(crate) expanded: HashSet<ActivityId>,
    pub(crate) transcript: Vec<String>,
    pub(crate) transcript_activity_links: HashMap<usize, TranscriptActivityLink>,
    pub(super) transcript_cache: RefCell<TranscriptRenderCache>,
    pub(super) activity_render_cache: RefCell<ActivityRenderCache>,

    // right-column Git pane
    pub(crate) right_column_tab: RightColumnTab,
    pub(crate) git_pane: GitPaneState,
    pub(crate) active_tool_transcripts: HashMap<ActivityId, ActiveToolTranscript>,
    pub(crate) assistant_streaming: bool,
    pub(crate) active_assistant_text: String,
    pub(crate) active_assistant_transcript_index: Option<usize>,
    pub(crate) active_thinking_text: String,
    pub(crate) active_thinking_transcript_index: Option<usize>,
    pub(crate) context_usage: Option<ContextUsageState>,
    pub(crate) selected: usize,
    pub(crate) input: String,

    // focus, cursor, and viewport state
    pub(crate) focus_pane: TuiFocusPane,
    pub(crate) last_key_event_at: Option<Instant>,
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

    // footer/status and provider display state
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
    pub(crate) thinking_levels: Vec<crate::thinking::ThinkingLevel>,
    pub(crate) running_prompt: Option<RunningPromptState>,
    pub(crate) pending_steering_count: usize,

    // prompt affordances and transient UI overlays
    pub(crate) show_help: bool,
    pub(crate) autocomplete: Option<AutocompleteState>,
    pub(crate) autocomplete_dismissed_token: Option<String>,
    pub(crate) selection: Option<ActiveSelection>,
    pub(crate) toast: Option<ToastState>,
    pub(crate) pending_model_catalog_request_id: Option<u64>,
    pub(crate) pending_git_refresh_request_id: Option<u64>,

    // modal and primary-agent display state
    pub(crate) modals: ModalState,
    pub(crate) primary_agents: Vec<PrimaryAgentEntry>,
    pub(crate) selected_primary_agent: Option<usize>,
}

impl MissionControlState {
    pub(crate) fn refresh_thinking_levels(
        &mut self,
        selected: crate::thinking::ThinkingLevel,
        available: Vec<crate::thinking::ThinkingLevel>,
    ) {
        self.thinking_level = selected;
        self.thinking_levels = crate::thinking::normalize_thinking_levels(&available);
        self.effective_thinking_level =
            crate::thinking::resolve_thinking_level(&self.thinking_levels, selected);
    }

    pub(crate) fn next_thinking_level(&self) -> Option<crate::thinking::ThinkingLevel> {
        crate::thinking::next_thinking_level(&self.thinking_levels, self.thinking_level)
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
            .map(|detail| activity_detail_plain_text(&detail.summary_lines, &detail.body_lines))
            .unwrap_or_else(|| no_activity_selected_text().to_string())
    }

    #[cfg(test)]
    pub(crate) fn selected_activity_display_lines(&self) -> Vec<DisplayLine> {
        let mut lines = self.selected_activity_summary_lines();
        let body = self.selected_activity_body_lines();
        if !body.is_empty() {
            lines.push(DisplayLine::plain(""));
            lines.extend(body);
        }
        lines
    }

    pub(crate) fn selected_activity_summary_lines(&self) -> Vec<DisplayLine> {
        self.ensure_selected_activity_detail_cache();
        self.activity_render_cache
            .borrow()
            .selected_detail
            .as_ref()
            .map(|detail| detail.summary_lines.clone())
            .unwrap_or_else(|| vec![DisplayLine::plain(no_activity_selected_text())])
    }

    pub(crate) fn selected_activity_body_lines(&self) -> Vec<DisplayLine> {
        self.ensure_selected_activity_detail_cache();
        self.activity_render_cache
            .borrow()
            .selected_detail
            .as_ref()
            .map(|detail| detail.body_lines.clone())
            .unwrap_or_default()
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

        let (summary_lines, body_lines) = selected_id
            .as_ref()
            .and_then(|id| self.nodes.get(id))
            .map(|node| {
                let lines = activity::activity_detail_lines(node);
                (lines.summary, lines.body)
            })
            .unwrap_or_else(|| {
                (
                    vec![DisplayLine::plain(no_activity_selected_text())],
                    Vec::new(),
                )
            });
        self.activity_render_cache.borrow_mut().selected_detail = Some(ActivityDetailCache {
            id: selected_id,
            summary_lines,
            body_lines,
            body_visual_rows: HashMap::new(),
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

    pub(crate) fn set_pending_steering_count(&mut self, count: usize) -> bool {
        let changed = self.pending_steering_count != count;
        self.pending_steering_count = count;
        changed
    }

    pub(crate) fn show_steering_injected_feedback(&mut self, now: Instant) {
        self.status = "Steering injected".to_string();
        self.toast = Some(ToastState::new(
            "Steering injected",
            ToastSeverity::Success,
            now,
        ));
    }

    pub(crate) fn show_steering_not_injected_feedback(&mut self, now: Instant) {
        self.status = "Steering not injected; no continuation boundary".to_string();
        self.toast = Some(ToastState::new(
            "Steering not injected; no continuation boundary",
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
        self.active_assistant_transcript_index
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

    pub(crate) fn detail_body_viewport_rows(&self, visible_rows: u16, wrap_width: u16) -> u16 {
        let wrap_width = wrap_width.max(1);
        let summary_height = self
            .selected_activity_summary_lines()
            .iter()
            .map(|line| transcript::ratatui_wrapped_visual_rows(&line.plain_text(), wrap_width))
            .sum::<usize>()
            .min(usize::from(visible_rows)) as u16;
        visible_rows.saturating_sub(summary_height)
    }

    pub(crate) fn detail_scroll_overflow(&self, visible_rows: u16, wrap_width: u16) -> usize {
        if visible_rows == 0 {
            return 0;
        }
        self.detail_body_visual_rows(wrap_width)
            .saturating_sub(visible_rows as usize)
    }

    #[cfg(test)]
    pub(crate) fn detail_visual_rows(&self, wrap_width: u16) -> usize {
        self.selected_activity_display_lines()
            .iter()
            .map(|line| {
                transcript::ratatui_wrapped_visual_rows(&line.plain_text(), wrap_width.max(1))
            })
            .sum()
    }

    pub(crate) fn detail_body_visual_rows(&self, wrap_width: u16) -> usize {
        let wrap_width = wrap_width.max(1);
        self.ensure_selected_activity_detail_cache();
        if let Some(rows) = self
            .activity_render_cache
            .borrow()
            .selected_detail
            .as_ref()
            .and_then(|detail| detail.body_visual_rows.get(&wrap_width).copied())
        {
            return rows;
        }
        let text = self
            .activity_render_cache
            .borrow()
            .selected_detail
            .as_ref()
            .map(|detail| plain_projection(&detail.body_lines))
            .unwrap_or_default();
        let rows = transcript::ratatui_wrapped_visual_rows(&text, wrap_width);
        if let Some(detail) = self
            .activity_render_cache
            .borrow_mut()
            .selected_detail
            .as_mut()
        {
            detail.body_visual_rows.insert(wrap_width, rows);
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
        self.active_assistant_transcript_index = None;
        self.active_thinking_text.clear();
        self.active_thinking_transcript_index = None;
        self.context_usage = None;
        self.pending_steering_count = 0;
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

fn provider_context_injection_transcript_row(metadata: &ProviderContextInjectionDisplay) -> String {
    let mut row = format!(
        "provider context injection · {} · {} · {} · {} bytes",
        metadata.label,
        metadata.status,
        provider_context_injection_item_count(metadata.item_count),
        metadata.byte_count
    );
    if let Some(content) = metadata
        .content
        .as_deref()
        .map(transcript::sanitize_preview)
        .filter(|content| !content.trim().is_empty())
    {
        row.push('\n');
        row.push_str(&content);
    }
    row
}

fn provider_context_injection_item_count(count: usize) -> String {
    if count == 1 {
        "1 item".to_string()
    } else {
        format!("{count} items")
    }
}

impl MissionControlState {
    pub(crate) fn apply_output_event(&mut self, event: &OutputEvent) {
        match event {
            OutputEvent::SessionHeader { model, cwd, .. } => {
                self.finish_hard_stream_boundary();
                self.push_transcript(format!(
                    "session: {model}{PADDED_INLINE_SEPARATOR}{}",
                    cwd.display()
                ))
            }
            OutputEvent::UserPrompt { text } => {
                self.finish_hard_stream_boundary();
                self.context_usage = None;
                self.push_transcript(format!("you: {text}"));
            }
            OutputEvent::BashCommand { command } => {
                self.finish_hard_stream_boundary();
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
                self.assistant_streaming = false;
                self.append_thinking_delta(text);
            }
            OutputEvent::ThinkingSummaryComplete { text } => {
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
                self.reconcile_assistant_text(text);
            }
            OutputEvent::Diagnostic { level, message } => {
                self.finish_hard_stream_boundary();
                self.push_transcript(format!(
                    "{}: {}",
                    level,
                    crate::output::redact_sensitive_text(message)
                ));
            }
            OutputEvent::HookDiagnostic { diagnostic } => {
                self.finish_hard_stream_boundary();
                self.push_transcript(format!("hook: {}", diagnostic.sanitized_message()));
            }
            OutputEvent::ProviderContextInjection { metadata } => {
                self.finish_hard_stream_boundary();
                self.push_transcript(provider_context_injection_transcript_row(metadata));
            }
            OutputEvent::ToolStarted { call, label } => {
                self.finish_hard_stream_boundary();
                if !call.id.trim().is_empty() {
                    self.start_tool_transcript(call, label);
                }
            }
            OutputEvent::ToolResult {
                call,
                result,
                summary,
            } => {
                self.finish_hard_stream_boundary();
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
            let changed_index = self.active_assistant_transcript_index;
            self.finish_assistant_live_redaction();
            self.assistant_streaming = false;
            self.invalidate_transcript_changed_entry_cache(0, changed_index);
        }
    }

    pub(crate) fn record_error_transcript(&mut self, message: &str) {
        if is_transient_status_error(message) {
            return;
        }
        self.finish_hard_stream_boundary();
        let before = self.transcript.len();
        let last = self.transcript.last().cloned();
        let drained = transcript::push_error_transcript(&mut self.transcript, message);
        self.normalize_transcript_indices_after_drain(drained);
        if self.transcript.len() != before || self.transcript.last() != last.as_ref() {
            self.invalidate_transcript_append_cache(drained);
        }
    }

    pub(crate) fn record_canceled_transcript(&mut self, prompt_preview: &str) {
        self.finish_hard_stream_boundary();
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
        let drained = transcript::push_transcript(&mut self.transcript, line);
        self.normalize_transcript_indices_after_drain(drained);
        self.retain_valid_active_tool_transcripts();
        self.invalidate_transcript_append_cache(drained);
    }

    fn start_tool_transcript(&mut self, call: &crate::providers::ToolCall, label: &str) {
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
        self.active_assistant_transcript_index = self
            .active_assistant_transcript_index
            .and_then(|index| index.checked_sub(drained));
        self.active_thinking_transcript_index = self
            .active_thinking_transcript_index
            .and_then(|index| index.checked_sub(drained));
    }

    fn finish_assistant_live_redaction(&mut self) {
        self.active_assistant_text.clear();
    }

    fn finish_thinking_live_redaction(&mut self) {
        self.active_thinking_text.clear();
    }

    fn finish_hard_stream_boundary(&mut self) {
        self.finish_assistant_live_redaction();
        self.finish_thinking_live_redaction();
        self.active_assistant_transcript_index = None;
        self.active_thinking_transcript_index = None;
        self.assistant_streaming = false;
    }

    fn append_assistant_delta(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.active_assistant_text.is_empty()
            && self.active_assistant_transcript_index.is_some()
            && transcript::latest_current_segment_entry_for_prefix(&self.transcript, "assistant: ")
                .is_none()
        {
            self.active_assistant_transcript_index = None;
        }
        self.active_assistant_text.push_str(text);
        let (drained, index) = transcript::reconcile_assistant_text(
            &mut self.transcript,
            self.active_assistant_text.as_str(),
            self.active_assistant_transcript_index,
        );
        self.normalize_transcript_indices_after_drain(drained);
        self.active_assistant_transcript_index = index;
        self.invalidate_transcript_changed_entry_cache(drained, index);
    }

    fn reconcile_assistant_text(&mut self, text: &str) {
        if text.trim().is_empty() {
            self.active_assistant_text.clear();
            self.invalidate_transcript_changed_entry_cache(
                0,
                self.active_assistant_transcript_index,
            );
            return;
        }
        self.active_assistant_text.clear();
        let (drained, index) = transcript::reconcile_assistant_text(
            &mut self.transcript,
            text,
            self.active_assistant_transcript_index,
        );
        self.normalize_transcript_indices_after_drain(drained);
        self.active_assistant_transcript_index = None;
        self.invalidate_transcript_changed_entry_cache(drained, index);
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
        if let Some(index) =
            transcript::latest_current_segment_entry_for_prefix(&self.transcript, "thinking: ")
            && let Some(line) = self.transcript.get_mut(index)
            && let Some(streamed) = line.strip_prefix("thinking: ")
            && (text.starts_with(streamed) || streamed.ends_with(&text) || streamed == text)
        {
            *line = final_line;
            self.active_thinking_transcript_index = None;
            self.invalidate_transcript_entry_cache(index);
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

#[cfg(test)]
fn activity_detail_plain_text(summary: &[DisplayLine], body: &[DisplayLine]) -> String {
    let mut lines = summary.to_vec();
    if !body.is_empty() {
        lines.push(DisplayLine::plain(""));
        lines.extend_from_slice(body);
    }
    plain_projection(&lines)
}

#[cfg(test)]
pub(crate) fn render_activity_detail_display_lines(detail_text: &str) -> Vec<DisplayLine> {
    if looks_like_git_diff(detail_text) {
        crate::rendering::render(detail_text, crate::rendering::RenderInputKind::Diff)
    } else {
        crate::rendering::render(detail_text, crate::rendering::RenderInputKind::Plain)
    }
}

#[cfg(test)]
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
mod tests;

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
