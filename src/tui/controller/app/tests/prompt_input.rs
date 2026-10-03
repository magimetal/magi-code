use super::*;

#[test]
#[ignore = "offline typing-under-load measurement; run with --release --ignored --nocapture --test-threads=1"]
fn profile_typing_under_streaming_load() {
    // Script real drain/classification/reduction/draw components, not the whole event loop.
    // Timings exclude terminal input capture, event-loop waits and physical display.
    const WARMUP: usize = 10;
    const SAMPLES: usize = 100;
    const DRAFT: &str = "benchmark draft ";
    for (scenario, history_turns, queued_events) in [
        ("typing_idle", 0, 0),
        ("typing_streaming", 0, 1024),
        ("typing_streaming_history", 120, 1024),
    ] {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(1024);
        let mut app = test_app(&temp, sender.clone());
        let mut ui_state = state::MissionControlState {
            focus_pane: state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        for turn in 0..history_turns {
            ui_state.apply_output_event(&OutputEvent::UserPrompt {
                text: format!("Inspect synthetic turn {turn}"),
            });
            ui_state.apply_output_event(&OutputEvent::AssistantComplete {
                text: include_str!(
                    "../../../../../scripts/fixtures/cpu_profiling/rendering_transcript.md"
                )
                .to_string(),
            });
        }
        let area = ratatui::layout::Rect::new(0, 0, 120, 36);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(area.width, area.height))
                .unwrap();
        let mut last_area = area;
        let mut redraw = RedrawIntent::None;
        let mut budget = DrainLoopBudgetState::default();
        let mut candidates = Vec::new();
        let mut clipboard = TestClipboard {
            succeed: true,
            copied: Vec::new(),
        };
        let mut samples = Vec::with_capacity(SAMPLES);
        for sample in 0..WARMUP + SAMPLES {
            // Setup stays outside timing. Refill to a fixed backlog without a racing producer.
            ui_state.set_prompt_text(DRAFT, DRAFT.len());
            while receiver.len() < queued_events {
                sender
                    .try_send(TuiEvent::Output(OutputEvent::AssistantDelta {
                        text: "streaming output\n".to_string(),
                    }))
                    .unwrap();
            }
            let typed = if sample % 2 == 0 { "x" } else { "y" };
            let event = TerminalInputEvent::KeyBurst(typed.to_string());
            let revision = ui_state.prompt_content_revision();
            let started = Instant::now();
            let outcome = drain_tui_events_budgeted(&receiver, &mut ui_state, UI_DRAIN_BUDGET);
            let drained_at = Instant::now();
            budget.apply_outcome(&outcome);
            let command = classify_prompt_key_burst_event(event, &ui_state, area, &candidates)
                .expect("typed character should edit prompt");
            let (flow, _) = app.reduce_input_command(
                command,
                &mut ui_state,
                &mut actions::ActionContext {
                    receiver: &receiver,
                    autocomplete_candidates: &mut candidates,
                    clipboard: &mut clipboard,
                    last_area: area,
                },
                revision,
            );
            budget.request_input_paint(&mut redraw, false, drained_at);
            draw_frame(
                &mut terminal,
                &mut ui_state,
                &mut last_area,
                &receiver,
                &mut redraw,
                &mut budget,
            )
            .unwrap();
            let drawn_at = Instant::now();

            // Verify observable feedback outside timing, not merely a fast return.
            assert!(matches!(flow, actions::AppControlFlow::Continue));
            let expected = format!("{DRAFT}{typed}");
            assert_eq!(ui_state.prompt_plain_text(), expected);
            let prompt_area = render::layout_for(area, &ui_state).prompt;
            let buffer = terminal.backend().buffer();
            assert!(
                (prompt_area.y..prompt_area.bottom()).any(|y| {
                    (prompt_area.x..prompt_area.right())
                        .map(|x| buffer[(x, y)].symbol())
                        .collect::<String>()
                        .contains(&expected)
                }),
                "typed draft must reach drawn prompt while output remains queued"
            );
            assert_eq!(receiver.len(), queued_events - outcome.processed);
            if queued_events > 0 {
                assert!(outcome.processed > 0 && !receiver.is_empty());
                assert!(ui_state.assistant_streaming);
            }
            if sample >= WARMUP {
                samples.push([
                    drained_at.duration_since(started).as_secs_f64() * 1000.0,
                    drawn_at.duration_since(drained_at).as_secs_f64() * 1000.0,
                    drawn_at.duration_since(started).as_secs_f64() * 1000.0,
                    outcome.processed as f64,
                    receiver.len() as f64,
                ]);
            }
        }
        println!(
            "typing_under_load {}",
            serde_json::json!({
                "schema": 1,
                "scenario": scenario,
                "backend": "test",
                "area": [area.width, area.height],
                "history_turns": history_turns,
                "queued_events_per_sample": queued_events,
                "warmup_samples": WARMUP,
                "sample_columns": ["drain_ms", "edit_to_draw_ms", "drain_then_edit_to_draw_ms", "events_drained", "backlog_after_draw"],
                "samples": samples,
            })
        );
        app.cleanup_after_run().unwrap();
    }
}

