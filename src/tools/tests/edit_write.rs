use super::*;

#[test]
fn edit_args_allow_multiple_matches_defaults_false_and_accepts_explicit_values() {
    let omitted: EditArgs = serde_json::from_value(json!({
        "path": "a.txt",
        "edits": [{"oldText": "old", "newText": "new"}]
    }))
    .unwrap();
    assert!(!omitted.allow_multiple_matches);

    let explicit_false: EditArgs = serde_json::from_value(json!({
        "path": "a.txt",
        "allow_multiple_matches": false,
        "edits": [{"oldText": "old", "newText": "new"}]
    }))
    .unwrap();
    assert!(!explicit_false.allow_multiple_matches);

    let explicit_true: EditArgs = serde_json::from_value(json!({
        "path": "a.txt",
        "allow_multiple_matches": true,
        "edits": [{"oldText": "old", "newText": "new"}]
    }))
    .unwrap();
    assert!(explicit_true.allow_multiple_matches);
}

#[test]
fn edit_diff_single_success_is_display_only_and_serialization_skips_it() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "one\ntwo\nthree\n").unwrap();

    let result = runtime.dispatch(
        "edit",
        json!({"path":"a.txt","edits":[{"oldText":"two","newText":"TWO"}]}),
    );

    assert!(result.success, "{}", result.content);
    assert_eq!(
        fs::read_to_string(temp.path().join("a.txt")).unwrap(),
        "one\nTWO\nthree\n"
    );
    let diff = result.display.edit_diff.as_ref().expect("edit diff");
    assert!(diff.contains("diff --git a/"), "{diff}");
    assert!(diff.contains("--- a/"), "{diff}");
    assert!(diff.contains("+++ b/"), "{diff}");
    assert!(diff.contains("@@ -1,3 +1,3 @@"), "{diff}");
    assert!(diff.contains("-two"), "{diff}");
    assert!(diff.contains("+TWO"), "{diff}");
    let serialized = serde_json::to_string(&result).unwrap();
    assert!(!serialized.contains("edit_diff"), "{serialized}");
    assert!(!serialized.contains("TWO"), "{serialized}");
}

#[test]
fn edit_diff_multiple_edits_merges_nearby_and_splits_unrelated_hunks() {
    let (temp, runtime) = runtime();
    let content = (1..=15)
        .map(|index| format!("line{index}"))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(temp.path().join("a.txt"), content).unwrap();

    let result = runtime.dispatch(
        "edit",
        json!({"path":"a.txt","edits":[
            {"oldText":"line2","newText":"LINE2"},
            {"oldText":"line4","newText":"LINE4"},
            {"oldText":"line12","newText":"LINE12"}
        ]}),
    );

    assert!(result.success, "{}", result.content);
    let diff = result.display.edit_diff.as_ref().expect("edit diff");
    assert!(
        diff.find("-line2").unwrap() < diff.find("-line4").unwrap(),
        "{diff}"
    );
    assert!(
        diff.find("-line4").unwrap() < diff.find("-line12").unwrap(),
        "{diff}"
    );
    assert_eq!(diff.matches("@@ ").count(), 2, "{diff}");
    assert!(diff.contains("-line2"), "{diff}");
    assert!(diff.contains("+LINE2"), "{diff}");
    assert!(diff.contains("-line12"), "{diff}");
    assert!(diff.contains("+LINE12"), "{diff}");
    assert!(
        !diff.contains(" line8\n line9\n line10\n line11"),
        "unrelated middle context leaked: {diff}"
    );
}

#[test]
fn edit_diff_same_line_multiple_edits_coalesces_changed_region_without_panic() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "alpha beta gamma\n").unwrap();

    let result = runtime.dispatch(
        "edit",
        json!({"path":"a.txt","edits":[
            {"oldText":"alpha","newText":"ALPHA"},
            {"oldText":"gamma","newText":"GAMMA"}
        ]}),
    );

    assert!(result.success, "{}", result.content);
    assert_eq!(
        fs::read_to_string(temp.path().join("a.txt")).unwrap(),
        "ALPHA beta GAMMA\n"
    );
    let diff = result.display.edit_diff.as_ref().expect("edit diff");
    assert!(diff.contains("-alpha beta gamma"), "{diff}");
    assert!(diff.contains("+ALPHA beta GAMMA"), "{diff}");
    assert_eq!(diff.matches("@@ ").count(), 1, "{diff}");
}

