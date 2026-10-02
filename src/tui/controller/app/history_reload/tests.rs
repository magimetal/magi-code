use super::super::tests::{test_app, test_area};
use super::*;
use crate::{cancellation::AgentCancellation, workspaces::WorkspaceStore};

#[test]
fn reload_preserves_destination_identity_files_history_evidence_and_rejects_live_clones() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("file"), "source").unwrap();
    let second_source = temp.path().join("second-source");
    std::fs::create_dir(&second_source).unwrap();
    std::fs::write(second_source.join("second-file"), "source-second").unwrap();
    let (sender, receiver) = bounded(16);
    let mut app = test_app(&temp, sender);
    let store = WorkspaceStore::for_config_root(&app.config.paths.root);
    let workspace = store
        .create_workspace("workspace", &[source, second_source])
        .unwrap();
    let origin = store
        .create_isolated_instance(&workspace.id, "origin", &AgentCancellation::default())
        .unwrap();
    let target = app.state.session_manager.create().unwrap();
    let origin = store
        .attach_history(
            &workspace.id,
            &origin.id,
            target.id().to_owned().try_into().unwrap(),
        )
        .unwrap();
    let origin_context = store.instance_context(&origin).unwrap();
    let origin_cwd = origin_context.cwd.clone();
    record_session_event(
        Some(&target),
        &origin_cwd,
        SessionEventKind::UserInput,
        serde_json::json!({"text":"historical prompt"}),
    )
    .unwrap();
    record_session_event(
        Some(&target),
        &origin_cwd,
        SessionEventKind::SessionPreferences,
        serde_json::json!({"provider":"removed", "model":"missing", "requested_thinking":"max"}),
    )
    .unwrap();
    for (index, root) in origin_context.roots.iter().enumerate() {
        let path = root
            .copy
            .join(if index == 0 { "file" } else { "second-file" });
        let call_id = format!("read-{index}");
        record_session_event(
            Some(&target),
            &origin_cwd,
            SessionEventKind::ToolCall,
            serde_json::json!({"id":call_id,"name":"read","arguments":{"paths":[path]}}),
        )
        .unwrap();
        record_session_event(Some(&target), &origin_cwd, SessionEventKind::ToolResult,
            serde_json::json!({"call_id":call_id,"result":{"tool_name":"read","success":true,"content":"historical contents","metadata":{"path":path}}})).unwrap();
    }
    let historical_events = target.read_events().unwrap();
    let destination = store
        .create_isolated_instance(&workspace.id, "destination", &AgentCancellation::default())
        .unwrap();
    let old = app.state.session_manager.create().unwrap();
    let destination = store
        .attach_history(
            &workspace.id,
            &destination.id,
            old.id().to_owned().try_into().unwrap(),
        )
        .unwrap();
    let context = store.instance_context(&destination).unwrap();
    let old_id = old.id().to_owned();
    app.config.paths = app.config.paths.clone().with_instance(context.clone());
    app.default_config = app.config.clone();
    app.instance_id = context.instance_id.clone();
    app.state.cwd = context.cwd.clone();
    app.state.config = Some(app.config.clone());
    app.state.current_session = Some(old);
    app.runtime_attachment = super::super::session_runtime::admit_runtime(&mut app.state).unwrap();
    std::fs::write(context.roots[0].copy.join("file"), "destination-only").unwrap();
    std::fs::write(
        context.roots[1].copy.join("second-file"),
        "destination-second",
    )
    .unwrap();
    let mut ui = app.initial_ui_state(None);
    ui.set_prompt_text("keep draft", 10);
    let busy = target.clone().admit_standalone_writer().unwrap();
    app.submit(
        format!("/sessions --load {}", target.id()),
        &mut ui,
        &receiver,
        test_area(),
    );
    finish_load(&mut app, &mut ui, &receiver);
    assert_eq!(app.state.active_session_id(), Some(old_id.as_str()));
    assert_eq!(ui.prompt_plain_text(), "keep draft");
    assert!(ui.status.contains("busy"));
    drop(busy);
    let retained_worker = app.state.current_session.clone().unwrap();
    app.start_history_reload(target.id().to_owned(), &mut ui);
    finish_load(&mut app, &mut ui, &receiver);
    assert_eq!(app.state.active_session_id(), Some(old_id.as_str()));
    assert!(ui.status.contains("cleanup blocked"));
    drop(retained_worker);
    // A clone acquired after hydration must fail before manifest publication.
    app.start_history_reload(target.id().to_owned(), &mut ui);
    let prepared = wait_for_load(&mut app, &mut ui);
    let retained_worker = app.state.current_session.clone().unwrap();
    app.handle_session_switch_drain(&mut ui, &prepared, &receiver);
    assert!(ui.status.contains("writer clones still live"));
    assert_eq!(app.state.active_session_id(), Some(old_id.as_str()));
    assert_eq!(
        store
            .read_instance(&workspace.id, &destination.id)
            .unwrap()
            .history_id
            .unwrap()
            .as_str(),
        old_id
    );
    assert_eq!(ui.prompt_plain_text(), "keep draft");
    assert!(
        app.state
            .session_manager
            .open_existing(&old_id)
            .unwrap()
            .admit_standalone_writer()
            .is_err()
    );
    drop(retained_worker);
    drop(prepared);
    // Another runtime claiming the prepared admission must also leave selection unchanged.
    app.start_history_reload(target.id().to_owned(), &mut ui);
    let prepared = wait_for_load(&mut app, &mut ui);
    let mut shell = app.state.clone();
    shell.current_session = Some(
        prepared.session_switch_loaded[0]
            .2
            .as_ref()
            .unwrap()
            .session
            .clone(),
    );
    shell.config.as_mut().unwrap().paths.instance = None;
    let duplicate = super::super::session_runtime::SessionRuntime::new(&app, shell, None).unwrap();
    app.handle_session_switch_drain(&mut ui, &prepared, &receiver);
    finish_load(&mut app, &mut ui, &receiver);
    assert!(ui.status.contains("already attached"));
    assert_eq!(app.state.active_session_id(), Some(old_id.as_str()));
    assert_eq!(
        store
            .read_instance(&workspace.id, &destination.id)
            .unwrap()
            .history_id
            .unwrap()
            .as_str(),
        old_id
    );
    drop(duplicate);
    drop(prepared);
    let late = app.runtime_event_sender(None);
    app.start_history_reload(target.id().to_owned(), &mut ui);
    finish_load(&mut app, &mut ui, &receiver);
    assert_eq!(app.state.active_session_id(), Some(target.id()));
    assert_eq!(app.instance_id, destination.id);
    assert_eq!(app.state.cwd, context.cwd);
    assert_eq!(ui.session_files.cwd, context.cwd);
    let files = format!("{:?}", ui.session_files.visible_text(0, 100, ui.theme));
    assert!(
        files.contains(&context.roots[0].alias) && files.contains(&context.roots[1].alias),
        "{files}"
    );
    assert!(files.contains("second-file"));
    assert!(!format!("{:?}", ui.session_files).contains(&origin_cwd.display().to_string()));
    assert_eq!(
        std::fs::read_to_string(context.roots[1].copy.join("second-file")).unwrap(),
        "destination-second"
    );
    let tools = crate::tools::ToolRuntime::new_with_full_settings_and_mcp_with_disabled_tools(
        app.state.cwd.clone(),
        app.config.paths.clone(),
        app.settings.clone(),
        None,
        Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
    )
    .unwrap();
    let edit = tools.dispatch("write", serde_json::json!({"path":format!("{}/second-file", context.roots[1].alias), "content":"new destination contents"}));
    assert!(edit.success, "{}", edit.content);
    assert_eq!(
        std::fs::read_to_string(context.roots[1].copy.join("second-file")).unwrap(),
        "new destination contents"
    );
    assert_eq!(
        std::fs::read_to_string(origin_context.roots[1].copy.join("second-file")).unwrap(),
        "source-second"
    );
    let events_after_reload = target.read_events().unwrap();
    assert!(events_after_reload.len() >= historical_events.len());
    for (before, after) in historical_events.iter().zip(&events_after_reload) {
        assert_eq!(before.cwd, after.cwd);
        assert_eq!(before.payload, after.payload);
    }
    assert_eq!(
        std::fs::read_to_string(context.roots[0].copy.join("file")).unwrap(),
        "destination-only"
    );
    assert_eq!(ui.model, "test-model");
    assert!(format!("{:?}", ui.transcript).contains("could not be restored"));
    assert!(format!("{:?}", ui.transcript).contains("unsupported"));
    assert_eq!(
        app.config
            .paths
            .instance
            .as_ref()
            .unwrap()
            .history_id
            .as_ref()
            .unwrap()
            .as_str(),
        target.id()
    );
    let manifest = store.read_instance(&workspace.id, &destination.id).unwrap();
    assert_eq!(manifest.name, "destination");
    assert!(
        manifest
            .previous_history_ids
            .iter()
            .any(|id| id.as_str() == old_id)
    );
    assert!(
        target
            .read_events()
            .unwrap()
            .iter()
            .any(|event| event.kind() == Some(SessionEventKind::UserInput)
                && event.cwd == origin_cwd)
    );
    let replay = crate::context::build_conversation_replay(Some(
        app.state.current_session.as_ref().unwrap(),
    ))
    .unwrap();
    assert!(format!("{:?}", replay.items).contains("History selected for a different filesystem"));
    assert!(
        late.try_send(TuiEvent::Error("late-old-history".into()))
            .is_err()
    );
    app.poll_sessions(&mut ui);
    assert!(!ui.status.contains("late-old-history"));
    assert!(!app.active_run && app.worker.is_none());
    assert!(
        app.state
            .session_manager
            .open_existing(target.id())
            .unwrap()
            .admit_standalone_writer()
            .is_err()
    );
    let config = app.config.clone();
    app.cleanup_after_run().unwrap();
    drop(app);
    store
        .remove_instance_copies(
            &workspace.id,
            &origin.id,
            &crate::sessions::SessionManager::new(config.paths.sessions.clone()),
            true,
        )
        .unwrap();
    assert!(!origin_cwd.exists());
    let context_after_restart = store.context_for_history(target.id()).unwrap().unwrap();
    assert_eq!(context_after_restart.instance_id, destination.id);
    let resumed = target.admit_standalone_writer().unwrap();
    let loaded = crate::tui::sessions::commands::load_startup_session_history(
        resumed,
        &config,
        &AgentCancellation::default(),
    )
    .unwrap();
    assert_eq!(
        loaded
            .session
            .read_events()
            .unwrap()
            .iter()
            .filter(|event| event.kind() == Some(SessionEventKind::UserInput))
            .count(),
        1
    );
    let (sender, _) = bounded(16);
    let mut restarted = test_app(&temp, sender);
    restarted.config = config.clone();
    restarted.default_config = config.clone();
    restarted.state.config = Some(config);
    restarted.state.cwd = context.cwd.clone();
    restarted.state.current_session = Some(loaded.session.clone());
    restarted.runtime_attachment =
        super::super::session_runtime::admit_runtime(&mut restarted.state).unwrap();
    let mut critical = super::super::tests::test_startup_critical();
    critical.update_restart_history = Some(loaded);
    let mut ui = restarted.initial_ui_state(None);
    restarted.apply_startup_critical(&mut ui, critical).unwrap();
    assert_eq!(ui.session_files.cwd, context.cwd);
    let files = format!("{:?}", ui.session_files.visible_text(0, 100, ui.theme));
    assert!(
        files.contains(&context.roots[0].alias) && files.contains(&context.roots[1].alias),
        "{files}"
    );
    assert!(!format!("{:?}", ui.session_files).contains(&origin_cwd.display().to_string()));
    assert!(restarted.worker.is_none() && !restarted.active_run);
    restarted.cleanup_after_run().unwrap();
}

