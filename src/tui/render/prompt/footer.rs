use crate::tui::{
    state::MissionControlState,
    usage_format::{USAGE_SEPARATOR, compact_tokens, usage_metric_spans},
};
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
    let right = super::super::header::version_title(state);
    // Independent rectangles prevent opposing border labels from colliding.
    let right_width = right.width().min(available / 2);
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

fn footer_text(state: &MissionControlState, show_bar: bool) -> Line<'static> {
    let visibility = &state.prompt_visibility;
    let muted = state.theme.muted(state.is_prompt_focused());
    let mut groups = Vec::new();
    if visibility.session_time {
        let elapsed = state
            .session_active_time
            .elapsed(std::time::Instant::now())
            .as_secs();
        groups.push(vec![Span::styled(
            format!("Session: {}m{:02}s", elapsed / 60, elapsed % 60),
            muted,
        )]);
    }
    let mut session = Vec::new();
    for (visible, field) in [
        visibility.tokens_in,
        visibility.tokens_out,
        visibility.token_cache,
    ]
    .into_iter()
    .zip(usage_metric_spans(
        state.session_usage_totals(),
        state.session_cache_percent(),
        muted,
        state.theme,
    )) {
        if visible {
            if !session.is_empty() {
                session.push(Span::styled(USAGE_SEPARATOR, muted));
            }
            session.push(field);
        }
    }
    if !session.is_empty() {
        groups.push(session);
    }
    let usage = state.context_usage;
    let auto = &state.compaction_settings.auto;
    if visibility.current_context {
        let context = usage.map_or_else(
            || "—%".to_string(),
            |usage| context_usage_label(usage.current_tokens, usage.max_tokens),
        );
        let mut context_spans = vec![
            Span::styled("Current Ctx: ", muted),
            Span::styled(context, muted.fg(state.theme.text_status())),
            Span::styled(" ", muted),
        ];
        if show_bar {
            let policy = usage
                .filter(|_| visibility.compact_notification)
                .and_then(|usage| {
                    crate::agent::runner::auto_compaction_policy(auto, usage.max_tokens)
                });
            let bar = context_bar(
                usage.map_or(0, |usage| usage.current_tokens),
                usage.map_or(0, |usage| usage.max_tokens),
                policy.as_ref().map(|(tokens, _)| *tokens),
            );
            context_spans.push(Span::styled(bar, muted.fg(state.theme.text_accent())));
            context_spans.push(Span::styled(" ", muted));
        }
        let total = usage.map_or_else(
            || "—".to_string(),
            |usage| compact_tokens(usage.max_tokens as u64),
        );
        context_spans.push(Span::styled(total, muted.fg(state.theme.text_status())));
        groups.push(context_spans);
    }
    if visibility.compact_notification {
        groups.push(vec![Span::styled(
            auto_compaction_label(auto, usage.map(|usage| usage.max_tokens)),
            muted.fg(state.theme.text_command()),
        )]);
    }
    let mut spans = Vec::new();
    for group in groups {
        spans.push(Span::styled(
            if spans.is_empty() { " " } else { " • " },
            muted,
        ));
        spans.extend(group);
    }
    if !spans.is_empty() {
        spans.push(Span::styled(" ", muted));
    }
    Line::from(spans)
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
    format!("Compact at {threshold}")
}

fn context_usage_label(current_tokens: usize, max_tokens: usize) -> String {
    let percent = if max_tokens == 0 {
        "—".to_string()
    } else if current_tokens > 0 && (current_tokens as u128 * 100) < max_tokens as u128 {
        "<1".to_string()
    } else {
        ((current_tokens as u128 * 100 / max_tokens as u128).min(999)).to_string()
    };
    format!("{percent}%")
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

pub(super) fn truncate_line(line: Line<'static>, width: usize) -> Line<'static> {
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
