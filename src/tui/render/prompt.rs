use super::{
    bordered_block, hotkey_span_with_theme, overlay_block_with_theme, pane_text_area,
    render_overlay_fill_horizontal_with_theme, render_scroll_view_persistent_with_theme,
};
use crate::tui::theme::MissionControlTheme;
use crate::tui::{
    PADDED_INLINE_SEPARATOR,
    layout::TuiPane,
    state::{MAX_AUTOCOMPLETE_VISIBLE_ROWS, MissionControlState, PROMPT_CURSOR_GLYPH},
};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph, Wrap},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub(super) fn draw_prompt(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let theme = state.theme;
    let is_bash_mode = crate::bash_mode::parse_bash_mode_prompt(&state.input).is_some();
    let block = prompt_block(theme, state.is_prompt_focused(), is_bash_mode)
        .title(prompt_status_title(state, is_bash_mode, theme))
        .title_bottom(prompt_agent_title(state, is_bash_mode, theme))
        .title_bottom(prompt_metadata_title_with_theme(state, theme).alignment(Alignment::Right));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    let wrap_width = super::scroll_view_content_width(text_area).max(1);
    let content_height =
        crate::tui::transcript::ratatui_wrapped_visual_rows(&state.input, wrap_width);
    render_scroll_view_persistent_with_theme(
        frame,
        text_area,
        super::usize_to_u16_saturating(if state.prompt_cursor >= state.input.len() {
            content_height.saturating_sub(usize::from(text_area.height))
        } else {
            state.prompt_offset()
        }),
        super::usize_to_u16_saturating(content_height),
        Paragraph::new(prompt_lines(state))
            .style(theme.pane())
            .wrap(Wrap { trim: false }),
        &state.scroll_views.prompt,
        theme,
    );
}

fn prompt_lines(state: &MissionControlState) -> Vec<Line<'static>> {
    let theme = state.theme;
    let prompt_style = theme.pane();
    let selection = state
        .selection
        .as_ref()
        .filter(|selection| selection.pane == TuiPane::Prompt)
        .and_then(|selection| selection.byte_range());
    let cursor =
        (state.is_prompt_focused() && state.prompt_cursor_visible).then_some(state.prompt_cursor);
    lines_with_selection_and_cursor(
        &state.input,
        selection,
        cursor,
        prompt_style,
        state.is_prompt_focused(),
        theme,
    )
}

fn lines_with_selection_and_cursor(
    text: &str,
    selection: Option<(usize, usize)>,
    cursor: Option<usize>,
    base_style: Style,
    prompt_focused: bool,
    theme: MissionControlTheme,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut line_start = 0usize;
    for segment in text.split_inclusive('\n') {
        let line = segment.strip_suffix('\n').unwrap_or(segment);
        lines.push(line_with_selection_and_cursor(
            line,
            line_start,
            selection,
            cursor,
            base_style,
            prompt_focused,
            theme,
        ));
        line_start += segment.len();
    }
    if text.is_empty() || text.ends_with('\n') {
        lines.push(line_with_selection_and_cursor(
            "",
            text.len(),
            selection,
            cursor,
            base_style,
            prompt_focused,
            theme,
        ));
    }
    lines
}

fn line_with_selection_and_cursor(
    line: &str,
    line_start: usize,
    selection: Option<(usize, usize)>,
    cursor: Option<usize>,
    base_style: Style,
    prompt_focused: bool,
    theme: MissionControlTheme,
) -> Line<'static> {
    let line_end = line_start + line.len();
    let mut points = vec![line_start, line_end];
    if let Some((start, end)) = selection {
        points.push(start.clamp(line_start, line_end));
        points.push(end.clamp(line_start, line_end));
    }
    if let Some(cursor) = cursor {
        points.push(cursor.clamp(line_start, line_end));
    }
    points.sort_unstable();
    points.dedup();

    let mut spans = Vec::new();
    for window in points.windows(2) {
        let start = window[0];
        let end = window[1];
        if let Some(cursor) = cursor.filter(|cursor| *cursor == start) {
            let _ = cursor;
            spans.push(Span::styled(
                PROMPT_CURSOR_GLYPH.to_string(),
                theme.cursor(prompt_focused),
            ));
        }
        if start < end {
            let selected =
                selection.is_some_and(|(sel_start, sel_end)| start >= sel_start && end <= sel_end);
            spans.push(Span::styled(
                line[start - line_start..end - line_start].to_string(),
                if selected {
                    theme.selection()
                } else {
                    base_style
                },
            ));
        }
    }
    if cursor == Some(line_end) {
        spans.push(Span::styled(
            PROMPT_CURSOR_GLYPH.to_string(),
            theme.cursor(prompt_focused),
        ));
    }
    Line::from(spans)
}

