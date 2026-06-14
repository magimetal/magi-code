use super::*;

#[cfg(unix)]
#[test]
fn ffgrep_rg_with_fake_binary_reports_cleanup_warning_as_failure() {
    let success = super::grep::ffgrep_rg_success(
        false,
        false,
        false,
        Some("process cleanup incomplete: process group still present after cleanup grace period"),
        false,
        None,
        true,
    );

    assert!(!success, "cleanup warning must make rg result fail");
}

#[cfg(unix)]
#[test]
fn ffgrep_rg_with_fake_binary_times_out() {
    let (temp, runtime) = runtime();
    let fake = temp.path().join("fake-rg-sleep");
    fs::write(&fake, "#!/bin/sh\necho file:1:match\nsleep 10\n").unwrap();
    make_executable(&fake);
    let result = runtime
        .ffgrep_rg_with_bin(
            "match",
            temp.path(),
            Some(10),
            None,
            &fake,
            &AgentCancellation::default(),
        )
        .unwrap()
        .unwrap();
    assert!(!result.success);
    assert_eq!(result.metadata["timed_out"], true);
    assert!(result.content.lines().count() <= 10);
}

#[test]
fn ffgrep_fallback_preserves_context_output() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "one\nmatch\nthree\n").unwrap();
    let result = runtime
        .ffgrep_fallback("match", temp.path(), 10, 1, &AgentCancellation::default())
        .unwrap();
    assert!(result.content.contains("a.txt:1:one"));
    assert!(result.content.contains("a.txt:2:match"));
    assert!(result.content.contains("a.txt:3:three"));
}

#[test]
fn ffgrep_fallback_caps_single_line_before_allocating_full_line() {
    let (temp, runtime) = runtime();
    fs::write(
        temp.path().join("huge-line.txt"),
        format!("{}match\n", "x".repeat(128 * 1024)),
    )
    .unwrap();

    let result = runtime
        .ffgrep_fallback_with_limits(
            "match",
            &temp.path().join("huge-line.txt"),
            100,
            0,
            FfgrepFallbackLimits {
                max_elapsed: Duration::from_secs(5),
                max_files: 100,
                max_bytes: 1024 * 1024,
                max_line_bytes: 64,
            },
            &AgentCancellation::default(),
        )
        .unwrap();

    assert!(result.content.is_empty(), "{}", result.content);
    assert_eq!(result.metadata["truncated"], true);
    assert_eq!(result.metadata["limit_reason"], "line_bytes");
    assert!(result.metadata["bytes_scanned"].as_u64().unwrap() <= 8192);
}

#[test]
fn ffgrep_fallback_stops_at_limit_without_scanning_all_matches() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), b"match\nmatch\n\0later match\n").unwrap();
    let result = runtime
        .ffgrep_fallback("match", temp.path(), 2, 0, &AgentCancellation::default())
        .unwrap();
    assert_eq!(result.content.lines().count(), 2);
    assert_eq!(result.metadata["engine"], "rust");
    assert_eq!(result.metadata["matches_returned"], 2);
    assert_eq!(result.metadata["truncated"], true);
    assert_eq!(result.metadata["timed_out"], false);
    assert_eq!(result.metadata["limit_reason"], "matches");
    assert!(result.metadata["files_scanned"].as_u64().unwrap() >= 1);
    assert!(result.metadata["bytes_scanned"].as_u64().unwrap() > 0);
    assert!(result.content.contains("a.txt:1:match"));
    assert!(result.content.contains("a.txt:2:match"));
}

