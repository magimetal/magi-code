use crate::tui::{
    state::{MissionControlState, WelcomeRenderCache},
    theme::MissionControlTheme,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};

const LOGO: [&str; 5] = [
    "█▀▄▀█ ▄▀█ █▀▀ █   █▀▀ █▀█ █▀▄ █▀▀",
    "█ ▀ █ █▀█ █ █ █   █   █ █ █ █ █▀▀",
    "▀   ▀ ▀ ▀ ▀▀▀ ▀   ▀▀▀ ▀▀▀ ▀▀  ▀▀▀",
    "",
    "Follow the white rabbit, but take your time.",
];
const SHORTCUTS: [(&str, &str); 10] = [
    ("[Alt-A]", "Show/hide right panel"),
    ("[Tab]", "Cycle pane focus"),
    ("[Alt-P]", "Focus prompt"),
    ("[Alt-1/2]", "Activity / Summary tab"),
    ("/skills", "Manage global / project skills"),
    ("/models", "Manage available models"),
    (
        "/summarize-start | /summarize-stop",
        "Start / stop Summary agent",
    ),
    ("/fast", "Toggle Fast mode where supported"),
    ("/compact", "Compact current session"),
    ("/update", "Update Magi-Code"),
];

pub(super) fn draw_welcome(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    if area.is_empty() {
        return;
    }
    let theme = state.theme;
    let width = area.width.saturating_sub(2).clamp(1, 76);
    let compact = width < 44 || area.height < 26;
    let key = (theme, width, compact);
    let logo_phase = state
        .welcome_animation_active()
        .then_some(state.welcome_animation_phase);
    let mut cached = state.welcome_render_cache.borrow_mut();
    if cached.as_ref().is_none_or(|cache| cache.key != key) {
        let mut lines = welcome_lines(width, compact, state);
        let height = lines.len() as u16;
        let logo_height = if compact { 1 } else { 3 };
        let body = lines.split_off(usize::from(logo_height));
        *cached = Some(WelcomeRenderCache {
            key,
            logo_phase,
            logo: Paragraph::new(lines).style(theme.pane()),
            body: Paragraph::new(body).style(theme.pane()),
            height,
            logo_height,
        });
    }
    let cache = cached.as_mut().expect("welcome layout cached");
    if cache.logo_phase != logo_phase {
        cache.logo = Paragraph::new(welcome_logo_lines(compact, state)).style(theme.pane());
        cache.logo_phase = logo_phase;
    }
    let height = cache.height.min(area.height);
    let content = Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    );
    if state.welcome_animation_active() {
        draw_rain(frame, area, content, theme, state.welcome_animation_phase);
    }
    // Clear retains the exact opaque background and resets underlying styles.
    frame.render_widget(Clear, content);
    let logo_height = cache.logo_height.min(height);
    frame.render_widget(
        &cache.logo,
        Rect::new(content.x, content.y, width, logo_height),
    );
    frame.render_widget(
        &cache.body,
        Rect::new(
            content.x,
            content.y + logo_height,
            width,
            height - logo_height,
        ),
    );
}

fn welcome_logo_lines(compact: bool, state: &MissionControlState) -> Vec<Line<'static>> {
    if compact {
        vec![logo_line("MAGI CODE", state).centered()]
    } else {
        LOGO[..3]
            .iter()
            .map(|row| logo_line(row, state).centered())
            .collect()
    }
}

