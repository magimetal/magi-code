use super::*;
use crate::{
    checkpoints::{
        SnapshotContext, SnapshotExclusionReason, capture::FileSnapshotEvent, capture_file_snapshot,
    },
    config::McPaths,
};
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use tempfile::TempDir;

fn store(temp: &TempDir) -> CheckpointStore {
    CheckpointStore::new(temp.path().join("mc/checkpoints"))
}

fn context(temp: &TempDir) -> SnapshotContext {
    let paths = McPaths::from_root(temp.path().join("mc"));
    SnapshotContext {
        store: CheckpointStore::from_paths(&paths),
        paths,
        session_id: "session".to_string(),
        user_turn: 1,
    }
}

fn captured_record(
    store: &CheckpointStore,
    relative_path: impl Into<PathBuf>,
) -> SnapshotLedgerRecord {
    SnapshotLedgerRecord::new(FileSnapshotEvent {
        session_id: "session".to_string(),
        user_turn: 1,
        tool: SnapshotTool::Edit,
        cwd: PathBuf::new(),
        relative_path: relative_path.into(),
        pre: Some(store.write_blob(b"before").unwrap()),
        post: Some(store.write_blob(b"after").unwrap()),
        status: SnapshotCaptureStatus::Captured,
    })
}

fn assert_no_secret_path(text: &str) {
    let text = text.to_ascii_lowercase();
    assert!(!text.contains("auth.json"), "leaked auth.json: {text}");
    assert!(!text.contains(".env"), "leaked .env: {text}");
    assert!(!text.contains("id_rsa"), "leaked id_rsa: {text}");
}

#[cfg(unix)]
fn all_operation_plan(
    relative_path: impl Into<PathBuf>,
    pre: SnapshotBlobRef,
    expected_current: SnapshotBlobRef,
) -> RestorePlan {
    let relative_path = relative_path.into();
    RestorePlan {
        session_id: "session".to_string(),
        target_turn: 1,
        latest_turn: Some(1),
        diagnostics: Vec::new(),
        operations: vec![
            RestoreOperation {
                relative_path: relative_path.clone(),
                kind: RestoreOperationKind::Restore {
                    pre: pre.clone(),
                    expected_current: expected_current.clone(),
                },
            },
            RestoreOperation {
                relative_path: relative_path.clone(),
                kind: RestoreOperationKind::DeleteCreated { expected_current },
            },
            RestoreOperation {
                relative_path,
                kind: RestoreOperationKind::ResurrectDeleted { pre },
            },
        ],
    }
}

#[test]
fn snapshots_group_by_user_turn_ordinal() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    for turn in [2, 1] {
        store
            .append_record(&SnapshotLedgerRecord::new(FileSnapshotEvent {
                session_id: "session".to_string(),
                user_turn: turn,
                tool: SnapshotTool::Edit,
                cwd: temp.path().to_path_buf(),
                relative_path: PathBuf::from(format!("{turn}.txt")),
                pre: None,
                post: None,
                status: SnapshotCaptureStatus::Excluded {
                    reason: SnapshotExclusionReason::SecretPath,
                },
            }))
            .unwrap();
    }
    let changes = store.changes("session");
    assert_eq!(
        changes
            .turns
            .iter()
            .map(|turn| turn.user_turn)
            .collect::<Vec<_>>(),
        vec![1, 2]
    );
}

#[test]
fn changes_lists_rewindable_turns_without_bytes() {
    let temp = TempDir::new().unwrap();
    let context = context(&temp);
    let file = temp.path().join("file.txt");
    fs::write(&file, "after").unwrap();
    capture_file_snapshot(
        &context,
        temp.path(),
        SnapshotTool::WriteFile,
        &file,
        Some(b"before"),
        Some(b"after"),
    )
    .unwrap();
    let changes = context.store.changes("session");
    assert!(changes.turns[0].changes[0].rewindable);
    assert!(!format!("{changes:?}").contains("before"));
}

