use super::prompt_metadata_title_with_theme;
use crate::{output::NormalizedUsageSnapshot, tui::state::MissionControlState};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::Paragraph,
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub(super) fn draw_prompt_footer(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    if area.width <= 2 || area.height < 2 {
        return;
    }
    let available = usize::from(area.width - 2);
    let full_left = footer_text(state, true);
    let full_right = prompt_metadata_title_with_theme(state, state.theme);
    let full_footer_fits = full_left.width() + full_right.width() < available;
    let right = if full_footer_fits {
        full_right
    } else {
        compact_model_metadata(state)
    };
    // Independent rectangles prevent Ratatui's opposing block titles from colliding.
    let right_width = if full_footer_fits {
        right.width()
    } else {
        right.width().min(available / 2)
    };
    let left_width = available.saturating_sub(right_width + usize::from(right_width > 0));
    let left = if full_left.width() <= left_width {
        full_left
    } else {
        footer_text(state, false)
    };
    let y = area.bottom() - 1;
    frame.render_widget(
        Paragraph::new(truncate_line(left, left_width)),
        Rect::new(area.x + 1, y, left_width as u16, 1),
    );
    frame.render_widget(
        Paragraph::new(truncate_line(right, right_width)).right_aligned(),
        Rect::new(
            area.right() - 1 - right_width as u16,
            y,
            right_width as u16,
            1,
        ),
    );
}

fn compact_model_metadata(state: &MissionControlState) -> Line<'static> {
    let muted = state.theme.muted(state.is_prompt_focused());
    if !state.provider_ready {
        return Line::styled(" /login ", muted);
    }
    let model = if state.model.trim().is_empty() {
        &state.provider
    } else {
        &state.model
    };
    if model.trim().is_empty() {
        return Line::default();
    }
    let mut spans = vec![Span::styled(" ", muted)];
    if state.running_prompt.is_none() {
        spans.push(super::hotkey_span_with_theme(state.theme, "[Alt-M]"));
        spans.push(Span::styled(" ", muted));
    }
    if state.fast_mode_rainbow_active() {
        spans.extend(super::fast_mode_rainbow_spans(
            model.trim(),
            state.fast_mode_rainbow_phase,
            muted,
            state.theme,
        ));
    } else {
        let style = if state.fast_mode_effective {
            state.theme.fast_mode_label(state.color_enabled)
        } else {
            muted
        };
        spans.push(Span::styled(model.trim().to_string(), style));
    }
    spans.push(Span::styled(" ", muted));
    Line::from(spans)
}

fn footer_text(state: &MissionControlState, show_bar: bool) -> Line<'static> {
    let session = session_usage_label(
        state.session_usage_totals(),
        state.session_usage_is_complete(),
    );
    let auto = &state.auto_compaction;
    let policy = state
        .context_usage
        .and_then(|usage| crate::agent::runner::auto_compaction_policy(auto, usage.max_tokens));
    let auto_label = auto_compaction_label(auto, state.context_usage.map(|usage| usage.max_tokens));
    let context = state.context_usage.map_or_else(
        || "—%/—".to_string(),
        |usage| {
            let label = context_usage_label(usage.current_tokens, usage.max_tokens);
            if show_bar {
                format!(
                    "{} {label}",
                    context_bar(
                        usage.current_tokens,
                        usage.max_tokens,
                        policy.as_ref().map(|(tokens, _)| *tokens)
                    )
                )
            } else {
                label
            }
        },
    );
    Line::styled(
        format!(" {session} · {context} · {auto_label} "),
        state.theme.muted(state.is_prompt_focused()),
    )
}

fn auto_compaction_label(
    auto: &crate::config::AutoCompactionSettings,
    max_tokens: Option<usize>,
) -> String {
    if !auto.enabled {
        return "Auto off".to_string();
    }
    let threshold = match (auto.threshold_percent, auto.threshold_tokens, max_tokens) {
        (Some(percent), Some(tokens), Some(max_tokens)) => {
            let percent_tokens = (max_tokens as u128 * u128::from(percent)).div_ceil(100);
            if u128::from(tokens) < percent_tokens {
                format!("{} tokens", compact_tokens(tokens))
            } else {
                format!("{percent}%")
            }
        }
        (Some(percent), None, _) => format!("{percent}%"),
        (None, Some(tokens), _) => format!("{} tokens", compact_tokens(tokens)),
        _ => match auto.threshold_display() {
            Some(threshold) => threshold,
            None => return "Auto off".to_string(),
        },
    };
    format!("Auto at {threshold}")
}

