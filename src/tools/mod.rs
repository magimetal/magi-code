use crate::{output::ToolDispatchContext, persistence::atomic_write};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    collections::VecDeque,
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
use std::os::unix::process::CommandExt;
use walkdir::WalkDir;

mod args;
mod capability;
mod process;

use args::{
    BashArgs, EditArgs, FfgrepArgs, FfgrepFallbackLimits, ParallelSubagentsArgs, ReadArgs,
    WriteArgs, DEFAULT_FFGREP_FALLBACK_LIMITS,
};
pub use capability::{mvp_tool_definitions_json, ToolCapability};
use process::{read_bounded_pipe, terminate_child_tree};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolResult {
    pub tool_name: String,
    pub success: bool,
    pub content: String,
    pub metadata: Value,
}

#[derive(Clone)]
pub struct ToolRuntime {
    cwd: PathBuf,
    cwd_canonical: PathBuf,
    mutation_locks: Arc<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>>,
    parallel_subagents: Option<Arc<dyn Fn(Value, ToolDispatchContext) -> ToolResult + Send + Sync>>,
}

impl std::fmt::Debug for ToolRuntime {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ToolRuntime")
            .field("cwd", &self.cwd)
            .field("cwd_canonical", &self.cwd_canonical)
            .field("has_parallel_subagents", &self.parallel_subagents.is_some())
            .finish_non_exhaustive()
    }
}

impl ToolRuntime {
    pub fn new(cwd: impl Into<PathBuf>) -> anyhow::Result<Self> {
        let cwd = cwd.into();
        let cwd_canonical = cwd.canonicalize()?;
        Ok(Self {
            cwd: cwd_canonical.clone(),
            cwd_canonical,
            mutation_locks: Arc::new(Mutex::new(HashMap::new())),
            parallel_subagents: None,
        })
    }

    pub fn with_parallel_subagents(
        mut self,
        runner: impl Fn(Value, ToolDispatchContext) -> ToolResult + Send + Sync + 'static,
    ) -> Self {
        self.parallel_subagents = Some(Arc::new(runner));
        self
    }

    pub fn clone_for_cwd_with_subagent_depth(
        &self,
        cwd: &Path,
        _depth: usize,
    ) -> anyhow::Result<Self> {
        let cwd_canonical = cwd.canonicalize()?;
        Ok(Self {
            cwd: cwd_canonical.clone(),
            cwd_canonical,
            mutation_locks: Arc::clone(&self.mutation_locks),
            parallel_subagents: None,
        })
    }

    // Public compatibility helper; production dispatch adds output context explicitly.
    #[allow(dead_code)]
    pub fn dispatch(&self, name: &str, arguments: Value) -> ToolResult {
        self.dispatch_with_context(name, arguments, ToolDispatchContext::new(None, None))
    }

    pub(crate) fn dispatch_with_context(
        &self,
        name: &str,
        arguments: Value,
        context: ToolDispatchContext,
    ) -> ToolResult {
        match self.dispatch_inner(name, arguments, context) {
            Ok(result) => result,
            Err(error) => ToolResult {
                tool_name: name.to_string(),
                success: false,
                content: error.to_string(),
                metadata: json!({}),
            },
        }
    }

    fn dispatch_inner(
        &self,
        name: &str,
        arguments: Value,
        context: ToolDispatchContext,
    ) -> anyhow::Result<ToolResult> {
        let tool = ToolCapability::from_dispatch_name(name)
            .ok_or_else(|| anyhow::anyhow!("unknown tool '{name}'"))?;
        match tool {
            ToolCapability::Read => {
                self.read(serde_json::from_value::<ReadArgs>(arguments)?.validate()?)
            }
            ToolCapability::Bash => self.bash(serde_json::from_value(arguments)?),
            ToolCapability::Edit => self.edit(serde_json::from_value(arguments)?),
            ToolCapability::Write => self.write_file(serde_json::from_value(arguments)?),
            ToolCapability::Ffgrep => {
                self.ffgrep(serde_json::from_value::<FfgrepArgs>(arguments)?.validate()?)
            }
            ToolCapability::ParallelSubagents => {
                let tool_args: ParallelSubagentsArgs = serde_json::from_value(arguments)?;
                let runtime_args = crate::subagents::ParallelSubagentsArgs::try_from(tool_args)?;
                let arguments = serde_json::to_value(runtime_args)?;
                self.parallel_subagents
                    .as_ref()
                    .map(|runner| runner(arguments, context))
                    .ok_or_else(|| anyhow::anyhow!("parallel_subagents runtime is not configured"))
            }
        }
    }

