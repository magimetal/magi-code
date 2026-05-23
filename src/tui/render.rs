pub(crate) use super::layout::{layout_for, TuiPane};
use super::{
    render_activity, render_header, render_prompt, render_transcript,
    state::{CustomProviderSetupStep, MissionControlState},
    theme::MATRIX_GREEN,
};
use ratatui::{
    layout::{Alignment, Margin, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap},
    Frame,
};

pub(crate) fn draw(frame: &mut Frame<'_>, state: &MissionControlState) {
    let layout = layout_for(frame.area(), state);
    frame.render_widget(Block::default().style(MATRIX_GREEN.app()), frame.area());

    render_header::draw_header(frame, layout.header, state);
    render_transcript::draw_transcript(frame, layout.transcript, state);
    render_activity::draw_tree(frame, layout.activity_tree, state);
    render_activity::draw_detail(frame, layout.detail, state);

    render_prompt::draw_prompt(frame, layout.prompt, state);
    render_prompt::draw_autocomplete(frame, frame.area(), layout.prompt, state);
    render_header::draw_status(frame, layout.status, state);

    if let Some(help) = layout.help {
        render_header::draw_help(frame, help, state);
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

pub(crate) fn system_prompt_text_area(area: Rect) -> Option<Rect> {
    if area.width < 12 || area.height < 5 {
        return None;
    }
    let width = area
        .width
        .saturating_mul(9)
        .saturating_div(10)
        .clamp(12, area.width);
    let height = area
        .height
        .saturating_mul(4)
        .saturating_div(5)
        .clamp(5, area.height);
    let modal = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    let block = overlay_block("Current System Prompt");
    let inner = block.inner(modal);
    let text_area = inner.inner(Margin {
        vertical: 1,
        horizontal: 1,
    });
    (text_area.height > 1).then_some(Rect::new(
        text_area.x,
        text_area.y.saturating_add(1),
        text_area.width,
        text_area.height.saturating_sub(1),
    ))
}

fn draw_system_prompt_modal(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(modal_state) = &state.system_prompt_modal else {
        return;
    };
    if area.width < 12 || area.height < 5 {
        return;
    }
    let width = area
        .width
        .saturating_mul(9)
        .saturating_div(10)
        .clamp(12, area.width);
    let height = area
        .height
        .saturating_mul(4)
        .saturating_div(5)
        .clamp(5, area.height);
    let modal = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, modal);
    let block = overlay_block("Current System Prompt");
    let inner = block.inner(modal);
    frame.render_widget(block, modal);
    let text_area = render_overlay_fill(frame, inner);
    if text_area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new("Esc/q: close  Up/Down/Alt-Up/Alt-Down/PgUp/PgDn/Home/End/wheel: scroll")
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

pub(crate) fn sessions_modal_list_area(area: Rect) -> Option<Rect> {
    modal_list_area(area, "Sessions")
}

fn modal_list_area(area: Rect, title: &'static str) -> Option<Rect> {
    if area.width < 12 || area.height < 5 {
        return None;
    }
    let width = area
        .width
        .saturating_mul(4)
        .saturating_div(5)
        .clamp(12, area.width);
    let height = area
        .height
        .saturating_mul(3)
        .saturating_div(5)
        .clamp(5, area.height);
    let modal = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    let block = overlay_block(title);
    let text_area = overlay_text_area(block.inner(modal));
    if text_area.height == 0 {
        return None;
    }
    let list_y = text_area.y.saturating_add(1);
    let list_height = text_area
        .y
        .saturating_add(text_area.height)
        .saturating_sub(list_y);
    (list_height > 0).then_some(Rect::new(text_area.x, list_y, text_area.width, list_height))
}

fn draw_sessions_modal(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(picker) = &state.session_picker else {
        return;
    };
    if area.width < 12 || area.height < 5 {
        return;
    }
    let width = area
        .width
        .saturating_mul(4)
        .saturating_div(5)
        .clamp(12, area.width);
    let height = area
        .height
        .saturating_mul(3)
        .saturating_div(5)
        .clamp(5, area.height);
    let modal = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, modal);
    let block = overlay_block("Sessions");
    let inner = block.inner(modal);
    frame.render_widget(block, modal);
    let text_area = render_overlay_fill(frame, inner);
    if text_area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new("Up/Down move • Mouse wheel scroll • Enter switch • Esc close")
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
    if picker.rows.is_empty() {
        frame.render_widget(
            Paragraph::new("No saved sessions found").style(MATRIX_GREEN.pane()),
            Rect::new(text_area.x, list_y, text_area.width, list_height),
        );
        return;
    }
    let visible = picker
        .rows
        .iter()
        .skip(picker.scroll)
        .take(list_height as usize)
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
        Rect::new(text_area.x, list_y, text_area.width, list_height),
        &mut list_state,
    );
}