#[test]
fn changes_marks_missing_blob_unavailable() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    store
        .append_record(&SnapshotLedgerRecord::new(FileSnapshotEvent {
            session_id: "session".to_string(),
            user_turn: 1,
            tool: SnapshotTool::Edit,
            cwd: temp.path().to_path_buf(),
            relative_path: PathBuf::from("file.txt"),
            pre: Some(SnapshotBlobRef {
                sha256: "a".repeat(64),
                bytes: 1,
            }),
            post: None,
            status: SnapshotCaptureStatus::Captured,
        }))
        .unwrap();
    assert!(!store.changes("session").turns[0].changes[0].rewindable);
}

#[test]
fn parse_rewind_target_matrix() {
    assert_eq!(
        parse_rewind_target(None).unwrap(),
        ParsedRewindTarget::NeedsSelection
    );
    assert_eq!(
        parse_rewind_target(Some("3")).unwrap(),
        ParsedRewindTarget::Target {
            target_turn: 3,
            dry_run: false,
            mode: super::super::RewindMode::Conversation,
        }
    );
    assert_eq!(
        parse_rewind_target(Some("--dry-run --to 3")).unwrap(),
        ParsedRewindTarget::Target {
            target_turn: 3,
            dry_run: true,
            mode: super::super::RewindMode::Conversation,
        }
    );
    assert!(parse_rewind_target(Some("0")).is_err());
    assert!(parse_rewind_target(Some("1..2")).is_err());
    assert!(parse_rewind_target(Some("--to")).is_err());
}

#[test]
fn planner_merges_same_file_edits() {
    let temp = TempDir::new().unwrap();
    let context = context(&temp);
    let file = temp.path().join("file.txt");
    fs::write(&file, "c").unwrap();
    capture_file_snapshot(
        &context,
        temp.path(),
        SnapshotTool::Edit,
        &file,
        Some(b"a"),
        Some(b"b"),
    )
    .unwrap();
    let mut context2 = context.clone();
    context2.user_turn = 2;
    capture_file_snapshot(
        &context2,
        temp.path(),
        SnapshotTool::Edit,
        &file,
        Some(b"b"),
        Some(b"c"),
    )
    .unwrap();
    let plan = context.store.plan_rewind("session", temp.path(), 1);
    assert_eq!(plan.operations.len(), 1);
    assert!(matches!(
        plan.operations[0].kind,
        RestoreOperationKind::Restore { .. }
    ));
}

#[test]
fn planner_emits_skip_conflict_on_hash_mismatch() {
    let temp = TempDir::new().unwrap();
    let context = context(&temp);
    let file = temp.path().join("file.txt");
    fs::write(&file, "after").unwrap();
    capture_file_snapshot(
        &context,
        temp.path(),
        SnapshotTool::Edit,
        &file,
        Some(b"before"),
        Some(b"after"),
    )
    .unwrap();
    fs::write(&file, "changed").unwrap();
    let plan = context.store.plan_rewind("session", temp.path(), 1);
    assert!(matches!(
        plan.operations[0].kind,
        RestoreOperationKind::SkipConflict { .. }
    ));
}

#[test]
fn planner_emits_delete_created_and_resurrect_deleted() {
    let temp = TempDir::new().unwrap();
    let context = context(&temp);
    let created = temp.path().join("created.txt");
    fs::write(&created, "created").unwrap();
    capture_file_snapshot(
        &context,
        temp.path(),
        SnapshotTool::WriteFile,
        &created,
        None,
        Some(b"created"),
    )
    .unwrap();
    context
        .store
        .append_record(&SnapshotLedgerRecord::new(FileSnapshotEvent {
            session_id: "session".to_string(),
            user_turn: 1,
            tool: SnapshotTool::Edit,
            cwd: temp.path().to_path_buf(),
            relative_path: PathBuf::from("deleted.txt"),
            pre: Some(context.store.write_blob(b"old").unwrap()),
            post: None,
            status: SnapshotCaptureStatus::Captured,
        }))
        .unwrap();
    let plan = context.store.plan_rewind("session", temp.path(), 1);
    assert!(
        plan.operations
            .iter()
            .any(|op| matches!(op.kind, RestoreOperationKind::DeleteCreated { .. }))
    );
    assert!(
        plan.operations
            .iter()
            .any(|op| matches!(op.kind, RestoreOperationKind::ResurrectDeleted { .. }))
    );
}

#[test]
fn planner_tolerates_missing_ledger_and_blobs() {
    let temp = TempDir::new().unwrap();
    assert!(
        store(&temp)
            .plan_rewind("missing", temp.path(), 1)
            .operations
            .is_empty()
    );
}

