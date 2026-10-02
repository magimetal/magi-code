use super::*;

use ratatui::Terminal;

#[test]
fn header_panel_controls_and_borders_follow_focus() {
    use crate::tui::state::ModalKind;
    let mut state = MissionControlState::default();
    let modals = [
        ModalKind::Workspaces,
        ModalKind::ActivityTree,
        ModalKind::SessionFiles,
        ModalKind::Summary,
    ];
    for modal in modals {
        state.focus_header_modal(modal);
    }
    let area = Rect::new(0, 0, 180, 42);
    let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
    for pinned in [false, true] {
        state.modals.header_modals_pinned = pinned;
        for focus in [
            None,
            Some(ModalKind::Workspaces),
            Some(ModalKind::Summary),
            Some(ModalKind::ActivityTree),
            Some(ModalKind::SessionFiles),
        ] {
            state.focus_transcript();
            if let Some(modal) = focus {
                state.focus_header_modal(modal);
            }
            terminal.draw(|frame| draw(frame, &state)).unwrap();
            let buffer = terminal.backend().buffer();
            let layout = layout_for(area, &state);
            assert_eq!(
                Some(buffer[(layout.transcript.x, layout.transcript.y)].fg),
                state.theme.border(focus.is_none()).fg,
            );
            assert_eq!(
                Some(buffer[(layout.transcript.x + 1, layout.transcript.y)].fg),
                state.theme.title(focus.is_none()).fg,
            );
            for (index, modal) in modals.into_iter().enumerate() {
                let panel = layout.header_modal_area(modal).unwrap();
                let focused = focus == Some(modal);
                let top = rendered_text_in_area(buffer, Rect { height: 1, ..panel });
                let bottom = rendered_text_in_area(
                    buffer,
                    Rect::new(panel.x, panel.bottom() - 1, panel.width, 1),
                );
                assert_eq!(
                    Some(buffer[(panel.x, panel.y)].fg),
                    state.theme.border(focused).fg
                );
                assert_eq!(
                    Some(buffer[(panel.x + 1, panel.y)].fg),
                    state.theme.title(focused).fg,
                );
                assert!(!top.contains("[Esc]"), "{top}");
                assert_eq!(bottom.contains("[Esc]"), focused && !pinned, "{bottom}");
                assert!(top.contains(&format!("[Alt-{}] Hide", index + 1)), "{top}");
                assert_eq!(bottom.contains('['), focused, "{bottom}");
                assert!(!bottom.contains("[Alt-"), "{bottom}");
                let close = header_modal_close_control_area(panel, modal).unwrap();
                let control = rendered_text_in_area(buffer, close);
                assert!(control.contains("[X]"), "{control}");
                assert!(control.contains("Hide"));
            }
            for toggle in header_toggle_areas(layout.header, &state)
                .into_iter()
                .flatten()
                .chain(header_pin_toggle_area(layout.header, &state))
            {
                assert_eq!(
                    buffer[(toggle.right() - 1, toggle.y)].bg,
                    buffer[(toggle.right() - 2, toggle.y)].bg
                );
            }
        }
    }
    state.open_system_prompt_modal("dialog".into());
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let layout = layout_for(area, &state);
    for modal in modals {
        let panel = layout.header_modal_area(modal).unwrap();
        assert_eq!(
            Some(terminal.backend().buffer()[(panel.right() - 1, panel.y)].fg),
            state.theme.border(false).fg
        );
    }
}

#[test]
fn pinned_column_reserves_transcript_space_and_hides_on_changes() {
    use crate::tui::state::ModalKind;
    let mut state = MissionControlState::default();
    state.summary.entries = vec!["pinned-summary-content".into()];
    for modal in [
        ModalKind::SessionFiles,
        ModalKind::Summary,
        ModalKind::ActivityTree,
    ] {
        state.focus_header_modal(modal);
    }
    let order = state.modals.header_modals.clone();
    for (width, height) in [(120, 40), (60, 25), (26, 12), (3, 9), (1, 4), (0, 0)] {
        let area = Rect::new(3, 2, width, height);
        let mut terminal = Terminal::new(TestBackend::new(area.right(), area.bottom())).unwrap();
        state.select_right_column_tab(RightColumnTab::Activity);
        let overlay = layout_for(area, &state);
        state.toggle_header_modals_pinned();
        let pinned = layout_for(area, &state);
        assert_eq!(pinned.prompt, overlay.prompt);
        assert_eq!(pinned.header, overlay.header);
        assert_eq!(pinned.right_column_rail, overlay.right_column_rail);
        assert!(pinned.transcript.width >= overlay.transcript.width.div_ceil(2));
        let column_width = overlay.transcript.width - pinned.transcript.width;
        for &modal in &order {
            if let Some(panel) = pinned.header_modal_area(modal) {
                assert_eq!(panel.x, pinned.transcript.right());
                assert_eq!(panel.width, column_width);
                assert_eq!(panel.right(), overlay.transcript.right());
            }
        }
        terminal
            .draw(|frame| draw_in_area(frame, area, &state))
            .unwrap();
        if width == 120 {
            assert!(
                rendered_text_in_area(terminal.backend().buffer(), pinned.summary.unwrap())
                    .contains("pinned-summary-content")
            );
            assert!(
                rendered_text_in_area(terminal.backend().buffer(), pinned.transcript)
                    .contains("MAGI CODE")
            );
        }
        state.select_right_column_tab(RightColumnTab::Diff);
        let changes = layout_for(area, &state);
        assert_eq!(changes.transcript, overlay.transcript);
        assert!(
            changes.summary.is_none()
                && changes.detail.is_none()
                && changes.activity_tree.is_none()
        );
        terminal
            .draw(|frame| draw_in_area(frame, area, &state))
            .unwrap();
        assert!(
            !rendered_text_in_area(terminal.backend().buffer(), area)
                .contains("pinned-summary-content")
        );
        state.select_right_column_tab(RightColumnTab::Activity);
        assert_eq!(layout_for(area, &state), pinned);
        state.toggle_header_modals_pinned();
        assert_eq!(layout_for(area, &state), overlay);
        assert_eq!(state.modals.header_modals, order);
    }
    state.toggle_header_modals_pinned();
    let area = Rect::new(0, 0, 120, 40);
    let pinned_width = layout_for(area, &state).transcript.width;
    state.toggle_summary_modal();
    state.toggle_session_files_modal();
    state.toggle_activity_tree_modal();
    assert!(!state.modals.header_modals_pinned);
    assert!(layout_for(area, &state).transcript.width > pinned_width);
}

