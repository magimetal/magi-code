use super::*;

const ACTIVITY_ROW_MIN_WIDTH: u16 = 8;

pub(in crate::tui::render) fn activity_tree_row_area(
    area: Rect,
    state: &MissionControlState,
    target_id: &crate::output::ActivityId,
) -> Option<Rect> {
    let text_area = activity_tree_text_area(area);
    if text_area.width < ACTIVITY_ROW_MIN_WIDTH || text_area.height == 0 {
        return None;
    }
    let visible = state.cached_visible_nodes();
    let render_scroll = state.activity_tree_render_scroll(text_area.height);
    let row = activity_tree_projection(&visible, render_scroll, usize::from(text_area.height))
        .find_map(|(index, (_, id))| {
            (id == target_id).then_some(index.saturating_sub(render_scroll))
        })?;
    Some(Rect::new(
        text_area.x,
        text_area
            .y
            .saturating_add(super::super::usize_to_u16_saturating(row)),
        super::super::scroll_view_content_width(text_area),
        1,
    ))
}

pub(super) fn rendered_detail_lines(detail_text: &str) -> Vec<Line<'static>> {
    let is_git_diff = detail_text.lines().any(|line| {
        line.starts_with("diff --git ") || line.starts_with("@@ ") || line.starts_with("--- ")
    });
    let kind = if is_git_diff {
        crate::rendering::RenderInputKind::Diff
    } else {
        crate::rendering::RenderInputKind::Plain
    };
    crate::rendering::render(detail_text, kind)
        .into_iter()
        .map(|line| display_line_to_tui_line_with_theme(MissionControlTheme::default(), line))
        .collect()
}
