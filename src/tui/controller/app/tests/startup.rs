use super::*;

#[test]
fn release_notes_normal_session_launch_loads_notes() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, _) = bounded(4);
    let session = SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap()
        .admit_standalone_writer()
        .unwrap();
    let mut app = test_app_with_launch(&temp, sender, None, Some(session), false);
    assert!(app.state.active_session_id().is_some());
    app.release_notes = crate::tui::release_notes::WelcomeReleaseNotes::start_for_release(
        app.config.paths.clone(),
        app.release_notes_eligible,
        "1.2.3",
        "Fixture notes",
    );
    let mut state = state::MissionControlState::default();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !app.release_notes.poll(&mut state) {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(state.release_notes, Some("Fixture notes"));
    app.cleanup_after_run().unwrap();
}

#[test]
fn release_notes_restart_submission_reveals_history_and_runs_command() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, receiver) = bounded(4);
    let mut app = test_app(&temp, sender);
    let mut state = state::MissionControlState {
        update_restart_welcome: true,
        release_notes: Some("Fixture notes"),
        ..Default::default()
    };
    state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
        text: "Restored question".into(),
    });
    let history: Vec<_> = state.transcript.iter().cloned().collect();
    assert!(!app.submit("/help".into(), &mut state, &receiver, test_area()));
    assert!(state.release_notes.is_none());
    assert!(!state.update_restart_welcome);
    assert!(!state.release_notes_displayed.get());
    assert_eq!(
        state.transcript.iter().cloned().collect::<Vec<_>>(),
        history
    );
    assert!(state.show_help);
}

#[test]
fn release_notes_resumed_empty_session_and_initial_prompt_are_ineligible() {
    let temp = tempfile::tempdir().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    for (prompt, resumed) in [(None, true), (Some("hello".into()), false)] {
        let (sender, _) = bounded(4);
        let app = test_app_with_launch(&temp, sender, prompt, Some(session.clone()), resumed);
        assert!(!app.release_notes_eligible);
    }
}

#[test]
fn release_notes_cleanup_joins_worker_after_terminal_restoration() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, _) = bounded(4);
    let mut app = test_app(&temp, sender);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let guard = crate::tui::terminal::test_guard_with_restore_probe(Arc::clone(&calls)).unwrap();
    let worker_calls = Arc::clone(&calls);
    app.release_notes = crate::tui::release_notes::WelcomeReleaseNotes::with_test_worker(
        thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(3);
            while !worker_calls.lock().unwrap().contains(&"terminal restored") {
                assert!(Instant::now() < deadline);
                thread::yield_now();
            }
            worker_calls
                .lock()
                .unwrap()
                .push("release notes worker finished");
            Ok(())
        }),
    );
    drop(guard);
    app.cleanup_after_run().unwrap();
    assert!(
        calls
            .lock()
            .unwrap()
            .ends_with(&["terminal restored", "release notes worker finished"])
    );
}

