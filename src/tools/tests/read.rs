use super::*;

#[test]
fn read_supports_offset_limit_and_rejects_escape() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "one\ntwo\nthree\nfour\n").unwrap();
    let result = runtime.dispatch("read", json!({"paths":["a.txt"],"offset":2,"limit":2}));
    assert!(result.success);
    assert!(result.content.contains("--- FILE: a.txt ---\ntwo\nthree"));
    assert_eq!(result.metadata["truncated"], true);

    let escaped = runtime.dispatch("read", json!({"paths":["../nope"]}));
    assert!(!escaped.success);
}

#[test]
fn read_stops_after_requested_slice_and_marks_unknown_total_lines() {
    let (temp, runtime) = runtime();
    let mut bytes = b"one\ntwo\nthree\n".to_vec();
    bytes.extend_from_slice(&[0xff, b'\n']);
    fs::write(temp.path().join("mixed.txt"), bytes).unwrap();

    let result = runtime.dispatch("read", json!({"path":"mixed.txt","offset":1,"limit":2}));

    assert!(result.success, "{}", result.content);
    assert_eq!(result.content, "one\ntwo");
    assert!(!result.content.contains("three"));
    assert_eq!(result.metadata["truncated"], true);
    assert!(result.metadata["total_lines"].is_null());
}

#[test]
fn read_reports_exact_total_lines_when_slice_reaches_eof() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("short.txt"), "one\ntwo\n").unwrap();

    let result = runtime.dispatch("read", json!({"path":"short.txt","offset":1,"limit":10}));

    assert!(result.success, "{}", result.content);
    assert_eq!(result.metadata["truncated"], false);
    assert_eq!(result.metadata["total_lines"], 2);
}

#[test]
fn read_supports_multiple_paths_in_order_and_shared_range() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "a1\na2\na3\n").unwrap();
    fs::write(temp.path().join("b.txt"), "b1\nb2\nb3\n").unwrap();

    let result = runtime.dispatch(
        "read",
        json!({"paths":["a.txt", "b.txt"], "offset": 2, "limit": 1}),
    );

    assert!(result.success, "{}", result.content);
    assert!(result.content.contains("--- FILE: a.txt ---\na2"));
    assert!(result.content.contains("--- FILE: b.txt ---\nb2"));
    assert!(result.content.find("a.txt").unwrap() < result.content.find("b.txt").unwrap());
    assert_eq!(result.metadata["files"], 2);
    assert_eq!(result.metadata["succeeded"], 2);
    assert_eq!(result.metadata["failed"], 0);
    assert_eq!(result.metadata["offset"], 2);
    assert_eq!(result.metadata["limit"], 1);
}

#[test]
fn read_multi_file_preserves_successes_and_reports_file_errors() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("ok.txt"), "ok").unwrap();

    let result = runtime.dispatch("read", json!({"paths":["ok.txt", "missing.txt"]}));

    assert!(!result.success);
    assert!(result.content.contains("--- FILE: ok.txt ---\nok"));
    assert!(result.content.contains("--- FILE: missing.txt ---\nERROR:"));
    assert_eq!(result.metadata["succeeded"], 1);
    assert_eq!(result.metadata["failed"], 1);
}

#[test]
fn read_multi_file_uses_existing_absolute_path_policy_per_file() {
    let (temp, _runtime) = runtime();
    let outside = TempDir::new().unwrap();
    let outside_file = outside.path().join("outside.txt");
    fs::write(&outside_file, "outside").unwrap();

    let restricted = ToolRuntime::new_with_settings(
        temp.path(),
        ToolSettings {
            read: ReadToolSettings {
                absolute_paths: false,
            },
            ..ToolSettings::default()
        },
    )
    .unwrap();
    let result = restricted.dispatch("read", json!({"paths":[outside_file]}));

    assert!(!result.success);
    assert!(result.content.contains("ERROR:"), "{}", result.content);
    assert!(result.content.contains("escapes cwd"), "{}", result.content);
}

#[test]
fn read_multi_file_reports_oversized_file_without_hiding_other_files() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("ok.txt"), "ok").unwrap();
    fs::write(
        temp.path().join("big.txt"),
        vec![b'a'; FILE_READ_MAX_BYTES as usize + 1],
    )
    .unwrap();

    let result = runtime.dispatch("read", json!({"paths":["ok.txt", "big.txt"]}));

    assert!(!result.success);
    assert!(result.content.contains("--- FILE: ok.txt ---\nok"));
    assert!(result.content.contains("--- FILE: big.txt ---\nERROR:"));
    assert!(result.content.contains("read limit"));
}

#[test]
fn read_multi_file_aggregate_output_includes_headers_in_byte_cap() {
    let (temp, runtime) = runtime();
    fs::write(
        temp.path().join("big.txt"),
        "x".repeat(FILE_READ_MAX_BYTES as usize),
    )
    .unwrap();
    fs::write(temp.path().join("small.txt"), "small").unwrap();

    let result = runtime.dispatch("read", json!({"paths":["big.txt", "small.txt"]}));

    assert!(!result.success);
    assert!(result.content.len() <= FILE_READ_MAX_BYTES as usize);
    assert!(result.content.contains("aggregate read output limit"));
    assert_eq!(result.metadata["aggregate_truncated"], true);
}

#[test]
fn read_allows_absolute_paths_by_default_and_can_disable_them() {
    let (temp, runtime) = runtime();
    let outside = TempDir::new().unwrap();
    let outside_file = outside.path().join("outside.txt");
    fs::write(&outside_file, "outside").unwrap();

    let allowed = runtime.dispatch("read", json!({"paths": [outside_file]}));
    assert!(allowed.success, "{}", allowed.content);
    assert!(allowed.content.contains("--- FILE:"));
    assert!(allowed.content.contains("outside"));

    let restricted = ToolRuntime::new_with_settings(
        temp.path(),
        ToolSettings {
            read: ReadToolSettings {
                absolute_paths: false,
            },
            ..ToolSettings::default()
        },
    )
    .unwrap();
    let blocked = restricted.dispatch(
        "read",
        json!({"paths": [outside.path().join("outside.txt")]}),
    );
    assert!(!blocked.success);
    assert!(
        blocked.content.contains("escapes cwd"),
        "{}",
        blocked.content
    );
}

#[test]
fn read_rejects_or_truncates_oversized_files() {
    let (temp, runtime) = runtime();
    fs::write(
        temp.path().join("big.txt"),
        vec![b'a'; FILE_READ_MAX_BYTES as usize + 1],
    )
    .unwrap();
    let result = runtime.dispatch("read", json!({"path":"big.txt"}));
    assert!(!result.success);
    assert!(result.content.contains("read limit"), "{}", result.content);

    fs::write(temp.path().join("lines.txt"), "a\nb\nc\n").unwrap();
    let limited = runtime.dispatch(
        "read",
        json!({"path":"lines.txt", "limit": FILE_READ_MAX_LINES + 1}),
    );
    assert!(!limited.success);
    assert!(
        limited.content.contains("limit must be at most"),
        "{}",
        limited.content
    );
}
