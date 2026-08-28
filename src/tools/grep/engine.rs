use super::{matcher::build_matcher, push_grep_match, reader};
use crate::{
    agent::cancellation::AgentCancellation,
    tools::workspace::{WorkspaceWalkOptions, WorkspaceWalker},
};
use crossbeam_channel as channel;
use grep_searcher::{
    BinaryDetection, Searcher, SearcherBuilder, Sink, SinkContext, SinkContextKind, SinkMatch,
};
use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) const ORDERED_STREAMING_STOP_MAX_COUNT: usize = 64;
pub(super) const GREP_STREAM_WINDOW: usize = 512;

#[derive(Debug, Default, Clone)]
pub(super) struct GrepScan {
    pub(super) matches: Vec<String>,
    pub(super) matched_lines: usize,
    pub(super) files_scanned: usize,
    pub(super) bytes_scanned: u64,
    pub(super) truncated: bool,
    pub(super) timed_out: bool,
    pub(super) limit_reason: Option<&'static str>,
    pub(super) match_limit_reached: bool,
    pub(super) byte_limit_reached: bool,
}

pub(super) struct GrepRequest<'a> {
    pub(super) cwd: &'a Path,
    pub(super) walker: &'a WorkspaceWalker,
    pub(super) pattern: &'a str,
    pub(super) root: &'a Path,
    pub(super) raw_limit: Option<usize>,
    pub(super) context: usize,
    pub(super) cancellation: &'a AgentCancellation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Strategy {
    Sequential,
    Windowed,
}

pub(super) fn run(request: GrepRequest<'_>) -> anyhow::Result<GrepScan> {
    let matcher = Arc::new(build_matcher(request.pattern)?);
    let files = files_for_request(request.walker, request.root, request.cancellation)?;
    let limit = request.raw_limit.unwrap_or(100);
    let strategy = select_strategy(request.raw_limit);
    match strategy {
        Strategy::Sequential => run_sequential(
            &files,
            request.cwd,
            &matcher,
            limit,
            request.context,
            request.cancellation,
        ),
        Strategy::Windowed => run_windowed(
            &files,
            request.cwd,
            matcher,
            limit,
            request.context,
            request.cancellation,
        ),
    }
}

fn files_for_request(
    walker: &WorkspaceWalker,
    root: &Path,
    cancellation: &AgentCancellation,
) -> anyhow::Result<Vec<PathBuf>> {
    let Ok(metadata) = root.symlink_metadata() else {
        return Ok(Vec::new());
    };
    if metadata.file_type().is_file() {
        return Ok(vec![root.to_path_buf()]);
    }
    if !metadata.file_type().is_dir() {
        return Ok(Vec::new());
    }
    let walk = walker.walk(
        WorkspaceWalkOptions {
            root,
            include_files: true,
            include_dirs: false,
            skip_dirs: &[".git", "target"],
            cancel_interval: 32,
        },
        Some(cancellation),
    )?;
    let mut files = walk
        .entries
        .into_iter()
        .filter(|entry| entry.file_type.is_file())
        .map(|entry| entry.path)
        .collect::<Vec<_>>();
    files.sort();
    Ok(files)
}

fn select_strategy(raw_limit: Option<usize>) -> Strategy {
    match raw_limit {
        None => Strategy::Windowed,
        Some(1..=ORDERED_STREAMING_STOP_MAX_COUNT) => Strategy::Sequential,
        Some(_) => Strategy::Windowed,
    }
}

fn run_sequential(
    files: &[PathBuf],
    cwd: &Path,
    matcher: &grep_regex::RegexMatcher,
    limit: usize,
    context: usize,
    cancellation: &AgentCancellation,
) -> anyhow::Result<GrepScan> {
    let mut scan = GrepScan::default();
    for file in files {
        cancellation.check()?;
        if scan.matches.len() >= limit {
            scan.truncated = true;
            scan.limit_reason = Some("matches");
            break;
        }
        let remaining = limit - scan.matches.len();
        let result = scan_file(file, cwd, matcher, remaining, context, cancellation)?;
        append_file_scan(&mut scan, result, limit);
        if scan.matches.len() >= limit {
            break;
        }
    }
    Ok(scan)
}