#[test]
fn startup_readiness_defers_simultaneous_enter_until_queue_paint_and_fence() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    app.pending_initial_prompt = Some("initial".to_string());
    app.initialize_startup_prompt_queue(true);
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("initial", "initial".len()),
        focus_pane: state::TuiFocusPane::Prompt,
        pending_startup_critical_request_id: Some(1),
        ..Default::default()
    };
    let mut drain_outcome = DrainOutcome::default();
    drain_outcome
        .result
        .startup_critical_loaded
        .push((1, Ok(test_startup_critical())));
    let mut autocomplete_candidates = Vec::new();
    let mut pending_input_events = VecDeque::from([TerminalInputEvent::Event(
        crossterm::event::Event::Key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Enter,
            crossterm::event::KeyModifiers::NONE,
        )),
    )]);
    let (_test_input_sender, test_input_receiver) = bounded::<TerminalInputEvent>(1);
    let input_events = TerminalInputBridge::spawn();
    let mut drain_budget_state = DrainLoopBudgetState::default();

    app.process_post_drain(
        &mut ui_state,
        &mut drain_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();

    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert_eq!(app.deferred_startup_critical_loaded.len(), 1);
    assert_eq!(pending_input_events.len(), 1);
    assert!(
        app.pending_startup_prompt
            .as_ref()
            .is_some_and(|pending| pending.initial_candidate)
    );

    let TerminalInputEvent::Event(crossterm::event::Event::Key(key)) =
        pending_input_events.pop_front().unwrap()
    else {
        panic!("expected simultaneous Enter event");
    };
    app.consume_startup_input_boundary_event();
    let prompt_revision_before = ui_state.prompt_content_revision();
    let action = input::test_support::handle_key(key, &mut ui_state);
    app.mark_initial_prompt_input(
        ui_state.prompt_content_revision() != prompt_revision_before,
        Some(&action),
        &mut ui_state,
    );
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut action_context =
        action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);
    assert!(matches!(
        app.apply_input_action(action, &mut ui_state, &mut action_context),
        actions::AppControlFlow::Continue
    ));
    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert!(ui_state.prompt_plain_text().is_empty());
    assert!(app.pending_startup_prompt.as_ref().is_some_and(|pending| {
        pending.prompt == "initial" && !pending.initial_candidate && !pending.painted
    }));
    assert!(app.worker.is_none());

    let backend = ratatui::backend::TestBackend::new(80, 24);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    let mut last_area = test_area();
    let mut redraw_intent = RedrawIntent::None;
    draw_frame(
        &mut terminal,
        &mut ui_state,
        &mut last_area,
        &receiver,
        &mut redraw_intent,
        &mut drain_budget_state,
    )
    .unwrap();
    app.mark_pending_startup_prompt_painted();

    let (fence_sender, fence_receiver) = bounded(1);
    app.initial_prompt_flush_ack = Some(fence_receiver);
    let mut readiness_outcome = DrainOutcome::default();
    app.process_post_drain(
        &mut ui_state,
        &mut readiness_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: last_area,
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();

    assert_eq!(app.startup_readiness, StartupReadiness::Ready);
    assert!(app.deferred_startup_critical_loaded.is_empty());
    assert!(app.pending_startup_prompt.is_some());
    assert!(app.initial_prompt_flush_ack.is_some());
    fence_sender.send(()).unwrap();

    let deadline = Instant::now() + Duration::from_secs(1);
    let mut launches = 0;
    while launches == 0 {
        match app
            .submit_initial_prompt_if_ready(
                &mut ui_state,
                &receiver,
                last_area,
                &test_input_receiver,
                &mut pending_input_events,
            )
            .unwrap()
        {
            Some(actions::AppControlFlow::Continue) => launches += 1,
            Some(actions::AppControlFlow::Exit) => panic!("queued prompt exited the app"),
            None => {
                assert!(
                    Instant::now() < deadline,
                    "startup fence did not acknowledge"
                );
                thread::yield_now();
            }
        }
    }
    assert_eq!(launches, 1);
    assert!(app.pending_startup_prompt.is_none());
    assert!(app.active_run);
    assert!(app.worker.is_some());
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            last_area,
            &test_input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );

    app.cleanup_after_run().unwrap();
}

