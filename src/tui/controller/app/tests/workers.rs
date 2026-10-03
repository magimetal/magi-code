use super::*;

#[test]
fn cleanup_after_run_cancels_and_joins_provider_worker() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    app.active_run = true;
    app.worker = Some(WorkerState {
        shutdown_policy: WorkerShutdownPolicy::Cancel,
        handle: thread::spawn(move || {
            while !worker_cancel.load(Ordering::SeqCst) {
                thread::yield_now();
            }
        }),
        cancel: Arc::clone(&cancel),
        login_manual: None,
        outcome: Arc::new(WorkerOutcomeState::default()),
        outcome_reconciled: false,
        steering: crate::agent::steering::AgentSteering::default(),
        accepts_steering: true,
    });

    app.cleanup_after_run().unwrap();

    assert!(cancel.load(Ordering::SeqCst));
    assert!(!app.active_run);
    assert!(app.worker.is_none());
}

#[test]
fn auth_lock_does_not_block_picker_or_apply_after_cancel() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    app.config.paths.ensure_runtime_dirs().unwrap();
    let lock =
        crate::persistence::CrossProcessFileLock::acquire(&app.config.paths.auth_file).unwrap();
    let mut ui = state::MissionControlState::default();
    let start = Instant::now();
    app.open_connect_provider(&mut ui);
    assert!(start.elapsed() < Duration::from_millis(500));
    assert!(ui.modals.connect_provider.is_some());
    ui.modals.connect_provider = None;
    ui.status = "cancelled".into();
    drop(lock);
    let deadline = Instant::now() + Duration::from_secs(3);
    while app.auth_worker.is_some() && Instant::now() < deadline {
        app.reap_auth_worker(&mut ui);
        thread::sleep(Duration::from_millis(1));
    }
    assert!(app.auth_worker.is_none());
    assert!(ui.modals.connect_provider.is_none());
    assert_eq!(ui.status, "cancelled");
}

#[test]
fn auth_removal_lock_keeps_ui_responsive_and_reconciles_result() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(1);
    sender.try_send(TuiEvent::WorkerOutcomeReady).unwrap();
    let mut app = test_app(&temp, sender);
    app.config.paths.ensure_runtime_dirs().unwrap();
    let lock =
        crate::persistence::CrossProcessFileLock::acquire(&app.config.paths.auth_file).unwrap();
    let mut ui = state::MissionControlState::default();
    let start = Instant::now();
    app.remove_logout_provider(crate::providers::OPENAI_CODEX_PROVIDER, &mut ui);
    assert!(start.elapsed() < Duration::from_millis(500));
    assert!(app.active_run);
    drop(lock);
    let deadline = Instant::now() + Duration::from_secs(3);
    while app.auth_worker.is_some() && Instant::now() < deadline {
        app.reap_auth_worker(&mut ui);
        thread::sleep(Duration::from_millis(1));
    }
    assert!(app.auth_worker.is_none());
    assert!(!app.active_run);
    assert_ne!(ui.status, "removing provider credentials…");
    assert!(!app.reap_auth_worker(&mut ui));
}

#[test]
fn saturated_theme_save_reconciles_persistence_once() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(1);
    sender.try_send(TuiEvent::WorkerOutcomeReady).unwrap();
    let mut app = test_app(&temp, sender);
    let mut ui = state::MissionControlState::default();
    app.open_theme_picker(&mut ui);
    let deadline = Instant::now() + Duration::from_secs(3);
    while !app.theme_workers.is_empty() && Instant::now() < deadline {
        app.reap_theme_workers(&mut ui);
        thread::sleep(Duration::from_millis(1));
    }
    assert!(ui.theme_picker_switch_variant());
    assert_eq!(
        ui.modals.theme_picker.as_ref().unwrap().active_variant,
        opaline::ThemeVariant::Light
    );
    app.theme_cli_override = true;
    let id = ui.theme_picker_selected_id().unwrap();
    app.preview_theme(&id, &mut ui);
    app.save_theme(&mut ui);
    assert!(app.pending_theme_save.is_some());
    while !app.theme_workers.is_empty() && Instant::now() < deadline {
        app.reap_theme_workers(&mut ui);
        thread::sleep(Duration::from_millis(1));
    }
    assert!(app.pending_theme_save.is_none());
    assert!(!ui.theme_picker_visible());
    assert!(!app.theme_cli_override);
    assert_eq!(app.appearance.theme.id, id);
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&app.config.paths.settings_file).unwrap()).unwrap();
    assert_eq!(saved["interface"]["appearance"]["theme"], id);
    assert!(!app.reap_theme_workers(&mut ui));
}

