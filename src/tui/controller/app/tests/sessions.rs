use super::*;

#[test]
fn session_preview_loaded_applies_selected_row_and_ignores_stale() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState::default();
    ui_state.open_session_picker(
        vec![state::SessionPickerRow {
            id: "target".to_string(),
            label: "target".to_string(),
            is_current: false,
            preview: None,
        }],
        1,
    );
    app.active_session_preview = Some(PendingSessionPreview {
        request_id: 2,
        session_id: "target".to_string(),
    });
    let mut stale = DrainResult::default();
    stale
        .session_preview_loaded
        .push((1, "target".to_string(), state::SessionPreviewState::Empty));

    assert!(!app.handle_session_preview_drain(&mut ui_state, &stale));
    assert!(
        ui_state.modals.session_picker.as_ref().unwrap().rows[0]
            .preview
            .is_none()
    );

    let mut current = DrainResult::default();
    current.session_preview_loaded.push((
        2,
        "target".to_string(),
        state::SessionPreviewState::Empty,
    ));
    assert!(app.handle_session_preview_drain(&mut ui_state, &current));
    assert!(matches!(
        ui_state.modals.session_picker.as_ref().unwrap().rows[0].preview,
        Some(state::SessionPreviewState::Empty)
    ));
}

#[test]
fn rapid_session_preview_navigation_coalesces_to_one_active_and_latest_queued() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState::default();
    ui_state.open_session_picker(
        vec![
            state::SessionPickerRow {
                id: "one".to_string(),
                label: "one".to_string(),
                is_current: false,
                preview: None,
            },
            state::SessionPickerRow {
                id: "two".to_string(),
                label: "two".to_string(),
                is_current: false,
                preview: None,
            },
            state::SessionPickerRow {
                id: "three".to_string(),
                label: "three".to_string(),
                is_current: false,
                preview: None,
            },
        ],
        3,
    );

    assert!(app.request_selected_session_preview(&mut ui_state));
    ui_state.session_picker_down(3);
    assert!(!app.request_selected_session_preview(&mut ui_state));
    ui_state.session_picker_down(3);
    assert!(!app.request_selected_session_preview(&mut ui_state));

    assert_eq!(
        app.active_session_preview.as_ref().unwrap().session_id,
        "one"
    );
    assert_eq!(app.queued_session_preview.as_deref(), Some("three"));
}

#[test]
fn pending_session_switch_blocks_submit_new_prune_and_second_switch() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.pending_session_switch = Some(PendingSessionSwitch {
        request_id: 1,
        session_id: "target".to_string(),
        generation: 0,
    });
    let mut ui_state = state::MissionControlState::default();

    assert!(!app.submit("hello".to_string(), &mut ui_state, &receiver, test_area()));
    assert_eq!(ui_state.status, "session switch loading; action blocked");
    assert!(!app.submit("/new".to_string(), &mut ui_state, &receiver, test_area()));
    assert_eq!(ui_state.status, "session switch loading; action blocked");
    assert!(!app.submit(
        "/prune-sessions 1".to_string(),
        &mut ui_state,
        &receiver,
        test_area()
    ));
    assert_eq!(ui_state.status, "session switch loading; action blocked");

    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);
    let _ = app.apply_input_action(
        input::InputAction::SelectSession("other".to_string()),
        &mut ui_state,
        &mut context,
    );
    assert_eq!(ui_state.status, "session switch already loading");
}