#[test]
fn planner_skips_unsafe_ledger_paths() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    for path in [
        PathBuf::from("../outside"),
        PathBuf::from("/etc/passwd"),
        PathBuf::from(".git/config"),
        PathBuf::from("auth.json"),
        PathBuf::from(".env"),
        PathBuf::from("id_rsa"),
        PathBuf::from("mc/checkpoints/blob"),
        PathBuf::from("mc/sessions/session.jsonl"),
    ] {
        store.append_record(&captured_record(&store, path)).unwrap();
    }
    let plan = store.plan_rewind("session", temp.path(), 1);
    assert_eq!(plan.operations.len(), 8);
    assert!(
        plan.operations.iter().all(|operation| matches!(
            operation.kind,
            RestoreOperationKind::SkipUnavailable { .. }
        ))
    );
    let text = format!("{plan:?}");
    assert!(!text.contains("../outside"));
    assert!(!text.contains("/etc/passwd"));
    assert!(!text.contains(".git/config"));
    assert_no_secret_path(&text);
}

#[test]
fn planner_denies_case_insensitive_protected_paths() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    for path in [
        PathBuf::from(".GIT/config"),
        PathBuf::from("AUTH.JSON"),
        PathBuf::from(".ENV.production"),
        PathBuf::from("ID_RSA"),
        PathBuf::from("MC/CHECKPOINTS/blob"),
        PathBuf::from("MC/SESSIONS/session.jsonl"),
    ] {
        store.append_record(&captured_record(&store, path)).unwrap();
    }

    let plan = store.plan_rewind("session", temp.path(), 1);
    assert_eq!(plan.operations.len(), 6);
    assert!(
        plan.operations.iter().all(|operation| matches!(
            operation.kind,
            RestoreOperationKind::SkipUnavailable { .. }
        ))
    );
    assert_no_secret_path(&format!("{plan:?}"));
}

#[cfg(unix)]
#[test]
fn non_utf8_components_are_compared_without_lossy_access_paths() {
    use std::os::unix::ffi::OsStringExt;

    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let non_utf8_name = OsString::from_vec(vec![b'c', 0x80]);
    let path = PathBuf::from(non_utf8_name).join("file.txt");
    assert!(safe_rewind_target_path(&store, temp.path(), &path).is_ok());
}

#[test]
fn executor_skips_unsafe_operation_paths_before_io() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let outside = temp
        .path()
        .parent()
        .unwrap()
        .join("outside-rewind-victim.txt");
    fs::write(&outside, "unchanged").unwrap();
    fs::create_dir_all(temp.path().join(".git")).unwrap();
    let pre = store.write_blob(b"before").unwrap();
    let expected_current = SnapshotBlobRef {
        sha256: sha256_hex(b"unchanged"),
        bytes: 9,
    };
    let plan = RestorePlan {
        session_id: "session".to_string(),
        target_turn: 1,
        latest_turn: Some(1),
        diagnostics: Vec::new(),
        operations: vec![
            RestoreOperation {
                relative_path: PathBuf::from("../outside-rewind-victim.txt"),
                kind: RestoreOperationKind::Restore {
                    pre: pre.clone(),
                    expected_current: expected_current.clone(),
                },
            },
            RestoreOperation {
                relative_path: PathBuf::from("/etc/passwd"),
                kind: RestoreOperationKind::DeleteCreated {
                    expected_current: expected_current.clone(),
                },
            },
            RestoreOperation {
                relative_path: PathBuf::from("auth.json"),
                kind: RestoreOperationKind::ResurrectDeleted { pre: pre.clone() },
            },
            RestoreOperation {
                relative_path: PathBuf::from(".git/config"),
                kind: RestoreOperationKind::ResurrectDeleted { pre },
            },
        ],
    };
    let execution = store.execute_plan(&plan, temp.path());
    assert!(
        execution
            .results
            .iter()
            .all(|result| result.status == RestoreStatus::SkipUnavailable)
    );
    assert_eq!(fs::read_to_string(outside).unwrap(), "unchanged");
    assert!(!temp.path().join(".git/config").exists());
}

