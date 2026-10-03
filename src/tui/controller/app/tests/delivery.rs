use super::*;

#[test]
fn footer_branch_event_updates_branch_and_ignores_stale() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.pending_footer_git_branch_request_id = Some(2);
    let mut ui_state = state::MissionControlState::default();
    let mut stale = DrainResult::default();
    stale
        .footer_git_branch_loaded
        .push((1, Some("old".to_string())));
    assert!(!app.handle_footer_git_branch_drain(&mut ui_state, &stale));
    assert!(ui_state.footer_git_branch.is_none());

    let mut current = DrainResult::default();
    current
        .footer_git_branch_loaded
        .push((2, Some("main".to_string())));
    assert!(app.handle_footer_git_branch_drain(&mut ui_state, &current));
    assert_eq!(ui_state.footer_git_branch.as_deref(), Some("main"));
}

#[test]
fn footer_branch_refresh_does_not_queue_duplicate_pending_request() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);

    app.request_footer_git_branch_refresh();
    let request_id = app.next_footer_git_branch_request_id;
    assert_eq!(request_id, 1);
    assert_eq!(app.pending_footer_git_branch_request_id, Some(request_id));

    app.request_footer_git_branch_refresh();

    assert_eq!(app.next_footer_git_branch_request_id, request_id);
    assert_eq!(app.pending_footer_git_branch_request_id, Some(request_id));

    let event = receiver.recv_timeout(Duration::from_secs(1)).unwrap();
    let mut ui_state = state::MissionControlState::default();
    let mut drain_result = DrainResult::default();
    apply_control_event_to_state(&mut ui_state, event, &mut drain_result);
    assert!(drain_result.footer_git_branch_loaded.is_empty());
    assert!(!app.handle_footer_git_branch_drain(&mut ui_state, &drain_result));
    assert!(app.pending_footer_git_branch_request_id.is_none());
    assert!(receiver.try_recv().is_err());
}