#[test]
fn edit_diff_prefix_deletion_at_file_start_shows_modified_line() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "prefix body\nnext\n").unwrap();

    let result = runtime.dispatch(
        "edit",
        json!({"path":"a.txt","edits":[{"oldText":"prefix ","newText":""}]}),
    );

    assert!(result.success, "{}", result.content);
    assert_eq!(
        fs::read_to_string(temp.path().join("a.txt")).unwrap(),
        "body\nnext\n"
    );
    let diff = result.display.edit_diff.as_ref().expect("edit diff");
    assert!(diff.contains("-prefix body"), "{diff}");
    assert!(diff.contains("+body"), "{diff}");
}

#[test]
fn edit_diff_prefix_deletion_at_later_line_start_shows_modified_line() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "before\nprefix body\nafter\n").unwrap();

    let result = runtime.dispatch(
        "edit",
        json!({"path":"a.txt","edits":[{"oldText":"prefix ","newText":""}]}),
    );

    assert!(result.success, "{}", result.content);
    assert_eq!(
        fs::read_to_string(temp.path().join("a.txt")).unwrap(),
        "before\nbody\nafter\n"
    );
    let diff = result.display.edit_diff.as_ref().expect("edit diff");
    assert!(diff.contains("-prefix body"), "{diff}");
    assert!(diff.contains("+body"), "{diff}");
}

#[test]
fn edit_diff_whole_line_deletion_remains_deletion_only() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "before\nremove me\nafter\n").unwrap();

    let result = runtime.dispatch(
        "edit",
        json!({"path":"a.txt","edits":[{"oldText":"remove me\n","newText":""}]}),
    );

    assert!(result.success, "{}", result.content);
    assert_eq!(
        fs::read_to_string(temp.path().join("a.txt")).unwrap(),
        "before\nafter\n"
    );
    let diff = result.display.edit_diff.as_ref().expect("edit diff");
    assert!(diff.contains("-remove me"), "{diff}");
    assert!(!diff.contains("+after"), "{diff}");
}

#[test]
fn failed_edit_has_no_display_diff() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "alpha beta").unwrap();

    let result = runtime.dispatch(
        "edit",
        json!({"path":"a.txt","edits":[{"oldText":"missing","newText":"gamma"}]}),
    );

    assert!(!result.success);
    assert!(result.display.edit_diff.is_none());
    let serialized = serde_json::to_string(&result).unwrap();
    assert!(!serialized.contains("gamma"), "{serialized}");
}

#[test]
fn edit_reports_all_missing_edits_in_batch() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "hello world").unwrap();

    let result = runtime.dispatch(
        "edit",
        json!({
            "path": "a.txt",
            "edits": [
                {"oldText": "hello", "newText": "hi"},
                {"oldText": "missing1", "newText": "x"},
                {"oldText": "missing2", "newText": "y"}
            ]
        }),
    );

    assert!(!result.success);
    assert!(
        result.content.contains("2 edit(s) old_text not found"),
        "{}",
        result.content
    );
    assert!(result.content.contains("edit 1"), "{}", result.content);
    assert!(result.content.contains("edit 2"), "{}", result.content);
    assert!(result.content.contains("missing1"), "{}", result.content);
    assert!(result.content.contains("missing2"), "{}", result.content);
    assert_eq!(
        fs::read_to_string(temp.path().join("a.txt")).unwrap(),
        "hello world"
    );
}