#[test]
fn session_switch_result_applies_snapshot_and_preserves_critical_events() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    let target = manager.open("target-session").unwrap();
    target
        .append(&crate::sessions::SessionEvent::new(
            "user_input",
            target.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"target prompt"}),
        ))
        .unwrap();
    crate::sessions::record_session_title(
        &target,
        temp.path(),
        "Target title",
        "provider",
        "model",
    )
    .unwrap();

    let (sender, receiver) = bounded::<TuiEvent>(8);
    let mut app = test_app(&temp, sender.clone());
    app.state.session_manager = manager;
    app.state.current_session = Some(active.clone());
    app.pending_session_switch = Some(PendingSessionSwitch {
        request_id: 7,
        session_id: target.id().to_string(),
        generation: app.session_generation,
    });
    let (owner, lines) = crate::herdr::HerdrOwner::new_for_test();
    app.state.herdr_reporter = Some(owner.reporter());
    let loaded = start_session_switch_load(
        &app.state.session_manager,
        app.state.config.as_ref(),
        target.id(),
    )
    .unwrap();
    sender
        .send(TuiEvent::RunFinished {
            worker_id: 0,
            final_event: None,
        })
        .unwrap();
    let mut ui_state = state::MissionControlState {
        transcript: vec!["old".to_string()].into(),
        ..Default::default()
    };
    ui_state.toggle_header_modals_pinned();
    ui_state.toggle_activity_tree_modal();
    ui_state.focus_summary();
    let panels = ui_state.modals.header_modals.clone();
    let mut result = DrainResult::default();
    result
        .session_switch_loaded
        .push((7, target.id().to_string(), Ok(loaded)));

    assert!(app.handle_session_switch_drain(&mut ui_state, &result, &receiver));

    assert_eq!(app.state.active_session_id(), Some(target.id()));
    assert_eq!(ui_state.transcript, vec!["you: target prompt".to_string()]);
    assert_eq!(ui_state.modals.header_modals, panels);
    assert!(ui_state.modals.header_modals_pinned);
    assert!(ui_state.is_summary_focused());
    ui_state.toggle_header_modals_pinned();
    assert!(ui_state.modals.header_modals.is_empty());
    assert!(!ui_state.modals.header_modals_pinned);
    assert!(matches!(
        app.pending_critical_events.pop_front(),
        Some(TuiEvent::RunFinished {
            worker_id: _,
            final_event: None,
        })
    ));
    assert!(receiver.is_empty());
    assert!(app.pending_session_switch.is_none());
    app.state.herdr_reporter = None;
    assert!(app.submit(
        "follow-up prompt".to_string(),
        &mut ui_state,
        &receiver,
        test_area()
    ));
    assert!(app.active_run);
    assert!(app.worker.is_some());
    // Join the real provider worker without the 50ms cleanup grace period; under a loaded
    // parallel test run that bounded join can time out and fail cleanup spuriously.
    let worker = app.worker.take().unwrap();
    worker.cancel.store(true, Ordering::SeqCst);
    worker.handle.join().unwrap();
    app.cleanup_after_run().unwrap();
    let lines = lines.lock().unwrap();
    assert_eq!(lines.len(), 2);
    let session_report: serde_json::Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(session_report["method"], "pane.report_agent_session");
    assert_eq!(session_report["params"]["agent_session_id"], target.id());
    assert_eq!(session_report["params"]["session_start_source"], "select");
    let title_report: serde_json::Value = serde_json::from_str(&lines[1]).unwrap();
    assert_eq!(title_report["method"], "pane.report_metadata");
    assert_eq!(title_report["params"]["title"], "Target title");
}

#[test]
fn stale_title_update_is_not_reported_for_a_replaced_session() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let active = app.state.session_manager.open("active-session").unwrap();
    app.state.current_session = Some(active.clone());
    let (owner, lines) = crate::herdr::HerdrOwner::new_for_test();
    app.state.herdr_reporter = Some(owner.reporter());
    let mut ui_state = state::MissionControlState::default();

    let mut stale = DrainResult::default();
    apply_tui_event_to_state(
        &mut ui_state,
        TuiEvent::SessionTitleUpdated {
            session_id: "stale-session".to_string(),
            title: "stale title".to_string(),
        },
        &mut stale,
    );
    app.handle_session_title_drain(&mut ui_state, &stale);
    assert!(lines.lock().unwrap().is_empty());

    let mut current = DrainResult::default();
    apply_tui_event_to_state(
        &mut ui_state,
        TuiEvent::SessionTitleUpdated {
            session_id: active.id().to_string(),
            title: "current title".to_string(),
        },
        &mut current,
    );
    app.handle_session_title_drain(&mut ui_state, &current);
    let lines = lines.lock().unwrap();
    assert_eq!(lines.len(), 1);
    let report: serde_json::Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(report["method"], "pane.report_metadata");
    assert_eq!(report["params"]["title"], "current title");
}

