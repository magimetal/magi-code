pub(in crate::tui) mod activity;
mod git;
mod header;
mod prompt;
pub(in crate::tui) mod transcript;

pub(crate) use super::layout::{TuiPane, layout_for};
use super::{
    PADDED_INLINE_SEPARATOR,
    effects::TuiEffectFrame,
    state::{CustomProviderSetupStep, MissionControlState, RightColumnTab},
    theme::MATRIX_GREEN,
};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Margin, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap},
};

#[cfg(test)]
pub(crate) fn draw(frame: &mut Frame<'_>, state: &MissionControlState) {
    draw_with_effects(frame, state, TuiEffectFrame::default());
}

pub(crate) fn draw_with_effects(
    frame: &mut Frame<'_>,
    state: &MissionControlState,
    effects: TuiEffectFrame,
) {
    let layout = layout_for(frame.area(), state);
    frame.render_widget(Block::default().style(MATRIX_GREEN.app()), frame.area());

    transcript::draw_transcript(frame, layout.transcript, state, effects);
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

    prompt::draw_prompt(frame, layout.prompt, state, effects.running_status);
    prompt::draw_autocomplete(frame, frame.area(), layout.prompt, state);
    header::draw_status(frame, layout.status, state);

    if let Some(help) = layout.help {
        header::draw_help(frame, help, state);
    }
    draw_system_prompt_modal(frame, frame.area(), state);
    draw_sessions_modal(frame, frame.area(), state);
    draw_skills_modal(frame, frame.area(), state);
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
    picker_modal_list_area(area, "Skills", 1)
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
            .border_type(BorderType::Rounded)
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
                .border_type(BorderType::Rounded)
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
            "Use an API root ending in /v1. https:// is required except localhost http://.",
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
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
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
mod tests {
    use super::*;
    use crate::output::{
        ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivityStatus, OutputEvent,
        ToolDisplaySummary, ToolStatus,
    };
    use ratatui::{backend::TestBackend, buffer::Buffer, style::Modifier};

    const TEST_PICKER_VISIBLE_ROWS: usize = crate::tui::input::DEFAULT_PICKER_VISIBLE_ROWS as usize;

    #[test]
    fn modal_helpers_preserve_existing_centered_geometry() {
        let area = Rect::new(0, 0, 100, 30);

        assert_eq!(
            modal_rect(area, SYSTEM_PROMPT_MODAL),
            Some(Rect::new(5, 3, 90, 24))
        );
        assert_eq!(system_prompt_text_area(area), Some(Rect::new(7, 6, 86, 19)));
        assert_eq!(
            sessions_modal_list_area(area),
            Some(Rect::new(8, 7, 28, 17))
        );
        assert_eq!(
            sessions_modal_preview_area(area),
            Some(Rect::new(39, 7, 53, 17))
        );
        assert_eq!(
            model_picker_list_area(area, true),
            Some(Rect::new(12, 10, 76, 12))
        );
        assert_eq!(modal_rect(Rect::new(0, 0, 10, 4), PICKER_MODAL), None);
    }

    #[test]
    fn render_has_header_transcript_tree_detail_prompt_and_help() {
        let mut state = MissionControlState {
            status: "ready".to_string(),
            ..Default::default()
        };
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "hello".to_string(),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("a1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("bash echo"),
        });
        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains(&format!("🤘 MAGI-CODE v{}🤘", env!("CARGO_PKG_VERSION"))));
        assert!(!rendered.contains("bash preview"));
        assert!(!rendered.contains("Header"));
        assert!(!rendered.contains("Mission Control"));
        assert!(rendered.contains("Session:"));
        assert!(rendered.contains("Activity Tree"));
        assert!(rendered.contains("Selected Activity Detail"));
        assert!(rendered.contains("Prompt"));

        state.show_help = true;
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered_with_help = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered_with_help.contains("Help"));
    }

    #[test]
    fn right_column_tabs_render_counts_and_default_activity() {
        let mut state = MissionControlState::default();
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("a1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("bash echo"),
        });
        state.replace_git_status(
            crate::tui::state::GitPaneStatus::Ready,
            vec![crate::tui::state::GitChangedFile {
                status: "M".to_string(),
                path: "src/lib.rs".to_string(),
                staged: false,
                unstaged: true,
                untracked: false,
            }],
        );

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        let rendered = buffer
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        let activity = find_text(&buffer, "[Tab] Activity 1").expect("activity tab");
        let git = find_text(&buffer, "[Tab] Git 1").expect("git tab");
        let layout = layout_for(Rect::new(0, 0, 100, 30), &state);
        let expected_start = layout.right_tabs.x
            + layout
                .right_tabs
                .width
                .saturating_sub(("[Tab] Activity 1".len() + 1 + "[Tab] Git 1".len()) as u16);

        assert_eq!(activity, (expected_start, layout.right_tabs.y));
        assert_eq!(
            git,
            (
                expected_start + "[Tab] Activity 1 ".len() as u16,
                layout.right_tabs.y
            )
        );
        assert_eq!(buffer[(activity.0, activity.1)].bg, MATRIX_GREEN.selection);
        assert_eq!(buffer[(git.0, git.1)].bg, MATRIX_GREEN.panel_alt);
        assert!(!rendered.contains("[Activity 1]"), "{rendered}");
        assert!(!rendered.contains("[Git 1]"), "{rendered}");
        assert!(rendered.contains("Activity Tree"), "{rendered}");
        assert!(rendered.contains("Selected Activity Detail"), "{rendered}");
        assert!(!rendered.contains("Git Changes"), "{rendered}");
    }

    #[test]
    fn right_column_tabs_handle_small_terminals() {
        for (width, height) in [(8, 4), (12, 5), (20, 8)] {
            let state = MissionControlState::default();
            let backend = TestBackend::new(width, height);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &state)).unwrap();
        }
    }

    #[test]
    fn render_skill_autocomplete_popup_title_and_rows() {
        let mut state = MissionControlState {
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            input: "$ru".to_string(),
            prompt_cursor: 3,
            ..Default::default()
        };
        state.autocomplete = Some(crate::tui::state::AutocompleteState {
            candidates: vec![crate::tui::state::AutocompleteCandidate::skill_tag(
                "rust-dev",
            )],
            selected: 0,
            token_start: 0,
            token_end: 3,
            token: "$ru".to_string(),
        });
        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();

        terminal.draw(|frame| draw(frame, &state)).unwrap();

        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("Skill tags"), "{rendered}");
        assert!(rendered.contains("$rust-dev"), "{rendered}");
        assert!(rendered.contains("skill"), "{rendered}");
    }

    #[test]
    fn sessions_modal_renders_title_help_current_marker_and_selection() {
        let mut state = MissionControlState::default();
        state.open_session_picker(
            vec![
                crate::tui::state::SessionPickerRow {
                    id: "abcd1234efgh".into(),
                    label: "abcd...efgh".into(),
                    is_current: true,
                    preview: None,
                },
                crate::tui::state::SessionPickerRow {
                    id: "wxyz9876lmno".into(),
                    label: "wxyz...lmno".into(),
                    is_current: false,
                    preview: None,
                },
            ],
            TEST_PICKER_VISIBLE_ROWS,
        );
        state.modals.session_picker.as_mut().unwrap().selected = 1;
        let backend = TestBackend::new(120, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();

        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("Sessions"), "{rendered}");
        assert!(rendered.contains("Mouse wheel scroll"), "{rendered}");
        assert!(rendered.contains("● current abcd...efgh"), "{rendered}");
        assert!(rendered.contains(">           wxyz...lmno"), "{rendered}");
    }

    #[test]
    fn sessions_modal_uses_two_columns_when_space_permits() {
        let areas = sessions_modal_areas(ratatui::layout::Rect::new(0, 0, 100, 30)).unwrap();
        let preview = areas.preview.unwrap();

        assert!(areas.list.width < preview.width);
        assert!(areas.list.height > 0);
        assert!(preview.height > 0);
    }

    #[test]
    fn sessions_modal_empty_state_and_small_terminal_do_not_panic() {
        let mut state = MissionControlState::default();
        state.open_session_picker(Vec::new(), TEST_PICKER_VISIBLE_ROWS);
        let backend = TestBackend::new(120, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("No saved sessions found"), "{rendered}");
        for (width, height) in [(10, 4), (12, 5)] {
            let backend = TestBackend::new(width, height);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &state)).unwrap();
        }
    }

    #[test]
    fn sessions_modal_does_not_render_secret_payload_fixture_strings() {
        let mut state = MissionControlState::default();
        state.open_session_picker(
            vec![crate::tui::state::SessionPickerRow {
                id: "safe-session".into(),
                label: "safe-session".into(),
                is_current: false,
                preview: None,
            }],
            TEST_PICKER_VISIBLE_ROWS,
        );
        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(!rendered.contains("sk-testSecret123456"), "{rendered}");
    }

    #[test]
    fn skills_modal_renders_title_toggles_help_selection_and_empty_state() {
        let mut state = MissionControlState::default();
        state.open_skills_modal(
            vec![
                crate::tui::state::SkillToggleRow {
                    name: "enabled-skill".to_string(),
                    enabled: true,
                },
                crate::tui::state::SkillToggleRow {
                    name: "disabled-skill".to_string(),
                    enabled: false,
                },
            ],
            TEST_PICKER_VISIBLE_ROWS,
        );
        state.modals.skills_modal.as_mut().unwrap().selected = 1;
        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();

        terminal.draw(|frame| draw(frame, &state)).unwrap();

        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("Skills"), "{rendered}");
        assert!(rendered.contains("[x] enabled-skill"), "{rendered}");
        assert!(rendered.contains("[ ] disabled-skill"), "{rendered}");
        assert!(rendered.contains("[Up]/[Down] move"), "{rendered}");
        assert!(rendered.contains("> [ ] disabled-skill"), "{rendered}");

        state.open_skills_modal(Vec::new(), TEST_PICKER_VISIBLE_ROWS);
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("No skills discovered"), "{rendered}");
    }

    #[test]
    fn skills_modal_small_viewports_do_not_panic_or_overflow() {
        for (width, height) in [(10, 4), (12, 5)] {
            let mut state = MissionControlState::default();
            state.open_skills_modal(
                vec![crate::tui::state::SkillToggleRow {
                    name: "tiny-skill".to_string(),
                    enabled: true,
                }],
                TEST_PICKER_VISIBLE_ROWS,
            );
            let backend = TestBackend::new(width, height);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();

            terminal.draw(|frame| draw(frame, &state)).unwrap();
        }
    }

    #[test]
    fn active_login_modal_wraps_long_oauth_url_and_shows_keyboard_actions() {
        let mut state = MissionControlState::default();
        state.start_active_login("openai-codex".to_string());
        let url = "https://auth.openai.com/oauth/authorize?code_challenge=abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz&originator=pi";
        state.set_login_instructions(
            url.to_string(),
            format!(
                "OpenAI Codex login: open this URL in your browser:\n{url}\nWaiting for browser callback. If callback cannot reach this terminal, paste the final redirect URL or authorization code into the active login prompt."
            ),
        );
        let backend = TestBackend::new(80, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();

        terminal.draw(|frame| draw(frame, &state)).unwrap();

        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("[Ctrl-Y] copy URL"));
        assert!(rendered.contains("[Ctrl-O] open browser"));
        assert!(rendered.contains("Manual fallback input is transient and redacted."));
        assert!(rendered.contains("[Enter] submit fallback"));
        let fallback_submit = find_text(terminal.backend().buffer(), "[Enter]>")
            .expect("fallback placeholder [Enter] rendered");
        assert_eq!(
            terminal.backend().buffer()[fallback_submit].fg,
            MATRIX_GREEN.green_dim
        );
        assert!(rendered.contains("originator=pi"));
        assert_eq!(rendered.matches("https://auth.openai.com").count(), 1);
    }

    #[test]
    fn custom_provider_setup_modal_shows_steps_preview_and_optional_no_auth_copy() {
        let mut state = MissionControlState::default();
        state.start_custom_provider_setup();
        {
            let setup = state.modals.custom_provider_setup.as_mut().unwrap();
            setup.label = "Local Llama".to_string();
            setup.provider_id = Some("local-llama".to_string());
            setup.step = CustomProviderSetupStep::ApiKeyEnvVar;
            setup.error = Some("API key environment variable name must match".to_string());
        }
        let backend = TestBackend::new(90, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();

        terminal.draw(|frame| draw(frame, &state)).unwrap();

        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("Set up custom provider"));
        assert!(rendered.contains("Step 3/3 API key environment variable"));
        assert!(rendered.contains("Provider ID: local-llama"));
        assert!(rendered.contains("Optional. Leave blank"));
        assert!(rendered.contains("API key not required"));
        assert!(rendered.contains("Error: API key environment variable name must match"));
        assert!(!rendered.contains("| API_KEY"));
    }

    #[test]
    fn render_body_starts_with_transcript_title_strip() {
        let state = MissionControlState {
            footer_session: "session-a".to_string(),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        let backend = TestBackend::new(100, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let session = find_text(buffer, "Session: session-a").unwrap();
        let layout = layout_for(Rect::new(0, 0, 100, 20), &state);

        assert_eq!(layout.transcript.y, 0);
        assert_eq!(session.1, layout.transcript.y);
        assert!(find_text(buffer, "Transcript [Alt-1]").is_none());
        assert!(find_text(buffer, "MAGI-CODE").is_some());
        assert_ne!(
            buffer[(layout.transcript.x, layout.transcript.y)].symbol(),
            "╭"
        );
        assert_ne!(
            buffer[(layout.transcript.x, layout.transcript.y)].symbol(),
            "╰"
        );
    }

    #[test]
    fn render_transcript_shows_streaming_assistant_label_until_complete() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "working".to_string(),
        });
        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        assert!(find_text(buffer, "🤖").is_some());
        assert!(find_text(buffer, "Assistant …").is_some());

        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "working".to_string(),
        });
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let completed = terminal.backend().buffer();

        assert!(find_text(completed, "🤖").is_some());
        assert!(find_text(completed, "Assistant").is_some());
        assert!(find_text(completed, "Assistant …").is_none());
    }

    #[test]
    fn render_transcript_shows_context_usage_on_right_border() {
        let mut state = MissionControlState::default();
        for line in 0..40 {
            state.apply_output_event(&OutputEvent::UserPrompt {
                text: format!("line-{line}"),
            });
        }
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 16274,
            max_tokens: 272000,
            reasoning_tokens: Some(0),
            source: crate::output::ContextUsageSource::ProviderExact,
            request_sequence: 0,
        });
        let backend = TestBackend::new(160, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 160, 20), &state);
        let rendered_transcript = rendered_text_in_area(buffer, layout.transcript);
        let transcript = find_text(buffer, "Session:").unwrap();
        let usage = find_text(buffer, "Context   5%/272k • latest").unwrap_or_else(|| {
            panic!("usage label missing from transcript: {rendered_transcript}")
        });

        let latest = find_text(buffer, "latest").unwrap();

        assert_eq!(transcript.1, layout.transcript.y);
        assert_eq!(usage.1, layout.transcript.y);
        assert_eq!(latest.1, layout.transcript.y);
        assert!(latest.0 > layout.transcript.x + layout.transcript.width / 2);
        assert!(!rendered_transcript.contains("Thinking"));
    }

    #[test]
    fn render_transcript_shows_scroll_position_on_top_right_title_strip() {
        let mut state = MissionControlState::default();
        for line in 0..12 {
            state.apply_output_event(&OutputEvent::UserPrompt {
                text: format!("line-{line}"),
            });
        }
        let backend = TestBackend::new(100, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 100, 20), &state);
        let title = find_text(buffer, "Session:").unwrap();
        let latest = find_text(buffer, "latest").unwrap();

        assert_eq!(title.1, layout.transcript.y);
        assert!(title.0 < layout.transcript.x + layout.transcript.width / 2);
        assert_eq!(latest.1, layout.transcript.y);
        assert!(latest.0 > layout.transcript.x + layout.transcript.width / 2);

        state.transcript_scroll = 3;
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let scrolled = find_text(buffer, "3 lines above latest").unwrap();

        assert_eq!(scrolled.1, layout.transcript.y);
        assert!(scrolled.0 > layout.transcript.x + layout.transcript.width / 2);
    }

    #[test]
    fn render_prompt_shows_provider_model_and_thinking_on_bottom_right_border() {
        let mut state = MissionControlState {
            provider: "openai-codex".to_string(),
            model: "gpt-5.5".to_string(),
            provider_ready: true,
            supports_reasoning_effort: true,
            ..Default::default()
        };
        state.refresh_thinking_levels(crate::thinking::ThinkingLevel::High);
        let backend = TestBackend::new(100, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let metadata =
            find_text(buffer, "openai-codex • gpt-5.5 • Thinking: High [Alt-T]").unwrap();
        let layout = layout_for(Rect::new(0, 0, 100, 20), &state);

        assert_eq!(metadata.1, layout.prompt.y + layout.prompt.height - 1);
        assert!(metadata.0 > layout.prompt.x + layout.prompt.width / 2);
    }

    #[test]
    fn render_prompt_prompts_login_when_provider_is_not_ready() {
        let state = MissionControlState {
            provider: "openai-codex".to_string(),
            model: "gpt-5.5".to_string(),
            ..Default::default()
        };
        let backend = TestBackend::new(100, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let metadata = find_text(buffer, "Use /login to add a provider").unwrap();
        let layout = layout_for(Rect::new(0, 0, 100, 20), &state);

        assert_eq!(metadata.1, layout.prompt.y + layout.prompt.height - 1);
        assert!(metadata.0 > layout.prompt.x + layout.prompt.width / 2);
        assert!(find_text(buffer, "openai-codex • gpt-5.5").is_none());
    }

    #[test]
    fn render_running_status_and_cancel_hint_on_prompt_bottom_left_only() {
        let mut state = MissionControlState {
            status: "running prompt…".to_string(),
            provider_ready: true,
            ..Default::default()
        };
        state.start_running_prompt("inspect".to_string());
        let backend = TestBackend::new(100, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();

        terminal
            .draw(|frame| {
                draw_with_effects(
                    frame,
                    &state,
                    TuiEffectFrame {
                        running_status: Some("run ◐"),
                    },
                )
            })
            .unwrap();

        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 100, 20), &state);
        let run = find_text_in_area(buffer, layout.prompt, "run ◐").expect("running status");
        let status = find_text_in_area(buffer, layout.prompt, "running prompt…").expect("status");
        let cancel = find_text_in_area(buffer, layout.prompt, "[Alt-C]").expect("cancel hint");

        assert_eq!(run.1, layout.prompt.y + layout.prompt.height - 1);
        assert_eq!(status.1, layout.prompt.y + layout.prompt.height - 1);
        assert_eq!(cancel.1, layout.prompt.y + layout.prompt.height - 1);
        assert!(run.0 < layout.prompt.x + layout.prompt.width / 2);
        let transcript = rendered_text_in_area(buffer, layout.transcript);
        assert!(!transcript.contains("run ◐"), "{transcript}");
        assert!(!transcript.contains("running prompt…"), "{transcript}");
        assert!(!transcript.contains("[Alt-C]"), "{transcript}");
    }

    #[test]
    fn render_logout_confirmation_shows_provider_and_keyboard_controls() {
        let mut state = MissionControlState {
            provider: "openai-codex".to_string(),
            model: "gpt-5.5".to_string(),
            provider_ready: true,
            ..Default::default()
        };
        state.open_logout_confirmation("openai-codex".to_string(), "OpenAI Codex".to_string());
        let backend = TestBackend::new(100, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();

        terminal.draw(|frame| draw(frame, &state)).unwrap();

        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("Confirm Logout"));
        assert!(rendered.contains("Remove local auth for OpenAI Codex (openai-codex)?"));
        assert!(rendered.contains("[Enter] remove local auth"));
        assert!(rendered.contains("[Esc] cancel"));
        assert!(rendered.contains("openai-codex • gpt-5.5 • Thinking:"));
        assert!(rendered.contains("[Alt-T]"));
    }

    #[test]
    fn render_places_activity_tree_above_detail_with_wider_transcript() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "hello".to_string(),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("a1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("bash echo"),
        });

        let area = Rect::new(0, 0, 100, 30);
        let layout = layout_for(area, &state);
        assert_eq!(
            state.layout_mode,
            crate::tui::state::TuiLayoutMode::TranscriptFocused
        );
        assert!(layout.transcript.width > layout.activity_tree.width);
        assert_eq!(layout.activity_tree.width, layout.detail.width);
        assert_eq!(layout.activity_tree.x, layout.detail.x);
        assert!(layout.activity_tree.y < layout.detail.y);

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        let transcript = find_text(buffer, "Session:").unwrap();
        let tree = find_text(buffer, "Activity Tree").unwrap();
        let detail = find_text(buffer, "Selected Activity Detail").unwrap();

        assert!(tree.0 <= detail.0 + 1);
        assert!(tree.1 < detail.1);
        assert!(transcript.0 < tree.0);
        assert!(tree.0 >= 60);
    }

    #[test]
    fn activity_focused_layout_makes_activity_column_wider() {
        let mut state = MissionControlState::default();
        state.focus_activity_layout();

        let layout = layout_for(Rect::new(0, 0, 100, 30), &state);

        assert_eq!(
            state.layout_mode,
            crate::tui::state::TuiLayoutMode::ActivityFocused
        );
        assert!(layout.activity_tree.width > layout.transcript.width);
        assert_eq!(layout.activity_tree.width, layout.detail.width);
        assert_eq!(layout.activity_tree.x, layout.detail.x);
        assert!(layout.activity_tree.y < layout.detail.y);
    }

    #[test]
    fn render_transcript_tails_overflow_by_default() {
        let mut state = MissionControlState::default();
        for line in 0..8 {
            state.apply_output_event(&OutputEvent::UserPrompt {
                text: format!("line-{line}"),
            });
        }

        let backend = TestBackend::new(80, 12);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("line-7"));
        assert!(!rendered.contains("line-0"));
    }

    #[test]
    fn render_transcript_tails_single_long_wrapped_message() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: format!("HEAD {} TAIL-WRAPPED", "x".repeat(180)),
        });

        let backend = TestBackend::new(50, 12);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("TAIL-WRAPPED"));
        assert!(!rendered.contains("HEAD"));
    }

    #[test]
    fn render_transcript_tails_word_wrapped_overflow() {
        let state = MissionControlState {
            transcript: vec![
                "assistant: alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega SENTINEL"
                    .to_string(),
            ],
            ..Default::default()
        };

        let backend = TestBackend::new(33, 12);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("SENTINEL"), "{rendered}");
        assert!(!rendered.contains("alpha"), "{rendered}");
    }

    #[test]
    fn render_transcript_markdown_code_and_boundaries() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "show code".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "# Plan\n\n- use `render`\n\n```rust\nfn main() {}\n```".to_string(),
        });
        state.apply_output_event(&OutputEvent::ToolResult {
            call: Box::new(crate::providers::ToolCall {
                id: "tool-1".to_string(),
                name: "bash".to_string(),
                arguments: serde_json::json!({}),
            }),
            result: Box::new(crate::tools::ToolResult {
                tool_name: "bash".to_string(),
                success: true,
                content: "ok".to_string(),
                metadata: serde_json::json!({}),
                display: crate::tools::ToolResultDisplay::default(),
            }),
            summary: Box::new(ToolDisplaySummary {
                tool_name: "bash".to_string(),
                status: ToolStatus::Success,
                unicode_mark: "✓",
                ascii_mark: "OK",
                label: "bash echo ok".to_string(),
                metadata: Vec::new(),
            }),
        });

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let rendered = buffer
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(find_text(buffer, "👤").is_some());
        assert!(find_text(buffer, "You").is_some());
        assert!(find_text(buffer, "🤖").is_some());
        assert!(find_text(buffer, "Assistant").is_some());
        assert!(rendered.contains("bash echo ok"));
        assert!(rendered.contains("# Plan"));
        assert!(rendered.contains("• use "));
        assert!(rendered.contains("language: rust"));
        assert!(rendered.contains("│ fn main"));
        let code = find_text(buffer, "fn main").unwrap();
        assert_eq!(buffer[code].bg, MATRIX_GREEN.panel);
        let heading = find_text(buffer, "# Plan").unwrap();
        assert_eq!(
            buffer[heading].style().fg,
            MATRIX_GREEN
                .display_role(crate::rendering::DisplayRole::Heading)
                .fg
        );
    }

    #[test]
    fn render_transcript_assistant_diff_fence_uses_diff_styles() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "```diff\n-old\n+new\n```".to_string(),
        });

        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        assert!(find_text(buffer, "language: diff").is_some());
        let removed = find_text(buffer, "-old").unwrap();
        assert_eq!(buffer[removed].fg, MATRIX_GREEN.lavender_cool);
        assert_eq!(buffer[removed].bg, MATRIX_GREEN.error_bg);
        let inserted = find_text(buffer, "+new").unwrap();
        assert_eq!(buffer[inserted].fg, MATRIX_GREEN.green_neon);
        assert_eq!(buffer[inserted].bg, MATRIX_GREEN.success_bg);
    }

    #[test]
    fn render_transcript_multiline_markdown_preserves_alignment() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "First paragraph\n\n- one\n- two\n\nAfter".to_string(),
        });

        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let layout = layout_for(Rect::new(0, 0, 80, 20), &state);
        let rendered = rendered_text_in_area(terminal.backend().buffer(), layout.transcript);

        assert!(rendered.contains("  First paragraph"), "{rendered}");
        assert!(rendered.contains("  • one"), "{rendered}");
        assert!(rendered.contains("  • two"), "{rendered}");
        assert!(rendered.contains("  After"), "{rendered}");
    }

    #[test]
    fn render_transcript_tints_non_assistant_body_text_by_role() {
        let state = MissionControlState {
            transcript: vec![
                "you: user body".to_string(),
                "assistant: assistant body".to_string(),
                "tool: tool body".to_string(),
                "error: error body".to_string(),
                "session: session body".to_string(),
            ],
            ..Default::default()
        };

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        let user_body = find_text(buffer, "user body").unwrap();
        assert_eq!(buffer[user_body].fg, MATRIX_GREEN.mint);
        assert_eq!(buffer[user_body].bg, MATRIX_GREEN.background);
        assert!(!buffer[user_body].modifier.contains(Modifier::DIM));

        let assistant_body = find_text(buffer, "assistant body").unwrap();
        assert_eq!(buffer[assistant_body].fg, MATRIX_GREEN.text);
        assert_eq!(buffer[assistant_body].bg, MATRIX_GREEN.background);

        let tool_body = find_text(buffer, "tool body").unwrap();
        assert_eq!(buffer[tool_body].fg, MATRIX_GREEN.cyan_mint);
        assert_eq!(buffer[tool_body].bg, MATRIX_GREEN.background);
        assert!(buffer[tool_body].modifier.contains(Modifier::DIM));

        let error_label = find_text(buffer, "Error").unwrap();
        assert_eq!(buffer[error_label].fg, MATRIX_GREEN.lavender_cool);
        assert_eq!(buffer[error_label].bg, MATRIX_GREEN.error_bg);
        assert!(buffer[error_label].modifier.contains(Modifier::BOLD));

        let error_body = find_text(buffer, "error body").unwrap();
        assert_eq!(buffer[error_body].fg, MATRIX_GREEN.lavender_cool);
        assert_eq!(buffer[error_body].bg, MATRIX_GREEN.error_bg);
        assert!(buffer[error_body].modifier.contains(Modifier::DIM));

        let session_body = find_text(buffer, "session body").unwrap();
        assert_eq!(buffer[session_body].fg, MATRIX_GREEN.green_muted);
        assert_eq!(buffer[session_body].bg, MATRIX_GREEN.background);
        assert!(buffer[session_body].modifier.contains(Modifier::DIM));
    }

    #[test]
    fn render_transcript_adds_muted_separator_before_later_user_turns() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "first prompt".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "answer".to_string(),
        });
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "second prompt".to_string(),
        });

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 100, 30), &state);
        let rendered = rendered_text_in_area(buffer, layout.transcript);

        assert_eq!(rendered.matches("user turn").count(), 1, "{rendered}");
        let first_prompt = find_text(buffer, "first prompt").unwrap();
        let separator = find_text(buffer, "user turn").unwrap();
        let second_prompt = find_text(buffer, "second prompt").unwrap();
        assert!(first_prompt.1 < separator.1, "{rendered}");
        assert!(separator.1 < second_prompt.1, "{rendered}");
        assert_eq!(buffer[separator].fg, MATRIX_GREEN.green_dim);
        assert!(buffer[separator].modifier.contains(Modifier::DIM));
    }

    #[test]
    fn render_activity_tree_scrolls_to_selected_overflow_item() {
        let mut state = MissionControlState::default();
        for index in 0..10 {
            state.apply_activity_event(ActivityEvent::Started {
                id: ActivityId::new(format!("a{index}")),
                parent_id: None,
                kind: ActivityKind::Tool,
                status: ActivityStatus::Running,
                metadata: ActivityMetadata::new(format!("item-{index}")),
            });
        }
        state.selected = 9;

        let backend = TestBackend::new(80, 16);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("item-9"));
        assert!(!rendered.contains("item-0"));
    }

    #[test]
    fn render_selected_activity_detail_when_activity_selected_after_scrolling() {
        let mut state = MissionControlState::default();
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("a1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("bash echo"),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("a2"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Success,
            metadata: ActivityMetadata::new("read file"),
        });
        state.selected = 1;

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("✓ SUCCESS"));
        assert!(rendered.contains("id: a2"));
        assert!(rendered.contains("label: read file"));
    }

    #[test]
    fn render_shows_block_prompt_cursor_when_prompt_focused() {
        let mut state = MissionControlState {
            input: "hello".to_string(),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        assert!(find_text(buffer, "hello").is_some());
        assert!(find_text(buffer, "█").is_some());
        assert!(find_text(buffer, "▏").is_none());

        state.prompt_cursor_visible = false;
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let blink_off_buffer = terminal.backend().buffer();
        assert!(find_text(blink_off_buffer, "hello").is_some());
        assert!(find_text(blink_off_buffer, "█").is_none());

        state.focus_activity_tree();
        state.prompt_cursor_visible = true;
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let activity_focus_buffer = terminal.backend().buffer();
        assert!(find_text(activity_focus_buffer, "hello").is_some());
        assert!(find_text(activity_focus_buffer, "█").is_none());
    }

    #[test]
    fn render_places_prompt_cursor_at_logical_position() {
        let state = MissionControlState {
            input: "abcd".to_string(),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            prompt_cursor_visible: true,
            prompt_cursor: 2,
            ..Default::default()
        };
        let backend = TestBackend::new(40, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let prompt_area = layout_for(Rect::new(0, 0, 40, 20), &state).prompt;
        let text_area = content_text_area_for_pane(TuiPane::Prompt, prompt_area);

        let ab = find_text_in_area(buffer, text_area, "ab").unwrap();
        let cursor = find_text_in_area(buffer, text_area, "█").unwrap();
        let cd = find_text_in_area(buffer, text_area, "cd").unwrap();
        assert_eq!(ab.1, cursor.1);
        assert_eq!(cursor.1, cd.1);
        assert!(ab.0 < cursor.0 && cursor.0 < cd.0);
    }

    #[test]
    fn render_prompt_preserves_explicit_newlines_with_cursor_styling() {
        let state = MissionControlState {
            input: "ALPHA\nBETA".to_string(),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            prompt_cursor_visible: true,
            prompt_cursor: "ALPHA\nBE".len(),
            ..Default::default()
        };
        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let prompt_area = layout_for(Rect::new(0, 0, 80, 20), &state).prompt;

        let alpha = find_text_in_area(buffer, prompt_area, "ALPHA").unwrap();
        let be = find_text_in_area(buffer, prompt_area, "BE").unwrap();
        let cursor = find_text_in_area(buffer, prompt_area, "█").unwrap();
        let ta = find_text_in_area(buffer, prompt_area, "TA").unwrap();

        assert_eq!(be.1, alpha.1 + 1);
        assert_eq!(cursor.1, be.1);
        assert_eq!(ta.1, be.1);
        assert!(be.0 < cursor.0 && cursor.0 < ta.0);
        assert_eq!(buffer[cursor].fg, MATRIX_GREEN.green_neon);
        assert_eq!(buffer[cursor].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[alpha].fg, MATRIX_GREEN.text);
        assert_eq!(buffer[be].fg, MATRIX_GREEN.text);
        assert_eq!(buffer[ta].fg, MATRIX_GREEN.text);
    }

    #[test]
    fn render_prompt_can_show_start_after_cursor_auto_reveal() {
        let mut state = MissionControlState {
            input: format!("HEAD{}TAIL", "x".repeat(130)),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            prompt_cursor_visible: true,
            prompt_cursor: 0,
            ..Default::default()
        };
        state.ensure_prompt_cursor_visible(5, 16);
        let backend = TestBackend::new(20, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("HEAD"));
        assert!(!rendered.contains("TAIL"));
    }

    #[test]
    fn render_help_uses_scroll_offset() {
        let mut state = MissionControlState {
            show_help: true,
            ..Default::default()
        };
        let backend = TestBackend::new(60, 12);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let top_rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(
            top_rendered.contains("Mission Control Help"),
            "{top_rendered}"
        );

        state.help_scroll = 5;
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let scrolled_rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert_ne!(top_rendered, scrolled_rendered);
        assert!(
            !scrolled_rendered.contains("Mission Control Help"),
            "{scrolled_rendered}"
        );
    }

    #[test]
    fn layout_grows_prompt_to_five_wrapped_rows() {
        let mut state = MissionControlState {
            input: "x".repeat(28),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        let layout = layout_for(Rect::new(0, 0, 20, 30), &state);
        assert_eq!(layout.prompt.height, 4);

        state.input = "x".repeat(100);
        let capped_layout = layout_for(Rect::new(0, 0, 20, 30), &state);
        assert_eq!(capped_layout.prompt.height, 7);
    }

    #[test]
    fn render_prompt_tails_overflow_after_five_wrapped_rows() {
        let mut state = MissionControlState {
            input: format!("HEAD{}TAIL", "x".repeat(130)),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        state.prompt_cursor = state.input.len();
        state.ensure_prompt_cursor_visible(5, 16);
        let backend = TestBackend::new(20, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("TAIL"));
        assert!(!rendered.contains("HEAD"));
    }

    #[test]
    fn layout_routes_mouse_coordinates_to_hovered_pane() {
        let mut state = MissionControlState::default();
        let layout = layout_for(Rect::new(0, 0, 100, 30), &state);

        assert_eq!(layout.pane_at(1, 4), Some(TuiPane::Transcript));
        assert_eq!(layout.pane_at(61, 4), Some(TuiPane::ActivityTree));
        assert_eq!(layout.pane_at(61, 18), Some(TuiPane::Detail));
        assert_eq!(layout.pane_at(1, 27), Some(TuiPane::Prompt));

        state.show_help = true;
        let layout = layout_for(Rect::new(0, 0, 100, 30), &state);
        assert_eq!(layout.pane_at(50, 15), Some(TuiPane::Help));
    }

    fn find_text(buffer: &Buffer, needle: &str) -> Option<(u16, u16)> {
        find_text_in_area(buffer, buffer.area, needle)
    }

    fn find_text_in_area(buffer: &Buffer, area: Rect, needle: &str) -> Option<(u16, u16)> {
        let needle = needle
            .chars()
            .map(|character| character.to_string())
            .collect::<Vec<_>>();
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                if needle.iter().enumerate().all(|(offset, symbol)| {
                    let x = x + offset as u16;
                    x < area.x + area.width && buffer[(x, y)].symbol() == symbol
                }) {
                    return Some((x, y));
                }
            }
        }
        None
    }

    fn rendered_text_in_area(buffer: &Buffer, area: Rect) -> String {
        let mut rendered = String::new();
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                rendered.push_str(buffer[(x, y)].symbol());
            }
            rendered.push('\n');
        }
        rendered
    }

    fn assert_rounded_corners(buffer: &Buffer, area: Rect) {
        assert_eq!(buffer[(area.x, area.y)].symbol(), "╭");
        assert_eq!(buffer[(area.x + area.width - 1, area.y)].symbol(), "╮");
        assert_eq!(buffer[(area.x, area.y + area.height - 1)].symbol(), "╰");
        assert_eq!(
            buffer[(area.x + area.width - 1, area.y + area.height - 1)].symbol(),
            "╯"
        );
    }

    fn state_with_autocomplete() -> MissionControlState {
        let mut state = MissionControlState {
            input: "/n".to_string(),
            prompt_cursor: 2,
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        state.recompute_autocomplete(&[
            crate::tui::state::AutocompleteCandidate::slash_command("new", "start a new session"),
            crate::tui::state::AutocompleteCandidate::slash_command("quit", "exit magi-code"),
        ]);
        state
    }

    #[test]
    fn render_model_picker_modal_shows_current_model_and_available_models() {
        let mut state = MissionControlState {
            provider: "openai-codex".to_string(),
            model: "gpt-current".to_string(),
            ..Default::default()
        };
        state.open_model_picker(
            vec![
                crate::model_catalog::ModelCatalogEntry::new_codex("gpt-current"),
                crate::model_catalog::ModelCatalogEntry::new_codex("gpt-next"),
            ],
            Some("using stale openai-codex model catalog".to_string()),
            5,
        );
        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("Model Picker"));
        assert!(rendered.contains("current: openai-codex/gpt-current"));
        assert!(rendered.contains("openai-codex/gpt-next"));
        assert!(rendered.contains("using stale openai-codex model catalog"));
    }

    #[test]
    fn render_autocomplete_popup_when_visible() {
        let state = state_with_autocomplete();
        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("Slash commands"));
        assert!(rendered.contains("/new"));
        assert!(rendered.contains("start a new session"));
    }

    #[test]
    fn render_uses_matrix_green_palette() {
        let mut state = MissionControlState {
            status: "ready".to_string(),
            input: "scan".to_string(),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "hello".to_string(),
        });
        let backend = TestBackend::new(100, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        let footer_version = find_text(
            buffer,
            &format!("🤘 MAGI-CODE v{}🤘", env!("CARGO_PKG_VERSION")),
        )
        .unwrap();
        assert_eq!(buffer[footer_version].fg, MATRIX_GREEN.green_bright);
        assert_eq!(buffer[footer_version].bg, MATRIX_GREEN.background);

        let transcript_text = find_text(buffer, "hello").unwrap();
        assert_eq!(buffer[transcript_text].fg, MATRIX_GREEN.text);
        assert_eq!(buffer[transcript_text].bg, MATRIX_GREEN.background);

        let cursor = find_text(buffer, "█").unwrap();
        assert_eq!(buffer[cursor].fg, MATRIX_GREEN.green_neon);
        assert_eq!(buffer[cursor].bg, MATRIX_GREEN.background);

        let status = find_text(buffer, "ready").unwrap();
        assert_eq!(buffer[status].fg, MATRIX_GREEN.green_bright);
        assert_eq!(buffer[status].bg, MATRIX_GREEN.background);
    }

    #[test]
    fn render_focus_group_controls_pane_borders() {
        let mut state = MissionControlState {
            input: "ready".to_string(),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "transcript-active".to_string(),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("a1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("activity-inactive"),
        });

        let backend = TestBackend::new(100, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        let transcript_text = find_text(buffer, "transcript-active").unwrap();
        let prompt_text = find_text(buffer, "ready").unwrap();
        let activity_text = find_text(buffer, "activity-inactive").unwrap();
        let detail_text = find_text(buffer, "id: a1").unwrap();
        assert_eq!(buffer[transcript_text].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[prompt_text].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[activity_text].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[detail_text].bg, MATRIX_GREEN.background);
        let layout = layout_for(Rect::new(0, 0, 100, 24), &state);
        assert_eq!(
            buffer[(layout.transcript.x, layout.transcript.y)].fg,
            MATRIX_GREEN.green_muted
        );
        assert_eq!(
            buffer[(layout.prompt.x, layout.prompt.y)].fg,
            MATRIX_GREEN.green_bright
        );
        assert_eq!(
            buffer[(layout.activity_tree.x, layout.activity_tree.y)].fg,
            MATRIX_GREEN.border_dark
        );
        assert_eq!(
            buffer[(layout.detail.x, layout.detail.y)].fg,
            MATRIX_GREEN.border_dark
        );

        state.focus_activity_tree();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let transcript_text = find_text(buffer, "transcript-active").unwrap();
        let prompt_text = find_text(buffer, "ready").unwrap();
        let activity_text = find_text(buffer, "activity-inactive").unwrap();
        let detail_text = find_text(buffer, "id: a1").unwrap();
        assert_eq!(buffer[transcript_text].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[prompt_text].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[activity_text].bg, MATRIX_GREEN.selection);
        assert_eq!(buffer[detail_text].bg, MATRIX_GREEN.background);
        let layout = layout_for(Rect::new(0, 0, 100, 24), &state);
        assert_eq!(
            buffer[(layout.transcript.x, layout.transcript.y)].fg,
            MATRIX_GREEN.green_muted
        );
        assert_eq!(
            buffer[(layout.prompt.x, layout.prompt.y)].fg,
            MATRIX_GREEN.border_dark
        );
        assert_eq!(
            buffer[(layout.activity_tree.x, layout.activity_tree.y)].fg,
            MATRIX_GREEN.green_bright
        );
        assert_eq!(
            buffer[(layout.detail.x, layout.detail.y)].fg,
            MATRIX_GREEN.border_dark
        );
    }

    #[test]
    fn active_style_tracks_exact_focused_pane() {
        let mut state = MissionControlState::default();
        let backend = TestBackend::new(100, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();

        for (focus, expected) in [
            (
                crate::tui::state::TuiFocusPane::Transcript,
                TuiPane::Transcript,
            ),
            (
                crate::tui::state::TuiFocusPane::ActivityTree,
                TuiPane::ActivityTree,
            ),
            (
                crate::tui::state::TuiFocusPane::ActivityDetail,
                TuiPane::Detail,
            ),
            (crate::tui::state::TuiFocusPane::Prompt, TuiPane::Prompt),
        ] {
            state.focus_pane = focus;
            terminal.draw(|frame| draw(frame, &state)).unwrap();
            let buffer = terminal.backend().buffer();
            let layout = layout_for(Rect::new(0, 0, 100, 24), &state);
            for (pane, area) in [
                (TuiPane::Transcript, layout.transcript),
                (TuiPane::ActivityTree, layout.activity_tree),
                (TuiPane::Detail, layout.detail),
                (TuiPane::Prompt, layout.prompt),
            ] {
                let expected_fg = if pane == TuiPane::Transcript {
                    if pane == expected {
                        MATRIX_GREEN.green_bright
                    } else {
                        MATRIX_GREEN.green_muted
                    }
                } else if pane == expected {
                    MATRIX_GREEN.green_bright
                } else {
                    MATRIX_GREEN.border_dark
                };
                assert_eq!(
                    buffer[(area.x, area.y)].fg,
                    expected_fg,
                    "{focus:?} {pane:?}"
                );
            }
        }
    }

    #[test]
    fn render_pane_borders_use_rounded_corners_and_padded_titles() {
        let state = MissionControlState {
            status: "Recent action/status".to_string(),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            provider_ready: true,
            provider: "provider".to_string(),
            model: "model".to_string(),
            ..Default::default()
        };
        let backend = TestBackend::new(100, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 100, 24), &state);

        for area in [layout.activity_tree, layout.detail, layout.prompt] {
            assert_rounded_corners(buffer, area);
        }

        let transcript = rendered_text_in_area(buffer, layout.transcript);
        assert!(transcript.contains("Session:"));
        assert!(!transcript.contains("Transcript [Alt-1]"));
        assert!(!transcript.contains(" Recent action/status "));
        assert!(
            rendered_text_in_area(buffer, layout.activity_tree).contains(" Activity Tree [Alt-1] ")
        );
        assert!(!rendered_text_in_area(buffer, layout.activity_tree).contains(" 0 Activities "));
        assert!(
            rendered_text_in_area(buffer, layout.detail)
                .contains(" Selected Activity Detail [Alt-2] ")
        );
        let prompt = rendered_text_in_area(buffer, layout.prompt);
        assert!(prompt.contains(" Prompt [Alt-P] • [Shift-Tab] Agent: None "));
        assert!(!prompt.contains(" [Enter] Submit • [Shift-Enter] Newline "));
        let agent_help = find_text_in_area(buffer, layout.prompt, "[Shift-Tab]")
            .expect("prompt agent title rendered");
        assert_eq!(buffer[agent_help].fg, MATRIX_GREEN.green_dim);
        assert!(!buffer[agent_help].modifier.contains(Modifier::BOLD));
        assert!(prompt.contains(" Recent action/status "));
        assert!(prompt.contains(" provider • model "));
    }

    #[test]
    fn render_pane_background_stays_base_inside_borders() {
        let state = MissionControlState {
            input: "ready".to_string(),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        let backend = TestBackend::new(100, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 100, 24), &state);

        let prompt_border = (layout.prompt.x, layout.prompt.y);
        let prompt_inner = find_text(buffer, "ready").unwrap();

        assert_eq!(buffer[prompt_border].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[prompt_inner].bg, MATRIX_GREEN.background);
    }

    #[test]
    fn render_pane_background_uses_base_across_inner_area() {
        let mut state = MissionControlState {
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        state.transcript = vec!["padded transcript".to_string()];

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 100, 30), &state);
        let transcript_inner =
            crate::tui::render::content_text_area_for_pane(TuiPane::Transcript, layout.transcript);

        assert_eq!(
            buffer[(transcript_inner.x, transcript_inner.y)].bg,
            MATRIX_GREEN.background
        );
        assert_eq!(
            buffer[(transcript_inner.x + 1, transcript_inner.y)].bg,
            MATRIX_GREEN.background
        );
        assert_eq!(
            buffer[(
                transcript_inner.x + transcript_inner.width - 1,
                transcript_inner.y
            )]
                .bg,
            MATRIX_GREEN.background
        );
        assert_eq!(
            buffer[(
                transcript_inner.x + 1,
                transcript_inner.y + transcript_inner.height - 1
            )]
                .bg,
            MATRIX_GREEN.background
        );
    }

    #[test]
    fn render_pane_text_uses_horizontal_padding_and_border_only_vertical() {
        let mut state = MissionControlState {
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        state.transcript = vec!["padded transcript".to_string()];

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 100, 30), &state);
        let text_area = content_text_area_for_pane(TuiPane::Transcript, layout.transcript);
        let transcript_text = find_text(buffer, "padded transcript").unwrap();

        assert_eq!(transcript_text.0, text_area.x + 4);
        assert_eq!(transcript_text.1, text_area.y + 1);
        assert_eq!(buffer[transcript_text].bg, MATRIX_GREEN.background);
    }

    #[test]
    fn render_activity_tree_includes_compact_metadata_without_raw_detail_noise() {
        let mut state = MissionControlState::default();
        let mut metadata = ActivityMetadata::new("bash cargo test");
        metadata.detail = Some("bash preview: final output only".to_string());
        metadata.fields = vec![
            ("exit_code".to_string(), "101".to_string()),
            ("output_lines".to_string(), "12".to_string()),
            ("timed_out".to_string(), "false".to_string()),
        ];
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("tool-1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Failed,
            metadata,
        });

        let backend = TestBackend::new(120, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 120, 20), &state);
        let rendered = rendered_text_in_area(buffer, layout.activity_tree);

        assert!(rendered.contains("bash cargo test • exit 101 • lines 12"));
        assert!(!rendered.contains("timed out false"));
        assert!(!rendered.contains("final output only"));
    }

    #[test]
    fn render_subagent_activity_tree_includes_identity_metadata() {
        let mut state = MissionControlState::default();
        let mut metadata = ActivityMetadata::new("g1 • inspect UI");
        metadata.fields = vec![("identity".to_string(), "frontend-dev".to_string())];
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("subagents/g1"),
            parent_id: None,
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Running,
            metadata,
        });

        let backend = TestBackend::new(200, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 200, 20), &state);
        let rendered = rendered_text_in_area(buffer, layout.activity_tree);

        assert!(rendered.contains("g1 • inspect UI • identity: frontend-dev"));
    }

    #[test]
    fn render_activity_status_kind_and_selection_styles() {
        let mut state = MissionControlState {
            focus_pane: crate::tui::state::TuiFocusPane::ActivityTree,
            ..Default::default()
        };
        let cases = [
            ("queued-tool", ActivityStatus::Queued, ActivityKind::Tool),
            (
                "running-batch",
                ActivityStatus::Running,
                ActivityKind::SubagentBatch,
            ),
            (
                "success-task",
                ActivityStatus::Success,
                ActivityKind::SubagentTask,
            ),
            (
                "failed-assistant",
                ActivityStatus::Failed,
                ActivityKind::Assistant,
            ),
            (
                "canceled-diagnostic",
                ActivityStatus::Canceled,
                ActivityKind::Diagnostic,
            ),
        ];
        for (label, status, kind) in cases {
            state.apply_activity_event(ActivityEvent::Started {
                id: ActivityId::new(label),
                parent_id: None,
                kind,
                status,
                metadata: ActivityMetadata::new(label),
            });
        }
        state.selected = 2;

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        let queued = find_text(buffer, "queued-tool").unwrap();
        assert_eq!(buffer[(queued.0 - 4, queued.1)].fg, MATRIX_GREEN.green_dim);
        assert_eq!(buffer[(queued.0 - 4, queued.1)].bg, MATRIX_GREEN.background);
        assert_eq!(
            buffer[(queued.0 - 2, queued.1)].fg,
            MATRIX_GREEN.green_bright
        );

        let running = find_text(buffer, "running-batch").unwrap();
        assert_eq!(
            buffer[(running.0 - 4, running.1)].fg,
            MATRIX_GREEN.green_bright
        );
        assert_eq!(
            buffer[(running.0 - 2, running.1)].fg,
            MATRIX_GREEN.cyan_mint
        );

        let selected = find_text(buffer, "success-task").unwrap();
        assert_eq!(buffer[selected].bg, MATRIX_GREEN.selection);
        assert_eq!(
            buffer[(selected.0 - 4, selected.1)].fg,
            MATRIX_GREEN.green_neon
        );
        assert_eq!(
            buffer[(selected.0 - 4, selected.1)].bg,
            MATRIX_GREEN.selection
        );
        assert_eq!(buffer[(selected.0 - 2, selected.1)].fg, MATRIX_GREEN.mint);

        let failed = find_text(buffer, "failed-assistant").unwrap();
        assert_eq!(
            buffer[(failed.0 - 4, failed.1)].fg,
            MATRIX_GREEN.lavender_cool
        );
        assert_eq!(buffer[(failed.0 - 4, failed.1)].bg, MATRIX_GREEN.error_bg);
        assert_eq!(buffer[(failed.0 - 2, failed.1)].fg, MATRIX_GREEN.green_neon);

        let canceled = find_text(buffer, "canceled-diagnostic").unwrap();
        assert_eq!(
            buffer[(canceled.0 - 4, canceled.1)].fg,
            MATRIX_GREEN.green_dim
        );
        assert_eq!(
            buffer[(canceled.0 - 2, canceled.1)].fg,
            MATRIX_GREEN.lavender_cool
        );
    }

    #[test]
    fn render_autocomplete_popup_uses_themed_background_and_selection() {
        let mut state = MissionControlState {
            input: "/".to_string(),
            prompt_cursor: 1,
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        state.recompute_autocomplete(&[
            crate::tui::state::AutocompleteCandidate::slash_command("new", "start a new session"),
            crate::tui::state::AutocompleteCandidate::slash_command("quit", "exit magi-code"),
        ]);
        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        let title = find_text(buffer, "Slash commands").unwrap();
        assert_eq!(buffer[title].fg, MATRIX_GREEN.green_neon);
        assert_eq!(buffer[title].bg, MATRIX_GREEN.panel_alt);

        let selected = find_text(buffer, "/new").unwrap();
        assert_eq!(buffer[selected].fg, MATRIX_GREEN.text);
        assert_eq!(buffer[selected].bg, MATRIX_GREEN.selection);

        let description = find_text(buffer, "start a new session").unwrap();
        assert_eq!(buffer[description].fg, MATRIX_GREEN.text);
        assert_eq!(buffer[description].bg, MATRIX_GREEN.selection);

        let unselected = find_text(buffer, "/quit").unwrap();
        assert_eq!(buffer[unselected].fg, MATRIX_GREEN.green_bright);
        assert_eq!(buffer[unselected].bg, MATRIX_GREEN.panel_alt);
    }

    #[test]
    fn render_autocomplete_popup_absent_when_hidden() {
        let state = MissionControlState::default();
        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(!rendered.contains("Slash commands"));
    }

    #[test]
    fn render_autocomplete_small_terminal_does_not_panic() {
        let state = state_with_autocomplete();
        let backend = TestBackend::new(12, 5);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
    }
}