pub(crate) fn skills_modal_list_area(area: Rect) -> Option<Rect> {
    if area.width < 12 || area.height < 5 {
        return None;
    }
    let width = area
        .width
        .saturating_mul(4)
        .saturating_div(5)
        .clamp(12, area.width);
    let height = area
        .height
        .saturating_mul(3)
        .saturating_div(5)
        .clamp(5, area.height);
    let modal = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    let block = overlay_block("Skills");
    let inner = block.inner(modal);
    let text_area = overlay_text_area(inner);
    if text_area.height == 0 {
        return None;
    }
    let list_y = text_area.y.saturating_add(1);
    let list_height = text_area
        .y
        .saturating_add(text_area.height)
        .saturating_sub(list_y);
    (list_height > 0).then_some(Rect::new(text_area.x, list_y, text_area.width, list_height))
}

fn draw_skills_modal(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(modal_state) = &state.skills_modal else {
        return;
    };
    if area.width < 12 || area.height < 5 {
        return;
    }
    let width = area
        .width
        .saturating_mul(4)
        .saturating_div(5)
        .clamp(12, area.width);
    let height = area
        .height
        .saturating_mul(3)
        .saturating_div(5)
        .clamp(5, area.height);
    let modal = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, modal);
    let block = overlay_block("Skills");
    let inner = block.inner(modal);
    frame.render_widget(block, modal);
    let text_area = render_overlay_fill(frame, inner);
    if text_area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new("Up/Down move • Enter toggle • Esc close").style(MATRIX_GREEN.muted(false)),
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
    let Some(picker) = &state.model_picker else {
        return;
    };
    if area.width < 12 || area.height < 5 {
        return;
    }
    let width = area
        .width
        .saturating_mul(4)
        .saturating_div(5)
        .clamp(12, area.width);
    let height = area
        .height
        .saturating_mul(3)
        .saturating_div(5)
        .clamp(5, area.height);
    let modal = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, modal);
    let block = overlay_block("Model Picker");
    let inner = block.inner(modal);
    frame.render_widget(block, modal);
    let text_area = render_overlay_fill(frame, inner);
    if text_area.height == 0 {
        return;
    }
    let header = format!("current: {}", picker.current_model_id);
    frame.render_widget(
        Paragraph::new(header).style(MATRIX_GREEN.pane()),
        Rect::new(text_area.x, text_area.y, text_area.width, 1),
    );
    let mut list_y = text_area.y.saturating_add(1);
    if let Some(notice) = &picker.notice {
        if list_y < text_area.y.saturating_add(text_area.height) {
            frame.render_widget(
                Paragraph::new(notice.clone()).style(MATRIX_GREEN.muted(false)),
                Rect::new(text_area.x, list_y, text_area.width, 1),
            );
            list_y = list_y.saturating_add(1);
        }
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
    let Some(picker) = &state.login_picker else {
        return;
    };
    if area.width < 12 || area.height < 5 {
        return;
    }
    let width = area
        .width
        .saturating_mul(4)
        .saturating_div(5)
        .clamp(12, area.width);
    let height = area
        .height
        .saturating_mul(3)
        .saturating_div(5)
        .clamp(5, area.height);
    let modal = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, modal);
    let title = if picker.mode == crate::tui::state::AuthPickerMode::Logout {
        "Logout Providers"
    } else {
        "Login Providers"
    };
    let block = overlay_block(title);
    let inner = block.inner(modal);
    frame.render_widget(block, modal);
    let text_area = render_overlay_fill(frame, inner);
    if text_area.height == 0 {
        return;
    }
    let help = if picker.mode == crate::tui::state::AuthPickerMode::Logout {
        "Enter: remove local auth  Esc: cancel"
    } else {
        "Enter: connect  Esc: cancel"
    };
    frame.render_widget(
        Paragraph::new(help).style(MATRIX_GREEN.muted(false)),
        Rect::new(text_area.x, text_area.y, text_area.width, 1),
    );
    let mut list_y = text_area.y.saturating_add(1);
    if let Some(notice) = &picker.notice {
        if list_y < text_area.y.saturating_add(text_area.height) {
            frame.render_widget(
                Paragraph::new(notice.clone()).style(MATRIX_GREEN.muted(false)),
                Rect::new(text_area.x, list_y, text_area.width, 1),
            );
            list_y = list_y.saturating_add(1);
        }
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
                "{} ({}) [{}] — {}",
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
    let Some(confirmation) = &state.logout_confirmation else {
        return;
    };
    if area.width < 12 || area.height < 5 {
        return;
    }
    let width = area
        .width
        .saturating_mul(3)
        .saturating_div(5)
        .clamp(12, area.width);
    let height = 7.min(area.height).max(5);
    let modal = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, modal);
    let block = overlay_block("Confirm Logout");
    let inner = block.inner(modal);
    frame.render_widget(block, modal);
    let text_area = render_overlay_fill(frame, inner);
    let text = format!(
        "Remove local auth for {} ({})?\n\nEnter: remove local auth   Esc: cancel",
        confirmation.label, confirmation.provider_id
    );
    frame.render_widget(
        Paragraph::new(text)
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
    let Some(confirmation) = &state.custom_provider_replacement_confirmation else {
        return;
    };
    if area.width < 12 || area.height < 5 {
        return;
    }
    let width = area
        .width
        .saturating_mul(3)
        .saturating_div(5)
        .clamp(12, area.width);
    let height = 8.min(area.height).max(5);
    let modal = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, modal);
    let block = overlay_block("Replace Custom Provider");
    let inner = block.inner(modal);
    frame.render_widget(block, modal);
    let text_area = render_overlay_fill(frame, inner);
    let text = format!(
        "Replace {} ({}) with new metadata?\n\nNew label: {}\nNew base URL: {}\nAPI key: {}\n\nEnter: replace   Esc: cancel",
        confirmation.existing_label,
        confirmation.provider_id,
        confirmation.label,
        confirmation.base_url,
        confirmation
            .api_key_env_var
            .as_deref()
            .unwrap_or("not required")
    );
    frame.render_widget(
        Paragraph::new(text)
            .style(MATRIX_GREEN.pane())
            .wrap(Wrap { trim: false }),
        text_area,
    );
}