#[test]
fn stacked_header_modals_share_height_in_opening_order_after_resize() {
    use crate::tui::state::ModalKind;
    let kinds = [
        ModalKind::Summary,
        ModalKind::ActivityTree,
        ModalKind::SessionFiles,
    ];
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let mut state = MissionControlState::default();
        state.summary.entries = vec!["stack-summary".into()];
        state.session_files.record(
            "read",
            true,
            &serde_json::json!({"path":"stack-file.rs"}),
            &[],
        );
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("stack-tree"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Success,
            metadata: ActivityMetadata::new("stack-tree"),
        });
        for index in order {
            state.focus_header_modal(kinds[index]);
        }
        for tab in [RightColumnTab::Activity, RightColumnTab::Diff] {
            state.select_right_column_tab(tab);
            for (width, height) in [
                (120, 40),
                (80, 25),
                (26, 15),
                (3, 9),
                (26, 8),
                (26, 7),
                (1, 4),
                (0, 0),
            ] {
                let area = Rect::new(3, 2, width, height);
                let layout = layout_for(area, &state);
                let mut terminal =
                    Terminal::new(TestBackend::new(area.right(), area.bottom())).unwrap();
                terminal
                    .draw(|frame| draw_in_area(frame, area, &state))
                    .unwrap();
                let mut bottom = layout.header.bottom();
                let mut heights = Vec::new();
                for index in order {
                    if let Some(panel) = layout.header_modal_area(kinds[index]) {
                        assert_eq!(panel.y, bottom);
                        assert_eq!(panel.right(), layout.transcript.right());
                        assert!(panel.bottom() <= layout.prompt.y);
                        assert_eq!(layout.header_modal_at(panel.x, panel.y), Some(kinds[index]));
                        heights.push(panel.height);
                        bottom = panel.bottom();
                        if width == 120 {
                            let content = rendered_text_in_area(terminal.backend().buffer(), panel);
                            assert!(
                                content.contains(
                                    ["stack-summary", "stack-tree", "stack-file.rs"][index]
                                ),
                                "{content}"
                            );
                            assert!(content.contains("[X]"), "{content}");
                        }
                    } else {
                        heights.push(0);
                    }
                }
                assert!(heights.iter().max().unwrap() - heights.iter().min().unwrap() <= 1);
                if width > 0 {
                    assert_eq!(bottom, layout.prompt.y);
                }
            }
        }
    }
}

#[test]
fn summary_toggle_overlays_right_panel_without_resizing_body() {
    let area = Rect::new(0, 0, 100, 40);
    for tab in [RightColumnTab::Activity, RightColumnTab::Diff] {
        let mut state = MissionControlState {
            right_column_tab: tab,
            ..Default::default()
        };
        let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let before = terminal.backend().buffer().clone();
        let layout = layout_for(area, &state);
        assert!(find_text(&before, "[ ] Summary").is_some());
        state.toggle_summary_modal();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let summary = layout_for(area, &state).summary.unwrap();
        assert_eq!(summary.y, layout.header.bottom());
        assert_eq!(summary.bottom(), layout.prompt.y);
        assert_eq!(summary.right(), layout.right_column_rail.unwrap().x);
        assert!(find_text(buffer, "[•] Summary").is_some());
        assert!(find_text_in_area(buffer, summary, "No summary yet.").is_some());
        assert!(find_text_in_area(buffer, summary, "[Alt-4] Hide").is_some());
        assert_eq!(buffer[(summary.x, summary.y)].symbol(), "┌");
        state.toggle_summary_modal();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        assert_eq!(terminal.backend().buffer(), &before);
    }
}
#[test]
fn modal_helpers_use_shared_centered_geometry() {
    let area = Rect::new(0, 0, 100, 30);

    assert_eq!(
        modal_rect(area, SYSTEM_PROMPT_MODAL),
        Some(Rect::new(10, 3, 80, 24))
    );
    assert_eq!(
        system_prompt_text_area(area),
        Some(Rect::new(12, 5, 76, 20))
    );
    assert_eq!(
        sessions_modal_list_area(area),
        Some(Rect::new(13, 6, 24, 18))
    );
    assert_eq!(
        sessions_modal_preview_area(area),
        Some(Rect::new(40, 6, 47, 18))
    );
    assert_eq!(
        model_picker_list_area(area, true),
        Some(Rect::new(22, 10, 56, 12))
    );
    assert_eq!(modal_rect(Rect::new(0, 0, 10, 4), PICKER_MODAL), None);
}