#[test]
fn footer_branch_refresh_recovers_without_wake_delivery() {
    for disconnected in [false, true] {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::create_dir(temp.path().join(".git")).unwrap();
        std::fs::write(temp.path().join(".git/HEAD"), "ref: refs/heads/recovered\n").unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(1);
        sender.send(TuiEvent::WorkerOutcomeReady).unwrap();
        let receiver = if disconnected { None } else { Some(receiver) };
        let mut app = test_app(&temp, sender);
        app.request_footer_git_branch_refresh();
        let deadline = Instant::now() + Duration::from_secs(1);
        while !app.footer_git_branch_worker.as_ref().unwrap().is_finished() {
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        let mut ui_state = state::MissionControlState::default();
        assert!(app.handle_footer_git_branch_drain(&mut ui_state, &DrainResult::default()));
        assert_eq!(ui_state.footer_git_branch.as_deref(), Some("recovered"));
        assert!(app.pending_footer_git_branch_request_id.is_none());
        assert!(app.footer_git_branch_worker.is_none());
        app.request_footer_git_branch_refresh();
        assert_eq!(app.next_footer_git_branch_request_id, 2);
        drop(receiver);
        app.cleanup_after_run().unwrap();
        assert!(app.footer_git_branch_worker.is_none());
        assert!(app.pending_footer_git_branch_request_id.is_none());
    }
}

#[test]
fn retained_critical_snapshot_is_bounded_and_drains_before_refilled_queue() {
    let (sender, receiver) = bounded::<TuiEvent>(4);
    for worker_id in 0..4 {
        sender
            .try_send(TuiEvent::SessionTitleUpdated {
                session_id: worker_id.to_string(),
                title: "retained".into(),
            })
            .unwrap();
    }
    let mut pending = VecDeque::new();
    preserve_critical_tui_events(&receiver, &mut pending);
    for worker_id in 4..8 {
        sender
            .try_send(TuiEvent::SessionTitleUpdated {
                session_id: worker_id.to_string(),
                title: "live".into(),
            })
            .unwrap();
    }
    preserve_critical_tui_events(&receiver, &mut pending);
    assert_eq!(pending.len(), 4);
    assert_eq!(receiver.len(), 4);
    let mut ui_state = state::MissionControlState::default();
    let mut seen = Vec::new();
    for _ in 0..4 {
        let drained = drain_tui_events_with_pending(
            &receiver,
            &mut pending,
            &mut ui_state,
            DrainBudget {
                max_events: 2,
                max_elapsed: Duration::from_secs(1),
            },
        );
        assert_eq!(drained.processed, 2);
        seen.extend(
            drained
                .result
                .session_title_updated
                .into_iter()
                .map(|(id, _)| id),
        );
    }
    assert_eq!(seen, (0..8).map(|id| id.to_string()).collect::<Vec<_>>());
    assert!(pending.is_empty());
    assert!(receiver.is_empty());
}

#[test]
fn retained_critical_drain_obeys_elapsed_budget_before_live_queue() {
    let (sender, receiver) = bounded::<TuiEvent>(1);
    sender
        .try_send(TuiEvent::SessionTitleUpdated {
            session_id: "3".into(),
            title: "live".into(),
        })
        .unwrap();
    let mut pending = VecDeque::from([
        TuiEvent::SessionTitleUpdated {
            session_id: "1".into(),
            title: "first".into(),
        },
        TuiEvent::SessionTitleUpdated {
            session_id: "2".into(),
            title: "second".into(),
        },
    ]);
    let drained = drain_tui_events_with_pending(
        &receiver,
        &mut pending,
        &mut state::MissionControlState::default(),
        DrainBudget {
            max_events: 128,
            max_elapsed: Duration::ZERO,
        },
    );
    assert!(drained.exhausted);
    assert_eq!(
        drained.result.session_title_updated,
        vec![("1".into(), "first".into())]
    );
    assert_eq!(pending.len(), 1);
    assert_eq!(receiver.len(), 1);
}

#[test]
fn app_loop_draws_between_budgeted_chunks_under_full_receiver() {
    let (sender, receiver) = bounded::<TuiEvent>(4);
    for _ in 0..4 {
        sender.send(TuiEvent::Done).unwrap();
    }
    let mut ui_state = state::MissionControlState::default();
    let mut redraw_intent = RedrawIntent::None;
    let mut budget_state = DrainLoopBudgetState::default();

    let outcome = drain_tui_events_budgeted(
        &receiver,
        &mut ui_state,
        DrainBudget {
            max_events: 2,
            max_elapsed: Duration::from_secs(1),
        },
    );
    if budget_state.apply_outcome(&outcome) {
        redraw_intent.request_immediate();
    }

    assert!(outcome.exhausted);
    assert_eq!(receiver.len(), 2);
    assert!(!budget_state.should_drain_at_loop_top());
    assert!(should_draw_frame(redraw_intent));
    assert!(budget_state.after_draw());
    assert!(budget_state.should_drain_at_loop_top());
}

#[test]
fn submit_defers_finished_worker_until_bounded_reconciliation() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender.clone());
    let cancel = Arc::new(AtomicBool::new(false));
    let outcome = Arc::new(WorkerOutcomeState::default());
    let handle = thread::spawn(|| {});
    while !handle.is_finished() {
        thread::yield_now();
    }
    app.active_run = true;
    send_completion(&sender, &outcome, None);
    app.worker = Some(WorkerState {
        shutdown_policy: WorkerShutdownPolicy::Cancel,
        handle,
        cancel,
        login_manual: None,
        outcome,
        outcome_reconciled: false,
        steering: crate::agent::steering::AgentSteering::default(),
        accepts_steering: true,
    });

    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("next prompt", "next prompt".len()),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    ui_state.start_running_prompt("previous prompt".to_string());
    let input::InputAction::Submit(prompt) = input::test_support::take_prompt_action(&mut ui_state)
    else {
        panic!("expected prompt submission");
    };

    assert!(!app.submit(prompt, &mut ui_state, &receiver, test_area()));
    assert_eq!(ui_state.prompt_plain_text(), "next prompt");
    assert_eq!(ui_state.prompt_cursor(), "next prompt".len());
    assert_eq!(
        ui_state.status,
        "previous prompt worker still shutting down"
    );
    assert!(ui_state.running_prompt.is_some());
    assert!(app.worker.is_some());
    assert!(app.active_run);
    assert!(matches!(
        receiver.try_recv(),
        Ok(TuiEvent::RunFinished { .. })
    ));

    app.cleanup_after_run().unwrap();
}

#[test]
fn submit_succeeds_after_bounded_reconciliation_finishes_worker() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender.clone());
    let cancel = Arc::new(AtomicBool::new(false));
    let outcome = Arc::new(WorkerOutcomeState::default());
    let worker_id = outcome.worker_id();
    let handle = thread::spawn(|| {});
    while !handle.is_finished() {
        thread::yield_now();
    }
    app.active_run = true;
    send_completion(&sender, &outcome, None);
    app.worker = Some(WorkerState {
        shutdown_policy: WorkerShutdownPolicy::Cancel,
        handle,
        cancel,
        login_manual: None,
        outcome,
        outcome_reconciled: false,
        steering: crate::agent::steering::AgentSteering::default(),
        accepts_steering: true,
    });

    let mut ui_state = state::MissionControlState {
        active_worker_id: Some(worker_id),
        ..Default::default()
    };
    let drain = drain_tui_events_budgeted(&receiver, &mut ui_state, UI_DRAIN_BUDGET);
    assert!(drain.result.run_finished);
    assert!(app.join_completed_worker(&mut ui_state));
    assert!(app.worker.is_none());
    assert!(!app.active_run);

    assert!(app.submit(
        "next prompt".to_string(),
        &mut ui_state,
        &receiver,
        test_area()
    ));
    assert!(app.worker.is_some());
    assert!(app.active_run);

    app.cleanup_after_run().unwrap();
}

