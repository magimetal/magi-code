use super::support::*;
use super::*;

#[test]
fn fast_mode_submit_commands_gate_only_mutations() {
    let commands = CommandRegistry::mvp();

    assert!(matches!(
        tui_submit_command("/fast", &commands),
        TuiSubmitCommand::Fast(crate::commands::FastModeCommand::Toggle)
    ));
    assert!(matches!(
        tui_submit_command("/fast on", &commands),
        TuiSubmitCommand::Fast(crate::commands::FastModeCommand::On)
    ));
    assert!(matches!(
        tui_submit_command("/fast off", &commands),
        TuiSubmitCommand::Fast(crate::commands::FastModeCommand::Off)
    ));
    assert!(matches!(
        tui_submit_command("/fast status", &commands),
        TuiSubmitCommand::Fast(crate::commands::FastModeCommand::Status)
    ));
    assert!(matches!(
        tui_submit_command("/fast later", &commands),
        TuiSubmitCommand::FastUsage
    ));

    assert!(TuiSubmitCommand::Fast(crate::commands::FastModeCommand::Toggle).requires_idle());
    assert!(!TuiSubmitCommand::Fast(crate::commands::FastModeCommand::Status).requires_idle());
    assert!(!TuiSubmitCommand::FastUsage.requires_idle());
}

#[test]
fn cleanup_settles_fast_mode_persistence_before_exit() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    app.events.send(TuiEvent::Done).unwrap();
    let mut ui_state = state::MissionControlState::default();

    app.submit(
        "/fast on".to_string(),
        &mut ui_state,
        &receiver,
        test_area(),
    );
    app.cleanup_after_run().unwrap();

    assert!(crate::config::fast_mode_enabled(&app.config.paths).unwrap());
}

#[test]
fn tui_fast_mode_startup_uses_global_snapshot_for_enabled_and_effective() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = test_paths(temp.path());
    crate::config::set_fast_mode(&paths, true).unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let app = ready_codex_app(&temp, sender);
    assert!(app.settings.openai_codex.fast_mode);

    let mut ui_state = state::MissionControlState {
        provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
        model: "gpt-5.4".to_string(),
        ..Default::default()
    };
    app.refresh_fast_mode_state(&mut ui_state, Some("fast"));

    assert!(ui_state.fast_mode_enabled);
    assert!(ui_state.fast_mode_effective);
}

#[test]
fn tui_fast_mode_model_switch_uses_provider_cache_without_aggregate() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = test_paths(temp.path());
    crate::config::set_fast_mode(&paths, true).unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = ready_codex_app(&temp, sender);
    let mut target = crate::model_catalog::ModelCatalogEntry::new_codex("gpt-5.5");
    target.service_tiers = Some(Vec::new());
    crate::model_catalog::write_catalog_cache(
        &app.config.paths,
        crate::providers::OPENAI_CODEX_PROVIDER,
        std::slice::from_ref(&target),
    )
    .unwrap();
    let mut ui_state = state::MissionControlState {
        provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
        model: "gpt-5.4".to_string(),
        ..Default::default()
    };
    app.refresh_fast_mode_state(&mut ui_state, Some("fast"));
    assert!(ui_state.fast_mode_enabled);
    assert!(ui_state.fast_mode_effective);

    app.select_model("openai-codex/gpt-5.5", &mut ui_state);

    assert_eq!(ui_state.provider, crate::providers::OPENAI_CODEX_PROVIDER);
    assert_eq!(ui_state.model, "gpt-5.5");
    assert!(ui_state.fast_mode_enabled);
    assert!(!ui_state.fast_mode_effective);
    assert!(app.settings.openai_codex.fast_mode);
}

#[test]
fn tui_fast_mode_catalog_refresh_keeps_enabled_and_effective_synchronized() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = test_paths(temp.path());
    crate::config::set_fast_mode(&paths, true).unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = ready_codex_app(&temp, sender);
    let mut ui_state = state::MissionControlState {
        provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
        model: "gpt-5.5".to_string(),
        pending_model_catalog_request_id: Some(1),
        ..Default::default()
    };
    app.refresh_fast_mode_state(&mut ui_state, Some("fast"));
    assert!(ui_state.fast_mode_enabled);
    assert!(ui_state.fast_mode_effective);

    let mut standard = crate::model_catalog::ModelCatalogEntry::new_codex("gpt-5.5");
    standard.service_tiers = Some(Vec::new());
    crate::model_catalog::write_catalog_cache(
        &app.config.paths,
        crate::providers::OPENAI_CODEX_PROVIDER,
        std::slice::from_ref(&standard),
    )
    .unwrap();
    let mut standard_drain = DrainResult::default();
    standard_drain.model_catalog_loaded.push((
        1,
        Ok(crate::model_catalog::CatalogForUi {
            entries: vec![standard],
            stale: false,
            notice: None,
        }),
        5,
    ));
    assert!(app.handle_model_catalog_drain(&mut ui_state, &standard_drain));
    assert!(ui_state.fast_mode_enabled);
    assert!(!ui_state.fast_mode_effective);

    let mut fast = crate::model_catalog::ModelCatalogEntry::new_codex("gpt-5.5");
    fast.service_tiers = Some(vec![crate::model_catalog::ModelCatalogServiceTier {
        id: "priority".to_string(),
        name: "fast".to_string(),
        description: None,
    }]);
    crate::model_catalog::write_catalog_cache(
        &app.config.paths,
        crate::providers::OPENAI_CODEX_PROVIDER,
        std::slice::from_ref(&fast),
    )
    .unwrap();
    let mut fast_drain = DrainResult::default();
    fast_drain.model_catalog_loaded.push((
        2,
        Ok(crate::model_catalog::CatalogForUi {
            entries: vec![fast],
            stale: false,
            notice: None,
        }),
        5,
    ));
    assert!(app.handle_model_catalog_drain(&mut ui_state, &fast_drain));
    assert!(ui_state.fast_mode_enabled);
    assert!(ui_state.fast_mode_effective);
}