#[test]
fn executor_reports_sanitized_filesystem_failure() {
    let temp = TempDir::new().unwrap();
    let context = context(&temp);
    let file = temp.path().join("safe.txt");
    fs::write(&file, "after").unwrap();
    capture_file_snapshot(
        &context,
        temp.path(),
        SnapshotTool::Edit,
        &file,
        Some(b"before"),
        Some(b"after"),
    )
    .unwrap();
    let plan = context.store.plan_rewind("session", temp.path(), 1);
    let execution = execute_plan_with_failure(&context.store, &plan, temp.path(), "write");
    let result = &execution.results[0];
    assert_eq!(result.status, RestoreStatus::SkipUnavailable);
    assert_eq!(result.reason.as_deref(), Some("write failed"));
    let payload = rewind_event_payload(&plan, &execution).to_string();
    assert!(payload.contains("write failed"));
    assert!(!payload.contains(temp.path().to_string_lossy().as_ref()));
    assert!(!payload.contains("before"));
    assert!(!fs::read_dir(temp.path()).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".magi-rewind-")
    }));
}

#[test]
fn executor_deletes_created_directly_and_keeps_post_blob() {
    let temp = TempDir::new().unwrap();
    let context = context(&temp);
    let file = temp.path().join("created.txt");
    fs::write(&file, "created").unwrap();
    capture_file_snapshot(
        &context,
        temp.path(),
        SnapshotTool::WriteFile,
        &file,
        None,
        Some(b"created"),
    )
    .unwrap();
    let plan = context.store.plan_rewind("session", temp.path(), 1);
    let expected = match &plan.operations[0].kind {
        RestoreOperationKind::DeleteCreated { expected_current } => expected_current.clone(),
        kind => panic!("expected delete-created operation, got {kind:?}"),
    };
    let execution = context.store.execute_plan(&plan, temp.path());
    assert_eq!(execution.results[0].status, RestoreStatus::DeletedCreated);
    assert!(!file.exists());
    assert_eq!(context.store.read_blob(&expected).unwrap(), b"created");
}

#[cfg(unix)]
#[test]
fn executor_rejects_symlink_parent_for_every_operation() {
    let temp = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let store = store(&temp);
    let outside_target = outside.path().join("target.txt");
    fs::write(&outside_target, "outside").unwrap();
    symlink(outside.path(), temp.path().join("link")).unwrap();
    let plan = all_operation_plan(
        "link/target.txt",
        store.write_blob(b"before").unwrap(),
        store.write_blob(b"after").unwrap(),
    );

    let execution = store.execute_plan(&plan, temp.path());
    assert_eq!(execution.results.len(), 3);
    assert!(
        execution
            .results
            .iter()
            .all(|result| result.status == RestoreStatus::SkipUnavailable)
    );
    assert_eq!(fs::read_to_string(&outside_target).unwrap(), "outside");
}

#[cfg(unix)]
#[test]
fn executor_rejects_final_symlink_for_every_operation() {
    let temp = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let store = store(&temp);
    let parent = temp.path().join("parent");
    fs::create_dir(&parent).unwrap();
    let outside_target = outside.path().join("target.txt");
    fs::write(&outside_target, "outside").unwrap();
    symlink(&outside_target, parent.join("target.txt")).unwrap();
    let plan = all_operation_plan(
        "parent/target.txt",
        store.write_blob(b"before").unwrap(),
        store.write_blob(b"after").unwrap(),
    );

    let execution = store.execute_plan(&plan, temp.path());
    assert_eq!(execution.results.len(), 3);
    assert!(
        execution
            .results
            .iter()
            .all(|result| result.status == RestoreStatus::SkipUnavailable)
    );
    assert_eq!(fs::read_to_string(&outside_target).unwrap(), "outside");
    assert!(
        fs::symlink_metadata(parent.join("target.txt"))
            .unwrap()
            .is_symlink()
    );
}

