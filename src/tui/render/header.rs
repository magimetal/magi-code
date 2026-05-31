use super::{hotkey_line, overlay_block, render_overlay_fill};
use crate::{
    tui::{input, state::MissionControlState, theme::MATRIX_GREEN},
    update_check::CURRENT_VERSION,
};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::Modifier,
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};

pub(super) fn draw_header(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let mut spans = vec![Span::styled(
        format!("  MAGI-CODE v{CURRENT_VERSION}"),
        MATRIX_GREEN.title(true).add_modifier(Modifier::BOLD),
    )];
    if let Some(update_notice) = state.update_notice.as_deref() {
        spans.push(Span::styled(" · ", MATRIX_GREEN.muted(true)));
        spans.push(Span::styled(
            update_notice.to_string(),
            MATRIX_GREEN.accent(true),
        ));
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(MATRIX_GREEN.pane()),
        area,
    );
}

pub(super) fn draw_status(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            footer_left_text(state),
            MATRIX_GREEN.status_line(),
        )))
        .style(MATRIX_GREEN.status_line()),
        area,
    );
    frame.render_widget(
        Paragraph::new(hotkey_line("[F1] help", MATRIX_GREEN.status_line()))
            .style(MATRIX_GREEN.status_line())
            .alignment(Alignment::Right),
        area,
    );
}

fn footer_left_text(state: &MissionControlState) -> String {
    let mut parts = vec![
        format!("Sess: {}", state.footer_session),
        state.footer_cwd.clone(),
    ];
    if let Some(branch) = state
        .footer_git_branch
        .as_deref()
        .filter(|branch| !branch.is_empty())
    {
        parts.push(branch.to_string());
    }
    parts.join(" - ")
}

pub(super) fn draw_help(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    frame.render_widget(Clear, area);
    let block = overlay_block("Help");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = render_overlay_fill(frame, inner);
    let help_text = input::help_text();
    let scroll = state.help_render_scroll(text_area.height, text_area.width.max(1), &help_text);
    frame.render_widget(
        Paragraph::new(help_text)
            .style(MATRIX_GREEN.panel_alt())
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0)),
        text_area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn render_header_lines(state: MissionControlState) -> Vec<String> {
        let backend = TestBackend::new(80, 1);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| draw_header(frame, Rect::new(0, 0, 80, 1), &state))
            .unwrap();
        let buffer = terminal.backend().buffer();
        (0..1)
            .map(|y| (0..80).map(|x| buffer[(x, y)].symbol()).collect::<String>())
            .collect()
    }

    fn render_header_text(state: MissionControlState) -> String {
        render_header_lines(state).join("\n")
    }

    fn render_status_buffer(state: MissionControlState) -> ratatui::buffer::Buffer {
        let backend = TestBackend::new(100, 1);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| draw_status(frame, Rect::new(0, 0, 100, 1), &state))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn render_status_text(state: MissionControlState) -> String {
        render_status_buffer(state)
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    #[test]
    fn status_omits_provider_model_and_thinking_level() {
        let mut state = MissionControlState {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            model: "gpt-5".to_string(),
            footer_session: "session".to_string(),
            footer_cwd: "/repo".to_string(),
            ..Default::default()
        };
        state.refresh_thinking_levels(crate::thinking::ThinkingLevel::Medium);
        let text = render_status_text(state);
        assert!(text.contains("Sess: session"), "{text}");
        assert!(text.contains("/repo"), "{text}");
        assert!(!text.contains("Model:"), "{text}");
        assert!(!text.contains("openai-codex/gpt-5"), "{text}");
        assert!(!text.contains("Thinking:"), "{text}");
    }

    #[test]
    fn status_help_hint_uses_bracketed_dim_hotkey() {
        let buffer = render_status_buffer(MissionControlState::default());
        let text = buffer
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        let index = text.find("[F1] help").expect("help hint") as u16;

        assert_eq!(buffer[(index, 0)].fg, MATRIX_GREEN.green_dim);
        assert!(!buffer[(index, 0)].modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn header_renders_plain_version_without_focus_indicator() {
        let lines = render_header_lines(MissionControlState::default());
        let text = lines.join("\n");
        assert!(
            lines[0].starts_with(&format!("  MAGI-CODE v{}", env!("CARGO_PKG_VERSION"))),
            "{text}"
        );
        assert!(!text.contains("TAB focus"), "{text}");
        assert!(!text.contains('╭'), "{text}");
        assert!(!text.contains('╰'), "{text}");
    }

    #[test]
    fn header_renders_concise_update_notice() {
        let text = render_header_text(MissionControlState {
            update_notice: Some("Update available: v9.9.9".to_string()),
            ..Default::default()
        });
        assert!(text.contains("MAGI-CODE"), "{text}");
        assert!(text.contains("Update available: v9.9.9"), "{text}");
        assert!(!text.contains("Run:"), "{text}");
    }

    #[test]
    fn status_omits_update_notice() {
        let text = render_status_text(MissionControlState {
            footer_session: "session".to_string(),
            footer_cwd: "/repo".to_string(),
            update_notice: Some("Update available: v9.9.9".to_string()),
            ..Default::default()
        });
        assert!(text.contains("Sess: session"), "{text}");
        assert!(!text.contains("Update available"), "{text}");
    }
}
