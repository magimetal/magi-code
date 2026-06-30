pub(in crate::tui) mod activity;
mod git;
mod header;
mod prompt;
pub(in crate::tui) mod transcript;

pub(crate) use super::layout::{TuiPane, layout_for};
use super::{
    PADDED_INLINE_SEPARATOR,
    state::{CustomProviderSetupStep, MissionControlState, RightColumnTab},
    theme::MATRIX_GREEN,
};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Margin, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap},
};

pub(crate) fn draw(frame: &mut Frame<'_>, state: &MissionControlState) {
    let layout = layout_for(frame.area(), state);
    frame.render_widget(Block::default().style(MATRIX_GREEN.app()), frame.area());

    transcript::draw_transcript(frame, layout.transcript, state);
    draw_right_tabs(frame, layout.right_tabs, state);
    match state.right_column_tab() {
        RightColumnTab::Activity => {
            activity::draw_tree(frame, layout.activity_tree, state);
            activity::draw_detail(frame, layout.detail, state);
        }
        RightColumnTab::Git => {
            git::draw_file_list(frame, layout.activity_tree, state);
            git::draw_diff_detail(frame, layout.detail, state);
        }
    }

    prompt::draw_prompt(frame, layout.prompt, state);
    prompt::draw_autocomplete(frame, frame.area(), layout.prompt, state);
    header::draw_status(frame, layout.status, state);

    if let Some(help) = layout.help {
        header::draw_help(frame, help, state);
    }
    draw_system_prompt_modal(frame, frame.area(), state);
    draw_sessions_modal(frame, frame.area(), state);
    draw_skills_modal(frame, frame.area(), state);
    draw_mcp_modal(frame, frame.area(), state);
    draw_tools_modal(frame, frame.area(), state);
    draw_subagents_modal(frame, frame.area(), state);
    draw_model_picker(frame, frame.area(), state);
    draw_login_picker(frame, frame.area(), state);
    draw_logout_confirmation(frame, frame.area(), state);
    draw_custom_provider_setup(frame, frame.area(), state);
    draw_active_login(frame, frame.area(), state);
    draw_custom_provider_replacement_confirmation(frame, frame.area(), state);
    draw_toast(frame, frame.area(), state);
}

fn draw_right_tabs(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let activity_active = state.right_column_tab() == RightColumnTab::Activity;
    let git_active = state.right_column_tab() == RightColumnTab::Git;
    let (activity, git) = right_tab_labels(state);
    let line = Line::from(vec![
        Span::styled(activity, MATRIX_GREEN.right_tab(activity_active)),
        Span::raw(" "),
        Span::styled(git, MATRIX_GREEN.right_tab(git_active)),
    ]);
    frame.render_widget(
        Paragraph::new(line)
            .style(MATRIX_GREEN.app())
            .alignment(Alignment::Right),
        area,
    );
}

fn right_tab_labels(state: &MissionControlState) -> (String, String) {
    (
        format!("[Tab] Activity {}", state.nodes.len()),
        format!("[Tab] Git {}", state.git_changed_count()),
    )
}

pub(crate) fn right_tab_at_column(
    column: u16,
    area: Rect,
    state: &MissionControlState,
) -> Option<RightColumnTab> {
    if area.height == 0
        || area.width == 0
        || column < area.x
        || column >= area.x.saturating_add(area.width)
    {
        return None;
    }
    let (activity, git) = right_tab_labels(state);
    let activity_width = activity.len() as u16;
    let git_width = git.len() as u16;
    let total_width = activity_width.saturating_add(1).saturating_add(git_width);
    let start = area.x + area.width.saturating_sub(total_width);
    let activity_end = start.saturating_add(activity_width);
    let git_start = activity_end.saturating_add(1);
    let git_end = git_start.saturating_add(git_width);

    if column >= start && column < activity_end {
        Some(RightColumnTab::Activity)
    } else if column >= git_start && column < git_end {
        Some(RightColumnTab::Git)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy)]
struct ModalSpec {
    min_width: u16,
    min_height: u16,
    width_ratio: (u16, u16),
    height: ModalHeight,
}

#[derive(Debug, Clone, Copy)]
enum ModalHeight {
    Ratio(u16, u16),
    Fixed(u16),
}

const SYSTEM_PROMPT_MODAL: ModalSpec = ModalSpec {
    min_width: 12,
    min_height: 5,
    width_ratio: (9, 10),
    height: ModalHeight::Ratio(4, 5),
};
const SESSIONS_MODAL: ModalSpec = ModalSpec {
    min_width: 12,
    min_height: 5,
    width_ratio: (9, 10),
    height: ModalHeight::Ratio(4, 5),
};
const PICKER_MODAL: ModalSpec = ModalSpec {
    min_width: 12,
    min_height: 5,
    width_ratio: (4, 5),
    height: ModalHeight::Ratio(3, 5),
};
const CONFIRMATION_MODAL: ModalSpec = ModalSpec {
    min_width: 12,
    min_height: 5,
    width_ratio: (3, 5),
    height: ModalHeight::Fixed(7),
};
const CUSTOM_PROVIDER_REPLACEMENT_MODAL: ModalSpec = ModalSpec {
    min_width: 12,
    min_height: 5,
    width_ratio: (3, 5),
    height: ModalHeight::Fixed(8),
};
const CUSTOM_PROVIDER_SETUP_MODAL: ModalSpec = ModalSpec {
    min_width: 12,
    min_height: 7,
    width_ratio: (4, 5),
    height: ModalHeight::Fixed(14),
};
const ACTIVE_LOGIN_MODAL: ModalSpec = ModalSpec {
    min_width: 12,
    min_height: 7,
    width_ratio: (9, 10),
    height: ModalHeight::Ratio(2, 3),
};