fn prompt_block(theme: MissionControlTheme, active: bool, is_bash_mode: bool) -> Block<'static> {
    bordered_block()
        .border_style(if is_bash_mode {
            theme.bash_border(active)
        } else {
            theme.border(active)
        })
        .style(theme.app())
}

fn prompt_agent_title(
    state: &MissionControlState,
    is_bash_mode: bool,
    theme: MissionControlTheme,
) -> Line<'static> {
    let title_style = if is_bash_mode {
        theme.bash_title(state.is_prompt_focused())
    } else {
        theme.title(state.is_prompt_focused())
    };
    let accent_style = if is_bash_mode {
        theme.bash_accent(state.is_prompt_focused())
    } else {
        theme.muted(state.is_prompt_focused())
    };
    let prompt_label = if is_bash_mode {
        "Bash Mode "
    } else {
        "Prompt "
    };
    Line::from(vec![
        Span::styled(" ", title_style),
        Span::styled(prompt_label, title_style),
        hotkey_span_with_theme(theme, "[Alt-P]"),
        Span::styled(PADDED_INLINE_SEPARATOR, accent_style),
        hotkey_span_with_theme(theme, "[Shift-Tab]"),
        Span::styled(
            format!(" Agent: {}", state.selected_primary_agent_name()),
            theme.muted(state.is_prompt_focused()),
        ),
        Span::styled(" ", theme.muted(state.is_prompt_focused())),
    ])
}

fn prompt_status_title(
    state: &MissionControlState,
    is_bash_mode: bool,
    theme: MissionControlTheme,
) -> Line<'static> {
    if state.status.is_empty()
        && !state.running_prompt_cancelable()
        && state.pending_steering_count == 0
    {
        return Line::default();
    }

    let title_style = if is_bash_mode {
        theme.bash_title(state.is_prompt_focused())
    } else {
        theme.title(state.is_prompt_focused())
    };
    let mut spans = Vec::new();
    spans.push(Span::styled(" ", title_style));
    if state.pending_steering_count > 0 {
        spans.push(Span::styled(
            format!("{} steering queued", state.pending_steering_count),
            theme.muted(state.is_prompt_focused()),
        ));
        if !state.status.is_empty() || state.running_prompt_cancelable() {
            spans.push(Span::styled(PADDED_INLINE_SEPARATOR, title_style));
        }
    }
    if !state.status.is_empty() {
        spans.push(Span::styled(state.status.clone(), title_style));
    }
    if state.running_prompt_cancelable() {
        spans.push(Span::styled(" ", title_style));
        spans.push(hotkey_span_with_theme(theme, "[Alt-C]"));
        spans.push(Span::styled(" to cancel", title_style));
    }
    spans.push(Span::styled(" ", title_style));
    Line::from(spans)
}

#[cfg(test)]
fn prompt_metadata_title(state: &MissionControlState) -> Line<'static> {
    prompt_metadata_title_with_theme(state, state.theme)
}

