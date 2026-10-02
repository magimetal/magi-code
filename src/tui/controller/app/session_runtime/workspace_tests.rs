use super::super::tests::{test_app, test_area};
use super::*;
use crate::{
    cancellation::AgentCancellation, sessions::record_session_event, workspaces::WorkspaceStore,
};

#[test]
fn workspace_new_switches_copies_without_canceling_run_and_rejects_retired_events() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("file.txt"), "original").unwrap();
    let (sender, receiver) = bounded(16);
    let mut app = test_app(&temp, sender);
    app.settings.jev.enabled = false;
    let store = WorkspaceStore::for_config_root(&app.config.paths.root);
    let workspace = store
        .create_workspace("workspace", std::slice::from_ref(&source))
        .unwrap();
    store
        .update_settings(
            &workspace.id,
            serde_json::to_value(&app.settings)
                .unwrap()
                .as_object()
                .unwrap()
                .clone(),
        )
        .unwrap();
    let first = store
        .create_isolated_instance(&workspace.id, "first", &AgentCancellation::default())
        .unwrap();
    let session = app.state.session_manager.create().unwrap();
    let first = store
        .attach_history(
            &workspace.id,
            &first.id,
            session.id().to_owned().try_into().unwrap(),
        )
        .unwrap();
    let context = store.instance_context(&first).unwrap();
    record_session_event(
        Some(&session),
        &context.cwd,
        SessionEventKind::Diagnostic,
        serde_json::json!({"level":"info", "message":"created"}),
    )
    .unwrap();
    record_session_event(
        Some(&session),
        &context.cwd,
        SessionEventKind::UserInput,
        serde_json::json!({"text":"inspect workspace files"}),
    )
    .unwrap();
    let loaded = crate::tui::sessions::runtime::LoadedRuntime::load(
        &app.default_config,
        session.id(),
        context.cwd.clone(),
        &AgentCancellation::default(),
    )
    .unwrap();
    let mut shell = app.state.clone();
    shell.current_session = Some(session.clone());
    let runtime = SessionRuntime::from_loaded(&app, shell, loaded).unwrap();
    let mut ui = app.initial_ui_state(None);
    app.activate_session_runtime(runtime, app.initial_ui_state(None), &mut ui);
    app.restore_session_preferences(&mut ui, None);
    assert_eq!(app.instance_id, first.id);
    let alias = &context.roots[0].alias;
    std::fs::write(context.roots[0].copy.join("file.txt"), "first-copy").unwrap();
    app.submit_conversation_prompt(
        format!("!sleep 0.2; cat {alias}/file.txt"),
        &mut ui,
        crate::output::InvocationMode::MissionControl,
    );
    let cancel = app.worker.as_ref().unwrap().cancel.clone();
    let first_worker_id = app.worker.as_ref().unwrap().outcome.worker_id();
    let retired = app.runtime_event_sender(Some(first_worker_id));
    app.submit("/new".into(), &mut ui, &receiver, test_area());
    assert!(app.pending_session_switch.is_some());
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.pending_session_switch.is_some() {
        let mut drain = DrainResult::default();
        app.reap_session_loading(&mut drain, &mut ui);
        app.handle_session_switch_drain(&mut ui, &drain, &receiver);
        app.poll_sessions(&mut ui);
        assert!(Instant::now() < deadline, "{}", ui.status);
        thread::yield_now();
    }
    assert_ne!(app.instance_id, first.id);
    assert_ne!(app.state.cwd, context.cwd);
    assert!(!cancel.load(Ordering::SeqCst));
    let second_id = app.state.active_session_id().unwrap().to_owned();
    assert_eq!(
        std::fs::read_to_string(
            app.config.paths.instance.as_ref().unwrap().roots[0]
                .copy
                .join("file.txt")
        )
        .unwrap(),
        "original"
    );
    app.submit_conversation_prompt(
        format!("!cat {alias}/file.txt"),
        &mut ui,
        crate::output::InvocationMode::MissionControl,
    );
    while app.worker.is_some()
        || app
            .parked_sessions
            .values()
            .any(|parked| parked.runtime.worker.is_some())
    {
        app.poll_sessions(&mut ui);
        assert!(Instant::now() < deadline, "runs did not retire");
        thread::yield_now();
    }
    assert!(
        format!("{:?}", ui.nodes).contains("original"),
        "{} {:?}",
        ui.status,
        ui.nodes
    );
    assert!(!format!("{:?}", ui.nodes).contains("first-copy"));
    app.activate_parked_session(session.id(), &mut ui);
    assert!(format!("{:?}", ui.nodes).contains("first-copy"));
    let (response, reply) = bounded(1);
    retired
        .try_send(TuiEvent::BashApprovalRequested {
            request: crate::bash_protection::BashApprovalRequest {
                command: "late".into(),
                score: 1.0,
                confidence: 1.0,
                probabilities: Default::default(),
            },
            response,
        })
        .unwrap();
    retired
        .try_send(TuiEvent::Output(OutputEvent::AssistantComplete {
            text: "late-old-run".into(),
        }))
        .unwrap();
    app.poll_sessions(&mut ui);
    assert!(!reply.recv().unwrap());
    assert!(ui.modals.bash_approval.is_none());
    assert!(!format!("{:?}", ui.transcript).contains("late-old-run"));
    // Restarting the same persisted instance changes generation, not its history identity.
    let stale_generation = app.runtime_event_sender(None);
    let new_generation = app.session_generation + 1;
    app.session_generation = new_generation;
    stale_generation
        .try_send(TuiEvent::Error("late-generation".into()))
        .unwrap();
    app.poll_sessions(&mut ui);
    assert!(!ui.status.contains("late-generation"));
    let wrong_instance = crate::tui::runtime_events::RuntimeEventSender::new(
        app.session_events.clone(),
        crate::tui::runtime_events::RuntimeEventIdentity {
            instance_id: crate::workspaces::ActiveInstanceId::generate(),
            generation: app.session_generation,
        },
        None,
    );
    let (response, reply) = bounded(1);
    wrong_instance
        .try_send(TuiEvent::BashApprovalRequested {
            request: crate::bash_protection::BashApprovalRequest {
                command: "wrong-instance".into(),
                score: 1.0,
                confidence: 1.0,
                probabilities: Default::default(),
            },
            response,
        })
        .unwrap();
    app.poll_sessions(&mut ui);
    assert!(!reply.recv().unwrap());
    assert!(ui.modals.bash_approval.is_none());
    assert!(app.activate_parked_session(&second_id, &mut ui));
    let rows = crate::tui::sessions::commands::workspace_session_picker_rows(
        &app.state.session_manager,
        Some(&second_id),
        &app.config.paths,
        &app.state.cwd,
    )
    .unwrap();
    assert_eq!(rows.len(), 2);
    let empty = store
        .create_isolated_instance(&workspace.id, "empty", &Default::default())
        .unwrap();
    let rows = crate::tui::sessions::commands::workspace_session_picker_rows(
        &app.state.session_manager,
        Some(&second_id),
        &app.config.paths,
        &app.state.cwd,
    )
    .unwrap();
    assert_eq!(rows.len(), 3);
    assert!(
        store
            .read_instance(&workspace.id, &empty.id)
            .unwrap()
            .history_id
            .is_some()
    );
    assert!(app.activate_parked_session(session.id(), &mut ui));
    let checkpoint_store = crate::checkpoints::CheckpointStore::from_paths(&app.config.paths);
    let tools = crate::tools::ToolRuntime::new_with_full_settings_and_mcp_with_disabled_tools(
        app.state.cwd.clone(),
        app.config.paths.clone(),
        app.settings.clone(),
        None,
        Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
    )
    .unwrap();
    tools
        .set_checkpoint_context(Some(crate::checkpoints::SnapshotContext {
            store: checkpoint_store.clone(),
            paths: app.config.paths.clone(),
            session_id: session.id().to_owned(),
            user_turn: 1,
        }))
        .unwrap();
    let edited = tools.dispatch(
        "write",
        serde_json::json!({
            "path":context.roots[0].copy.join("file.txt"), "content":"after-turn",
        }),
    );
    assert!(edited.success, "{}", edited.content);
    let plan = checkpoint_store.plan_rewind(session.id(), &app.state.cwd, 1);
    assert_eq!(plan.operations.len(), 1);
    app.start_rewind_execution(plan, crate::checkpoints::RewindMode::Both, &mut ui);
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.state.active_session_id() == Some(session.id()) {
        app.poll_sessions(&mut ui);
        let mut drain = DrainResult::default();
        app.reap_session_loading(&mut drain, &mut ui);
        app.handle_session_switch_drain(&mut ui, &drain, &receiver);
        assert!(Instant::now() < deadline, "{}", ui.status);
        thread::yield_now();
    }
    let fork_context = app.config.paths.instance.as_ref().unwrap();
    assert_ne!(fork_context.instance_id, first.id);
    assert_ne!(fork_context.cwd, context.cwd);
    assert_eq!(fork_context.roots[0].source, context.roots[0].source);
    assert_eq!(
        std::fs::read_to_string(fork_context.roots[0].copy.join("file.txt")).unwrap(),
        "first-copy"
    );
    assert_eq!(
        std::fs::read_to_string(context.roots[0].copy.join("file.txt")).unwrap(),
        "after-turn"
    );
    // Rapid parked selections coalesce; shutdown must flush the final visible setup.
    assert!(app.activate_parked_session(&second_id, &mut ui));
    assert!(app.activate_parked_session(session.id(), &mut ui));
    assert_eq!(app.instance_id, first.id);
    app.cleanup_after_run().unwrap();
    assert!(app.parked_sessions.is_empty());
    assert!(!app.session_load.is_pending());
    assert!(!app.session_setup.is_pending());
    drop(app);
    let inventory = store.inventory().unwrap();
    let restored = inventory
        .instances
        .iter()
        .find(|instance| Some(&instance.id) == inventory.selected.as_ref())
        .unwrap();
    assert_eq!(restored.id, first.id);
    assert_eq!(store.instance_context(restored).unwrap().cwd, context.cwd);
}
