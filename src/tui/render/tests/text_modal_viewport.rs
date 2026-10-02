//! Visible-cell regressions against the former full-document ScrollView path.

use super::super::*;
use crate::tui::state::{
    PreviewMessage, SessionPickerRow, SessionPreview, SessionPreviewPartial, SessionPreviewState,
    SystemPromptCard, SystemPromptModalState,
};
use ratatui::{
    Terminal,
    backend::TestBackend,
    layout::Size,
    text::Line,
    widgets::{Block, Borders, Paragraph, Wrap},
};
use std::cell::RefCell;
use tui_scrollview::{ScrollView, ScrollViewState};

fn draw_reference(
    frame: &mut Frame<'_>,
    area: Rect,
    text: &str,
    scroll: &RefCell<ScrollViewState>,
    theme: MissionControlTheme,
) {
    let height = usize_to_u16_saturating(crate::tui::transcript::ratatui_wrapped_visual_rows(
        text,
        scroll_view_content_width(area).max(1),
    ));
    render_scroll_view_persistent_state_with_theme(
        frame,
        area,
        height,
        Paragraph::new(text.to_owned())
            .style(theme.pane())
            .wrap(Wrap { trim: false }),
        scroll,
        theme,
    );
}

fn draw_system_prompt_cards_reference(
    frame: &mut Frame<'_>,
    area: Rect,
    modal: &SystemPromptModalState,
    scroll: &RefCell<ScrollViewState>,
    theme: MissionControlTheme,
) {
    let width = scroll_view_content_width(area);
    if width == 0 {
        return;
    }
    let summary_rows = Paragraph::new(modal.content.as_str())
        .wrap(Wrap { trim: false })
        .line_count(width.max(1));
    let mut cards = Vec::with_capacity(modal.sections.len());
    let mut document_rows = summary_rows;
    for card in &modal.sections {
        let lines = std::iter::once(Line::from(card.title.as_str()))
            .chain(std::iter::once(Line::from(format!(
                "~{} tokens",
                card.tokens
            ))))
            .chain(std::iter::once(Line::default()))
            .chain(card.content.trim_matches('\n').split('\n').map(Line::from))
            .collect::<Vec<_>>();
        let text_rows = Paragraph::new(lines.clone())
            .wrap(Wrap { trim: false })
            .line_count(width.saturating_sub(4).max(1));
        let card_rows = text_rows.saturating_add(2);
        document_rows = document_rows.saturating_add(1);
        cards.push((document_rows, card_rows, lines));
        document_rows = document_rows.saturating_add(card_rows);
    }
    let height = usize_to_u16_saturating(document_rows).max(area.height);
    let mut view = ScrollView::new(Size::new(width, height));
    view.render_widget(
        Block::default().style(theme.app()),
        Rect::new(0, 0, width, height),
    );
    view.render_widget(
        Paragraph::new(modal.content.as_str())
            .style(theme.muted(false))
            .wrap(Wrap { trim: false }),
        Rect::new(0, 0, width, usize_to_u16_saturating(summary_rows)),
    );
    for (start, rows, lines) in cards {
        let card_area = Rect::new(
            0,
            usize_to_u16_saturating(start),
            width,
            usize_to_u16_saturating(rows),
        );
        view.render_widget(
            Block::default()
                .borders(Borders::ALL)
                .border_style(theme.border(false))
                .style(theme.app()),
            card_area,
        );
        if width > 4 {
            let mut lines = lines;
            lines[0].style = theme.title(true);
            lines[1].style = theme.accent(true);
            view.render_widget(
                Paragraph::new(lines)
                    .style(theme.pane())
                    .wrap(Wrap { trim: false }),
                Rect::new(
                    2,
                    usize_to_u16_saturating(start.saturating_add(1)),
                    width.saturating_sub(4).max(1),
                    usize_to_u16_saturating(rows.saturating_sub(2)),
                ),
            );
        }
    }
    let mut local_scroll = *scroll.borrow();
    render_prepared_scroll_view_with_theme(frame, area, view, &mut local_scroll, None, theme);
}