#[test]
fn ffgrep_fallback_reports_file_byte_and_elapsed_bounds() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "match a\n").unwrap();
    fs::write(temp.path().join("b.txt"), "match b\n").unwrap();

    let file_bound = runtime
        .ffgrep_fallback_with_limits(
            "match",
            temp.path(),
            100,
            0,
            FfgrepFallbackLimits {
                max_elapsed: Duration::from_secs(5),
                max_files: 1,
                max_bytes: 1024,
                max_line_bytes: 1024,
            },
            &AgentCancellation::default(),
        )
        .unwrap();
    assert_eq!(file_bound.metadata["truncated"], true);
    assert_eq!(file_bound.metadata["timed_out"], false);
    assert_eq!(file_bound.metadata["files_scanned"], 1);
    assert_eq!(file_bound.metadata["limit_reason"], "files");

    let byte_bound = runtime
        .ffgrep_fallback_with_limits(
            "match",
            temp.path(),
            100,
            0,
            FfgrepFallbackLimits {
                max_elapsed: Duration::from_secs(5),
                max_files: 100,
                max_bytes: 1,
                max_line_bytes: 1024,
            },
            &AgentCancellation::default(),
        )
        .unwrap();
    assert_eq!(byte_bound.metadata["truncated"], true);
    assert_eq!(byte_bound.metadata["limit_reason"], "bytes");
    assert!(byte_bound.metadata["bytes_scanned"].as_u64().unwrap() > 1);

    let elapsed_bound = runtime
        .ffgrep_fallback_with_limits(
            "match",
            temp.path(),
            100,
            0,
            FfgrepFallbackLimits {
                max_elapsed: Duration::ZERO,
                max_files: 100,
                max_bytes: 1024,
                max_line_bytes: 1024,
            },
            &AgentCancellation::default(),
        )
        .unwrap();
    assert!(!elapsed_bound.success);
    assert_eq!(elapsed_bound.metadata["truncated"], true);
    assert_eq!(elapsed_bound.metadata["timed_out"], true);
    assert_eq!(elapsed_bound.metadata["limit_reason"], "elapsed");

    fs::write(
        temp.path().join("long.txt"),
        format!("{} match\n", "x".repeat(128)),
    )
    .unwrap();
    let line_bound = runtime
        .ffgrep_fallback_with_limits(
            "match",
            &temp.path().join("long.txt"),
            100,
            0,
            FfgrepFallbackLimits {
                max_elapsed: Duration::from_secs(5),
                max_files: 100,
                max_bytes: 1024,
                max_line_bytes: 16,
            },
            &AgentCancellation::default(),
        )
        .unwrap();
    assert_eq!(line_bound.metadata["truncated"], true);
    assert_eq!(line_bound.metadata["limit_reason"], "line_bytes");
}

#[test]
fn ffgrep_fallback_skips_binary_and_unreadable_files() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("bin.dat"), b"early match\n\0hidden").unwrap();
    fs::write(temp.path().join("a.txt"), "visible match\n").unwrap();
    let result = runtime
        .ffgrep_fallback("match", temp.path(), 10, 0, &AgentCancellation::default())
        .unwrap();
    assert!(result.content.contains("visible match"));
    assert!(!result.content.contains("early match"));
    assert!(!result.content.contains("hidden"));
}

#[test]
fn ffgrep_finds_matching_lines_without_legacy_search() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "alpha\nbeta\n").unwrap();
    let result = runtime.dispatch("ffgrep", json!({"pattern":"beta","path":".","limit":10}));
    assert!(result.success, "{}", result.content);
    assert!(result.content.contains("beta"));
    assert!(matches!(
        result.metadata["engine"].as_str(),
        Some("rg" | "rust")
    ));
}

#[test]
fn fffind_rejects_empty_query_and_invalid_limit() {
    let (_temp, runtime) = runtime();
    for args in [
        json!({"query":""}),
        json!({"query":"   "}),
        json!({"query":"lib", "limit":0}),
        json!({"query":"lib", "limit":crate::tools::args::FFFIND_MAX_LIMIT + 1}),
        json!({"query":"lib", "unknown":true}),
    ] {
        let result = runtime.dispatch("fffind", args);
        assert!(
            !result.success,
            "accepted invalid fffind args: {}",
            result.content
        );
    }
}

#[test]
fn fffind_returns_fuzzy_relative_file_paths() {
    let (temp, runtime) = runtime();
    fs::create_dir_all(temp.path().join("src")).unwrap();
    fs::create_dir_all(temp.path().join("docs")).unwrap();
    fs::write(temp.path().join("src/lib.rs"), "").unwrap();
    fs::write(temp.path().join("docs/readme.md"), "").unwrap();

    let result = runtime.dispatch("fffind", json!({"query":"lib", "limit":10}));

    assert!(result.success, "{}", result.content);
    assert!(
        result.content.lines().any(|line| line == "src/lib.rs"),
        "{}",
        result.content
    );
    assert!(
        !result
            .content
            .contains(temp.path().to_string_lossy().as_ref())
    );
    assert_eq!(result.metadata["engine"], "rust");
    assert_eq!(
        result.metadata["matches_returned"].as_u64().unwrap() as usize,
        result.content.lines().count()
    );
}

#[test]
fn fffind_directory_kind_returns_directory_paths_with_slash() {
    let (temp, runtime) = runtime();
    fs::create_dir_all(temp.path().join("src/components")).unwrap();
    fs::write(temp.path().join("src/components/button.rs"), "").unwrap();

    let result = runtime.dispatch(
        "fffind",
        json!({"query":"components", "kind":"directories", "limit":10}),
    );

    assert!(result.success, "{}", result.content);
    assert!(
        result.content.lines().any(|line| line == "src/components/"),
        "{}",
        result.content
    );
}