#[test]
fn animation_draw_coalesces_one_queued_input_turn_even_when_ignored() {
    for text in ["x", ""] {
        let mut ui_state = state::MissionControlState {
            focus_pane: state::TuiFocusPane::Prompt,
            color_enabled: true,
            ..Default::default()
        };
        let now = Instant::now();
        let mut last_tick = Some(now - FAST_MODE_RAINBOW_FRAME_INTERVAL);
        assert!(tick_fast_mode_rainbow(&mut ui_state, &mut last_tick, now));
        let phase = ui_state.welcome_animation_phase;
        let mut redraw = RedrawIntent::Immediate;
        let mut budget = DrainLoopBudgetState::default();
        let (input_sender, input_receiver) = bounded(2);
        input_sender
            .send(TerminalInputEvent::KeyBurst(text.to_string()))
            .unwrap();
        input_sender
            .send(TerminalInputEvent::KeyBurst("later".to_string()))
            .unwrap();
        assert!(budget.defer_animation_draw_for_queued_input(
            true,
            !input_receiver.is_empty(),
            false,
        ));
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded(1);
        let mut app = test_app(&temp, sender.clone());
        let area = test_area();
        let mut candidates = Vec::new();
        let mut clipboard = TestClipboard {
            succeed: true,
            copied: Vec::new(),
        };
        sender.send(TuiEvent::Done).unwrap();
        let revision = ui_state.prompt_content_revision();
        if let Some(command) = classify_prompt_key_burst_event(
            input_receiver.try_recv().unwrap(),
            &ui_state,
            area,
            &candidates,
        ) {
            app.reduce_input_command(
                command,
                &mut ui_state,
                &mut actions::ActionContext {
                    receiver: &receiver,
                    autocomplete_candidates: &mut candidates,
                    clipboard: &mut clipboard,
                    last_area: area,
                },
                revision,
            );
        }
        // The next loop must paint, including the classifier's early-continue
        // path, before either queued input or control work can run again.
        assert!(budget.input_paint_barrier_pending());
        assert!(!budget.defer_animation_draw_for_queued_input(true, true, false));
        assert_eq!(budget.input_paint_started, None);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(area.width, area.height))
                .unwrap();
        let mut last_area = area;
        draw_frame(
            &mut terminal,
            &mut ui_state,
            &mut last_area,
            &receiver,
            &mut redraw,
            &mut budget,
        )
        .unwrap();
        assert_eq!(ui_state.prompt_plain_text(), text);
        assert_eq!(ui_state.welcome_animation_phase, phase);
        assert_eq!(input_receiver.len(), 1);
        assert_eq!(receiver.len(), 1);
        assert!(!budget.input_paint_barrier_pending());
        assert!(!should_draw_frame(redraw));
    }
}