fn run_windowed(
    files: &[PathBuf],
    cwd: &Path,
    matcher: Arc<grep_regex::RegexMatcher>,
    limit: usize,
    context: usize,
    cancellation: &AgentCancellation,
) -> anyhow::Result<GrepScan> {
    run_windowed_with_workers(
        files,
        cwd,
        matcher,
        limit,
        context,
        cancellation,
        parallel_window_size(files.len(), limit),
    )
}

fn run_windowed_with_workers(
    files: &[PathBuf],
    cwd: &Path,
    matcher: Arc<grep_regex::RegexMatcher>,
    limit: usize,
    context: usize,
    cancellation: &AgentCancellation,
    workers: usize,
) -> anyhow::Result<GrepScan> {
    run_windowed_with_workers_using(
        files,
        cwd,
        matcher,
        limit,
        context,
        cancellation,
        workers,
        scan_file,
    )
}

type FileScanner = fn(
    &Path,
    &Path,
    &grep_regex::RegexMatcher,
    usize,
    usize,
    &AgentCancellation,
) -> anyhow::Result<FileScan>;

#[allow(clippy::too_many_arguments)]
fn run_windowed_with_workers_using(
    files: &[PathBuf],
    cwd: &Path,
    matcher: Arc<grep_regex::RegexMatcher>,
    limit: usize,
    context: usize,
    cancellation: &AgentCancellation,
    workers: usize,
    scanner: FileScanner,
) -> anyhow::Result<GrepScan> {
    if files.is_empty() {
        return Ok(GrepScan::default());
    }
    let workers = workers.max(1).min(files.len()).min(limit.max(1));

    std::thread::scope(|scope| {
        let (work_tx, work_rx) = channel::bounded::<(usize, usize)>(workers);
        let (result_tx, result_rx) = channel::bounded::<(usize, anyhow::Result<FileScan>)>(workers);
        for _ in 0..workers {
            let work_rx = work_rx.clone();
            let result_tx = result_tx.clone();
            let matcher = matcher.clone();
            scope.spawn(move || {
                while let Ok((index, file_limit)) = work_rx.recv() {
                    let result = scanner(
                        files[index].as_path(),
                        cwd,
                        &matcher,
                        file_limit,
                        context,
                        cancellation,
                    );
                    if result_tx.send((index, result)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(work_rx);
        drop(result_tx);

        let mut scan = GrepScan::default();
        for (window_index, window) in files.chunks(workers).enumerate() {
            cancellation.check()?;
            let window_start = window_index * workers;
            for offset in 0..window.len() {
                work_tx
                    .send((window_start + offset, limit))
                    .map_err(|_| anyhow::anyhow!("grep worker channel closed"))?;
            }

            let mut results = Vec::with_capacity(window.len());
            for _ in 0..window.len() {
                results.push(
                    result_rx
                        .recv()
                        .map_err(|_| anyhow::anyhow!("grep worker channel closed"))?,
                );
            }

            // Workers are speculative. Handle results in file order so an
            // unreachable later error cannot override an earlier result.
            sort_window_results(&mut results);
            for (index, result) in results {
                let mut result = result?;
                let remaining = limit.saturating_sub(scan.matches.len());
                if remaining > 0 && result.matches.len() >= remaining {
                    // The scan was speculative; rescan the boundary file with the
                    // exact budget so context cannot displace its matching line.
                    result = scanner(
                        files[index].as_path(),
                        cwd,
                        &matcher,
                        remaining,
                        context,
                        cancellation,
                    )?;
                }
                append_file_scan(&mut scan, result, limit);
                if scan.matches.len() >= limit {
                    return Ok(scan);
                }
            }
        }
        Ok(scan)
    })
}

fn sort_window_results(results: &mut [(usize, anyhow::Result<FileScan>)]) {
    results.sort_by_key(|(index, _)| *index);
}

fn parallel_window_size(file_count: usize, limit: usize) -> usize {
    std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(file_count.max(1))
        .min(limit.max(1))
        .clamp(1, GREP_STREAM_WINDOW)
}

fn append_file_scan(scan: &mut GrepScan, mut file: FileScan, limit: usize) {
    scan.files_scanned += file.files_scanned;
    scan.bytes_scanned = scan.bytes_scanned.saturating_add(file.bytes_scanned);
    if file.read_truncated {
        scan.truncated = true;
        scan.byte_limit_reached = true;
        scan.limit_reason.get_or_insert("bytes");
    }
    let remaining = limit.saturating_sub(scan.matches.len());
    if file.matches.len() > remaining {
        file.matches.truncate(remaining);
        file.matched_flags.truncate(remaining);
        file.limit_reached = true;
    }
    scan.matched_lines = scan.matched_lines.saturating_add(
        file.matched_flags
            .iter()
            .filter(|matched| **matched)
            .count(),
    );
    scan.matches.extend(file.matches);
    if file.limit_reached || scan.matches.len() >= limit {
        scan.truncated = true;
        scan.match_limit_reached = true;
        scan.limit_reason = Some(if scan.byte_limit_reached {
            "multiple"
        } else {
            "matches"
        });
    }
}

#[derive(Debug, Default)]
struct FileScan {
    matches: Vec<String>,
    matched_flags: Vec<bool>,
    files_scanned: usize,
    bytes_scanned: u64,
    read_truncated: bool,
    limit_reached: bool,
}

fn scan_file(
    file: &Path,
    cwd: &Path,
    matcher: &grep_regex::RegexMatcher,
    limit: usize,
    context: usize,
    cancellation: &AgentCancellation,
) -> anyhow::Result<FileScan> {
    cancellation.check()?;
    let reader::ReadOutcome::Bytes {
        bytes,
        bytes_scanned,
        truncated,
        ..
    } = reader::read_file_bytes(file)?
    else {
        return Ok(FileScan::default());
    };
    let mut scan = FileScan {
        files_scanned: 1,
        bytes_scanned,
        read_truncated: truncated,
        ..FileScan::default()
    };
    let mut searcher = SearcherBuilder::new()
        .binary_detection(BinaryDetection::quit(b'\x00'))
        .line_number(true)
        .multi_line(false)
        .before_context(context)
        .after_context(context)
        .build();
    let mut collector = MatchCollector {
        cwd,
        file,
        matches: Vec::new(),
        matched_flags: Vec::new(),
        limit,
        limit_reached: false,
        cancellation,
    };
    searcher
        .search_slice(matcher, &bytes, &mut collector)
        .map_err(|error| anyhow::anyhow!(error))?;
    scan.matches = collector.matches;
    scan.matched_flags = collector.matched_flags;
    scan.limit_reached = collector.limit_reached;
    Ok(scan)
}

struct MatchCollector<'a> {
    cwd: &'a Path,
    file: &'a Path,
    matches: Vec<String>,
    matched_flags: Vec<bool>,
    limit: usize,
    limit_reached: bool,
    cancellation: &'a AgentCancellation,
}

impl MatchCollector<'_> {
    fn push(
        &mut self,
        line_no: Option<u64>,
        bytes: &[u8],
        matched: bool,
        reserve_match_slot: bool,
    ) -> io::Result<bool> {
        self.cancellation
            .check()
            .map_err(|error| io::Error::new(io::ErrorKind::Interrupted, error.to_string()))?;
        if reserve_match_slot && self.matches.len() >= self.limit.saturating_sub(1) {
            return Ok(true);
        }
        let Ok(line) = std::str::from_utf8(bytes) else {
            return Ok(false);
        };
        push_grep_match(
            &mut self.matches,
            self.cwd,
            self.file,
            line_no.unwrap_or(0) as usize,
            line,
        );
        self.matched_flags.push(matched);
        if self.matches.len() >= self.limit {
            self.limit_reached = true;
            return Ok(false);
        }
        Ok(true)
    }
}

impl Sink for MatchCollector<'_> {
    type Error = io::Error;

    fn matched(&mut self, _searcher: &Searcher, mat: &SinkMatch<'_>) -> Result<bool, Self::Error> {
        self.push(mat.line_number(), mat.bytes(), true, false)
    }

    fn context(
        &mut self,
        _searcher: &Searcher,
        context: &SinkContext<'_>,
    ) -> Result<bool, Self::Error> {
        self.push(
            context.line_number(),
            context.bytes(),
            false,
            matches!(context.kind(), SinkContextKind::Before),
        )
    }

    fn binary_data(
        &mut self,
        _searcher: &Searcher,
        _binary_byte_offset: u64,
    ) -> Result<bool, Self::Error> {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::workspace::WorkspaceWalker;
    use std::fs;

    fn run_temp(temp: &tempfile::TempDir, limit: Option<usize>) -> GrepScan {
        run(GrepRequest {
            cwd: temp.path(),
            walker: &WorkspaceWalker,
            pattern: "needle",
            root: temp.path(),
            raw_limit: limit,
            context: 0,
            cancellation: &AgentCancellation::default(),
        })
        .unwrap()
    }

    fn injected_scan(
        file: &Path,
        _cwd: &Path,
        _matcher: &grep_regex::RegexMatcher,
        _limit: usize,
        _context: usize,
        _cancellation: &AgentCancellation,
    ) -> anyhow::Result<FileScan> {
        match file.file_name().and_then(|name| name.to_str()) {
            Some("later-error") | Some("first-error") => {
                Err(anyhow::anyhow!("injected scanner error"))
            }
            Some("match") => Ok(FileScan {
                matches: vec!["match".to_owned()],
                matched_flags: vec![true],
                files_scanned: 1,
                ..FileScan::default()
            }),
            _ => Ok(FileScan::default()),
        }
    }

    #[test]
    fn selector_chooses_required_strategies() {
        assert_eq!(select_strategy(None), Strategy::Windowed);
        assert_eq!(select_strategy(Some(1)), Strategy::Sequential);
        assert_eq!(select_strategy(Some(64)), Strategy::Sequential);
        assert_eq!(select_strategy(Some(65)), Strategy::Windowed);
    }

    #[test]
    fn parallel_windows_are_bounded_by_available_workers_and_limit() {
        let workers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(GREP_STREAM_WINDOW);
        assert_eq!(parallel_window_size(0, 0), 1);
        assert_eq!(parallel_window_size(GREP_STREAM_WINDOW * 2, 3), 3);
        assert_eq!(
            parallel_window_size(GREP_STREAM_WINDOW * 2, usize::MAX),
            workers.max(1)
        );
    }

    #[test]
    fn later_speculative_error_is_ignored_after_ordered_limit() {
        let files = vec![PathBuf::from("match"), PathBuf::from("later-error")];
        let scan = run_windowed_with_workers_using(
            &files,
            Path::new("."),
            Arc::new(build_matcher("needle").unwrap()),
            1,
            0,
            &AgentCancellation::default(),
            2,
            injected_scan,
        )
        .unwrap();
        assert_eq!(scan.matches, vec!["match"]);
    }

    #[test]
    fn first_ordered_error_is_surfaced_by_window_orchestration() {
        let files = vec![PathBuf::from("first-error"), PathBuf::from("match")];
        let error = run_windowed_with_workers_using(
            &files,
            Path::new("."),
            Arc::new(build_matcher("needle").unwrap()),
            1,
            0,
            &AgentCancellation::default(),
            2,
            injected_scan,
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "injected scanner error");
    }

    #[test]
    fn sequential_limit_one_stops_early_in_order() {
        let temp = tempfile::TempDir::new().unwrap();
        for index in 1..=3 {
            fs::write(temp.path().join(format!("{index:03}.txt")), "needle\n").unwrap();
        }
        let scan = run_temp(&temp, Some(1));
        assert_eq!(scan.matches, vec!["001.txt:1:needle"]);
        assert_eq!(scan.matched_lines, 1);
        assert_eq!(scan.files_scanned, 1);
        assert!(scan.truncated);
        assert!(scan.match_limit_reached);
        assert!(!scan.byte_limit_reached);
        assert_eq!(scan.limit_reason, Some("matches"));
    }

    #[test]
    fn windowed_and_sequential_match_on_malformed_context_with_equal_budget() {
        let temp = tempfile::TempDir::new().unwrap();
        let mut files = Vec::new();
        for index in 0..63 {
            let path = temp.path().join(format!("{index:03}.txt"));
            fs::write(&path, "needle\n").unwrap();
            files.push(path);
        }
        let boundary = temp.path().join("063.txt");
        fs::write(&boundary, b"before one\nbefore two\n\xff\nneedle\n").unwrap();
        files.push(boundary);
        let matcher = build_matcher("needle").unwrap();
        let sequential = run_sequential(
            &files,
            temp.path(),
            &matcher,
            65,
            1,
            &AgentCancellation::default(),
        )
        .unwrap();
        let windowed = run_windowed_with_workers(
            &files,
            temp.path(),
            Arc::new(matcher),
            65,
            1,
            &AgentCancellation::default(),
            2,
        )
        .unwrap();
        assert_eq!(windowed.matches, sequential.matches);
        assert_eq!(windowed.matched_lines, sequential.matched_lines);
        assert_eq!(windowed.files_scanned, sequential.files_scanned);
        assert_eq!(windowed.bytes_scanned, sequential.bytes_scanned);
        assert_eq!(windowed.truncated, sequential.truncated);
        assert_eq!(windowed.timed_out, sequential.timed_out);
        assert_eq!(windowed.limit_reason, sequential.limit_reason);
        assert_eq!(windowed.match_limit_reached, sequential.match_limit_reached);
        assert_eq!(windowed.byte_limit_reached, sequential.byte_limit_reached);
    }

    #[test]
    fn windowed_limit_sixty_five_preserves_order_across_boundary() {
        let temp = tempfile::TempDir::new().unwrap();
        for index in 0..520 {
            fs::write(temp.path().join(format!("{index:03}.txt")), "needle\n").unwrap();
        }
        let scan = run_temp(&temp, Some(65));
        assert_eq!(scan.matches.len(), 65);
        assert_eq!(scan.matches.first().unwrap(), "000.txt:1:needle");
        assert_eq!(scan.matches.last().unwrap(), "064.txt:1:needle");
        assert!(scan.truncated);
    }

    #[test]
    fn windowed_boundary_rescan_keeps_match_ahead_of_context() {
        let temp = tempfile::TempDir::new().unwrap();
        for index in 0..64 {
            fs::write(temp.path().join(format!("{index:03}.txt")), "needle\n").unwrap();
        }
        fs::write(temp.path().join("064.txt"), "before\nneedle\n").unwrap();
        let mut files = (0..65)
            .map(|index| temp.path().join(format!("{index:03}.txt")))
            .collect::<Vec<_>>();
        files.sort();
        let scan = run_windowed_with_workers(
            &files,
            temp.path(),
            Arc::new(build_matcher("needle").unwrap()),
            65,
            1,
            &AgentCancellation::default(),
            2,
        )
        .unwrap();
        assert_eq!(scan.matches.len(), 65);
        assert_eq!(scan.matches.last().unwrap(), "064.txt:2:needle");
        assert_eq!(scan.matched_lines, 65);
        assert!(scan.truncated);
    }

    #[test]
    fn context_lines_do_not_inflate_matched_line_count() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::write(temp.path().join("a.txt"), "before\nneedle\nafter\n").unwrap();
        let scan = run(GrepRequest {
            cwd: temp.path(),
            walker: &WorkspaceWalker,
            pattern: "needle",
            root: temp.path(),
            raw_limit: Some(10),
            context: 1,
            cancellation: &AgentCancellation::default(),
        })
        .unwrap();
        assert_eq!(scan.matched_lines, 1);
        assert_eq!(scan.matches.len(), 3);
    }

    #[test]
    fn windowed_aggregates_results_in_order_for_default_limit() {
        let temp = tempfile::TempDir::new().unwrap();
        for index in 0..16 {
            fs::write(temp.path().join(format!("{index:03}.txt")), "needle\n").unwrap();
        }
        let scan = run_temp(&temp, None);
        let expected = (0..16)
            .map(|index| format!("{index:03}.txt:1:needle"))
            .collect::<Vec<_>>();
        assert_eq!(scan.matches, expected);
    }

    #[test]
    fn output_limit_prioritizes_match_and_preserves_fitting_context() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::write(temp.path().join("a.txt"), "before\nneedle\nafter\n").unwrap();

        let scan = run(GrepRequest {
            cwd: temp.path(),
            walker: &WorkspaceWalker,
            pattern: "needle",
            root: temp.path(),
            raw_limit: Some(1),
            context: 1,
            cancellation: &AgentCancellation::default(),
        })
        .unwrap();

        assert_eq!(scan.matches, vec!["a.txt:2:needle"]);
        assert_eq!(scan.matched_lines, 1);

        let scan = run(GrepRequest {
            cwd: temp.path(),
            walker: &WorkspaceWalker,
            pattern: "needle",
            root: temp.path(),
            raw_limit: Some(3),
            context: 1,
            cancellation: &AgentCancellation::default(),
        })
        .unwrap();

        assert_eq!(
            scan.matches,
            vec!["a.txt:1:before", "a.txt:2:needle", "a.txt:3:after"]
        );
        assert_eq!(scan.matched_lines, 1);
    }

    #[test]
    fn windowed_default_limit_returns_deterministic_ordered_subset() {
        let temp = tempfile::TempDir::new().unwrap();
        let total_files = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .saturating_add(150)
            .max(200);
        for index in 0..total_files {
            fs::write(temp.path().join(format!("{index:04}.txt")), "needle\n").unwrap();
        }

        let scan = run_temp(&temp, None);

        assert_eq!(scan.matches.len(), 100);
        let expected = (0..100)
            .map(|index| format!("{index:04}.txt:1:needle"))
            .collect::<Vec<_>>();
        assert_eq!(scan.matches, expected);
        assert!(scan.files_scanned < total_files);
        assert!(scan.truncated);
        assert!(scan.match_limit_reached);
        assert!(!scan.byte_limit_reached);
        assert_eq!(scan.limit_reason, Some("matches"));
    }

    #[test]
    fn oversized_prefix_sets_bytes_limit_reason() {
        let temp = tempfile::TempDir::new().unwrap();
        let path = temp.path().join("huge.txt");
        fs::write(&path, vec![b'a'; reader::MAX_FILE_BYTES as usize + 1]).unwrap();

        let scan = run_temp(&temp, Some(10));

        assert!(scan.truncated);
        assert!(!scan.match_limit_reached);
        assert!(scan.byte_limit_reached);
        assert_eq!(scan.limit_reason, Some("bytes"));
        assert_eq!(scan.bytes_scanned, reader::MAX_FILE_BYTES);
    }

    #[test]
    fn match_and_byte_limits_report_multiple_reason() {
        let temp = tempfile::TempDir::new().unwrap();
        let path = temp.path().join("huge.txt");
        let line = b"needle\n";
        let mut content = Vec::with_capacity(reader::MAX_FILE_BYTES as usize + line.len());
        while content.len() <= reader::MAX_FILE_BYTES as usize {
            content.extend_from_slice(line);
        }
        fs::write(&path, content).unwrap();

        let scan = run_temp(&temp, Some(10));

        assert!(scan.truncated);
        assert!(scan.match_limit_reached);
        assert!(scan.byte_limit_reached);
        assert_eq!(scan.limit_reason, Some("multiple"));
    }

    #[test]
    fn binary_file_does_not_emit_partial_garbage() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::write(temp.path().join("bin.dat"), b"needle\0needle\n").unwrap();

        let scan = run_temp(&temp, Some(10));

        assert!(scan.matches.is_empty());
    }
}