#[test]
fn startup_readiness_boundary_is_finite_when_input_is_replenished() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let mut ui_state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Prompt,
        pending_startup_critical_request_id: Some(1),
        ..Default::default()
    };
    assert!(!app.submit(
        "queued prompt".to_string(),
        &mut ui_state,
        &receiver,
        test_area(),
    ));
    app.mark_pending_startup_prompt_painted();
    ui_state.set_prompt_text("draft", "draft".len());

    let enter_event = || {
        TerminalInputEvent::Event(crossterm::event::Event::Key(
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Enter,
                crossterm::event::KeyModifiers::NONE,
            ),
        ))
    };
    let mut pending_input_events = VecDeque::from([enter_event()]);
    let (input_sender, input_receiver) = bounded::<TerminalInputEvent>(8);
    let input_events = TerminalInputBridge::spawn();
    let mut drain_budget_state = DrainLoopBudgetState::default();
    let mut drain_outcome = DrainOutcome::default();
    drain_outcome
        .result
        .startup_critical_loaded
        .push((1, Ok(test_startup_critical())));
    let mut autocomplete_candidates = Vec::new();

    app.process_post_drain(
        &mut ui_state,
        &mut drain_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();
    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert_eq!(
        app.startup_input_boundary,
        Some(StartupInputBoundary { remaining: 1 })
    );
    assert_eq!(app.deferred_startup_critical_loaded.len(), 1);

    let TerminalInputEvent::Event(crossterm::event::Event::Key(key)) =
        pending_input_events.pop_front().unwrap()
    else {
        panic!("expected boundary Enter event");
    };
    app.consume_startup_input_boundary_event();
    let prompt_revision_before = ui_state.prompt_content_revision();
    let action = input::test_support::handle_key(key, &mut ui_state);
    app.mark_initial_prompt_input(
        ui_state.prompt_content_revision() != prompt_revision_before,
        Some(&action),
        &mut ui_state,
    );
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut action_ctx = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);
    assert!(matches!(
        app.apply_input_action(action, &mut ui_state, &mut action_ctx),
        actions::AppControlFlow::Continue
    ));
    assert_eq!(
        app.pending_startup_prompt
            .as_ref()
            .map(|pending| pending.prompt.as_str()),
        Some("queued prompt")
    );
    assert_eq!(ui_state.prompt_plain_text(), "draft");
    assert!(!app.active_run);
    assert!(app.worker.is_none());

    // These events arrived after the boundary. They must be handled as
    // later draft input, not extend Loading or replace the queued prompt.
    for _ in 0..8 {
        pending_input_events.push_back(enter_event());
    }
    let (readiness_fence_sender, readiness_fence_receiver) = bounded(1);
    app.initial_prompt_flush_ack = Some(readiness_fence_receiver);
    let mut readiness_outcome = DrainOutcome::default();
    app.process_post_drain(
        &mut ui_state,
        &mut readiness_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();

    assert_eq!(app.startup_readiness, StartupReadiness::Ready);
    assert!(app.startup_input_boundary.is_none());
    assert!(app.deferred_startup_critical_loaded.is_empty());
    assert_eq!(pending_input_events.len(), 8);
    assert_eq!(
        app.pending_startup_prompt
            .as_ref()
            .map(|pending| pending.prompt.as_str()),
        Some("queued prompt")
    );
    assert!(!app.active_run);

    readiness_fence_sender.send(()).unwrap();
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    for _ in 0..8 {
        let TerminalInputEvent::Event(crossterm::event::Event::Key(key)) =
            pending_input_events.pop_front().unwrap()
        else {
            panic!("expected replenished Enter event");
        };
        app.consume_startup_input_boundary_event();
        let prompt_revision_before = ui_state.prompt_content_revision();
        let action = input::test_support::handle_key(key, &mut ui_state);
        app.mark_initial_prompt_input(
            ui_state.prompt_content_revision() != prompt_revision_before,
            Some(&action),
            &mut ui_state,
        );
        let mut clipboard = input::clipboard::Osc52Clipboard;
        let mut action_ctx =
            action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);
        assert!(matches!(
            app.apply_input_action(action, &mut ui_state, &mut action_ctx),
            actions::AppControlFlow::Continue
        ));
        assert_eq!(
            app.pending_startup_prompt
                .as_ref()
                .map(|pending| pending.prompt.as_str()),
            Some("queued prompt")
        );
        assert!(!app.active_run);
    }

    // The already-completed fence was consumed while the refill was
    // pending. A new fence is required before the immutable prompt can
    // launch, and it can launch only once.
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    let (fence_sender, fence_receiver) = bounded(1);
    fence_sender.send(()).unwrap();
    app.initial_prompt_flush_ack = Some(fence_receiver);
    assert!(matches!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap(),
        Some(actions::AppControlFlow::Continue)
    ));
    assert!(app.active_run);
    assert!(app.worker.is_some());
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );

    app.cleanup_after_run().unwrap();
    drop(input_sender);
}

#[test]
fn startup_readiness_routes_one_key_burst_without_replacing_queued_prompt() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let mut ui_state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Prompt,
        pending_startup_critical_request_id: Some(1),
        ..Default::default()
    };
    assert!(!app.submit(
        "queued prompt".to_string(),
        &mut ui_state,
        &receiver,
        test_area(),
    ));
    ui_state.set_prompt_text("draft", "draft".len());

    let mut pending_input_events =
        VecDeque::from([TerminalInputEvent::KeyBurst(" +burst".to_string())]);
    let input_events = TerminalInputBridge::spawn();
    let mut drain_budget_state = DrainLoopBudgetState::default();
    let mut drain_outcome = DrainOutcome::default();
    drain_outcome
        .result
        .startup_critical_loaded
        .push((1, Ok(test_startup_critical())));
    let mut autocomplete_candidates = Vec::new();

    app.process_post_drain(
        &mut ui_state,
        &mut drain_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();

    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert_eq!(
        app.startup_input_boundary,
        Some(StartupInputBoundary { remaining: 1 })
    );
    assert_eq!(app.deferred_startup_critical_loaded.len(), 1);
    assert!(app.pending_startup_prompt.as_ref().is_some_and(|pending| {
        pending.prompt == "queued prompt" && !pending.painted && !pending.initial_candidate
    }));

    let event = pending_input_events.pop_front().unwrap();
    app.consume_startup_input_boundary_event();
    let prompt_revision_before = ui_state.prompt_content_revision();
    assert!(apply_prompt_key_burst_event(
        event,
        &mut ui_state,
        test_area(),
        &autocomplete_candidates,
    ));
    app.mark_initial_prompt_input(
        ui_state.prompt_content_revision() != prompt_revision_before,
        None,
        &mut ui_state,
    );

    assert_eq!(ui_state.prompt_plain_text(), "draft +burst");
    assert_eq!(
        app.pending_startup_prompt
            .as_ref()
            .map(|pending| pending.prompt.as_str()),
        Some("queued prompt")
    );
    assert_eq!(
        app.startup_input_boundary,
        Some(StartupInputBoundary { remaining: 0 })
    );
    assert_eq!(app.deferred_startup_critical_loaded.len(), 1);
    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert!(!app.active_run);
    assert!(app.worker.is_none());

    let mut readiness_outcome = DrainOutcome::default();
    app.process_post_drain(
        &mut ui_state,
        &mut readiness_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();

    assert_eq!(app.startup_readiness, StartupReadiness::Ready);
    assert!(app.initial_prompt_flush_ack.is_none());
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_events.receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );

    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
    let mut last_area = test_area();
    let mut redraw_intent = RedrawIntent::None;
    draw_frame(
        &mut terminal,
        &mut ui_state,
        &mut last_area,
        &receiver,
        &mut redraw_intent,
        &mut drain_budget_state,
    )
    .unwrap();
    app.mark_pending_startup_prompt_painted();
    let (_fence_sender, fence_receiver) = bounded(1);
    app.initial_prompt_flush_ack = Some(fence_receiver);
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            last_area,
            &input_events.receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    assert!(!app.active_run);
    assert!(app.worker.is_none());
}

