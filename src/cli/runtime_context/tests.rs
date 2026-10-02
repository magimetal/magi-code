use super::*;
use clap::Parser;

#[test]
fn conflicting_launch_directories_restore_same_workspace_identity_and_roots() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    let other = temp.path().join("other");
    std::fs::create_dir_all(source.join(".magi-code")).unwrap();
    std::fs::create_dir_all(other.join(".magi-code")).unwrap();
    std::fs::write(source.join(".magi-code/settings.json"), "invalid project A").unwrap();
    std::fs::write(other.join(".magi-code/settings.json"), "invalid project B").unwrap();
    let root = temp.path().join("config");
    let paths = McPaths::from_root_and_project_dir(root.clone(), source.clone());
    let store = WorkspaceStore::for_config_root(&root);
    let workspace = store
        .create_workspace("project", std::slice::from_ref(&source))
        .unwrap();
    let instance = store
        .create_isolated_instance(&workspace.id, "amber-pine", &Default::default())
        .unwrap();
    let instance = store
        .ensure_instance_history(&instance, &SessionManager::new(paths.sessions.clone()))
        .unwrap();
    let context = store.instance_context(&instance).unwrap();
    store.save_instance_setup(&context).unwrap();
    let workspace_id = workspace.id.to_string();
    let instance_id = instance.id.to_string();
    let history_id = instance.history_id.as_ref().unwrap().as_str();
    for cwd in [source, other] {
        for flags in [
            vec!["magi-code"],
            vec!["magi-code", "--continue"],
            vec!["magi-code", "--update-restart"],
            vec!["magi-code", "--resume", history_id],
            vec![
                "magi-code",
                "--workspace",
                &workspace_id,
                "--instance",
                &instance_id,
            ],
        ] {
            let mut args = CliArgs::parse_from(flags);
            let (bound, actual_cwd) = bind(
                &mut args,
                McPaths::from_root_and_project_dir(root.clone(), cwd.clone()),
                cwd.clone(),
            )
            .unwrap();
            assert_eq!(bound.instance.as_deref(), Some(&context));
            assert_eq!(actual_cwd, context.cwd);
            assert!(args.initial_prompt.is_none());
            assert!(args.startup_session.is_some());
            assert_eq!(bound.project_settings_file, context.manifest_path);
        }
    }
    assert_eq!(store.inventory().unwrap().instances.len(), 1);
}

#[test]
fn empty_registry_uses_neutral_context_and_requires_workspace_for_prompt() {
    let temp = tempfile::tempdir().unwrap();
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("config"), temp.path().to_owned());
    let mut args = CliArgs::parse_from(["magi-code"]);
    let (bound, cwd) = bind(&mut args, paths.clone(), temp.path().to_owned()).unwrap();
    assert!(bound.workspace_required);
    assert!(bound.instance.is_none());
    assert!(bound.local_settings_file.is_none());
    assert_eq!(cwd, paths.state.join("workspace-startup"));
    assert!(args.startup_session.is_none());
    for flags in [
        vec!["magi-code", "--prompt", "hello"],
        vec!["magi-code", "--no-session"],
        vec!["magi-code", "--resume", "standalone"],
    ] {
        assert!(
            bind(
                &mut CliArgs::parse_from(flags),
                paths.clone(),
                temp.path().to_owned()
            )
            .is_err()
        );
    }
}

#[test]
fn damaged_instance_and_locked_history_remain_visible_without_creating_replacements() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    std::fs::create_dir(&source).unwrap();
    let paths = McPaths::from_root_and_project_dir(temp.path().join("config"), source.clone());
    let store = WorkspaceStore::for_config_root(&paths.root);
    let workspace = store
        .create_workspace("project", std::slice::from_ref(&source))
        .unwrap();
    let broken = store
        .create_isolated_instance(&workspace.id, "broken", &Default::default())
        .unwrap();
    let healthy = store
        .create_isolated_instance(&workspace.id, "healthy", &Default::default())
        .unwrap();
    let healthy = store
        .ensure_instance_history(&healthy, &SessionManager::new(paths.sessions.clone()))
        .unwrap();
    std::fs::write(
        paths
            .root
            .join("workspaces")
            .join(workspace.id.to_string())
            .join("instances")
            .join(format!("{}.json", broken.id)),
        "broken JSON",
    )
    .unwrap();
    let inventory = store.inventory().unwrap();
    assert_eq!(inventory.instances.len(), 1);
    assert!(
        inventory
            .errors
            .iter()
            .any(|message| message.contains(&broken.id.to_string()))
    );
    let mut first = CliArgs::parse_from(["magi-code"]);
    let (selected, _) = bind(&mut first, paths.clone(), source.clone()).unwrap();
    assert_eq!(selected.instance.unwrap().instance_id, healthy.id);
    let mut second = CliArgs::parse_from(["magi-code"]);
    let (locked, _) = bind(&mut second, paths.clone(), source).unwrap();
    assert!(locked.instance.is_none());
    assert!(second.startup_session.is_none());
    assert_eq!(store.inventory().unwrap().instances.len(), 1);
    assert_eq!(store.inventory().unwrap().errors.len(), 1);
}