#[test]
fn write_creates_parents_and_edit_replaces_unique_text() {
    let (temp, runtime) = runtime();
    let written = runtime.dispatch(
        "write",
        json!({"path":"dir/file.txt","content":"alpha beta"}),
    );
    assert!(written.success, "{}", written.content);
    assert_eq!(
        fs::read_to_string(temp.path().join("dir/file.txt")).unwrap(),
        "alpha beta"
    );

    let nested = runtime.dispatch(
        "write",
        json!({"path":"new/nested/file.txt","content":"allowed"}),
    );
    assert!(nested.success, "{}", nested.content);
    assert_eq!(
        fs::read_to_string(temp.path().join("new/nested/file.txt")).unwrap(),
        "allowed"
    );

    let edited = runtime.dispatch(
        "edit",
        json!({"path":"dir/file.txt","edits":[{"oldText":"beta","newText":"gamma"}]}),
    );
    assert!(edited.success, "{}", edited.content);
    assert_eq!(
        fs::read_to_string(temp.path().join("dir/file.txt")).unwrap(),
        "alpha gamma"
    );
}

#[cfg(unix)]
#[test]
fn write_rejects_final_symlink_and_symlink_parent_escape() {
    use std::os::unix::fs::symlink;

    let (temp, runtime) = runtime();
    let outside = TempDir::new().unwrap();
    fs::write(outside.path().join("target.txt"), "outside").unwrap();
    fs::write(temp.path().join("inside.txt"), "inside").unwrap();
    symlink(
        temp.path().join("inside.txt"),
        temp.path().join("inside-link.txt"),
    )
    .unwrap();
    symlink(
        outside.path().join("target.txt"),
        temp.path().join("link.txt"),
    )
    .unwrap();

    let inside_final_symlink = runtime.dispatch(
        "write",
        json!({"path":"inside-link.txt","content":"changed"}),
    );
    assert!(!inside_final_symlink.success);
    assert_eq!(
        fs::read_to_string(temp.path().join("inside.txt")).unwrap(),
        "inside"
    );

    let final_symlink = runtime.dispatch("write", json!({"path":"link.txt","content":"escaped"}));
    assert!(!final_symlink.success);
    assert_eq!(
        fs::read_to_string(outside.path().join("target.txt")).unwrap(),
        "outside"
    );

    symlink(outside.path(), temp.path().join("outside-dir")).unwrap();
    let parent_symlink = runtime.dispatch(
        "write",
        json!({"path":"outside-dir/new.txt","content":"escaped"}),
    );
    assert!(!parent_symlink.success);
    assert!(!outside.path().join("new.txt").exists());
}

#[cfg(unix)]
#[test]
fn edit_rejects_final_symlink() {
    use std::os::unix::fs::symlink;

    let (temp, runtime) = runtime();
    fs::write(temp.path().join("target.txt"), "alpha beta").unwrap();
    symlink(temp.path().join("target.txt"), temp.path().join("link.txt")).unwrap();

    let result = runtime.dispatch(
        "edit",
        json!({"path":"link.txt","edits":[{"oldText":"beta","newText":"gamma"}]}),
    );

    assert!(!result.success);
    assert!(result.content.contains("symlink"), "{}", result.content);
    assert_eq!(
        fs::read_to_string(temp.path().join("target.txt")).unwrap(),
        "alpha beta"
    );
}

#[test]
fn write_revalidates_created_parent_inside_cwd() {
    let (temp, runtime) = runtime();
    let result = runtime.dispatch(
        "write",
        json!({"path":"new/nested/file.txt","content":"allowed"}),
    );

    assert!(result.success, "{}", result.content);
    assert_eq!(
        fs::canonicalize(temp.path().join("new/nested")).unwrap(),
        temp.path().join("new/nested").canonicalize().unwrap()
    );
    assert_eq!(
        fs::read_to_string(temp.path().join("new/nested/file.txt")).unwrap(),
        "allowed"
    );
}

#[test]
fn write_and_edit_preserve_normal_files() {
    let (temp, runtime) = runtime();
    let write = runtime.dispatch("write", json!({"path":"normal.txt","content":"alpha beta"}));
    assert!(write.success, "{}", write.content);
    let edit = runtime.dispatch(
        "edit",
        json!({"path":"normal.txt","edits":[{"oldText":"beta","newText":"gamma"}]}),
    );
    assert!(edit.success, "{}", edit.content);
    assert_eq!(
        fs::read_to_string(temp.path().join("normal.txt")).unwrap(),
        "alpha gamma"
    );
}