#[test]
fn bounded_drain_keeps_old_worker_until_matching_completion_and_ignores_stale_marker() {
    let temp = tempfile::TempDir::new().unwrap();
    let capacity = UI_DRAIN_BUDGET.max_events + 3;
    let (sender, receiver) = bounded::<TuiEvent>(capacity);
    let old_outcome = Arc::new(WorkerOutcomeState::default());
    let old_worker_outcome = Arc::clone(&old_outcome);
    for _ in 0..=UI_DRAIN_BUDGET.max_events {
        sender.send(TuiEvent::Done).unwrap();
    }
    let old_sender = sender.clone();
    let old_handle = thread::spawn(move || {
        send_completion(&old_sender, &old_worker_outcome, None);
    });
    while !old_handle.is_finished() {
        thread::yield_now();
    }
    let old_worker_id = old_outcome.worker_id();

    let mut app = test_app(&temp, sender.clone());
    app.active_run = true;
    app.worker = Some(WorkerState {
        shutdown_policy: WorkerShutdownPolicy::Cancel,
        handle: old_handle,
        cancel: Arc::new(AtomicBool::new(false)),
        login_manual: None,
        outcome: old_outcome,
        outcome_reconciled: false,
        steering: crate::agent::steering::AgentSteering::default(),
        accepts_steering: true,
    });
    let mut ui_state = state::MissionControlState::default();
    ui_state.start_running_prompt("old prompt".to_string());
    ui_state.active_worker_id = Some(old_worker_id);
    let input_events = TerminalInputBridge::spawn();
    let mut drain_budget_state = DrainLoopBudgetState::default();

    let mut first = drain_tui_events_budgeted(&receiver, &mut ui_state, UI_DRAIN_BUDGET);
    assert_eq!(first.processed, UI_DRAIN_BUDGET.max_events);
    assert!(!first.result.run_finished);
    process_test_post_drain(
        &mut app,
        &mut ui_state,
        &receiver,
        &input_events,
        &mut drain_budget_state,
        &mut first,
    );
    assert!(app.worker.is_some());
    assert!(app.active_run);

    ui_state.set_prompt_text("next prompt", "next prompt".len());
    assert!(!app.submit(
        "next prompt".to_string(),
        &mut ui_state,
        &receiver,
        test_area(),
    ));
    assert!(app.worker.is_some());
    assert!(app.active_run);

    let mut second = drain_tui_events_budgeted(&receiver, &mut ui_state, UI_DRAIN_BUDGET);
    assert!(second.result.run_finished);
    assert_eq!(second.result.run_finished_worker_ids, vec![old_worker_id]);
    process_test_post_drain(
        &mut app,
        &mut ui_state,
        &receiver,
        &input_events,
        &mut drain_budget_state,
        &mut second,
    );
    assert!(app.worker.is_none());
    assert!(!app.active_run);

    sender
        .send(TuiEvent::RunFinished {
            worker_id: old_worker_id,
            final_event: Some(Box::new(TuiEvent::Error(
                "stale old completion".to_string(),
            ))),
        })
        .unwrap();
    assert!(app.submit(
        "new prompt".to_string(),
        &mut ui_state,
        &receiver,
        test_area(),
    ));
    let new_worker_id = app.worker.as_ref().unwrap().outcome.worker_id();
    assert_ne!(new_worker_id, old_worker_id);
    assert!(app.active_run);

    let mut stale = drain_tui_events_budgeted(
        &receiver,
        &mut ui_state,
        DrainBudget {
            max_events: 1,
            max_elapsed: Duration::from_secs(1),
        },
    );
    assert_eq!(stale.processed, 1);
    assert!(!stale.result.run_finished);
    process_test_post_drain(
        &mut app,
        &mut ui_state,
        &receiver,
        &input_events,
        &mut drain_budget_state,
        &mut stale,
    );
    assert!(app.active_run);
    assert_eq!(ui_state.active_worker_id, Some(new_worker_id));
    assert_eq!(
        ui_state
            .running_prompt
            .as_ref()
            .map(|prompt| prompt.text.as_str()),
        Some("new prompt")
    );

    app.cleanup_after_run().unwrap();
}