fn session_usage_label(usage: NormalizedUsageSnapshot, complete: bool) -> String {
    let cache = if complete && usage.cache_known && usage.effective_input > 0 {
        format!(
            "{}%",
            (u128::from(usage.cache_read) * 100 / u128::from(usage.effective_input)).min(100)
        )
    } else {
        "—".to_string()
    };
    let qualifier = if complete { "" } else { " (partial)" };
    format!(
        "Session{qualifier}: {}(in)|{}(out)|{cache}(cache)",
        compact_tokens(usage.effective_input),
        compact_tokens(usage.output)
    )
}

fn compact_tokens(tokens: u64) -> String {
    if tokens < 1_000 {
        tokens.to_string()
    } else {
        format!("{}k", (u128::from(tokens) + 500) / 1_000)
    }
}

fn context_usage_label(current_tokens: usize, max_tokens: usize) -> String {
    let percent = if max_tokens == 0 {
        "—".to_string()
    } else {
        ((current_tokens as u128) * 100 / max_tokens as u128).to_string()
    };
    format!("{percent}%/{}", compact_tokens(max_tokens as u64))
}

fn context_bar(current_tokens: usize, max_tokens: usize, threshold: Option<usize>) -> String {
    const CELLS: usize = 10;
    let filled = if max_tokens == 0 {
        0
    } else {
        ((current_tokens as u128 * CELLS as u128 / max_tokens as u128).min(CELLS as u128)) as usize
    };
    let marker = threshold.filter(|_| max_tokens > 0).map(|tokens| {
        ((tokens as u128 * CELLS as u128 / max_tokens as u128).min((CELLS - 1) as u128)) as usize
    });
    let mut bar = String::from("[");
    for index in 0..CELLS {
        bar.push(if marker == Some(index) {
            '|'
        } else if index < filled {
            '#'
        } else {
            '.'
        });
    }
    bar.push(']');
    bar
}