fn draw_custom_provider_setup(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(setup) = &state.custom_provider_setup else {
        return;
    };
    if area.width < 12 || area.height < 7 {
        return;
    }
    let width = area
        .width
        .saturating_mul(4)
        .saturating_div(5)
        .clamp(12, area.width);
    let height = 14.min(area.height).max(7);
    let modal = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, modal);
    let block = overlay_block("Set up custom provider");
    let inner = block.inner(modal);
    frame.render_widget(block, modal);
    let text_area = render_overlay_fill(frame, inner);
    if text_area.height == 0 {
        return;
    }
    let (step_count, step_label, prompt, help, input) = match setup.step {
        CustomProviderSetupStep::Label => (
            "1/3",
            "Provider label",
            "Label",
            "Enter a readable name. Provider ID is derived automatically.",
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
        Line::from(Span::raw("Enter: continue/save   Esc: cancel")),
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
    let Some(login) = &state.active_login else {
        return;
    };
    if area.width < 12 || area.height < 7 {
        return;
    }
    let width = area
        .width
        .saturating_mul(9)
        .saturating_div(10)
        .clamp(12, area.width);
    let height = area
        .height
        .saturating_mul(2)
        .saturating_div(3)
        .clamp(7, area.height);
    let modal = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, modal);
    let block = overlay_block("OpenAI Codex Login");
    let inner = block.inner(modal);
    frame.render_widget(block, modal);
    let text_area = render_overlay_fill(frame, inner);
    if text_area.height == 0 {
        return;
    }
    let fallback_mask = if login.fallback_input.is_empty() {
        "<paste redirect URL or authorization code, then Enter>".to_string()
    } else {
        "<redacted input staged; press Enter to submit>".to_string()
    };
    let mut lines = vec![Line::from(Span::raw(
        "Ctrl-Y: copy URL  Ctrl-O: open browser  Esc: cancel",
    ))];
    if login.url.is_empty() {
        lines.extend(
            login
                .instructions
                .lines()
                .map(|line| Line::from(Span::raw(line.to_string()))),
        );
    } else {
        lines.extend([
            Line::from(Span::raw("Open this URL in your browser, or use Ctrl-O.")),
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
        Line::from(Span::raw(fallback_mask)),
        Line::from(Span::raw(
            "Enter: submit fallback  Esc: cancel without writing credentials",
        )),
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

pub(super) fn header_block(active: bool) -> Block<'static> {
    bordered_block()
        .border_style(MATRIX_GREEN.border(active))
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

pub(crate) fn content_text_area_for_pane(pane: TuiPane, area: Rect) -> Rect {
    if matches!(pane, TuiPane::Status) {
        return area;
    }
    if matches!(pane, TuiPane::Header) {
        return pane_text_area(header_block(false).inner(area));
    }
    let block_inner = inset_when_space_allows(area, 1, 1);
    match pane {
        TuiPane::Transcript | TuiPane::ActivityTree | TuiPane::Detail | TuiPane::Prompt => {
            pane_text_area(block_inner)
        }
        TuiPane::Help => overlay_text_area(block_inner),
        TuiPane::Header | TuiPane::Status => area,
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
        assert!(rendered.contains("MAGI-CODE"));
        assert!(!rendered.contains("bash preview"));
        assert!(!rendered.contains("Header"));
        assert!(!rendered.contains("Mission Control"));
        assert!(rendered.contains("Transcript"));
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
    fn render_skill_autocomplete_popup_title_and_rows() {
        let mut state = MissionControlState {
            focus_input: true,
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
                },
                crate::tui::state::SessionPickerRow {
                    id: "wxyz9876lmno".into(),
                    label: "wxyz...lmno".into(),
                    is_current: false,
                },
            ],
            10,
        );
        state.session_picker.as_mut().unwrap().selected = 1;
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
        assert!(rendered.contains("Sessions"), "{rendered}");
        assert!(rendered.contains("Mouse wheel scroll"), "{rendered}");
        assert!(rendered.contains("● current abcd...efgh"), "{rendered}");
        assert!(rendered.contains(">           wxyz...lmno"), "{rendered}");
    }

    #[test]
    fn sessions_modal_empty_state_and_small_terminal_do_not_panic() {
        let mut state = MissionControlState::default();
        state.open_session_picker(Vec::new(), 10);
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
            }],
            10,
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
            10,
        );
        state.skills_modal.as_mut().unwrap().selected = 1;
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
        assert!(rendered.contains("Up/Down move"), "{rendered}");
        assert!(rendered.contains("> [ ] disabled-skill"), "{rendered}");

        state.open_skills_modal(Vec::new(), 10);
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
                10,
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
        assert!(rendered.contains("Ctrl-Y: copy URL"));
        assert!(rendered.contains("Ctrl-O: open browser"));
        assert!(rendered.contains("Manual fallback input is transient and redacted."));
        assert!(rendered.contains("Enter: submit fallback"));
        assert!(rendered.contains("originator=pi"));
        assert_eq!(rendered.matches("https://auth.openai.com").count(), 1);
    }

    #[test]
    fn custom_provider_setup_modal_shows_steps_preview_and_optional_no_auth_copy() {
        let mut state = MissionControlState::default();
        state.start_custom_provider_setup();
        {
            let setup = state.custom_provider_setup.as_mut().unwrap();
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
    fn render_header_keeps_top_border_without_blank_leading_row() {
        let state = MissionControlState {
            focus_input: true,
            ..Default::default()
        };
        let backend = TestBackend::new(100, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let header = find_text(buffer, "MAGI-CODE").unwrap();
        let layout = layout_for(Rect::new(0, 0, 100, 20), &state);

        assert_eq!(layout.header.y, 0);
        assert_eq!(layout.header.height, 3);
        assert_eq!(buffer[(layout.header.x, layout.header.y)].symbol(), "╭");
        assert_eq!(header.1, layout.header.y + 1);
        assert_eq!(buffer[(layout.header.x, layout.header.y + 2)].symbol(), "╰");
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
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("✦ Assistant …"));

        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "working".to_string(),
        });
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let completed = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(completed.contains("✦ Assistant"));
        assert!(!completed.contains("✦ Assistant …"));
    }

    #[test]
    fn render_transcript_shows_context_usage_on_right_border() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 12345,
            max_tokens: 128000,
        });
        let backend = TestBackend::new(100, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let transcript = find_text(buffer, "Transcript").unwrap();
        let usage = find_text(buffer, "ctx 12345 / 128000 · 9%").unwrap();
        let layout = layout_for(Rect::new(0, 0, 100, 20), &state);

        assert_eq!(transcript.1, layout.transcript.y);
        assert_eq!(usage.1, layout.transcript.y);
        assert!(usage.0 > layout.transcript.x + layout.transcript.width / 2);
    }

    #[test]
    fn render_transcript_shows_scroll_position_on_bottom_right_border() {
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
        let title = find_text(buffer, "Transcript").unwrap();
        let latest = find_text(buffer, "latest").unwrap();

        assert_eq!(title.1, layout.transcript.y);
        assert!(title.0 < layout.transcript.x + layout.transcript.width / 2);
        assert_eq!(latest.1, layout.transcript.y + layout.transcript.height - 1);
        assert!(latest.0 > layout.transcript.x + layout.transcript.width / 2);

        state.transcript_scroll = 3;
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let scrolled = find_text(buffer, "3 lines above latest").unwrap();

        assert_eq!(
            scrolled.1,
            layout.transcript.y + layout.transcript.height - 1
        );
        assert!(scrolled.0 > layout.transcript.x + layout.transcript.width / 2);
    }

    #[test]
    fn render_prompt_shows_provider_model_and_thinking_on_bottom_right_border() {
        let mut state = MissionControlState {
            provider: "openai-codex".to_string(),
            model: "gpt-5.5".to_string(),
            provider_ready: true,
            ..Default::default()
        };
        state.refresh_thinking_levels(crate::thinking::ThinkingLevel::High);
        let backend = TestBackend::new(100, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let metadata =
            find_text(buffer, "openai-codex · gpt-5.5 · Thinking: High (alt-t)").unwrap();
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
        assert!(find_text(buffer, "openai-codex · gpt-5.5").is_none());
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
        assert!(rendered.contains("Enter: remove local auth"));
        assert!(rendered.contains("Esc: cancel"));
        assert!(rendered.contains("openai-codex · gpt-5.5 · Thinking:"));
        assert!(rendered.contains("(alt-t)"));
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

        let transcript = find_text(buffer, "Transcript").unwrap();
        let tree = find_text(buffer, "Activity Tree").unwrap();
        let detail = find_text(buffer, "Selected Activity Detail").unwrap();

        assert_eq!(tree.0, detail.0);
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

        assert!(rendered.contains("◇ You"));
        assert!(rendered.contains("✦ Assistant"));
        assert!(rendered.contains("⚙ Tool"));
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

        let error_label = find_text(buffer, "! Error").unwrap();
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

        assert_eq!(rendered.matches("── user turn ──").count(), 1, "{rendered}");
        let first_prompt = find_text(buffer, "first prompt").unwrap();
        let separator = find_text(buffer, "── user turn ──").unwrap();
        let second_prompt = find_text(buffer, "second prompt").unwrap();
        assert!(first_prompt.1 < separator.1, "{rendered}");
        assert!(separator.1 < second_prompt.1, "{rendered}");
        assert_eq!(buffer[separator].fg, MATRIX_GREEN.green_muted);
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
            focus_input: true,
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

        state.focus_input = false;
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
            focus_input: true,
            prompt_cursor_visible: true,
            prompt_cursor: 2,
            ..Default::default()
        };
        let backend = TestBackend::new(40, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        let ab = find_text(buffer, "ab").unwrap();
        let cursor = find_text(buffer, "█").unwrap();
        let cd = find_text(buffer, "cd").unwrap();
        assert_eq!(ab.1, cursor.1);
        assert_eq!(cursor.1, cd.1);
        assert!(ab.0 < cursor.0 && cursor.0 < cd.0);
    }

    #[test]
    fn render_prompt_preserves_explicit_newlines_with_cursor_styling() {
        let state = MissionControlState {
            input: "ALPHA\nBETA".to_string(),
            focus_input: true,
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
            focus_input: true,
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
            focus_input: true,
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
            focus_input: true,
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
            focus_input: true,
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
    fn render_applies_matrix_styles_to_primary_surfaces() {
        let mut state = MissionControlState {
            status: "ready".to_string(),
            input: "scan".to_string(),
            focus_input: true,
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

        let header = find_text(buffer, "MAGI-CODE").unwrap();
        assert_eq!(buffer[header].fg, MATRIX_GREEN.green_bright);
        assert_eq!(buffer[header].bg, MATRIX_GREEN.background);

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
            focus_input: true,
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
            buffer[(layout.header.x, layout.header.y)].fg,
            MATRIX_GREEN.green_bright
        );
        assert_eq!(
            buffer[(layout.transcript.x, layout.transcript.y)].fg,
            MATRIX_GREEN.green_bright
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

        state.focus_input = false;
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
            buffer[(layout.header.x, layout.header.y)].fg,
            MATRIX_GREEN.border_dark
        );
        assert_eq!(
            buffer[(layout.transcript.x, layout.transcript.y)].fg,
            MATRIX_GREEN.border_dark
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
            MATRIX_GREEN.green_bright
        );
    }

    #[test]
    fn render_pane_borders_use_rounded_corners_and_padded_titles() {
        let state = MissionControlState {
            status: "Recent action/status".to_string(),
            focus_input: true,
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

        for area in [
            layout.header,
            layout.transcript,
            layout.activity_tree,
            layout.detail,
            layout.prompt,
        ] {
            assert_rounded_corners(buffer, area);
        }

        let transcript = rendered_text_in_area(buffer, layout.transcript);
        assert!(transcript.contains(" Transcript "));
        assert!(transcript.contains(" Recent action/status "));
        assert!(rendered_text_in_area(buffer, layout.activity_tree).contains(" Activity Tree (0) "));
        assert!(rendered_text_in_area(buffer, layout.detail).contains(" Selected Activity Detail "));
        let prompt = rendered_text_in_area(buffer, layout.prompt);
        assert!(prompt.contains(" Prompt - (shift-tab) Agent: None "));
        assert!(prompt.contains(" (enter) Submit - (shift-enter) Newline "));
        let prompt_help = find_text_in_area(
            buffer,
            layout.prompt,
            "(enter) Submit - (shift-enter) Newline",
        )
        .expect("prompt help title rendered");
        let agent_help = find_text_in_area(buffer, layout.prompt, "(shift-tab) Agent: None")
            .expect("prompt agent title rendered");
        assert_eq!(buffer[prompt_help].fg, buffer[agent_help].fg);
        assert_eq!(buffer[prompt_help].fg, MATRIX_GREEN.green_muted);
        assert!(!buffer[prompt_help].modifier.contains(Modifier::BOLD));
        assert!(!buffer[agent_help].modifier.contains(Modifier::BOLD));
        assert!(prompt.contains(" provider · model "));
    }

    #[test]
    fn render_pane_background_stays_base_inside_borders() {
        let state = MissionControlState {
            input: "ready".to_string(),
            focus_input: true,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        let backend = TestBackend::new(100, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 100, 24), &state);

        let header_border = (layout.header.x, layout.header.y);
        let header_inner = find_text(buffer, "MAGI-CODE").unwrap();
        let prompt_border = (layout.prompt.x, layout.prompt.y);
        let prompt_inner = find_text(buffer, "ready").unwrap();

        assert_eq!(buffer[header_border].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[header_inner].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[prompt_border].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[prompt_inner].bg, MATRIX_GREEN.background);
    }

    #[test]
    fn render_pane_background_uses_base_across_inner_area() {
        let mut state = MissionControlState {
            focus_input: true,
            ..Default::default()
        };
        state.transcript = vec!["padded transcript".to_string()];

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 100, 30), &state);
        let transcript_inner = Rect::new(
            layout.transcript.x + 1,
            layout.transcript.y + 1,
            layout.transcript.width - 2,
            layout.transcript.height - 2,
        );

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
            focus_input: true,
            ..Default::default()
        };
        state.transcript = vec!["padded transcript".to_string()];

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 100, 30), &state);
        let transcript_text = find_text(buffer, "padded transcript").unwrap();

        assert_eq!(transcript_text.0, layout.transcript.x + 2);
        assert_eq!(transcript_text.1, layout.transcript.y + 1);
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

        assert!(rendered.contains("bash cargo test · exit 101 · lines 12"));
        assert!(!rendered.contains("timed out false"));
        assert!(!rendered.contains("final output only"));
    }

    #[test]
    fn render_subagent_activity_tree_includes_identity_metadata() {
        let mut state = MissionControlState::default();
        let mut metadata = ActivityMetadata::new("g1 · inspect UI");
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

        assert!(rendered.contains("g1 · inspect UI · identity: frontend-dev"));
    }

    #[test]
    fn render_activity_status_kind_and_selection_styles() {
        let mut state = MissionControlState {
            focus_input: false,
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
            focus_input: true,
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
            focus_input: true,
            ..Default::default()
        };
        assert!(rendered(&state).contains("Prompt - (shift-tab) Agent: None"));
    }

    #[test]
    fn render_prompt_shows_selected_primary_agent_name() {
        let mut state = MissionControlState {
            focus_input: true,
            ..Default::default()
        };
        state.set_primary_agents(vec![PrimaryAgentEntry {
            id: "tars".to_string(),
            name: "TARS".to_string(),
            description: String::new(),
            prompt: String::new(),
        }]);
        state.cycle_primary_agent();
        assert!(rendered(&state).contains("Prompt - (shift-tab) Agent: TARS"));
    }

    #[test]
    fn render_prompt_agent_label_uses_muted_non_bold_style() {
        let state = MissionControlState {
            focus_input: true,
            ..Default::default()
        };
        let backend = TestBackend::new(100, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let prompt = find_text(buffer, "Prompt").unwrap();
        let agent = find_text(buffer, "(shift-tab) Agent: None").unwrap();

        assert_eq!(buffer[prompt].fg, MATRIX_GREEN.green_bright);
        assert!(buffer[prompt].modifier.contains(Modifier::BOLD));
        assert_eq!(buffer[agent].fg, MATRIX_GREEN.green_muted);
        assert_eq!(buffer[agent].bg, MATRIX_GREEN.background);
        assert!(!buffer[agent].modifier.contains(Modifier::BOLD));
    }
}
