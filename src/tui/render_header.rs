use super::{
    input,
    render::{header_block, overlay_block, pane_text_area, render_overlay_fill},
};
use crate::{
    tui::{state::MissionControlState, theme::MATRIX_GREEN},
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
    let focus = if state.focus_input {
        "prompt"
    } else {
        "activity"
    };
    let block = header_block(state.focus_input);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                format!("MAGI-CODE v{CURRENT_VERSION}"),
                MATRIX_GREEN.accent(true).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" · TAB focus: ", MATRIX_GREEN.muted(true)),
            Span::styled(focus, MATRIX_GREEN.accent(true)),
        ]))
        .style(MATRIX_GREEN.pane()),
        text_area,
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
        Paragraph::new(Line::from(Span::styled(
            "F1 help",
            MATRIX_GREEN.status_line(),
        )))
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
    if let Some(update_notice) = state.update_notice.as_deref() {
        parts.push(update_notice.to_string());
    }
    parts.join(" - ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn render_header_text(focus_input: bool) -> String {
        let backend = TestBackend::new(80, 3);
        let mut terminal = Terminal::new(backend).unwrap();
        let state = MissionControlState {
            focus_input,
            ..Default::default()
        };
        terminal
            .draw(|frame| draw_header(frame, Rect::new(0, 0, 80, 3), &state))
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    fn render_status_text(state: MissionControlState) -> String {
        let backend = TestBackend::new(100, 1);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| draw_status(frame, Rect::new(0, 0, 100, 1), &state))
            .unwrap();
        terminal
            .backend()
            .buffer()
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
    fn header_renders_version_and_prompt_focus() {
        let text = render_header_text(true);
        assert!(
            text.contains(&format!("MAGI-CODE v{}", env!("CARGO_PKG_VERSION"))),
            "{text}"
        );
        assert!(text.contains("TAB focus: prompt"), "{text}");
    }

    #[test]
    fn header_renders_version_and_activity_focus() {
        let text = render_header_text(false);
        assert!(
            text.contains(&format!("MAGI-CODE v{}", env!("CARGO_PKG_VERSION"))),
            "{text}"
        );
        assert!(text.contains("TAB focus: activity"), "{text}");
    }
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
