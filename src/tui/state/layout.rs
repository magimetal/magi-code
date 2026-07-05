use super::*;

fn selected_activity_body_window_from_cache(
    body_lines: &[DisplayLine],
    wrap_cache: &ActivityBodyWrapCache,
    detail_scroll: usize,
    body_height: u16,
) -> ActivityBodyWindow {
    let body_height = usize::from(body_height);
    let render_scroll = detail_scroll.min(wrap_cache.total_rows.saturating_sub(body_height));
    let viewport_end = render_scroll.saturating_add(body_height);
    if wrap_cache.total_rows == 0 || body_lines.is_empty() {
        return ActivityBodyWindow {
            lines: Vec::new(),
            scroll_offset: 0,
        };
    }
    let first = wrap_cache
        .row_starts
        .partition_point(|start| *start <= render_scroll)
        .saturating_sub(1);
    let mut end = first;
    while end < wrap_cache.row_starts.len()
        && wrap_cache.row_starts[end] < viewport_end
        && wrap_cache.line_rows[end] > 0
    {
        end += 1;
    }
    let scroll_offset = render_scroll.saturating_sub(wrap_cache.row_starts[first]);
    ActivityBodyWindow {
        lines: body_lines[first..end].to_vec(),
        scroll_offset,
    }
}

fn selected_activity_body_window_partial(
    body_lines: &[DisplayLine],
    detail_scroll: usize,
    body_height: u16,
    wrap_width: u16,
) -> ActivityBodyWindow {
    let visible_end = detail_scroll.saturating_add(usize::from(body_height));
    let mut current_row = 0usize;
    let mut first = None;
    let mut end = 0usize;
    let mut scroll_offset = 0usize;
    for (index, line) in body_lines.iter().enumerate() {
        let rows = transcript::ratatui_wrapped_visual_rows(&line.plain_text(), wrap_width);
        let next_row = current_row.saturating_add(rows);
        if next_row <= detail_scroll {
            current_row = next_row;
            continue;
        }
        if first.is_none() {
            first = Some(index);
            scroll_offset = detail_scroll.saturating_sub(current_row);
        }
        if current_row >= visible_end {
            break;
        }
        end = index.saturating_add(1);
        current_row = next_row;
    }
    let Some(first) = first else {
        return ActivityBodyWindow {
            lines: Vec::new(),
            scroll_offset: 0,
        };
    };
    ActivityBodyWindow {
        lines: body_lines[first..end].to_vec(),
        scroll_offset,
    }
}

impl MissionControlState {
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
        if self
            .transcript_cache
            .borrow()
            .visual_rows
            .get(&wrap_width.max(1))
            .is_none()
        {
            let before = self.transcript_scroll;
            self.transcript_scroll = self.transcript_scroll.saturating_add(usize::from(rows));
            return self.transcript_scroll != before;
        }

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
        if self
            .transcript_cache
            .borrow()
            .visual_rows
            .get(&wrap_width.max(1))
            .is_none()
        {
            let before = self.transcript_scroll;
            self.transcript_scroll = self.transcript_scroll.saturating_sub(usize::from(rows));
            return self.transcript_scroll != before;
        }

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
            let lines = super::super::transcript_cards::cached_visual_lines_ref(self, wrap_width);
            lines
                .iter()
                .map(|line| super::super::transcript_cards::visual_line_rows(line, wrap_width))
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
            super::super::transcript_cards::visual_text(self)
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
        let wrap_width = wrap_width.max(1);
        let cache_ready = self
            .activity_render_cache
            .borrow()
            .selected_detail
            .as_ref()
            .is_some_and(|detail| detail.body_wrap_cache.contains_key(&wrap_width));
        if !cache_ready && usize::from(rows) <= usize::from(visible_rows.max(1)) {
            let before = self.detail_scroll;
            self.detail_scroll = self.detail_scroll.saturating_add(usize::from(rows));
            return self.detail_scroll != before;
        }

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
        self.ensure_selected_activity_body_wrap_cache(wrap_width);
        self.activity_render_cache
            .borrow()
            .selected_detail
            .as_ref()
            .and_then(|detail| detail.body_wrap_cache.get(&wrap_width))
            .map(|cache| cache.total_rows)
            .unwrap_or_default()
    }

    pub(crate) fn selected_activity_body_window(
        &self,
        body_height: u16,
        wrap_width: u16,
    ) -> ActivityBodyWindow {
        let wrap_width = wrap_width.max(1);
        if body_height == 0 {
            return ActivityBodyWindow {
                lines: Vec::new(),
                scroll_offset: 0,
            };
        }
        self.ensure_selected_activity_detail_cache();
        let cache = self.activity_render_cache.borrow();
        let Some(detail) = cache.selected_detail.as_ref() else {
            return ActivityBodyWindow {
                lines: Vec::new(),
                scroll_offset: 0,
            };
        };
        if detail.body_lines.is_empty() {
            return ActivityBodyWindow {
                lines: Vec::new(),
                scroll_offset: 0,
            };
        }
        if let Some(wrap_cache) = detail.body_wrap_cache.get(&wrap_width) {
            return selected_activity_body_window_from_cache(
                &detail.body_lines,
                wrap_cache,
                self.detail_scroll,
                body_height,
            );
        }
        selected_activity_body_window_partial(
            &detail.body_lines,
            self.detail_scroll,
            body_height,
            wrap_width,
        )
    }

    fn ensure_selected_activity_body_wrap_cache(&self, wrap_width: u16) {
        let wrap_width = wrap_width.max(1);
        self.ensure_selected_activity_detail_cache();
        let mut cache = self.activity_render_cache.borrow_mut();
        let Some(detail) = cache.selected_detail.as_mut() else {
            return;
        };
        if detail.body_wrap_cache.contains_key(&wrap_width) {
            return;
        }
        let mut total_rows = 0usize;
        let mut line_rows = Vec::with_capacity(detail.body_lines.len());
        let mut row_starts = Vec::with_capacity(detail.body_lines.len());
        for line in &detail.body_lines {
            row_starts.push(total_rows);
            let rows = transcript::ratatui_wrapped_visual_rows(&line.plain_text(), wrap_width);
            line_rows.push(rows);
            total_rows = total_rows.saturating_add(rows);
        }
        detail.body_wrap_cache.insert(
            wrap_width,
            ActivityBodyWrapCache {
                total_rows,
                line_rows,
                row_starts,
            },
        );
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