#[test]
fn logout_confirmation_action_row_tracks_complete_target_geometry() {
    let label = "OpenAI Codex";
    let provider_id = "openai-codex";
    assert_eq!(
        logout_confirmation_action_row_area(Rect::new(0, 0, 11, 4), label, provider_id),
        None
    );
    assert_eq!(
        logout_confirmation_action_row_area(Rect::new(0, 0, 12, 7), label, provider_id),
        None
    );
    assert_eq!(
        logout_confirmation_action_row_area(Rect::new(0, 0, 89, 7), label, provider_id),
        None
    );
    assert_eq!(
        logout_confirmation_action_row_area(Rect::new(0, 0, 90, 20), label, provider_id),
        Some(Rect::new(19, 12, 52, 1))
    );
    assert_eq!(
        logout_confirmation_action_row_area(
            Rect::new(0, 0, 90, 7),
            "A very long provider label that wraps",
            "a-provider-id-that-also-wraps",
        ),
        None
    );
}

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
    assert!(rendered.contains(&format!("MAGI-CODE v{}", env!("CARGO_PKG_VERSION"))));
    assert!(!rendered.contains("bash preview"));
    assert!(!rendered.contains("Header"));
    assert!(!rendered.contains("Mission Control"));
    assert!(rendered.contains("Session:"));
    assert!(rendered.contains("[ ] Summary"));
    assert!(rendered.contains("[Shift-Tab] Cycle Tabs"));
    assert!(rendered.contains("[ ] Activities"));
    assert!(!rendered.contains("hide right column"));
    assert!(rendered.contains("[ ] Files"));
    assert!(rendered.contains("Session: 0m00s •    0(in)"));
    assert!(!rendered.contains("Prompt [Alt-P]"));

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
fn default_layout_keeps_tab_rail_without_panel_content() {
    let mut state = MissionControlState::default();
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("hidden-activity"),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("hidden activity label"),
    });

    let area = Rect::new(0, 0, 100, 30);
    let layout = layout_for(area, &state);
    assert_eq!(
        layout.transcript.width,
        area.width - RIGHT_COLUMN_RAIL_WIDTH
    );
    assert!(layout.right_column_rail.is_some());
    assert_eq!(layout.activity_tree, None);
    assert_eq!(layout.detail, None);

    let backend = TestBackend::new(area.width, area.height);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let rendered = rendered_text_in_area(terminal.backend().buffer(), area);
    assert!(rendered.contains("[ ] Summary • [Alt-A] Pin"), "{rendered}");
    assert!(rendered.contains("[Shift-Tab] Cycle Tabs"), "{rendered}");
    assert!(rendered.contains("Transcript"), "{rendered}");
    assert!(rendered.contains("Summary"), "{rendered}");
    assert!(rendered.contains("Changes"), "{rendered}");
    assert!(rendered.contains("[ ] Activities"), "{rendered}");
    assert!(!rendered.contains("Selected Activity Detail"), "{rendered}");
    assert!(!rendered.contains("hidden activity label"), "{rendered}");
}

#[test]
fn default_transcript_tab_has_no_open_header_modals() {
    let state = MissionControlState::default();
    let area = Rect::new(0, 0, 100, 30);
    let layout = layout_for(area, &state);

    assert_eq!(state.right_column_tab, RightColumnTab::Activity);
    assert!(layout.activity_tree.is_none());
    assert!(layout.detail.is_none());
    assert_eq!(layout.summary, None);

    let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let rendered = rendered_text_in_area(terminal.backend().buffer(), area);
    assert!(rendered.contains("Activity Tree"), "{rendered}");
    assert!(rendered.contains("[ ] Files"), "{rendered}");
    assert!(!rendered.contains("Selected Activity Detail"), "{rendered}");
    assert!(
        !rendered.contains("Summary functionality coming soon"),
        "{rendered}"
    );
}

#[test]
fn summary_modal_renders_controls_status_errors_and_log_over_transcript() {
    let mut state = MissionControlState::default();
    state.focus_summary();
    state.summary.enabled = true;
    state.summary.entries = vec!["Implemented session controls".into()];
    state.summary.error = Some("Provider unavailable".into());
    let area = Rect::new(0, 0, 100, 30);
    let layout = layout_for(area, &state);

    assert!(layout.activity_tree.is_none());
    assert!(layout.detail.is_none());
    let summary = layout.summary.expect("summary pane");

    let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let rendered = rendered_text_in_area(terminal.backend().buffer(), summary);
    for text in [
        "[ Stop ]",
        "Waiting",
        "Provider unavailable",
        "Implemented session",
        "controls",
    ] {
        assert!(rendered.contains(text), "{rendered}");
    }
    assert!(!rendered.contains("[Alt-A]"), "{rendered}");

    let whole_screen = rendered_text_in_area(terminal.backend().buffer(), area);
    assert!(whole_screen.contains("[ ] Activities"), "{whole_screen}");
    assert!(
        !whole_screen.contains("Selected Activity Detail"),
        "{whole_screen}"
    );
    assert!(whole_screen.contains("[•] Summary"), "{whole_screen}");
    assert!(
        whole_screen.contains("[Shift-Tab] Cycle Tabs"),
        "{whole_screen}"
    );

    state.activity_motion.phase = 3;
    for tab in [RightColumnTab::Activity, RightColumnTab::Diff] {
        state.right_column_tab = tab;
        for (running, spinner, status) in [(false, "⠋", "Waiting"), (true, "⠸", "Running")] {
            state.summary.running = running;
            terminal.draw(|frame| draw(frame, &state)).unwrap();
            let buffer = terminal.backend().buffer();
            let controls = format!("[ Stop ] {spinner} {status}");
            assert!(find_text_in_area(buffer, summary, &controls).is_some());
            let position = find_text_in_area(buffer, summary, spinner).unwrap();
            assert_eq!(Some(buffer[position].fg), state.theme.pane().fg);
        }
    }
}

