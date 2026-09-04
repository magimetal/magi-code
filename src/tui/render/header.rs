use super::{
    overlay_block_with_theme, render_overlay_fill_with_theme,
    render_scroll_view_persistent_with_theme,
};
use crate::tui::{PADDED_INLINE_SEPARATOR, input, state::MissionControlState};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};

pub(super) fn draw_status(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let theme = state.theme;
    frame.render_widget(Paragraph::new("").style(theme.status_line()), area);
    if area.width <= 2 {
        return;
    }

    let content_area = Rect::new(
        area.x.saturating_add(1),
        area.y,
        area.width.saturating_sub(2),
        area.height,
    );
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            footer_left_text(state),
            theme.muted(false),
        )))
        .style(theme.status_line()),
        content_area,
    );
    let right_line = footer_right_line(state);
    let right_width = u16::try_from(right_line.width())
        .unwrap_or(u16::MAX)
        .min(content_area.width);
    let right_area = Rect::new(
        content_area
            .x
            .saturating_add(content_area.width.saturating_sub(right_width)),
        content_area.y,
        right_width,
        content_area.height,
    );
    frame.render_widget(
        Paragraph::new(right_line).style(theme.status_line()),
        right_area,
    );
}

fn footer_left_text(state: &MissionControlState) -> String {
    let mut text = format!("Cwd: {}", state.footer_cwd);
    if let Some(branch) = state
        .footer_git_branch
        .as_deref()
        .filter(|branch| !branch.is_empty())
    {
        text.push_str(PADDED_INLINE_SEPARATOR);
        text.push_str("Branch: ");
        text.push_str(branch);
    }
    text
}

fn footer_right_text(_state: &MissionControlState) -> String {
    let base = format!("MAGI-CODE v{}", env!("CARGO_PKG_VERSION"));
    #[cfg(any(test, debug_assertions))]
    {
        if let Some(perf) = _state.perf.footer_text() {
            return format!("{perf}{PADDED_INLINE_SEPARATOR}{base}");
        }
    }
    base
}

fn footer_right_line(state: &MissionControlState) -> Line<'static> {
    Line::from(Span::styled(
        footer_right_text(state),
        state.theme.accent(false),
    ))
}

pub(super) fn draw_help(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let theme = state.theme;
    frame.render_widget(Clear, area);
    let block = overlay_block_with_theme(theme, "Help");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = render_overlay_fill_with_theme(frame, inner, theme);
    let help_text = input::help_text();
    let wrap_width = super::scroll_view_content_width(text_area).max(1);
    let scroll = state.help_render_offset(text_area.height, wrap_width, help_text);
    render_scroll_view_persistent_with_theme(
        frame,
        text_area,
        super::usize_to_u16_saturating(scroll),
        super::usize_to_u16_saturating(crate::tui::transcript::ratatui_wrapped_visual_rows(
            help_text, wrap_width,
        )),
        Paragraph::new(help_text)
            .style(theme.panel_alt())
            .wrap(Wrap { trim: false }),
        &state.scroll_views.help,
        theme,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn render_status_buffer_at_width(
        state: MissionControlState,
        width: u16,
    ) -> ratatui::buffer::Buffer {
        let backend = TestBackend::new(width, 1);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| draw_status(frame, Rect::new(0, 0, width, 1), &state))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn render_status_buffer(state: MissionControlState) -> ratatui::buffer::Buffer {
        render_status_buffer_at_width(state, 100)
    }

    fn render_status_text(state: MissionControlState) -> String {
        render_status_buffer(state)
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    #[test]
    fn footer_left_shows_cwd_and_branch_without_session_or_provider() {
        let mut state = MissionControlState {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            model: "gpt-5".to_string(),
            footer_session: "session".to_string(),
            footer_cwd: "/repo".to_string(),
            footer_git_branch: Some("main".to_string()),
            ..Default::default()
        };
        state.refresh_thinking_levels(
            crate::thinking::ThinkingLevel::Medium,
            crate::thinking::ThinkingLevel::EFFORT_GENERIC.to_vec(),
        );
        assert_eq!(footer_left_text(&state), "Cwd: /repo • Branch: main");
        let text = render_status_text(state);
        assert!(text.contains("Cwd: /repo • Branch: main"), "{text}");
        assert!(!text.contains("Sess:"), "{text}");
        assert!(!text.contains("Model:"), "{text}");
        assert!(!text.contains("openai-codex/gpt-5"), "{text}");
        assert!(!text.contains("Thinking:"), "{text}");
    }

    #[test]
    fn footer_left_omits_empty_branch() {
        let state = MissionControlState {
            footer_cwd: "/repo".to_string(),
            ..Default::default()
        };
        assert_eq!(footer_left_text(&state), "Cwd: /repo");
        let text = render_status_text(state);
        assert!(text.contains("Cwd: /repo"), "{text}");
        assert!(!text.contains("Branch:"), "{text}");
    }

    #[test]
    fn footer_right_shows_version_without_update() {
        assert_eq!(
            footer_right_text(&MissionControlState::default()),
            format!("MAGI-CODE v{}", env!("CARGO_PKG_VERSION"))
        );
        let text = render_status_text(MissionControlState::default());
        assert!(
            text.contains(&format!("MAGI-CODE v{}", env!("CARGO_PKG_VERSION"))),
            "{text}"
        );
        assert!(!text.contains("[F1] help"), "{text}");
    }

    #[test]
    fn footer_has_horizontal_padding_and_muted_left_text() {
        let state = MissionControlState {
            footer_cwd: "/repo".to_string(),
            ..Default::default()
        };
        let expected_left_style = state.theme.muted(false);
        let buffer = render_status_buffer(state);
        let last_x = buffer.area.width - 1;

        assert_eq!(buffer[(0, 0)].symbol(), " ");
        assert_eq!(Some(buffer[(1, 0)].fg), expected_left_style.fg);
        assert_eq!(Some(buffer[(1, 0)].bg), expected_left_style.bg);
        assert_eq!(buffer[(1, 0)].modifier, expected_left_style.add_modifier);
        assert_eq!(buffer[(last_x, 0)].symbol(), " ");
    }

    #[test]
    fn footer_preserves_edge_padding_at_narrow_widths() {
        for width in [1, 2, 8] {
            let buffer = render_status_buffer_at_width(MissionControlState::default(), width);
            assert_eq!(buffer[(0, 0)].symbol(), " ");
            assert_eq!(buffer[(width - 1, 0)].symbol(), " ");
        }
    }

    #[test]
    fn footer_right_includes_perf_text_only_after_snapshot_exists() {
        let state = MissionControlState {
            #[cfg(any(test, debug_assertions))]
            perf: crate::tui::perf::TuiPerfCounters::with_enabled(true),
            ..Default::default()
        };
        assert!(!footer_right_text(&state).contains("perf drain"));

        #[cfg(any(test, debug_assertions))]
        {
            state.perf.record_drain_us(400);
            state.perf.increment_projected_cards();
            state.perf.set_backlog_before_drain(3);
            state.perf.set_backlog_after_drain(2);
            state.perf.set_backlog_before_draw(1);
            state.perf.record_draw_us(2100);
            state.perf.record_prompt_edit_to_draw_us(17_300);
        }
        let text = footer_right_text(&state);
        assert!(text.contains("perf drain 0.4/0.4ms draw 2.1/2.1ms cards 1 backlog 3/2/1"));
        assert!(text.contains("edit->draw 17.3ms"));
        assert!(text.contains("MAGI-CODE v"));
    }
}