    fn resolve_existing(&self, path: &str) -> anyhow::Result<PathBuf> {
        let candidate = self.join_user_path(path);
        let canonical = candidate.canonicalize()?;
        self.ensure_inside(&canonical)?;
        Ok(canonical)
    }

    fn resolve_for_write(&self, path: &str) -> anyhow::Result<PathBuf> {
        let candidate = self.join_user_path(path);
        if fs::symlink_metadata(&candidate).is_ok() {
            let canonical = candidate.canonicalize()?;
            self.ensure_inside(&canonical)?;
            return Ok(canonical);
        }

        let normalized = lexical_normalize(&candidate);
        if !normalized.starts_with(&self.cwd_canonical) {
            anyhow::bail!(
                "path '{}' escapes cwd '{}'",
                normalized.display(),
                self.cwd_canonical.display()
            );
        }

        let parent = normalized
            .parent()
            .ok_or_else(|| anyhow::anyhow!("path has no parent"))?;
        let existing_parent = nearest_existing_ancestor(parent)?;
        let parent_canonical = existing_parent.canonicalize()?;
        self.ensure_inside(&parent_canonical)?;
        Ok(normalized)
    }

    fn join_user_path(&self, path: &str) -> PathBuf {
        let path = PathBuf::from(path);
        if path.is_absolute() {
            path
        } else {
            self.cwd.join(path)
        }
    }

    fn ensure_inside(&self, canonical: &Path) -> anyhow::Result<()> {
        if !canonical.starts_with(&self.cwd_canonical) {
            anyhow::bail!(
                "path '{}' escapes cwd '{}'",
                canonical.display(),
                self.cwd_canonical.display()
            );
        }
        Ok(())
    }

    fn file_lock(&self, path: &Path) -> anyhow::Result<Arc<Mutex<()>>> {
        let key = path
            .canonicalize()
            .unwrap_or_else(|_| lexical_normalize(path));
        let mut locks = self
            .mutation_locks
            .lock()
            .map_err(|_| anyhow::anyhow!("tool mutation lock registry mutex poisoned"))?;
        Ok(locks
            .entry(key)
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone())
    }

    fn read(&self, args: ReadArgs) -> anyhow::Result<ToolResult> {
        let path = self.resolve_existing(&args.path)?;
        let text = fs::read_to_string(&path)?;
        let lines = text.lines().collect::<Vec<_>>();
        let offset = args.offset.unwrap_or(1);
        let start = offset.saturating_sub(1);
        let limit = args.limit.unwrap_or(2000);
        let selected = lines
            .iter()
            .skip(start)
            .take(limit)
            .copied()
            .collect::<Vec<_>>()
            .join("\n");
        let truncated = start + limit < lines.len();
        Ok(ToolResult {
            tool_name: "read".to_string(),
            success: true,
            content: selected,
            metadata: json!({"path": path, "offset": offset, "limit": limit, "truncated": truncated, "total_lines": lines.len()}),
        })
    }

    fn bash(&self, args: BashArgs) -> anyhow::Result<ToolResult> {
        args.validate()?;
        let command = args
            .effective_command()
            .expect("validated command")
            .to_string();
        self.preflight_bash_cwd_scope(&command)?;
        let timeout = Duration::from_secs(args.timeout.unwrap_or(30));
        let mut command_builder = Command::new("/bin/bash");
        command_builder
            .arg("-lc")
            .arg(&command)
            .current_dir(&self.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            // Put bash in a new process group so timeout cleanup can signal descendants
            // launched by this shell without touching unrelated process groups.
            command_builder.process_group(0);
        }
        let mut child = command_builder.spawn()?;
        let start = Instant::now();
        let timed_out = loop {
            if child.try_wait()?.is_some() {
                break false;
            }
            if start.elapsed() >= timeout {
                terminate_child_tree(&mut child)?;
                break true;
            }
            thread::sleep(Duration::from_millis(20));
        };
        let output = child.wait_with_output()?;
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        let exit_code = if timed_out {
            None
        } else {
            output.status.code()
        };
        Ok(ToolResult {
            tool_name: "bash".to_string(),
            success: output.status.success() && !timed_out,
            content: format!("stdout:\n{stdout}\nstderr:\n{stderr}"),
            metadata: json!({"exit_code": exit_code, "timed_out": timed_out, "stdout": stdout, "stderr": stderr}),
        })
    }

