use super::{
    ToolResult, ToolResultDisplay, ToolRuntime,
    args::{DEFAULT_FFGREP_FALLBACK_LIMITS, FfgrepArgs, FfgrepFallbackLimits},
    contract::{metadata_key as meta, tool_name},
    process::{
        CleanupOutcome, combine_cleanup_warning, recv_pipe_reader_with_timeout,
        spawn_bounded_pipe_reader, terminate_child_tree_and_wait,
    },
};
use crate::agent::cancellation::AgentCancellation;
use regex::Regex;
use serde_json::json;
use std::{
    collections::VecDeque,
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use walkdir::WalkDir;

use super::fff::{FffContentSearchMode, FffContentSearchRequest};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

impl ToolRuntime {
    pub(super) fn ffgrep(
        &self,
        args: FfgrepArgs,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<ToolResult> {
        let path_arg = args.path.clone().unwrap_or_else(|| ".".to_string());
        let path = self.resolve_existing_with_policy(
            &path_arg,
            self.ffgrep_absolute_paths,
            "tools.ffgrep.absolute_paths",
        )?;
        cancellation.check()?;
        if let Ok(result) = self.ffgrep_fff_adapter(args.clone(), FffContentSearchMode::Regex)
            && result.success
        {
            return Ok(result);
        }
        if let Some(result) =
            self.ffgrep_rg(&args.pattern, &path, args.limit, args.context, cancellation)?
        {
            return Ok(result);
        }
        self.ffgrep_fallback(
            &args.pattern,
            &path,
            args.limit.unwrap_or(100),
            args.context.unwrap_or(0),
            cancellation,
        )
    }

    pub(super) fn ffgrep_fff_adapter(
        &self,
        args: FfgrepArgs,
        mode: FffContentSearchMode,
    ) -> anyhow::Result<ToolResult> {
        let path_arg = args.path.unwrap_or_else(|| ".".to_string());
        let resolved = self.resolve_existing_with_policy(
            &path_arg,
            self.ffgrep_absolute_paths,
            "tools.ffgrep.absolute_paths",
        )?;
        if !resolved.starts_with(&self.cwd_canonical) {
            anyhow::bail!("ffgrep fff path must be under cwd");
        }
        let path_filter = resolved
            .strip_prefix(&self.cwd_canonical)
            .map(Path::to_path_buf)
            .ok()
            .filter(|path| !path.as_os_str().is_empty());
        let result = self.fff_search.content_search(FffContentSearchRequest {
            cwd: self.cwd_canonical.clone(),
            path_filter,
            pattern: args.pattern,
            mode,
            limit: args.limit.unwrap_or(100),
            context: args.context.unwrap_or(0),
            wait: Duration::from_secs(5),
        })?;
        if mode == FffContentSearchMode::Regex && result.regex_fallback_error_present {
            anyhow::bail!("ffgrep fff regex search failed; regex fallback error present");
        }
        Ok(ToolResult {
            tool_name: tool_name::FFGREP.to_string(),
            success: !result.timed_out,
            content: result.lines.join("\n"),
            metadata: json!({
                (meta::ENGINE): "fff",
                (meta::MATCHES_RETURNED): result.matches_returned,
                "total_matches_seen": result.total_matches_seen,
                (meta::TRUNCATED): result.truncated,
                (meta::TIMED_OUT): result.timed_out,
                (meta::INDEX_READY): result.index_ready,
                "files_searched": result.files_searched,
                "total_files": result.total_files,
                "filtered_file_count": result.filtered_file_count,
                "files_with_matches": result.files_with_matches,
                "output_bytes": result.output_bytes,
                "output_byte_limit": result.output_byte_limit,
                "output_byte_truncated": result.output_byte_truncated,
                "regex_fallback_error_present": result.regex_fallback_error_present,
                "next_file_offset_nonzero": result.next_file_offset_nonzero,
            }),
            display: ToolResultDisplay::default(),
        })
    }

    pub(super) fn ffgrep_rg(
        &self,
        pattern: &str,
        path: &Path,
        limit: Option<usize>,
        context: Option<usize>,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<Option<ToolResult>> {
        self.ffgrep_rg_with_bin(pattern, path, limit, context, Path::new("rg"), cancellation)
    }

    pub(super) fn ffgrep_rg_with_bin(
        &self,
        pattern: &str,
        path: &Path,
        limit: Option<usize>,
        context: Option<usize>,
        rg_bin: &Path,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<Option<ToolResult>> {
        let mut command = Command::new(rg_bin);
        command.arg("--line-number").arg("--color").arg("never");
        if let Some(context) = context {
            command.arg("--context").arg(context.to_string());
        }
        command
            .arg("--")
            .arg(pattern)
            .arg(path)
            .current_dir(&self.cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            command.process_group(0);
        }
        let Ok(mut child) = command.spawn() else {
            return Ok(None);
        };
        let stdout = child.stdout.take().expect("stdout piped");
        let stderr = child.stderr.take().expect("stderr piped");
        let stdout_truncated = Arc::new(AtomicBool::new(false));
        let stdout_truncated_for_reader = Arc::clone(&stdout_truncated);
        let stdout_receiver =
            spawn_bounded_pipe_reader(stdout, 64 * 1024, stdout_truncated_for_reader);
        let stderr_truncated = Arc::new(AtomicBool::new(false));
        let stderr_truncated_for_reader = Arc::clone(&stderr_truncated);
        let stderr_receiver =
            spawn_bounded_pipe_reader(stderr, 16 * 1024, stderr_truncated_for_reader);
        let timeout = Duration::from_secs(5);
        let start = Instant::now();
        let mut timed_out = false;
        let cleanup = loop {
            if cancellation.is_canceled() {
                break terminate_child_tree_and_wait(&mut child)?;
            }
            if let Some(status) = child.try_wait()? {
                break CleanupOutcome::completed(Some(status));
            }
            if stdout_truncated.load(Ordering::Relaxed) || stderr_truncated.load(Ordering::Relaxed)
            {
                // Performance-sensitive: bounded output plus termination avoids rg stalls; change only with a proven faster equivalent.
                break terminate_child_tree_and_wait(&mut child)?;
            }
            if start.elapsed() >= timeout {
                timed_out = true;
                break terminate_child_tree_and_wait(&mut child)?;
            }
            thread::sleep(Duration::from_millis(20));
        };
        if cancellation.is_canceled() {
            let _ = terminate_child_tree_and_wait(&mut child);
            cancellation.check()?;
        }
        let (stdout, stdout_reader_timed_out) = recv_pipe_reader_with_timeout(&stdout_receiver);
        let (stderr, stderr_reader_timed_out) = recv_pipe_reader_with_timeout(&stderr_receiver);
        let mut reader_warnings = Vec::new();
        if stdout_reader_timed_out {
            reader_warnings.push("stdout reader still blocked after cleanup");
        }
        if stderr_reader_timed_out {
            reader_warnings.push("stderr reader still blocked after cleanup");
        }
        let cleanup_warning =
            combine_cleanup_warning(cleanup.cleanup_warning.as_deref(), &reader_warnings);
        let requested_limit = limit.unwrap_or(100);
        let lines = stdout.lines().take(requested_limit).collect::<Vec<_>>();
        let returned_lines = lines.len();
        let content = lines.join("\n");
        let locally_truncated = stdout_truncated.load(Ordering::Relaxed);
        let stderr_locally_truncated = stderr_truncated.load(Ordering::Relaxed);
        let truncated = stdout.lines().count() > returned_lines || locally_truncated;
        let intentional_local_truncation = locally_truncated && returned_lines > 0;
        let success = ffgrep_rg_success(
            timed_out,
            stdout_reader_timed_out,
            stderr_reader_timed_out,
            cleanup_warning.as_deref(),
            cleanup
                .status
                .as_ref()
                .is_some_and(|status| status.success()),
            cleanup.status.as_ref().and_then(|status| status.code()),
            intentional_local_truncation,
        ) && !stderr_locally_truncated;
        Ok(Some(ToolResult {
            tool_name: tool_name::FFGREP.to_string(),
            success,
            content,
            metadata: json!({(meta::ENGINE): "rg", (meta::EXIT_CODE): cleanup.status.as_ref().and_then(|status| status.code()), (meta::MATCHES_RETURNED): returned_lines, (meta::TRUNCATED): truncated, (meta::TIMED_OUT): timed_out, (meta::STDERR): stderr, "stderr_truncated": stderr_locally_truncated, (meta::CLEANUP_WARNING): cleanup_warning}),
            display: ToolResultDisplay::default(),
        }))
    }

    pub(super) fn ffgrep_fallback(
        &self,
        pattern: &str,
        path: &Path,
        limit: usize,
        context: usize,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<ToolResult> {
        self.ffgrep_fallback_with_limits(
            pattern,
            path,
            limit,
            context,
            DEFAULT_FFGREP_FALLBACK_LIMITS,
            cancellation,
        )
    }

    pub(super) fn ffgrep_fallback_with_limits(
        &self,
        pattern: &str,
        path: &Path,
        limit: usize,
        context: usize,
        limits: FfgrepFallbackLimits,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<ToolResult> {
        let regex = Regex::new(pattern)?;
        let start = Instant::now();
        let mut scan = FfgrepFallbackScan::default();

        if path.is_file() {
            process_ffgrep_fallback_file(
                FfgrepFallbackFileRequest {
                    regex: &regex,
                    cwd: &self.cwd_canonical,
                    file: path.to_path_buf(),
                    limit,
                    context,
                    limits,
                    start,
                    cancellation,
                },
                &mut scan,
            )?;
        } else {
            for entry in WalkDir::new(path).into_iter().filter_entry(|entry| {
                let name = entry.file_name().to_string_lossy();
                !(entry.file_type().is_dir() && (name == ".git" || name == "target"))
            }) {
                if scan.truncated || scan.timed_out {
                    break;
                }
                if cancellation.is_canceled() {
                    cancellation.check()?;
                }
                if start.elapsed() >= limits.max_elapsed {
                    scan.timed_out = true;
                    scan.truncated = true;
                    scan.limit_reason = Some("elapsed");
                    break;
                }
                let Ok(entry) = entry else {
                    continue;
                };
                if entry.file_type().is_file() {
                    process_ffgrep_fallback_file(
                        FfgrepFallbackFileRequest {
                            regex: &regex,
                            cwd: &self.cwd_canonical,
                            file: entry.into_path(),
                            limit,
                            context,
                            limits,
                            start,
                            cancellation,
                        },
                        &mut scan,
                    )?;
                    if scan.truncated || scan.timed_out {
                        break;
                    }
                }
            }
        }
        Ok(ToolResult {
            tool_name: tool_name::FFGREP.to_string(),
            success: !scan.timed_out,
            content: scan.matches.join("\n"),
            metadata: json!({
                (meta::ENGINE): "rust",
                (meta::MATCHES_RETURNED): scan.matches.len(),
                (meta::TRUNCATED): scan.truncated,
                (meta::TIMED_OUT): scan.timed_out,
                (meta::FILES_SCANNED): scan.files_scanned,
                (meta::BYTES_SCANNED): scan.bytes_scanned,
                (meta::LIMIT_REASON): scan.limit_reason,
            }),
            display: ToolResultDisplay::default(),
        })
    }
}

#[derive(Default)]
struct FfgrepFallbackScan {
    matches: Vec<String>,
    files_scanned: usize,
    bytes_scanned: u64,
    truncated: bool,
    timed_out: bool,
    limit_reason: Option<&'static str>,
}

struct FfgrepFallbackFileRequest<'a> {
    regex: &'a Regex,
    cwd: &'a Path,
    file: PathBuf,
    limit: usize,
    context: usize,
    limits: FfgrepFallbackLimits,
    start: Instant,
    cancellation: &'a AgentCancellation,
}

fn process_ffgrep_fallback_file(
    request: FfgrepFallbackFileRequest<'_>,
    scan: &mut FfgrepFallbackScan,
) -> anyhow::Result<()> {
    if scan.truncated || scan.timed_out {
        return Ok(());
    }
    request.cancellation.check()?;
    if request.start.elapsed() >= request.limits.max_elapsed {
        scan.timed_out = true;
        scan.truncated = true;
        scan.limit_reason = Some("elapsed");
        return Ok(());
    }
    if scan.files_scanned >= request.limits.max_files {
        scan.truncated = true;
        scan.limit_reason = Some("files");
        return Ok(());
    }
    let Ok(handle) = fs::File::open(&request.file) else {
        return Ok(());
    };
    scan.files_scanned += 1;
    let file_start = scan.matches.len();
    let mut previous: VecDeque<(usize, String)> = VecDeque::new();
    let mut after_remaining = 0usize;
    let mut reader = BufReader::new(handle);
    let mut index = 0usize;
    loop {
        let line = read_ffgrep_fallback_line(&mut reader, request.limits.max_line_bytes)?;
        let (mut raw_line, read) = match line {
            FfgrepFallbackLine::Eof => break,
            FfgrepFallbackLine::Line { bytes, bytes_read } => (bytes, bytes_read),
            FfgrepFallbackLine::TooLong { bytes_read } => {
                scan.bytes_scanned = scan.bytes_scanned.saturating_add(bytes_read as u64);
                scan.truncated = true;
                scan.limit_reason = Some("line_bytes");
                return Ok(());
            }
        };
        request.cancellation.check()?;
        if request.start.elapsed() >= request.limits.max_elapsed {
            scan.timed_out = true;
            scan.truncated = true;
            scan.limit_reason = Some("elapsed");
            return Ok(());
        }
        scan.bytes_scanned = scan.bytes_scanned.saturating_add(read as u64);
        if scan.bytes_scanned > request.limits.max_bytes {
            scan.truncated = true;
            scan.limit_reason = Some("bytes");
            return Ok(());
        }
        if raw_line.contains(&0) {
            scan.matches.truncate(file_start);
            return Ok(());
        }
        if raw_line.ends_with(b"\n") {
            raw_line.pop();
            if raw_line.ends_with(b"\r") {
                raw_line.pop();
            }
        }
        let Ok(line) = std::str::from_utf8(&raw_line).map(str::to_string) else {
            scan.matches.truncate(file_start);
            return Ok(());
        };
        index += 1;
        let line_no = index;
        if request.regex.is_match(&line) {
            for (ctx_no, ctx_line) in &previous {
                push_ffgrep_match(
                    &mut scan.matches,
                    request.cwd,
                    &request.file,
                    *ctx_no,
                    ctx_line,
                );
                if scan.matches.len() >= request.limit {
                    scan.truncated = true;
                    scan.limit_reason = Some("matches");
                    return Ok(());
                }
            }
            push_ffgrep_match(
                &mut scan.matches,
                request.cwd,
                &request.file,
                line_no,
                &line,
            );
            if scan.matches.len() >= request.limit {
                scan.truncated = true;
                scan.limit_reason = Some("matches");
                return Ok(());
            }
            after_remaining = request.context;
        } else if after_remaining > 0 {
            push_ffgrep_match(
                &mut scan.matches,
                request.cwd,
                &request.file,
                line_no,
                &line,
            );
            if scan.matches.len() >= request.limit {
                scan.truncated = true;
                scan.limit_reason = Some("matches");
                return Ok(());
            }
            after_remaining -= 1;
        }
        previous.push_back((line_no, line));
        while previous.len() > request.context {
            previous.pop_front();
        }
    }
    Ok(())
}

enum FfgrepFallbackLine {
    Eof,
    Line { bytes: Vec<u8>, bytes_read: usize },
    TooLong { bytes_read: usize },
}

fn read_ffgrep_fallback_line(
    reader: &mut impl BufRead,
    max_line_bytes: usize,
) -> std::io::Result<FfgrepFallbackLine> {
    let mut bytes = Vec::new();
    let mut bytes_read = 0usize;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return if bytes.is_empty() {
                Ok(FfgrepFallbackLine::Eof)
            } else {
                Ok(FfgrepFallbackLine::Line { bytes, bytes_read })
            };
        }
        let newline = available.iter().position(|byte| *byte == b'\n');
        let take = newline.map_or(available.len(), |position| position + 1);
        bytes_read = bytes_read.saturating_add(take);
        if bytes.len().saturating_add(take) > max_line_bytes {
            reader.consume(take);
            return Ok(FfgrepFallbackLine::TooLong { bytes_read });
        }
        bytes.extend_from_slice(&available[..take]);
        reader.consume(take);
        if newline.is_some() {
            return Ok(FfgrepFallbackLine::Line { bytes, bytes_read });
        }
    }
}

fn ffgrep_rg_success(
    timed_out: bool,
    stdout_reader_timed_out: bool,
    stderr_reader_timed_out: bool,
    cleanup_warning: Option<&str>,
    status_success: bool,
    status_code: Option<i32>,
    intentional_local_truncation: bool,
) -> bool {
    !timed_out
        && !stdout_reader_timed_out
        && !stderr_reader_timed_out
        && cleanup_warning.is_none()
        && (status_success || status_code == Some(1) || intentional_local_truncation)
}

fn push_ffgrep_match(
    matches: &mut Vec<String>,
    cwd: &Path,
    file: &Path,
    line_no: usize,
    line: &str,
) {
    matches.push(format!(
        "{}:{}:{}",
        file.strip_prefix(cwd).unwrap_or(file).display(),
        line_no,
        line
    ));
}

#[cfg(test)]
mod tests {
    use super::ffgrep_rg_success;

    #[test]
    fn rg_cleanup_warning_fails_even_when_local_truncation_intentional() {
        let success = ffgrep_rg_success(
            false,
            false,
            false,
            Some(
                "process cleanup incomplete: process group still present after cleanup grace period",
            ),
            false,
            None,
            true,
        );

        assert!(!success);
    }
}
