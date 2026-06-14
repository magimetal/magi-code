use super::*;
use crate::{
    agent::cancellation::AgentCancellation,
    subagents::DEFAULT_SUBAGENT_MAX_DEPTH,
    tools::args::{
        BASH_STDERR_MAX_BYTES, BASH_STDOUT_MAX_BYTES, EditArgs, FFGREP_OUTPUT_MAX_BYTES,
        FILE_EDIT_MAX_COUNT, FILE_EDIT_TEXT_MAX_BYTES, FILE_READ_MAX_BYTES, FILE_READ_MAX_FILES,
        FILE_READ_MAX_LINES, FILE_WRITE_MAX_BYTES, FfgrepArgs, FfgrepFallbackLimits, WebSearchArgs,
    },
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions).unwrap();
}

fn runtime() -> (TempDir, ToolRuntime) {
    let temp = TempDir::new().unwrap();
    let runtime = ToolRuntime::new(temp.path()).unwrap();
    (temp, runtime)
}

fn seed_ffgrep_fff_fixture(temp: &TempDir) {
    fs::create_dir_all(temp.path().join("src")).unwrap();
    fs::write(
        temp.path().join("src/a.rs"),
        "intro\nbefore plain\nneedle_plain alpha\nafter plain one\nafter plain two\ngap\nfn sentinel_alpha() {}\nregex after one\nregex after two\n",
    )
    .unwrap();
    fs::create_dir_all(temp.path().join("src/nested")).unwrap();
    fs::write(
        temp.path().join("src/nested/b.rs"),
        "nested start\nneedle_plain beta\nfn sentinel_beta() {}\n",
    )
    .unwrap();
    fs::write(
        temp.path().join("src/overlap.txt"),
        "overlap before\nneedle_overlap one\noverlap middle\nneedle_overlap two\noverlap after\n",
    )
    .unwrap();
    fs::write(
        temp.path().join("src/binary.png"),
        b"needle_plain hidden_binary\0\n",
    )
    .unwrap();
    fs::write(temp.path().join("outside.rs"), "needle_plain outside\n").unwrap();
}

#[cfg(unix)]
fn seed_unreadable_ffgrep_fff_file(temp: &TempDir) {
    use std::os::unix::fs::PermissionsExt;

    let unreadable = temp.path().join("src/unreadable.txt");
    fs::write(&unreadable, "needle_plain hidden_unreadable\n").unwrap();
    let mut permissions = fs::metadata(&unreadable).unwrap().permissions();
    permissions.set_mode(0o000);
    fs::set_permissions(&unreadable, permissions).unwrap();
}