fn modal_rect(area: Rect, spec: ModalSpec) -> Option<Rect> {
    if area.width < spec.min_width || area.height < spec.min_height {
        return None;
    }
    let width = area
        .width
        .saturating_mul(spec.width_ratio.0)
        .saturating_div(spec.width_ratio.1)
        .clamp(spec.min_width, area.width);
    let height = match spec.height {
        ModalHeight::Ratio(numerator, denominator) => area
            .height
            .saturating_mul(numerator)
            .saturating_div(denominator)
            .clamp(spec.min_height, area.height),
        ModalHeight::Fixed(height) => height.min(area.height).max(spec.min_height),
    };
    Some(Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    ))
}

fn modal_text_area(area: Rect, title: &'static str, spec: ModalSpec) -> Option<Rect> {
    let modal = modal_rect(area, spec)?;
    let block = overlay_block(title);
    Some(overlay_text_area(block.inner(modal)))
}

fn draw_modal_panel(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &'static str,
    spec: ModalSpec,
) -> Option<Rect> {
    let modal = modal_rect(area, spec)?;
    frame.render_widget(Clear, modal);
    let block = overlay_block(title);
    let inner = block.inner(modal);
    frame.render_widget(block, modal);
    Some(render_overlay_fill(frame, inner))
}

pub(crate) fn system_prompt_text_area(area: Rect) -> Option<Rect> {
    let text_area = modal_text_area(area, "Current System Prompt", SYSTEM_PROMPT_MODAL)?;
    (text_area.height > 1).then_some(Rect::new(
        text_area.x,
        text_area.y.saturating_add(1),
        text_area.width,
        text_area.height.saturating_sub(1),
    ))
}

fn draw_system_prompt_modal(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(modal_state) = &state.modals.system_prompt_modal else {
        return;
    };
    let Some(text_area) =
        draw_modal_panel(frame, area, "Current System Prompt", SYSTEM_PROMPT_MODAL)
    else {
        return;
    };
    if text_area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new(hotkey_line(
            "[Esc]/[q] close  [Up]/[Down]/[Alt-Up]/[Alt-Down]/[PgUp]/[PgDn]/[Home]/[End]/wheel scroll",
            MATRIX_GREEN.muted(false),
        ))
        .style(MATRIX_GREEN.muted(false)),
        Rect::new(text_area.x, text_area.y, text_area.width, 1),
    );
    let content_area = Rect::new(
        text_area.x,
        text_area.y.saturating_add(1),
        text_area.width,
        text_area.height.saturating_sub(1),
    );
    if content_area.height == 0 {
        return;
    }
    let scroll = state.system_prompt_render_scroll(content_area.height, content_area.width.max(1));
    frame.render_widget(
        Paragraph::new(modal_state.content.clone())
            .style(MATRIX_GREEN.pane())
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0)),
        content_area,
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SessionModalAreas {
    pub(crate) help: Rect,
    pub(crate) list: Rect,
    pub(crate) preview: Option<Rect>,
}

pub(crate) fn sessions_modal_areas(area: Rect) -> Option<SessionModalAreas> {
    let text_area = modal_text_area(area, "Sessions • Preview", SESSIONS_MODAL)?;
    if text_area.height < 2 {
        return None;
    }
    let help = Rect::new(text_area.x, text_area.y, text_area.width, 1);
    let content = Rect::new(
        text_area.x,
        text_area.y.saturating_add(1),
        text_area.width,
        text_area.height.saturating_sub(1),
    );
    if content.height == 0 {
        return None;
    }
    if content.width >= 50 && content.height >= 3 {
        let columns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(35),
                Constraint::Length(1),
                Constraint::Percentage(64),
            ])
            .split(content);
        let list = block_inner(columns[0]);
        let preview = block_inner(columns[2]);
        if list.width > 0 && list.height > 0 && preview.width > 0 && preview.height > 0 {
            return Some(SessionModalAreas {
                help,
                list,
                preview: Some(preview),
            });
        }
    }
    Some(SessionModalAreas {
        help,
        list: block_inner(content),
        preview: None,
    })
}

pub(crate) fn sessions_modal_list_area(area: Rect) -> Option<Rect> {
    sessions_modal_areas(area).map(|areas| areas.list)
}

pub(crate) fn sessions_modal_preview_area(area: Rect) -> Option<Rect> {
    sessions_modal_areas(area).and_then(|areas| areas.preview)
}

pub(crate) fn skills_modal_list_area(area: Rect) -> Option<Rect> {
    picker_modal_list_area(area, "Skills", 2)
}

