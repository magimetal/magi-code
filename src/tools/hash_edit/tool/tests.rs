use super::super::{
    format::compute_file_hash,
    input::{SplitOptions, parse_input},
};
use super::*;
use crate::cancellation::AgentCancellation;
use crate::tools::ToolRuntime;
use serde_json::json;
use std::fs;
use std::sync::{Arc, atomic::AtomicBool};

fn read_tag(runtime: &ToolRuntime, path: &str, text: &str) -> String {
    let canonical = runtime.cwd.join(path).canonicalize().unwrap();
    runtime
        .hashline_snapshots
        .lock()
        .unwrap()
        .record(&canonical, text, 1..=text.lines().count())
}

#[test]
fn hash_edit_success_writes_and_returns_fresh_tag() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "one\ntwo\n").unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();
    let tag = read_tag(&runtime, "a.txt", "one\ntwo\n");

    let result = runtime.dispatch(
        "hash_edit",
        json!({"input": format!("[a.txt#{tag}]\nSWAP 2.=2:\n+TWO")}),
    );

    assert!(result.success, "{}", result.content);
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "one\nTWO\n"
    );
    assert!(result.content.contains(&compute_file_hash("one\nTWO\n")));
    assert!(result.display.edit_diff.unwrap().contains("-two"));
}

#[test]
fn hash_edit_cancellation_before_commit_leaves_move_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("a.txt");
    let dest = dir.path().join("b.txt");
    fs::write(&source, "one\n").unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();
    let tag = read_tag(&runtime, "a.txt", "one\n");
    let cancellation = AgentCancellation::new(Arc::new(AtomicBool::new(true)));

    let error = runtime
        .hash_edit_inner(
            HashEditArgs {
                input: format!("[a.txt#{tag}]\nMV b.txt"),
            },
            &cancellation,
        )
        .unwrap_err();

    assert!(crate::cancellation::is_run_canceled(&error));
    assert_eq!(fs::read_to_string(source).unwrap(), "one\n");
    assert!(!dest.exists());
}

#[test]
fn hash_edit_move_commit_does_not_recheck_cancellation_after_mutation() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "one\n").unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();
    let tag = read_tag(&runtime, "a.txt", "one\n");
    let input = format!("[a.txt#{tag}]\nMV b.txt");
    let sections = parse_input(
        &input,
        SplitOptions {
            cwd: Some(runtime.cwd_canonical.clone()),
            path: None,
        },
    )
    .unwrap();
    let resolved = runtime.resolve_hash_edit_sections(sections).unwrap();
    let prepared = runtime.prepare_hash_edit_sections(resolved).unwrap();
    let (cancellation, handle) = AgentCancellation::default().child_token();

    let result = runtime.commit_one_hash_edit(&prepared[0], &cancellation);
    handle.cancel();

    assert!(result.is_ok());
    assert_eq!(
        fs::read_to_string(dir.path().join("b.txt")).unwrap(),
        "one\n"
    );

    assert!(!dir.path().join("a.txt").exists());
}

#[test]
fn hash_edit_validation_failure_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "one\ntwo\n").unwrap();
    fs::write(dir.path().join("b.txt"), "red\nblue\n").unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();
    let tag_a = read_tag(&runtime, "a.txt", "one\ntwo\n");
    let tag_b = read_tag(&runtime, "b.txt", "red\nblue\n");

    let result = runtime.dispatch(
        "hash_edit",
        json!({"input": format!("[a.txt#{tag_a}]\nSWAP 2.=2:\n+TWO\n[b.txt#{tag_b}]\nSWAP 9.=9:\n+NOPE")}),
    );

    assert!(!result.success);
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "one\ntwo\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("b.txt")).unwrap(),
        "red\nblue\n"
    );
}

#[test]
fn hash_edit_moves_and_relocates_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "one\n").unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();
    let tag = read_tag(&runtime, "a.txt", "one\n");

    let result = runtime.dispatch(
        "hash_edit",
        json!({"input": format!("[a.txt#{tag}]\nMV b.txt")}),
    );

    assert!(result.success, "{}", result.content);
    assert!(!dir.path().join("a.txt").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join("b.txt")).unwrap(),
        "one\n"
    );
    let dest = dir.path().join("b.txt").canonicalize().unwrap();
    assert!(
        runtime
            .hashline_snapshots
            .lock()
            .unwrap()
            .head(&dest)
            .is_some()
    );
}