fn welcome_lines(width: u16, compact: bool, state: &MissionControlState) -> Vec<Line<'static>> {
    let theme = state.theme;
    let accent = Style::default().fg(theme.text_accent());
    let command = Style::default()
        .fg(theme.text_command())
        .add_modifier(Modifier::BOLD);
    let mut lines = welcome_logo_lines(compact, state);
    if !compact {
        for row in &LOGO[3..] {
            lines.push(Line::styled(*row, accent).centered());
        }
        lines.push(Line::default());
        for row in [r"(\_/)", r"( •_•)", r"/ >_ "] {
            lines.push(Line::styled(row, theme.muted(false)).centered());
        }
    }
    lines.push(Line::default());
    for (index, (key, description)) in SHORTCUTS.into_iter().enumerate() {
        if index == 0 || index == 4 {
            if index == 4 {
                lines.push(Line::default());
            }
            let heading = if index == 0 {
                "Useful hotkeys"
            } else {
                "Useful Commands"
            };
            lines.push(Line::styled(heading, accent.add_modifier(Modifier::BOLD)));
        }
        let full = Line::from(vec![
            Span::styled(key, command),
            Span::styled(format!("  {description}"), theme.muted(false)),
        ]);
        // Keep commands intact on narrow panes; descriptions are optional help.
        if full.width() <= usize::from(width) {
            lines.push(full);
        } else if key.len() <= usize::from(width) {
            lines.push(Line::styled(key, command));
        } else {
            for part in key.split(" | ") {
                lines.push(Line::styled(part, command));
            }
        }
    }
    lines.push(Line::default());
    lines.push(Line::styled("Type a prompt below to begin.", theme.muted(false)).centered());
    lines
}

fn logo_line(text: &str, state: &MissionControlState) -> Line<'static> {
    let style = Style::default()
        .fg(state.theme.text_accent())
        .add_modifier(Modifier::BOLD);
    if state.welcome_animation_active() {
        Line::from(super::super::prompt::fast_mode_rainbow_spans(
            text,
            state.welcome_animation_phase,
            style,
            state.theme,
        ))
    } else {
        Line::styled(text.to_owned(), style)
    }
}