pub(crate) fn mcp_modal_list_area(area: Rect) -> Option<Rect> {
    picker_modal_list_area(area, "MCP Servers", 1)
}

pub(crate) fn tools_modal_list_area(area: Rect) -> Option<Rect> {
    picker_modal_list_area(area, "Tools", 2)
}

pub(crate) fn subagents_modal_list_area(area: Rect) -> Option<Rect> {
    picker_modal_list_area(area, "Subagents", 2)
}

pub(crate) fn model_picker_list_area(area: Rect, has_notice: bool) -> Option<Rect> {
    let header_rows = 1 + u16::from(has_notice);
    picker_modal_list_area(area, "Model Picker", header_rows)
}

pub(crate) fn auth_picker_list_area(area: Rect, has_notice: bool) -> Option<Rect> {
    let header_rows = 1 + u16::from(has_notice);
    picker_modal_list_area(area, "Login Providers", header_rows)
}

fn block_inner(area: Rect) -> Rect {
    Rect::new(
        area.x.saturating_add(1),
        area.y.saturating_add(1),
        area.width.saturating_sub(2),
        area.height.saturating_sub(2),
    )
}

fn picker_modal_list_area(area: Rect, title: &'static str, header_rows: u16) -> Option<Rect> {
    let text_area = modal_text_area(area, title, PICKER_MODAL)?;
    if text_area.height == 0 {
        return None;
    }
    let list_y = text_area.y.saturating_add(header_rows);
    let list_height = text_area
        .y
        .saturating_add(text_area.height)
        .saturating_sub(list_y);
    (list_height > 0).then_some(Rect::new(text_area.x, list_y, text_area.width, list_height))
}

fn draw_sessions_modal(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(picker) = &state.modals.session_picker else {
        return;
    };
    let Some(text_area) = draw_modal_panel(frame, area, "Sessions • Preview", SESSIONS_MODAL)
    else {
        return;
    };
    let Some(areas) = sessions_modal_areas(area) else {
        return;
    };
    frame.render_widget(
        Paragraph::new(hotkey_line(
            "[Tab] focus • [Up]/[Down] move/scroll • Mouse wheel scroll • [Enter] switch • [Esc] close",
            MATRIX_GREEN.muted(false),
        ))
        .style(MATRIX_GREEN.muted(false)),
        areas.help,
    );
    let content_area = Rect::new(
        text_area.x,
        text_area.y.saturating_add(1),
        text_area.width,
        text_area.height.saturating_sub(1),
    );
    let list_block_area = if areas.preview.is_some() {
        Rect::new(
            areas.list.x.saturating_sub(1),
            areas.list.y.saturating_sub(1),
            areas.list.width.saturating_add(2),
            areas.list.height.saturating_add(2),
        )
    } else {
        content_area
    };
    let list_focused =
        areas.preview.is_none() || picker.focus == crate::tui::state::SessionPickerFocus::List;
    frame.render_widget(
        Block::default()
            .title("Sessions")
            .borders(Borders::ALL)
            .border_style(MATRIX_GREEN.border(list_focused))
            .style(MATRIX_GREEN.pane()),
        list_block_area,
    );
    draw_session_list(frame, areas.list, picker);
    if let Some(preview_area) = areas.preview {
        let preview_block_area = Rect::new(
            preview_area.x.saturating_sub(1),
            preview_area.y.saturating_sub(1),
            preview_area.width.saturating_add(2),
            preview_area.height.saturating_add(2),
        );
        let preview_focused = picker.focus == crate::tui::state::SessionPickerFocus::Preview;
        frame.render_widget(
            Block::default()
                .title("Preview")
                .borders(Borders::ALL)
                .border_style(MATRIX_GREEN.border(preview_focused))
                .style(MATRIX_GREEN.pane()),
            preview_block_area,
        );
        if preview_area.height > 0 && preview_area.width > 0 {
            let preview_text = state.session_picker_preview_text();
            let scroll =
                state.session_picker_preview_render_scroll(preview_area.height, preview_area.width);
            frame.render_widget(
                Paragraph::new(preview_text)
                    .style(MATRIX_GREEN.pane())
                    .wrap(Wrap { trim: false })
                    .scroll((scroll, 0)),
                preview_area,
            );
        }
    }
}

fn draw_session_list(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &crate::tui::state::SessionPickerState,
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    if picker.rows.is_empty() {
        frame.render_widget(
            Paragraph::new("No saved sessions found").style(MATRIX_GREEN.pane()),
            area,
        );
        return;
    }
    let visible = picker
        .rows
        .iter()
        .skip(picker.scroll)
        .take(area.height as usize)
        .map(|row| {
            let marker = if row.is_current {
                "● current "
            } else {
                "          "
            };
            ListItem::new(Line::from(vec![Span::raw(format!(
                "{marker}{}",
                row.label
            ))]))
        })
        .collect::<Vec<_>>();
    let mut list_state =
        ListState::default().with_selected(Some(picker.selected.saturating_sub(picker.scroll)));
    frame.render_stateful_widget(
        List::new(visible)
            .style(MATRIX_GREEN.pane())
            .highlight_style(MATRIX_GREEN.selection())
            .highlight_symbol("> "),
        area,
        &mut list_state,
    );
}

