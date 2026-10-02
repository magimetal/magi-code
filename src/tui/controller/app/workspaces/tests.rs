use super::super::tests::test_app;
use super::*;

fn settle(app: &mut MissionControlApp, ui: &mut state::MissionControlState) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while app.workspaces.is_pending() {
        app.poll_workspaces(ui);
        assert!(
            Instant::now() < deadline,
            "workspace load stuck: {}",
            ui.status
        );
        thread::sleep(Duration::from_millis(1));
    }
}

fn workspace_app(temp: &tempfile::TempDir) -> MissionControlApp {
    let (events, _receiver) = bounded(1024);
    let mut app = test_app(temp, events);
    app.config.paths.workspace_required = true;
    app.default_config = app.config.clone();
    app
}

#[test]
fn first_workspace_creates_one_session_and_lifecycle_keeps_history() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("source");
    let other = temp.path().join("other");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&other).unwrap();
    let mut app = workspace_app(&temp);
    let mut ui = app.initial_ui_state(None);
    app.poll_workspaces(&mut ui);
    settle(&mut app, &mut ui);
    assert!(matches!(
        ui.modals.workspaces.form.as_ref().unwrap().operation,
        WorkspaceOperation::CreateWorkspace
    ));
    let form = ui.modals.workspaces.form.as_mut().unwrap();
    form.roots.set_value(root.to_str().unwrap());
    app.submit_workspace_form(&mut ui);
    assert!(ui.modals.workspaces.form.as_ref().unwrap().error.is_some());
    ui.modals
        .workspaces
        .form
        .as_mut()
        .unwrap()
        .name
        .set_value("Project");
    app.submit_workspace_form(&mut ui);
    settle(&mut app, &mut ui);
    let store = WorkspaceStore::for_config_root(&app.config.paths.root);
    let inventory = store.inventory().unwrap();
    assert_eq!(inventory.workspaces.len(), 1);
    assert_eq!(inventory.instances.len(), 1);
    assert!(app.config.paths.instance.is_some(), "{}", ui.status);
    let workspace = inventory.workspaces[0].id.clone();
    let first = app.instance_id.clone();
    let first_history = app.state.active_session_id().unwrap().to_owned();
    assert!(
        !ui.modals
            .workspaces
            .rows
            .iter()
            .find(|row| row.current)
            .unwrap()
            .name
            .is_empty()
    );
    assert!(app.worker.is_none());
    assert!(ui.modals.bash_approval.is_none());

    app.open_workspace_form(WorkspaceOperation::EditRoots(workspace.clone()), &mut ui);
    ui.modals
        .workspaces
        .form
        .as_mut()
        .unwrap()
        .roots
        .set_value(other.to_str().unwrap());
    app.submit_workspace_form(&mut ui);
    settle(&mut app, &mut ui);
    assert_eq!(
        app.config.paths.instance.as_ref().unwrap().roots[0].source,
        root.canonicalize().unwrap()
    );
    app.open_workspace_form(
        WorkspaceOperation::CreateSession(workspace.clone()),
        &mut ui,
    );
    ui.modals
        .workspaces
        .form
        .as_mut()
        .unwrap()
        .name
        .set_value("next-session");
    app.submit_workspace_form(&mut ui);
    settle(&mut app, &mut ui);
    let second = app.instance_id.clone();
    assert_ne!(second, first);
    assert_eq!(
        app.config.paths.instance.as_ref().unwrap().roots[0].source,
        other.canonicalize().unwrap()
    );
    assert_eq!(app.parked_sessions.len(), 1);

    app.open_workspace_form(
        WorkspaceOperation::RenameSession(workspace.clone(), first.clone()),
        &mut ui,
    );
    ui.modals
        .workspaces
        .form
        .as_mut()
        .unwrap()
        .name
        .set_value("renamed-session");
    app.submit_workspace_form(&mut ui);
    settle(&mut app, &mut ui);
    assert_eq!(
        store.read_instance(&workspace, &first).unwrap().name,
        "renamed-session"
    );
    app.open_workspace_form(
        WorkspaceOperation::DeleteSession(workspace.clone(), first.clone()),
        &mut ui,
    );
    assert!(
        ui.modals
            .workspaces
            .form
            .as_ref()
            .unwrap()
            .confirmation()
            .unwrap()
            .contains("History retained")
    );
    ui.modals
        .workspaces
        .form
        .as_mut()
        .unwrap()
        .name
        .set_value("DELETE");
    app.submit_workspace_form(&mut ui);
    settle(&mut app, &mut ui);
    assert!(
        store
            .read_instance(&workspace, &first)
            .unwrap()
            .removed_at
            .is_some(),
        "{}",
        ui.status
    );
    assert!(
        app.state
            .session_manager
            .open_existing(&first_history)
            .is_ok()
    );
    assert_eq!(store.inventory().unwrap().instances.len(), 1);
    app.workspace_key(
        KeyEvent::new(KeyCode::Char('h'), KeyModifiers::CONTROL),
        10,
        &mut ui,
    );
    ui.modals.workspaces.selected = ui.modals.workspaces.rows.iter().position(|row| matches!(&row.target, WorkspaceTarget::History(_, history) if history == &first_history)).unwrap();
    let destination = app.state.active_session_id().unwrap().to_owned();
    app.workspace_key(
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        10,
        &mut ui,
    );
    assert!(matches!(
        ui.modals.workspaces.form.as_ref().unwrap().operation,
        WorkspaceOperation::LoadHistory(_)
    ));
    app.submit_workspace_form(&mut ui);
    assert_eq!(app.state.active_session_id(), Some(destination.as_str()));
    assert!(app.pending_session_switch.is_none());
    ui.modals
        .workspaces
        .form
        .as_mut()
        .unwrap()
        .name
        .set_value("LOAD");
    app.submit_workspace_form(&mut ui);
    let (_sender, receiver) = bounded(1);
    let deadline = Instant::now() + Duration::from_secs(8);
    while app.pending_session_switch.is_some() {
        let mut result = DrainResult::default();
        app.reap_session_loading(&mut result, &mut ui);
        app.handle_session_switch_drain(&mut ui, &result, &receiver);
        assert!(Instant::now() < deadline, "{}", ui.status);
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        app.state.active_session_id(),
        Some(first_history.as_str()),
        "{}",
        ui.status
    );
    assert_eq!(app.instance_id, second);
    app.poll_workspaces(&mut ui);
    settle(&mut app, &mut ui);
    assert!(ui.modals.workspaces.rows.iter().any(|row| matches!(&row.target, WorkspaceTarget::Instance(_, id, Some(history)) if id == &second && history == &first_history)));
    app.cleanup_after_run().unwrap();
}