fn rg_available() -> bool {
    Command::new("rg")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

fn ffgrep_fff_args(pattern: &str, path: &str, limit: usize, context: usize) -> FfgrepArgs {
    FfgrepArgs {
        pattern: pattern.to_string(),
        path: Some(path.to_string()),
        limit: Some(limit),
        context: Some(context),
    }
}

fn normalize_ffgrep_fixture_output(content: &str, temp: &TempDir) -> Vec<String> {
    let mut roots = [
        temp.path().to_path_buf(),
        temp.path()
            .canonicalize()
            .unwrap_or_else(|_| temp.path().to_path_buf()),
    ]
    .into_iter()
    .map(|path| path.to_string_lossy().replace('\\', "/"))
    .collect::<Vec<_>>();
    roots.sort_by_key(|root| std::cmp::Reverse(root.len()));
    roots.dedup();
    content
        .lines()
        .filter(|line| *line != "--")
        .map(|line| {
            let mut line = line.replace('\\', "/");
            for root in &roots {
                line = line.replace(&format!("{root}/"), "");
            }
            if let Some((path, rest)) = line.split_once('-')
                && let Some((line_no, text)) = rest.split_once('-')
                && line_no.parse::<u64>().is_ok()
            {
                return format!("{path}:{line_no}:{text}");
            }
            line
        })
        .collect::<Vec<_>>()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FfgrepFffAcceptedDivergence {
    None,
    Order,
    ContextLimitSelection,
}

fn assert_ffgrep_fixture_contract_or_accepted_divergence(
    adapter_lines: &[String],
    current_lines: &[String],
    pattern: &str,
    context: usize,
    limit: usize,
    accepted_divergence: FfgrepFffAcceptedDivergence,
) {
    let mut adapter_sorted = adapter_lines.to_vec();
    adapter_sorted.sort();
    let mut current_sorted = current_lines.to_vec();
    current_sorted.sort();

    match accepted_divergence {
        FfgrepFffAcceptedDivergence::None => {
            assert_eq!(
                adapter_lines, current_lines,
                "unexpected ffgrep_fff divergence for pattern={pattern} context={context} limit={limit}"
            );
        }
        FfgrepFffAcceptedDivergence::Order => {
            assert_eq!(
                adapter_sorted, current_sorted,
                "accepted order divergence must preserve semantic lines for pattern={pattern} context={context} limit={limit}"
            );
            if adapter_lines != current_lines {
                eprintln!(
                    "accepted contract divergence: ffgrep_fff output order differs from rg for pattern={pattern} context={context} limit={limit}; semantic lines match unordered; production ffgrep is now FFF-backed with rg/Rust fallback"
                );
            }
        }
        FfgrepFffAcceptedDivergence::ContextLimitSelection => {
            assert!(
                adapter_lines.len() <= limit,
                "adapter exceeded accepted hard visible limit for pattern={pattern} context={context} limit={limit}: {adapter_lines:?}"
            );
            assert!(
                current_lines.len() <= limit,
                "direct rg baseline exceeded hard visible limit for pattern={pattern} context={context} limit={limit}: {current_lines:?}"
            );
            assert!(
                context > 0,
                "context-limit divergence only expected for context-expanded output"
            );
            if adapter_sorted != current_sorted {
                eprintln!(
                    "accepted contract divergence: ffgrep_fff context-limit selection differs from rg for pattern={pattern} context={context} limit={limit}; both outputs preserve hard visible limit; production ffgrep is now FFF-backed with rg/Rust fallback; adapter={adapter_lines:?} current={current_lines:?}"
                );
            } else if adapter_lines != current_lines {
                eprintln!(
                    "accepted contract divergence: ffgrep_fff output order differs from rg for pattern={pattern} context={context} limit={limit}; semantic lines match unordered; production ffgrep is now FFF-backed with rg/Rust fallback"
                );
            }
        }
    }
}

const FFGREP_FFF_ADAPTER_BENCH_PREFIX: &str = "ffgrep_fff_adapter_benchmark ";
const FFGREP_FFF_ADAPTER_BENCH_DEFAULT_REPETITIONS: usize = 10;

#[derive(Debug, Clone, Copy)]
enum FfgrepFffAdapterBenchEngine {
    DirectRg,
    FffAdapter(fff::FffContentSearchMode),
}

#[derive(Debug)]
struct FfgrepFffAdapterBenchObservation {
    elapsed: Vec<Duration>,
    successes: u64,
    failures: u64,
    engine_metadata: String,
    matches_returned: u64,
    content_lines: u64,
    output_bytes: u64,
    truncated: bool,
    timed_out: bool,
    exit_code: Option<i64>,
    index_ready: Option<bool>,
    files_searched: Option<u64>,
    total_files: Option<u64>,
    filtered_file_count: Option<u64>,
    files_with_matches: Option<u64>,
    regex_fallback_error_present: Option<bool>,
    next_file_offset_nonzero: Option<bool>,
}

#[derive(Debug, Clone)]
struct FfgrepFffAdapterBenchCase {
    scenario: String,
    pattern_label: String,
    pattern: String,
    mode_label: &'static str,
    adapter_mode: fff::FffContentSearchMode,
    path: String,
    limit: usize,
    context: usize,
}

fn ffgrep_fff_adapter_bench_env_list(name: &str) -> Option<Vec<String>> {
    std::env::var(name).ok().map(|value| {
        value
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>()
    })
}

fn ffgrep_fff_adapter_bench_usize_list(name: &str, default: &[usize], min: usize) -> Vec<usize> {
    let mut values = ffgrep_fff_adapter_bench_env_list(name)
        .map(|values| {
            values
                .into_iter()
                .filter_map(|value| value.parse::<usize>().ok())
                .filter(|value| *value >= min)
                .collect::<Vec<_>>()
        })
        .filter(|values| !values.is_empty())
        .unwrap_or_else(|| default.to_vec());
    values.sort_unstable();
    values.dedup();
    values
}

fn sanitize_ffgrep_fff_adapter_bench_path(path: &str) -> anyhow::Result<String> {
    let path = Path::new(path);
    if path.is_absolute() {
        anyhow::bail!("absolute paths are not allowed");
    }
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            std::path::Component::Normal(part) => {
                let part = part
                    .to_str()
                    .ok_or_else(|| anyhow::anyhow!("non-utf8 paths are not allowed"))?;
                parts.push(part.to_string());
            }
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                anyhow::bail!("parent-directory paths are not allowed");
            }
            std::path::Component::RootDir | std::path::Component::Prefix(_) => {
                anyhow::bail!("rooted paths are not allowed");
            }
        }
    }
    if parts.is_empty() {
        anyhow::bail!("empty paths are not allowed");
    }
    Ok(parts.join("/"))
}