fn draw_skills_modal(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(modal_state) = &state.modals.skills_modal else {
        return;
    };
    let Some(text_area) = draw_modal_panel(frame, area, "Skills", PICKER_MODAL) else {
        return;
    };
    if text_area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new(hotkey_line(
            "[Tab] switch scope • [Up]/[Down] move • [Enter] toggle • [Esc] close",
            MATRIX_GREEN.muted(false),
        ))
        .style(MATRIX_GREEN.muted(false)),
        Rect::new(text_area.x, text_area.y, text_area.width, 1),
    );
    frame.render_widget(
        Paragraph::new(format!("Scope: {}", modal_state.scope_label)).style(MATRIX_GREEN.pane()),
        Rect::new(
            text_area.x,
            text_area.y.saturating_add(1),
            text_area.width,
            1,
        ),
    );
    let list_y = text_area.y.saturating_add(2);
    let list_height = text_area
        .y
        .saturating_add(text_area.height)
        .saturating_sub(list_y);
    if list_height == 0 {
        return;
    }
    if modal_state.rows.is_empty() {
        frame.render_widget(
            Paragraph::new("No skills discovered").style(MATRIX_GREEN.pane()),
            Rect::new(text_area.x, list_y, text_area.width, list_height),
        );
        return;
    }
    let visible = modal_state
        .rows
        .iter()
        .skip(modal_state.scroll)
        .take(list_height as usize)
        .map(|row| {
            let mark = if row.enabled { "[x]" } else { "[ ]" };
            ListItem::new(Line::from(vec![Span::raw(format!("{mark} {}", row.name))]))
        })
        .collect::<Vec<_>>();
    let mut list_state = ListState::default().with_selected(Some(
        modal_state.selected.saturating_sub(modal_state.scroll),
    ));
    frame.render_stateful_widget(
        List::new(visible)
            .style(MATRIX_GREEN.pane())
            .highlight_style(MATRIX_GREEN.selection())
            .highlight_symbol("> "),
        Rect::new(text_area.x, list_y, text_area.width, list_height),
        &mut list_state,
    );
}

fn draw_mcp_modal(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(modal_state) = &state.modals.mcp_modal else {
        return;
    };
    let Some(text_area) = draw_modal_panel(frame, area, "MCP Servers", PICKER_MODAL) else {
        return;
    };
    if text_area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new(hotkey_line(
            "[Up]/[Down] move • [Enter] toggle • [Esc] close",
            MATRIX_GREEN.muted(false),
        ))
        .style(MATRIX_GREEN.muted(false)),
        Rect::new(text_area.x, text_area.y, text_area.width, 1),
    );
    let list_y = text_area.y.saturating_add(1);
    let list_height = text_area
        .y
        .saturating_add(text_area.height)
        .saturating_sub(list_y);
    if list_height == 0 {
        return;
    }
    if modal_state.rows.is_empty() {
        frame.render_widget(
            Paragraph::new("No MCP servers configured").style(MATRIX_GREEN.pane()),
            Rect::new(text_area.x, list_y, text_area.width, list_height),
        );
        return;
    }
    let visible = modal_state
        .rows
        .iter()
        .skip(modal_state.scroll)
        .take(list_height as usize)
        .map(|row| {
            let mark = if row.enabled { "[x]" } else { "[ ]" };
            ListItem::new(Line::from(vec![Span::raw(format!(
                "{mark} {} ({})",
                row.name, row.kind
            ))]))
        })
        .collect::<Vec<_>>();
    let mut list_state = ListState::default().with_selected(Some(
        modal_state.selected.saturating_sub(modal_state.scroll),
    ));
    frame.render_stateful_widget(
        List::new(visible)
            .style(MATRIX_GREEN.pane())
            .highlight_style(MATRIX_GREEN.selection())
            .highlight_symbol("> "),
        Rect::new(text_area.x, list_y, text_area.width, list_height),
        &mut list_state,
    );
}

fn draw_tools_modal(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(modal_state) = &state.modals.tools_modal else {
        return;
    };
    let Some(text_area) = draw_modal_panel(frame, area, "Tools", PICKER_MODAL) else {
        return;
    };
    if text_area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new(hotkey_line(
            "[Tab] switch scope • [Up]/[Down] move • [Enter] toggle • [Esc] close",
            MATRIX_GREEN.muted(false),
        ))
        .style(MATRIX_GREEN.muted(false)),
        Rect::new(text_area.x, text_area.y, text_area.width, 1),
    );
    frame.render_widget(
        Paragraph::new(format!("Scope: {}", modal_state.scope_label)).style(MATRIX_GREEN.pane()),
        Rect::new(
            text_area.x,
            text_area.y.saturating_add(1),
            text_area.width,
            1,
        ),
    );
    let list_y = text_area.y.saturating_add(2);
    let list_height = text_area
        .y
        .saturating_add(text_area.height)
        .saturating_sub(list_y);
    if list_height == 0 {
        return;
    }
    if modal_state.rows.is_empty() {
        frame.render_widget(
            Paragraph::new("No tools available").style(MATRIX_GREEN.pane()),
            Rect::new(text_area.x, list_y, text_area.width, list_height),
        );
        return;
    }
    let visible = modal_state
        .rows
        .iter()
        .skip(modal_state.scroll)
        .take(list_height as usize)
        .map(|row| {
            let mark = if row.enabled { "[x]" } else { "[ ]" };
            ListItem::new(Line::from(vec![Span::raw(format!(
                "{mark} {} ({})",
                row.name, row.kind
            ))]))
        })
        .collect::<Vec<_>>();
    let mut list_state = ListState::default().with_selected(Some(
        modal_state.selected.saturating_sub(modal_state.scroll),
    ));
    frame.render_stateful_widget(
        List::new(visible)
            .style(MATRIX_GREEN.pane())
            .highlight_style(MATRIX_GREEN.selection())
            .highlight_symbol("> "),
        Rect::new(text_area.x, list_y, text_area.width, list_height),
        &mut list_state,
    );
}

