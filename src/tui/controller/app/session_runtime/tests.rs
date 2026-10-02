use super::super::tests::{test_app, test_area};
use super::*;

#[test]
fn concurrent_shell_runs_keep_roots_models_output_and_settings_when_selection_changes() {
    let temp = tempfile::tempdir().unwrap();
    let first_root = temp.path().join("first");
    let second_root = temp.path().join("second");
    std::fs::create_dir_all(&first_root).unwrap();
    std::fs::create_dir_all(&second_root).unwrap();
    let (sender, _receiver) = bounded(16);
    let mut app = test_app(&temp, sender);
    let paths = app.config.paths.clone();
    let settings = serde_json::from_value(serde_json::json!({
        "providers": {"custom": {"local": {
            "label": "Local", "base_url": "http://127.0.0.1:1/v1"
        }}}
    }))
    .unwrap();
    crate::config::write_settings(&paths, &settings).unwrap();
    crate::model_catalog::write_catalog_cache_for_configured_provider(
        &paths,
        "local",
        &[crate::model_catalog::ModelCatalogEntry::new(
            "local",
            "selected-model",
        )],
    )
    .unwrap();
    let global_before = std::fs::read(&paths.settings_file).unwrap();
    app.state.cwd = first_root.clone();
    app.state.current_session = Some(app.state.session_manager.create().unwrap());
    app.state.model = "first-model".into();
    app.config.model = Some("first-model".into());
    app.settings.tools.view_image.absolute_paths = false;
    let first_session = app.state.current_session.clone().unwrap();
    let mut ui = app.initial_ui_state(None);
    app.submit_conversation_prompt(
        "!sleep 0.3; pwd; printf first-output".into(),
        &mut ui,
        crate::output::InvocationMode::MissionControl,
    );
    let first_cancel = app.worker.as_ref().unwrap().cancel.clone();

    let mut second_shell = app.state.clone();
    second_shell.current_session = Some(app.state.session_manager.create().unwrap());
    second_shell.cwd = second_root.clone();
    second_shell.model = "second-model".into();
    second_shell.config.as_mut().unwrap().model = Some("second-model".into());
    let second_session = second_shell.current_session.clone().unwrap();
    let mut runtime = SessionRuntime::new(&app, second_shell, None).unwrap();
    runtime.settings.tools.view_image.absolute_paths = true;
    let mut second_ui = app.initial_ui_state(None);
    second_ui.model = "second-model".into();
    app.activate_session_runtime(runtime, second_ui, &mut ui);
    assert!(!first_cancel.load(Ordering::SeqCst));
    let selection_deadline = Instant::now() + Duration::from_secs(5);
    app.select_model_from_text("local/selected-model", &mut ui);
    while app.pending_model_selection.is_some() || app.preference_save_worker.is_some() {
        app.poll_sessions(&mut ui);
        assert!(
            Instant::now() < selection_deadline,
            "model selection did not settle"
        );
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(app.state.model, "selected-model");
    assert_eq!(std::fs::read(&paths.settings_file).unwrap(), global_before);
    app.submit_conversation_prompt(
        "!pwd; printf second-output".into(),
        &mut ui,
        crate::output::InvocationMode::MissionControl,
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.sessions_pending() {
        app.poll_sessions(&mut ui);
        assert!(Instant::now() < deadline, "concurrent runs did not settle");
        thread::sleep(Duration::from_millis(1));
    }
    let second_transcript = format!("{:?}", ui.transcript);
    assert!(
        second_transcript.contains("second-output"),
        "{second_transcript}"
    );
    assert!(!second_transcript.contains("first-output"));
    assert_eq!(app.state.cwd, second_root);
    assert_eq!(app.state.model, "selected-model");
    assert!(app.settings.tools.view_image.absolute_paths);
    assert!(app.activate_parked_session(first_session.id(), &mut ui));
    let first_transcript = format!("{:?}", ui.transcript);
    assert!(
        first_transcript.contains("first-output"),
        "{first_transcript}"
    );
    assert!(!first_transcript.contains("second-output"));
    assert_eq!(app.state.cwd, first_root);
    assert_eq!(app.state.model, "first-model");
    assert!(!app.settings.tools.view_image.absolute_paths);
    for (session, root) in [
        (&first_session, &first_root),
        (&second_session, &second_root),
    ] {
        let events = session.read_events().unwrap();
        assert!(!events.is_empty());
        assert!(events.iter().all(|event| &event.cwd == root));
    }
    app.cleanup_after_run().unwrap();
}

#[test]
fn new_session_parks_running_worker_and_shutdown_cancels_it() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, receiver) = bounded(16);
    let mut app = test_app(&temp, sender);
    app.state.current_session = Some(app.state.session_manager.create().unwrap());
    let first = app.state.current_session.clone().unwrap();
    let mut ui = app.initial_ui_state(None);
    app.submit_conversation_prompt(
        "!sleep 0.2; printf parked-output".into(),
        &mut ui,
        crate::output::InvocationMode::MissionControl,
    );
    let cancel = app.worker.as_ref().unwrap().cancel.clone();
    assert!(!app.submit("/new".into(), &mut ui, &receiver, test_area()));
    assert_ne!(app.state.active_session_id(), Some(first.id()));
    assert!(!cancel.load(Ordering::SeqCst));
    assert!(!app.request_update(None, &mut ui));
    app.cleanup_after_run().unwrap();
    assert!(cancel.load(Ordering::SeqCst));
    assert!(app.parked_sessions.is_empty());
}