#[test]
fn blocked_catalog_reopen_is_coalesced_and_shutdown_bounded() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let (release, blocked) = bounded::<()>(1);
    let (finished, completion) = bounded::<()>(1);
    app.theme_workers.push(ThemeWorker {
        request_id: 1,
        kind: ThemeWorkerKind::Catalog,
        handle: thread::spawn(move || {
            blocked.recv().unwrap();
            finished.send(()).unwrap();
            ThemeWorkerResult::Catalog(Err("cancelled read".into()))
        }),
    });
    let mut ui = state::MissionControlState::default();
    for _ in 0..30 {
        app.open_theme_picker(&mut ui);
        assert_eq!(app.theme_workers.len(), 1);
        assert_eq!(ui.theme_picker_catalog_request_id(), Some(1));
        app.cancel_theme(&mut ui);
    }
    let start = Instant::now();
    assert!(app.join_theme_workers_for_cleanup().is_empty());
    assert!(start.elapsed() < Duration::from_secs(1));
    release.send(()).unwrap();
    completion.recv_timeout(Duration::from_secs(1)).unwrap();
}
#[test]
fn cleanup_joins_theme_worker_after_terminal_restoration() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let guard = crate::tui::terminal::test_guard_with_restore_probe(Arc::clone(&calls)).unwrap();
    let worker_calls = Arc::clone(&calls);
    app.theme_workers.push(ThemeWorker {
        request_id: 1,
        kind: ThemeWorkerKind::Catalog,
        handle: thread::spawn(move || {
            while !worker_calls.lock().unwrap().contains(&"terminal restored") {
                thread::yield_now();
            }
            worker_calls.lock().unwrap().push("theme worker ran");
            ThemeWorkerResult::Catalog(Err("test catalog".into()))
        }),
    });
    drop(guard);
    app.cleanup_after_run().unwrap();
    let calls = calls.lock().unwrap();
    let restored = calls
        .iter()
        .position(|call| *call == "terminal restored")
        .unwrap();
    let worker = calls
        .iter()
        .position(|call| *call == "theme worker ran")
        .unwrap();
    assert!(
        worker > restored,
        "theme worker joined before terminal restoration: {calls:?}"
    );
}
#[test]
fn rejected_idle_command_restores_exact_prompt_snapshot() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.active_run = true;
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("/compact", 3),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let input::InputAction::Submit(prompt) = input::test_support::take_prompt_action(&mut ui_state)
    else {
        panic!("expected submit action");
    };
    assert!(ui_state.prompt_plain_text().is_empty());

    assert!(!app.submit(prompt, &mut ui_state, &receiver, test_area()));
    assert_eq!(ui_state.prompt_plain_text(), "/compact");
    assert_eq!(ui_state.prompt_cursor(), 3);
    assert_eq!(
        ui_state.transcript.back().map(String::as_str),
        Some("error: cannot compact while a prompt is running")
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn accepted_command_commits_prompt_snapshot() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("/help", 2),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let input::InputAction::Submit(prompt) = input::test_support::take_prompt_action(&mut ui_state)
    else {
        panic!("expected submit action");
    };

    assert!(!app.submit(prompt, &mut ui_state, &receiver, test_area()));
    assert!(ui_state.show_help);

    ui_state.restore_rejected_prompt("fallback".to_string());
    assert_eq!(ui_state.prompt_plain_text(), "fallback");
}