fn draw_subagents_modal(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(modal_state) = &state.modals.subagents_modal else {
        return;
    };
    let Some(text_area) = draw_modal_panel(frame, area, "Subagents", PICKER_MODAL) else {
        return;
    };
    if text_area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new(hotkey_line(
            "[Tab] switch scope • [Up]/[Down] move • [Enter] toggle • [Esc] close",
            MATRIX_GREEN.muted(false),
        ))
        .style(MATRIX_GREEN.muted(false)),
        Rect::new(text_area.x, text_area.y, text_area.width, 1),
    );
    frame.render_widget(
        Paragraph::new(format!("Scope: {}", modal_state.scope_label)).style(MATRIX_GREEN.pane()),
        Rect::new(
            text_area.x,
            text_area.y.saturating_add(1),
            text_area.width,
            1,
        ),
    );
    let list_y = text_area.y.saturating_add(2);
    let list_height = text_area
        .y
        .saturating_add(text_area.height)
        .saturating_sub(list_y);
    if list_height == 0 {
        return;
    }
    if modal_state.rows.is_empty() {
        frame.render_widget(
            Paragraph::new("No subagent profiles discovered").style(MATRIX_GREEN.pane()),
            Rect::new(text_area.x, list_y, text_area.width, list_height),
        );
        return;
    }
    let visible = modal_state
        .rows
        .iter()
        .skip(modal_state.scroll)
        .take(list_height as usize)
        .map(|row| {
            let mark = if row.enabled { "[x]" } else { "[ ]" };
            let label = if row.description.is_empty() {
                format!("{mark} {}", row.id)
            } else {
                format!("{mark} {} — {}", row.id, row.description)
            };
            ListItem::new(Line::from(vec![Span::raw(label)]))
        })
        .collect::<Vec<_>>();
    let mut list_state = ListState::default().with_selected(Some(
        modal_state.selected.saturating_sub(modal_state.scroll),
    ));
    frame.render_stateful_widget(
        List::new(visible)
            .style(MATRIX_GREEN.pane())
            .highlight_style(MATRIX_GREEN.selection())
            .highlight_symbol("> "),
        Rect::new(text_area.x, list_y, text_area.width, list_height),
        &mut list_state,
    );
}

fn draw_model_picker(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(picker) = &state.modals.model_picker else {
        return;
    };
    let Some(text_area) = draw_modal_panel(frame, area, "Model Picker", PICKER_MODAL) else {
        return;
    };
    if text_area.height == 0 {
        return;
    }
    let header = format!("current: {}", picker.current_model_id);
    frame.render_widget(
        Paragraph::new(header).style(MATRIX_GREEN.pane()),
        Rect::new(text_area.x, text_area.y, text_area.width, 1),
    );
    let mut list_y = text_area.y.saturating_add(1);
    if let Some(notice) = &picker.notice
        && list_y < text_area.y.saturating_add(text_area.height)
    {
        frame.render_widget(
            Paragraph::new(notice.clone()).style(MATRIX_GREEN.muted(false)),
            Rect::new(text_area.x, list_y, text_area.width, 1),
        );
        list_y = list_y.saturating_add(1);
    }
    let list_height = text_area
        .y
        .saturating_add(text_area.height)
        .saturating_sub(list_y);
    if list_height == 0 {
        return;
    }
    let visible = picker
        .entries
        .iter()
        .skip(picker.scroll)
        .take(list_height as usize)
        .map(|entry| {
            let current = if entry.id == picker.current_model_id {
                "● "
            } else {
                "  "
            };
            let mut parts = vec![Span::raw(format!("{current}{}", entry.id))];
            if let Some(context) = entry.context_window {
                parts.push(Span::raw(format!("  ctx:{context}")));
            }
            if let Some(name) = &entry.display_name {
                parts.push(Span::raw(format!("  {name}")));
            }
            ListItem::new(Line::from(parts))
        })
        .collect::<Vec<_>>();
    let mut list_state =
        ListState::default().with_selected(Some(picker.selected.saturating_sub(picker.scroll)));
    frame.render_stateful_widget(
        List::new(visible)
            .style(MATRIX_GREEN.pane())
            .highlight_style(MATRIX_GREEN.selection())
            .highlight_symbol("> "),
        Rect::new(text_area.x, list_y, text_area.width, list_height),
        &mut list_state,
    );
}

