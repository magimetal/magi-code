use crate::{
    rendering::{DisplayLine, RenderInputKind, render},
    tui::{theme::MATRIX_GREEN, transcript},
};
use ratatui::text::{Line, Span};
use std::cell::Cell;
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum RightColumnTab {
    #[default]
    Activity,
    Git,
}

impl RightColumnTab {
    pub(crate) fn next(self) -> Self {
        match self {
            Self::Activity => Self::Git,
            Self::Git => Self::Activity,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitChangedFile {
    pub(crate) status: String,
    pub(crate) path: String,
    pub(crate) staged: bool,
    pub(crate) unstaged: bool,
    pub(crate) untracked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum GitPaneStatus {
    #[default]
    NotLoaded,
    Clean,
    Ready,
    Message(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RenderedGitDiff {
    pub(crate) text: String,
    pub(crate) lines: Vec<Line<'static>>,
    pub(crate) line_widths: Vec<usize>,
}

impl RenderedGitDiff {
    pub(crate) fn from_text(text: String) -> Self {
        let kind = if looks_like_diff(&text) {
            RenderInputKind::Diff
        } else {
            RenderInputKind::Plain
        };
        let display_lines = render(&text, kind);
        let line_widths = display_lines
            .iter()
            .map(|line| UnicodeWidthStr::width(line.plain_text().as_str()).max(1))
            .collect();
        let lines = display_lines
            .into_iter()
            .map(display_line_to_tui_line)
            .collect();
        Self {
            text,
            lines,
            line_widths,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitDiffVisibleWindow {
    pub(crate) lines: Vec<Line<'static>>,
    pub(crate) scroll_offset: u16,
}

#[derive(Debug, Default)]
pub(crate) struct GitPaneState {
    pub(crate) status: GitPaneStatus,
    pub(crate) rows: Vec<GitChangedFile>,
    pub(crate) selected: usize,
    pub(crate) list_scroll: usize,
    pub(crate) diff_text: String,
    pub(crate) diff_display_lines: Vec<Line<'static>>,
    pub(crate) diff_scroll: usize,
    diff_line_widths: Vec<usize>,
    diff_visual_row_cache: Cell<Option<(u16, usize)>>,
}

impl GitPaneState {
    pub(crate) fn changed_count(&self) -> usize {
        self.rows.len()
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn replace_status(&mut self, status: GitPaneStatus, rows: Vec<GitChangedFile>) {
        self.status = status;
        self.rows = rows;
        self.clamp_selection();
        self.clamp_list_scroll(1);
        if self.rows.is_empty() {
            self.selected = 0;
            self.list_scroll = 0;
        }
        self.replace_diff_text(match &self.status {
            GitPaneStatus::NotLoaded => "Git status not loaded.".to_string(),
            GitPaneStatus::Clean => "No changed files".to_string(),
            GitPaneStatus::Ready => "Select a changed file to view its diff.".to_string(),
            GitPaneStatus::Message(message) => message.clone(),
        });
    }

    pub(crate) fn replace_diff_text(&mut self, text: String) {
        self.replace_rendered_diff(RenderedGitDiff::from_text(text));
    }

    pub(crate) fn replace_rendered_diff(&mut self, rendered: RenderedGitDiff) {
        self.diff_text = rendered.text;
        self.diff_display_lines = rendered.lines;
        self.diff_line_widths = rendered.line_widths;
        self.diff_visual_row_cache.set(None);
        self.diff_scroll = 0;
    }

    pub(crate) fn selected_file(&self) -> Option<&GitChangedFile> {
        self.rows.get(self.selected)
    }

    pub(crate) fn select_previous(&mut self) -> bool {
        let before = self.selected;
        self.selected = self.selected.saturating_sub(1);
        if self.selected != before {
            self.diff_scroll = 0;
            true
        } else {
            false
        }
    }

    pub(crate) fn select_next(&mut self) -> bool {
        let before = self.selected;
        if !self.rows.is_empty() {
            self.selected = (self.selected + 1).min(self.rows.len() - 1);
        }
        if self.selected != before {
            self.diff_scroll = 0;
            true
        } else {
            false
        }
    }

    pub(crate) fn click_visible_row(&mut self, row: u16, visible_rows: u16) -> bool {
        let index = usize::from(self.list_render_scroll(visible_rows)).saturating_add(row as usize);
        if index >= self.rows.len() {
            return false;
        }
        let before = self.selected;
        self.selected = index;
        if before != self.selected {
            self.diff_scroll = 0;
            true
        } else {
            false
        }
    }

    pub(crate) fn scroll_files_up_by(&mut self, rows: u16, visible_rows: u16) -> bool {
        let before = self.list_render_scroll(visible_rows);
        self.list_scroll = usize::from(before)
            .saturating_sub(usize::from(rows))
            .min(self.list_scroll_overflow(visible_rows));
        self.list_render_scroll(visible_rows) != before
    }

    pub(crate) fn scroll_files_down_by(&mut self, rows: u16, visible_rows: u16) -> bool {
        let before = self.list_render_scroll(visible_rows);
        self.list_scroll = usize::from(before)
            .saturating_add(usize::from(rows))
            .min(self.list_scroll_overflow(visible_rows));
        self.list_render_scroll(visible_rows) != before
    }

    pub(crate) fn list_render_scroll(&self, visible_rows: u16) -> u16 {
        let overflow = self.list_scroll_overflow(visible_rows);
        let scroll = self.list_scroll.min(overflow);
        if self.rows.is_empty() {
            return transcript::usize_to_u16_saturating(scroll);
        }

        let visible_rows = usize::from(visible_rows.max(1));
        let selected = self.selected.min(self.rows.len() - 1);
        let scroll_usize = scroll;
        let adjusted = if selected < scroll_usize {
            selected
        } else if selected >= scroll_usize.saturating_add(visible_rows) {
            selected.saturating_add(1).saturating_sub(visible_rows)
        } else {
            scroll_usize
        };
        transcript::usize_to_u16_saturating(adjusted.min(overflow))
    }

    pub(crate) fn list_scroll_overflow(&self, visible_rows: u16) -> usize {
        self.rows.len().saturating_sub(visible_rows.max(1) as usize)
    }

    pub(crate) fn scroll_diff_up_by(
        &mut self,
        rows: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        let before = self.diff_render_scroll(visible_rows, wrap_width);
        self.diff_scroll = self
            .diff_scroll
            .saturating_sub(usize::from(rows))
            .min(self.diff_scroll_overflow(visible_rows, wrap_width));
        self.diff_render_scroll(visible_rows, wrap_width) != before
    }

    pub(crate) fn scroll_diff_down_by(
        &mut self,
        rows: u16,
        visible_rows: u16,
        wrap_width: u16,
    ) -> bool {
        let before = self.diff_render_scroll(visible_rows, wrap_width);
        self.diff_scroll = self
            .diff_scroll
            .saturating_add(usize::from(rows))
            .min(self.diff_scroll_overflow(visible_rows, wrap_width));
        self.diff_render_scroll(visible_rows, wrap_width) != before
    }

    pub(crate) fn diff_render_scroll(&self, visible_rows: u16, wrap_width: u16) -> u16 {
        transcript::usize_to_u16_saturating(
            self.diff_scroll
                .min(self.diff_scroll_overflow(visible_rows, wrap_width)),
        )
    }

    pub(crate) fn diff_scroll_overflow(&self, visible_rows: u16, wrap_width: u16) -> usize {
        self.diff_visual_rows(wrap_width)
            .saturating_sub(visible_rows.max(1) as usize)
    }

    pub(crate) fn diff_visible_window(
        &self,
        visible_rows: u16,
        wrap_width: u16,
    ) -> GitDiffVisibleWindow {
        if visible_rows == 0 || wrap_width == 0 || self.diff_display_lines.is_empty() {
            return GitDiffVisibleWindow {
                lines: Vec::new(),
                scroll_offset: 0,
            };
        }

        let start_row = usize::from(self.diff_render_scroll(visible_rows, wrap_width));
        let end_row = start_row.saturating_add(usize::from(visible_rows));
        let wrap_width = usize::from(wrap_width.max(1));
        let mut current_row = 0usize;
        let mut lines = Vec::new();
        let mut scroll_offset = 0;

        for (index, line) in self.diff_display_lines.iter().enumerate() {
            let width = self
                .diff_line_widths
                .get(index)
                .copied()
                .unwrap_or(1)
                .max(1);
            let line_rows = width.saturating_add(wrap_width - 1) / wrap_width;
            let next_row = current_row.saturating_add(line_rows.max(1));
            if next_row <= start_row {
                current_row = next_row;
                continue;
            }
            if current_row >= end_row {
                break;
            }
            if lines.is_empty() && start_row > current_row {
                scroll_offset = transcript::usize_to_u16_saturating(start_row - current_row);
            }
            lines.push(line.clone());
            current_row = next_row;
        }

        GitDiffVisibleWindow {
            lines,
            scroll_offset,
        }
    }

    fn diff_visual_rows(&self, wrap_width: u16) -> usize {
        let wrap_width = wrap_width.max(1);
        if let Some((cached_width, cached_rows)) = self.diff_visual_row_cache.get()
            && cached_width == wrap_width
        {
            return cached_rows;
        }
        let wrap_width_usize = usize::from(wrap_width);
        let rows = self
            .diff_line_widths
            .iter()
            .map(|width| width.saturating_add(wrap_width_usize - 1) / wrap_width_usize)
            .sum::<usize>()
            .max(1);
        self.diff_visual_row_cache.set(Some((wrap_width, rows)));
        rows
    }

    fn clamp_selection(&mut self) {
        if self.rows.is_empty() {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(self.rows.len() - 1);
        }
    }

    fn clamp_list_scroll(&mut self, visible_rows: u16) {
        self.list_scroll = self
            .list_scroll
            .min(self.list_scroll_overflow(visible_rows));
    }
}

fn display_line_to_tui_line(line: DisplayLine) -> Line<'static> {
    Line::from(
        line.spans
            .into_iter()
            .map(|span| Span::styled(span.text, MATRIX_GREEN.display_role(span.role)))
            .collect::<Vec<_>>(),
    )
}

fn looks_like_diff(text: &str) -> bool {
    text.lines().any(|line| {
        line.starts_with("diff --git ") || line.starts_with("@@") || line.starts_with("--- ")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::DisplayRole;

    fn row(path: &str) -> GitChangedFile {
        GitChangedFile {
            status: "M".to_string(),
            path: path.to_string(),
            staged: false,
            unstaged: true,
            untracked: false,
        }
    }

    fn line_text(line: &Line<'_>) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    }

    #[test]
    fn rendered_git_diff_from_text_classifies_diff_and_plain() {
        let diff = RenderedGitDiff::from_text("diff --git a/a b/a\n-old\n+new".to_string());
        assert_eq!(diff.text, "diff --git a/a b/a\n-old\n+new");
        assert_eq!(diff.lines.len(), 3);
        assert_eq!(
            diff.lines[2].spans[0].style,
            MATRIX_GREEN.display_role(DisplayRole::DiffInserted)
        );

        let plain = RenderedGitDiff::from_text("+not a diff without markers".to_string());
        assert_eq!(plain.lines.len(), 1);
        assert_eq!(
            plain.lines[0].spans[0].style,
            MATRIX_GREEN.display_role(DisplayRole::Plain)
        );
    }

    #[test]
    fn large_diff_visible_window_returns_bounded_line_count() {
        let mut state = GitPaneState::default();
        state.replace_rendered_diff(RenderedGitDiff::from_text(
            (0..200)
                .map(|line| format!("line {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
        ));

        let window = state.diff_visible_window(6, 80);

        assert_eq!(window.scroll_offset, 0);
        assert_eq!(window.lines.len(), 6);
        assert!(line_text(&window.lines[0]).contains("line 0"));
    }

    #[test]
    fn diff_visible_window_scroll_shows_later_lines() {
        let mut state = GitPaneState::default();
        state.replace_rendered_diff(RenderedGitDiff::from_text(
            (0..30)
                .map(|line| format!("sentinel-{line}"))
                .collect::<Vec<_>>()
                .join("\n"),
        ));
        assert!(state.scroll_diff_down_by(12, 4, 80));

        let window = state.diff_visible_window(4, 80);
        let rendered = window
            .lines
            .iter()
            .map(line_text)
            .collect::<Vec<_>>()
            .join("\n");

        assert!(rendered.contains("sentinel-12"), "{rendered}");
        assert!(!rendered.contains("sentinel-0"), "{rendered}");
    }

    #[test]
    fn diff_visible_window_sets_scroll_offset_for_wrapped_line() {
        let mut state = GitPaneState::default();
        state.replace_rendered_diff(RenderedGitDiff::from_text(
            "abcdefghijklmnopqrst".to_string(),
        ));
        assert!(state.scroll_diff_down_by(2, 1, 5));

        let window = state.diff_visible_window(1, 5);

        assert_eq!(window.lines.len(), 1);
        assert_eq!(window.scroll_offset, 2);
    }

    #[test]
    fn diff_visible_window_handles_tiny_pane() {
        let mut state = GitPaneState::default();
        state.replace_rendered_diff(RenderedGitDiff::from_text("line".to_string()));

        let window = state.diff_visible_window(0, 0);

        assert!(window.lines.is_empty());
        assert_eq!(window.scroll_offset, 0);
    }

    #[test]
    fn git_selection_clamps_after_refresh() {
        let mut state = GitPaneState {
            selected: 4,
            list_scroll: 3,
            ..Default::default()
        };
        state.replace_status(GitPaneStatus::Ready, vec![row("a"), row("b")]);
        assert_eq!(state.selected, 1);
        assert_eq!(state.list_scroll, 1);

        state.replace_status(GitPaneStatus::Clean, Vec::new());
        assert_eq!(state.selected, 0);
        assert_eq!(state.list_scroll, 0);
        assert_eq!(state.diff_text, "No changed files");
    }

    #[test]
    fn git_diff_scroll_is_bounded() {
        let mut state = GitPaneState::default();
        state.replace_diff_text(
            (0..10)
                .map(|line| format!("line {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        assert!(state.scroll_diff_down_by(20, 3, 80));
        assert_eq!(state.diff_render_scroll(3, 80), 7);
        assert!(state.scroll_diff_up_by(2, 3, 80));
        assert_eq!(state.diff_render_scroll(3, 80), 5);
    }

    #[test]
    fn git_diff_rebuilds_cached_lines_and_visual_rows_on_replace() {
        let mut state = GitPaneState::default();
        state.replace_diff_text("short".to_string());
        assert_eq!(state.diff_display_lines.len(), 1);
        assert_eq!(state.diff_render_scroll(1, 80), 0);
        assert_eq!(state.diff_visual_row_cache.get(), Some((80, 1)));

        state.replace_diff_text("long line wraps".to_string());
        assert_eq!(state.diff_display_lines.len(), 1);
        assert_eq!(state.diff_visual_row_cache.get(), None);
        assert!(state.scroll_diff_down_by(10, 1, 4));
        assert_eq!(
            state.diff_visual_row_cache.get().map(|(width, _)| width),
            Some(4)
        );
    }

    #[test]
    fn git_keyboard_selection_scroll_keeps_selected_row_visible() {
        let mut state = GitPaneState::default();
        state.replace_status(
            GitPaneStatus::Ready,
            (0..10)
                .map(|index| row(&format!("file-{index}.txt")))
                .collect(),
        );

        for _ in 0..9 {
            state.select_next();
            let scroll = usize::from(state.list_render_scroll(3));
            assert!(state.selected >= scroll, "selected row above viewport");
            assert!(state.selected < scroll + 3, "selected row below viewport");
        }
        assert_eq!(state.selected, 9);
        assert_eq!(state.list_render_scroll(3), 7);

        for _ in 0..9 {
            state.select_previous();
            let scroll = usize::from(state.list_render_scroll(3));
            assert!(state.selected >= scroll, "selected row above viewport");
            assert!(state.selected < scroll + 3, "selected row below viewport");
        }
        assert_eq!(state.selected, 0);
        assert_eq!(state.list_render_scroll(3), 0);
    }
}