#[cfg(unix)]
#[test]
fn executor_uses_held_parent_after_ambient_parent_replacement() {
    let temp = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    let store = store(&temp);
    let cwd = temp.path().join("workspace");
    let parent = cwd.join("parent");
    let moved_parent = cwd.join("parent-moved");
    fs::create_dir_all(&parent).unwrap();
    let target = parent.join("target.txt");
    fs::write(&target, "after").unwrap();
    let outside_target = outside.path().join("target.txt");
    fs::write(&outside_target, "outside").unwrap();
    let plan = RestorePlan {
        session_id: "session".to_string(),
        target_turn: 1,
        latest_turn: Some(1),
        diagnostics: Vec::new(),
        operations: vec![RestoreOperation {
            relative_path: PathBuf::from("parent/target.txt"),
            kind: RestoreOperationKind::Restore {
                pre: store.write_blob(b"before").unwrap(),
                expected_current: store.write_blob(b"after").unwrap(),
            },
        }],
    };
    let hook_called = std::cell::Cell::new(false);
    let execution = execute_plan_with_parent_hook(&store, &plan, &cwd, || {
        hook_called.set(true);
        fs::rename(&parent, &moved_parent).unwrap();
        symlink(outside.path(), &parent).unwrap();
    });

    assert!(hook_called.get());
    assert_eq!(execution.results[0].status, RestoreStatus::Restored);
    assert_eq!(
        fs::read_to_string(moved_parent.join("target.txt")).unwrap(),
        "before"
    );
    assert_eq!(fs::read_to_string(&outside_target).unwrap(), "outside");
    assert!(fs::symlink_metadata(&parent).unwrap().is_symlink());
}

#[test]
fn replacement_after_initial_hash_is_restored_as_conflict() {
    {
        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        let file = temp.path().join("restore.txt");
        fs::write(&file, "after").unwrap();
        let plan = RestorePlan {
            session_id: "session".to_string(),
            target_turn: 1,
            latest_turn: Some(1),
            diagnostics: Vec::new(),
            operations: vec![RestoreOperation {
                relative_path: PathBuf::from("restore.txt"),
                kind: RestoreOperationKind::Restore {
                    pre: store.write_blob(b"before").unwrap(),
                    expected_current: store.write_blob(b"after").unwrap(),
                },
            }],
        };
        let execution = execute_plan_with_target_hook(&store, &plan, temp.path(), || {
            fs::write(&file, "replacement").unwrap();
        });
        assert_eq!(execution.results[0].status, RestoreStatus::SkipConflict);
        assert_eq!(fs::read_to_string(&file).unwrap(), "replacement");
    }
    {
        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        let file = temp.path().join("delete.txt");
        fs::write(&file, "created").unwrap();
        let plan = RestorePlan {
            session_id: "session".to_string(),
            target_turn: 1,
            latest_turn: Some(1),
            diagnostics: Vec::new(),
            operations: vec![RestoreOperation {
                relative_path: PathBuf::from("delete.txt"),
                kind: RestoreOperationKind::DeleteCreated {
                    expected_current: SnapshotBlobRef {
                        sha256: sha256_hex(b"created"),
                        bytes: 7,
                    },
                },
            }],
        };
        let execution = execute_plan_with_target_hook(&store, &plan, temp.path(), || {
            fs::write(&file, "replacement").unwrap();
        });
        assert_eq!(execution.results[0].status, RestoreStatus::SkipConflict);
        assert_eq!(fs::read_to_string(&file).unwrap(), "replacement");
    }
}