#[test]
fn approval_arriving_after_switch_stays_with_parked_conversation() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, receiver) = bounded(16);
    let mut app = test_app(&temp, sender);
    app.state.current_session = Some(app.state.session_manager.create().unwrap());
    let first_id = app.state.current_session.as_ref().unwrap().id().to_string();
    let first_events = app.session_events.clone();
    let mut ui = app.initial_ui_state(None);
    app.submit("/new".into(), &mut ui, &receiver, test_area());
    let second_id = app.state.current_session.as_ref().unwrap().id().to_string();
    let (response, reply) = bounded(1);
    first_events
        .send(TuiEvent::BashApprovalRequested {
            request: crate::bash_protection::BashApprovalRequest {
                command: "rm example".into(),
                score: 1.9,
                confidence: 0.95,
                probabilities: Default::default(),
            },
            response,
        })
        .unwrap();
    first_events
        .send(TuiEvent::SessionTitleUpdated {
            session_id: first_id.clone(),
            title: "Parked title".into(),
        })
        .unwrap();
    app.poll_sessions(&mut ui);
    assert!(ui.modals.bash_approval.is_none());
    assert!(reply.is_empty());
    app.activate_parked_session(&first_id, &mut ui);
    assert_eq!(app.session_title.as_deref(), Some("Parked title"));
    let request_id = ui.modals.bash_approval.as_ref().unwrap().request_id;
    for (key, command) in [('s', "/sessions"), ('n', "/new")] {
        let action = crate::tui::input::test_support::handle_key(
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char(key),
                crossterm::event::KeyModifiers::CONTROL,
            ),
            &mut ui,
        );
        assert_eq!(
            action,
            crate::tui::input::InputAction::Submit(command.into())
        );
        assert_eq!(
            ui.modals.bash_approval.as_ref().unwrap().request_id,
            request_id
        );
        assert!(reply.is_empty());
    }
    app.submit("/sessions".into(), &mut ui, &receiver, test_area());
    assert!(ui.session_picker_visible());
    assert!(reply.is_empty());
    ui.close_session_picker();
    app.activate_parked_session(&second_id, &mut ui);
    assert!(!ui.resolve_bash_approval_request(request_id, true));
    assert!(reply.is_empty());
    app.activate_parked_session(&first_id, &mut ui);
    assert!(ui.resolve_bash_approval_request(request_id, true));
    assert!(reply.recv().unwrap());
    assert!(!ui.resolve_bash_approval_request(request_id, true));
    app.cleanup_after_run().unwrap();
    assert!(
        first_events
            .try_send(TuiEvent::Error("late output".into()))
            .is_err()
    );
}
