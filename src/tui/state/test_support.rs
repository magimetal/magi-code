use super::*;
use crate::config::SettingsScope;
use modal::{SubagentProfileToggleRow, ToolToggleRow};
use ratatui::text::Line;

impl MissionControlState {
    pub(crate) fn subagent_card_selection_for(
        &self,
        batch_id: &ActivityId,
    ) -> SubagentCardSelection {
        self.subagent_card_selection
            .get(batch_id)
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn open_subagent_card_transcript(&mut self, task_id: ActivityId) -> bool {
        let mut ancestor = self
            .nodes
            .get(&task_id)
            .and_then(|node| node.parent_id.clone());
        let mut visited = HashSet::new();
        while let Some(parent) = ancestor {
            if !visited.insert(parent.clone()) {
                break;
            }
            self.expanded.insert(parent.clone());
            ancestor = self
                .nodes
                .get(&parent)
                .and_then(|node| node.parent_id.clone());
        }
        self.invalidate_activity_visible_nodes_cache();
        let Some(index) = self
            .cached_visible_nodes()
            .iter()
            .position(|(_, id)| *id == task_id)
        else {
            return false;
        };
        self.selected = index;
        self.activity_follow_tail = false;
        self.set_scroll_offset(&self.scroll_views.activity_tree, index);
        self.focus_activity_detail();
        self.reset_detail();
        true
    }

    pub(crate) fn selected_fast_observation_outcome(&self) -> Option<&crate::fast::FastOutcome> {
        self.selected_fast_observation()
            .map(|observation| &observation.outcome)
    }

    pub(crate) fn fast_observation(
        &self,
        provider: &str,
        model: &str,
    ) -> Option<&StoredFastObservation> {
        let key = crate::fast::canonical_fast_observation_key(provider, model);
        self.fast_observations.get(&key)
    }

    pub(crate) fn set_transcript_timestamp_for_test(
        &mut self,
        local_index: usize,
        timestamp: DateTime<Local>,
    ) {
        if let Some(absolute_index) = self.transcript_absolute_index(local_index) {
            self.transcript.set_timestamp(absolute_index, timestamp);
            self.invalidate_transcript_entry_cache(local_index);
        }
    }

    pub(crate) fn cached_transcript_lines(&self, width: u16) -> Vec<Line<'static>> {
        crate::tui::transcript_cards::cached_visual_lines_ref(self, width)
            .iter()
            .map(|line| line.line.clone())
            .collect()
    }

    pub(crate) fn selected_activity_text(&self) -> String {
        self.selected_activity_id()
            .as_ref()
            .and_then(|id| self.nodes.get(id))
            .map(|node| {
                let detail = activity::activity_detail_lines(node, true);
                activity_detail_plain_text(&detail.summary, &detail.body)
            })
            .unwrap_or_else(|| no_activity_selected_text().to_string())
    }

    pub(crate) fn selected_activity_cached_text(&self) -> String {
        self.ensure_selected_activity_detail_cache();
        self.activity_render_cache
            .borrow()
            .selected_detail
            .as_ref()
            .map(|detail| activity_detail_plain_text(&detail.summary_lines, &detail.body_lines))
            .unwrap_or_else(|| no_activity_selected_text().to_string())
    }

    pub(crate) fn selected_activity_display_lines(&self) -> Vec<DisplayLine> {
        let mut lines = self.selected_activity_summary_lines();
        self.ensure_selected_activity_detail_cache();
        let body = self
            .activity_render_cache
            .borrow()
            .selected_detail
            .as_ref()
            .map(|detail| detail.body_lines.clone())
            .unwrap_or_default();
        if !body.is_empty() {
            lines.push(DisplayLine::plain(""));
            lines.extend(body);
        }
        lines
    }

    pub(crate) fn detail_metadata_expanded(&self) -> bool {
        self.detail_metadata_expanded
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

    pub(crate) fn transcript_visual_text(&self) -> String {
        if let Some(text) = self.transcript_cache.borrow().visual_text.clone() {
            return text;
        }
        let text = if self.transcript.is_empty() {
            "Transcript will appear here. Type a prompt below.".to_string()
        } else {
            crate::tui::transcript_cards::visual_text(self)
        };
        self.transcript_cache.borrow_mut().visual_text = Some(text.clone());
        text
    }

    pub(crate) fn scroll_detail_mouse_down(&mut self, visible_rows: u16, wrap_width: u16) -> bool {
        self.scroll_detail_down_by(MOUSE_WHEEL_SCROLL_ROWS, visible_rows, wrap_width)
    }

    pub(crate) fn detail_visual_rows(&self, wrap_width: u16) -> usize {
        self.selected_activity_display_lines()
            .iter()
            .map(|line| {
                transcript::ratatui_wrapped_visual_rows(&line.plain_text(), wrap_width.max(1))
            })
            .sum()
    }

    pub(crate) fn visible_nodes(&self) -> Vec<(usize, ActivityId)> {
        self.cached_visible_nodes().clone()
    }

    pub(crate) fn open_skills_modal(&mut self, rows: Vec<SkillToggleRow>, visible: usize) {
        self.open_skills_modal_scoped(rows, visible, SettingsScope::Global, "Global".to_string());
    }

    pub(crate) fn open_tools_modal(&mut self, rows: Vec<ToolToggleRow>, visible: usize) {
        self.open_tools_modal_scoped(rows, visible, SettingsScope::Global, "Global".to_string());
    }

    pub(crate) fn open_subagents_modal(
        &mut self,
        rows: Vec<SubagentProfileToggleRow>,
        visible: usize,
    ) {
        self.open_subagents_modal_scoped(
            rows,
            visible,
            SettingsScope::Global,
            "Global".to_string(),
        );
    }

    pub(crate) fn toggle_selected_tool(&mut self) -> Option<(String, bool)> {
        let m = self.modals.tools_modal.as_mut()?;
        let r = m.rows.get_mut(m.selected)?;
        r.enabled = !r.enabled;
        Some((r.name.clone(), r.enabled))
    }

    pub(crate) fn open_rewind_picker(&mut self, plans: Vec<crate::checkpoints::RestorePlan>) {
        let previews = plans
            .iter()
            .map(crate::shell::format_rewind_plan_for_tui)
            .collect();
        self.open_rewind_picker_with_previews(plans, previews);
    }

    pub(crate) fn prompt_cursor(&self) -> usize {
        self.prompt_editor.cursor()
    }

    pub(crate) fn prompt_cursor_visible(&self) -> bool {
        self.prompt_editor.cursor_visible()
    }

    pub(crate) fn set_prompt_cursor_visible(&mut self, visible: bool) {
        self.prompt_editor.set_cursor_visible(visible);
    }

    pub(crate) fn prompt_visual_rows(&self, wrap_width: u16) -> usize {
        self.prompt_editor.visual_rows(wrap_width)
    }
}

fn activity_detail_plain_text(summary: &[DisplayLine], body: &[DisplayLine]) -> String {
    let mut lines = summary.to_vec();
    if !body.is_empty() {
        lines.push(DisplayLine::plain(""));
        lines.extend_from_slice(body);
    }
    crate::rendering::plain_projection(&lines)
}
