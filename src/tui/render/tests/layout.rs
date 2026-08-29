use super::*;

#[test]
fn modal_helpers_preserve_existing_centered_geometry() {
    let area = Rect::new(0, 0, 100, 30);

    assert_eq!(
        modal_rect(area, SYSTEM_PROMPT_MODAL),
        Some(Rect::new(5, 3, 90, 24))
    );
    assert_eq!(system_prompt_text_area(area), Some(Rect::new(7, 6, 86, 19)));
    assert_eq!(
        sessions_modal_list_area(area),
        Some(Rect::new(8, 7, 28, 17))
    );
    assert_eq!(
        sessions_modal_preview_area(area),
        Some(Rect::new(39, 7, 53, 17))
    );
    assert_eq!(
        model_picker_list_area(area, true),
        Some(Rect::new(12, 10, 76, 12))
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
        logout_confirmation_action_row_area(Rect::new(0, 0, 90, 7), label, provider_id),
        Some(Rect::new(20, 4, 50, 1))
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
    assert!(rendered.contains("Activity Tree [Alt-A] hide"));
    assert!(rendered.contains("Selected Activity Detail"));
    assert!(rendered.contains("Prompt"));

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
fn hidden_activity_column_renders_only_full_width_transcript() {
    let mut state = MissionControlState::default();
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("hidden-activity"),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("hidden activity label"),
    });
    state.toggle_activity_column();

    let area = Rect::new(0, 0, 100, 30);
    let layout = layout_for(area, &state);
    assert_eq!(layout.transcript.width, area.width);
    assert_eq!(layout.activity_tree, None);
    assert_eq!(layout.detail, None);

    let backend = TestBackend::new(area.width, area.height);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &state)).unwrap();
    let rendered = rendered_text_in_area(terminal.backend().buffer(), area);
    assert!(rendered.contains("[Alt-A] show Activity"), "{rendered}");
    assert!(!rendered.contains("Activity Tree"), "{rendered}");
    assert!(!rendered.contains("Selected Activity Detail"), "{rendered}");
    assert!(!rendered.contains("hidden activity label"), "{rendered}");
}

#[test]
fn narrow_titles_keep_activity_toggle_affordance_visible() {
    const SESSION_ID: &str = "01234567-89ab-cdef-0123-456789abcdef-0123456789abcdef";

    for width in [40, 60, 80] {
        let area = Rect::new(0, 0, width, 30);
        let mut state = MissionControlState {
            footer_session: SESSION_ID.to_string(),
            ..Default::default()
        };
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("narrow-title-activity"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("narrow title activity"),
        });

        {
            let backend = TestBackend::new(area.width, area.height);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &state)).unwrap();
            let buffer = terminal.backend().buffer();
            let layout = layout_for(area, &state);
            let activity = layout.activity_tree.expect("activity tree");
            let title_area = Rect::new(activity.x, activity.y, activity.width, 1);
            let hotkey = find_text_in_area(buffer, title_area, "[Alt-A] hide")
                .unwrap_or_else(|| panic!("missing Activity toggle at width {width}"));
            assert_eq!(
                layout.pane_at(hotkey.0, hotkey.1),
                Some(TuiPane::ActivityTree)
            );
            assert_eq!(buffer[hotkey].fg, MissionControlTheme::default().text_dim());
        }

        state.toggle_activity_column();
        {
            let backend = TestBackend::new(area.width, area.height);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();
            terminal.draw(|frame| draw(frame, &state)).unwrap();
            let buffer = terminal.backend().buffer();
            let layout = layout_for(area, &state);
            let title_area = transcript_title_area_for_pane(layout.transcript);
            let hotkey = find_text_in_area(buffer, title_area, "[Alt-A] show Activity")
                .unwrap_or_else(|| panic!("missing Transcript toggle at width {width}"));
            assert_eq!(
                layout.pane_at(hotkey.0, hotkey.1),
                Some(TuiPane::Transcript)
            );
            assert_eq!(buffer[hotkey].fg, MissionControlTheme::default().text_dim());
            assert!(
                find_text_in_area(buffer, title_area, "Activity • Session:").is_some(),
                "hidden title lost separator/session label at width {width}"
            );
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
    println!("{rendered}");

    assert_eq!(rendered.matches("gpt-5").count(), 1, "{rendered}");
    assert!(rendered.contains("/repo/first"), "{rendered}");
    assert!(!rendered.contains("/repo/duplicate"), "{rendered}");
}

