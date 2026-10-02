use super::super::tests::{command, create, repository, root, store};
use super::*;
use tempfile::TempDir;

#[test]
fn rename_preflights_all_roots_and_never_renames_unrelated_head_or_remotes() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let sources = [repository(&temp, "one"), repository(&temp, "two")];
    let workspace = store.create_workspace("workspace", &sources).unwrap();
    let instance = create(&store, &workspace, "owned");
    let first = root(&store, &instance, 0);
    let second = root(&store, &instance, 1);
    command(&first, &["checkout", "-b", "unrelated"]);
    command(&second, &["branch", "collision"]);
    assert!(
        store
            .rename_instance(&workspace.id, &instance.id, "collision", &manager)
            .is_err()
    );
    assert_eq!(
        command(&first, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "unrelated"
    );
    assert_eq!(
        store
            .read_instance(&workspace.id, &instance.id)
            .unwrap()
            .name,
        "owned"
    );
    command(&first, &["update-ref", "refs/remotes/origin/owned", "HEAD"]);
    store
        .rename_instance(&workspace.id, &instance.id, "renamed", &manager)
        .unwrap();
    assert_eq!(
        command(&first, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "unrelated"
    );
    assert!(
        command(&first, &["for-each-ref", "--format=%(refname)"])
            .contains("refs/remotes/origin/owned")
    );
    assert_eq!(
        command(&second, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "renamed"
    );
    assert_eq!(
        command(&sources[0], &["symbolic-ref", "--short", "HEAD"]).trim(),
        "main"
    );
    command(&second, &["checkout", "main"]);
    command(&second, &["branch", "-D", "renamed"]);
    assert!(
        store
            .rename_instance(&workspace.id, &instance.id, "missing", &manager)
            .is_err()
    );
    assert_eq!(
        store
            .read_instance(&workspace.id, &instance.id)
            .unwrap()
            .name,
        "renamed"
    );
}

#[test]
fn interrupted_rename_rolls_back_and_keeps_journal_when_owned_ref_changed() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let sources = [repository(&temp, "one"), repository(&temp, "two")];
    let workspace = store.create_workspace("workspace", &sources).unwrap();
    let instance = create(&store, &workspace, "owned");
    let mut journal = RenameJournal {
        format_version: WORKSPACE_FORMAT_VERSION,
        instance: instance.clone(),
        name: "renamed".into(),
        roots: Vec::new(),
    };
    for (index, copy) in instance.copied_roots.as_ref().unwrap().iter().enumerate() {
        journal.roots.push(RenameRoot {
            alias: copy.alias.clone(),
            branch: "owned".into(),
            head: command(&root(&store, &instance, index), &["rev-parse", "HEAD"])
                .trim()
                .into(),
        });
    }
    let path = store.rename_journal_path(&workspace.id, &instance.id);
    write_record(&path, &journal).unwrap();
    let first = root(&store, &instance, 0);
    command(&first, &["branch", "-m", "owned", "renamed"]);
    command(&first, &["commit", "--allow-empty", "-m", "changed"]);
    assert!(
        store
            .recover_instance_lifecycle(&workspace.id, &instance.id, &manager)
            .is_err()
    );
    assert!(path.exists());
    command(&first, &["reset", "--hard", &journal.roots[0].head]);
    store
        .recover_instance_lifecycle(&workspace.id, &instance.id, &manager)
        .unwrap();
    assert!(!path.exists());
    assert_eq!(
        command(&first, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "owned"
    );
}

#[test]
fn removal_waits_for_writer_clones_and_preserves_compaction_archives_and_sources() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let source = repository(&temp, "source");
    let workspace = store
        .create_workspace("workspace", std::slice::from_ref(&source))
        .unwrap();
    let instance = create(&store, &workspace, "owned");
    let session = manager
        .create()
        .unwrap()
        .admit_standalone_writer()
        .unwrap()
        .admit_instance_writer(&store.instance_writer_target(&workspace.id, &instance.id))
        .unwrap();
    let instance = store
        .attach_history(
            &workspace.id,
            &instance.id,
            session.id().to_owned().try_into().unwrap(),
        )
        .unwrap();
    let cwd = store.instance_context(&instance).unwrap().cwd;
    crate::sessions::record_session_event(
        Some(&session),
        &cwd,
        crate::sessions::SessionEventKind::UserInput,
        serde_json::json!({"text":"retain this"}),
    )
    .unwrap();
    let offset = fs::metadata(session.path()).unwrap().len();
    let snapshot = session.prepare_compaction_snapshot().unwrap();
    crate::sessions::record_session_compaction_at_byte_offset_with_snapshot(
        &session, &cwd, "summary", "local", "model", offset, snapshot,
    )
    .unwrap();
    let history_path = session.path().to_path_buf();
    let history_bytes = fs::read(&history_path).unwrap();
    let archive = session
        .path()
        .parent()
        .unwrap()
        .join(".history")
        .join(session.id());
    let archive_files = fs::read_dir(&archive).unwrap().count();
    let worker = session.clone();
    drop(session);
    assert!(
        store
            .remove_instance_copies(&workspace.id, &instance.id, &manager, true)
            .is_err()
    );
    assert!(cwd.exists());
    drop(worker);
    assert!(
        store
            .remove_instance_copies(&workspace.id, &instance.id, &manager, false)
            .is_err()
    );
    store
        .remove_instance_copies(&workspace.id, &instance.id, &manager, true)
        .unwrap();
    assert!(!cwd.exists());
    assert!(source.join("file").exists());
    assert_eq!(fs::read(history_path).unwrap(), history_bytes);
    assert_eq!(fs::read_dir(archive).unwrap().count(), archive_files);
    assert!(
        store
            .read_instance(&workspace.id, &instance.id)
            .unwrap()
            .removed_at
            .is_some()
    );
}

#[test]
fn removal_recovers_both_publication_boundaries_and_workspace_delete_requires_no_active_copies() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let source = repository(&temp, "source");
    let workspace = store
        .create_workspace("workspace", std::slice::from_ref(&source))
        .unwrap();
    let instance = create(&store, &workspace, "owned");
    let session = manager.create().unwrap();
    let instance = store
        .attach_history(
            &workspace.id,
            &instance.id,
            session.id().to_owned().try_into().unwrap(),
        )
        .unwrap();
    let cwd = store.instance_context(&instance).unwrap().cwd;
    crate::sessions::record_session_event(
        Some(&session),
        &cwd,
        crate::sessions::SessionEventKind::UserInput,
        serde_json::json!({"text":"saved"}),
    )
    .unwrap();
    assert!(
        store
            .delete_workspace(&workspace.id, &manager, true)
            .is_err()
    );
    let parent = store.workspace_dir(&workspace.id).join(COPIES_DIR);
    let copies = parent.join(instance.id.to_string());
    let retired = parent.join(format!(".deleted-v1-{}", instance.id));
    fs::rename(&copies, &retired).unwrap();
    store
        .recover_instance_lifecycle(&workspace.id, &instance.id, &manager)
        .unwrap();
    assert!(copies.exists());
    let mut removed = instance.clone();
    removed.removed_at = Some(Utc::now());
    fs::rename(&copies, &retired).unwrap();
    write_record(&store.instance_path(&workspace.id, &instance.id), &removed).unwrap();
    store
        .recover_instance_lifecycle(&workspace.id, &instance.id, &manager)
        .unwrap();
    assert!(!retired.exists());
    assert!(session.path().exists());
    assert!(
        store
            .delete_workspace(&workspace.id, &manager, false)
            .is_err()
    );
    store
        .delete_workspace(&workspace.id, &manager, true)
        .unwrap();
    assert!(source.join("file").exists());
    assert!(!session.path().exists());
    assert!(!store.workspace_dir(&workspace.id).exists());
}