#[test]
fn hash_edit_removes_and_invalidates_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "one\n").unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();
    let canonical = dir.path().join("a.txt").canonicalize().unwrap();
    let tag = read_tag(&runtime, "a.txt", "one\n");

    let result = runtime.dispatch("hash_edit", json!({"input": format!("[a.txt#{tag}]\nREM")}));

    assert!(result.success, "{}", result.content);
    assert!(!canonical.exists());
    assert!(
        runtime
            .hashline_snapshots
            .lock()
            .unwrap()
            .head(&canonical)
            .is_none()
    );
}

#[cfg(unix)]
#[test]
fn hash_edit_rejects_symlink_and_existing_destination() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("real.txt"), "one\n").unwrap();
    fs::write(dir.path().join("dest.txt"), "dest\n").unwrap();
    symlink(dir.path().join("real.txt"), dir.path().join("link.txt")).unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();
    let tag = read_tag(&runtime, "real.txt", "one\n");

    let symlink_result = runtime.dispatch(
        "hash_edit",
        json!({"input": format!("[link.txt#{tag}]\nREM")}),
    );
    assert!(!symlink_result.success);
    assert!(symlink_result.content.contains("symlink"));

    let existing_dest = runtime.dispatch(
        "hash_edit",
        json!({"input": format!("[real.txt#{tag}]\nMV dest.txt")}),
    );
    assert!(!existing_dest.success);
    assert!(existing_dest.content.contains("already exists"));
}
#[test]
fn hash_edit_success_metadata_covers_update_move_delete_and_noop() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();

    fs::write(dir.path().join("update.txt"), "one\ntwo\n").unwrap();
    let update_tag = read_tag(&runtime, "update.txt", "one\ntwo\n");
    let update = runtime.dispatch(
        "hash_edit",
        json!({"input": format!("[update.txt#{update_tag}]\nSWAP 2.=2:\n+TWO")}),
    );
    assert!(update.success, "{}", update.content);
    assert_eq!(update.metadata["outcome"], "success");
    assert_eq!(update.metadata["sections"], 1);
    assert_eq!(update.metadata["committed"], 1);
    assert_eq!(update.metadata["added"], 1);
    assert_eq!(update.metadata["removed"], 1);
    assert_eq!(update.metadata["stale_recovery"], false);
    assert_eq!(update.metadata["files"][0]["path"], "update.txt");
    assert_eq!(update.metadata["files"][0]["operation"], "update");
    assert_eq!(update.metadata["files"][0]["status"], "committed");

    fs::write(dir.path().join("move.txt"), "one\n").unwrap();
    let move_tag = read_tag(&runtime, "move.txt", "one\n");
    let moved = runtime.dispatch(
        "hash_edit",
        json!({"input": format!("[move.txt#{move_tag}]\nMV moved.txt")}),
    );
    assert!(moved.success, "{}", moved.content);
    assert_eq!(moved.metadata["files"][0]["path"], "move.txt");
    assert_eq!(moved.metadata["files"][0]["destination"], "moved.txt");
    assert_eq!(moved.metadata["files"][0]["operation"], "move");
    assert_eq!(moved.metadata["added"], 0);
    assert_eq!(moved.metadata["removed"], 0);

    fs::write(dir.path().join("delete.txt"), "one\ntwo\n").unwrap();
    let delete_tag = read_tag(&runtime, "delete.txt", "one\ntwo\n");
    let deleted = runtime.dispatch(
        "hash_edit",
        json!({"input": format!("[delete.txt#{delete_tag}]\nREM")}),
    );
    assert!(deleted.success, "{}", deleted.content);
    assert_eq!(deleted.metadata["files"][0]["operation"], "delete");
    assert_eq!(deleted.metadata["added"], 0);
    assert_eq!(deleted.metadata["removed"], 2);

    fs::write(dir.path().join("noop.txt"), "same\n").unwrap();
    let noop_tag = read_tag(&runtime, "noop.txt", "same\n");
    let noop = runtime.dispatch(
        "hash_edit",
        json!({"input": format!("[noop.txt#{noop_tag}]\nSWAP 1.=1:\n+same")}),
    );
    assert!(noop.success, "{}", noop.content);
    assert_eq!(noop.metadata["files"][0]["operation"], "noop");
    assert_eq!(noop.metadata["added"], 0);
    assert_eq!(noop.metadata["removed"], 0);
}