#[test]
fn render_body_starts_with_transcript_title_strip() {
    let state = MissionControlState {
        footer_session: "session-a".to_string(),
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

    assert_eq!(layout.transcript.y, 0);
    let top_row = (layout.transcript.x..layout.transcript.x + layout.transcript.width)
        .map(|x| buffer[(x, layout.transcript.y)].symbol())
        .collect::<String>();
    assert_eq!(
        top_row,
        " ".repeat(layout.transcript.width as usize),
        "transcript top padding row is not blank"
    );
    assert_eq!(session.1, layout.transcript.y + 1);
    let lower_padding_row = (layout.transcript.x..layout.transcript.x + layout.transcript.width)
        .map(|x| buffer[(x, layout.transcript.y + 2)].symbol())
        .collect::<String>();
    assert_eq!(
        lower_padding_row,
        " ".repeat(layout.transcript.width as usize),
        "row below the session title is not blank"
    );
    assert!(find_text(buffer, "Transcript [Alt-1]").is_none());
    assert!(find_text(buffer, "MAGI-CODE").is_some());
    assert_ne!(
        buffer[(layout.transcript.x, layout.transcript.y)].symbol(),
        "┌"
    );
    assert_ne!(
        buffer[(layout.transcript.x, layout.transcript.y)].symbol(),
        "└"
    );
    let title_area = transcript_title_area_for_pane(layout.transcript);
    let text_area = transcript_text_area_for_pane(layout.transcript);
    assert_eq!(
        title_area,
        Rect::new(1, layout.transcript.y + 1, layout.transcript.width - 2, 1)
    );
    assert_eq!(text_area.x, layout.transcript.x + 1);
    assert_eq!(text_area.width, layout.transcript.width - 2);
    assert_eq!(text_area.y, layout.transcript.y + 3);
    assert_eq!(
        text_area.y + text_area.height,
        layout.transcript.y + layout.transcript.height
    );
}

#[test]
fn transcript_geometry_preserves_padding_around_session_row() {
    let area = Rect::new(10, 20, 8, 0);
    for height in 0..=4 {
        let area = Rect { height, ..area };
        let title = transcript_title_area_for_pane(area);
        let text = transcript_text_area_for_pane(area);

        assert_eq!(
            title,
            Rect::new(
                11,
                if height > 2 { 21 } else { 20 },
                6,
                u16::from(height > 0)
            )
        );
        assert_eq!(
            text,
            match height {
                0 | 1 => Rect::new(11, 20, 6, 0),
                2 => Rect::new(11, 21, 6, 1),
                3 => Rect::new(11, 23, 6, 0),
                _ => Rect::new(11, 23, 6, height - 3),
            }
        );
    }
}

#[test]
fn activity_focused_layout_makes_activity_column_wider() {
    let mut state = MissionControlState::default();
    state.focus_activity_layout();

    let layout = layout_for(Rect::new(0, 0, 100, 30), &state);
    let activity_tree = layout.activity_tree.expect("activity tree");
    let detail = layout.detail.expect("detail");

    assert_eq!(
        state.layout_mode,
        crate::tui::state::TuiLayoutMode::ActivityFocused
    );
    assert!(activity_tree.width > layout.transcript.width);
    assert_eq!(activity_tree.width, detail.width);
    assert_eq!(activity_tree.x, detail.x);
    assert!(activity_tree.y < detail.y);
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

    let backend = TestBackend::new(100, 30);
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
    assert_eq!(layout.pane_at(61, 4), Some(TuiPane::ActivityTree));
    assert_eq!(layout.pane_at(61, 18), Some(TuiPane::Detail));
    assert_eq!(layout.pane_at(1, 27), Some(TuiPane::Prompt));

    state.show_help = true;
    let layout = layout_for(Rect::new(0, 0, 100, 30), &state);
    assert_eq!(layout.pane_at(50, 15), Some(TuiPane::Help));
}