fn prompt_metadata_title_with_theme(
    state: &MissionControlState,
    theme: MissionControlTheme,
) -> Line<'static> {
    let muted = theme.muted(state.is_prompt_focused());
    let context = state
        .context_usage
        .map(|usage| context_usage_label(usage.current_tokens, usage.max_tokens));
    let provider = state.provider.trim();
    let model = state.model.trim();
    let model_metadata = (!provider.is_empty() || !model.is_empty()).then(|| {
        if !provider.is_empty() && !model.is_empty() {
            format!("{provider}/{model}")
        } else {
            format!("{provider}{model}")
        }
    });
    let show_login = !state.provider_ready;

    if context.is_none() && !show_login && model_metadata.is_none() {
        return Line::default();
    }

    let mut spans = vec![Span::styled(" ", muted)];
    let mut has_content = false;
    if let Some(context) = context {
        spans.push(Span::styled(context, muted));
        has_content = true;
    }
    if show_login {
        if has_content {
            spans.push(Span::styled(PADDED_INLINE_SEPARATOR, muted));
        }
        spans.push(Span::styled("Use /login to add a provider", muted));
    } else if let Some(model_metadata) = model_metadata {
        if has_content {
            spans.push(Span::styled(PADDED_INLINE_SEPARATOR, muted));
        }
        if state.running_prompt.is_none() {
            spans.push(hotkey_span_with_theme(theme, "[Alt-M]"));
            spans.push(Span::styled(" ", muted));
        }
        if state.fast_mode_rainbow_active() {
            spans.extend(fast_mode_rainbow_spans(
                &model_metadata,
                state.fast_mode_rainbow_phase,
                muted,
                theme,
            ));
            spans.push(Span::styled(
                format!(" ({})", state.thinking_label()),
                muted,
            ));
        } else {
            let model_style = if state.fast_mode_effective {
                theme.fast_mode_label(state.color_enabled)
            } else {
                muted
            };
            spans.push(Span::styled(model_metadata, model_style));
            spans.push(Span::styled(
                format!(" ({})", state.thinking_label()),
                muted,
            ));
        }
        spans.push(Span::styled(" ", muted));
        spans.push(hotkey_span_with_theme(theme, "[Alt-T]"));
    }
    spans.push(Span::styled(" ", muted));
    Line::from(spans)
}

fn context_usage_label(current_tokens: usize, max_tokens: usize) -> String {
    let percent = current_tokens
        .saturating_mul(100)
        .checked_div(max_tokens)
        .map_or("--".to_string(), |percent| percent.to_string());
    format!("Ctx {:>3}%/{}", percent, compact_context_limit(max_tokens))
}

fn fast_mode_rainbow_spans(
    label: &str,
    phase: usize,
    muted: Style,
    theme: MissionControlTheme,
) -> Vec<Span<'static>> {
    let palette_len = theme.fast_mode_rainbow_len().max(1);
    label
        .graphemes(true)
        .enumerate()
        .map(|(index, grapheme)| {
            let color = theme.fast_mode_rainbow_color(phase.wrapping_add(index) % palette_len);
            Span::styled(grapheme.to_string(), muted.fg(color))
        })
        .collect()
}

fn compact_context_limit(tokens: usize) -> String {
    if tokens < 1_000 {
        return tokens.to_string();
    }
    format!("{}k", tokens.saturating_add(500) / 1_000)
}