#[test]
fn summary_shows_latest_entry_and_scrollbar_after_new_entries() {
    let mut state = MissionControlState::default();
    let area = Rect::new(0, 0, 40, 30);
    state.summary.apply(crate::summarizer::SummarySnapshot {
        session_id: "summary-render".into(),
        enabled: true,
        running: false,
        entries: (1..=20)
            .map(|index| format!("Checkpoint {index}"))
            .collect(),
        error: None,
    });
    let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
    terminal
        .draw(|frame| draw_summary(frame, area, &state))
        .unwrap();
    let rendered = rendered_text_in_area(terminal.backend().buffer(), area);
    assert!(rendered.contains("Entry 20 · Latest"), "{rendered}");
    assert!(rendered.contains("Checkpoint 20"), "{rendered}");
    assert!(!rendered.contains("── Entry 1 ──"), "{rendered}");
    let text_area =
        pane_text_area(themed_block_with_theme(state.theme, "Summary", false).inner(area));
    let scrollbar_x = text_area.right() - 1;
    assert_eq!(
        terminal.backend().buffer()[(scrollbar_x, text_area.bottom() - 1)].symbol(),
        "↓"
    );
    assert_eq!(
        terminal.backend().buffer()[(scrollbar_x, text_area.bottom() - 2)].symbol(),
        "┃"
    );

    state.summary.scroll = 0;
    terminal
        .draw(|frame| draw_summary(frame, area, &state))
        .unwrap();
    let rendered = rendered_text_in_area(terminal.backend().buffer(), area);
    assert!(rendered.contains("── Entry 1 ──"), "{rendered}");
    assert!(!rendered.contains("Checkpoint 20"), "{rendered}");
    assert_eq!(
        terminal.backend().buffer()[(scrollbar_x, text_area.y + 2)].symbol(),
        "↑"
    );
    assert_eq!(
        terminal.backend().buffer()[(scrollbar_x, text_area.y + 3)].symbol(),
        "┃"
    );
}

#[test]
fn right_column_rail_is_far_right_and_does_not_overlap_content() {
    let area = Rect::new(7, 4, 100, 30);
    let state = MissionControlState::default();
    let layout = layout_for(area, &state);
    let rail = layout.right_column_rail.expect("right-column rail");
    assert_eq!(rail.right(), area.right());
    assert_eq!(layout.transcript.right(), rail.x);
    assert_eq!(layout.activity_tree, None);
    assert_eq!(layout.detail, None);
}

#[test]
fn compact_right_column_rail_keeps_both_tabs_visible_and_clickable() {
    for height in [0, 1, 2, 3, 6, 7, 8, 9, 24] {
        let area = Rect::new(0, 0, 100, height);
        let state = MissionControlState {
            right_column_tab: RightColumnTab::Diff,
            ..Default::default()
        };
        let layout = layout_for(area, &state);
        let Some(rail) = layout.right_column_rail else {
            assert!(layout.transcript.height < 3);
            continue;
        };
        let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        for (index, tab) in [RightColumnTab::Activity, RightColumnTab::Diff]
            .into_iter()
            .enumerate()
        {
            let Some(tab_area) = layout.right_column_tab_area(tab) else {
                assert!(index >= usize::from(rail.height));
                continue;
            };
            assert_eq!(
                tab_area,
                Rect::new(rail.x, rail.y + index as u16, rail.width, 1)
            );
            assert_eq!(layout.right_column_tab_at(rail.x, tab_area.y), Some(tab));
            let label = crate::tui::layout::right_column_tab_label(tab);
            assert_eq!(buffer[(rail.x, tab_area.y)].symbol(), &label[..1]);
        }
    }
}

#[test]
fn right_column_rail_tabs_have_horizontal_and_vertical_padding() {
    let area = Rect::new(0, 0, 100, 37);
    let mut state = MissionControlState::default();
    let mut tab_areas = None;

    for selected in [RightColumnTab::Activity, RightColumnTab::Diff] {
        state.right_column_tab = selected;
        let layout = layout_for(area, &state);
        let rail = layout.right_column_rail.expect("right-column rail");
        assert_eq!(rail.width, 5);
        let current_areas = (
            layout.right_column_tab_area(RightColumnTab::Activity),
            layout.right_column_tab_area(RightColumnTab::Diff),
        );
        if let Some(previous) = tab_areas {
            assert_eq!(current_areas, previous);
        } else {
            tab_areas = Some(current_areas);
        }

        let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        for (tab, label) in [
            (RightColumnTab::Activity, "Transcript"),
            (RightColumnTab::Diff, "Changes"),
        ] {
            let tab_area = layout.right_column_tab_area(tab).expect("tab area");
            assert_eq!(tab_area.height, label.chars().count() as u16 + 2);
            for (row, character) in label.chars().enumerate() {
                let position = (rail.x + 2, tab_area.y + 1 + row as u16);
                assert_eq!(buffer[position].symbol(), character.to_string());
                assert_eq!(buffer[(rail.x + 1, position.1)].symbol(), " ");
                assert_eq!(buffer[(rail.x + 3, position.1)].symbol(), " ");
                assert_eq!(buffer[(rail.x + 4, position.1)].symbol(), " ");
                assert_eq!(
                    buffer[(rail.x, position.1)].symbol(),
                    if tab == selected { "▌" } else { " " }
                );
            }
            for row in [tab_area.y, tab_area.y + tab_area.height - 1] {
                assert_eq!(
                    buffer[(rail.x, row)].symbol(),
                    if tab == selected { "▌" } else { " " }
                );
                for column in (rail.x + 1)..(rail.x + rail.width) {
                    assert_eq!(buffer[(column, row)].symbol(), " ");
                }
            }
            for row in tab_area.y..tab_area.bottom() {
                assert_eq!(layout.right_column_tab_at(rail.x + 2, row), Some(tab));
            }
            if tab == RightColumnTab::Activity {
                let separator_row = tab_area.bottom();
                for column in rail.x..rail.right() {
                    assert_eq!(buffer[(column, separator_row)].symbol(), "─");
                    assert_rendered_style(
                        buffer[(column, separator_row)].style(),
                        state.theme.right_column_rail_separator(),
                        "tab separator",
                    );
                    assert_eq!(layout.right_column_tab_at(column, separator_row), None);
                }
            }
        }
    }
}