#[test]
fn animation_coalescing_preserves_existing_draw_and_startup_barriers() {
    let mut budget = DrainLoopBudgetState::default();
    assert!(!budget.defer_animation_draw_for_queued_input(false, true, false));
    assert!(!budget.defer_animation_draw_for_queued_input(true, false, false));
    assert!(!budget.defer_animation_draw_for_queued_input(true, true, true));
    assert!(!budget.input_paint_barrier_pending());

    let outcome = DrainOutcome {
        exhausted: true,
        result: DrainResult {
            changed: true,
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(budget.apply_outcome(&outcome));
    assert!(!budget.defer_animation_draw_for_queued_input(true, true, false));
    assert!(!budget.should_drain_at_loop_top());
    assert!(budget.after_draw());

    let mut redraw = RedrawIntent::None;
    let received = Instant::now();
    budget.request_input_paint_at(&mut redraw, received);
    assert!(!budget.defer_animation_draw_for_queued_input(true, true, false));
    assert_eq!(budget.input_paint_started, Some(received));
    assert!(budget.input_paint_barrier_pending());
}

#[test]
fn selected_prompt_copy_action_uses_clipboard_success_and_failure_toasts() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState::default();
    let mut autocomplete_candidates = Vec::new();

    let mut success = TestClipboard {
        succeed: true,
        copied: Vec::new(),
    };
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut success);
    assert!(matches!(
        app.apply_input_action(
            input::InputAction::CopySelectedPrompt("selected".to_string()),
            &mut ui_state,
            &mut context,
        ),
        actions::AppControlFlow::Continue
    ));
    assert_eq!(success.copied, vec!["selected"]);
    assert_eq!(
        ui_state.toast.as_ref().map(|toast| toast.message.as_str()),
        Some("Copied to clipboard")
    );

    let mut failure = TestClipboard {
        succeed: false,
        copied: Vec::new(),
    };
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut failure);
    assert!(matches!(
        app.apply_input_action(
            input::InputAction::CopySelectedPrompt("selected".to_string()),
            &mut ui_state,
            &mut context,
        ),
        actions::AppControlFlow::Continue
    ));
    assert_eq!(failure.copied, vec!["selected"]);
    assert_eq!(
        ui_state.toast.as_ref().map(|toast| toast.message.as_str()),
        Some("Clipboard copy failed")
    );

    ui_state.toast = None;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut failure);
    assert!(matches!(
        app.apply_input_action(
            input::InputAction::CopySelectedPrompt(String::new()),
            &mut ui_state,
            &mut context,
        ),
        actions::AppControlFlow::Continue
    ));
    assert_eq!(failure.copied, vec!["selected"]);
    assert!(ui_state.toast.is_none());
}

#[test]
fn oversized_prompt_burst_preserves_editor_state_and_modal_ownership() {
    let mut state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("draft", 3),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    state.insert_prompt_char('!', 1, 80);
    assert_eq!(state.undo_prompt_edit(), state::PromptEditResult::Changed);
    state.prompt_editor.start_selection_at(1);
    state.prompt_editor.update_selection_at(3);
    let before_text = state.prompt_plain_text();
    let before_cursor = state.prompt_cursor();
    let before_selection = state.prompt_selection_text();

    assert!(apply_prompt_key_burst_event(
        TerminalInputEvent::KeyBurstTooLarge,
        &mut state,
        test_area(),
        &[],
    ));
    assert_eq!(state.prompt_plain_text(), before_text);
    assert_eq!(state.prompt_cursor(), before_cursor);
    assert_eq!(state.prompt_selection_text(), before_selection);
    assert_eq!(state.status, state::PROMPT_TOO_LARGE_STATUS);
    assert_eq!(state.redo_prompt_edit(), state::PromptEditResult::Changed);

    let mut modal_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("draft", 5),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    modal_state.open_rewind_modal("rewind".to_string(), None, false);
    let modal_status = modal_state.status.clone();
    assert!(!apply_prompt_key_burst_event(
        TerminalInputEvent::KeyBurstTooLarge,
        &mut modal_state,
        test_area(),
        &[],
    ));
    assert_eq!(modal_state.prompt_plain_text(), "draft");
    assert_eq!(modal_state.status, modal_status);
    assert!(modal_state.rewind_modal_visible());
}

#[test]
fn accepted_prompt_burst_is_one_undo_step() {
    let mut state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let text = "aé\t\n界".to_string();
    assert!(apply_prompt_key_burst_event(
        TerminalInputEvent::KeyBurst(text.clone()),
        &mut state,
        test_area(),
        &[],
    ));
    assert_eq!(state.prompt_plain_text(), text);
    assert_eq!(state.undo_prompt_edit(), state::PromptEditResult::Changed);
    assert!(state.prompt_plain_text().is_empty());
    assert_eq!(state.undo_prompt_edit(), state::PromptEditResult::Unchanged);
}

#[test]
fn prompt_key_burst_autofocus_preserves_full_text_and_undo_grouping() {
    for modal in [None, Some('1'), Some('2'), Some('3')] {
        for text in ["Hello, world!", "7 + 2", "界é\t\nrest", "/n"] {
            let mut state = state::MissionControlState {
                focus_pane: state::TuiFocusPane::Transcript,
                show_help: true,
                ..Default::default()
            };
            if let Some(number) = modal {
                input::test_support::handle_key(
                    crossterm::event::KeyEvent::new(
                        crossterm::event::KeyCode::Char(number),
                        crossterm::event::KeyModifiers::ALT,
                    ),
                    &mut state,
                );
            }
            let before = state.top_modal();
            assert!(apply_prompt_key_burst_event(
                TerminalInputEvent::KeyBurst(text.to_string()),
                &mut state,
                test_area(),
                &[],
            ));
            assert!(state.prompt_accepts_input());
            assert_eq!(state.top_modal(), before);
            assert!(!state.show_help);
            assert_eq!(state.prompt_plain_text(), text);
            assert_eq!(state.undo_prompt_edit(), state::PromptEditResult::Changed);
            assert!(state.prompt_plain_text().is_empty());
            assert_eq!(state.undo_prompt_edit(), state::PromptEditResult::Unchanged);
        }
    }
}