fn draw_login_picker(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(picker) = &state.modals.login_picker else {
        return;
    };
    let title = if picker.mode == crate::tui::state::AuthPickerMode::Logout {
        "Logout Providers"
    } else {
        "Login Providers"
    };
    let Some(text_area) = draw_modal_panel(frame, area, title, PICKER_MODAL) else {
        return;
    };
    if text_area.height == 0 {
        return;
    }
    let help = if picker.mode == crate::tui::state::AuthPickerMode::Logout {
        "[Enter] remove local auth  [Esc] cancel"
    } else {
        "[Enter] connect  [Esc] cancel"
    };
    frame.render_widget(
        Paragraph::new(hotkey_line(help, MATRIX_GREEN.muted(false)))
            .style(MATRIX_GREEN.muted(false)),
        Rect::new(text_area.x, text_area.y, text_area.width, 1),
    );
    let mut list_y = text_area.y.saturating_add(1);
    if let Some(notice) = &picker.notice
        && list_y < text_area.y.saturating_add(text_area.height)
    {
        frame.render_widget(
            Paragraph::new(notice.clone()).style(MATRIX_GREEN.muted(false)),
            Rect::new(text_area.x, list_y, text_area.width, 1),
        );
        list_y = list_y.saturating_add(1);
    }
    let list_height = text_area
        .y
        .saturating_add(text_area.height)
        .saturating_sub(list_y);
    if list_height == 0 {
        return;
    }
    let visible = picker
        .entries
        .iter()
        .skip(picker.scroll)
        .take(list_height as usize)
        .map(|entry| {
            ListItem::new(Line::from(vec![Span::raw(format!(
                "{} ({}) [{}]{PADDED_INLINE_SEPARATOR}{}",
                entry.label, entry.id, entry.status, entry.description
            ))]))
        })
        .collect::<Vec<_>>();
    let mut list_state =
        ListState::default().with_selected(Some(picker.selected.saturating_sub(picker.scroll)));
    frame.render_stateful_widget(
        List::new(visible)
            .style(MATRIX_GREEN.pane())
            .highlight_style(MATRIX_GREEN.selection())
            .highlight_symbol("> "),
        Rect::new(text_area.x, list_y, text_area.width, list_height),
        &mut list_state,
    );
}

fn draw_logout_confirmation(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(confirmation) = &state.modals.logout_confirmation else {
        return;
    };
    let Some(text_area) = draw_modal_panel(frame, area, "Confirm Logout", CONFIRMATION_MODAL)
    else {
        return;
    };
    let lines = vec![
        Line::from(Span::raw(format!(
            "Remove local auth for {} ({})?",
            confirmation.label, confirmation.provider_id
        ))),
        Line::from(Span::raw("")),
        hotkey_line(
            "[Enter] remove local auth   [Esc] cancel",
            MATRIX_GREEN.pane(),
        ),
    ];
    frame.render_widget(
        Paragraph::new(lines)
            .style(MATRIX_GREEN.pane())
            .wrap(Wrap { trim: false }),
        text_area,
    );
}

fn draw_custom_provider_replacement_confirmation(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &MissionControlState,
) {
    let Some(confirmation) = &state.modals.custom_provider_replacement_confirmation else {
        return;
    };
    let Some(text_area) = draw_modal_panel(
        frame,
        area,
        "Replace Custom Provider",
        CUSTOM_PROVIDER_REPLACEMENT_MODAL,
    ) else {
        return;
    };
    let lines = vec![
        Line::from(Span::raw(format!(
            "Replace {} ({}) with new metadata?",
            confirmation.existing_label, confirmation.provider_id
        ))),
        Line::from(Span::raw("")),
        Line::from(Span::raw(format!("New label: {}", confirmation.label))),
        Line::from(Span::raw(format!(
            "New base URL: {}",
            confirmation.base_url
        ))),
        Line::from(Span::raw(format!(
            "API key: {}",
            confirmation
                .api_key_env_var
                .as_deref()
                .unwrap_or("not required")
        ))),
        Line::from(Span::raw("")),
        hotkey_line("[Enter] replace   [Esc] cancel", MATRIX_GREEN.pane()),
    ];
    frame.render_widget(
        Paragraph::new(lines)
            .style(MATRIX_GREEN.pane())
            .wrap(Wrap { trim: false }),
        text_area,
    );
}