#[test]
fn hash_edit_stale_metadata_has_typed_tags_and_section_count() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "one\n").unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();

    let result = runtime.dispatch("hash_edit", json!({"input":"[a.txt#ABCD]\nDEL 1"}));

    assert!(!result.success);
    assert_eq!(result.metadata["outcome"], "stale_tag");
    assert_eq!(result.metadata["error_kind"], "stale_tag");
    assert_eq!(result.metadata["path"], "a.txt");
    assert_eq!(result.metadata["expected_tag"], "ABCD");
    assert_eq!(result.metadata["current_tag"], compute_file_hash("one\n"));
    assert_eq!(result.metadata["sections"], 1);
    assert_eq!(result.metadata["committed"], 0);
}

#[test]
fn hash_edit_success_metadata_marks_stale_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let old = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";
    fs::write(dir.path().join("a.txt"), old).unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();
    let tag = read_tag(&runtime, "a.txt", old);
    fs::write(
        dir.path().join("a.txt"),
        "one\ntwo\nthree\nfour\nfive\nsix\nSEVEN\n",
    )
    .unwrap();

    let result = runtime.dispatch(
        "hash_edit",
        json!({"input": format!("[a.txt#{tag}]\nSWAP 1.=1:\n+ONE")}),
    );

    assert!(result.success, "{}", result.content);
    assert_eq!(result.metadata["stale_recovery"], true);
    assert_eq!(result.metadata["files"][0]["stale_recovery"], true);
}

#[test]
fn hash_edit_partial_metadata_is_deterministic_after_prior_commit() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "one\n").unwrap();
    fs::write(dir.path().join("b.txt"), "two\n").unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();
    let tag_a = read_tag(&runtime, "a.txt", "one\n");
    let tag_b = read_tag(&runtime, "b.txt", "two\n");
    let input = format!("[a.txt#{tag_a}]\nSWAP 1.=1:\n+ONE\n[b.txt#{tag_b}]\nMV c.txt");
    let sections = parse_input(
        &input,
        SplitOptions {
            cwd: Some(runtime.cwd_canonical.clone()),
            path: None,
        },
    )
    .unwrap();
    let resolved = runtime.resolve_hash_edit_sections(sections).unwrap();
    let prepared = runtime.prepare_hash_edit_sections(resolved).unwrap();
    fs::write(dir.path().join("c.txt"), "race\n").unwrap();

    let error = runtime
        .commit_hash_edit_sections(&prepared, input.len(), &AgentCancellation::default())
        .unwrap_err();
    let partial = error.downcast_ref::<PartialCommitError>().unwrap();
    let metadata = &partial.metadata;
    assert_eq!(
        partial.paths,
        vec![dir.path().join("a.txt").canonicalize().unwrap()]
    );
    assert_eq!(metadata["outcome"], "partial");
    assert_eq!(metadata["error_kind"], "write");
    assert_eq!(metadata["sections"], 2);
    assert_eq!(metadata["committed"], 1);
    assert_eq!(metadata["changed"], 1);
    assert_eq!(metadata["added"], 1);
    assert_eq!(metadata["removed"], 1);
    assert_eq!(metadata["files"][0]["status"], "committed");
    assert_eq!(metadata["files"][1]["status"], "failed");
    assert_eq!(metadata["files"][1]["destination"], "c.txt");
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "ONE\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("b.txt")).unwrap(),
        "two\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("c.txt")).unwrap(),
        "race\n"
    );
}