    fn write_file(&self, args: WriteArgs) -> anyhow::Result<ToolResult> {
        let path = self.resolve_for_write(&args.path)?;
        let lock = self.file_lock(&path)?;
        let _guard = lock
            .lock()
            .map_err(|_| anyhow::anyhow!("file mutation lock poisoned for '{}'", path.display()))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        atomic_write(&path, args.content.as_bytes())?;
        Ok(ToolResult {
            tool_name: "write".to_string(),
            success: true,
            content: format!("wrote {} bytes", args.content.len()),
            metadata: json!({"path": path, "bytes": args.content.len()}),
        })
    }

    fn edit(&self, args: EditArgs) -> anyhow::Result<ToolResult> {
        if args.edits.is_empty() {
            anyhow::bail!("edits must not be empty");
        }
        let path = self.resolve_existing(&args.path)?;
        let lock = self.file_lock(&path)?;
        let _guard = lock
            .lock()
            .map_err(|_| anyhow::anyhow!("file mutation lock poisoned for '{}'", path.display()))?;
        let original = fs::read_to_string(&path)?;
        let mut ranges = Vec::new();
        for (index, edit) in args.edits.iter().enumerate() {
            if edit.old_text.is_empty() {
                anyhow::bail!("edit {index} old_text must not be empty");
            }
            let matches = original.match_indices(&edit.old_text).collect::<Vec<_>>();
            if matches.is_empty() {
                anyhow::bail!("edit {index} old_text not found");
            }
            if matches.len() > 1 {
                anyhow::bail!(
                    "edit {index} old_text is ambiguous ({} matches)",
                    matches.len()
                );
            }
            let start = matches[0].0;
            let end = start + edit.old_text.len();
            ranges.push((start, end, index));
        }
        ranges.sort_by_key(|range| range.0);
        for pair in ranges.windows(2) {
            if pair[0].1 > pair[1].0 {
                anyhow::bail!("edits {} and {} overlap", pair[0].2, pair[1].2);
            }
        }
        let mut next = String::with_capacity(original.len());
        let mut cursor = 0;
        for (start, end, index) in ranges {
            next.push_str(&original[cursor..start]);
            next.push_str(&args.edits[index].new_text);
            cursor = end;
        }
        next.push_str(&original[cursor..]);
        atomic_write(&path, next.as_bytes())?;
        Ok(ToolResult {
            tool_name: "edit".to_string(),
            success: true,
            content: format!("applied {} edits", args.edits.len()),
            metadata: json!({"path": path, "edits": args.edits.len()}),
        })
    }

    fn preflight_bash_cwd_scope(&self, command: &str) -> anyhow::Result<()> {
        // Conservative MVP preflight, not a complete shell sandbox. Deny shell expansion
        // and path escape forms before execution until an OS-level sandbox is available.
        if let Some(denied) = command
            .chars()
            .find(|ch| matches!(ch, '$' | '~' | '`' | '{' | '}'))
        {
            anyhow::bail!(
                "bash command rejected by cwd-scope preflight: denied shell expansion character '{denied}'"
            );
        }

        for token in shell_like_tokens(command) {
            if token == "cd" {
                anyhow::bail!("bash command rejected by cwd-scope preflight: unsafe cd target");
            }
            if let Some(target) = token.strip_prefix("cd ") {
                if target != "." {
                    anyhow::bail!("bash command rejected by cwd-scope preflight: unsafe cd target");
                }
            }

            for word in token.split_whitespace() {
                if word == ".."
                    || word.starts_with("../")
                    || word.contains("/../")
                    || word.ends_with("/..")
                {
                    anyhow::bail!(
                        "bash command rejected by cwd-scope preflight: parent-directory path component"
                    );
                }
                if word.starts_with('/') {
                    anyhow::bail!("bash command rejected by cwd-scope preflight: absolute path");
                }
            }
        }
        Ok(())
    }

    fn ffgrep(&self, args: FfgrepArgs) -> anyhow::Result<ToolResult> {
        let path_arg = args.path.unwrap_or_else(|| ".".to_string());
        let path = self.resolve_existing(&path_arg)?;
        if let Some(result) = self.ffgrep_rg(&args.pattern, &path, args.limit, args.context)? {
            return Ok(result);
        }
        self.ffgrep_fallback(
            &args.pattern,
            &path,
            args.limit.unwrap_or(100),
            args.context.unwrap_or(0),
        )
    }

