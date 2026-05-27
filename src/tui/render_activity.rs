use super::render::{pane_text_area, themed_block};
use crate::{
    output::{ActivityId, ActivityKind, redact_sensitive_text},
    rendering::DisplayLine,
    tui::{
        state::{MissionControlState, activity_status_mark, compact_activity_metadata},
        theme::MATRIX_GREEN,
    },
};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

const ACTIVITY_ROW_EFFECT_MIN_WIDTH: u16 = 8;

pub(crate) fn activity_tree_row_area(
    area: Rect,
    state: &MissionControlState,
    target_id: &ActivityId,
) -> Option<Rect> {
    let text_area = activity_tree_text_area(area);
    if text_area.width < ACTIVITY_ROW_EFFECT_MIN_WIDTH || text_area.height == 0 {
        return None;
    }
    let visible = state.cached_visible_nodes();
    let render_scroll = usize::from(state.activity_tree_render_scroll(text_area.height));
    let row = visible
        .iter()
        .enumerate()
        .skip(render_scroll)
        .take(usize::from(text_area.height))
        .find_map(|(index, (_, id))| (id == target_id).then_some(index - render_scroll))?;
    Some(Rect::new(
        text_area.x,
        text_area.y.saturating_add(row as u16),
        text_area.width,
        1,
    ))
}

fn activity_tree_text_area(area: Rect) -> Rect {
    pane_text_area(themed_block("", false).inner(area))
}

pub(super) fn draw_tree(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let activity_focused = state.is_activity_tree_focused();
    let visible = state.cached_visible_nodes();
    let block = themed_block(
        format!("Activity Tree (Alt-2) · {}", state.nodes.len()),
        activity_focused,
    );
    frame.render_widget(block, area);
    let text_area = activity_tree_text_area(area);
    let visible_rows = text_area.height;
    let render_scroll = usize::from(state.activity_tree_render_scroll(visible_rows));
    let mut lines = Vec::new();
    for (index, (depth, id)) in visible
        .iter()
        .enumerate()
        .skip(render_scroll)
        .take(usize::from(visible_rows))
    {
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
    if lines.is_empty() && visible.is_empty() {
        lines.push(Line::from(Span::styled(
            "No activity yet. Type a prompt below.",
            MATRIX_GREEN.dim(activity_focused),
        )));
    }
    frame.render_widget(Paragraph::new(lines).style(MATRIX_GREEN.pane()), text_area);
}

pub(super) fn draw_detail(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let active = state.is_activity_detail_focused();
    let block = themed_block("Selected Activity Detail (Alt-3)", active);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    let visible_rows = text_area.height;
    let wrap_width = text_area.width.max(1);
    let detail_lines = state
        .selected_activity_display_lines()
        .into_iter()
        .map(display_line_to_tui_line)
        .collect::<Vec<_>>();
    frame.render_widget(
        Paragraph::new(detail_lines)
            .style(MATRIX_GREEN.pane())
            .wrap(Wrap { trim: false })
            .scroll((state.detail_render_scroll(visible_rows, wrap_width), 0)),
        text_area,
    );
}

#[cfg(test)]
fn rendered_detail_lines(detail_text: &str) -> Vec<Line<'static>> {
    super::state::render_activity_detail_display_lines(detail_text)
        .into_iter()
        .map(display_line_to_tui_line)
        .collect()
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
        ActivityKind::Hook => "↪",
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

    fn state_with_activity(count: usize) -> MissionControlState {
        let mut state = MissionControlState::default();
        for index in 0..count {
            state.apply_activity_event(crate::output::ActivityEvent::Started {
                id: ActivityId::new(format!("tool-{index}")),
                parent_id: None,
                kind: ActivityKind::Tool,
                status: crate::output::ActivityStatus::Running,
                metadata: crate::output::ActivityMetadata::new(format!("tool {index}")),
            });
        }
        state
    }

    #[test]
    fn activity_tree_row_area_maps_visible_row() {
        let state = state_with_activity(2);
        let area = Rect::new(0, 0, 20, 6);

        let row = activity_tree_row_area(area, &state, &ActivityId::new("tool-1")).unwrap();

        assert_eq!(row, Rect::new(2, 2, 16, 1));
    }

    #[test]
    fn activity_tree_row_area_accounts_for_render_scroll_and_skips_hidden_rows() {
        let state = state_with_activity(6);
        let area = Rect::new(0, 0, 20, 6);

        let visible = activity_tree_row_area(area, &state, &ActivityId::new("tool-5")).unwrap();
        let hidden = activity_tree_row_area(area, &state, &ActivityId::new("tool-0"));

        assert_eq!(visible, Rect::new(2, 4, 16, 1));
        assert_eq!(hidden, None);
    }

    #[test]
    fn activity_tree_row_area_skips_tiny_targets() {
        let state = state_with_activity(1);

        assert_eq!(
            activity_tree_row_area(Rect::new(0, 0, 8, 2), &state, &ActivityId::new("tool-0")),
            None
        );
    }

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
        assert!(
            lines
                .iter()
                .any(|line| line.spans[0].content.as_ref() == "@@ -1,1 +1,1 @@"
                    && line.spans[0].style == hunk_header)
        );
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

    #[test]
    fn optimization_harness_renders_large_activity_detail_without_dropping_lines() {
        // Large count is fixture data for optimization measurement, not a runtime ceiling.
        let line_count = 512;
        let detail = (0..line_count)
            .map(|index| format!("detail line {index}"))
            .collect::<Vec<_>>()
            .join("\n");

        let lines = rendered_detail_lines(&detail);

        assert_eq!(lines.len(), line_count);
        assert_eq!(lines[0].spans[0].content.as_ref(), "detail line 0");
        assert_eq!(
            lines[line_count - 1].spans[0].content.as_ref(),
            format!("detail line {}", line_count - 1)
        );
    }

    #[test]
    #[ignore = "diagnostic-only optimization measurement; run explicitly with --ignored --nocapture"]
    fn optimization_harness_measures_large_activity_detail_render() {
        // Large count is fixture data for optimization measurement, not a runtime ceiling.
        let line_count = 5_000;
        let detail = (0..line_count)
            .map(|index| format!("detail line {index}"))
            .collect::<Vec<_>>()
            .join("\n");

        let started = std::time::Instant::now();
        let lines = rendered_detail_lines(&detail);
        let elapsed = started.elapsed();

        println!(
            "optimization_harness activity_detail lines={} rendered={} elapsed={elapsed:?}",
            line_count,
            lines.len()
        );
        assert_eq!(lines.len(), line_count);
    }
}