fn ffgrep_fff_adapter_bench_paths(root: &Path, defaults: &[&str]) -> Vec<String> {
    ffgrep_fff_adapter_bench_env_list("FFF_FFGREP_ADAPTER_BENCH_PATHS")
        .unwrap_or_else(|| defaults.iter().map(|value| (*value).to_string()).collect())
        .into_iter()
        .enumerate()
        .map(|(index, path)| {
            sanitize_ffgrep_fff_adapter_bench_path(&path).unwrap_or_else(|error| {
                panic!(
                    "invalid FFF_FFGREP_ADAPTER_BENCH_PATHS entry {}: {error}",
                    index + 1
                )
            })
        })
        .filter(|path| {
            let exists = root.join(path).exists();
            if !exists {
                eprintln!(
                    "ffgrep_fff_adapter_benchmark warning=missing_path path={path:?} action=skipped"
                );
            }
            exists
        })
        .collect()
}

fn ffgrep_fff_adapter_bench_patterns(env_name: &str, defaults: &[&str]) -> Vec<(String, String)> {
    ffgrep_fff_adapter_bench_env_list(env_name)
        .unwrap_or_else(|| defaults.iter().map(|value| (*value).to_string()).collect())
        .into_iter()
        .enumerate()
        .map(|(index, pattern)| (format!("pattern_{:02}", index + 1), pattern))
        .collect()
}

fn ffgrep_fff_adapter_bench_cases(
    root: &Path,
    external_root: bool,
) -> Vec<FfgrepFffAdapterBenchCase> {
    let default_paths = &["src"][..];
    let plain_defaults = if external_root {
        &["function", "const ", "class ", "import "][..]
    } else {
        &["needle_plain"][..]
    };
    let regex_defaults = if external_root {
        &[
            "fn [a-zA-Z0-9_]+",
            "function [a-zA-Z0-9_]+",
            "class [A-Za-z0-9_]+",
        ][..]
    } else {
        &["fn sentinel_[a-z]+"]
    };
    let limits = ffgrep_fff_adapter_bench_usize_list(
        "FFF_FFGREP_ADAPTER_BENCH_LIMITS",
        if external_root { &[20] } else { &[1, 10] },
        1,
    );
    let contexts = ffgrep_fff_adapter_bench_usize_list(
        "FFF_FFGREP_ADAPTER_BENCH_CONTEXTS",
        if external_root { &[0] } else { &[0, 2] },
        0,
    );
    let paths = ffgrep_fff_adapter_bench_paths(root, default_paths);
    let mut cases = Vec::new();

    for (mode_label, adapter_mode, patterns) in [
        (
            "plain",
            fff::FffContentSearchMode::PlainText,
            ffgrep_fff_adapter_bench_patterns(
                "FFF_FFGREP_ADAPTER_BENCH_PATTERNS_PLAIN",
                plain_defaults,
            ),
        ),
        (
            "regex",
            fff::FffContentSearchMode::Regex,
            ffgrep_fff_adapter_bench_patterns(
                "FFF_FFGREP_ADAPTER_BENCH_PATTERNS_REGEX",
                regex_defaults,
            ),
        ),
    ] {
        for path in &paths {
            for (pattern_label, pattern) in &patterns {
                for limit in &limits {
                    for context in &contexts {
                        cases.push(FfgrepFffAdapterBenchCase {
                            scenario: format!(
                                "{}_{}_p{}_l{}_c{}",
                                if external_root { "target" } else { "synthetic" },
                                mode_label,
                                pattern_label.trim_start_matches("pattern_"),
                                limit,
                                context
                            ),
                            pattern_label: pattern_label.clone(),
                            pattern: pattern.clone(),
                            mode_label,
                            adapter_mode,
                            path: path.clone(),
                            limit: *limit,
                            context: *context,
                        });
                    }
                }
            }
        }
    }

    cases
}