#[cfg(test)]
mod primary_agent_render_tests {
    use super::*;
    use crate::tui::{
        state::{MissionControlState, PrimaryAgentEntry},
        theme::MATRIX_GREEN,
    };
    use ratatui::{backend::TestBackend, buffer::Buffer, style::Modifier};

    fn rendered(state: &MissionControlState) -> String {
        let backend = TestBackend::new(100, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, state)).unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    }

    fn find_text(buffer: &Buffer, needle: &str) -> Option<(u16, u16)> {
        let needle = needle
            .chars()
            .map(|character| character.to_string())
            .collect::<Vec<_>>();
        for y in buffer.area.y..buffer.area.y + buffer.area.height {
            for x in buffer.area.x..buffer.area.x + buffer.area.width {
                if needle.iter().enumerate().all(|(offset, symbol)| {
                    let x = x + offset as u16;
                    x < buffer.area.x + buffer.area.width && buffer[(x, y)].symbol() == symbol
                }) {
                    return Some((x, y));
                }
            }
        }
        None
    }

    #[test]
    fn render_prompt_shows_agent_none_by_default() {
        let state = MissionControlState {
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        assert!(rendered(&state).contains("Prompt [Alt-P] • [Shift-Tab] Agent: None"));
    }

    #[test]
    fn render_prompt_shows_selected_primary_agent_name() {
        let mut state = MissionControlState {
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        state.set_primary_agents(vec![PrimaryAgentEntry {
            id: "tars".to_string(),
            name: "TARS".to_string(),
            description: String::new(),
            prompt: String::new(),
        }]);
        state.cycle_primary_agent();
        assert!(rendered(&state).contains("Prompt [Alt-P] • [Shift-Tab] Agent: TARS"));
    }

    #[test]
    fn render_prompt_agent_label_uses_muted_non_bold_style() {
        let state = MissionControlState {
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        let backend = TestBackend::new(100, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let prompt = find_text(buffer, "Prompt").unwrap();
        let agent = find_text(buffer, "[Shift-Tab]").unwrap();

        assert_eq!(buffer[prompt].fg, MATRIX_GREEN.green_bright);
        assert!(buffer[prompt].modifier.contains(Modifier::BOLD));
        assert_eq!(buffer[agent].fg, MATRIX_GREEN.green_dim);
        assert_eq!(buffer[agent].bg, MATRIX_GREEN.background);
        assert!(!buffer[agent].modifier.contains(Modifier::BOLD));
    }
}