fn wait_for_load(app: &mut MissionControlApp, ui: &mut state::MissionControlState) -> DrainResult {
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut drain = DrainResult::default();
    while drain.session_switch_loaded.is_empty() {
        app.reap_session_loading(&mut drain, ui);
        assert!(Instant::now() < deadline, "{}", ui.status);
        thread::sleep(Duration::from_millis(5));
    }
    drain
}

fn finish_load(
    app: &mut MissionControlApp,
    ui: &mut state::MissionControlState,
    receiver: &Receiver<TuiEvent>,
) {
    let deadline = Instant::now() + Duration::from_secs(6);
    while app.pending_session_switch.is_some() || app.session_load.is_pending() {
        let mut drain = DrainResult::default();
        app.reap_session_loading(&mut drain, ui);
        app.handle_session_switch_drain(ui, &drain, receiver);
        assert!(Instant::now() < deadline, "{}", ui.status);
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn admitted_history_clone_cannot_become_second_runtime() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, _) = bounded(16);
    let mut app = test_app(&temp, sender);
    app.state.current_session = Some(app.state.session_manager.create().unwrap());
    app.runtime_attachment = super::super::session_runtime::admit_runtime(&mut app.state).unwrap();
    let shell = app.state.clone();
    assert!(super::super::session_runtime::SessionRuntime::new(&app, shell, None).is_err());
    assert!(
        app.state
            .session_manager
            .open(app.state.active_session_id().unwrap().to_owned())
            .unwrap()
            .admit_standalone_writer()
            .is_err()
    );
    app.cleanup_after_run().unwrap();
    let retained_worker = app.state.current_session.clone().unwrap();
    let mut shell = app.state.clone();
    shell.current_session = Some(retained_worker.clone());
    drop(app);
    let (sender, _) = bounded(16);
    let other = test_app(&temp, sender);
    assert!(super::super::session_runtime::SessionRuntime::new(&other, shell, None).is_err());
    assert!(retained_worker.clone().claim_runtime().is_err());
}