#[cfg(unix)]
#[test]
fn rename_refuses_git_metadata_redirected_to_source() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let source = repository(&temp, "source");
    let workspace = store
        .create_workspace("workspace", std::slice::from_ref(&source))
        .unwrap();
    let instance = create(&store, &workspace, "owned");
    let copy = root(&store, &instance, 0);
    fs::remove_dir_all(copy.join(".git")).unwrap();
    std::os::unix::fs::symlink(source.join(".git"), copy.join(".git")).unwrap();
    assert!(
        store
            .rename_instance(&workspace.id, &instance.id, "renamed", &manager)
            .is_err()
    );
    assert_eq!(
        command(&source, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "main"
    );
}

#[test]
fn workspace_lifecycle_matrix_keeps_roots_histories_and_writer_ownership_independent() {
    use crate::sessions::{SessionEventKind, SessionManager, record_session_event};
    const CONFIG_ROOT: &str = "MAGI_TEST_WORKSPACE_MATRIX_ROOT";
    const TEST_NAME: &str = "workspaces::copies::lifecycle::tests::workspace_lifecycle_matrix_keeps_roots_histories_and_writer_ownership_independent";
    if let Some(config) = std::env::var_os(CONFIG_ROOT) {
        let config = PathBuf::from(config);
        let store = WorkspaceStore::for_config_root(&config);
        let manager = SessionManager::new(config.join("sessions"));
        let inventory = store.inventory().unwrap();
        assert_eq!(inventory.instances.len(), 4);
        for instance in inventory.instances {
            let history = instance.history_id.as_ref().unwrap();
            assert!(
                manager
                    .open_existing(history.as_str())
                    .unwrap()
                    .admit_standalone_writer()
                    .is_err()
            );
            // A different history cannot evade exclusive attachment to these copies.
            assert!(
                manager
                    .create()
                    .unwrap()
                    .admit_standalone_writer()
                    .unwrap()
                    .admit_instance_writer(
                        &store.instance_writer_target(&instance.workspace_id, &instance.id)
                    )
                    .is_err()
            );
        }
        return;
    }
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let config = temp.path().join("config");
    let manager = SessionManager::new(config.join("sessions"));
    let folder = temp.path().join("notes");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("file"), "base\n").unwrap();
    let sources = [
        repository(&temp, "alpha"),
        repository(&temp, "beta"),
        folder,
    ];
    let mut workspaces = Vec::new();
    let mut instances = Vec::new();
    let mut owners = Vec::new();
    for name in ["one", "two"] {
        let workspace = store.create_workspace(name, &sources).unwrap();
        for name in ["first", "second"] {
            let instance = create(&store, &workspace, name);
            let instance = store.ensure_instance_history(&instance, &manager).unwrap();
            let context = store.instance_context(&instance).unwrap();
            let owner = manager
                .open_existing(context.history_id.as_ref().unwrap().as_str())
                .unwrap()
                .admit_standalone_writer()
                .unwrap()
                .admit_instance_writer(&store.instance_writer_target(&workspace.id, &instance.id))
                .unwrap();
            assert!(
                manager
                    .open_existing(owner.id())
                    .unwrap()
                    .admit_standalone_writer()
                    .is_err()
            );
            owners.push(owner);
            instances.push(instance);
        }
        workspaces.push(workspace);
    }
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", TEST_NAME, "--quiet"])
        .env(CONFIG_ROOT, &config)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
    assert!(
        child.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
    let barrier = std::sync::Barrier::new(instances.len());
    std::thread::scope(|scope| {
        for (instance, owner) in instances.iter().zip(&owners) {
            let context = store.instance_context(instance).unwrap();
            let barrier = &barrier;
            scope.spawn(move || {
                barrier.wait();
                for root in &context.roots {
                    let text = format!(
                        "{}/{}/{}",
                        context.workspace_id, context.instance_id, root.alias
                    );
                    fs::write(root.copy.join("file"), &text).unwrap();
                    record_session_event(
                        Some(owner),
                        &context.cwd,
                        SessionEventKind::UserInput,
                        serde_json::json!({"text":text}),
                    )
                    .unwrap();
                }
            });
        }
    });
    for (instance, owner) in instances.iter().zip(&owners) {
        let context = store.instance_context(instance).unwrap();
        let events = owner.read_events().unwrap();
        let prompts = events
            .iter()
            .filter(|event| event.kind() == Some(SessionEventKind::UserInput))
            .collect::<Vec<_>>();
        assert_eq!(prompts.len(), sources.len());
        for (root, event) in context.roots.iter().zip(prompts) {
            assert_eq!(event.session_id, owner.id());
            assert_eq!(event.cwd, context.cwd);
            assert_eq!(
                event.payload["text"],
                fs::read_to_string(root.copy.join("file")).unwrap()
            );
        }
        assert!(
            store
                .remove_instance_copies(&instance.workspace_id, &instance.id, &manager, true)
                .is_err()
        );
        assert!(context.cwd.exists());
    }
    drop(owners);
    // Edit roots for future instances without changing any published root snapshot.
    store.remove_root(&workspaces[0].id, "beta").unwrap();
    for instance in &instances {
        assert_eq!(
            store
                .read_instance(&instance.workspace_id, &instance.id)
                .unwrap()
                .roots,
            instance.roots
        );
    }
    for [origin, destination] in instances.as_chunks::<2>().0 {
        let history = origin.history_id.as_ref().unwrap();
        let session = manager.open_existing(history.as_str()).unwrap();
        let history_before = fs::read(session.path()).unwrap();
        store
            .rename_instance(
                &destination.workspace_id,
                &destination.id,
                "renamed",
                &manager,
            )
            .unwrap();
        for index in 0..2 {
            assert_eq!(
                command(
                    &root(&store, destination, index),
                    &["branch", "--show-current"]
                )
                .trim(),
                "renamed"
            );
        }
        let renamed = store
            .read_instance(&destination.workspace_id, &destination.id)
            .unwrap();
        let context = store.instance_context(&renamed).unwrap();
        let reloaded = store
            .replace_instance_history(&context, history.clone())
            .unwrap();
        let destination_context = store.instance_context(&reloaded).unwrap();
        assert_eq!(destination_context.cwd, context.cwd);
        assert_eq!(destination_context.roots, context.roots);
        assert!(
            reloaded
                .previous_history_ids
                .contains(destination.history_id.as_ref().unwrap())
        );
        let mappings = store.history_root_mappings(&destination_context).unwrap();
        for source in &store.instance_context(origin).unwrap().roots {
            assert!(
                mappings.contains(&(
                    source.copy.clone(),
                    destination_context
                        .roots
                        .iter()
                        .find(|root| root.alias == source.alias)
                        .unwrap()
                        .copy
                        .clone()
                ))
            );
        }
        store
            .remove_instance_copies(&origin.workspace_id, &origin.id, &manager, true)
            .unwrap();
        assert_eq!(fs::read(session.path()).unwrap(), history_before);
        let restarted = WorkspaceStore::for_config_root(&config);
        assert_eq!(
            restarted
                .context_for_history(history.as_str())
                .unwrap()
                .as_ref(),
            Some(&destination_context)
        );
        for root in &destination_context.roots {
            assert_eq!(
                fs::read_to_string(root.copy.join("file")).unwrap(),
                format!(
                    "{}/{}/{}",
                    destination.workspace_id, destination.id, root.alias
                )
            );
        }
        restarted
            .remove_instance_copies(&destination.workspace_id, &destination.id, &manager, true)
            .unwrap();
        restarted
            .delete_workspace(&destination.workspace_id, &manager, true)
            .unwrap();
        assert!(!session.path().exists());
    }
    assert!(store.inventory().unwrap().workspaces.is_empty());
    for source in sources {
        assert_eq!(fs::read_to_string(source.join("file")).unwrap(), "base\n");
    }
}
