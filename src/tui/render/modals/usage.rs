use super::{ModalHeight, ModalSpec, draw_modal_panel, modal_text_area};
use crate::tui::{
    state::MissionControlState,
    theme::MATRIX_GREEN,
    usage::{
        QUOTA_AXI_INSTALL_INSTRUCTIONS, UsageLoadResult, UsageProviderRow, UsageWindowRow,
        format_percent_basis_points,
    },
};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::{Gauge, Paragraph},
};

const USAGE_MODAL: ModalSpec = ModalSpec {
    min_width: 24,
    min_height: 8,
    width_ratio: (9, 10),
    height: ModalHeight::Ratio(4, 5),
};

#[derive(Debug, Clone)]
enum UsageRenderRow {
    Text(Line<'static>),
    Gauge(UsageGaugeRow),
}

#[derive(Debug, Clone)]
struct UsageGaugeRow {
    label: String,
    basis_points: u16,
}

pub(crate) fn usage_modal_text_area(area: Rect) -> Option<Rect> {
    let text_area = modal_text_area(area, "Usage", USAGE_MODAL)?;
    body_area(text_area)
}

pub(in crate::tui::render) fn draw_usage_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &MissionControlState,
) {
    let Some(modal_state) = &state.modals.usage_modal else {
        return;
    };
    let Some(text_area) = draw_modal_panel(frame, area, "Usage", USAGE_MODAL) else {
        return;
    };
    if text_area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new(super::super::hotkey_line(
            "[Esc]/[q] close • [Up]/[Down] scroll • [PgUp]/[PgDn] page",
            MATRIX_GREEN.muted(false),
        ))
        .style(MATRIX_GREEN.muted(false)),
        Rect::new(text_area.x, text_area.y, text_area.width, 1),
    );
    let Some(body) = body_area(text_area) else {
        return;
    };
    let rows = usage_rows(modal_state.loading, modal_state.result.as_ref());
    let scroll = state.usage_render_scroll(body.height, body.width) as usize;
    for (offset, row) in rows
        .into_iter()
        .skip(scroll)
        .take(body.height as usize)
        .enumerate()
    {
        let row_area = Rect::new(body.x, body.y.saturating_add(offset as u16), body.width, 1);
        match row {
            UsageRenderRow::Text(line) => {
                frame.render_widget(Paragraph::new(line).style(MATRIX_GREEN.pane()), row_area);
            }
            UsageRenderRow::Gauge(gauge) => {
                let ratio = f64::from(gauge.basis_points.min(10_000)) / 10_000.0;
                let style = if gauge.basis_points >= 5_000 {
                    MATRIX_GREEN.pane()
                } else if gauge.basis_points >= 2_000 {
                    MATRIX_GREEN.muted(false)
                } else {
                    MATRIX_GREEN.transcript_error_body()
                };
                frame.render_widget(
                    Gauge::default()
                        .gauge_style(style)
                        .label(gauge.label)
                        .ratio(ratio),
                    row_area,
                );
            }
        }
    }
}

fn body_area(text_area: Rect) -> Option<Rect> {
    let y = text_area.y.saturating_add(1);
    let height = text_area
        .y
        .saturating_add(text_area.height)
        .saturating_sub(y);
    (height > 0).then_some(Rect::new(text_area.x, y, text_area.width, height))
}

fn usage_rows(loading: bool, result: Option<&UsageLoadResult>) -> Vec<UsageRenderRow> {
    if loading || result.is_none() {
        return text_rows("Loading provider usage…");
    }
    match result.unwrap() {
        UsageLoadResult::MissingCli => text_rows(QUOTA_AXI_INSTALL_INSTRUCTIONS),
        UsageLoadResult::Error(message) => text_rows(&format!(
            "Could not load usage: {message}\n\nExpected command: quota-axi --json"
        )),
        UsageLoadResult::Loaded(report) if report.providers.is_empty() => {
            let mut text = "No provider usage data available. Run provider login/setup commands, then rerun /usage.".to_string();
            if !report.help.is_empty() {
                text.push_str("\n\n");
                text.push_str(&report.help.join("\n"));
            }
            text_rows(&text)
        }
        UsageLoadResult::Loaded(report) => {
            let mut rows = Vec::new();
            if let Some(generated_at) = &report.generated_at {
                rows.push(text_row(format!("Generated: {generated_at}")));
            }
            if let Some(warning) = &report.warning {
                rows.push(text_row(format!("Warning: {warning}")));
            }
            for provider in &report.providers {
                rows.push(provider_row(provider));
                for window in &provider.windows {
                    rows.push(window_text_row(window));
                    rows.push(UsageRenderRow::Gauge(UsageGaugeRow {
                        label: format!(
                            "{} remaining",
                            format_percent_basis_points(window.percent_remaining_basis_points)
                        ),
                        basis_points: window.percent_remaining_basis_points,
                    }));
                }
                rows.push(text_row(""));
            }
            rows
        }
    }
}

fn text_rows(text: &str) -> Vec<UsageRenderRow> {
    text.lines().map(text_row).collect()
}

fn text_row(text: impl Into<String>) -> UsageRenderRow {
    UsageRenderRow::Text(Line::from(Span::raw(text.into())))
}

fn provider_row(provider: &UsageProviderRow) -> UsageRenderRow {
    let mut parts = vec![provider.label.clone()];
    if let Some(plan) = &provider.plan {
        parts.push(format!("plan:{plan}"));
    }
    parts.push(format!("source:{}", provider.source));
    parts.push(format!("status:{}", provider.status));
    text_row(parts.join("  "))
}

fn window_text_row(window: &UsageWindowRow) -> UsageRenderRow {
    let reset = window
        .reset_text
        .as_deref()
        .or(window.resets_at.as_deref())
        .unwrap_or("unknown");
    let money = match (&window.spent_usd, &window.limit_usd) {
        (Some(spent), Some(limit)) => format!("  {spent}/{limit}"),
        (Some(spent), None) => format!("  spent {spent}"),
        (None, Some(limit)) => format!("  limit {limit}"),
        (None, None) => String::new(),
    };
    text_row(format!(
        "{} ({})  {} remaining  resets {}{}",
        window.label,
        window.kind,
        format_percent_basis_points(window.percent_remaining_basis_points),
        reset,
        money
    ))
}