#[test]
fn replacement_after_quarantine_is_never_overwritten_or_deleted() {
    {
        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        let file = temp.path().join("restore.txt");
        fs::write(&file, "after").unwrap();
        let plan = RestorePlan {
            session_id: "session".to_string(),
            target_turn: 1,
            latest_turn: Some(1),
            diagnostics: Vec::new(),
            operations: vec![RestoreOperation {
                relative_path: PathBuf::from("restore.txt"),
                kind: RestoreOperationKind::Restore {
                    pre: store.write_blob(b"before").unwrap(),
                    expected_current: store.write_blob(b"after").unwrap(),
                },
            }],
        };
        let execution = execute_plan_with_quarantine_hook(&store, &plan, temp.path(), || {
            fs::write(&file, "replacement").unwrap();
        });
        assert_eq!(execution.results[0].status, RestoreStatus::SkipConflict);
        assert_eq!(fs::read_to_string(&file).unwrap(), "replacement");
    }
    {
        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        let file = temp.path().join("delete.txt");
        fs::write(&file, "created").unwrap();
        let plan = RestorePlan {
            session_id: "session".to_string(),
            target_turn: 1,
            latest_turn: Some(1),
            diagnostics: Vec::new(),
            operations: vec![RestoreOperation {
                relative_path: PathBuf::from("delete.txt"),
                kind: RestoreOperationKind::DeleteCreated {
                    expected_current: SnapshotBlobRef {
                        sha256: sha256_hex(b"created"),
                        bytes: 7,
                    },
                },
            }],
        };
        let execution = execute_plan_with_quarantine_hook(&store, &plan, temp.path(), || {
            fs::write(&file, "replacement").unwrap();
        });
        assert_eq!(execution.results[0].status, RestoreStatus::DeletedCreated);
        assert_eq!(fs::read_to_string(&file).unwrap(), "replacement");
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn quarantine_destination_race_preserves_source_and_occupant() {
    let temp = TempDir::new().unwrap();
    let parent = CapDir::open_ambient_dir(temp.path(), ambient_authority()).unwrap();
    let source_path = temp.path().join("source.txt");
    fs::write(&source_path, b"source").unwrap();
    let (temp_name, temp_hash) =
        prepare_rewind_temp_file(&parent, b"temporary", None, false).unwrap();
    let temp_cleanup = TempFileCleanupGuard::new(&parent, temp_name, temp_hash);
    let occupied_path = std::cell::RefCell::new(None);

    let result = move_entry_to_quarantine_with_attempts(
        &parent,
        OsStr::new("source.txt"),
        "quarantine",
        1,
        |destination| {
            let path = temp.path().join(Path::new(destination));
            fs::write(&path, b"occupant").unwrap();
            *occupied_path.borrow_mut() = Some(path);
        },
    );
    let error = result.expect_err("occupied destination must be a conflict");
    assert_eq!(error.kind(), ErrorKind::AlreadyExists);

    // Cleanup of the failed move may remove only its own temporary file.
    drop(temp_cleanup);
    let occupied_path = occupied_path.into_inner().unwrap();
    assert_eq!(fs::read(&source_path).unwrap(), b"source");
    assert_eq!(fs::read(&occupied_path).unwrap(), b"occupant");
}

#[test]
fn executor_reports_each_injected_filesystem_failure_phase() {
    let temp = TempDir::new().unwrap();
    let context = context(&temp);
    let file = temp.path().join("safe.txt");
    fs::write(&file, "after").unwrap();
    capture_file_snapshot(
        &context,
        temp.path(),
        SnapshotTool::Edit,
        &file,
        Some(b"before"),
        Some(b"after"),
    )
    .unwrap();
    let plan = context.store.plan_rewind("session", temp.path(), 1);
    for (phase, reason) in [
        ("hash", "hash check failed"),
        ("blob read", "blob read failed"),
        ("write", "write failed"),
    ] {
        let result =
            &execute_plan_with_failure(&context.store, &plan, temp.path(), phase).results[0];
        assert_eq!(result.status, RestoreStatus::SkipUnavailable);
        assert_eq!(result.reason.as_deref(), Some(reason));
    }
}

#[test]
fn executor_reports_delete_failure() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let file = temp.path().join("created.txt");
    fs::write(&file, "created").unwrap();
    let plan = RestorePlan {
        session_id: "session".to_string(),
        target_turn: 1,
        latest_turn: Some(1),
        diagnostics: Vec::new(),
        operations: vec![RestoreOperation {
            relative_path: PathBuf::from("created.txt"),
            kind: RestoreOperationKind::DeleteCreated {
                expected_current: SnapshotBlobRef {
                    sha256: sha256_hex(b"created"),
                    bytes: 7,
                },
            },
        }],
    };
    let result = &execute_plan_with_failure(&store, &plan, temp.path(), "delete").results[0];
    assert_eq!(result.status, RestoreStatus::SkipUnavailable);
    assert_eq!(result.reason.as_deref(), Some("delete failed"));
}

#[test]
fn ancestor_sync_failure_is_precommit_and_does_not_create_target() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let plan = RestorePlan {
        session_id: "session".to_string(),
        target_turn: 1,
        latest_turn: Some(1),
        diagnostics: Vec::new(),
        operations: vec![RestoreOperation {
            relative_path: PathBuf::from("new/nested/file.txt"),
            kind: RestoreOperationKind::ResurrectDeleted {
                pre: store.write_blob(b"recovered").unwrap(),
            },
        }],
    };

    let execution = execute_plan_with_failure(&store, &plan, temp.path(), "ancestor sync");
    assert_eq!(execution.results[0].status, RestoreStatus::SkipUnavailable);
    assert_eq!(execution.results[0].reason.as_deref(), Some("write failed"));
    assert!(!temp.path().join("new").exists());
}

