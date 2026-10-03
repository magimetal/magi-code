use super::*;

#[test]
fn reducer_exit_returns_exit_without_worker() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState::default();
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

    let result = app.apply_input_action(input::InputAction::Exit, &mut ui_state, &mut context);

    assert!(matches!(result, actions::AppControlFlow::Exit));
    assert!(!app.active_run);
    assert!(app.worker.is_none());
}

#[test]
fn reducer_exit_defers_provider_join_to_post_terminal_cleanup() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let cancel = Arc::new(AtomicBool::new(false));
    app.active_run = true;
    app.worker = Some(WorkerState {
        shutdown_policy: WorkerShutdownPolicy::Cancel,
        handle: thread::spawn(|| {}),
        cancel: Arc::clone(&cancel),
        login_manual: None,
        outcome: Arc::new(WorkerOutcomeState::default()),
        outcome_reconciled: false,
        steering: crate::agent::steering::AgentSteering::default(),
        accepts_steering: true,
    });
    while !app.worker.as_ref().unwrap().handle.is_finished() {
        thread::yield_now();
    }

    let mut ui_state = state::MissionControlState::default();
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);
    let result = app.apply_input_action(input::InputAction::Exit, &mut ui_state, &mut context);

    assert!(matches!(result, actions::AppControlFlow::Exit));
    assert!(cancel.load(Ordering::SeqCst));
    assert!(!app.active_run);
    assert!(app.worker.is_some());

    app.cleanup_after_run().unwrap();
    assert!(app.worker.is_none());
}

#[test]
fn reducer_open_set_model_opens_picker_when_idle() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState::default();
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

    let result = app.apply_input_action(input::InputAction::OpenModel, &mut ui_state, &mut context);

    assert!(matches!(result, actions::AppControlFlow::Continue));
    assert!(app.model_catalog_loading);
    assert!(ui_state.pending_model_catalog_request_id.is_some());
    assert_eq!(ui_state.status, "loading model catalogs…");
}

#[test]
fn reducer_open_set_model_rejects_while_active_run() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    app.active_run = true;
    let mut ui_state = state::MissionControlState::default();
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

    let result = app.apply_input_action(input::InputAction::OpenModel, &mut ui_state, &mut context);

    assert!(matches!(result, actions::AppControlFlow::Continue));
    assert!(!app.model_catalog_loading);
    assert!(ui_state.pending_model_catalog_request_id.is_none());
    assert_eq!(
        ui_state.status,
        "cannot change model while a prompt is running"
    );
}

#[test]
fn reducer_cancel_connect_provider_closes_custom_form() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState::default();
    ui_state.open_connect_provider(Vec::new(), None);
    ui_state.start_connect_custom_configuration();
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

    let result = app.apply_input_action(
        input::InputAction::CancelConnectProvider,
        &mut ui_state,
        &mut context,
    );

    assert!(matches!(result, actions::AppControlFlow::Continue));
    assert!(ui_state.modals.connect_provider.is_none());
    assert_eq!(
        ui_state.status,
        "provider connection cancelled; settings unchanged"
    );
}

#[test]
fn reducer_cancel_connect_provider_replacement_returns_to_form() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState::default();
    ui_state.open_connect_provider(Vec::new(), None);
    ui_state.start_connect_custom_configuration();
    ui_state.open_connect_provider_replacement_confirmation(
        "local-ai".to_string(),
        "Old Local AI".to_string(),
        "New Local AI".to_string(),
        "http://localhost:9090/v1".to_string(),
        None,
    );
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

    let result = app.apply_input_action(
        input::InputAction::CancelConnectProviderReplacement,
        &mut ui_state,
        &mut context,
    );

    assert!(matches!(result, actions::AppControlFlow::Continue));
    let connect = ui_state.modals.connect_provider.as_ref().unwrap();
    assert_eq!(connect.stage, state::ConnectProviderStage::ConfigureCustom);
    assert!(connect.replacement.is_none());
    assert_eq!(
        ui_state.status,
        "custom provider replacement cancelled; edit the form or cancel"
    );
}