#[test]
fn restart_restores_empty_instances_and_keeps_damaged_records_visible_without_replaying_runs() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("source");
    std::fs::create_dir(&root).unwrap();
    let mut app = workspace_app(&temp);
    let store = WorkspaceStore::for_config_root(&app.config.paths.root);
    let workspace = store
        .create_workspace("Project", std::slice::from_ref(&root))
        .unwrap();
    let first = store
        .create_isolated_instance(&workspace.id, "empty-one", &Default::default())
        .unwrap();
    let second = store
        .create_isolated_instance(&workspace.id, "empty-two", &Default::default())
        .unwrap();
    store
        .save_instance_setup(&store.instance_context(&second).unwrap())
        .unwrap();
    let broken = store
        .create_isolated_instance(&workspace.id, "damaged", &Default::default())
        .unwrap();
    std::fs::write(
        app.config
            .paths
            .root
            .join("workspaces")
            .join(workspace.id.to_string())
            .join("instances")
            .join(format!("{}.json", broken.id)),
        "invalid",
    )
    .unwrap();
    let mut ui = app.initial_ui_state(None);
    app.poll_workspaces(&mut ui);
    settle(&mut app, &mut ui);
    assert!(app.worker.is_none());
    assert!(ui.running_prompt.is_none());
    assert!(ui.modals.bash_approval.is_none());
    assert!(app.state.active_session_id().is_some(), "{}", ui.status);
    assert_eq!(app.parked_sessions.len(), 1);
    assert_eq!(app.instance_id, second.id);
    assert_eq!(
        ui.modals
            .workspaces
            .rows
            .iter()
            .filter(|row| matches!(row.target, WorkspaceTarget::Instance(..)))
            .count(),
        2
    );
    assert!(
        ui.modals
            .workspaces
            .rows
            .iter()
            .any(|row| row.name.contains(&broken.id.to_string()))
    );
    let ids = store
        .inventory()
        .unwrap()
        .instances
        .iter()
        .map(|instance| instance.id.clone())
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(ids, [first.id, second.id].into_iter().collect());
    let parked = app.parked_sessions.values_mut().next().unwrap();
    parked.ui.apply_output_event(&OutputEvent::UserPrompt {
        text: "background run".into(),
    });
    parked.ui.start_running_prompt("background run".into());
    app.refresh_workspace_rows(&mut ui);
    assert!(
        ui.modals
            .workspaces
            .rows
            .iter()
            .any(|row| !row.current && row.status == "[running]")
    );
    let parked = app.parked_sessions.values_mut().next().unwrap();
    parked.ui.mark_running_prompt_canceled();
    app.refresh_workspace_rows(&mut ui);
    assert!(
        ui.modals
            .workspaces
            .rows
            .iter()
            .any(|row| !row.current && row.status == "[interrupted]")
    );
    let (response, _reply) = bounded(1);
    let mut parked = app.parked_sessions.pop_first().unwrap();
    parked.1.runtime.with_app(&mut app, |app| {
        app.runtime_event_sender(None)
            .try_send(TuiEvent::BashApprovalRequested {
                request: crate::bash_protection::BashApprovalRequest {
                    command: "background approval".into(),
                    score: 1.0,
                    confidence: 1.0,
                    probabilities: Default::default(),
                },
                response,
            })
            .unwrap();
    });
    app.parked_sessions.insert(parked.0, parked.1);
    app.poll_sessions(&mut ui);
    app.refresh_workspace_rows(&mut ui);
    assert!(ui.modals.bash_approval.is_none());
    assert!(
        ui.modals
            .workspaces
            .rows
            .iter()
            .any(|row| !row.current && row.status == "[needs-input]")
    );
    app.cleanup_after_run().unwrap();
}