#[test]
fn session_switch_result_ignored_after_generation_change() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    let target = manager.open("target-session").unwrap();
    target
        .append(&crate::sessions::SessionEvent::new(
            "diagnostic",
            target.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({}),
        ))
        .unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.state.session_manager = manager;
    app.state.current_session = Some(active.clone());
    let (owner, lines) = crate::herdr::HerdrOwner::new_for_test();
    app.state = app
        .state
        .clone()
        .with_herdr_reporter(Some(owner.reporter()));
    app.pending_session_switch = Some(PendingSessionSwitch {
        request_id: 3,
        session_id: target.id().to_string(),
        generation: 0,
    });
    app.session_generation = 1;
    let loaded = start_session_switch_load(
        &app.state.session_manager,
        app.state.config.as_ref(),
        target.id(),
    )
    .unwrap();
    let mut ui_state = state::MissionControlState {
        transcript: vec!["keep".to_string()].into(),
        ..Default::default()
    };
    let mut result = DrainResult::default();
    result
        .session_switch_loaded
        .push((3, target.id().to_string(), Ok(loaded)));

    assert!(app.handle_session_switch_drain(&mut ui_state, &result, &receiver));
    assert_eq!(app.state.active_session_id(), Some(active.id()));
    assert_eq!(ui_state.transcript, vec!["keep".to_string()]);
    assert!(lines.lock().unwrap().is_empty());
    assert!(app.pending_session_switch.is_none());
    assert!(!app.submit("/new".to_string(), &mut ui_state, &receiver, test_area()));
    assert!(ui_state.status.starts_with("new session: "));
}

#[test]
fn session_switch_result_with_stale_request_or_session_id_keeps_current_pending_switch() {
    for (stale_request_id, stale_session_id) in [(1, "current-session"), (2, "stale-session")] {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let pending = PendingSessionSwitch {
            request_id: 2,
            session_id: "current-session".to_string(),
            generation: app.session_generation,
        };
        app.pending_session_switch = Some(pending.clone());
        let mut ui_state = state::MissionControlState {
            status: "still loading".to_string(),
            ..Default::default()
        };
        let mut result = DrainResult::default();
        result.session_switch_loaded.push((
            stale_request_id,
            stale_session_id.to_string(),
            Err("stale result".to_string()),
        ));

        assert!(
            !app.handle_session_switch_drain(&mut ui_state, &result, &receiver),
            "{stale_request_id} {stale_session_id}"
        );
        assert_eq!(app.pending_session_switch, Some(pending));
        assert_eq!(ui_state.status, "still loading");
    }
}