    fn ffgrep_rg(
        &self,
        pattern: &str,
        path: &Path,
        limit: Option<usize>,
        context: Option<usize>,
    ) -> anyhow::Result<Option<ToolResult>> {
        self.ffgrep_rg_with_bin(pattern, path, limit, context, Path::new("rg"))
    }

    fn ffgrep_rg_with_bin(
        &self,
        pattern: &str,
        path: &Path,
        limit: Option<usize>,
        context: Option<usize>,
        rg_bin: &Path,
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
        let stdout_handle = thread::spawn(move || {
            read_bounded_pipe(stdout, 64 * 1024, stdout_truncated_for_reader)
        });
        let stderr_truncated = Arc::new(AtomicBool::new(false));
        let stderr_truncated_for_reader = Arc::clone(&stderr_truncated);
        let stderr_handle = thread::spawn(move || {
            read_bounded_pipe(stderr, 16 * 1024, stderr_truncated_for_reader)
        });
        let timeout = Duration::from_secs(5);
        let start = Instant::now();
        let mut timed_out = false;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if stdout_truncated.load(Ordering::Relaxed) {
                // Performance-sensitive: bounded output plus termination avoids rg stalls; change only with a proven faster equivalent.
                terminate_child_tree(&mut child)?;
                break child.wait()?;
            }
            if start.elapsed() >= timeout {
                timed_out = true;
                terminate_child_tree(&mut child)?;
                break child.wait()?;
            }
            thread::sleep(Duration::from_millis(20));
        };
        let stdout = stdout_handle.join().unwrap_or_default();
        let stderr = stderr_handle.join().unwrap_or_default();
        let requested_limit = limit.unwrap_or(100);
        let lines = stdout.lines().take(requested_limit).collect::<Vec<_>>();
        let returned_lines = lines.len();
        let content = lines.join("\n");
        let locally_truncated = stdout_truncated.load(Ordering::Relaxed);
        let truncated = stdout.lines().count() > returned_lines || locally_truncated;
        let intentional_local_truncation = locally_truncated && returned_lines > 0;
        Ok(Some(ToolResult {
            tool_name: "ffgrep".to_string(),
            success: !timed_out
                && (status.success() || status.code() == Some(1) || intentional_local_truncation),
            content,
            metadata: json!({"engine": "rg", "exit_code": status.code(), "matches_returned": returned_lines, "truncated": truncated, "timed_out": timed_out, "stderr": stderr}),
        }))
    }

    fn ffgrep_fallback(
        &self,
        pattern: &str,
        path: &Path,
        limit: usize,
        context: usize,
    ) -> anyhow::Result<ToolResult> {
        self.ffgrep_fallback_with_limits(
            pattern,
            path,
            limit,
            context,
            DEFAULT_FFGREP_FALLBACK_LIMITS,
        )
    }

    fn ffgrep_fallback_with_limits(
        &self,
        pattern: &str,
        path: &Path,
        limit: usize,
        context: usize,
        limits: FfgrepFallbackLimits,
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
            tool_name: "ffgrep".to_string(),
            success: !scan.timed_out,
            content: scan.matches.join("\n"),
            metadata: json!({
                "engine": "rust",
                "matches_returned": scan.matches.len(),
                "truncated": scan.truncated,
                "timed_out": scan.timed_out,
                "files_scanned": scan.files_scanned,
                "bytes_scanned": scan.bytes_scanned,
                "limit_reason": scan.limit_reason,
            }),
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
}