#[test]
fn settings_editor_load_failure_allows_dismissal_and_blocks_overlapping_loads() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    drop(receiver);
    std::fs::create_dir_all(&app.config.paths.settings_file).unwrap();
    let mut ui = state::MissionControlState::default();
    app.load_settings_editor(crate::config::SettingsScope::Global, &mut ui);
    app.load_settings_editor(crate::config::SettingsScope::Project, &mut ui);
    assert_eq!(
        ui.modals.settings_editor.as_ref().unwrap().scope,
        crate::config::SettingsScope::Global
    );
    finish_settings_save(&mut app, &mut ui);
    let editor = ui.modals.settings_editor.as_ref().unwrap();
    assert!(!editor.busy);
    assert!(editor.notice.contains("failed"), "{}", editor.notice);
    assert!(!editor.notice.to_lowercase().contains("restart"));
    app.handle_settings_editor_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Esc,
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut ui,
    );
    assert!(ui.modals.settings_editor.is_none());
}

#[test]
fn settings_editor_worker_hot_reloads_saved_settings() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    drop(receiver);
    let mut ui = state::MissionControlState::default();
    app.load_settings_editor(crate::config::SettingsScope::Global, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    let editor = ui.modals.settings_editor.as_mut().unwrap();
    assert!(!editor.busy);
    assert!(!editor.notice.to_lowercase().contains("restart"));
    let field = editor
        .fields
        .iter_mut()
        .find(|f| f.path == "sessions.titles.enabled")
        .unwrap();
    let enabled = !field.value.as_bool().unwrap();
    field.value = serde_json::json!(enabled);
    for (path, value) in [
        ("sessions.titles.provider", "openai-codex"),
        ("sessions.titles.model", "gpt-5.4"),
    ] {
        editor
            .fields
            .iter_mut()
            .find(|field| field.path == path)
            .unwrap()
            .value = serde_json::json!(value);
    }
    app.handle_settings_editor_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('s'),
            crossterm::event::KeyModifiers::CONTROL,
        ),
        &mut ui,
    );
    finish_settings_save(&mut app, &mut ui);
    assert_eq!(
        crate::config::read_settings(&app.config.paths)
            .unwrap()
            .session_titles
            .enabled,
        enabled
    );
    assert_eq!(app.settings.session_titles.enabled, enabled);
    assert!(
        ui.modals
            .settings_editor
            .as_ref()
            .unwrap()
            .changes()
            .is_empty()
    );
    assert_eq!(ui.status, "Settings saved and reloaded");
}

