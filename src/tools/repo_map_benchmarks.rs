use super::*;
use std::{fs, path::Path, time::Duration};

#[derive(Clone, Copy)]
enum BenchmarkMode {
    LegacyPerFileSetup,
    CachedQueries,
    CachedQueriesAndParsers,
}

impl BenchmarkMode {
    fn name(self) -> &'static str {
        match self {
            Self::LegacyPerFileSetup => "legacy-per-file-setup",
            Self::CachedQueries => "cached-queries",
            Self::CachedQueriesAndParsers => "cached-queries-parser-reuse",
        }
    }
}

struct BenchmarkRun {
    stats: RepoMapStats,
    output: String,
}

fn run_benchmark_case(
    root: &Path,
    max_tokens: usize,
    mode: BenchmarkMode,
    shared_cache: &QueryCache,
) -> BenchmarkRun {
    let total_started = Instant::now();
    let cancellation = AgentCancellation::default();
    let mut stats = RepoMapStats::default();
    let walk_started = Instant::now();
    let files = collect_files(
        &super::super::workspace::WorkspaceWalker::default(),
        root,
        root,
        &cancellation,
        &mut stats,
    )
    .unwrap();
    stats.walk_time = walk_started.elapsed();
    let mut parsed = Vec::with_capacity(files.len());
    let mut shared_parsers = ParserPool::default();

    for (file_index, file) in files.iter().enumerate() {
        let symbols = match mode {
            BenchmarkMode::LegacyPerFileSetup => parse_file(
                file,
                file_index,
                &QueryCache::default(),
                &mut ParserPool::default(),
                &cancellation,
                &mut stats,
            ),
            BenchmarkMode::CachedQueries => parse_file(
                file,
                file_index,
                shared_cache,
                &mut ParserPool::default(),
                &cancellation,
                &mut stats,
            ),
            BenchmarkMode::CachedQueriesAndParsers => parse_file(
                file,
                file_index,
                shared_cache,
                &mut shared_parsers,
                &cancellation,
                &mut stats,
            ),
        }
        .unwrap();
        if let Some(symbols) = symbols {
            stats.files_parsed += 1;
            stats.symbols += symbols.defs.len();
            stats.references += symbols.refs.len();
            parsed.push(symbols);
        }
    }

    let rank_started = Instant::now();
    let ranked = rank_symbols(&parsed, &files, Some("shared"), &cancellation).unwrap();
    stats.rank_time = rank_started.elapsed();
    let render_started = Instant::now();
    let (output, render_truncated) = render_map(
        &ranked,
        &files,
        ".",
        max_tokens,
        stats.files_scanned,
        stats.files_parsed,
    );
    stats.render_time = render_started.elapsed();
    stats.output_bytes = output.len();
    stats.truncated = render_truncated;
    stats.total_time = total_started.elapsed();
    BenchmarkRun { stats, output }
}

fn percentile_ms(samples: &[Duration], percentile: f64) -> f64 {
    let mut samples = samples.to_vec();
    samples.sort_unstable();
    let index = ((samples.len() as f64 * percentile).ceil() as usize)
        .saturating_sub(1)
        .min(samples.len().saturating_sub(1));
    samples[index].as_secs_f64() * 1_000.0
}