fn draw_custom_provider_setup(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(setup) = &state.modals.custom_provider_setup else {
        return;
    };
    let Some(text_area) = draw_modal_panel(
        frame,
        area,
        "Set up custom provider",
        CUSTOM_PROVIDER_SETUP_MODAL,
    ) else {
        return;
    };
    if text_area.height == 0 {
        return;
    }
    let (step_count, step_label, prompt, help, input) = match setup.step {
        CustomProviderSetupStep::Label => (
            "1/3",
            "Provider label",
            "Label",
            "Type a readable name. Provider ID is derived automatically.",
            setup.label.as_str(),
        ),
        CustomProviderSetupStep::BaseUrl => (
            "2/3",
            "Base URL",
            "Base URL",
            "Use an API root URL (e.g. /v1, /v4). https:// is required except localhost http://.",
            setup.base_url.as_str(),
        ),
        CustomProviderSetupStep::ApiKeyEnvVar => (
            "3/3",
            "API key environment variable",
            "Env var",
            "Optional. Leave blank if this provider does not require an API key.",
            setup.api_key_env_var.as_str(),
        ),
    };
    let preview = setup
        .provider_id
        .as_deref()
        .map(|id| format!("Provider ID: {id}"))
        .unwrap_or_else(|| "Provider ID: derived after valid label".to_string());
    let api_mode = if setup.step == CustomProviderSetupStep::ApiKeyEnvVar
        && setup.api_key_env_var.trim().is_empty()
    {
        "Auth mode: API key not required; no Authorization header will be sent."
    } else {
        "Auth mode: env-var backed when a variable name is provided."
    };
    let mut lines = vec![
        Line::from(Span::raw(format!("Step {step_count} {step_label}"))),
        Line::from(Span::raw("")),
        Line::from(Span::raw(format!("{prompt}: {input}"))),
        Line::from(Span::raw(help)),
        Line::from(Span::raw(preview)),
    ];
    if matches!(setup.step, CustomProviderSetupStep::ApiKeyEnvVar) {
        lines.push(Line::from(Span::raw(api_mode)));
    }
    if let Some(error) = &setup.error {
        lines.push(Line::from(Span::raw("")));
        lines.push(Line::from(Span::raw(format!("Error: {error}"))));
    }
    lines.extend([
        Line::from(Span::raw("")),
        hotkey_line("[Enter] continue/save   [Esc] cancel", MATRIX_GREEN.pane()),
        Line::from(Span::raw(
            "Saved config stores metadata only; never enter an API-key value.",
        )),
    ]);
    frame.render_widget(
        Paragraph::new(lines)
            .style(MATRIX_GREEN.pane())
            .wrap(Wrap { trim: false }),
        text_area,
    );
}

fn draw_active_login(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(login) = &state.modals.active_login else {
        return;
    };
    let Some(text_area) = draw_modal_panel(frame, area, "OpenAI Codex Login", ACTIVE_LOGIN_MODAL)
    else {
        return;
    };
    if text_area.height == 0 {
        return;
    }
    let fallback_mask = if login.fallback_input.is_empty() {
        "<paste redirect URL or authorization code, then [Enter]>".to_string()
    } else {
        "<redacted input staged; press [Enter] to submit>".to_string()
    };
    let mut lines = vec![hotkey_line(
        "[Ctrl-Y] copy URL  [Ctrl-O] open browser  [Esc] cancel",
        MATRIX_GREEN.pane(),
    )];
    if login.url.is_empty() {
        lines.extend(
            login
                .instructions
                .lines()
                .map(|line| Line::from(Span::raw(line.to_string()))),
        );
    } else {
        lines.extend([
            hotkey_line(
                "Open this URL in your browser, or use [Ctrl-O].",
                MATRIX_GREEN.pane(),
            ),
            Line::from(Span::raw(
                "If needed, paste the redirect URL or authorization code below.",
            )),
        ]);
        lines.push(Line::from(Span::raw("")));
        lines.extend(wrapped_prefixed_lines(
            "URL: ",
            &login.url,
            text_area.width.max(1),
        ));
    }
    lines.extend([
        Line::from(Span::raw("")),
        Line::from(Span::raw(
            "Manual fallback input is transient and redacted.",
        )),
        hotkey_line(fallback_mask, MATRIX_GREEN.pane()),
        hotkey_line(
            "[Enter] submit fallback  [Esc] cancel without writing credentials",
            MATRIX_GREEN.pane(),
        ),
    ]);
    frame.render_widget(
        Paragraph::new(lines)
            .style(MATRIX_GREEN.pane())
            .wrap(Wrap { trim: false }),
        text_area,
    );
}

fn wrapped_prefixed_lines(prefix: &str, text: &str, width: u16) -> Vec<Line<'static>> {
    let width = width.max(1) as usize;
    let prefix_len = prefix.chars().count();
    let first_chunk_len = width.saturating_sub(prefix_len).max(1);
    let mut chunks = text.chars();
    let mut lines = Vec::new();
    let first = chunks.by_ref().take(first_chunk_len).collect::<String>();
    lines.push(Line::from(Span::raw(format!("{prefix}{first}"))));
    loop {
        let chunk = chunks.by_ref().take(width).collect::<String>();
        if chunk.is_empty() {
            break;
        }
        lines.push(Line::from(Span::raw(chunk)));
    }
    lines
}

