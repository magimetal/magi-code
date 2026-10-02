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