#[test]
fn settings_editor_worker_validation_error_keeps_draft_for_retry() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::create_dir_all(temp.path().join("project")).unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    drop(receiver);
    let mut ui = state::MissionControlState::default();
    app.load_settings_editor(crate::config::SettingsScope::Project, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    let editor = ui.modals.settings_editor.as_mut().unwrap();
    editor
        .fields
        .iter_mut()
        .find(|f| f.path == "interface.tui.subagent_card_rows")
        .unwrap()
        .value = serde_json::json!(900);
    let save = crossterm::event::KeyEvent::new(
        crossterm::event::KeyCode::Char('s'),
        crossterm::event::KeyModifiers::CONTROL,
    );
    app.handle_settings_editor_key(save, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    let editor = ui.modals.settings_editor.as_mut().unwrap();
    assert!(!editor.busy);
    assert!(!editor.changes().is_empty());
    assert!(editor.notice.contains("failed"));
    assert!(!editor.notice.to_lowercase().contains("restart"));
    assert!(!ui.status.to_lowercase().contains("restart"));
    editor
        .fields
        .iter_mut()
        .find(|f| f.path == "interface.tui.subagent_card_rows")
        .unwrap()
        .value = serde_json::json!(12);
    app.handle_settings_editor_key(save, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    assert!(
        ui.modals
            .settings_editor
            .as_ref()
            .unwrap()
            .changes()
            .is_empty(),
        "{}",
        ui.status
    );
    assert!(app.config.paths.project_settings_file.exists());
}

#[test]
fn settings_save_does_not_wait_for_derived_settings_lock_and_rejects_overlap() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    drop(receiver); // Completion must not depend on event delivery.
    let tools = Arc::clone(&app.disabled_tools);
    let held = tools.lock().unwrap();
    let mut ui = state::MissionControlState::default();
    app.set_tool_enabled("read", false, &mut ui);
    assert!(app.settings_persistence.is_pending());
    assert!(!app.reap_settings_persistence_worker(&mut ui));
    app.set_tool_enabled("write", false, &mut ui);
    assert_eq!(ui.status, "settings persistence already in progress");
    drop(held);
    finish_settings_save(&mut app, &mut ui);
    let settings = crate::config::read_settings(&app.config.paths).unwrap();
    let disabled = crate::config::disabled_tool_names_from_settings(&settings);
    assert!(disabled.contains("read"));
    assert!(!disabled.contains("write"));
    assert!(tools.lock().unwrap().contains("read"));
}

#[test]
fn settings_tool_availability_opens_nested_picker_and_disables_code_mode() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(2);
    let mut app = test_app(&temp, sender);
    drop(receiver);
    let mut editor =
        crate::tui::settings_editor::SettingsEditor::loading(crate::config::SettingsScope::Global);
    editor.loaded(&crate::config::Settings::default());
    editor.tab = 3;
    editor.selected = editor
        .visible_fields()
        .iter()
        .position(|field| field.path == "capabilities.tools.manage")
        .unwrap();
    let mut ui = state::MissionControlState::default();
    ui.modals.settings_editor = Some(editor);

    app.handle_settings_editor_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Enter,
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut ui,
    );

    assert_eq!(ui.top_modal(), Some(state::ModalKind::Tools));
    let rows = &ui.modals.tools_modal.as_ref().unwrap().rows;
    assert!(rows.iter().any(|row| row.name == "magi_control"));
    assert!(
        rows.iter()
            .any(|row| row.name == "code_mode" && row.enabled)
    );

    app.set_tool_enabled("code_mode", false, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    assert!(!app.settings.tools.code_mode.enabled);
    assert!(
        !crate::config::read_settings(&app.config.paths)
            .unwrap()
            .tools
            .code_mode
            .enabled
    );
    assert!(
        ui.modals
            .tools_modal
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .any(|row| { row.name == "code_mode" && !row.enabled })
    );
    ui.close_tools_modal();
    assert_eq!(ui.top_modal(), Some(state::ModalKind::Settings));
}

