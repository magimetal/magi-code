use super::*;

#[cfg(unix)]
#[test]
fn ffgrep_rg_with_fake_binary_reports_cleanup_warning_as_failure() {
    let (temp, runtime) = runtime();
    let fake = temp.path().join("fake-rg");
    fs::write(
        &fake,
        "#!/bin/sh\ntrap '' PIPE\ni=0\nwhile [ $i -lt 20000 ]; do\n  printf 'file:%s:match\\n' \"$i\" || true\n  i=$((i + 1))\ndone\nsleep 3\n",
    )
    .unwrap();
    make_executable(&fake);
    let start = Instant::now();
    let result = runtime
        .ffgrep_rg_with_bin(
            "match",
            temp.path(),
            Some(5),
            None,
            &fake,
            &AgentCancellation::default(),
        )
        .unwrap()
        .unwrap();
    assert!(start.elapsed() < Duration::from_secs(1));
    assert!(!result.success, "{}", result.content);
    assert_eq!(result.content.lines().count(), 5);
    assert_eq!(result.metadata["matches_returned"], 5);
    assert_eq!(result.metadata["truncated"], true);
    assert_eq!(result.metadata["timed_out"], false);
    assert!(
        result.metadata["cleanup_warning"]
            .as_str()
            .is_some_and(|warning| warning.contains("cleanup")),
        "{}",
        result.metadata["cleanup_warning"]
    );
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
fn ffgrep_finds_matching_lines() {
    let (temp, runtime) = runtime();
    fs::write(temp.path().join("a.txt"), "alpha\nbeta\n").unwrap();
    let result = runtime.dispatch("ffgrep", json!({"pattern":"beta","path":".","limit":10}));
    assert!(result.success, "{}", result.content);
    assert!(result.content.contains("beta"));
}

#[test]
fn ffgrep_fff_adapter_repeat_calls_are_deterministic() {
    let (temp, runtime) = runtime();
    seed_ffgrep_fff_fixture(&temp);

    let deterministic_metadata_keys = [
        "engine",
        "matches_returned",
        "total_matches_seen",
        "truncated",
        "timed_out",
        "index_ready",
        "files_searched",
        "total_files",
        "filtered_file_count",
        "files_with_matches",
        "regex_fallback_error_present",
        "next_file_offset_nonzero",
    ];

    for (case_name, pattern, mode, path, limit, context) in [
        (
            "regex_context_zero",
            "fn sentinel_[a-z]+",
            fff::FffContentSearchMode::Regex,
            "src",
            10,
            0,
        ),
        (
            "regex_context_two",
            "fn sentinel_[a-z]+",
            fff::FffContentSearchMode::Regex,
            "src",
            10,
            2,
        ),
        (
            "plain_context_zero",
            "needle_plain",
            fff::FffContentSearchMode::PlainText,
            "src",
            10,
            0,
        ),
        (
            "plain_context_two",
            "needle_plain",
            fff::FffContentSearchMode::PlainText,
            "src",
            10,
            2,
        ),
        (
            "plain_context_limit_three",
            "needle_plain",
            fff::FffContentSearchMode::PlainText,
            "src",
            3,
            2,
        ),
        (
            "plain_context_limit_one",
            "needle_plain",
            fff::FffContentSearchMode::PlainText,
            "src",
            1,
            2,
        ),
        (
            "scoped_nested_path",
            "needle_plain",
            fff::FffContentSearchMode::PlainText,
            "src/nested",
            10,
            0,
        ),
    ] {
        let first = runtime
            .ffgrep_fff_adapter(ffgrep_fff_args(pattern, path, limit, context), mode)
            .unwrap();
        assert!(first.success, "{case_name}: {}", first.content);
        assert_eq!(first.metadata["engine"], "fff", "{case_name}");
        assert_eq!(
            first.content.lines().count(),
            first.metadata["matches_returned"].as_u64().unwrap() as usize,
            "{case_name}"
        );
        assert!(
            first.content.lines().count() <= limit,
            "{case_name}: adapter exceeded hard visible limit: {}",
            first.content
        );
        assert!(
            !first
                .content
                .contains(temp.path().to_string_lossy().as_ref()),
            "{case_name}: adapter leaked temp root: {}",
            first.content
        );
        for key in deterministic_metadata_keys {
            assert!(
                !first.metadata[key].is_null(),
                "{case_name}: missing deterministic metadata key {key}"
            );
        }

        for repeat in 1..=4 {
            let next = runtime
                .ffgrep_fff_adapter(ffgrep_fff_args(pattern, path, limit, context), mode)
                .unwrap();
            assert_eq!(
                next.success, first.success,
                "{case_name}: success changed on repeat {repeat}"
            );
            assert_eq!(
                next.content, first.content,
                "{case_name}: content changed on repeat {repeat}"
            );
            for key in deterministic_metadata_keys {
                assert_eq!(
                    next.metadata[key], first.metadata[key],
                    "{case_name}: metadata key {key} changed on repeat {repeat}"
                );
            }
        }
    }
}

#[test]
fn ffgrep_fff_regex_plain_limit_and_scoped_adapter_contract() {
    let (temp, runtime) = runtime();
    seed_ffgrep_fff_fixture(&temp);
    #[cfg(unix)]
    seed_unreadable_ffgrep_fff_file(&temp);

    let regex = runtime
        .ffgrep_fff_adapter(
            ffgrep_fff_args("fn sentinel_[a-z]+", "src", 10, 0),
            fff::FffContentSearchMode::Regex,
        )
        .unwrap();
    assert!(regex.success, "{}", regex.content);
    assert_eq!(regex.metadata["engine"], "fff");
    assert!(regex.content.contains("src/a.rs:7:fn sentinel_alpha() {}"));
    assert!(
        regex
            .content
            .contains("src/nested/b.rs:3:fn sentinel_beta() {}")
    );
    assert!(
        !regex
            .content
            .contains(temp.path().to_string_lossy().as_ref())
    );
    assert!(!regex.content.contains("outside"));

    let plain = runtime
        .ffgrep_fff_adapter(
            ffgrep_fff_args("needle_plain", "src", 10, 2),
            fff::FffContentSearchMode::PlainText,
        )
        .unwrap();
    assert!(plain.success, "{}", plain.content);
    assert!(plain.content.contains("src/a.rs:1:intro"));
    assert!(plain.content.contains("src/a.rs:5:after plain two"));
    assert!(plain.content.contains("src/nested/b.rs:1:nested start"));
    assert!(!plain.content.contains("hidden_binary"));
    assert!(!plain.content.contains("hidden_unreadable"));
    assert!(
        !plain
            .content
            .contains(temp.path().to_string_lossy().as_ref())
    );

    let limited = runtime
        .ffgrep_fff_adapter(
            ffgrep_fff_args("needle_plain", "src", 1, 2),
            fff::FffContentSearchMode::PlainText,
        )
        .unwrap();
    assert_eq!(limited.content.lines().count(), 1, "{}", limited.content);
    assert_eq!(limited.metadata["matches_returned"], 1);
    assert_eq!(limited.metadata["truncated"], true);

    let limited_context = runtime
        .ffgrep_fff_adapter(
            ffgrep_fff_args("needle_plain", "src", 3, 2),
            fff::FffContentSearchMode::PlainText,
        )
        .unwrap();
    assert_eq!(limited_context.content.lines().count(), 3);
    assert_eq!(
        limited_context.content.lines().collect::<Vec<_>>(),
        vec![
            "src/a.rs:1:intro",
            "src/a.rs:2:before plain",
            "src/a.rs:3:needle_plain alpha"
        ]
    );
    assert_eq!(limited_context.metadata["truncated"], true);

    let overlap = runtime
        .ffgrep_fff_adapter(
            ffgrep_fff_args("needle_overlap", "src", 10, 2),
            fff::FffContentSearchMode::PlainText,
        )
        .unwrap();
    assert_eq!(
        overlap.content.lines().collect::<Vec<_>>(),
        vec![
            "src/overlap.txt:1:overlap before",
            "src/overlap.txt:2:needle_overlap one",
            "src/overlap.txt:3:overlap middle",
            "src/overlap.txt:4:needle_overlap two",
            "src/overlap.txt:5:overlap after"
        ]
    );

    let outside = TempDir::new().unwrap();
    fs::write(outside.path().join("outside.rs"), "needle_plain outside\n").unwrap();
    let outside_error = runtime
        .ffgrep_fff_adapter(
            ffgrep_fff_args(
                "needle_plain",
                outside.path().join("outside.rs").to_str().unwrap(),
                10,
                0,
            ),
            fff::FffContentSearchMode::PlainText,
        )
        .unwrap_err()
        .to_string();
    assert!(outside_error.contains("under cwd"), "{outside_error}");
}

#[test]
fn ffgrep_fff_regex_mode_invalid_regex_fails_instead_of_fallback() {
    let (temp, runtime) = runtime();
    seed_ffgrep_fff_fixture(&temp);

    let error = runtime
        .ffgrep_fff_adapter(
            ffgrep_fff_args("[", "src", 10, 0),
            fff::FffContentSearchMode::Regex,
        )
        .unwrap_err()
        .to_string();

    assert!(error.contains("regex fallback"), "{error}");
}

#[test]
fn ffgrep_fff_default_dispatch_falls_back_to_rg_on_invalid_regex() {
    if !rg_available() {
        eprintln!("skipping ffgrep_fff invalid-regex fallback proof: rg unavailable");
        return;
    }
    let (temp, runtime) = runtime();
    seed_ffgrep_fff_fixture(&temp);

    let result = runtime.dispatch(
        "ffgrep",
        json!({"pattern": "[", "path": "src", "limit": 10}),
    );

    assert!(!result.success);
    assert_eq!(result.metadata["engine"], "rg");
    assert_eq!(result.metadata["exit_code"], 2);
}

#[test]
fn ffgrep_fff_contract_with_direct_rg_documents_accepted_divergence() {
    if !rg_available() {
        eprintln!("skipping ffgrep_fff contract divergence check: rg unavailable");
        return;
    }
    let (temp, runtime) = runtime();
    seed_ffgrep_fff_fixture(&temp);

    for (pattern, mode, context, limit, accepted_divergence) in [
        (
            "fn sentinel_[a-z]+",
            fff::FffContentSearchMode::Regex,
            0,
            10,
            FfgrepFffAcceptedDivergence::Order,
        ),
        (
            "fn sentinel_[a-z]+",
            fff::FffContentSearchMode::Regex,
            2,
            10,
            FfgrepFffAcceptedDivergence::Order,
        ),
        (
            "needle_plain",
            fff::FffContentSearchMode::PlainText,
            0,
            10,
            FfgrepFffAcceptedDivergence::Order,
        ),
        (
            "needle_plain",
            fff::FffContentSearchMode::PlainText,
            2,
            10,
            FfgrepFffAcceptedDivergence::Order,
        ),
        (
            "needle_plain",
            fff::FffContentSearchMode::PlainText,
            2,
            3,
            FfgrepFffAcceptedDivergence::ContextLimitSelection,
        ),
        (
            "needle_plain",
            fff::FffContentSearchMode::PlainText,
            2,
            1,
            FfgrepFffAcceptedDivergence::ContextLimitSelection,
        ),
        (
            "needle_overlap",
            fff::FffContentSearchMode::PlainText,
            2,
            10,
            FfgrepFffAcceptedDivergence::None,
        ),
    ] {
        let current = runtime
            .ffgrep_rg(
                pattern,
                &temp.path().join("src"),
                Some(limit),
                Some(context),
                &AgentCancellation::default(),
            )
            .unwrap()
            .expect("direct rg should spawn");
        let adapter = runtime
            .ffgrep_fff_adapter(ffgrep_fff_args(pattern, "src", limit, context), mode)
            .unwrap();
        assert_eq!(current.metadata["engine"], "rg");
        assert_eq!(adapter.metadata["engine"], "fff");
        assert!(
            current.success || !current.content.is_empty(),
            "current rg failed without comparable output: {:?}",
            current.metadata
        );
        assert!(adapter.success, "{}", adapter.content);
        assert!(current.content.lines().count() <= limit);
        assert!(adapter.content.lines().count() <= limit);
        assert!(
            !adapter
                .content
                .contains(temp.path().to_string_lossy().as_ref())
        );

        let current_lines = normalize_ffgrep_fixture_output(&current.content, &temp);
        let adapter_lines = normalize_ffgrep_fixture_output(&adapter.content, &temp);
        assert_ffgrep_fixture_contract_or_accepted_divergence(
            &adapter_lines,
            &current_lines,
            pattern,
            context,
            limit,
            accepted_divergence,
        );
    }
}

#[test]
fn ffgrep_fff_adapter_scoped_path_filter_uses_scoped_index_before_broad_root() {
    let (temp, runtime) = runtime();
    fs::create_dir_all(temp.path().join("aaa_scoped/deep")).unwrap();
    fs::write(
        temp.path().join("aaa_scoped/deep/target.txt"),
        "scope_stress_token common\n",
    )
    .unwrap();
    fs::create_dir_all(temp.path().join("zzz_broad")).unwrap();
    for index in 0..1100 {
        fs::write(
            temp.path().join(format!("zzz_broad/broad_{index:04}.txt")),
            "scope_stress_token common\n",
        )
        .unwrap();
    }

    let result = runtime
        .ffgrep_fff_adapter(
            ffgrep_fff_args("scope_stress_token", "aaa_scoped", 2, 0),
            fff::FffContentSearchMode::PlainText,
        )
        .unwrap();

    assert!(result.success, "{}", result.content);
    assert_eq!(result.metadata["engine"], "fff");
    assert_eq!(
        result.content.lines().collect::<Vec<_>>(),
        vec!["aaa_scoped/deep/target.txt:1:scope_stress_token common"]
    );
    assert_eq!(result.metadata["matches_returned"], 1);
    assert!(
        result.metadata["total_matches_seen"].as_u64().unwrap() <= 2,
        "adapter scoped index must not scan broad root matches: {:?}",
        result.metadata
    );
    assert_eq!(result.metadata["next_file_offset_nonzero"], false);
    assert!(!result.content.contains("zzz_broad"));
    assert!(
        !result
            .content
            .contains(temp.path().to_string_lossy().as_ref())
    );
}

#[test]
fn ffgrep_fff_default_dispatch_uses_fff_backend() {
    let (temp, runtime) = runtime();
    seed_ffgrep_fff_fixture(&temp);

    let result = runtime.dispatch(
        "ffgrep",
        json!({"pattern": "needle_plain", "path": "src", "limit": 3}),
    );

    assert!(result.success, "{}", result.content);
    assert_eq!(result.metadata["engine"], "fff");
    assert!(result.content.lines().count() <= 3);
    assert!(result.content.lines().count() > 0);
    assert!(
        !result
            .content
            .contains(temp.path().to_string_lossy().as_ref())
    );
}

#[test]
fn ffgrep_fff_output_respects_byte_cap_for_huge_lines() {
    let (temp, runtime) = runtime();
    fs::create_dir_all(temp.path().join("src")).unwrap();
    let huge_line = format!("needle_cap {}", "x".repeat(512));
    for index in 0..1000 {
        fs::write(
            temp.path().join(format!("src/huge_{index:03}.txt")),
            format!("{huge_line}\n"),
        )
        .unwrap();
    }

    let result = runtime
        .ffgrep_fff_adapter(
            ffgrep_fff_args("needle_cap", "src", 1000, 0),
            fff::FffContentSearchMode::PlainText,
        )
        .unwrap();

    assert!(result.success, "{}", result.content);
    assert_eq!(result.metadata["engine"], "fff");
    assert!(
        result.content.len() <= FFGREP_OUTPUT_MAX_BYTES,
        "content bytes {} exceeded cap {}",
        result.content.len(),
        FFGREP_OUTPUT_MAX_BYTES
    );
    assert_eq!(result.metadata["truncated"], true);
    assert_eq!(result.metadata["output_byte_truncated"], true);
    assert_eq!(
        result.metadata["output_byte_limit"],
        FFGREP_OUTPUT_MAX_BYTES
    );
    assert_eq!(result.metadata["output_bytes"], result.content.len());
    assert!(result.content.lines().count() <= 1000);
    assert!(
        !result
            .content
            .contains(temp.path().to_string_lossy().as_ref())
    );
}

#[test]
#[ignore = "diagnostic-only ffgrep adapter benchmark; run explicitly with --ignored --nocapture"]
fn ffgrep_fff_adapter_benchmark() {
    if !rg_available() {
        eprintln!("skipping ffgrep_fff_adapter_benchmark: rg unavailable");
        return;
    }

    let synthetic = TempDir::new().unwrap();
    let (root, external_root) = std::env::var("FFF_FFGREP_ADAPTER_BENCH_ROOT")
        .ok()
        .map(|root| {
            PathBuf::from(root)
                .canonicalize()
                .map(|root| (root, true))
                .expect("canonical FFF_FFGREP_ADAPTER_BENCH_ROOT")
        })
        .unwrap_or_else(|| {
            seed_ffgrep_fff_fixture(&synthetic);
            (
                synthetic
                    .path()
                    .canonicalize()
                    .unwrap_or_else(|_| synthetic.path().to_path_buf()),
                false,
            )
        });
    let runtime = ToolRuntime::new(&root).expect("ffgrep adapter benchmark runtime");
    let absolute_root = root.to_string_lossy().replace('\\', "/");
    let root_label = root
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(if external_root { "target" } else { "synthetic" })
        .to_string();
    let root_hash = hash_ffgrep_fff_adapter_bench_value(&absolute_root);
    let repetitions = ffgrep_fff_adapter_bench_repetitions();
    let cases = ffgrep_fff_adapter_bench_cases(&root, external_root);
    assert!(
        !cases.is_empty(),
        "ffgrep fff adapter benchmark has no existing paths to run"
    );

    let mut scenario_count = 0usize;
    let mut adapter_wins = 0usize;
    let mut paired_ratios = Vec::new();

    for case in cases {
        let current_pattern = if case.mode_label == "plain" {
            regex::escape(&case.pattern)
        } else {
            case.pattern.clone()
        };

        let _current_warmup = run_ffgrep_fff_adapter_bench_observation(
            &runtime,
            FfgrepFffAdapterBenchEngine::DirectRg,
            &current_pattern,
            &case.path,
            case.limit,
            case.context,
            1,
            &absolute_root,
        );
        let _adapter_warmup = run_ffgrep_fff_adapter_bench_observation(
            &runtime,
            FfgrepFffAdapterBenchEngine::FffAdapter(case.adapter_mode),
            &case.pattern,
            &case.path,
            case.limit,
            case.context,
            1,
            &absolute_root,
        );

        let (current, adapter) = if scenario_count.is_multiple_of(2) {
            let current = run_ffgrep_fff_adapter_bench_observation(
                &runtime,
                FfgrepFffAdapterBenchEngine::DirectRg,
                &current_pattern,
                &case.path,
                case.limit,
                case.context,
                repetitions,
                &absolute_root,
            );
            let adapter = run_ffgrep_fff_adapter_bench_observation(
                &runtime,
                FfgrepFffAdapterBenchEngine::FffAdapter(case.adapter_mode),
                &case.pattern,
                &case.path,
                case.limit,
                case.context,
                repetitions,
                &absolute_root,
            );
            (current, adapter)
        } else {
            let adapter = run_ffgrep_fff_adapter_bench_observation(
                &runtime,
                FfgrepFffAdapterBenchEngine::FffAdapter(case.adapter_mode),
                &case.pattern,
                &case.path,
                case.limit,
                case.context,
                repetitions,
                &absolute_root,
            );
            let current = run_ffgrep_fff_adapter_bench_observation(
                &runtime,
                FfgrepFffAdapterBenchEngine::DirectRg,
                &current_pattern,
                &case.path,
                case.limit,
                case.context,
                repetitions,
                &absolute_root,
            );
            (current, adapter)
        };

        assert_eq!(
            current.engine_metadata, "rg",
            "benchmark direct rg baseline must report rg engine"
        );
        let current_value = ffgrep_fff_adapter_benchmark_line(
            &case.scenario,
            &root_label,
            &root_hash,
            &case.pattern_label,
            &case.pattern,
            &case.path,
            case.mode_label,
            "direct_rg_baseline",
            case.limit,
            case.context,
            &current,
        );
        print_ffgrep_fff_adapter_benchmark_line(current_value, &absolute_root);

        assert_eq!(adapter.engine_metadata, "fff");
        let adapter_value = ffgrep_fff_adapter_benchmark_line(
            &case.scenario,
            &root_label,
            &root_hash,
            &case.pattern_label,
            &case.pattern,
            &case.path,
            case.mode_label,
            "fff_adapter",
            case.limit,
            case.context,
            &adapter,
        );
        print_ffgrep_fff_adapter_benchmark_line(adapter_value, &absolute_root);

        let current_p95 = ffgrep_fff_adapter_bench_p95(&current.elapsed);
        let adapter_p95 = ffgrep_fff_adapter_bench_p95(&adapter.elapsed);
        if adapter_p95 < current_p95 {
            adapter_wins += 1;
        }
        if adapter_p95 > 0.0 {
            paired_ratios.push(current_p95 / adapter_p95);
        }
        scenario_count += 1;
    }

    paired_ratios.sort_by(f64::total_cmp);
    let median_speedup = paired_ratios
        .get(paired_ratios.len().saturating_sub(1) / 2)
        .copied()
        .map(round_ffgrep_fff_adapter_bench_millis);
    let summary = json!({
        "schema": 1,
        "scenario": "summary",
        "root_label": root_label,
        "root_hash": root_hash,
        "iterations": repetitions,
        "excluded_warmup_iterations": 1,
        "balanced_engine_order": true,
        "plain_patterns_escaped_for_current_rg": true,
        "scenario_pairs": scenario_count,
        "adapter_p95_wins": adapter_wins,
        "paired_p95_speedup_median": median_speedup,
        "production_default_changed": true,
        "gate": {
            "benchmark_output_safe": true,
            "direct_rg_baseline": true,
            "production_default_fff": true
        }
    });
    print_ffgrep_fff_adapter_benchmark_line(summary, &absolute_root);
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
    assert_eq!(result.metadata["engine"], "fff");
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