#[test]
fn diff_notification_dot_is_directly_above_label() {
    let area = Rect::new(0, 0, 100, 37);
    let mut state = MissionControlState::default();
    for selected in [RightColumnTab::Activity, RightColumnTab::Diff] {
        for unseen in [false, true] {
            state.right_column_tab = selected;
            state.diff.has_unseen_changes = unseen;
            let layout = layout_for(area, &state);
            let tab_area = layout.right_column_tab_area(RightColumnTab::Diff).unwrap();
            let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
            terminal.draw(|frame| draw(frame, &state)).unwrap();
            let buffer = terminal.backend().buffer();
            let (x, y) = find_text_in_area(buffer, tab_area, "C").expect("Changes label");
            assert_eq!(y - 1, tab_area.y, "no padding above the dot row");
            assert_eq!(buffer[(x, tab_area.y - 1)].symbol(), "─");
            assert_eq!(
                buffer[(x, y - 1)].symbol(),
                if unseen && selected != RightColumnTab::Diff {
                    "●"
                } else {
                    " "
                }
            );
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RenderedRailStyles {
    selected_tab: ratatui::style::Style,
    unselected_tab: ratatui::style::Style,
    separator: ratatui::style::Style,
    background: ratatui::style::Style,
}

fn custom_right_column_theme(seed: u8) -> MissionControlTheme {
    let appearance = crate::appearance::RuntimeAppearance::default();
    let mut resolved = (*appearance.theme).clone();
    let color = |red: u8, green: u8, blue: u8| {
        opaline::OpalineColor::new(
            seed.saturating_add(red),
            seed.saturating_add(green),
            seed.saturating_add(blue),
        )
    };
    let roles = &mut resolved.roles;
    roles.surface_background = color(1, 2, 3);
    roles.text_primary = color(4, 5, 6);
    roles.surface_selection = color(7, 8, 9);

    let mut selected = opaline::OpalineStyle::new()
        .with_fg(color(10, 11, 12))
        .with_bg(color(13, 14, 15));
    selected.underline = true;
    roles.standard_styles.selected = selected;

    let mut dimmed = opaline::OpalineStyle::new()
        .with_fg(color(16, 17, 18))
        .with_bg(color(19, 20, 21));
    dimmed.italic = true;
    dimmed.reversed = true;
    roles.standard_styles.dimmed = dimmed;

    let appearance = appearance.with_resolved_theme(resolved);
    MissionControlTheme::from_runtime_appearance(&appearance, u64::from(seed))
}

fn rendered_right_column_rail_styles(
    theme: MissionControlTheme,
    selected: RightColumnTab,
) -> RenderedRailStyles {
    let area = Rect::new(0, 0, 100, 40);
    let state = MissionControlState {
        right_column_tab: selected,
        theme,
        ..Default::default()
    };
    let layout = layout_for(area, &state);
    let rail = layout.right_column_rail.expect("right-column rail");
    let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let buffer = terminal.backend().buffer();

    let tab_position = |tab: RightColumnTab| {
        let tab_area = layout.right_column_tab_area(tab).expect("right-column tab");
        let label = match tab {
            RightColumnTab::Activity => "T",
            RightColumnTab::Diff => "C",
        };
        find_text_in_area(buffer, tab_area, label).expect("right-column tab label")
    };
    let selected_position = tab_position(selected);
    let unselected_position = tab_position(match selected {
        RightColumnTab::Activity => RightColumnTab::Diff,
        RightColumnTab::Diff => RightColumnTab::Activity,
    });
    let activity_area = layout
        .right_column_tab_area(RightColumnTab::Activity)
        .expect("activity tab");

    RenderedRailStyles {
        selected_tab: buffer[selected_position].style(),
        unselected_tab: buffer[unselected_position].style(),
        separator: buffer[(rail.x, activity_area.y + activity_area.height)].style(),
        background: buffer[(rail.x + rail.width - 1, rail.y + rail.height - 1)].style(),
    }
}

fn assert_rendered_style(
    actual: ratatui::style::Style,
    expected: ratatui::style::Style,
    label: &str,
) {
    assert_eq!(actual.fg, expected.fg, "{label} foreground");
    assert_eq!(actual.bg, expected.bg, "{label} background");
    assert_eq!(
        actual.add_modifier, expected.add_modifier,
        "{label} modifiers"
    );
    assert_eq!(
        actual.sub_modifier, expected.sub_modifier,
        "{label} removed modifiers"
    );
}

fn assert_right_column_rail_styles(
    theme: MissionControlTheme,
    selected: RightColumnTab,
    rendered: RenderedRailStyles,
) {
    assert_rendered_style(
        rendered.selected_tab,
        theme.right_column_rail_active_tab(),
        &format!("selected {selected:?} tab style"),
    );
    assert_rendered_style(
        rendered.unselected_tab,
        theme.right_column_rail_inactive_tab(),
        &format!("unselected {selected:?} tab style"),
    );
    assert_rendered_style(
        rendered.separator,
        theme.right_column_rail_separator(),
        "separator style",
    );
    assert_rendered_style(
        rendered.background,
        theme.right_column_rail_background(),
        "rail background style",
    );
}

#[test]
fn right_column_rail_uses_theme_styles_for_each_runtime_theme_and_selection() {
    let first_theme = custom_right_column_theme(10);
    let second_theme = custom_right_column_theme(100);

    let first_activity = rendered_right_column_rail_styles(first_theme, RightColumnTab::Activity);
    assert_right_column_rail_styles(first_theme, RightColumnTab::Activity, first_activity);
    let first_diff = rendered_right_column_rail_styles(first_theme, RightColumnTab::Diff);
    assert_right_column_rail_styles(first_theme, RightColumnTab::Diff, first_diff);
    let second_activity = rendered_right_column_rail_styles(second_theme, RightColumnTab::Activity);
    assert_right_column_rail_styles(second_theme, RightColumnTab::Activity, second_activity);

    assert_ne!(
        first_activity.selected_tab, first_activity.unselected_tab,
        "active and inactive tabs should render differently"
    );
    assert_ne!(
        first_activity.selected_tab, first_diff.unselected_tab,
        "changing the selected tab should change the style at the selected label"
    );
    assert_ne!(
        first_activity.selected_tab, second_activity.selected_tab,
        "runtime theme should change the active tab style"
    );
    assert_ne!(
        first_activity.unselected_tab, second_activity.unselected_tab,
        "runtime theme should change the inactive tab style"
    );
    assert_ne!(
        first_activity.separator, second_activity.separator,
        "runtime theme should change the separator style"
    );
    assert_ne!(
        first_activity.background, second_activity.background,
        "runtime theme should change the rail background style"
    );
}

#[test]
fn header_toggles_share_painted_and_clickable_rectangles() {
    for width in [0, 1, 3, 15, 30, 60, 80, 160] {
        let area = Rect::new(0, 0, width, 30);
        let mut state = MissionControlState {
            footer_session: "01234567-89ab-cdef-0123-456789abcdef-0123456789abcdef".to_string(),
            ..Default::default()
        };
        state.toggle_session_files_modal();
        let mut terminal = ratatui::Terminal::new(TestBackend::new(width, 30)).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let layout = layout_for(area, &state);
        let toggles = header_toggle_areas(layout.header, &state);
        for (toggle, label) in toggles.into_iter().zip([
            "[ ] Workspaces",
            "[ ] Activities",
            "[•] Files",
            "[ ] Summary",
        ]) {
            if let Some(toggle) = toggle {
                assert!(toggle.right() <= layout.header.right());
                assert_eq!(layout.pane_at(toggle.x, toggle.y), None);
                if usize::from(toggle.width) >= Line::from(label).width() {
                    assert!(
                        find_text_in_area(terminal.backend().buffer(), toggle, label).is_some(),
                        "width {width}, expected {label}: {}",
                        rendered_text_in_area(terminal.backend().buffer(), toggle)
                    );
                }
            }
        }
        if let Some(pin) = header_pin_toggle_area(layout.header, &state) {
            let label = "[Alt-A] Pin";
            assert_eq!(pin.y, layout.header.y);
            assert_eq!(
                rendered_text_in_area(terminal.backend().buffer(), pin).trim_end(),
                &label[label.len() - usize::from(pin.width)..],
            );
        }
        if width >= 100 {
            let buffer = terminal.backend().buffer();
            let label =
                "[Alt+1-4] [ ] Workspaces, [ ] Activities, [•] Files, [ ] Summary • [Alt-A] Pin";
            let panels = find_text_in_area(buffer, layout.header, label).unwrap();
            assert_eq!(panels.1, layout.header.y);
            assert_eq!(
                panels.0 + Line::from(label).width() as u16,
                area.right() - 1
            );
            assert!(find_text_in_area(buffer, layout.header, "Panels").is_none());
            assert!(
                find_text_in_area(buffer, layout.header, "Session:").is_some(),
                "long session label lost at width {width}"
            );
            for (index, toggle) in toggles.into_iter().enumerate() {
                let toggle = toggle.unwrap();
                let style = if index == 2 {
                    state.theme.accent(false)
                } else {
                    state.theme.muted(false)
                };
                assert_eq!(Some(buffer[(toggle.x + 1, toggle.y)].fg), style.fg);
                assert_eq!(Some(buffer[(toggle.x + 4, toggle.y)].fg), style.fg);
            }
        }
        if width < 23 {
            continue;
        }
        for pinned in [false, true] {
            if pinned {
                state.toggle_header_modals_pinned();
                terminal.draw(|frame| draw(frame, &state)).unwrap();
            }
            let buffer = terminal.backend().buffer();
            if width >= 60 {
                let pin = header_pin_toggle_area(layout.header, &state).unwrap();
                assert_eq!(
                    Some(buffer[(pin.x, pin.y)].fg),
                    hotkey_style_with_theme(state.theme).fg
                );
                let style = if pinned {
                    state.theme.accent(false)
                } else {
                    state.theme.muted(false)
                };
                assert_eq!(Some(buffer[(pin.right() - 1, pin.y)].fg), style.fg);
            }
            let cycle = find_text_in_area(buffer, layout.header, "[Shift-Tab] Cycle Tabs").unwrap();
            assert_eq!(cycle.1, layout.header.y + 1);
            assert_eq!(
                cycle.0 + "[Shift-Tab] Cycle Tabs".len() as u16,
                area.right() - 1
            );
            for x in cycle.0..cycle.0 + "[Shift-Tab]".len() as u16 {
                assert_eq!(
                    Some(buffer[(x, cycle.1)].fg),
                    hotkey_style_with_theme(state.theme).fg
                );
            }
        }
    }
}
#[test]
fn duplicate_session_headers_render_as_one_transcript_card() {
    let mut state = MissionControlState::default();
    for cwd in ["/repo/first", "/repo/duplicate"] {
        state.apply_output_event(&OutputEvent::SessionHeader {
            session_id: Some("session-a".to_string()),
            model: "gpt-5".to_string(),
            cwd: std::path::PathBuf::from(cwd),
        });
    }

    let backend = TestBackend::new(100, 20);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let rendered = rendered_text_in_area(terminal.backend().buffer(), Rect::new(0, 0, 100, 20));

    assert_eq!(rendered.matches("gpt-5").count(), 1, "{rendered}");
    assert!(rendered.contains("/repo/first"), "{rendered}");
    assert!(!rendered.contains("/repo/duplicate"), "{rendered}");
}

#[test]
fn render_full_width_header_above_transcript_and_panels() {
    let state = MissionControlState {
        footer_session: "session-a".to_string(),
        footer_cwd: "/repo".to_string(),
        footer_git_branch: Some("main".to_string()),
        transcript: vec!["transcript body".to_string()].into(),
        focus_pane: crate::tui::state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let backend = TestBackend::new(100, 20);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let buffer = terminal.backend().buffer();
    let session = find_text(buffer, "Session: session-a").unwrap();
    let layout = layout_for(Rect::new(0, 0, 100, 20), &state);

    assert_eq!(layout.header, Rect::new(0, 0, 100, 3));
    assert_eq!(session.1, layout.header.y);
    assert_eq!(layout.transcript.y, layout.header.bottom());
    let tree = find_text(buffer, "Activities").unwrap();
    assert_eq!(tree.1, layout.header.y);
    assert!(find_text(buffer, "Cwd:").is_none());
    assert!(find_text(buffer, "/repo").is_none());
    let workspace = find_text(buffer, "Branch: main").unwrap();
    assert_eq!(workspace, (session.0, session.1 + 1));
    assert_eq!(Some(buffer[workspace].fg), state.theme.muted(false).fg);
    let pin = header_pin_toggle_area(layout.header, &state).unwrap();
    assert_eq!(find_text(buffer, "[Alt-A] Pin"), Some((pin.x, pin.y)));
    assert_eq!(pin.y, layout.header.y);
    let cycle = find_text(buffer, "[Shift-Tab] Cycle Tabs").unwrap();
    assert_eq!(cycle.1, layout.header.y + 1);
    let separator_row = (layout.header.x + 1..layout.header.right() - 1)
        .map(|x| buffer[(x, layout.header.y + 2)].symbol())
        .collect::<String>();
    assert_eq!(
        separator_row,
        "─".repeat(layout.header.width.saturating_sub(2) as usize),
        "row below workspace header is not separator"
    );
    for x in layout.header.x + 1..layout.header.right() - 1 {
        assert_eq!(
            buffer[(x, layout.header.y + 2)].bg,
            state.theme.surface_background()
        );
        assert_eq!(
            buffer[(x, layout.header.y + 2)].fg,
            state.theme.border_alt().fg.unwrap()
        );
    }
    assert_eq!(
        find_text(buffer, "┌Transcript"),
        Some((layout.transcript.x, layout.transcript.y))
    );
    assert!(find_text(buffer, "MAGI-CODE").is_some());
    assert_eq!(
        buffer[(layout.transcript.x, layout.transcript.y)].symbol(),
        "┌"
    );
    assert_eq!(
        buffer[(layout.transcript.x, layout.transcript.bottom() - 1)].symbol(),
        "└"
    );
    let text_area = transcript_text_area_for_pane(layout.transcript);
    assert_eq!(text_area.x, layout.transcript.x + 1);
    assert_eq!(text_area.width, layout.transcript.width - 2);
    assert_eq!(text_area.y, layout.header.bottom() + 1);
    assert!(find_text(buffer, "transcript body").unwrap().1 >= text_area.y);
    assert_eq!(
        text_area.y + text_area.height,
        layout.transcript.bottom() - 1
    );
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
        ]
        .into(),
        ..Default::default()
    };

    let backend = TestBackend::new(100, 45);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let buffer = terminal.backend().buffer();

    let user_body = find_text(buffer, "user body").unwrap();
    assert_eq!(
        buffer[user_body].fg,
        MissionControlTheme::default().transcript_user_color()
    );
    assert_eq!(
        buffer[user_body].bg,
        MissionControlTheme::default().surface_panel()
    );
    assert!(!buffer[user_body].modifier.contains(Modifier::DIM));

    let assistant_body = find_text(buffer, "assistant body").unwrap();
    assert_eq!(
        buffer[assistant_body].fg,
        MissionControlTheme::default().text_primary()
    );
    assert_eq!(
        buffer[assistant_body].bg,
        MissionControlTheme::default().surface_panel()
    );

    let tool_body = find_text(buffer, "tool body").unwrap();
    assert_eq!(
        buffer[tool_body].fg,
        MissionControlTheme::default().transcript_tool_color()
    );
    assert_eq!(
        buffer[tool_body].bg,
        MissionControlTheme::default().surface_panel()
    );
    assert!(buffer[tool_body].modifier.contains(Modifier::DIM));

    let error_label = find_text(buffer, "Error").unwrap();
    assert_eq!(
        buffer[error_label].fg,
        MissionControlTheme::default().transcript_error_label_color()
    );
    assert_eq!(
        buffer[error_label].bg,
        MissionControlTheme::default().surface_error()
    );
    assert!(buffer[error_label].modifier.contains(Modifier::BOLD));

    let error_body = find_text(buffer, "error body").unwrap();
    assert_eq!(
        buffer[error_body].fg,
        state.theme.transcript_error_body().fg.unwrap()
    );
    assert_eq!(
        buffer[error_body].bg,
        MissionControlTheme::default().surface_error()
    );
    assert!(buffer[error_body].modifier.contains(Modifier::DIM));

    let session_body = find_text(buffer, "session body").unwrap();
    assert_eq!(
        buffer[session_body].fg,
        MissionControlTheme::default().text_muted()
    );
    assert_eq!(
        buffer[session_body].bg,
        MissionControlTheme::default().surface_panel()
    );
    assert!(buffer[session_body].modifier.contains(Modifier::DIM));
}

#[test]
fn layout_grows_prompt_to_five_wrapped_rows() {
    let mut state = MissionControlState {
        prompt_editor: crate::tui::state::PromptEditor::new_with_visibility(
            &"x".repeat(28),
            0,
            true,
        ),
        ..Default::default()
    };
    let layout = layout_for(Rect::new(0, 0, 20, 30), &state);
    assert_eq!(layout.prompt.height, 4);

    state.set_prompt_text(&"x".repeat(100), 0);
    let capped_layout = layout_for(Rect::new(0, 0, 20, 30), &state);
    assert_eq!(capped_layout.prompt.height, 7);
}

#[test]
fn layout_routes_mouse_coordinates_to_hovered_pane() {
    let mut state = MissionControlState::default();
    let layout = layout_for(Rect::new(0, 0, 100, 30), &state);

    assert_eq!(layout.pane_at(1, 4), Some(TuiPane::Transcript));
    assert_eq!(layout.pane_at(61, 4), Some(TuiPane::Transcript));
    assert_eq!(layout.pane_at(61, 18), Some(TuiPane::Transcript));
    assert_eq!(layout.pane_at(1, 27), Some(TuiPane::Prompt));

    state.show_help = true;
    let layout = layout_for(Rect::new(0, 0, 100, 30), &state);
    assert_eq!(layout.pane_at(50, 15), Some(TuiPane::Help));
}

#[test]
fn session_files_and_small_viewports_render_safely() {
    let mut state = MissionControlState::default();
    state
        .session_files
        .record("read", true, &serde_json::json!({"path":"src/lib.rs"}), &[]);
    let area = Rect::new(0, 0, 60, 30);
    let mut terminal = Terminal::new(TestBackend::new(60, 30)).unwrap();
    terminal
        .draw(|frame| draw_session_files(frame, area, &state))
        .unwrap();
    let text = rendered_text_in_area(terminal.backend().buffer(), area);
    assert!(text.contains("Session Files"), "{text}");
    assert!(text.contains("lib.rs R"), "{text}");
    let body = summary_section_body(area, true);
    let buffer = terminal.backend().buffer();
    assert!(
        rendered_text_in_area(buffer, Rect::new(body.x, body.y - 1, body.width, 1))
            .contains("R read")
    );
    assert_eq!(buffer[(body.x, body.y)].symbol(), "└");
    assert_eq!(buffer[(body.x, body.y + 1)].fg, state.theme.text_accent());
    for width in 0..5 {
        for height in 0..8 {
            terminal
                .draw(|frame| draw_session_files(frame, Rect::new(0, 0, width, height), &state))
                .unwrap();
        }
    }
}

#[test]
fn session_files_and_activity_details_render_only_when_opened() {
    let mut state = MissionControlState::default();
    state.session_files.record(
        "read",
        true,
        &serde_json::json!({"path":"src/modal.rs"}),
        &[],
    );
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("modal-activity"),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: ActivityStatus::Success,
        metadata: ActivityMetadata::new("selected result"),
    });
    let area = Rect::new(0, 0, 120, 40);
    let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let text = rendered_text_in_area(terminal.backend().buffer(), area);
    assert!(!text.contains("modal.rs R"));
    state.toggle_session_files_modal();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let text = rendered_text_in_area(terminal.backend().buffer(), area);
    assert!(text.contains("modal.rs R"));
    assert!(text.contains("[Alt-3] Hide [X]"));
    assert!(!text.contains("Selected Activity Detail"));
    state.focus_summary();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let text = rendered_text_in_area(terminal.backend().buffer(), area);
    assert!(text.contains("[•] Files"));
    assert!(text.contains("modal.rs R"));
    state.open_activity_detail();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let text = rendered_text_in_area(
        terminal.backend().buffer(),
        activity_detail_modal_area(area),
    );
    assert!(text.contains("Selected Activity Detail"));
    assert!(text.contains("[Esc] close [X]"));
    assert!(text.contains("id: modal-activity"));
}

