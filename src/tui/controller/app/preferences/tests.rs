use super::super::tests::test_app;
use super::*;

#[test]
fn startup_restores_session_preferences_without_a_turn_or_global_write_after_compaction() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, receiver) = bounded(16);
    let mut app = test_app(&temp, sender);
    let paths = app.config.paths.clone();
    let settings = serde_json::from_value(serde_json::json!({
        "providers": {"custom": {"local": {
            "label": "Local", "base_url": "http://127.0.0.1:1/v1"
        }}}
    }))
    .unwrap();
    crate::config::write_settings(&paths, &settings).unwrap();
    let entry = crate::model_catalog::ModelCatalogEntry::new("local", "saved-model");
    crate::model_catalog::write_catalog_cache_for_configured_provider(&paths, "local", &[entry])
        .unwrap();
    let global_before = std::fs::read(&paths.settings_file).unwrap();
    let session = app.state.session_manager.create().unwrap();
    app.state.current_session = Some(session.clone());
    let saved = SessionPreferences {
        provider: "local".into(),
        model: "saved-model".into(),
        requested_thinking: crate::thinking::ThinkingLevel::High,
    };
    app.save_session_preferences(&saved).unwrap();
    assert!(app.join_preference_save_for_cleanup().is_empty());
    for _ in 0..2 {
        let cutoff = std::fs::metadata(session.path()).unwrap().len();
        let snapshot = session.prepare_compaction_snapshot().unwrap();
        crate::sessions::record_session_compaction_at_byte_offset_with_snapshot(
            &session,
            &app.state.cwd,
            "summary",
            "local",
            "saved-model",
            cutoff,
            snapshot,
        )
        .unwrap();
    }
    app.start_startup_loader();
    let mut ui = state::MissionControlState::default();
    loop {
        if let TuiEvent::StartupCriticalLoaded { result, .. } =
            receiver.recv_timeout(Duration::from_secs(5)).unwrap()
        {
            app.apply_startup_critical(&mut ui, (*result).unwrap())
                .unwrap();
            break;
        }
    }
    assert_eq!(ui.provider, "local");
    assert_eq!(ui.model, "saved-model");
    assert_eq!(app.session_preferences, Some(saved));
    assert_eq!(
        app.config.thinking_level,
        crate::thinking::ThinkingLevel::High
    );
    assert_eq!(
        ui.effective_thinking_level,
        crate::thinking::ThinkingLevel::Default
    );
    assert_eq!(std::fs::read(&paths.settings_file).unwrap(), global_before);
    assert!(
        session
            .read_events()
            .unwrap()
            .iter()
            .all(|event| event.kind() != Some(SessionEventKind::UserInput))
    );
    app.cleanup_after_run().unwrap();
}

#[test]
fn failed_model_restore_keeps_saved_selection_and_resolves_requested_thinking_on_destination() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, _) = bounded(16);
    let mut app = test_app(&temp, sender);
    let paths = app.config.paths.clone();
    let settings = serde_json::from_value(serde_json::json!({
        "providers": {"custom": {"local": {
            "label": "Local", "base_url": "http://127.0.0.1:1/v1"
        }}}
    }))
    .unwrap();
    crate::config::write_settings(&paths, &settings).unwrap();
    let global_before = std::fs::read(&paths.settings_file).unwrap();
    let saved = SessionPreferences {
        provider: "local".into(),
        model: "not-in-cache".into(),
        requested_thinking: crate::thinking::ThinkingLevel::Max,
    };
    let restored = crate::sessions::preferences::restore(&app.config, saved.clone());
    assert!(restored.notice.as_deref().unwrap().contains("cached"));
    let mut ui = state::MissionControlState::default();
    app.restore_session_preferences(&mut ui, Some(restored));
    assert_eq!(ui.model, "test-model");
    assert_eq!(app.session_preferences, Some(saved));
    assert_eq!(
        app.config.thinking_level,
        crate::thinking::ThinkingLevel::Max
    );
    assert_eq!(
        ui.effective_thinking_level,
        crate::thinking::ThinkingLevel::Default
    );
    assert_eq!(std::fs::read(&paths.settings_file).unwrap(), global_before);
    app.cleanup_after_run().unwrap();
}