fn draw_toast(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(toast) = &state.toast else {
        return;
    };
    if area.width < 8 || area.height < 3 {
        return;
    }
    let width = (toast.message.chars().count() as u16)
        .saturating_add(4)
        .min(area.width);
    let height = 3.min(area.height);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height + 1);
    let toast_area = Rect::new(x, y, width, height);
    let style = match toast.severity {
        super::toast::ToastSeverity::Success => MATRIX_GREEN.selection(),
        super::toast::ToastSeverity::Error => MATRIX_GREEN.transcript_error_body(),
    };
    frame.render_widget(Clear, toast_area);
    let block = bordered_block().border_style(style).style(style);
    let inner = block.inner(toast_area);
    frame.render_widget(block, toast_area);
    frame.render_widget(
        Paragraph::new(toast.message.clone())
            .style(style)
            .alignment(Alignment::Center),
        inner,
    );
}

pub(super) fn hotkey_style() -> Style {
    Style::new()
        .fg(MATRIX_GREEN.green_dim)
        .bg(MATRIX_GREEN.background)
        .remove_modifier(Modifier::BOLD)
}

pub(super) fn hotkey_span(text: impl Into<String>) -> Span<'static> {
    Span::styled(text.into(), hotkey_style())
}

pub(super) fn hotkey_line(text: impl Into<String>, base_style: Style) -> Line<'static> {
    let text = text.into();
    let mut spans = Vec::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find('[') {
        let (before, after_start) = rest.split_at(start);
        if !before.is_empty() {
            spans.push(Span::styled(before.to_string(), base_style));
        }
        if let Some(end) = after_start.find(']') {
            let (hotkey, after_end) = after_start.split_at(end + 1);
            spans.push(hotkey_span(hotkey.to_string()));
            rest = after_end;
        } else {
            spans.push(Span::styled(after_start.to_string(), base_style));
            rest = "";
        }
    }
    if !rest.is_empty() {
        spans.push(Span::styled(rest.to_string(), base_style));
    }
    Line::from(spans)
}

const PANE_TEXT_HORIZONTAL_PADDING: u16 = 1;

pub(super) fn bordered_block() -> Block<'static> {
    Block::default().borders(Borders::ALL)
}

pub(super) fn padded_title_text(text: impl Into<String>, style: Style) -> Line<'static> {
    let text = text.into();
    let padded = if text.is_empty() {
        text
    } else {
        format!(" {text} ")
    };
    Line::styled(padded, style)
}

pub(super) fn themed_block(title: impl Into<String>, active: bool) -> Block<'static> {
    bordered_block()
        .border_style(MATRIX_GREEN.border(active))
        .title(padded_title_text(title, MATRIX_GREEN.title(active)))
        .style(MATRIX_GREEN.app())
}

pub(super) fn overlay_block(title: &'static str) -> Block<'static> {
    bordered_block()
        .border_style(MATRIX_GREEN.border_alt().fg(MATRIX_GREEN.green))
        .title(padded_title_text(title, MATRIX_GREEN.title_alt()))
        .style(MATRIX_GREEN.overlay_panel())
}

pub(super) fn pane_text_area(block_inner: Rect) -> Rect {
    inset_when_space_allows(block_inner, PANE_TEXT_HORIZONTAL_PADDING, 0)
}

pub(super) fn overlay_text_area(background: Rect) -> Rect {
    inset_when_space_allows(
        background,
        PANE_TEXT_HORIZONTAL_PADDING,
        PANE_TEXT_HORIZONTAL_PADDING,
    )
}

fn inset_when_space_allows(area: Rect, horizontal: u16, vertical: u16) -> Rect {
    let horizontal = if area.width > horizontal.saturating_mul(2) {
        horizontal
    } else {
        0
    };
    let vertical = if area.height > vertical.saturating_mul(2) {
        vertical
    } else {
        0
    };
    area.inner(Margin {
        horizontal,
        vertical,
    })
}

pub(super) fn render_overlay_fill(frame: &mut Frame<'_>, block_inner: Rect) -> Rect {
    frame.render_widget(
        Block::default().style(MATRIX_GREEN.panel_alt()),
        block_inner,
    );
    overlay_text_area(block_inner)
}

pub(super) fn render_overlay_fill_horizontal(frame: &mut Frame<'_>, block_inner: Rect) -> Rect {
    frame.render_widget(
        Block::default().style(MATRIX_GREEN.panel_alt()),
        block_inner,
    );
    pane_text_area(block_inner)
}

pub(crate) fn transcript_text_area_for_pane(area: Rect) -> Rect {
    let y = area.y.saturating_add(u16::from(area.height > 0));
    let height = area.height.saturating_sub(u16::from(area.height > 0));
    pane_text_area(Rect::new(area.x, y, area.width, height))
}

pub(crate) fn content_text_area_for_pane(pane: TuiPane, area: Rect) -> Rect {
    if matches!(pane, TuiPane::Status | TuiPane::RightTabs) {
        return area;
    }
    if matches!(pane, TuiPane::Transcript) {
        return transcript_text_area_for_pane(area);
    }
    let block_inner = inset_when_space_allows(area, 1, 1);
    match pane {
        TuiPane::ActivityTree | TuiPane::Detail | TuiPane::Prompt => pane_text_area(block_inner),
        TuiPane::Help => overlay_text_area(block_inner),
        TuiPane::Transcript | TuiPane::Status | TuiPane::RightTabs => area,
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod primary_agent_render_tests;