fn process_ffgrep_fallback_file(
    request: FfgrepFallbackFileRequest<'_>,
    scan: &mut FfgrepFallbackScan,
) -> anyhow::Result<()> {
    if scan.truncated || scan.timed_out {
        return Ok(());
    }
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
    for (index, line) in BufReader::new(handle).lines().enumerate() {
        if request.start.elapsed() >= request.limits.max_elapsed {
            scan.timed_out = true;
            scan.truncated = true;
            scan.limit_reason = Some("elapsed");
            return Ok(());
        }
        let Ok(line) = line else {
            scan.matches.truncate(file_start);
            return Ok(());
        };
        scan.bytes_scanned = scan.bytes_scanned.saturating_add(line.len() as u64 + 1);
        if scan.bytes_scanned > request.limits.max_bytes {
            scan.truncated = true;
            scan.limit_reason = Some("bytes");
            return Ok(());
        }
        if line.contains('\0') {
            scan.matches.truncate(file_start);
            return Ok(());
        }
        let line_no = index + 1;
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

fn nearest_existing_ancestor(path: &Path) -> anyhow::Result<PathBuf> {
    let mut cursor = path;
    loop {
        if cursor.exists() {
            return Ok(cursor.to_path_buf());
        }
        cursor = cursor
            .parent()
            .ok_or_else(|| anyhow::anyhow!("no existing ancestor for '{}'", path.display()))?;
    }
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

fn shell_like_tokens(command: &str) -> Vec<String> {
    command
        .split([';', '|', '&', '<', '>', '(', ')', '`'])
        .map(|token| token.trim_matches(['\'', '"', ',', ' ', '\t']))
        .filter(|token| !token.is_empty())
        .map(ToString::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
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

    #[test]
    fn read_supports_offset_limit_and_rejects_escape() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "one\ntwo\nthree\nfour\n").unwrap();
        let result = runtime.dispatch("read", json!({"path":"a.txt","offset":2,"limit":2}));
        assert!(result.success);
        assert_eq!(result.content, "two\nthree");
        assert_eq!(result.metadata["truncated"], true);

        let escaped = runtime.dispatch("read", json!({"path":"../nope"}));
        assert!(!escaped.success);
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
        symlink(
            outside.path().join("target.txt"),
            temp.path().join("link.txt"),
        )
        .unwrap();

        let final_symlink =
            runtime.dispatch("write", json!({"path":"link.txt","content":"escaped"}));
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
        assert!(
            !runtime
                .dispatch(
                    "edit",
                    json!({"path":"a.txt","edits":[{"oldText":"abc","newText":"x"}]})
                )
                .success
        );
        assert!(
            !runtime
                .dispatch(
                    "edit",
                    json!({"path":"a.txt","edits":[{"oldText":"missing","newText":"x"}]})
                )
                .success
        );
        fs::write(temp.path().join("a.txt"), "abcdef").unwrap();
        assert!(!runtime.dispatch("edit", json!({"path":"a.txt","edits":[{"oldText":"abc","newText":"x"},{"oldText":"bcd","newText":"y"}]})).success);
    }

    #[test]
    fn bash_captures_stdout_stderr_and_exit_code() {
        let (_temp, runtime) = runtime();
        let result = runtime.dispatch("bash", json!({"command":"echo out; echo err >&2; exit 7"}));
        assert!(!result.success);
        assert_eq!(result.metadata["exit_code"], 7);
        assert!(result.metadata["stdout"].as_str().unwrap().contains("out"));
        assert!(result.metadata["stderr"].as_str().unwrap().contains("err"));
    }

    #[test]
    fn bash_argument_validation_accepts_command_and_cmd_alias() {
        let (_temp, runtime) = runtime();
        let command = runtime.dispatch("bash", json!({"command":"printf command"}));
        assert!(command.success, "{}", command.content);
        assert!(command.metadata["stdout"]
            .as_str()
            .unwrap()
            .contains("command"));

        let cmd = runtime.dispatch("bash", json!({"cmd":"printf cmd"}));
        assert!(cmd.success, "{}", cmd.content);
        assert!(cmd.metadata["stdout"].as_str().unwrap().contains("cmd"));

        let precedence = runtime.dispatch(
            "bash",
            json!({"command":"printf command", "cmd":"printf cmd"}),
        );
        assert!(precedence.success, "{}", precedence.content);
        assert_eq!(precedence.metadata["stdout"], "command");
    }

    #[test]
    fn bash_argument_validation_rejects_empty_command_and_invalid_timeout() {
        let (_temp, runtime) = runtime();
        let empty = runtime.dispatch("bash", json!({"command":"   "}));
        assert!(!empty.success);
        assert!(empty.content.contains("command must not be empty"));

        let empty_cmd = runtime.dispatch("bash", json!({"cmd":""}));
        assert!(!empty_cmd.success);
        assert!(empty_cmd.content.contains("command must not be empty"));

        for timeout in [0, 301] {
            let result = runtime.dispatch(
                "bash",
                json!({"command":"printf no-run", "timeout": timeout}),
            );
            assert!(!result.success, "accepted timeout {timeout}");
            assert!(result.content.contains("timeout must be between 1 and 300"));
        }
    }

    #[test]
    fn shell_alias_dispatches_to_bash_and_unknown_tool_reports_original_name() {
        let (_temp, runtime) = runtime();
        let result = runtime.dispatch("shell", json!({"command":"echo alias"}));
        assert!(result.success, "{}", result.content);
        assert_eq!(result.tool_name, "bash");
        assert!(result.metadata["stdout"]
            .as_str()
            .unwrap()
            .contains("alias"));

        let unknown = runtime.dispatch("nope", json!({}));
        assert!(!unknown.success);
        assert_eq!(unknown.tool_name, "nope");
        assert!(unknown.content.contains("unknown tool 'nope'"));
    }

    #[test]
    fn mvp_tool_specs_define_provider_order_and_bash_alias() {
        assert_eq!(
            capability::MVP_TOOL_CAPABILITIES
                .iter()
                .map(|tool| tool.canonical_name())
                .collect::<Vec<_>>(),
            vec![
                "read",
                "bash",
                "edit",
                "write",
                "ffgrep",
                "parallel_subagents"
            ]
        );
        assert_eq!(
            ToolCapability::from_dispatch_name("shell"),
            Some(ToolCapability::Bash)
        );
        assert_eq!(ToolCapability::from_dispatch_name("missing"), None);
        let definitions = mvp_tool_definitions_json();
        let definitions = definitions.as_array().unwrap();
        assert_eq!(definitions.len(), 6);
        assert!(!definitions
            .iter()
            .any(|definition| definition["name"] == "shell"));
        assert!(!definitions
            .iter()
            .any(|definition| definition["name"] == "cmd"));
        let bash = definitions
            .iter()
            .find(|definition| definition["name"] == "bash")
            .unwrap();
        assert!(bash["parameters"]["properties"].get("command").is_some());
        assert!(bash["parameters"]["properties"].get("timeout").is_some());
        assert!(bash["parameters"]["properties"].get("cmd").is_none());
        assert!(bash["parameters"].get("anyOf").is_none());
        assert_eq!(bash["parameters"]["required"], json!(["command"]));
        assert_eq!(bash["parameters"]["additionalProperties"], false);
    }

    #[test]
    fn parallel_subagents_schema_bounds_tasks_and_concurrency() {
        let definitions = mvp_tool_definitions_json();
        let parallel = definitions
            .as_array()
            .unwrap()
            .iter()
            .find(|definition| definition["name"] == "parallel_subagents")
            .unwrap();
        let tasks = &parallel["parameters"]["properties"]["tasks"];
        assert_eq!(tasks["minItems"], 1);
        assert_eq!(tasks["maxItems"], 10);
        assert_eq!(
            parallel["parameters"]["properties"]["concurrency"]["minimum"],
            1
        );
        assert_eq!(
            parallel["parameters"]["properties"]["concurrency"]["maximum"],
            4
        );
    }

    #[test]
    fn runtime_argument_validation_rejects_empty_tasks() {
        let (_temp, runtime) = runtime();
        let result = runtime.dispatch("parallel_subagents", json!({"tasks":[]}));
        assert!(!result.success);
        assert!(
            result.content.contains("at least one task"),
            "{}",
            result.content
        );
    }

    #[test]
    fn runtime_argument_validation_rejects_unknown_fields() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "alpha").unwrap();

        let read = runtime.dispatch("read", json!({"path":"a.txt", "unexpected": true}));
        assert!(!read.success);
        assert!(read.content.contains("unknown field"), "{}", read.content);

        let bash = runtime.dispatch(
            "bash",
            json!({"command":"printf no-run", "unexpected": true}),
        );
        assert!(!bash.success);
        assert!(bash.content.contains("unknown field"), "{}", bash.content);

        let edit = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","edits":[{"oldText":"alpha","newText":"beta","unexpected":true}]}),
        );
        assert!(!edit.success);
        assert!(edit.content.contains("unknown field"), "{}", edit.content);

        let parallel = runtime.dispatch(
            "parallel_subagents",
            json!({"tasks":[{"intent":"inspect","unexpected":true}],"concurrency":1}),
        );
        assert!(!parallel.success);
        assert!(
            parallel.content.contains("unknown field"),
            "{}",
            parallel.content
        );
    }

    #[test]
    fn bash_rejects_obvious_cwd_escape_constructs_before_execution() {
        let (temp, runtime) = runtime();
        let outside = temp
            .path()
            .parent()
            .unwrap()
            .join("magi-code-outside-marker");
        let _ = fs::remove_file(&outside);

        for command in [
            "pwd > ../magi-code-outside-marker",
            "cat ../magi-code-outside-marker",
            "cd .. && pwd",
            "cat /etc/passwd",
            "echo escaped > /tmp/magi-code-outside-marker",
            "cd $HOME && pwd",
            "echo escaped > $HOME/magi-code-outside-marker",
            "cd ${HOME} && pwd",
            "echo $(pwd)",
            "echo `pwd`",
            "echo ~",
            "echo {a,b}",
            "cd subdir && pwd",
        ] {
            let result = runtime.dispatch("bash", json!({"command": command}));
            assert!(!result.success, "accepted unsafe command: {command}");
            assert!(
                result.content.contains("cwd-scope preflight"),
                "unexpected error for {command}: {}",
                result.content
            );
        }
        assert!(!outside.exists());
    }

    #[cfg(unix)]
    #[test]
    fn bash_timeout_terminates_process_tree() {
        let (temp, runtime) = runtime();
        let marker = temp.path().join("late-marker");
        let result = runtime.dispatch(
            "bash",
            json!({"command":"(sleep 2; printf late > late-marker) & sleep 5", "timeout":1}),
        );
        assert!(!result.success);
        assert_eq!(result.metadata["timed_out"], true);
        thread::sleep(Duration::from_millis(1500));
        assert!(
            !marker.exists(),
            "descendant survived timeout and wrote marker"
        );
    }

    #[test]
    fn bash_allows_safe_relative_commands() {
        let (temp, runtime) = runtime();
        let result = runtime.dispatch(
            "bash",
            json!({"command":"mkdir -p dir && printf ok > dir/file.txt && cat dir/file.txt"}),
        );
        assert!(result.success, "{}", result.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("dir/file.txt")).unwrap(),
            "ok"
        );
        assert!(result.metadata["stdout"].as_str().unwrap().contains("ok"));

        let cd_current = runtime.dispatch("bash", json!({"command":"cd . && pwd"}));
        assert!(cd_current.success, "{}", cd_current.content);
    }

    #[cfg(unix)]
    #[test]
    fn ffgrep_rg_with_fake_binary_bounds_high_output_as_successful_truncation() {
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
            .ffgrep_rg_with_bin("match", temp.path(), Some(5), None, &fake)
            .unwrap()
            .unwrap();
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(result.success, "{}", result.content);
        assert_eq!(result.content.lines().count(), 5);
        assert_eq!(result.metadata["matches_returned"], 5);
        assert_eq!(result.metadata["truncated"], true);
        assert_eq!(result.metadata["timed_out"], false);
    }

    #[cfg(unix)]
    #[test]
    fn ffgrep_rg_with_fake_binary_times_out() {
        let (temp, runtime) = runtime();
        let fake = temp.path().join("fake-rg-sleep");
        fs::write(&fake, "#!/bin/sh\necho file:1:match\nsleep 10\n").unwrap();
        make_executable(&fake);
        let result = runtime
            .ffgrep_rg_with_bin("match", temp.path(), Some(10), None, &fake)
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
            .ffgrep_fallback("match", temp.path(), 10, 1)
            .unwrap();
        assert!(result.content.contains("a.txt:1:one"));
        assert!(result.content.contains("a.txt:2:match"));
        assert!(result.content.contains("a.txt:3:three"));
    }

    #[test]
    fn ffgrep_fallback_stops_at_limit_without_scanning_all_matches() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), b"match\nmatch\n\0later match\n").unwrap();
        let result = runtime.ffgrep_fallback("match", temp.path(), 2, 0).unwrap();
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
                },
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
                },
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
                },
            )
            .unwrap();
        assert!(!elapsed_bound.success);
        assert_eq!(elapsed_bound.metadata["truncated"], true);
        assert_eq!(elapsed_bound.metadata["timed_out"], true);
        assert_eq!(elapsed_bound.metadata["limit_reason"], "elapsed");
    }

    #[test]
    fn ffgrep_fallback_skips_binary_and_unreadable_files() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("bin.dat"), b"early match\n\0hidden").unwrap();
        fs::write(temp.path().join("a.txt"), "visible match\n").unwrap();
        let result = runtime
            .ffgrep_fallback("match", temp.path(), 10, 0)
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
}