fn truncate_line(line: Line<'static>, width: usize) -> Line<'static> {
    if line.width() <= width {
        return line;
    }
    if width == 0 {
        return Line::default();
    }
    let mut remaining = width - 1;
    let mut spans = Vec::new();
    'spans: for span in line.spans {
        let mut text = String::new();
        for grapheme in span.content.graphemes(true) {
            let cells = grapheme.width();
            if cells > remaining {
                spans.push(Span::styled(text, span.style));
                break 'spans;
            }
            text.push_str(grapheme);
            remaining -= cells;
        }
        spans.push(Span::styled(text, span.style));
    }
    spans.push(Span::raw("…"));
    Line::from(spans).style(line.style)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn footer_state() -> MissionControlState {
        MissionControlState {
            provider_ready: true,
            provider: "provider".to_string(),
            model: "model".to_string(),
            context_usage: Some(crate::tui::state::ContextUsageState {
                current_tokens: 124_000,
                max_tokens: 200_000,
                reasoning_tokens: None,
                source: crate::output::ContextUsageSource::ProviderExact,
                request_sequence: 1,
            }),
            auto_compaction: crate::config::AutoCompactionSettings {
                enabled: true,
                threshold_percent: Some(80),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn footer_row(width: u16, state: &MissionControlState) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, 6)).unwrap();
        terminal
            .draw(|frame| super::super::draw_prompt(frame, frame.area(), state))
            .unwrap();
        (0..width)
            .map(|x| terminal.backend().buffer()[(x, 5)].symbol())
            .collect()
    }

    #[test]
    fn wide_footer_places_usage_and_full_context_left_of_model_metadata() {
        let row = footer_row(160, &footer_state());
        assert!(
            row.contains(" Session: 0(in)|0(out)|—(cache) · [######..|.] 62%/200k · Auto at 80% "),
            "{row}"
        );
        assert!(
            row.contains(" [Alt-M] provider/model [Alt-T] (default) • Fast: Off "),
            "{row}"
        );
        assert!(row.find("Auto at 80%").unwrap() < row.find("[Alt-M]").unwrap());
        assert!(!row.contains("Prompt [Alt-P]"));
    }

    #[test]
    fn narrow_footer_reserves_model_space_and_clips_without_overlap() {
        let state = footer_state();
        let row = footer_row(80, &state);
        assert!(
            row.contains("Session: 0(in)|0(out)|—(cache) · 62%/200k · Auto at 80%"),
            "{row}"
        );
        assert!(row.ends_with(" [Alt-M] model ┘"), "{row}");
        for width in [0, 1, 2, 3, 12, 20, 40, 60] {
            let row = footer_row(width, &state);
            assert_eq!(row.width(), usize::from(width));
            if width >= 3 {
                assert!(row.ends_with('┘'), "{width}: {row}");
            }
        }
        let row = footer_row(40, &state);
        assert!(row.contains('…'), "{row}");
        assert!(row.ends_with(" [Alt-M] model ┘"), "{row}");
    }

    #[test]
    fn cache_share_uses_effective_input_and_unknown_is_not_zero() {
        let mut usage = NormalizedUsageSnapshot {
            effective_input: 123_000,
            output: 18_000,
            cache_read: 93_480,
            cache_known: true,
        };
        assert_eq!(
            session_usage_label(usage, true),
            "Session: 123k(in)|18k(out)|76%(cache)"
        );
        assert_eq!(
            session_usage_label(usage, false),
            "Session (partial): 123k(in)|18k(out)|—(cache)"
        );
        usage.cache_known = false;
        assert_eq!(
            session_usage_label(usage, true),
            "Session: 123k(in)|18k(out)|—(cache)"
        );
        usage.cache_known = true;
        usage.cache_read = 0;
        assert!(session_usage_label(usage, true).ends_with("0%(cache)"));
        usage.effective_input = 0;
        assert!(session_usage_label(usage, true).ends_with("—(cache)"));
    }

    #[test]
    fn bar_retains_configured_marker_before_at_and_after_threshold() {
        assert_eq!(context_bar(124_000, 200_000, Some(160_000)), "[######..|.]");
        assert_eq!(context_bar(160_000, 200_000, Some(160_000)), "[########|.]");
        assert_eq!(context_bar(180_000, 200_000, Some(160_000)), "[########|.]");
        assert_eq!(context_bar(240_000, 200_000, Some(160_000)), "[########|#]");
        assert_eq!(context_usage_label(240_000, 200_000), "120%/200k");
        assert_eq!(context_bar(0, 200_000, Some(200_000)), "[.........|]");
        assert_eq!(context_bar(0, 200_000, Some(0)), "[|.........]");
        assert_eq!(context_bar(0, 0, Some(0)), "[..........]");
        assert_eq!(context_usage_label(0, 0), "—%/0");
    }

    #[test]
    fn auto_label_and_marker_choose_earliest_configured_threshold() {
        let mut state = footer_state();
        state.auto_compaction.threshold_tokens = Some(100_000);
        let text = footer_text(&state, true).to_string();
        assert!(
            text.contains("[#####|....] 62%/200k · Auto at 100k tokens"),
            "{text}"
        );
        state.auto_compaction.threshold_tokens = Some(180_000);
        let text = footer_text(&state, true).to_string();
        assert!(
            text.contains("[######..|.] 62%/200k · Auto at 80%"),
            "{text}"
        );
        state.auto_compaction.enabled = false;
        let text = footer_text(&state, true).to_string();
        assert!(text.contains("[######....] 62%/200k · Auto off"), "{text}");
        let auto = crate::config::AutoCompactionSettings {
            enabled: true,
            threshold_percent: Some(50),
            threshold_tokens: Some(501),
            ..Default::default()
        };
        assert_eq!(auto_compaction_label(&auto, Some(1001)), "Auto at 50%");
    }

    #[test]
    fn clipping_preserves_unicode_cell_boundaries() {
        let clipped = truncate_line(Line::from("ab界cd"), 4);
        assert_eq!(clipped.to_string(), "ab…");
        assert!(clipped.width() <= 4);
    }
}