#[test]
fn resume_rejects_disabled_or_unready_selection_without_overwriting_preferences() {
    for disabled in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let (sender, _) = bounded(16);
        let mut app = test_app(&temp, sender);
        // Resume the same explicit project, including its process-local default selection.
        let paths = crate::config::McPaths::from_root_and_project_dir(
            app.config.paths.root.clone(),
            temp.path().to_path_buf(),
        );
        app.config.paths = paths.clone();
        app.default_config.paths = paths.clone();
        app.state.config = Some(app.config.clone());
        let paths = app.config.paths.clone();
        let settings = serde_json::from_value(serde_json::json!({
            "providers": {"custom": {"local": {
                "label": "Local", "base_url": "http://127.0.0.1:1/v1",
                "api_key_env_var": "MC_TEST_SESSION_RESTORE_MISSING_KEY"
            }}}
        }))
        .unwrap();
        crate::config::write_settings(&paths, &settings).unwrap();
        crate::model_catalog::write_catalog_cache_for_configured_provider(
            &paths,
            "local",
            &[crate::model_catalog::ModelCatalogEntry::new(
                "local",
                "saved-model",
            )],
        )
        .unwrap();
        if disabled {
            crate::config::set_model_disabled_for_scope(
                &paths,
                crate::config::SettingsScope::Global,
                "local/saved-model",
                true,
            )
            .unwrap();
        }
        let global_before = std::fs::read(&paths.settings_file).unwrap();
        let session = app.state.session_manager.create().unwrap();
        app.state.current_session = Some(session.clone());
        let saved = SessionPreferences {
            provider: "local".into(),
            model: "saved-model".into(),
            requested_thinking: crate::thinking::ThinkingLevel::High,
        };
        app.save_session_preferences(&saved).unwrap();
        assert!(app.join_preference_save_for_cleanup().is_empty());
        let loaded = crate::tui::sessions::commands::load_admitted_session_switch(
            session.clone(),
            Some(&app.default_config),
            None,
        )
        .unwrap();
        let restored = loaded.preferences.unwrap();
        let expected = if disabled { "disabled" } else { "not ready" };
        assert!(restored.notice.as_deref().unwrap().contains(expected));
        let mut ui = app.initial_ui_state(None);
        app.restore_session_preferences(&mut ui, Some(restored));
        assert_eq!(ui.model, "test-model");
        assert_eq!(app.session_preferences, Some(saved));
        assert_eq!(std::fs::read(&paths.settings_file).unwrap(), global_before);
        assert_eq!(session.read_events().unwrap().len(), 1);
        app.cleanup_after_run().unwrap();
    }
}

#[test]
fn model_and_thinking_choices_survive_new_and_session_switch_without_global_changes() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, receiver) = bounded(32);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Ready;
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
            "saved-model",
        )],
    )
    .unwrap();
    let global_before = std::fs::read(&paths.settings_file).unwrap();
    let session = app.state.session_manager.create().unwrap();
    app.state.current_session = Some(session.clone());
    let mut ui = app.initial_ui_state(None);
    app.select_model("local/saved-model", &mut ui);
    let deadline = Instant::now() + Duration::from_secs(5);
    while ui.model != "saved-model" {
        app.reap_model_selection_workers(&mut ui);
        assert!(
            Instant::now() < deadline,
            "model selection failed: {}",
            ui.status
        );
        thread::yield_now();
    }
    assert!(app.join_preference_save_for_cleanup().is_empty());
    app.persist_thinking_level(crate::thinking::ThinkingLevel::High, &mut ui);
    assert!(app.join_preference_save_for_cleanup().is_empty());
    let saved = app.session_preferences.clone().unwrap();
    app.submit(
        "/new".into(),
        &mut ui,
        &receiver,
        ratatui::layout::Rect::new(0, 0, 80, 24),
    );
    assert_ne!(app.state.active_session_id(), Some(session.id()));
    assert_eq!(ui.model, "test-model");
    assert!(app.session_preferences.is_none());
    app.start_session_switch_worker(session.id().to_owned(), &mut ui);
    let mut drain = DrainResult::default();
    loop {
        if let TuiEvent::SessionSwitchLoaded {
            request_id,
            session_id,
            result,
        } = receiver.recv_timeout(Duration::from_secs(5)).unwrap()
        {
            drain
                .session_switch_loaded
                .push((request_id, session_id, *result));
            break;
        }
    }
    assert!(app.handle_session_switch_drain(&mut ui, &drain, &receiver));
    assert_eq!(app.state.active_session_id(), Some(session.id()));
    assert_eq!(ui.model, "saved-model");
    assert_eq!(
        app.config.thinking_level,
        crate::thinking::ThinkingLevel::High
    );
    assert_eq!(app.session_preferences, Some(saved));
    assert_eq!(std::fs::read(&paths.settings_file).unwrap(), global_before);
    app.cleanup_after_run().unwrap();
}