// Original, deterministic character rain: no particles, RNG state or allocations.
// Work is bounded by the visible width and a short tail per column.
fn draw_rain(
    frame: &mut Frame<'_>,
    area: Rect,
    opaque_content: Rect,
    theme: MissionControlTheme,
    phase: usize,
) {
    const GLYPHS: &[u8] = b"01.:|+*";
    for column in (0..area.width).step_by(3) {
        let seed = usize::from(column).wrapping_mul(2654435761);
        let tail_length = 4 + seed % 7;
        let cycle = usize::from(area.height) + tail_length + 9;
        let head = (phase / (2 + seed % 3)).wrapping_add(seed) % cycle;
        for tail in 0..tail_length {
            let Some(row) = head
                .checked_sub(tail)
                .filter(|&row| row < usize::from(area.height))
            else {
                continue;
            };
            let position = (area.x + column, area.y + row as u16);
            if opaque_content.contains(position.into()) {
                continue;
            }
            let color = if tail == 0 {
                theme.text_accent()
            } else {
                theme.text_muted()
            };
            let glyph = GLYPHS[seed.wrapping_add(row).wrapping_add(phase / 6) % GLYPHS.len()];
            frame.buffer_mut()[position]
                .set_char(char::from(glyph))
                .set_style(Style::default().fg(color).add_modifier(Modifier::DIM));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::{
        render::{test_support::find_text, transcript::draw_transcript},
        state::MissionControlState,
    };
    use ratatui::{Terminal, backend::TestBackend};

    // The original single-paragraph composition, without either optimization.
    fn draw_fresh_welcome(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
        if area.is_empty() {
            return;
        }
        let width = area.width.saturating_sub(2).clamp(1, 76);
        let lines = welcome_lines(width, width < 44 || area.height < 26, state);
        let height = (lines.len() as u16).min(area.height);
        let content = Rect::new(
            area.x + area.width.saturating_sub(width) / 2,
            area.y + area.height.saturating_sub(height) / 2,
            width,
            height,
        );
        if state.welcome_animation_active() {
            draw_rain(
                frame,
                area,
                Rect::default(),
                state.theme,
                state.welcome_animation_phase,
            );
        }
        frame.render_widget(Clear, content);
        frame.render_widget(Paragraph::new(lines).style(state.theme.pane()), content);
    }

    #[test]
    fn welcome_cache_matches_fresh_render_across_visual_changes() {
        use crate::appearance::{ColorDepth, RuntimeAppearance};

        let mut state = MissionControlState::default();
        let mut cached = Terminal::new(TestBackend::new(110, 44)).unwrap();
        let mut fresh = Terminal::new(TestBackend::new(110, 44)).unwrap();
        for (depth, custom_theme) in [
            (ColorDepth::TrueColor, false),
            (ColorDepth::TrueColor, true),
            (ColorDepth::Ansi256, true),
            (ColorDepth::None, false),
        ] {
            let mut appearance = RuntimeAppearance::default();
            appearance.policy.depth = depth;
            if custom_theme {
                let mut theme = (*appearance.theme).clone();
                theme.roles.surface_background = opaline::OpalineColor::new(12, 34, 56);
                theme.roles.standard_styles.dimmed = opaline::OpalineStyle::new()
                    .with_fg(opaline::OpalineColor::new(210, 180, 150))
                    .with_bg(opaline::OpalineColor::new(60, 40, 20));
                theme.roles.standard_styles.dimmed.italic = true;
                appearance = appearance.with_resolved_theme(theme);
            }
            state.theme = MissionControlTheme::from_runtime_appearance(&appearance, 1);
            for (width, height) in [
                (100, 34),
                (78, 26),
                (45, 26),
                (46, 25),
                (40, 23),
                (1, 1),
                (8, 3),
                (100, 34),
            ] {
                for (reduced_motion, color_enabled) in
                    [(false, true), (true, true), (false, false), (false, true)]
                {
                    state.reduced_motion = reduced_motion;
                    state.color_enabled = color_enabled;
                    for phase in [0, 0, 12, 12, usize::MAX, 0] {
                        state.welcome_animation_phase = phase;
                        // Moving the pane must not leave cached content at its old position.
                        for (x, y) in [(0, 0), (3, 2)] {
                            let area = Rect::new(x, y, width, height);
                            cached
                                .draw(|frame| draw_welcome(frame, area, &state))
                                .unwrap();
                            fresh
                                .draw(|frame| draw_fresh_welcome(frame, area, &state))
                                .unwrap();
                            assert_eq!(
                                cached.backend().buffer(),
                                fresh.backend().buffer(),
                                "depth={depth:?}, area={area:?}, phase={phase}, reduced={reduced_motion}, color={color_enabled}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn welcome_rain_leaves_occluded_cells_untouched_and_preserves_visible_rain() {
        let mut full = Terminal::new(TestBackend::new(44, 24)).unwrap();
        let mut clipped = Terminal::new(TestBackend::new(44, 24)).unwrap();
        let area = Rect::new(2, 3, 40, 20);
        let theme = MissionControlTheme::default();
        let mut hidden_rain_cells = 0;
        for opaque in [Rect::new(8, 6, 20, 10), area, Rect::default()] {
            for phase in 0..40 {
                full.draw(|frame| draw_rain(frame, area, Rect::default(), theme, phase))
                    .unwrap();
                clipped
                    .draw(|frame| draw_rain(frame, area, opaque, theme, phase))
                    .unwrap();
                for y in 0..24 {
                    for x in 0..44 {
                        let position = (x, y);
                        if opaque.contains(position.into()) {
                            assert_eq!(
                                &clipped.backend().buffer()[position],
                                &ratatui::buffer::Cell::default()
                            );
                            hidden_rain_cells +=
                                usize::from(full.backend().buffer()[position].symbol() != " ");
                        } else {
                            assert_eq!(
                                full.backend().buffer()[position],
                                clipped.backend().buffer()[position]
                            );
                        }
                    }
                }
            }
        }
        assert!(
            hidden_rain_cells > 0,
            "exercise rain that would have been overwritten"
        );
    }

    #[test]
    fn empty_transcript_shows_welcome_and_theme_colored_commands() {
        let state = MissionControlState::default();
        let mut terminal = Terminal::new(TestBackend::new(100, 34)).unwrap();
        terminal
            .draw(|frame| draw_welcome(frame, frame.area(), &state))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let tagline = find_text(buffer, "Follow the white rabbit, but take your time.").unwrap();
        let rabbit = find_text(buffer, r"(\_/)").unwrap();
        assert_eq!(rabbit.1, tagline.1 + 2);
        for x in tagline.0..tagline.0 + 42 {
            assert_eq!(buffer[(x, tagline.1 + 1)].symbol(), " ");
        }
        let hotkeys = find_text(buffer, "Useful hotkeys").unwrap();
        let commands = find_text(buffer, "Useful Commands").unwrap();
        let last_hotkey = find_text(buffer, "[Alt-1/2]").unwrap();
        assert!(hotkeys.1 < last_hotkey.1);
        assert_eq!(commands.1, last_hotkey.1 + 2);
        for x in commands.0..commands.0 + 50 {
            assert_eq!(buffer[(x, commands.1 - 1)].symbol(), " ");
        }
        for (command, _) in SHORTCUTS {
            let position = find_text(buffer, command).expect(command);
            assert_eq!(buffer[position].fg, state.theme.text_command());
        }
        assert!(find_text(buffer, "Transcript will appear here").is_none());
    }

    #[test]
    fn compact_welcome_keeps_commands_and_yields_to_session_content() {
        let mut state = MissionControlState::default();
        let mut terminal = Terminal::new(TestBackend::new(40, 23)).unwrap();
        terminal
            .draw(|frame| draw_transcript(frame, frame.area(), &state))
            .unwrap();
        let buffer = terminal.backend().buffer();
        for text in [
            "MAGI CODE",
            "/summarize-start",
            "/summarize-stop",
            "/update",
        ] {
            assert!(find_text(buffer, text).is_some(), "missing {text}");
        }
        state.transcript = vec!["A new conversation".to_string()].into();
        terminal
            .draw(|frame| draw_transcript(frame, frame.area(), &state))
            .unwrap();
        assert!(find_text(terminal.backend().buffer(), "MAGI CODE").is_none());
        assert!(find_text(terminal.backend().buffer(), "A new conversation").is_some());
    }

    #[test]
    fn welcome_animates_logo_and_background_without_changing_help() {
        let mut state = MissionControlState {
            color_enabled: true,
            reduced_motion: false,
            ..Default::default()
        };
        let mut terminal = Terminal::new(TestBackend::new(100, 34)).unwrap();
        terminal
            .draw(|frame| draw_welcome(frame, frame.area(), &state))
            .unwrap();
        let first = terminal.backend().buffer().clone();
        state.welcome_animation_phase = 12;
        terminal
            .draw(|frame| draw_welcome(frame, frame.area(), &state))
            .unwrap();
        let second = terminal.backend().buffer();
        let logo = find_text(&first, LOGO[0]).unwrap();
        assert_ne!(first[logo].fg, second[logo].fg);
        assert!((0..34).any(|y| first[(0, y)] != second[(0, y)]));
        let help = find_text(&first, "/skills").unwrap();
        assert_eq!(first[help], second[help]);
        for (reduced_motion, color_enabled) in [(true, true), (false, false)] {
            state.reduced_motion = reduced_motion;
            state.color_enabled = color_enabled;
            terminal
                .draw(|frame| draw_welcome(frame, frame.area(), &state))
                .unwrap();
            let still = terminal.backend().buffer().clone();
            state.welcome_animation_phase += 1;
            terminal
                .draw(|frame| draw_welcome(frame, frame.area(), &state))
                .unwrap();
            assert_eq!(&still, terminal.backend().buffer());
            assert!((0..34).all(|y| still[(0, y)].symbol() == " "));
        }
    }

    #[test]
    fn welcome_handles_tiny_and_empty_areas() {
        for (width, height) in [(0, 0), (1, 1), (8, 3)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|frame| draw_welcome(frame, frame.area(), &MissionControlState::default()))
                .unwrap();
        }
    }
}