#[test]
fn explicit_workspace_launch_saves_selection_for_continue_with_prompt() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    std::fs::create_dir(&source).unwrap();
    let paths = McPaths::from_root_and_project_dir(temp.path().join("config"), source.clone());
    let store = WorkspaceStore::for_config_root(&paths.root);
    let workspace = store
        .create_workspace("Project", std::slice::from_ref(&source))
        .unwrap();
    store
        .create_isolated_instance(&workspace.id, "earlier-session", &Default::default())
        .unwrap();
    let mut explicit = CliArgs::parse_from(["magi-code", "--workspace", &workspace.id.to_string()]);
    let (selected, _) = bind(&mut explicit, paths.clone(), source.clone()).unwrap();
    let instance = selected.instance.unwrap();
    assert_eq!(
        store.inventory().unwrap().selected.as_ref(),
        Some(&instance.instance_id)
    );
    drop(explicit);
    let mut continued =
        CliArgs::parse_from(["magi-code", "--continue", "--prompt", "inspect roots"]);
    let (restored, _) = bind(&mut continued, paths, source).unwrap();
    assert_eq!(restored.instance.as_deref(), Some(instance.as_ref()));
    assert_eq!(continued.initial_prompt.as_deref(), Some("inspect roots"));
    assert_eq!(store.inventory().unwrap().instances.len(), 2);
}

#[test]
fn reloaded_histories_resume_latest_destination_across_workspaces_and_launch_directories() {
    let temp = tempfile::tempdir().unwrap();
    let sources = [temp.path().join("alpha"), temp.path().join("beta")];
    for source in &sources {
        std::fs::create_dir(source).unwrap();
    }
    let config_root = temp.path().join("config");
    let paths = McPaths::from_root_and_project_dir(config_root.clone(), temp.path().to_owned());
    let store = WorkspaceStore::for_config_root(&config_root);
    let manager = SessionManager::new(paths.sessions.clone());
    let mut instances = Vec::new();
    for name in ["one", "two"] {
        let workspace = store.create_workspace(name, &sources).unwrap();
        let mut pair = Vec::new();
        for name in ["origin", "destination"] {
            let instance = store
                .create_isolated_instance(&workspace.id, name, &Default::default())
                .unwrap();
            pair.push(store.ensure_instance_history(&instance, &manager).unwrap());
        }
        let origin = store.instance_context(&pair[0]).unwrap();
        let destination = store.instance_context(&pair[1]).unwrap();
        let old_history = destination.history_id.clone().unwrap();
        let reloaded = store
            .replace_instance_history(&destination, origin.history_id.clone().unwrap())
            .unwrap();
        assert!(reloaded.previous_history_ids.contains(&old_history));
        instances.push((origin, store.instance_context(&reloaded).unwrap()));
    }
    for (origin, destination) in &instances {
        let history = destination.history_id.as_ref().unwrap().as_str();
        assert_eq!(
            store.context_for_history(history).unwrap().as_ref(),
            Some(destination)
        );
        // Selection deliberately points elsewhere; --resume must resolve the loaded history.
        let other = instances
            .iter()
            .find(|(other, _)| other.workspace_id != origin.workspace_id)
            .unwrap();
        for cwd in &sources {
            store.save_instance_setup(&other.0).unwrap();
            let mut args = CliArgs::parse_from(["magi-code", "--resume", history]);
            let (bound, actual_cwd) = bind(
                &mut args,
                McPaths::from_root_and_project_dir(config_root.clone(), cwd.clone()),
                cwd.clone(),
            )
            .unwrap();
            assert_eq!(bound.instance.as_deref(), Some(destination));
            assert_eq!(actual_cwd, destination.cwd);
            assert_eq!(args.startup_session.as_ref().unwrap().id(), history);
        }
    }
    assert_eq!(store.inventory().unwrap().instances.len(), 4);
}