fn buffer_text(buffer: &ratatui::buffer::Buffer) -> String {
    (buffer.area.y..buffer.area.bottom())
        .map(|y| {
            (buffer.area.x..buffer.area.right())
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_modal_matches_reference(state: &MissionControlState, width: u16, height: u16) {
    let prompt_scroll = *state.scroll_views.system_prompt.borrow();
    let preview_scroll = *state.scroll_views.session_preview.borrow();
    let mut actual = Terminal::new(TestBackend::new(width, height)).unwrap();
    let mut expected = Terminal::new(TestBackend::new(width, height)).unwrap();
    actual
        .draw(|frame| {
            let area = frame.area();
            modals::draw_top_modal(frame, area, state);
        })
        .unwrap();
    expected
        .draw(|frame| {
            let area = frame.area();
            modals::draw_top_modal(frame, area, state);
            if let Some(prompt) = &state.modals.system_prompt_modal
                && let Some(text_area) = system_prompt_text_area(area)
            {
                if prompt.sections.is_empty() {
                    draw_reference(
                        frame,
                        text_area,
                        &prompt.content,
                        &state.scroll_views.system_prompt,
                        state.theme,
                    );
                } else {
                    draw_system_prompt_cards_reference(
                        frame,
                        text_area,
                        prompt,
                        &state.scroll_views.system_prompt,
                        state.theme,
                    );
                }
            } else if let Some(preview_area) = sessions_modal_preview_area(area) {
                draw_reference(
                    frame,
                    preview_area,
                    &state.session_picker_preview_text(),
                    &state.scroll_views.session_preview,
                    state.theme,
                );
            }
        })
        .unwrap();
    assert_eq!(actual.backend().buffer(), expected.backend().buffer());
    assert_eq!(*state.scroll_views.system_prompt.borrow(), prompt_scroll);
    assert_eq!(*state.scroll_views.session_preview.borrow(), preview_scroll);
}

fn large_text(label: &str) -> String {
    let mut text = String::new();
    for index in 0..400 {
        text.push_str(&format!(
            "{label}-{index:04}  keep   spaces\tand words 界 👩‍💻 e\u{301}\u{a0}together\r\n\
             \n    indented policy: abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ  \n"
        ));
    }
    text.push_str("Last message line\n\n");
    text
}

#[test]
fn system_prompt_source_cards_scroll_top_middle_end_home_replace_and_resize() {
    let mut state = MissionControlState::default();
    let long_source = (0..90)
        .map(|index| {
            format!(
                "policy-{index:03}: preserve   spaces and wrap abcdefghijklmnopqrstuvwxyz0123456789 界 👩‍💻 e\u{301}\n"
            )
        })
        .collect::<String>();
    state.show_system_prompt_sections(SystemPromptModalState {
        content: "~321 tokens / 4096 max (7%) · 2 sections\nEstimates include wrappers.".into(),
        sections: vec![
            SystemPromptCard {
                title: "Instructions · /repo/AGENTS.md".into(),
                content: format!("\n\n{long_source}"),
                tokens: 300,
            },
            SystemPromptCard {
                title: "Primary agent · Vérifier 界".into(),
                content: "\n\n<Your-Role Persona=Vérifier>\n最後の policy line with an extremely-long-unbroken-value-abcdefghijklmnopqrstuvwxyz0123456789\n</Your-Role>\n"
                    .into(),
                tokens: 21,
            },
        ],
    });
    let original_modal = state.modals.system_prompt_modal.clone();
    let area = system_prompt_text_area(Rect::new(0, 0, 120, 40)).unwrap();
    let width = scroll_view_content_width(area).max(1);

    assert_modal_matches_reference(&state, 120, 40);
    let top = render_system_prompt_text(&state, 120, 40);
    assert!(top.contains("Instructions · /repo/AGENTS.md"), "{top}");
    assert!(top.contains("~300 tokens"), "{top}");

    let middle =
        usize_to_u16_saturating(state.system_prompt_scroll_overflow(area.height, width) / 2);
    assert!(state.scroll_system_prompt_down_by(middle, area.height, width));
    assert_modal_matches_reference(&state, 120, 40);
    let middle_text = render_system_prompt_text(&state, 120, 40);
    assert!(middle_text.contains("policy-"), "{middle_text}");

    state
        .scroll_views
        .system_prompt
        .borrow_mut()
        .scroll_to_bottom();
    assert_modal_matches_reference(&state, 120, 40);
    let end = render_system_prompt_text(&state, 120, 40);
    assert!(end.contains("Primary agent · Vérifier 界"), "{end}");
    assert!(end.contains("~21 tokens"), "{end}");
    assert!(end.contains("policy line with an"), "{end}");
    assert!(end.contains("</Your-Role>"), "{end}");

    for (width, height) in [(78, 24), (160, 42), (30, 10), (12, 5), (4, 2), (120, 40)] {
        assert_modal_matches_reference(&state, width, height);
    }
    assert_eq!(state.modals.system_prompt_modal, original_modal);

    state
        .scroll_views
        .system_prompt
        .borrow_mut()
        .scroll_to_top();
    assert_modal_matches_reference(&state, 120, 40);
    let home = render_system_prompt_text(&state, 120, 40);
    assert!(home.contains("Instructions · /repo/AGENTS.md"), "{home}");

    state.show_system_prompt_sections(SystemPromptModalState {
        content: "replacement summary".into(),
        sections: vec![SystemPromptCard {
            title: "Replacement source".into(),
            content: "\nreplacement full text\n".into(),
            tokens: 4,
        }],
    });
    assert_eq!(state.scroll_offset(&state.scroll_views.system_prompt), 0);
    assert_modal_matches_reference(&state, 120, 40);
    let replacement = render_system_prompt_text(&state, 120, 40);
    assert!(replacement.contains("Replacement source"), "{replacement}");
    assert!(replacement.contains("~4 tokens"), "{replacement}");
    assert!(
        replacement.contains("replacement full text"),
        "{replacement}"
    );

    state.open_system_prompt_modal("plain loading/error path\r\n\n".into());
    assert_modal_matches_reference(&state, 120, 40);
}

fn render_system_prompt_text(state: &MissionControlState, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| modals::draw_top_modal(frame, frame.area(), state))
        .unwrap();
    buffer_text(terminal.backend().buffer())
}

#[test]
fn session_preview_top_middle_end_resize_and_reload_match_full_scroll_view() {
    let mut state = MissionControlState::default();
    state.open_session_picker(
        vec![SessionPickerRow {
            id: "saved-session".into(),
            label: "Saved session".into(),
            is_current: false,
            preview: None,
        }],
        10,
    );
    assert_modal_matches_reference(&state, 120, 40);
    assert!(state.set_session_preview(
        "saved-session",
        SessionPreviewState::Ready(SessionPreview {
            first: PreviewMessage {
                role: "user",
                text: large_text("request"),
            },
            most_recent: Some(PreviewMessage {
                role: "assistant",
                text: large_text("response"),
            }),
        }),
    ));
    assert!(state.session_picker_focus_next());
    let area = sessions_modal_preview_area(Rect::new(0, 0, 120, 40)).unwrap();
    let width = scroll_view_content_width(area).max(1);
    assert_modal_matches_reference(&state, 120, 40);
    let middle = usize_to_u16_saturating(
        state.session_picker_preview_scroll_overflow(area.height, width) / 2,
    );
    assert!(state.session_picker_preview_down_by(middle, area.height, width));
    assert_modal_matches_reference(&state, 120, 40);
    state
        .scroll_views
        .session_preview
        .borrow_mut()
        .scroll_to_bottom();
    assert_modal_matches_reference(&state, 120, 40);
    for (width, height) in [(100, 22), (80, 20), (160, 42), (12, 5), (120, 40)] {
        assert_modal_matches_reference(&state, width, height);
    }
    state
        .scroll_views
        .session_preview
        .borrow_mut()
        .scroll_to_top();
    assert_modal_matches_reference(&state, 120, 40);

    for preview in [
        SessionPreviewState::Partial(SessionPreviewPartial {
            first: Some(PreviewMessage {
                role: "user",
                text: "short replacement\n\n".into(),
            }),
            most_recent: None,
            reason: "message limit",
        }),
        SessionPreviewState::Empty,
        SessionPreviewState::Error("unavailable".into()),
    ] {
        assert!(state.set_session_preview("saved-session", preview));
        assert_modal_matches_reference(&state, 120, 40);
    }
}

fn assert_text_viewport_matches_reference(text: &str, area: Rect, offset: u16) {
    let scroll = RefCell::new(ScrollViewState::default());
    // Stale horizontal offsets must not shift a vertically wrapped text modal.
    scroll.borrow_mut().set_offset(Position::new(3, offset));
    let before = *scroll.borrow();
    let theme = MissionControlTheme::default();
    let mut actual = Terminal::new(TestBackend::new(20, 10)).unwrap();
    let mut expected = Terminal::new(TestBackend::new(20, 10)).unwrap();
    let background = "underlying content  \n".repeat(10);
    actual
        .draw(|frame| {
            frame.render_widget(Paragraph::new(background.as_str()), frame.area());
            render_text_scroll_view_with_theme(frame, area, text, &scroll, theme);
        })
        .unwrap();
    expected
        .draw(|frame| {
            frame.render_widget(Paragraph::new(background.as_str()), frame.area());
            draw_reference(frame, area, text, &scroll, theme);
        })
        .unwrap();
    assert_eq!(actual.backend().buffer(), expected.backend().buffer());
    assert_eq!(*scroll.borrow(), before);
}

#[test]
fn text_modal_tiny_viewports_preserve_empty_lines_unicode_and_background() {
    for text in [
        "",
        "\n",
        "\n\n",
        "line\n",
        "line\n\n",
        "\r\nline\r\n\n",
        "   \t\r\n",
        "界 👩‍💻 e\u{301}  one\u{a0}two\u{200b}three\nend\n",
        "abcdefghijklmnopqrstuvwxyz0123456789",
    ] {
        for (width, height) in [(0, 4), (8, 0), (1, 1), (1, 4), (2, 4), (3, 1), (9, 5)] {
            for offset in [0, 1, u16::MAX] {
                assert_text_viewport_matches_reference(
                    text,
                    Rect::new(2, 1, width, height),
                    offset,
                );
            }
        }
    }
}

#[test]
fn text_modal_end_preserves_u16_document_height_clamp() {
    let mut text = "x\n".repeat(usize::from(u16::MAX) + 10);
    text.push_str("beyond the existing height limit");
    assert_text_viewport_matches_reference(&text, Rect::new(2, 1, 3, 4), u16::MAX);
}

#[test]
#[ignore = "manual modal scrolling workload, not physical terminal latency; run with --release --ignored --nocapture"]
fn text_modal_large_document_workload() {
    let text = large_text("system-prompt").repeat(4);
    let scroll = RefCell::new(ScrollViewState::default());
    let theme = MissionControlTheme::default();
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    let mut viewport_times = Vec::new();
    let mut reference_times = Vec::new();
    for offset in [0, 100, u16::MAX].into_iter().cycle().take(21) {
        scroll.borrow_mut().set_offset(Position::new(0, offset));
        let start = std::time::Instant::now();
        terminal
            .draw(|frame| {
                render_text_scroll_view_with_theme(frame, frame.area(), &text, &scroll, theme);
            })
            .unwrap();
        viewport_times.push(start.elapsed().as_micros());
        let start = std::time::Instant::now();
        terminal
            .draw(|frame| {
                draw_reference(frame, frame.area(), &text, &scroll, theme);
            })
            .unwrap();
        reference_times.push(start.elapsed().as_micros());
    }
    viewport_times.sort_unstable();
    reference_times.sort_unstable();
    eprintln!(
        "text_modal_large_document frames=21 viewport_median_us={} full_reference_median_us={} width=120 height=40 physical_terminal=false",
        viewport_times[10], reference_times[10],
    );
}
