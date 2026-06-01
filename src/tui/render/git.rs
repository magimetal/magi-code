use super::{activity::display_line_to_tui_line, hotkey_line, pane_text_area, themed_block};
use crate::tui::{
    state::{GitPaneStatus, MissionControlState},
    theme::MATRIX_GREEN,
};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph, Wrap},
};

pub(super) fn draw_file_list(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let active = state.is_activity_tree_focused();
    let block = themed_block("", active)
        .title(hotkey_line(
            " Git Changes [Alt-1] ",
            MATRIX_GREEN.title(active),
        ))
        .title(
            super::padded_title_text(
                format!("{} Files", state.git_changed_count()),
                MATRIX_GREEN.title(active),
            )
            .alignment(Alignment::Right),
        );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    if text_area.height == 0 || text_area.width == 0 {
        return;
    }
    match &state.git_pane.status {
        GitPaneStatus::NotLoaded => draw_message(frame, text_area, "Git status not loaded."),
        GitPaneStatus::Clean => draw_message(frame, text_area, "No changed files"),
        GitPaneStatus::Message(message) => draw_message(frame, text_area, message),
        GitPaneStatus::Ready => {
            if state.git_pane.rows.is_empty() {
                draw_message(frame, text_area, "No changed files");
                return;
            }
            let scroll = usize::from(state.git_pane.list_render_scroll(text_area.height));
            let items = state
                .git_pane
                .rows
                .iter()
                .skip(scroll)
                .take(text_area.height as usize)
                .map(|row| {
                    ListItem::new(Line::from(vec![
                        Span::styled(format!("{:<2} ", row.status), MATRIX_GREEN.muted(active)),
                        Span::styled(row.path.clone(), MATRIX_GREEN.pane()),
                    ]))
                })
                .collect::<Vec<_>>();
            let mut list_state = ListState::default()
                .with_selected(Some(state.git_pane.selected.saturating_sub(scroll)));
            frame.render_stateful_widget(
                List::new(items)
                    .style(MATRIX_GREEN.pane())
                    .highlight_style(MATRIX_GREEN.selection())
                    .highlight_symbol("> "),
                text_area,
                &mut list_state,
            );
        }
    }
}

pub(super) fn draw_diff_detail(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let active = state.is_activity_detail_focused();
    let title = state
        .selected_git_file()
        .map(|row| format!(" Git Diff [Alt-2] {} ", row.path))
        .unwrap_or_else(|| " Git Diff [Alt-2] ".to_string());
    let block = themed_block("", active).title(hotkey_line(title, MATRIX_GREEN.title(active)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    if text_area.height == 0 || text_area.width == 0 {
        return;
    }
    let lines = state
        .git_pane
        .diff_display_lines
        .clone()
        .into_iter()
        .map(display_line_to_tui_line)
        .collect::<Vec<_>>();
    frame.render_widget(
        Paragraph::new(lines)
            .style(MATRIX_GREEN.pane())
            .wrap(Wrap { trim: false })
            .scroll((
                state
                    .git_pane
                    .diff_render_scroll(text_area.height, text_area.width.max(1)),
                0,
            )),
        text_area,
    );
}

fn draw_message(frame: &mut Frame<'_>, area: Rect, message: &str) {
    frame.render_widget(
        Paragraph::new(message.to_string())
            .style(MATRIX_GREEN.muted(false))
            .wrap(Wrap { trim: false }),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::state::{GitChangedFile, GitPaneStatus, RightColumnTab};
    use ratatui::{Terminal, backend::TestBackend};

    fn rendered(state: &MissionControlState) -> String {
        let backend = TestBackend::new(100, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| crate::tui::render::draw(frame, state))
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    }

    #[test]
    fn git_tab_renders_clean_state() {
        let mut state = MissionControlState::default();
        state.set_right_column_tab(RightColumnTab::Git);
        state.replace_git_status(GitPaneStatus::Clean, Vec::new());
        assert!(rendered(&state).contains("No changed files"));
    }

    #[test]
    fn git_tab_renders_changed_files_and_selected_diff() {
        let mut state = MissionControlState::default();
        state.set_right_column_tab(RightColumnTab::Git);
        state.replace_git_status(
            GitPaneStatus::Ready,
            vec![GitChangedFile {
                status: "M".to_string(),
                path: "src/lib.rs".to_string(),
                staged: false,
                unstaged: true,
                untracked: false,
            }],
        );
        state.replace_git_diff_text("diff --git a/src/lib.rs b/src/lib.rs\n-old\n+new".to_string());
        let rendered = rendered(&state);
        assert!(rendered.contains("Git Changes [Alt-1]"), "{rendered}");
        assert!(rendered.contains("Git Diff [Alt-2]"), "{rendered}");
        assert!(rendered.contains("src/lib.rs"), "{rendered}");
        assert!(rendered.contains("+new"), "{rendered}");
    }

    #[test]
    fn git_tab_renders_untracked_file_contents() {
        let mut state = MissionControlState::default();
        state.set_right_column_tab(RightColumnTab::Git);
        state.replace_git_status(
            GitPaneStatus::Ready,
            vec![GitChangedFile {
                status: "??".to_string(),
                path: "new.txt".to_string(),
                staged: false,
                unstaged: false,
                untracked: true,
            }],
        );
        state.replace_git_diff_text("first line\nsecond line".to_string());
        let rendered = rendered(&state);
        assert!(rendered.contains("??"), "{rendered}");
        assert!(rendered.contains("new.txt"), "{rendered}");
        assert!(rendered.contains("first line"), "{rendered}");
        assert!(rendered.contains("second line"), "{rendered}");
    }
}