#[test]
fn settings_code_mode_tool_picker_saves_independent_scoped_permissions() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(2);
    let mut app = test_app(&temp, sender);
    std::fs::create_dir_all(temp.path().join("project")).unwrap();
    drop(receiver);
    crate::config::set_tool_disabled(
        &app.config.paths,
        crate::config::SettingsScope::Global,
        "read",
        true,
    )
    .unwrap();
    let mut editor =
        crate::tui::settings_editor::SettingsEditor::loading(crate::config::SettingsScope::Global);
    editor.loaded(
        &crate::config::load_settings_editor(
            &app.config.paths,
            crate::config::SettingsScope::Global,
        )
        .unwrap(),
    );
    editor.tab = 3;
    editor.selected = editor
        .visible_fields()
        .iter()
        .position(|field| field.path == "capabilities.tools.code_mode.manage")
        .unwrap();
    let mut ui = state::MissionControlState::default();
    ui.modals.settings_editor = Some(editor);
    app.handle_settings_editor_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Enter,
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut ui,
    );
    let modal = ui.modals.tools_modal.as_ref().unwrap();
    assert!(modal.code_mode_tools);
    assert!(
        modal
            .rows
            .iter()
            .any(|row| row.name == "read" && row.enabled)
    );
    assert!(
        !modal
            .rows
            .iter()
            .any(|row| matches!(row.name.as_str(), "code_mode" | "magi_control"))
    );
    app.set_tool_enabled("write", false, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    let saved = crate::config::load_settings_editor(
        &app.config.paths,
        crate::config::SettingsScope::Global,
    )
    .unwrap();
    assert_eq!(saved.tools.disabled, vec!["read"]);
    assert_eq!(saved.tools.code_mode.disabled, vec!["write"]);
    app.toggle_tools_settings_scope(&mut ui, ratatui::layout::Rect::default());
    assert!(ui.modals.tools_modal.as_ref().unwrap().code_mode_tools);
    app.set_tool_enabled("write", true, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    assert!(!ui.status.contains("failed"), "{}", ui.status);
    let project = crate::config::load_settings_editor(
        &app.config.paths,
        crate::config::SettingsScope::Project,
    )
    .unwrap();
    assert!(project.tools.code_mode.disabled.is_empty());
    assert_eq!(
        crate::config::load_settings_editor(
            &app.config.paths,
            crate::config::SettingsScope::Global
        )
        .unwrap()
        .tools
        .code_mode
        .disabled,
        vec!["write"]
    );
    ui.close_tools_modal();
    assert_eq!(ui.top_modal(), Some(state::ModalKind::Settings));
}

#[test]
fn settings_failure_rolls_back_rows_and_is_reported_at_cleanup() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    app.config.paths.settings_file = temp.path().to_path_buf();
    let mut ui = state::MissionControlState::default();
    ui.open_tools_modal_scoped(
        vec![state::ToolToggleRow {
            name: "read".into(),
            kind: "built-in".into(),
            enabled: false,
        }],
        5,
        crate::config::SettingsScope::Global,
        "Global".into(),
    );
    app.set_tool_enabled("read", false, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    assert!(ui.modals.tools_modal.as_ref().unwrap().rows[0].enabled);
    assert!(ui.status.contains("failed to save setting"));
    app.set_tool_enabled("read", false, &mut ui);
    assert!(ui.status.contains("restart Mission Control"));
    assert!(!app.settings_persistence.is_pending());
    assert!(app.cleanup_after_run().is_err());
}

#[test]
fn reducer_set_skill_enabled_refreshes_skill_autocomplete_candidates() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let skill = crate::skills::DiscoveredSkill {
        name: "demo".to_string(),
        path: temp.path().join("demo/SKILL.md"),
        frontmatter: std::collections::BTreeMap::new(),
    };
    app.discovered_skills
        .skills
        .insert("demo".to_string(), skill.clone());
    app.skills.skills.insert("demo".to_string(), skill);
    let mut ui_state = state::MissionControlState::default();
    ui_state.open_skills_modal(
        vec![state::SkillToggleRow {
            name: "demo".to_string(),
            source: "test".to_string(),
            enabled: true,
        }],
        5,
    );
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

    let result = app.apply_input_action(
        input::InputAction::SetSkillEnabled {
            name: "demo".to_string(),
            enabled: false,
        },
        &mut ui_state,
        &mut context,
    );

    assert!(matches!(result, actions::AppControlFlow::Continue));
    finish_settings_save(&mut app, &mut ui_state);
    refresh_skill_autocomplete_candidates(&mut autocomplete_candidates, &app.skills);
    assert!(!autocomplete_candidates.iter().any(|candidate| {
        candidate.kind == state::AutocompleteKind::SkillTag && candidate.name == "demo"
    }));
}