#[test]
fn workspace_rows_remain_selectable_across_small_stacked_and_pinned_layouts() {
    use crate::tui::{
        state::ModalKind,
        workspaces::{WorkspaceRow, WorkspaceTarget},
    };
    let mut state = MissionControlState::default();
    state.modals.workspaces.rows = (0..100)
        .map(|index| WorkspaceRow {
            target: WorkspaceTarget::Recovery,
            name: format!("session-{index} with a long name /long/root/path/that/does/not/fit"),
            status: "[needs-input]".into(),
            current: false,
        })
        .collect();
    state.modals.workspaces.selected = 99;
    for modal in [
        ModalKind::ActivityTree,
        ModalKind::SessionFiles,
        ModalKind::Summary,
        ModalKind::Workspaces,
    ] {
        state.focus_header_modal(modal);
    }
    for (width, height) in [(30, 12), (60, 20), (120, 40)] {
        for pinned in [false, true] {
            state.modals.header_modals_pinned = pinned;
            let area = Rect::new(0, 0, width, height);
            let layout = layout_for(area, &state);
            let pane = layout.workspaces.unwrap();
            assert!(pane.right() <= area.right());
            assert!(pane.bottom() <= layout.prompt.y);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| draw(frame, &state)).unwrap();
            if pane.height >= 3 && pane.width >= 17 {
                assert!(
                    rendered_text_in_area(terminal.backend().buffer(), pane)
                        .contains("[needs-input]")
                );
            }
            assert_eq!(state.modals.workspaces.selected, 99);
        }
    }
}