#[test]
fn session_maintenance_lists_without_event_delivery_and_ignores_closed_picker() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    drop(receiver);
    let mut ui = state::MissionControlState::default();
    app.open_sessions_modal(&mut ui, ratatui::layout::Rect::new(0, 0, 80, 24));
    assert_eq!(ui.status, "loading sessions…");
    app.open_sessions_modal(&mut ui, ratatui::layout::Rect::new(0, 0, 80, 24));
    assert_eq!(ui.status, "session maintenance already in progress");
    ui.close_session_picker();
    ui.status = "closed".into();
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.session_maintenance.is_pending() {
        app.reap_session_maintenance(&mut ui);
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(ui.status, "closed");
    assert!(ui.modals.session_picker.is_none());
    app.open_sessions_modal(&mut ui, ratatui::layout::Rect::new(0, 0, 80, 24));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !app.reap_session_maintenance(&mut ui) {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(ui.status, "select session");
    assert!(ui.modals.session_picker.is_some());
}

#[test]
fn session_maintenance_prune_errors_and_session_switch_guard() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let mut ui = state::MissionControlState::default();
    app.start_session_maintenance(Some("invalid".into()), None, &mut ui);
    app.start_session_switch_worker("other-session".into(), &mut ui);
    assert_eq!(ui.status, "session pruning in progress; please wait");
    assert!(app.pending_session_switch.is_none());
    let deadline = Instant::now() + Duration::from_secs(5);
    while !app.reap_session_maintenance(&mut ui) {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert!(ui.status.contains("usage: /prune-sessions [days]"));
    assert!(!app.session_maintenance.is_pruning());
}

#[test]
fn session_listing_wake_has_an_immediately_available_result() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let mut ui = state::MissionControlState::default();
    app.open_sessions_modal(&mut ui, test_area());
    assert!(matches!(
        receiver.recv_timeout(Duration::from_secs(1)).unwrap(),
        TuiEvent::WorkerOutcomeReady
    ));
    assert!(app.reap_session_maintenance(&mut ui));
    assert_eq!(ui.status, "select session");
    assert!(app.session_maintenance.cleanup().is_empty());
}

#[test]
fn selected_session_title_event_in_same_drain_is_not_reported_twice() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    let target = manager.open("target-session").unwrap();
    target
        .append(&crate::sessions::SessionEvent::new(
            "user_input",
            target.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"target prompt"}),
        ))
        .unwrap();
    crate::sessions::record_session_title(
        &target,
        temp.path(),
        "Target title",
        "provider",
        "model",
    )
    .unwrap();

    let (sender, receiver) = bounded::<TuiEvent>(8);
    let mut app = test_app(&temp, sender);
    app.state.session_manager = manager;
    app.state.current_session = Some(active);
    let (owner, lines) = crate::herdr::HerdrOwner::new_for_test();
    app.state.herdr_reporter = Some(owner.reporter());
    app.pending_session_switch = Some(PendingSessionSwitch {
        request_id: 1,
        session_id: target.id().to_string(),
        generation: app.session_generation,
    });
    let loaded = start_session_switch_load(
        &app.state.session_manager,
        app.state.config.as_ref(),
        target.id(),
    )
    .unwrap();
    let mut drain = DrainResult::default();
    drain
        .session_switch_loaded
        .push((1, target.id().to_string(), Ok(loaded)));
    drain
        .session_title_updated
        .push((target.id().to_string(), "Target title".to_string()));

    let mut ui_state = state::MissionControlState::default();
    assert!(app.handle_background_session_drain(&mut ui_state, &drain, &receiver));

    let lines = lines.lock().unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&lines[0]).unwrap()["method"],
        "pane.report_agent_session"
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&lines[1]).unwrap()["method"],
        "pane.report_metadata"
    );
}

#[test]
fn failed_session_switch_emits_no_herdr_writes() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let active = app.state.session_manager.open("active-session").unwrap();
    app.state.current_session = Some(active);
    let (owner, lines) = crate::herdr::HerdrOwner::new_for_test();
    app.state = app
        .state
        .clone()
        .with_herdr_reporter(Some(owner.reporter()));
    app.pending_session_switch = Some(PendingSessionSwitch {
        request_id: 9,
        session_id: "failed-session".to_string(),
        generation: app.session_generation,
    });
    let mut ui_state = state::MissionControlState::default();
    let mut result = DrainResult::default();
    result.session_switch_loaded.push((
        9,
        "failed-session".to_string(),
        Err("switch failed".to_string()),
    ));

    assert!(app.handle_session_switch_drain(&mut ui_state, &result, &receiver));
    assert_eq!(ui_state.status, "switch failed");
    assert!(lines.lock().unwrap().is_empty());
    assert!(app.pending_session_switch.is_none());
    assert!(!app.submit("/new".to_string(), &mut ui_state, &receiver, test_area()));
    assert!(ui_state.status.starts_with("new session: "));
}