#[test]
fn prompt_key_burst_autofocus_preserves_modal_and_paste_ownership() {
    let mut state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Transcript,
        ..Default::default()
    };
    for text in ["!hello", " hello", ""] {
        assert!(!apply_prompt_key_burst_event(
            TerminalInputEvent::KeyBurst(text.to_string()),
            &mut state,
            test_area(),
            &[],
        ));
    }
    assert_eq!(
        input::classify_paste_with_all_viewports(
            "/n",
            &state,
            viewports::paste_viewports(test_area(), &state),
            &[],
        ),
        input::InputCommand::None,
    );
    state.open_rewind_modal("rewind".to_string(), None, false);
    assert!(!apply_prompt_key_burst_event(
        TerminalInputEvent::KeyBurst("/n".to_string()),
        &mut state,
        test_area(),
        &[],
    ));
    assert_eq!(state.focus_pane, state::TuiFocusPane::Transcript);
    assert!(state.prompt_plain_text().is_empty());
    assert!(state.rewind_modal_visible());
}

#[test]
fn prompt_key_burst_uses_the_full_prospective_prompt_for_paste_collapse() {
    let payload = "one\ntwo\nthree";
    for prefix in ['/', '!'] {
        let mut state = state::MissionControlState {
            focus_pane: state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        state.insert_prompt_char(prefix, 1, 80);
        assert!(apply_prompt_key_burst_event(
            TerminalInputEvent::KeyBurst(payload.to_string()),
            &mut state,
            test_area(),
            &[],
        ));
        assert_eq!(
            state.prompt_editor.visible_text(),
            format!("{prefix}{payload}")
        );
    }
}

#[test]
fn accepted_modal_burst_uses_single_line_normalization() {
    let mut state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("draft", 0),
        ..Default::default()
    };
    state.open_connect_provider(Vec::new(), None);
    state.start_connect_custom_configuration();
    assert!(apply_prompt_key_burst_event(
        TerminalInputEvent::KeyBurst("Local\r\nProvider".to_string()),
        &mut state,
        test_area(),
        &[],
    ));

    assert_eq!(
        state
            .modals
            .connect_provider
            .as_ref()
            .unwrap()
            .label
            .value(),
        "Local Provider"
    );
    assert_eq!(state.prompt_plain_text(), "draft");
}

#[test]
fn accepted_large_prompt_burst_is_one_undo_step() {
    let mut state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let text = "x".repeat(crate::tui::prompt_editor::MAX_PROMPT_BYTES);
    assert!(apply_prompt_key_burst_event(
        TerminalInputEvent::KeyBurst(text.clone()),
        &mut state,
        test_area(),
        &[],
    ));
    assert_eq!(
        state.prompt_plain_text().len(),
        crate::tui::prompt_editor::MAX_PROMPT_BYTES
    );
    assert_eq!(state.undo_prompt_edit(), state::PromptEditResult::Changed);
    assert!(state.prompt_plain_text().is_empty());
}

#[test]
fn accepted_prompt_burst_refreshes_autocomplete_through_controller_reducer() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let candidates = vec![state::AutocompleteCandidate::slash_command(
        "new",
        "start a new session",
    )];
    let mut state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let command = classify_prompt_key_burst_event(
        TerminalInputEvent::KeyBurst("/n".to_string()),
        &state,
        test_area(),
        &candidates,
    )
    .expect("prompt burst command");
    let prompt_revision_before = state.prompt_content_revision();
    let mut autocomplete_candidates = candidates;
    let mut clipboard = TestClipboard {
        succeed: true,
        copied: Vec::new(),
    };
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

    let (flow, result) =
        app.reduce_input_command(command, &mut state, &mut context, prompt_revision_before);

    assert!(matches!(flow, actions::AppControlFlow::Continue));
    assert!(result.changed);
    assert_eq!(state.prompt_plain_text(), "/n");
    assert!(state.autocomplete_visible());
}

#[test]
fn input_paint_marker_keeps_earliest_coalesced_edit() {
    let first = Instant::now();
    let second = first + Duration::from_millis(1);
    let mut redraw_intent = RedrawIntent::None;
    let mut budget_state = DrainLoopBudgetState::default();

    budget_state.request_input_paint_at(&mut redraw_intent, second);
    budget_state.request_input_paint_at(&mut redraw_intent, first);

    assert_eq!(budget_state.input_paint_started, Some(first));
    assert!(budget_state.input_paint_barrier_pending());
    assert_eq!(budget_state.take_input_paint_started(), Some(first));
    assert_eq!(budget_state.input_paint_started, None);
}