#[test]
fn failed_workspace_creation_can_be_repaired_without_duplicate_sessions() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap().join("missing-root");
    let mut app = workspace_app(&temp);
    let mut ui = app.initial_ui_state(None);
    app.poll_workspaces(&mut ui);
    settle(&mut app, &mut ui);
    let form = ui.modals.workspaces.form.as_mut().unwrap();
    form.name.set_value("Project");
    form.roots.set_value(root.to_str().unwrap());
    app.submit_workspace_form(&mut ui);
    settle(&mut app, &mut ui);
    assert!(
        ui.modals
            .workspaces
            .notice
            .as_ref()
            .unwrap()
            .contains("failed")
    );
    assert_eq!(app.workspaces.inventory.workspaces.len(), 1);
    assert!(app.workspaces.inventory.instances.is_empty());
    assert!(ui.modals.workspaces.form.is_none());
    std::fs::create_dir(&root).unwrap();
    let workspace = app.workspaces.inventory.workspaces[0].id.clone();
    app.open_workspace_form(WorkspaceOperation::CreateSession(workspace), &mut ui);
    app.submit_workspace_form(&mut ui);
    settle(&mut app, &mut ui);
    assert_eq!(app.workspaces.inventory.workspaces.len(), 1);
    assert_eq!(app.workspaces.inventory.instances.len(), 1, "{}", ui.status);
    let workspace = app.workspaces.inventory.workspaces[0].id.clone();
    app.open_workspace_form(WorkspaceOperation::CreateSession(workspace), &mut ui);
    app.workspace_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), 10, &mut ui);
    assert!(ui.modals.workspaces.form.is_none());
    assert_eq!(
        WorkspaceStore::for_config_root(&app.config.paths.root)
            .inventory()
            .unwrap()
            .instances
            .len(),
        1
    );
    app.cleanup_after_run().unwrap();
}

#[test]
fn canceled_restoration_keeps_all_active_rows_for_retry() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("source");
    std::fs::create_dir(&root).unwrap();
    let mut app = workspace_app(&temp);
    let store = WorkspaceStore::for_config_root(&app.config.paths.root);
    let workspace = store.create_workspace("Project", &[root]).unwrap();
    for name in ["one", "two", "three"] {
        store
            .create_isolated_instance(&workspace.id, name, &Default::default())
            .unwrap();
    }
    let mut ui = app.initial_ui_state(None);
    app.poll_workspaces(&mut ui);
    app.workspaces.cancel.as_ref().unwrap().cancel();
    settle(&mut app, &mut ui);
    assert_eq!(app.workspaces.inventory.instances.len(), 3);
    app.load_workspaces(None, Vec::new(), &mut ui);
    settle(&mut app, &mut ui);
    assert!(app.config.paths.instance.is_some(), "{}", ui.status);
    assert_eq!(app.parked_sessions.len(), 2);
    app.cleanup_after_run().unwrap();
}