fn print_benchmark_samples(
    corpus: &str,
    root: &Path,
    max_tokens: usize,
    mode: BenchmarkMode,
    warm: bool,
) {
    const SAMPLE_COUNT: usize = 5;
    let cache = QueryCache::default();
    if warm {
        let _ = run_benchmark_case(root, max_tokens, mode, &cache);
    }
    let mut elapsed = Vec::with_capacity(SAMPLE_COUNT);
    let mut representative = None;
    for _ in 0..SAMPLE_COUNT {
        let cold_cache = QueryCache::default();
        let selected_cache = if warm { &cache } else { &cold_cache };
        let run = run_benchmark_case(root, max_tokens, mode, selected_cache);
        elapsed.push(run.stats.total_time);
        representative = Some(run.stats);
    }
    let stats = representative.unwrap();
    println!(
        "repo_map_bench corpus={} mode={} cache={} max_tokens={} samples={} median_ms={:.3} p95_ms={:.3} files_scanned={} files_parsed={} bytes_read={} query_compilations={} query_cache_hits={} query_cache_misses={} parser_creations={} parser_reuses={} symbols={} references={} output_bytes={} truncated={} walk_ms={:.3} read_ms={:.3} parse_ms={:.3} query_setup_ms={:.3} capture_ms={:.3} rank_ms={:.3} render_ms={:.3}",
        corpus,
        mode.name(),
        if warm { "warm" } else { "cold" },
        max_tokens,
        SAMPLE_COUNT,
        percentile_ms(&elapsed, 0.5),
        percentile_ms(&elapsed, 0.95),
        stats.files_scanned,
        stats.files_parsed,
        stats.bytes_read,
        stats.query_compilations,
        stats.query_cache_hits,
        stats.query_cache_misses,
        stats.parser_creations,
        stats.parser_reuses,
        stats.symbols,
        stats.references,
        stats.output_bytes,
        stats.truncated,
        stats.walk_time.as_secs_f64() * 1_000.0,
        stats.read_time.as_secs_f64() * 1_000.0,
        stats.parse_time.as_secs_f64() * 1_000.0,
        stats.query_setup_time.as_secs_f64() * 1_000.0,
        stats.capture_time.as_secs_f64() * 1_000.0,
        stats.rank_time.as_secs_f64() * 1_000.0,
        stats.render_time.as_secs_f64() * 1_000.0,
    );
}

#[test]
#[ignore = "release-mode repo_map benchmark"]
fn repo_map_query_cache_release_benchmark() {
    let temp = tempfile::TempDir::new().unwrap();
    for index in 0..REPO_MAP_MAX_FILES {
        fs::write(
            temp.path().join(format!("file_{index:04}.rs")),
            format!(
                "fn shared_{index}() {{ shared_call(); }}\nfn shared_call_{index}() {{ shared_{index}(); }}\n"
            ),
        )
        .unwrap();
    }

    let baseline = run_benchmark_case(
        temp.path(),
        4096,
        BenchmarkMode::LegacyPerFileSetup,
        &QueryCache::default(),
    );
    let cached = run_benchmark_case(
        temp.path(),
        4096,
        BenchmarkMode::CachedQueries,
        &QueryCache::default(),
    );
    let reused = run_benchmark_case(
        temp.path(),
        4096,
        BenchmarkMode::CachedQueriesAndParsers,
        &QueryCache::default(),
    );
    assert_eq!(baseline.output, cached.output);
    assert_eq!(baseline.output, reused.output);

    println!(
        "repo_map_bench environment os={} arch={} corpus_seed=376 corpus_files={} warmups=1",
        std::env::consts::OS,
        std::env::consts::ARCH,
        REPO_MAP_MAX_FILES,
    );
    for max_tokens in [512, 4096] {
        for mode in [
            BenchmarkMode::LegacyPerFileSetup,
            BenchmarkMode::CachedQueries,
            BenchmarkMode::CachedQueriesAndParsers,
        ] {
            print_benchmark_samples("rust-1000", temp.path(), max_tokens, mode, false);
            print_benchmark_samples("rust-1000", temp.path(), max_tokens, mode, true);
        }
    }

    let mixed = tempfile::TempDir::new().unwrap();
    for index in 0..REPO_MAP_MAX_FILES {
        let (extension, source) = match index % 5 {
            0 => ("rs", format!("fn shared_{index}() {{ shared_call(); }}\n")),
            1 => ("py", format!("def shared_{index}():\n    shared_call()\n")),
            2 => (
                "ts",
                format!(
                    "class Shared{index} {{}}\nfunction shared{index}() {{ return new Shared{index}(); }}\n"
                ),
            ),
            3 => (
                "tsx",
                format!(
                    "class Shared{index} {{}}\nfunction shared{index}() {{ return <Shared{index} />; }}\n"
                ),
            ),
            _ => (
                "go",
                format!("package corpus\nfunc Shared{index}() {{ SharedCall() }}\n"),
            ),
        };
        fs::write(
            mixed.path().join(format!("file_{index:04}.{extension}")),
            source,
        )
        .unwrap();
    }
    for max_tokens in [512, 4096] {
        print_benchmark_samples(
            "mixed-1000",
            mixed.path(),
            max_tokens,
            BenchmarkMode::CachedQueriesAndParsers,
            false,
        );
        print_benchmark_samples(
            "mixed-1000",
            mixed.path(),
            max_tokens,
            BenchmarkMode::CachedQueriesAndParsers,
            true,
        );
    }
}