#[test]
fn input_receipt_to_completed_test_backend_draw_stays_below_ci_ceiling() {
    // TestBackend covers the production-side input, bounded drain, state
    // projection, and completed Ratatui draw seam. It does not cover a
    // physical TTY write or flush, so this is intentionally a process
    // latency assertion rather than a terminal-device claim.
    let backend = ratatui::backend::TestBackend::new(80, 24);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    let mut ui_state = state::MissionControlState {
        provider: "openai".to_string(),
        model: "test-model".to_string(),
        focus_pane: state::TuiFocusPane::Prompt,
        perf: crate::tui::perf::TuiPerfCounters::with_enabled(true),
        ..Default::default()
    };
    let input_received_at = Instant::now();
    let prompt_revision_before = ui_state.prompt_content_revision();
    let _ = input::test_support::handle_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('x'),
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut ui_state,
    );
    assert_ne!(ui_state.prompt_content_revision(), prompt_revision_before);

    let (sender, receiver) = bounded::<TuiEvent>(1);
    sender.send(TuiEvent::Done).unwrap();
    let mut redraw_intent = RedrawIntent::None;
    let mut budget_state = DrainLoopBudgetState::default();
    budget_state.request_input_paint(
        &mut redraw_intent,
        tui_perf_enabled(&ui_state),
        input_received_at,
    );
    assert!(budget_state.input_paint_started.is_some());

    let post_drain = drain_tui_events_budgeted(&receiver, &mut ui_state, UI_DRAIN_BUDGET);
    assert!(post_drain.result.changed);
    if budget_state.apply_outcome(&post_drain) {
        redraw_intent.request_immediate();
    }

    let mut last_area = ratatui::layout::Rect::new(0, 0, 80, 24);
    draw_frame(
        &mut terminal,
        &mut ui_state,
        &mut last_area,
        &receiver,
        &mut redraw_intent,
        &mut budget_state,
    )
    .unwrap();

    assert_eq!(budget_state.input_paint_started, None);
    let snapshot = ui_state.perf.latest_snapshot().unwrap();
    assert_eq!(ui_state.status, "run complete");
    assert!(
        snapshot.last_prompt_edit_to_draw_us < 50_000,
        "input receipt took {} µs through post-drain completed TestBackend draw",
        snapshot.last_prompt_edit_to_draw_us
    );
}

#[test]
fn prompt_mutation_paints_before_control_drain() {
    let backend = ratatui::backend::TestBackend::new(80, 24);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    let mut ui_state = state::MissionControlState {
        provider: "openai".to_string(),
        model: "test-model".to_string(),
        focus_pane: state::TuiFocusPane::Prompt,
        status: "starting Mission Control…".to_string(),
        ..Default::default()
    };
    let input_received_at = Instant::now();
    let prompt_revision_before = ui_state.prompt_content_revision();
    let _ = input::test_support::handle_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('x'),
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut ui_state,
    );
    assert_ne!(ui_state.prompt_content_revision(), prompt_revision_before);

    let (sender, receiver) = bounded::<TuiEvent>(1);
    sender.send(TuiEvent::Done).unwrap();
    let mut redraw_intent = RedrawIntent::None;
    let mut budget_state = DrainLoopBudgetState::default();
    if ui_state.prompt_content_revision() != prompt_revision_before {
        budget_state.request_input_paint(
            &mut redraw_intent,
            tui_perf_enabled(&ui_state),
            input_received_at,
        );
    }
    assert!(budget_state.input_paint_barrier_pending());
    assert!(should_draw_frame(redraw_intent));

    let mut last_area = ratatui::layout::Rect::new(0, 0, 80, 24);
    let mut operations = Vec::new();
    if budget_state.input_paint_barrier_pending() {
        draw_frame(
            &mut terminal,
            &mut ui_state,
            &mut last_area,
            &receiver,
            &mut redraw_intent,
            &mut budget_state,
        )
        .unwrap();
        operations.push("draw");
    }
    operations.push("control-drain");
    let outcome = drain_tui_events_budgeted(
        &receiver,
        &mut ui_state,
        DrainBudget {
            max_events: 1,
            max_elapsed: Duration::from_secs(1),
        },
    );

    assert_eq!(operations, ["draw", "control-drain"]);
    assert!(outcome.result.changed);
    assert_eq!(ui_state.status, "run complete");
    assert!(!budget_state.input_paint_barrier_pending());
}