#[test]
fn non_existing_write_paths_share_normalized_mutation_lock() {
    let (temp, runtime) = runtime();
    fs::create_dir(temp.path().join("dir")).unwrap();
    let direct = runtime.resolve_for_write("same.txt").unwrap();
    let equivalent = runtime.resolve_for_write("dir/../same.txt").unwrap();
    assert_eq!(direct, equivalent);
    assert!(Arc::ptr_eq(
        &runtime.file_lock(&direct).unwrap(),
        &runtime.file_lock(&equivalent).unwrap()
    ));
}

#[test]
fn mutation_lock_poisoning_returns_tool_errors() {
    let (temp, runtime) = runtime();
    let registry = Arc::clone(&runtime.mutation_locks);
    let _ = std::thread::spawn(move || {
        let _guard = registry.lock().unwrap();
        panic!("poison mutation lock registry");
    })
    .join();

    let registry_error = runtime.dispatch("write", json!({"path":"a.txt","content":"x"}));
    assert!(!registry_error.success);
    assert!(
        registry_error
            .content
            .contains("mutation lock registry mutex poisoned"),
        "{}",
        registry_error.content
    );

    let file_runtime = ToolRuntime::new(temp.path()).unwrap();
    let target = file_runtime.resolve_for_write("b.txt").unwrap();
    let lock = file_runtime.file_lock(&target).unwrap();
    let poisoned = Arc::clone(&lock);
    let _ = std::thread::spawn(move || {
        let _guard = poisoned.lock().unwrap();
        panic!("poison file mutation lock");
    })
    .join();

    let file_error = file_runtime.dispatch("write", json!({"path":"b.txt","content":"x"}));
    assert!(!file_error.success);
    assert!(
        file_error.content.contains("file mutation lock poisoned"),
        "{}",
        file_error.content
    );
}

#[test]
fn edit_rejects_ambiguous_missing_and_overlap() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "abc abc xyz").unwrap();
    let ambiguous = runtime.dispatch(
        "edit",
        json!({"path":"a.txt","edits":[{"oldText":"abc","newText":"x"}]}),
    );
    assert!(!ambiguous.success);
    assert!(
        ambiguous.content.contains("ambiguous (2 matches)"),
        "{}",
        ambiguous.content
    );
    assert_eq!(
        fs::read_to_string(temp.path().join("a.txt")).unwrap(),
        "abc abc xyz"
    );

    let missing = runtime.dispatch(
        "edit",
        json!({"path":"a.txt","edits":[{"oldText":"missing","newText":"x"}]}),
    );
    assert!(!missing.success);
    assert!(missing.content.contains("old_text not found"));
    assert_eq!(
        fs::read_to_string(temp.path().join("a.txt")).unwrap(),
        "abc abc xyz"
    );

    fs::write(temp.path().join("a.txt"), "abcdef").unwrap();
    let overlap = runtime.dispatch("edit", json!({"path":"a.txt","edits":[{"oldText":"abc","newText":"x"},{"oldText":"bcd","newText":"y"}]}));
    assert!(!overlap.success);
    assert!(overlap.content.contains("overlap"));
    assert_eq!(
        fs::read_to_string(temp.path().join("a.txt")).unwrap(),
        "abcdef"
    );
}

#[test]
fn edit_explicit_false_keeps_ambiguous_failure() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "same same").unwrap();

    let result = runtime.dispatch(
        "edit",
        json!({"path":"a.txt","allow_multiple_matches":false,"edits":[{"oldText":"same","newText":"other"}]}),
    );

    assert!(!result.success);
    assert!(
        result.content.contains("ambiguous (2 matches)"),
        "{}",
        result.content
    );
    assert_eq!(
        fs::read_to_string(temp.path().join("a.txt")).unwrap(),
        "same same"
    );
}