#[cfg(unix)]
#[test]
fn concurrent_workspace_runs_route_output_and_approvals_then_restart_without_replay() {
    let temp = tempfile::tempdir().unwrap();
    let sources = ["alpha", "beta", "notes"].map(|name| temp.path().join(name));
    for source in &sources {
        std::fs::create_dir(source).unwrap();
        std::fs::write(source.join("file"), "source unchanged").unwrap();
    }
    let mut app = workspace_app(&temp);
    app.settings.jev.enabled = false;
    let mut settings = serde_json::to_value(&app.settings).unwrap();
    settings["providers"]["custom"] = serde_json::json!({
        "local-one": {"label":"One", "base_url":"http://127.0.0.1:1/v1"},
        "local-two": {"label":"Two", "base_url":"http://127.0.0.1:1/v1"}
    });
    app.settings = serde_json::from_value(settings).unwrap();
    crate::config::write_settings(&app.config.paths, &app.settings).unwrap();
    let global_before = std::fs::read(&app.config.paths.settings_file).unwrap();
    for (index, provider) in ["local-one", "local-two"].iter().enumerate() {
        let models = (index * 2..index * 2 + 2)
            .map(|index| {
                crate::model_catalog::ModelCatalogEntry::new(*provider, format!("model-{index}"))
            })
            .collect::<Vec<_>>();
        crate::model_catalog::write_catalog_cache_for_configured_provider(
            &app.config.paths,
            provider,
            &models,
        )
        .unwrap();
    }
    let store = WorkspaceStore::for_config_root(&app.config.paths.root);
    let mut contexts = Vec::new();
    for name in ["one", "two"] {
        let workspace = store.create_workspace(name, &sources).unwrap();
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
        for name in ["first", "second"] {
            let instance = store
                .create_isolated_instance(&workspace.id, name, &Default::default())
                .unwrap();
            let instance = store
                .ensure_instance_history(&instance, &app.state.session_manager)
                .unwrap();
            contexts.push(store.instance_context(&instance).unwrap());
        }
    }
    let preferences = contexts
        .iter()
        .enumerate()
        .map(|(index, context)| {
            let preference = crate::sessions::preferences::SessionPreferences {
                provider: if index < 2 { "local-one" } else { "local-two" }.into(),
                model: format!("model-{index}"),
                requested_thinking: if index < 2 {
                    crate::thinking::ThinkingLevel::Low
                } else {
                    crate::thinking::ThinkingLevel::High
                },
            };
            let session = app
                .state
                .session_manager
                .open_existing(context.history_id.as_ref().unwrap().as_str())
                .unwrap();
            crate::sessions::record_session_event(
                Some(&session),
                &context.cwd,
                SessionEventKind::SessionPreferences,
                serde_json::to_value(&preference).unwrap(),
            )
            .unwrap();
            preference
        })
        .collect::<Vec<_>>();
    store.save_instance_setup(&contexts[0]).unwrap();
    let mut ui = app.initial_ui_state(None);
    app.poll_workspaces(&mut ui);
    settle(&mut app, &mut ui);
    assert_eq!(app.parked_sessions.len(), 3);
    let mut replies = Vec::new();
    for (index, context) in contexts.iter().enumerate() {
        let history = context.history_id.as_ref().unwrap().as_str();
        if app.state.active_session_id() != Some(history) {
            assert!(app.activate_parked_session(history, &mut ui));
        }
        assert_eq!(app.session_preferences.as_ref(), Some(&preferences[index]));
        assert_eq!(ui.provider, preferences[index].provider);
        assert_eq!(ui.model, preferences[index].model);
        assert_eq!(
            app.config.thinking_level,
            preferences[index].requested_thinking
        );
        for root in &context.roots {
            std::fs::write(
                root.copy.join("file"),
                format!("output-{index}-{}", root.alias),
            )
            .unwrap();
        }
        // All four child processes reach ready before any receives release.
        let files = context
            .roots
            .iter()
            .map(|root| format!("{}/file", root.alias))
            .collect::<Vec<_>>()
            .join(" ");
        app.submit_conversation_prompt(
            format!(
                "!printf ready > ready; while [ ! -f release ]; do sleep 0.01; done; cat {files}"
            ),
            &mut ui,
            crate::output::InvocationMode::MissionControl,
        );
        let worker_id = app.worker.as_ref().unwrap().outcome.worker_id();
        let (response, reply) = bounded(1);
        app.runtime_event_sender(Some(worker_id))
            .try_send(TuiEvent::BashApprovalRequested {
                request: crate::bash_protection::BashApprovalRequest {
                    command: format!("approval-{index}"),
                    score: 1.0,
                    confidence: 1.0,
                    probabilities: Default::default(),
                },
                response,
            })
            .unwrap();
        replies.push(reply);
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while contexts
        .iter()
        .any(|context| !context.cwd.join("ready").exists())
    {
        app.poll_sessions(&mut ui);
        assert!(
            Instant::now() < deadline,
            "children did not reach ready: {}",
            ui.status
        );
        thread::sleep(Duration::from_millis(1));
    }
    assert!(app.worker.is_some());
    assert!(
        app.parked_sessions
            .values()
            .all(|parked| parked.runtime.worker.is_some())
    );
    app.poll_sessions(&mut ui);
    let mut previous_request = None;
    for (index, context) in contexts.iter().enumerate() {
        let history = context.history_id.as_ref().unwrap().as_str();
        if app.state.active_session_id() != Some(history) {
            assert!(app.activate_parked_session(history, &mut ui));
        }
        let approval = ui.modals.bash_approval.as_ref().unwrap();
        assert_eq!(approval.request.command, format!("approval-{index}"));
        let request = approval.request_id;
        if let Some(previous) = previous_request {
            assert!(!ui.resolve_bash_approval_request(previous, true));
        }
        assert!(replies[index].is_empty());
        assert!(ui.resolve_bash_approval_request(request, index % 2 == 0));
        assert_eq!(
            replies[index].recv_timeout(Duration::from_secs(1)).unwrap(),
            index % 2 == 0
        );
        for pending in &replies[index + 1..] {
            assert!(pending.is_empty());
        }
        previous_request = Some(request);
    }
    for context in &contexts {
        std::fs::write(context.cwd.join("release"), "go").unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.worker.is_some()
        || app
            .parked_sessions
            .values()
            .any(|parked| parked.runtime.worker.is_some())
    {
        app.poll_sessions(&mut ui);
        assert!(
            Instant::now() < deadline,
            "runs did not retire: {}",
            ui.status
        );
        thread::sleep(Duration::from_millis(1));
    }
    for (index, context) in contexts.iter().enumerate() {
        let history = context.history_id.as_ref().unwrap().as_str();
        if app.state.active_session_id() != Some(history) {
            assert!(app.activate_parked_session(history, &mut ui));
        }
        let output = format!("{:?}", ui.nodes);
        for other in 0..contexts.len() {
            assert_eq!(
                output.contains(&format!("output-{other}-")),
                other == index,
                "{output}"
            );
        }
        for root in &context.roots {
            assert!(
                output.contains(&format!("output-{index}-{}", root.alias)),
                "{output}"
            );
        }
        assert!(ui.modals.bash_approval.is_none());
        assert_eq!(app.session_preferences.as_ref(), Some(&preferences[index]));
        assert_eq!(ui.provider, preferences[index].provider);
        assert_eq!(ui.model, preferences[index].model);
    }
    let selected = app.instance_id.clone();
    app.cleanup_after_run().unwrap();
    drop(app);
    let mut restarted = workspace_app(&temp);
    let mut ui = restarted.initial_ui_state(None);
    restarted.poll_workspaces(&mut ui);
    settle(&mut restarted, &mut ui);
    assert_eq!(restarted.instance_id, selected);
    assert_eq!(restarted.parked_sessions.len(), 3);
    assert!(restarted.worker.is_none());
    assert!(
        restarted
            .parked_sessions
            .values()
            .all(|parked| parked.runtime.worker.is_none()
                && parked.ui.modals.bash_approval.is_none())
    );
    assert!(ui.modals.bash_approval.is_none());
    for (index, context) in contexts.iter().enumerate() {
        let history = context.history_id.as_ref().unwrap().as_str();
        if restarted.state.active_session_id() != Some(history) {
            assert!(restarted.activate_parked_session(history, &mut ui));
        }
        assert_eq!(
            restarted.session_preferences.as_ref(),
            Some(&preferences[index])
        );
        assert_eq!(ui.provider, preferences[index].provider);
        assert_eq!(ui.model, preferences[index].model);
        assert_eq!(
            restarted.config.thinking_level,
            preferences[index].requested_thinking
        );
    }
    assert_eq!(
        std::fs::read(&restarted.config.paths.settings_file).unwrap(),
        global_before
    );
    restarted.cleanup_after_run().unwrap();
    for source in sources {
        assert_eq!(
            std::fs::read_to_string(source.join("file")).unwrap(),
            "source unchanged"
        );
    }
}