#[test]
fn final_sync_failure_reports_committed_mutation() {
    let temp = TempDir::new().unwrap();
    let context = context(&temp);
    let file = temp.path().join("safe.txt");
    fs::write(&file, "after").unwrap();
    capture_file_snapshot(
        &context,
        temp.path(),
        SnapshotTool::Edit,
        &file,
        Some(b"before"),
        Some(b"after"),
    )
    .unwrap();
    let plan = context.store.plan_rewind("session", temp.path(), 1);

    let execution = execute_plan_with_failure(&context.store, &plan, temp.path(), "final sync");
    let result = &execution.results[0];
    assert_eq!(result.status, RestoreStatus::Restored);
    assert_eq!(result.reason.as_deref(), Some(COMMITTED_UNDURABLE_WARNING));
    assert_eq!(fs::read_to_string(file).unwrap(), "before");
}

#[test]
fn rewind_payload_omits_reason_for_success_and_bounds_diagnostics() {
    let plan = RestorePlan {
        session_id: "session".to_string(),
        target_turn: 1,
        latest_turn: Some(1),
        diagnostics: Vec::new(),
        operations: Vec::new(),
    };
    let execution = RewindExecution {
        results: vec![RestoreOperationResult {
            relative_path: PathBuf::from("safe.txt"),
            status: RestoreStatus::Restored,
            reason: None,
        }],
    };
    let item = &rewind_event_payload(&plan, &execution)["paths"][0];
    assert_eq!(item, &json!({"path":"safe.txt", "status":"restored"}));
    assert_eq!(sanitized_diagnostic("x".repeat(600)).chars().count(), 500);
}

#[test]
fn secret_paths_are_redacted_from_changes_payload_and_replay() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    for path in ["auth.json", ".env", "id_rsa"] {
        store
            .append_record(&SnapshotLedgerRecord::new(FileSnapshotEvent {
                session_id: "session".to_string(),
                user_turn: 1,
                tool: SnapshotTool::WriteFile,
                cwd: temp.path().to_path_buf(),
                relative_path: PathBuf::from(path),
                pre: None,
                post: None,
                status: SnapshotCaptureStatus::Excluded {
                    reason: SnapshotExclusionReason::SecretPath,
                },
            }))
            .unwrap();
    }
    let changes = store.changes("session");
    assert_no_secret_path(&format!("{changes:?}"));
    assert!(
        changes.turns[0]
            .changes
            .iter()
            .all(|change| change.relative_path == Path::new(REDACTED_PATH))
    );
    let plan = RestorePlan {
        session_id: "session".to_string(),
        target_turn: 1,
        latest_turn: Some(1),
        diagnostics: Vec::new(),
        operations: Vec::new(),
    };
    let execution = RewindExecution {
        results: ["auth.json", ".env", "id_rsa"]
            .into_iter()
            .map(|path| RestoreOperationResult {
                relative_path: PathBuf::from(path),
                status: RestoreStatus::SkipUnavailable,
                reason: None,
            })
            .collect(),
    };
    let payload = rewind_event_payload(&plan, &execution);
    assert_no_secret_path(&payload.to_string());
    assert_no_secret_path(&replay_rewind_context(&payload).unwrap());
}

#[test]
fn executor_rechecks_hash_before_restore() {
    let temp = TempDir::new().unwrap();
    let context = context(&temp);
    let file = temp.path().join("file.txt");
    fs::write(&file, "after").unwrap();
    capture_file_snapshot(
        &context,
        temp.path(),
        SnapshotTool::Edit,
        &file,
        Some(b"before"),
        Some(b"after"),
    )
    .unwrap();
    let plan = context.store.plan_rewind("session", temp.path(), 1);
    fs::write(&file, "changed").unwrap();
    let execution = context.store.execute_plan(&plan, temp.path());
    assert_eq!(execution.results[0].status, RestoreStatus::SkipConflict);
}