#[test]
fn fffind_mixed_kind_returns_files_and_directories() {
    let (temp, runtime) = runtime();
    fs::create_dir_all(temp.path().join("src/widget")).unwrap();
    fs::write(temp.path().join("src/widget.rs"), "").unwrap();
    fs::write(temp.path().join("src/widget/mod.rs"), "").unwrap();

    let result = runtime.dispatch(
        "fffind",
        json!({"query":"widget", "kind":"mixed", "limit":20}),
    );

    assert!(result.success, "{}", result.content);
    assert!(
        result.content.lines().any(|line| line == "src/widget.rs"),
        "{}",
        result.content
    );
    assert!(
        result.content.lines().any(|line| line == "src/widget/"),
        "{}",
        result.content
    );
}

#[test]
fn fffind_path_filter_scopes_results_to_directory() {
    let (temp, runtime) = runtime();
    fs::create_dir_all(temp.path().join("src")).unwrap();
    fs::create_dir_all(temp.path().join("docs")).unwrap();
    fs::write(temp.path().join("src/main.rs"), "").unwrap();
    fs::write(temp.path().join("docs/main.md"), "").unwrap();

    let result = runtime.dispatch("fffind", json!({"query":"main", "path":"src", "limit":20}));

    assert!(result.success, "{}", result.content);
    assert!(
        result.content.lines().any(|line| line == "src/main.rs"),
        "{}",
        result.content
    );
    assert!(
        !result.content.contains("docs/main.md"),
        "{}",
        result.content
    );
}

#[test]
fn fffind_path_filter_searches_filtered_universe_before_limit() {
    let (temp, runtime) = runtime();
    fs::create_dir_all(temp.path().join("scoped/deep/nested")).unwrap();
    for index in 0..25 {
        fs::write(temp.path().join(format!("needle_{index:02}.rs")), "").unwrap();
    }
    fs::write(temp.path().join("scoped/deep/nested/needle_target.rs"), "").unwrap();

    let result = runtime.dispatch(
        "fffind",
        json!({"query":"needle", "path":"scoped", "limit":1}),
    );

    assert!(result.success, "{}", result.content);
    assert_eq!(
        result.content.lines().collect::<Vec<_>>(),
        vec!["scoped/deep/nested/needle_target.rs"]
    );
    assert_eq!(result.metadata["matches_returned"], 1);
    assert_eq!(result.metadata["total_matched"], 1);
    assert_eq!(result.metadata["truncated"], false);
}

#[test]
fn fffind_path_filter_offset_pages_filtered_results() {
    let (temp, runtime) = runtime();
    fs::create_dir_all(temp.path().join("scoped")).unwrap();
    for index in 0..25 {
        fs::write(temp.path().join(format!("needle_{index:02}.rs")), "").unwrap();
    }
    for name in ["alpha", "beta", "gamma"] {
        fs::write(temp.path().join(format!("scoped/needle-{name}.rs")), "").unwrap();
    }

    let first_page = runtime.dispatch(
        "fffind",
        json!({"query":"needle", "path":"scoped", "limit":3}),
    );
    assert!(first_page.success, "{}", first_page.content);
    let first_page_paths = first_page.content.lines().collect::<Vec<_>>();
    assert_eq!(first_page_paths.len(), 3, "{}", first_page.content);
    assert_eq!(first_page.metadata["total_matched"], 3);

    let offset_page = runtime.dispatch(
        "fffind",
        json!({"query":"needle", "path":"scoped", "limit":1, "offset":1}),
    );

    assert!(offset_page.success, "{}", offset_page.content);
    assert_eq!(
        offset_page.content.lines().collect::<Vec<_>>(),
        vec![first_page_paths[1]]
    );
    assert_eq!(offset_page.metadata["matches_returned"], 1);
    assert_eq!(offset_page.metadata["total_matched"], 3);
    assert_eq!(offset_page.metadata["truncated"], true);
}

#[test]
fn fffind_rejects_file_path_and_outside_absolute_path_when_disabled() {
    let (temp, _runtime) = runtime();
    fs::write(temp.path().join("file.txt"), "").unwrap();
    let outside = TempDir::new().unwrap();
    fs::write(outside.path().join("outside.txt"), "").unwrap();
    let restricted = ToolRuntime::new_with_settings(
        temp.path(),
        ToolSettings {
            fffind: FffindToolSettings {
                absolute_paths: false,
            },
            ..ToolSettings::default()
        },
    )
    .unwrap();

    let file_result = restricted.dispatch("fffind", json!({"query":"file", "path":"file.txt"}));
    assert!(!file_result.success);
    assert!(
        file_result
            .content
            .contains("fffind path must be a directory")
    );

    let outside_result =
        restricted.dispatch("fffind", json!({"query":"outside", "path": outside.path()}));
    assert!(!outside_result.success);
    assert!(
        outside_result.content.contains("escapes cwd"),
        "{}",
        outside_result.content
    );
}
