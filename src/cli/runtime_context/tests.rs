use super::*;
use clap::Parser;

#[test]
fn workspace_attachment_resume_and_continue_keep_persisted_identity_and_copies() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("file.txt"), "original").unwrap();
    let paths = McPaths::from_root_and_project_dir(temp.path().join("config"), source.clone());
    let store = WorkspaceStore::for_config_root(&paths.root);
    let workspace = store
        .create_workspace("workspace", std::slice::from_ref(&source))
        .unwrap();
    let mut args =
        CliArgs::try_parse_from(["magi-code", "--workspace", &workspace.id.to_string()]).unwrap();
    let (bound, cwd) = bind(&mut args, paths.clone(), source.clone()).unwrap();
    let context = bound.instance.as_ref().unwrap();
    assert_eq!(cwd, context.cwd);
    assert_ne!(cwd, source);
    let history = args.resume.as_ref().unwrap();
    assert_eq!(context.history_id.as_ref().unwrap().as_str(), history);
    std::fs::write(context.roots[0].copy.join("file.txt"), "edited").unwrap();
    for arguments in [
        vec![
            "magi-code".into(),
            "--workspace".into(),
            workspace.id.to_string(),
            "--instance".into(),
            context.instance_id.to_string(),
        ],
        vec!["magi-code".into(), "--resume".into(), history.clone()],
        vec!["magi-code".into(), "--continue".into()],
    ] {
        let mut args = CliArgs::try_parse_from(arguments).unwrap();
        let (resumed, resumed_cwd) = bind(&mut args, paths.clone(), source.clone()).unwrap();
        assert_eq!(resumed.instance, bound.instance);
        assert_eq!(resumed_cwd, cwd);
        assert_eq!(args.resume.as_ref(), Some(history));
    }
    assert_eq!(
        std::fs::read_to_string(source.join("file.txt")).unwrap(),
        "original"
    );
    let fork = store
        .fork_isolated_instance(context, &Default::default())
        .unwrap();
    let fork = store
        .ensure_instance_history(&fork, &SessionManager::new(paths.sessions.clone()))
        .unwrap();
    let fork_context = store.instance_context(&fork).unwrap();
    assert_ne!(fork_context.instance_id, context.instance_id);
    assert_eq!(fork_context.roots[0].source, context.roots[0].source);
    assert_eq!(
        std::fs::read_to_string(fork_context.roots[0].copy.join("file.txt")).unwrap(),
        "edited"
    );
    std::fs::write(fork_context.roots[0].copy.join("file.txt"), "fork-edited").unwrap();
    assert_eq!(
        std::fs::read_to_string(context.roots[0].copy.join("file.txt")).unwrap(),
        "edited"
    );
}

#[test]
fn concurrent_empty_instance_attachment_admits_one_history() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    std::fs::create_dir(&source).unwrap();
    let paths = McPaths::from_root_and_project_dir(temp.path().join("config"), source.clone());
    let store = WorkspaceStore::for_config_root(&paths.root);
    let workspace = store
        .create_workspace("workspace", std::slice::from_ref(&source))
        .unwrap();
    let instance = store
        .create_isolated_instance(&workspace.id, "empty", &Default::default())
        .unwrap();
    let histories = std::thread::scope(|scope| {
        let jobs = (0..2)
            .map(|_| {
                scope.spawn(|| {
                    let mut args = CliArgs::try_parse_from([
                        "magi-code",
                        "--workspace",
                        &workspace.id.to_string(),
                        "--instance",
                        &instance.id.to_string(),
                    ])
                    .unwrap();
                    bind(&mut args, paths.clone(), source.clone()).unwrap();
                    args.resume.unwrap()
                })
            })
            .collect::<Vec<_>>();
        jobs.into_iter()
            .map(|job| job.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(histories[0], histories[1]);
    assert_eq!(
        SessionManager::new(paths.sessions)
            .list_metadata_summaries()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn startup_restores_idle_setup_and_recovers_locked_history_without_running_work() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    std::fs::create_dir(&source).unwrap();
    let paths = McPaths::from_root_and_project_dir(temp.path().join("config"), source.clone());
    let store = WorkspaceStore::for_config_root(&paths.root);
    let workspace = store
        .create_workspace("workspace", std::slice::from_ref(&source))
        .unwrap();
    let mut args = CliArgs::parse_from(["magi-code", "--workspace", &workspace.id.to_string()]);
    let (bound, cwd) = bind(&mut args, paths.clone(), source.clone()).unwrap();
    let original = bound.instance.unwrap();
    let mut restart = CliArgs::parse_from(["magi-code"]);
    let (restored, restored_cwd) = bind(&mut restart, paths.clone(), source.clone()).unwrap();
    assert_eq!(
        restored.instance.as_ref().unwrap().instance_id,
        original.instance_id
    );
    assert_eq!(restored_cwd, cwd);
    assert!(restart.initial_prompt.is_none());
    let retained_worker = restart.startup_session.take().unwrap();
    let mut contender = CliArgs::parse_from(["magi-code"]);
    let (fallback, _) = bind(&mut contender, paths.clone(), source).unwrap();
    assert_ne!(
        fallback.instance.as_ref().unwrap().instance_id,
        original.instance_id
    );
    assert!(contender.initial_prompt.is_none());
    assert!(cwd.exists());
    assert!(retained_worker.path().exists());
    assert!(
        SessionManager::new(paths.sessions)
            .open(retained_worker.id().to_owned())
            .unwrap()
            .admit_standalone_writer()
            .is_err()
    );
}