#[test]
fn matched_session_switch_canceled_by_export_releases_pending_state() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let pending = PendingSessionSwitch {
        request_id: 4,
        session_id: "target-session".to_string(),
        generation: app.session_generation,
    };
    app.pending_session_switch = Some(pending.clone());
    app.pending_export = Some(PendingExport {
        request_id: 1,
        session_id: "active-session".to_string(),
        generation: app.session_generation,
    });
    let mut ui_state = state::MissionControlState::default();

    let mut result = DrainResult::default();
    result.session_switch_loaded.push((
        pending.request_id,
        pending.session_id,
        Err("unused switch result".to_string()),
    ));

    assert!(app.handle_session_switch_drain(&mut ui_state, &result, &receiver));
    assert!(app.pending_session_switch.is_none());
    assert_eq!(
        ui_state.status,
        "session export is in progress; session switch canceled"
    );
}

#[test]
fn session_switch_preserves_events_with_disconnected_wake_queue() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    let target = manager.open("target-session").unwrap();

    target
        .append(&crate::sessions::SessionEvent::new(
            "diagnostic",
            target.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({}),
        ))
        .unwrap();

    let (app_sender, app_receiver) = bounded::<TuiEvent>(1);
    drop(app_receiver);
    let (preserved_sender, preserved_receiver) = bounded::<TuiEvent>(1);
    preserved_sender
        .send(TuiEvent::RunFinished {
            worker_id: 0,
            final_event: None,
        })
        .unwrap();

    let mut app = test_app(&temp, app_sender);
    app.state.session_manager = manager;
    app.state.current_session = Some(active.clone());
    let pending = PendingSessionSwitch {
        request_id: 6,
        session_id: target.id().to_string(),
        generation: app.session_generation,
    };
    app.pending_session_switch = Some(pending.clone());
    let loaded = start_session_switch_load(
        &app.state.session_manager,
        app.state.config.as_ref(),
        target.id(),
    )
    .unwrap();
    let mut result = DrainResult::default();
    result
        .session_switch_loaded
        .push((pending.request_id, pending.session_id, Ok(loaded)));
    let mut ui_state = state::MissionControlState::default();

    assert!(app.handle_session_switch_drain(&mut ui_state, &result, &preserved_receiver));
    assert!(app.pending_session_switch.is_none());
    assert_eq!(app.state.active_session_id(), Some(target.id()));
    assert!(preserved_receiver.is_empty());
    assert!(matches!(
        app.pending_critical_events.front(),
        Some(TuiEvent::RunFinished {
            worker_id: 0,
            final_event: None
        })
    ));

    assert!(!app.submit(
        "/new".to_string(),
        &mut ui_state,
        &preserved_receiver,
        test_area()
    ));
    assert!(ui_state.status.starts_with("new session: "));
}

#[test]
fn tui_new_session_reports_one_transition_and_one_title_clear() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let active = app.state.session_manager.open("active-session").unwrap();
    app.state.current_session = Some(active);
    let (owner, lines) = crate::herdr::HerdrOwner::new_for_test();
    app.state = app
        .state
        .clone()
        .with_herdr_reporter(Some(owner.reporter()));
    let mut ui_state = state::MissionControlState::default();

    assert!(!app.submit("/new".to_string(), &mut ui_state, &receiver, test_area()));

    let lines = lines.lock().unwrap();
    assert_eq!(lines.len(), 2);
    let transition = serde_json::from_str::<serde_json::Value>(&lines[0]).unwrap();
    let clear = serde_json::from_str::<serde_json::Value>(&lines[1]).unwrap();
    assert_eq!(transition["method"], "pane.report_agent_session");
    assert_eq!(transition["params"]["session_start_source"], "new");
    assert_eq!(clear["method"], "pane.report_metadata");
    assert_eq!(clear["params"]["clear_title"], true);
}