fn ffgrep_fff_adapter_bench_repetitions() -> usize {
    std::env::var("FFF_FFGREP_ADAPTER_BENCH_REPETITIONS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(FFGREP_FFF_ADAPTER_BENCH_DEFAULT_REPETITIONS)
}

fn ffgrep_fff_adapter_metadata_u64(metadata: &Value, key: &str) -> u64 {
    metadata
        .get(key)
        .and_then(Value::as_u64)
        .unwrap_or_default()
}

fn ffgrep_fff_adapter_metadata_bool(metadata: &Value, key: &str) -> bool {
    metadata.get(key).and_then(Value::as_bool).unwrap_or(false)
}

#[allow(clippy::too_many_arguments)]
fn run_ffgrep_fff_adapter_bench_observation(
    runtime: &ToolRuntime,
    engine: FfgrepFffAdapterBenchEngine,
    pattern: &str,
    path: &str,
    limit: usize,
    context: usize,
    iterations: usize,
    absolute_root: &str,
) -> FfgrepFffAdapterBenchObservation {
    let mut elapsed = Vec::with_capacity(iterations);
    let mut successes = 0;
    let mut failures = 0;
    let mut engine_metadata = String::new();
    let mut matches_returned = 0;
    let mut content_lines = 0;
    let mut output_bytes = 0;
    let mut truncated = false;
    let mut timed_out = false;
    let mut exit_code = None;
    let mut index_ready = None;
    let mut files_searched = None;
    let mut total_files = None;
    let mut filtered_file_count = None;
    let mut files_with_matches = None;
    let mut regex_fallback_error_present = None;
    let mut next_file_offset_nonzero = None;

    for _ in 0..iterations {
        let started = Instant::now();
        let result = match engine {
            FfgrepFffAdapterBenchEngine::DirectRg => runtime
                .ffgrep_rg(
                    pattern,
                    &runtime.cwd_canonical.join(path),
                    Some(limit),
                    Some(context),
                    &AgentCancellation::default(),
                )
                .expect("ffgrep fff adapter benchmark direct rg dispatch")
                .expect("ffgrep fff adapter benchmark rg should spawn"),
            FfgrepFffAdapterBenchEngine::FffAdapter(mode) => runtime
                .ffgrep_fff_adapter(ffgrep_fff_args(pattern, path, limit, context), mode)
                .expect("ffgrep fff adapter benchmark dispatch"),
        };
        elapsed.push(started.elapsed());

        if matches!(engine, FfgrepFffAdapterBenchEngine::FffAdapter(_)) {
            assert!(
                !result.content.contains(absolute_root),
                "fff adapter benchmark observed absolute root in adapter content"
            );
        }
        let current_lines = result.content.lines().count() as u64;
        assert!(
            current_lines <= limit as u64,
            "ffgrep adapter benchmark visible limit exceeded"
        );
        assert_eq!(
            result.metadata["matches_returned"]
                .as_u64()
                .unwrap_or_default(),
            current_lines,
            "ffgrep adapter benchmark matches_returned/content line mismatch"
        );

        if result.success {
            successes += 1;
        } else {
            failures += 1;
        }
        engine_metadata = result
            .metadata
            .get("engine")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        matches_returned = ffgrep_fff_adapter_metadata_u64(&result.metadata, "matches_returned");
        content_lines = current_lines;
        output_bytes = result.content.len() as u64;
        truncated |= ffgrep_fff_adapter_metadata_bool(&result.metadata, "truncated");
        timed_out |= ffgrep_fff_adapter_metadata_bool(&result.metadata, "timed_out");
        exit_code = result.metadata.get("exit_code").and_then(Value::as_i64);
        index_ready = result.metadata.get("index_ready").and_then(Value::as_bool);
        files_searched = result
            .metadata
            .get("files_searched")
            .and_then(Value::as_u64);
        total_files = result.metadata.get("total_files").and_then(Value::as_u64);
        filtered_file_count = result
            .metadata
            .get("filtered_file_count")
            .and_then(Value::as_u64);
        files_with_matches = result
            .metadata
            .get("files_with_matches")
            .and_then(Value::as_u64);
        regex_fallback_error_present = result
            .metadata
            .get("regex_fallback_error_present")
            .and_then(Value::as_bool);
        next_file_offset_nonzero = result
            .metadata
            .get("next_file_offset_nonzero")
            .and_then(Value::as_bool);
    }

    FfgrepFffAdapterBenchObservation {
        elapsed,
        successes,
        failures,
        engine_metadata,
        matches_returned,
        content_lines,
        output_bytes,
        truncated,
        timed_out,
        exit_code,
        index_ready,
        files_searched,
        total_files,
        filtered_file_count,
        files_with_matches,
        regex_fallback_error_present,
        next_file_offset_nonzero,
    }
}

fn ffgrep_fff_adapter_bench_duration_stats(durations: &[Duration]) -> Value {
    let mut millis = durations
        .iter()
        .map(|duration| duration.as_secs_f64() * 1000.0)
        .collect::<Vec<_>>();
    millis.sort_by(f64::total_cmp);
    json!({
        "min": round_ffgrep_fff_adapter_bench_millis(millis.first().copied().unwrap_or_default()),
        "p50": round_ffgrep_fff_adapter_bench_millis(ffgrep_fff_adapter_bench_percentile(&millis, 0.50)),
        "p95": round_ffgrep_fff_adapter_bench_millis(ffgrep_fff_adapter_bench_percentile(&millis, 0.95)),
        "max": round_ffgrep_fff_adapter_bench_millis(millis.last().copied().unwrap_or_default()),
    })
}

fn ffgrep_fff_adapter_bench_percentile(sorted: &[f64], percentile: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (percentile * sorted.len() as f64).ceil() as usize;
    sorted[rank.saturating_sub(1).min(sorted.len() - 1)]
}

fn ffgrep_fff_adapter_bench_p95(durations: &[Duration]) -> f64 {
    let mut millis = durations
        .iter()
        .map(|duration| duration.as_secs_f64() * 1000.0)
        .collect::<Vec<_>>();
    millis.sort_by(f64::total_cmp);
    ffgrep_fff_adapter_bench_percentile(&millis, 0.95)
}

fn round_ffgrep_fff_adapter_bench_millis(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn hash_ffgrep_fff_adapter_bench_value(value: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    format!("{:x}", hasher.finalize())[..16].to_string()
}

#[allow(clippy::too_many_arguments)]
fn ffgrep_fff_adapter_benchmark_line(
    scenario: &str,
    root_label: &str,
    root_hash: &str,
    pattern_label: &str,
    pattern: &str,
    path_label: &str,
    mode: &str,
    engine: &str,
    limit: usize,
    context: usize,
    observation: &FfgrepFffAdapterBenchObservation,
) -> Value {
    json!({
        "schema": 1,
        "scenario": scenario,
        "root_label": root_label,
        "root_hash": root_hash,
        "pattern_label": pattern_label,
        "pattern_hash": hash_ffgrep_fff_adapter_bench_value(pattern),
        "path_label": path_label,
        "mode": mode,
        "engine": engine,
        "engine_metadata": observation.engine_metadata,
        "iterations": observation.elapsed.len(),
        "limit": limit,
        "context": context,
        "elapsed_ms": ffgrep_fff_adapter_bench_duration_stats(&observation.elapsed),
        "successes": observation.successes,
        "failures": observation.failures,
        "matches_returned": observation.matches_returned,
        "content_lines": observation.content_lines,
        "output_bytes": observation.output_bytes,
        "truncated": observation.truncated,
        "timed_out": observation.timed_out,
        "exit_code": observation.exit_code,
        "index_ready": observation.index_ready,
        "files_searched": observation.files_searched,
        "total_files": observation.total_files,
        "filtered_file_count": observation.filtered_file_count,
        "files_with_matches": observation.files_with_matches,
        "regex_fallback_error_present": observation.regex_fallback_error_present,
        "next_file_offset_nonzero": observation.next_file_offset_nonzero,
    })
}

fn print_ffgrep_fff_adapter_benchmark_line(value: Value, forbidden_absolute_root: &str) {
    let line = format!("{FFGREP_FFF_ADAPTER_BENCH_PREFIX}{value}");
    let json_part = line
        .strip_prefix(FFGREP_FFF_ADAPTER_BENCH_PREFIX)
        .expect("ffgrep fff adapter benchmark prefix");
    let parsed: Value = serde_json::from_str(json_part).expect("parse benchmark JSON line");
    assert!(parsed.is_object(), "benchmark output must be a JSON object");
    assert!(
        !line.contains(forbidden_absolute_root),
        "benchmark output leaked absolute root"
    );
    assert!(
        !line.contains("sentinel_alpha")
            && !line.contains("sentinel_beta")
            && !line.contains("needle_plain")
            && !line.contains("hidden_binary")
            && !line.contains("hidden_unreadable"),
        "benchmark output leaked matched content or raw pattern text"
    );
    assert!(
        !line.contains("Bearer ")
            && !line.contains("refresh_token")
            && !line.contains("access_token"),
        "benchmark output leaked credential-shaped text"
    );
    println!("{line}");
}

mod bash;
mod edit_write;
mod grep_search;
mod misc;
mod read;
mod settings;
mod subagents;