#[test]
fn hash_edit_partial_cancellation_metadata_preserves_committed_state() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "one\n").unwrap();
    fs::write(dir.path().join("b.txt"), "two\n").unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();
    let tag_a = read_tag(&runtime, "a.txt", "one\n");
    let tag_b = read_tag(&runtime, "b.txt", "two\n");
    let input = format!("[a.txt#{tag_a}]\nSWAP 1.=1:\n+ONE\n[b.txt#{tag_b}]\nSWAP 1.=1:\n+TWO");
    let sections = parse_input(&input, SplitOptions::default()).unwrap();
    let resolved = runtime.resolve_hash_edit_sections(sections).unwrap();
    let prepared = runtime.prepare_hash_edit_sections(resolved).unwrap();
    let results = vec![SectionCommitResult {
        path: "a.txt".to_string(),
        header: "[a.txt#ABCD]".to_string(),
        op: "update".to_string(),
        changed: true,
        touched_paths: vec![PathBuf::from("a.txt")],
    }];
    let cancellation = anyhow::Error::new(crate::cancellation::AgentRunCanceled);

    let partial = commit_error(&prepared, &results, 1, cancellation);

    assert_eq!(partial.metadata["error_kind"], "canceled");
    assert_eq!(partial.metadata["committed"], 1);
    assert_eq!(partial.metadata["changed"], 1);
    assert_eq!(partial.metadata["files"][0]["status"], "committed");
    assert_eq!(partial.metadata["files"][1]["status"], "canceled");
}

#[test]
fn hash_edit_first_pre_mutation_failure_is_not_partial() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "one\n").unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();
    let tag = read_tag(&runtime, "a.txt", "one\n");
    let input = format!("[a.txt#{tag}]\nSWAP 1.=1:\n+ONE\nMV b.txt");
    let sections = parse_input(&input, SplitOptions::default()).unwrap();
    let resolved = runtime.resolve_hash_edit_sections(sections).unwrap();
    let prepared = runtime.prepare_hash_edit_sections(resolved).unwrap();
    fs::write(dir.path().join("b.txt"), "race\n").unwrap();

    let error = runtime
        .commit_hash_edit_sections(&prepared, input.len(), &AgentCancellation::default())
        .unwrap_err();
    let failure = error.downcast_ref::<PartialCommitError>().unwrap();
    assert!(failure.paths.is_empty());

    assert_eq!(failure.metadata["outcome"], "failure");
    assert_eq!(failure.metadata["committed"], 0);
    assert_eq!(failure.metadata["changed"], 0);
    assert_eq!(failure.metadata["files"][0]["added"], 0);
    assert_eq!(failure.metadata["files"][0]["removed"], 0);
    assert_eq!(failure.metadata["files"][0]["status"], "failed");
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "one\n"
    );
}

#[test]
fn hash_edit_first_post_mutation_failure_reports_disk_change() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "one\n").unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();
    let tag = read_tag(&runtime, "a.txt", "one\n");
    let input = format!("[a.txt#{tag}]\nSWAP 1.=1:\n+ONE");
    let sections = parse_input(&input, SplitOptions::default()).unwrap();
    let resolved = runtime.resolve_hash_edit_sections(sections).unwrap();
    let prepared = runtime.prepare_hash_edit_sections(resolved).unwrap();
    let snapshots = Arc::clone(&runtime.hashline_snapshots);
    let _ = std::thread::spawn(move || {
        let _guard = snapshots.lock().unwrap();
        panic!("poison snapshot store");
    })
    .join();

    let error = runtime
        .commit_hash_edit_sections(&prepared, input.len(), &AgentCancellation::default())
        .unwrap_err();
    let partial = error.downcast_ref::<PartialCommitError>().unwrap();
    assert_eq!(
        partial.paths,
        vec![dir.path().join("a.txt").canonicalize().unwrap()]
    );

    assert_eq!(partial.metadata["outcome"], "partial");
    assert_eq!(partial.metadata["committed"], 1);
    assert_eq!(partial.metadata["changed"], 1);
    assert_eq!(
        partial.metadata["files"][0]["status"],
        "committed_with_error"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "ONE\n"
    );
}

#[test]
fn hash_edit_noop_post_write_failure_does_not_claim_content_change() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "same\n").unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();
    let tag = read_tag(&runtime, "a.txt", "same\n");
    let input = format!("[a.txt#{tag}]\nSWAP 1.=1:\n+same");
    let sections = parse_input(&input, SplitOptions::default()).unwrap();
    let resolved = runtime.resolve_hash_edit_sections(sections).unwrap();
    let prepared = runtime.prepare_hash_edit_sections(resolved).unwrap();
    let error = filesystem_mutation_error(
        anyhow::anyhow!("snapshot failure"),
        vec![prepared[0].source.clone()],
        true,
    );

    let partial = commit_error(&prepared, &[], 0, error);

    assert_eq!(partial.metadata["outcome"], "partial");
    assert_eq!(partial.metadata["committed"], 1);
    assert_eq!(partial.metadata["changed"], 0);
    assert_eq!(
        partial.metadata["files"][0]["status"],
        "committed_with_error"
    );
}