#[test]
fn edit_allow_multiple_matches_replaces_all_occurrences() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "red blue red blue red").unwrap();

    let result = runtime.dispatch(
        "edit",
        json!({"path":"a.txt","allow_multiple_matches":true,"edits":[{"oldText":"red","newText":"green"}]}),
    );

    assert!(result.success, "{}", result.content);
    assert_eq!(
        fs::read_to_string(temp.path().join("a.txt")).unwrap(),
        "green blue green blue green"
    );
    assert!(
        result
            .content
            .contains("applied 3 replacements across 1 edit"),
        "{}",
        result.content
    );
    assert_eq!(result.metadata["edits"], 1);
    assert_eq!(result.metadata["replacements"], 3);
    let diff = result.display.edit_diff.as_ref().expect("edit diff");
    assert!(diff.contains("-red blue red blue red"), "{diff}");
    assert!(diff.contains("+green blue green blue green"), "{diff}");
}

#[test]
fn edit_allow_multiple_matches_rejects_overlaps_before_write() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "aaaa").unwrap();

    let result = runtime.dispatch(
        "edit",
        json!({"path":"a.txt","allow_multiple_matches":true,"edits":[
            {"oldText":"aa","newText":"bb"},
            {"oldText":"aaa","newText":"ccc"}
        ]}),
    );

    assert!(!result.success);
    assert!(result.content.contains("overlap"), "{}", result.content);
    assert_eq!(
        fs::read_to_string(temp.path().join("a.txt")).unwrap(),
        "aaaa"
    );
}

#[test]
fn edit_single_match_works_with_allow_multiple_matches_true() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "alpha beta").unwrap();

    let result = runtime.dispatch(
        "edit",
        json!({"path":"a.txt","allow_multiple_matches":true,"edits":[{"oldText":"beta","newText":"gamma"}]}),
    );

    assert!(result.success, "{}", result.content);
    assert_eq!(
        fs::read_to_string(temp.path().join("a.txt")).unwrap(),
        "alpha gamma"
    );
    assert_eq!(result.content, "applied 1 edits");
    assert_eq!(result.metadata["edits"], 1);
    assert_eq!(result.metadata["replacements"], 1);
}

#[test]
fn write_and_edit_enforce_content_and_edit_count_bounds() {
    let (temp, runtime) = runtime();
    let too_large_write = runtime.dispatch(
        "write",
        json!({"path":"too-large.txt", "content":"x".repeat(FILE_WRITE_MAX_BYTES + 1)}),
    );
    assert!(!too_large_write.success);
    assert!(
        too_large_write.content.contains("write content"),
        "{}",
        too_large_write.content
    );

    fs::write(temp.path().join("a.txt"), "alpha beta").unwrap();
    let too_many_edits = (0..=FILE_EDIT_MAX_COUNT)
        .map(|index| json!({"oldText": format!("missing-{index}"), "newText":"x"}))
        .collect::<Vec<_>>();
    let edit_count = runtime.dispatch("edit", json!({"path":"a.txt", "edits": too_many_edits}));
    assert!(!edit_count.success);
    assert!(
        edit_count.content.contains("edit count"),
        "{}",
        edit_count.content
    );

    let oversized_text = runtime.dispatch(
        "edit",
        json!({"path":"a.txt", "edits":[{"oldText":"alpha", "newText":"x".repeat(FILE_EDIT_TEXT_MAX_BYTES + 1)}]}),
    );
    assert!(!oversized_text.success);
    assert!(
        oversized_text.content.contains("new_text"),
        "{}",
        oversized_text.content
    );
}

#[test]
fn cloned_runtimes_serialize_mutations_to_same_path() {
    let (temp, runtime) = runtime();
    let left = runtime.clone();
    let right = runtime.clone();
    let a = std::thread::spawn(move || {
        left.dispatch("write", json!({"path":"same.txt","content":"a"}))
    });
    let b = std::thread::spawn(move || {
        right.dispatch("write", json!({"path":"same.txt","content":"b"}))
    });
    assert!(a.join().unwrap().success);
    assert!(b.join().unwrap().success);
    let final_text = fs::read_to_string(temp.path().join("same.txt")).unwrap();
    assert!(final_text == "a" || final_text == "b");
}