#[test]
fn theme_picker_tab_preview_and_empty_search_cancel_restore_opening_theme() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    app.theme_catalog = Some(crate::appearance::ThemeCatalog::load(temp.path()));
    let opening = app.appearance.theme.id.clone();
    let mut ui = state::MissionControlState::default();
    app.open_theme_picker(&mut ui);
    let action =
        input::test_support::handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), &mut ui);
    let input::InputAction::PreviewTheme(light_id) = action else {
        panic!("switching to Light must preview its selected theme");
    };
    app.preview_theme(&light_id, &mut ui);
    assert_eq!(app.appearance.theme.id, light_id);
    assert_eq!(ui.theme_picker_preview_id(), Some(light_id.as_str()));

    for ch in light_id.chars() {
        if let input::InputAction::PreviewTheme(id) = input::test_support::handle_key(
            KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE),
            &mut ui,
        ) {
            app.preview_theme(&id, &mut ui);
        }
    }
    assert!(matches!(
        input::test_support::handle_key(
            KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT),
            &mut ui
        ),
        input::InputAction::None
    ));
    assert!(ui.theme_picker_selected_id().is_none());
    app.save_theme(&mut ui);
    assert!(app.pending_theme_save.is_none());
    app.preview_theme(&opening, &mut ui);
    assert_eq!(app.appearance.theme.id, light_id);
    assert!(matches!(
        input::test_support::handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &mut ui),
        input::InputAction::CancelTheme
    ));
    app.cancel_theme(&mut ui);
    assert_eq!(app.appearance.theme.id, opening);
    assert!(!ui.theme_picker_visible());
    assert!(app.join_theme_workers_for_cleanup().is_empty());
}

#[test]
fn pending_global_save_blocks_scope_switch_until_inherited_rows_are_current() {
    use crate::config::SettingsScope;
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    std::fs::create_dir_all(temp.path().join("project")).unwrap();
    let mut ui = state::MissionControlState::default();
    app.open_tools_modal(&mut ui, test_area());
    let tools = Arc::clone(&app.disabled_tools);
    let held = tools.lock().unwrap();
    app.set_tool_enabled("read", false, &mut ui);
    app.toggle_tools_settings_scope(&mut ui, test_area());
    assert_eq!(ui.tools_modal_scope(), Some(SettingsScope::Global));
    assert_eq!(ui.status, "settings save pending; scope change blocked");
    drop(held);
    assert!(matches!(
        receiver.recv_timeout(Duration::from_secs(1)).unwrap(),
        TuiEvent::WorkerOutcomeReady
    ));
    // The wake must make the result immediately consumable, even before
    // the worker thread has finished exiting.
    assert!(app.reap_settings_persistence_worker(&mut ui));
    finish_settings_save(&mut app, &mut ui);
    app.toggle_tools_settings_scope(&mut ui, test_area());
    assert_eq!(ui.tools_modal_scope(), Some(SettingsScope::Project));
    let modal = ui.modals.tools_modal.as_ref().unwrap();
    assert!(
        !modal
            .rows
            .iter()
            .find(|row| row.name == "read")
            .unwrap()
            .enabled
    );
}
#[test]
fn settings_models_save_draft_in_project_without_changing_runtime_or_global() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    std::fs::create_dir_all(temp.path().join("project")).unwrap();
    app.model_catalog_cache = Some(crate::model_catalog::CatalogForUi {
        entries: vec![crate::model_catalog::ModelCatalogEntry::new_codex("model")],
        stale: false,
        notice: None,
    });
    let mut ui = state::MissionControlState::default();
    app.load_settings_editor(crate::config::SettingsScope::Project, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    let editor = ui.modals.settings_editor.as_mut().unwrap();
    editor.tab = crate::tui::settings_editor::MODELS_TAB;
    editor.selected = 1;
    editor.key(crossterm::event::KeyEvent::new(
        crossterm::event::KeyCode::Enter,
        crossterm::event::KeyModifiers::NONE,
    ));
    assert!(!editor.model_enabled("openai-codex/model"));
    let global = std::fs::read(&app.config.paths.settings_file).ok();
    app.handle_settings_editor_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('s'),
            crossterm::event::KeyModifiers::CONTROL,
        ),
        &mut ui,
    );
    finish_settings_save(&mut app, &mut ui);
    assert_eq!(
        crate::config::read_settings(&app.config.paths)
            .unwrap()
            .models
            .disabled,
        vec!["openai-codex/model"]
    );
    assert_eq!(app.settings.models.disabled, vec!["openai-codex/model"]);
    assert_eq!(std::fs::read(&app.config.paths.settings_file).ok(), global);
    assert!(
        ui.modals
            .settings_editor
            .as_ref()
            .unwrap()
            .changes()
            .is_empty()
    );
}
