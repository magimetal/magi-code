use super::render::{pane_text_area, themed_block};
use crate::{
    output::{redact_sensitive_text, ActivityKind},
    rendering::{render, DisplayLine, RenderInputKind},
    tui::{
        state::{activity_status_mark, compact_activity_metadata, MissionControlState},
        theme::MATRIX_GREEN,
    },
};
use ratatui::{
    layout::Rect,
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
    Frame,
};

pub(super) fn draw_tree(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let activity_focused = !state.focus_input;
    let visible = state.visible_nodes();
    let mut lines = Vec::new();
    for (index, (depth, id)) in visible.iter().enumerate() {
        if let Some(node) = state.nodes.get(id) {
            let marker = if !state.has_activity_children(id) {
                "•"
            } else if state.expanded.contains(id) {
                "▾"
            } else {
                "▸"
            };
            let prefix = "  ".repeat(*depth);
            let selected = index == state.selected;
            let base_style = MATRIX_GREEN.label(selected, activity_focused);
            let metadata = compact_activity_metadata(&node.metadata.fields, 2);
            let mut spans = vec![
                Span::styled(prefix, base_style),
                Span::styled(
                    marker,
                    MATRIX_GREEN
                        .dim(activity_focused)
                        .bg(base_style.bg.unwrap_or(MATRIX_GREEN.background)),
                ),
                Span::styled(" ", base_style),
                Span::styled(
                    activity_status_mark(node.status),
                    MATRIX_GREEN.status(node.status, selected, activity_focused),
                ),
                Span::styled(" ", base_style),
                Span::styled(
                    kind_mark(&node.kind),
                    MATRIX_GREEN.kind(&node.kind, selected, activity_focused),
                ),
                Span::styled(" ", base_style),
                Span::styled(redact_sensitive_text(&node.metadata.label), base_style),
            ];
            if !metadata.is_empty() {
                spans.push(Span::styled(" · ", MATRIX_GREEN.dim(activity_focused)));
                spans.push(Span::styled(metadata, MATRIX_GREEN.muted(activity_focused)));
            }
            lines.push(Line::from(spans));
        }
    }
    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            "No activity yet. Type a prompt below.",
            MATRIX_GREEN.dim(activity_focused),
        )));
    }
    let block = themed_block(
        format!("Activity Tree ({})", state.nodes.len()),
        activity_focused,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    let visible_rows = text_area.height;
    frame.render_widget(
        Paragraph::new(lines)
            .style(MATRIX_GREEN.pane())
            .scroll((state.activity_tree_render_scroll(visible_rows), 0)),
        text_area,
    );
}

pub(super) fn draw_detail(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let block = themed_block("Selected Activity Detail", !state.focus_input);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    let visible_rows = text_area.height;
    let wrap_width = text_area.width.max(1);
    let detail_text = state.selected_activity_text();
    let detail_lines = rendered_detail_lines(&detail_text);
    frame.render_widget(
        Paragraph::new(detail_lines)
            .style(MATRIX_GREEN.pane())
            .wrap(Wrap { trim: false })
            .scroll((state.detail_render_scroll(visible_rows, wrap_width), 0)),
        text_area,
    );
}

fn rendered_detail_lines(detail_text: &str) -> Vec<Line<'static>> {
    let detail_kind = if looks_like_git_diff(detail_text) {
        RenderInputKind::Diff
    } else {
        RenderInputKind::Plain
    };
    render(detail_text, detail_kind)
        .into_iter()
        .map(display_line_to_tui_line)
        .collect()
}

fn looks_like_git_diff(text: &str) -> bool {
    text.lines().any(|line| {
        line.starts_with("diff --git ") || line.starts_with("@@ ") || line.starts_with("--- ")
    })
}

fn display_line_to_tui_line(line: DisplayLine) -> Line<'static> {
    Line::from(
        line.spans
            .into_iter()
            .map(|span| Span::styled(span.text, MATRIX_GREEN.display_role(span.role)))
            .collect::<Vec<_>>(),
    )
}

fn kind_mark(kind: &ActivityKind) -> &'static str {
    match kind {
        ActivityKind::Tool => "⚙",
        ActivityKind::SubagentBatch => "▣",
        ActivityKind::SubagentTask => "◇",
        ActivityKind::Assistant => "✦",
        ActivityKind::Diagnostic => "!",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::DisplayRole;

    #[test]
    fn mixed_activity_detail_with_embedded_diff_uses_diff_styles() {
        let detail = "Status: finished\nOutput preview:\nDIFF:\ndiff --git a/file.txt b/file.txt\n--- a/file.txt\n+++ b/file.txt\n@@ -1,1 +1,1 @@\n-old\n+new\n context";
        let lines = rendered_detail_lines(detail);

        assert_eq!(lines[0].spans[0].content.as_ref(), "Status: finished");
        let file_header = MATRIX_GREEN.display_role(DisplayRole::DiffFileHeader);
        let hunk_header = MATRIX_GREEN.display_role(DisplayRole::DiffHunkHeader);
        let removed = MATRIX_GREEN.display_role(DisplayRole::DiffRemoved);
        let inserted = MATRIX_GREEN.display_role(DisplayRole::DiffInserted);
        assert!(lines.iter().any(|line| line.spans[0].content.as_ref()
            == "diff --git a/file.txt b/file.txt"
            && line.spans[0].style == file_header));
        assert!(lines
            .iter()
            .any(|line| line.spans[0].content.as_ref() == "@@ -1,1 +1,1 @@"
                && line.spans[0].style == hunk_header));
        assert!(
            lines
                .iter()
                .any(|line| line.spans[0].content.as_ref() == "-old"
                    && line.spans[0].style == removed)
        );
        assert!(lines.iter().any(
            |line| line.spans[0].content.as_ref() == "+new" && line.spans[0].style == inserted
        ));
    }
}