pub(super) fn draw_autocomplete(
    frame: &mut Frame<'_>,
    terminal_area: Rect,
    prompt_area: Rect,
    state: &MissionControlState,
) {
    let Some(autocomplete) = &state.autocomplete else {
        return;
    };
    if autocomplete.candidates.is_empty() || terminal_area.width == 0 || terminal_area.height == 0 {
        return;
    }
    let theme = state.theme;

    let visible_count = autocomplete
        .candidates
        .len()
        .min(MAX_AUTOCOMPLETE_VISIBLE_ROWS);
    let popup_height = (visible_count as u16)
        .saturating_add(2)
        .min(terminal_area.height);
    if popup_height == 0 {
        return;
    }
    let min_width = 24;
    let popup_width = prompt_area.width.max(min_width).min(terminal_area.width);
    let x = prompt_area.x.min(
        terminal_area
            .x
            .saturating_add(terminal_area.width.saturating_sub(popup_width)),
    );
    let y = if prompt_area.y.saturating_sub(terminal_area.y) >= popup_height {
        prompt_area.y.saturating_sub(popup_height)
    } else {
        prompt_area.y.saturating_add(prompt_area.height).min(
            terminal_area
                .y
                .saturating_add(terminal_area.height.saturating_sub(popup_height)),
        )
    };
    let area = Rect::new(x, y, popup_width, popup_height);

    let selected = autocomplete
        .selected
        .min(autocomplete.candidates.len().saturating_sub(1));
    let start = selected.saturating_add(1).saturating_sub(visible_count);

    // ponytail: name column is sized to the widest visible candidate so long slash
    // commands (e.g. /prune-sessions) never overflow into the description. Gap of 2
    // keeps a visual separator even when a name hits the column edge.
    const AUTOCOMPLETE_NAME_GAP: usize = 2;
    let name_width = autocomplete
        .candidates
        .iter()
        .skip(start)
        .take(visible_count)
        .map(|candidate| UnicodeWidthStr::width(candidate.display().as_str()))
        .max()
        .unwrap_or(0);
    let name_field = name_width + AUTOCOMPLETE_NAME_GAP;

    let lines: Vec<Line<'_>> = autocomplete
        .candidates
        .iter()
        .enumerate()
        .skip(start)
        .take(visible_count)
        .map(|(index, candidate)| {
            let selected_style = index == selected;
            let base = if selected_style {
                theme.selection()
            } else {
                theme.panel_alt()
            };
            let name_style = if selected_style {
                theme.selection().add_modifier(Modifier::BOLD)
            } else {
                Style::new()
                    .fg(theme.text_accent())
                    .bg(theme.surface_panel_alt())
                    .add_modifier(Modifier::BOLD)
            };
            let description_style = if selected_style {
                theme.selection()
            } else {
                Style::new()
                    .fg(theme.text_muted())
                    .bg(theme.surface_panel_alt())
            };
            Line::from(vec![
                Span::styled(
                    format!("{:<width$}", candidate.display(), width = name_field),
                    name_style,
                ),
                Span::styled(candidate.description.clone(), description_style),
                Span::styled(" ", base),
            ])
        })
        .collect();

    frame.render_widget(Clear, area);
    let title = match autocomplete
        .candidates
        .first()
        .map(|candidate| candidate.kind)
    {
        Some(crate::tui::state::AutocompleteKind::FileTag) => "File tags",
        Some(crate::tui::state::AutocompleteKind::SkillTag) => "Skill tags",
        Some(crate::tui::state::AutocompleteKind::ContextInjection) => "Context tags",
        _ => "Slash commands",
    };
    let block = overlay_block_with_theme(theme, title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = render_overlay_fill_horizontal_with_theme(frame, inner, theme);
    frame.render_widget(Paragraph::new(lines).style(theme.panel_alt()), text_area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn rendered_prompt_buffer(state: &MissionControlState) -> ratatui::buffer::Buffer {
        let backend = TestBackend::new(80, 6);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| draw_prompt(frame, Rect::new(0, 0, 80, 6), state))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn contains_text(buffer: &ratatui::buffer::Buffer, needle: &str) -> bool {
        (0..buffer.area.height).any(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                .contains(needle)
        })
    }

    fn metadata_text(state: &MissionControlState) -> String {
        prompt_metadata_title(state)
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>()
    }

    fn context_usage(
        current_tokens: usize,
        max_tokens: usize,
    ) -> crate::tui::state::ContextUsageState {
        crate::tui::state::ContextUsageState {
            current_tokens,
            max_tokens,
            reasoning_tokens: None,
            source: crate::output::ContextUsageSource::ProviderExact,
            request_sequence: 1,
        }
    }

    fn rainbow_state(phase: usize) -> MissionControlState {
        MissionControlState {
            provider: "openai-codex".to_string(),
            model: "gpt-5.5".to_string(),
            provider_ready: true,
            color_enabled: true,
            fast_mode_enabled: true,
            fast_mode_effective: true,
            fast_mode_rainbow_phase: phase,
            ..Default::default()
        }
    }

    fn rainbow_colors(title: &Line<'static>) -> Vec<ratatui::style::Color> {
        title
            .spans
            .iter()
            .filter_map(|span| {
                span.style.fg.filter(|color| {
                    (0..MissionControlTheme::default().fast_mode_rainbow_len()).any(|index| {
                        MissionControlTheme::default().fast_mode_rainbow_color(index) == *color
                    })
                })
            })
            .collect()
    }

    #[test]
    fn prompt_bash_mode_border_turns_yellow_for_bang_input() {
        let state = MissionControlState {
            input: "!git status".to_string(),
            provider_ready: true,
            ..MissionControlState::default()
        };

        let buffer = rendered_prompt_buffer(&state);

        assert_eq!(
            buffer[(0, 0)].fg,
            MissionControlTheme::default().text_accent()
        );
        assert!(contains_text(&buffer, "Bash Mode"));
    }

    #[test]
    fn prompt_normal_border_stays_green_without_bang_input() {
        let state = MissionControlState {
            input: "git status".to_string(),
            provider_ready: true,
            ..MissionControlState::default()
        };

        let buffer = rendered_prompt_buffer(&state);

        assert_eq!(
            buffer[(0, 0)].fg,
            MissionControlTheme::default().text_accent()
        );
        assert!(contains_text(&buffer, "Prompt"));
        assert!(!contains_text(&buffer, "Bash Mode"));
    }
    #[test]
    fn prompt_metadata_provider_only_output_remains_unchanged() {
        let state = MissionControlState {
            provider: "openai-codex".to_string(),
            model: "gpt-5.5".to_string(),
            provider_ready: true,
            ..Default::default()
        };

        assert_eq!(
            metadata_text(&state),
            " [Alt-M] openai-codex/gpt-5.5 (default) [Alt-T] "
        );
    }

    #[test]
    fn prompt_metadata_keeps_context_and_login_assembly_without_dangling_separator() {
        let mut state = MissionControlState {
            context_usage: Some(context_usage(16_274, 272_000)),
            provider_ready: true,
            ..Default::default()
        };

        assert_eq!(metadata_text(&state), " Ctx   5%/272k ");

        state.provider_ready = false;
        assert_eq!(
            metadata_text(&state),
            " Ctx   5%/272k • Use /login to add a provider "
        );

        state.context_usage = None;
        assert_eq!(metadata_text(&state), " Use /login to add a provider ");
    }

    #[test]
    fn prompt_metadata_suppresses_alt_m_while_running() {
        let mut state = rainbow_state(0);
        state.start_running_prompt("inspect".to_string());

        let text = metadata_text(&state);
        assert!(!text.contains("[Alt-M]"));
        assert!(text.contains("openai-codex/gpt-5.5 (default) [Alt-T]"));
        assert!(state.fast_mode_rainbow_active());
    }

    #[test]
    fn prompt_metadata_uses_hotkey_styles_for_hotkeys_and_muted_for_context() {
        let state = MissionControlState {
            provider: "zai".to_string(),
            model: "glm-5.2".to_string(),
            provider_ready: true,
            context_usage: Some(context_usage(3_000, 100_000)),
            ..Default::default()
        };
        let title = prompt_metadata_title(&state);
        let muted = MissionControlTheme::default().muted(state.is_prompt_focused());

        for hotkey in ["[Alt-M]", "[Alt-T]"] {
            let span = title
                .spans
                .iter()
                .find(|span| span.content.as_ref() == hotkey)
                .expect("hotkey span");
            assert_eq!(span.style, crate::tui::render::hotkey_style());
        }
        let context = title
            .spans
            .iter()
            .find(|span| span.content.as_ref() == "Ctx   3%/100k")
            .expect("context span");
        assert_eq!(context.style, muted);
        let separator = title
            .spans
            .iter()
            .find(|span| span.content.as_ref() == PADDED_INLINE_SEPARATOR)
            .expect("metadata separator");
        assert_eq!(separator.style, muted);
    }

    #[test]
    fn context_usage_label_keeps_percent_width_and_rounds_limits() {
        assert_eq!(context_usage_label(3_000, 100_000), "Ctx   3%/100k");
        assert_eq!(context_usage_label(30_000, 100_000), "Ctx  30%/100k");
        assert_eq!(context_usage_label(100_000, 100_000), "Ctx 100%/100k");
        assert_eq!(context_usage_label(0, 0), "Ctx  --%/0");
        assert_eq!(context_usage_label(5_000, 272_600), "Ctx   1%/273k");
    }

    #[test]
    fn fast_mode_rainbow_phase_shifts_label_left_without_changing_text() {
        let phase_zero = rainbow_state(0);
        let phase_one = rainbow_state(1);
        let title_zero = prompt_metadata_title(&phase_zero);
        let title_one = prompt_metadata_title(&phase_one);
        let colors_zero = rainbow_colors(&title_zero);
        let colors_one = rainbow_colors(&title_one);
        assert_eq!(
            &colors_one[..colors_one.len().saturating_sub(1)],
            &colors_zero[1..],
        );
        assert_eq!(metadata_text(&phase_zero), metadata_text(&phase_one));
        assert_eq!(
            colors_zero.len(),
            "openai-codex/gpt-5.5".graphemes(true).count()
        );
    }

    #[test]
    fn fast_mode_rainbow_preserves_unicode_graphemes_and_surrounding_metadata() {
        let mut state = rainbow_state(2);
        state.provider = "e\u{301}".to_string();
        state.model = "👩‍💻".to_string();
        state.context_usage = Some(context_usage(3_000, 100_000));
        let title = prompt_metadata_title(&state);
        let label = "e\u{301}/👩‍💻";
        let rainbow = title
            .spans
            .iter()
            .filter(|span| {
                span.style.fg.is_some_and(|color| {
                    (0..MissionControlTheme::default().fast_mode_rainbow_len()).any(|index| {
                        MissionControlTheme::default().fast_mode_rainbow_color(index) == color
                    })
                })
            })
            .collect::<Vec<_>>();

        assert_eq!(rainbow.len(), label.graphemes(true).count());
        assert_eq!(
            rainbow
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>(),
            label
        );
        assert_eq!(
            metadata_text(&state),
            " Ctx   3%/100k • [Alt-M] e\u{301}/👩‍💻 (default) [Alt-T] "
        );
        let muted = MissionControlTheme::default().muted(state.is_prompt_focused());
        assert_eq!(
            title
                .spans
                .iter()
                .find(|span| span.content.as_ref() == PADDED_INLINE_SEPARATOR)
                .expect("metadata separator")
                .style,
            muted
        );
    }

    #[test]
    fn fast_mode_rainbow_render_is_deterministic_for_same_state_and_phase() {
        let state = rainbow_state(3);
        assert_eq!(prompt_metadata_title(&state), prompt_metadata_title(&state));
        assert_eq!(
            rendered_prompt_buffer(&state),
            rendered_prompt_buffer(&state)
        );
    }

    #[test]
    fn fast_mode_rainbow_colors_only_provider_model_label() {
        let mut state = rainbow_state(0);
        state.context_usage = Some(context_usage(3_000, 100_000));
        let title = prompt_metadata_title(&state);
        let muted = MissionControlTheme::default().muted(state.is_prompt_focused());
        for content in ["Ctx   3%/100k", PADDED_INLINE_SEPARATOR, " (default)"] {
            assert_eq!(
                title
                    .spans
                    .iter()
                    .find(|span| span.content.as_ref() == content)
                    .expect("muted metadata span")
                    .style,
                muted
            );
        }

        for hotkey in ["[Alt-M]", "[Alt-T]"] {
            assert_eq!(
                title
                    .spans
                    .iter()
                    .find(|span| span.content.as_ref() == hotkey)
                    .expect("hotkey")
                    .style,
                crate::tui::render::hotkey_style()
            );
        }
        assert!(
            title
                .spans
                .iter()
                .filter(|span| span.content.as_ref() == " ")
                .all(|span| span.style == muted)
        );
    }

    #[test]
    fn no_color_fast_mode_uses_accent_label_with_modifier_cue() {
        let mut state = rainbow_state(0);
        state.color_enabled = false;
        let title = prompt_metadata_title(&state);
        let label = title
            .spans
            .iter()
            .find(|span| span.content.as_ref() == "openai-codex/gpt-5.5")
            .expect("provider/model label");

        assert_eq!(label.style, state.theme.fast_mode_label(false));
        assert_eq!(label.style.fg, Some(state.theme.text_accent()));
        assert!(label.style.add_modifier.contains(Modifier::BOLD));
        assert!(label.style.add_modifier.contains(Modifier::UNDERLINED));
        assert_eq!(
            metadata_text(&state),
            " [Alt-M] openai-codex/gpt-5.5 (default) [Alt-T] "
        );
    }
}