#[test]
fn hash_edit_undurable_mutations_keep_paths_and_commit_status() {
    for (operation, target, committed, status) in [
        ("", "a.txt", 1, "committed_but_undurable"),
        (
            "\nMV b.txt",
            "b.txt",
            0,
            "destination_written_source_retained",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), "one\n").unwrap();
        let runtime = ToolRuntime::new(dir.path()).unwrap();
        let tag = read_tag(&runtime, "a.txt", "one\n");
        let input = format!("[a.txt#{tag}]\nSWAP 1.=1:\n+ONE{operation}");
        let sections = parse_input(&input, SplitOptions::default()).unwrap();
        let resolved = runtime.resolve_hash_edit_sections(sections).unwrap();
        let prepared = runtime.prepare_hash_edit_sections(resolved).unwrap();
        let target = dir.path().canonicalize().unwrap().join(target);
        fs::write(&target, "ONE\n").unwrap();
        let error =
            crate::persistence::AtomicWriteCommittedButUndurable::test_error(target.clone());
        let partial = commit_error(&prepared, &[], 0, error);

        assert_eq!(partial.paths, vec![target]);
        assert_eq!(partial.metadata["outcome"], "partial");
        assert_eq!(partial.metadata["error_kind"], "undurable");
        assert_eq!(partial.metadata["committed"], committed);
        assert_eq!(partial.metadata["changed"], 1);
        assert_eq!(partial.metadata["files"][0]["status"], status);
        if !operation.is_empty() {
            assert_eq!(
                fs::read_to_string(dir.path().join("a.txt")).unwrap(),
                "one\n"
            );
        }
    }
}

#[test]
fn hash_edit_zero_write_cancellation_has_typed_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = ToolRuntime::new(dir.path()).unwrap();
    let cancellation = AgentCancellation::new(Arc::new(AtomicBool::new(true)));

    let outcome = runtime.hash_edit_outcome(
        HashEditArgs {
            input: "invalid but canceled first".to_string(),
        },
        &cancellation,
    );
    assert!(outcome.paths.is_empty());
    let result = outcome.result;

    assert!(!result.success);
    assert_eq!(result.metadata["outcome"], "canceled");
    assert_eq!(result.metadata["error_kind"], "canceled");
    assert_eq!(result.metadata["committed"], 0);
    assert_eq!(result.metadata["changed"], 0);
}

#[test]
fn hash_edit_diff_includes_changes_after_line_two_hundred() {
    let before = (1..=250)
        .map(|line| format!("line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let after = before.replace("line 225", "changed 225");
    let mut diff = String::new();

    assert!(!append_diff(
        &mut diff,
        Path::new("a.txt"),
        None,
        &before,
        &after
    ));

    assert!(diff.contains("-line 225"), "{diff}");
    assert!(diff.contains("+changed 225"), "{diff}");
    assert!(!diff.contains("-line 226"), "{diff}");
}

#[test]
fn hash_edit_diff_stops_after_activity_limit_and_formats_insert_range() {
    let mut insertion = String::new();
    assert!(!append_diff(
        &mut insertion,
        Path::new("a.txt"),
        None,
        "one\n",
        "zero\none\n",
    ));
    assert!(insertion.contains("@@ -0,0 +1,1 @@"), "{insertion}");

    let before = "a".repeat(HASH_EDIT_OUTPUT_MAX_BYTES);
    let after = "b".repeat(HASH_EDIT_OUTPUT_MAX_BYTES);
    let mut bounded = String::new();
    assert!(append_diff(
        &mut bounded,
        Path::new("a.txt"),
        None,
        &before,
        &after,
    ));
    assert!(bounded.len() <= HASH_EDIT_OUTPUT_MAX_BYTES * 2 + 256);
}

#[test]
fn hash_edit_output_cap_includes_truncation_marker() {
    let text = "x\n".repeat(2000);
    let bounded = bounded_hash_edit_output(&(text + &"y".repeat(HASH_EDIT_OUTPUT_MAX_BYTES)));
    assert!(bounded.len() > HASH_EDIT_OUTPUT_MAX_BYTES);
    assert!(bounded.contains("[truncated: hash_edit output exceeded"));
}