#[test]
fn startup_readiness_routes_oversized_burst_without_prompt_mutation_or_fence_bypass() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let mut ui_state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Prompt,
        pending_startup_critical_request_id: Some(1),
        ..Default::default()
    };
    assert!(!app.submit(
        "queued prompt".to_string(),
        &mut ui_state,
        &receiver,
        test_area(),
    ));
    ui_state.set_prompt_text("draft", "draft".len());
    let before_text = ui_state.prompt_plain_text();
    let before_cursor = ui_state.prompt_cursor();
    let before_selection = ui_state.prompt_selection_text();
    let before_revision = ui_state.prompt_content_revision();

    let mut pending_input_events = VecDeque::from([TerminalInputEvent::KeyBurstTooLarge]);
    let input_events = TerminalInputBridge::spawn();
    let mut drain_budget_state = DrainLoopBudgetState::default();
    let mut drain_outcome = DrainOutcome::default();
    drain_outcome
        .result
        .startup_critical_loaded
        .push((1, Ok(test_startup_critical())));
    let mut autocomplete_candidates = Vec::new();

    app.process_post_drain(
        &mut ui_state,
        &mut drain_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();

    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert_eq!(
        app.startup_input_boundary,
        Some(StartupInputBoundary { remaining: 1 })
    );
    assert_eq!(app.deferred_startup_critical_loaded.len(), 1);

    let event = pending_input_events.pop_front().unwrap();
    app.consume_startup_input_boundary_event();
    assert!(apply_prompt_key_burst_event(
        event,
        &mut ui_state,
        test_area(),
        &autocomplete_candidates,
    ));

    assert_eq!(ui_state.status, state::PROMPT_TOO_LARGE_STATUS);
    assert_eq!(ui_state.prompt_plain_text(), before_text);
    assert_eq!(ui_state.prompt_cursor(), before_cursor);
    assert_eq!(ui_state.prompt_selection_text(), before_selection);
    assert_eq!(ui_state.prompt_content_revision(), before_revision);
    assert_eq!(
        app.pending_startup_prompt
            .as_ref()
            .map(|pending| pending.prompt.as_str()),
        Some("queued prompt")
    );
    assert_eq!(
        app.startup_input_boundary,
        Some(StartupInputBoundary { remaining: 0 })
    );
    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert!(!app.active_run);
    assert!(app.worker.is_none());

    let mut readiness_outcome = DrainOutcome::default();
    app.process_post_drain(
        &mut ui_state,
        &mut readiness_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();

    assert_eq!(app.startup_readiness, StartupReadiness::Ready);
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_events.receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );

    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
    let mut last_area = test_area();
    let mut redraw_intent = RedrawIntent::None;
    draw_frame(
        &mut terminal,
        &mut ui_state,
        &mut last_area,
        &receiver,
        &mut redraw_intent,
        &mut drain_budget_state,
    )
    .unwrap();
    app.mark_pending_startup_prompt_painted();
    let (_fence_sender, fence_receiver) = bounded(1);
    app.initial_prompt_flush_ack = Some(fence_receiver);
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            last_area,
            &input_events.receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    assert!(!app.active_run);
    assert!(app.worker.is_none());
}
