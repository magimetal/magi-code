use crate::{
    output::redact_sensitive_text,
    tui::state::{GitChangedFile, GitPaneStatus, RenderedGitDiff},
};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::{
    fs::{File, Metadata},
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const GIT_TIMEOUT: Duration = Duration::from_millis(1500);
const STATUS_OUTPUT_CAP: usize = 256 * 1024;
const DIFF_OUTPUT_CAP: usize = 512 * 1024;
const READ_CHUNK_SIZE: usize = 8 * 1024;
const WAIT_POLL_INTERVAL: Duration = Duration::from_millis(10);
#[cfg(unix)]
const KILL_GROUP_GRACE: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GitRefreshReason {
    StatusOnly,
    StatusAndSelectedDiff,
    SelectedDiffOnly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitStatusUpdate {
    pub(crate) status: GitPaneStatus,
    pub(crate) rows: Vec<GitChangedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GitCommandSpec {
    program: &'static str,
    args: Vec<String>,
}

impl GitCommandSpec {
    fn new(args: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            program: "git",
            args: args.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BoundedCommandOutput {
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
    stdout_truncated: bool,
    stderr_truncated: bool,
    timed_out: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CappedRead {
    bytes: Vec<u8>,
    truncated: bool,
}

pub(crate) fn collect_status(cwd: &Path) -> GitStatusUpdate {
    match run_git_command(cwd, status_command(), STATUS_OUTPUT_CAP) {
        Ok(output) if output.timed_out => GitStatusUpdate {
            status: GitPaneStatus::Message(command_message("Git status timed out", &output)),
            rows: Vec::new(),
        },
        Ok(output) if output.exit_code == Some(0) => {
            let rows = parse_porcelain_status(&output.stdout);
            if rows.is_empty() {
                GitStatusUpdate {
                    status: GitPaneStatus::Clean,
                    rows,
                }
            } else {
                GitStatusUpdate {
                    status: GitPaneStatus::Ready,
                    rows,
                }
            }
        }
        Ok(output) => GitStatusUpdate {
            status: GitPaneStatus::Message(status_error_message(&output)),
            rows: Vec::new(),
        },
        Err(error) => GitStatusUpdate {
            status: GitPaneStatus::Message(redact_sensitive_text(&format!(
                "Git status failed: {error}"
            ))),
            rows: Vec::new(),
        },
    }
}

pub(crate) fn collect_diff(cwd: &Path, row: &GitChangedFile) -> String {
    if row.untracked {
        return untracked_file_contents(cwd, row);
    }

    let mut sections = Vec::new();
    if row.staged {
        sections.push(diff_section(
            cwd,
            "Staged diff",
            diff_command(&row.path, DiffKind::Staged),
        ));
    }
    if row.unstaged {
        sections.push(diff_section(
            cwd,
            "Unstaged diff",
            diff_command(&row.path, DiffKind::Unstaged),
        ));
    }

    let combined = sections
        .into_iter()
        .filter(|section| !section.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    if combined.trim().is_empty() {
        redact_sensitive_text("No diff for selected file.")
    } else {
        redact_sensitive_text(&combined)
    }
}

pub(crate) fn collect_rendered_diff(cwd: &Path, row: &GitChangedFile) -> RenderedGitDiff {
    RenderedGitDiff::from_text(collect_diff(cwd, row))
}

pub(crate) fn parse_porcelain_status(input: &str) -> Vec<GitChangedFile> {
    let mut rows = Vec::new();
    let mut fields = input.split('\0').filter(|field| !field.is_empty());
    while let Some(field) = fields.next() {
        if let Some(row) = parse_porcelain_field(field, &mut fields) {
            rows.push(row);
        }
    }
    rows
}

fn parse_porcelain_field<'a>(
    field: &'a str,
    fields: &mut impl Iterator<Item = &'a str>,
) -> Option<GitChangedFile> {
    if field.len() < 4 {
        return None;
    }
    let mut chars = field.chars();
    let x = chars.next()?;
    let y = chars.next()?;
    if chars.next()? != ' ' {
        return None;
    }
    let path = chars.as_str();
    if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
        let _source_path = fields.next()?;
    }
    let untracked = x == '?' && y == '?';
    let staged = !untracked && x != ' ';
    let unstaged = !untracked && y != ' ';
    let status = if untracked {
        "??".to_string()
    } else {
        [x, y].into_iter().filter(|ch| *ch != ' ').collect()
    };
    Some(GitChangedFile {
        status: redact_sensitive_text(&status),
        path: redact_sensitive_text(path),
        staged,
        unstaged,
        untracked,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffKind {
    Staged,
    Unstaged,
}

fn status_command() -> GitCommandSpec {
    GitCommandSpec::new([
        "--no-pager",
        "-c",
        "core.quotepath=false",
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=normal",
    ])
}

fn diff_command(path: &str, kind: DiffKind) -> GitCommandSpec {
    let mut args = vec![
        "--no-pager".to_string(),
        "-c".to_string(),
        "core.quotepath=false".to_string(),
        "diff".to_string(),
        "--no-ext-diff".to_string(),
    ];
    if kind == DiffKind::Staged {
        args.push("--cached".to_string());
    }
    args.push("--".to_string());
    args.push(path.to_string());
    GitCommandSpec::new(args)
}

fn untracked_file_contents(cwd: &Path, row: &GitChangedFile) -> String {
    let path = cwd.join(&row.path);
    let (path, metadata) = match safe_untracked_preview_path(cwd, &path) {
        Ok(value) => value,
        Err(error) => {
            return redact_sensitive_text(&format!("Untracked file read failed: {error}"));
        }
    };
    if metadata.len() > DIFF_OUTPUT_CAP as u64 {
        return redact_sensitive_text(&format!(
            "Untracked file is {} bytes; preview limit is {DIFF_OUTPUT_CAP} bytes",
            metadata.len()
        ));
    }
    match read_untracked_preview(&path) {
        Ok((bytes, truncated)) => {
            let mut text = redact_sensitive_text(&String::from_utf8_lossy(&bytes));
            if truncated {
                text = output_with_truncation(&text, true);
            }
            text
        }
        Err(error) => redact_sensitive_text(&format!("Untracked file read failed: {error}")),
    }
}

fn safe_untracked_preview_path(cwd: &Path, path: &Path) -> std::io::Result<(PathBuf, Metadata)> {
    let metadata = std::fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "untracked symlink previews are not allowed",
        ));
    }

    let cwd = cwd.canonicalize()?;
    let path = path.canonicalize()?;
    if !path.starts_with(&cwd) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "untracked file preview path escapes repository",
        ));
    }

    Ok((path, metadata))
}

fn read_untracked_preview(path: &Path) -> std::io::Result<(Vec<u8>, bool)> {
    let mut reader = File::open(path)?.take(DIFF_OUTPUT_CAP as u64 + 1);
    let mut bytes = Vec::with_capacity(DIFF_OUTPUT_CAP.min(READ_CHUNK_SIZE));
    reader.read_to_end(&mut bytes)?;
    let truncated = bytes.len() > DIFF_OUTPUT_CAP;
    if truncated {
        bytes.truncate(DIFF_OUTPUT_CAP);
    }
    Ok((bytes, truncated))
}

fn diff_section(cwd: &Path, title: &str, spec: GitCommandSpec) -> String {
    match run_git_command(cwd, spec, DIFF_OUTPUT_CAP) {
        Ok(output) if output.timed_out => command_message(&format!("{title} timed out"), &output),
        Ok(output) if output.exit_code == Some(0) => {
            let body = output_with_truncation(&output.stdout, output.stdout_truncated);
            if body.trim().is_empty() {
                format!("{title}\nNo diff content.")
            } else {
                format!("{title}\n{body}")
            }
        }
        Ok(output) => command_message(&format!("{title} failed"), &output),
        Err(error) => redact_sensitive_text(&format!("{title} failed: {error}")),
    }
}

fn status_error_message(output: &BoundedCommandOutput) -> String {
    let stderr_lower = output.stderr.to_ascii_lowercase();
    if stderr_lower.contains("not a git repository") {
        return "Not a Git repository".to_string();
    }
    command_message("Git status failed", output)
}

fn command_message(prefix: &str, output: &BoundedCommandOutput) -> String {
    let mut message = String::from(prefix);
    if let Some(code) = output.exit_code {
        message.push_str(&format!(" (exit {code})"));
    }
    let stderr = output_with_truncation(&output.stderr, output.stderr_truncated);
    if !stderr.trim().is_empty() {
        message.push_str(": ");
        message.push_str(stderr.trim());
    }
    redact_sensitive_text(&message)
}

fn output_with_truncation(text: &str, truncated: bool) -> String {
    if truncated {
        format!("{text}\n[output truncated]")
    } else {
        text.to_string()
    }
}

fn run_git_command(
    cwd: &Path,
    spec: GitCommandSpec,
    stdout_cap: usize,
) -> std::io::Result<BoundedCommandOutput> {
    let mut command = Command::new(spec.program);
    command
        .args(&spec.args)
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "cat")
        .env("PAGER", "cat")
        .env_remove("GIT_EXTERNAL_DIFF")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    run_bounded_command(command, GIT_TIMEOUT, stdout_cap, stdout_cap)
}

fn run_bounded_command(
    mut command: Command,
    timeout: Duration,
    stdout_cap: usize,
    stderr_cap: usize,
) -> std::io::Result<BoundedCommandOutput> {
    configure_child_cleanup(&mut command);
    let mut child = command.spawn()?;
    let stdout = child.stdout.take().expect("stdout piped");
    let stderr = child.stderr.take().expect("stderr piped");
    let stdout_reader = thread::spawn(move || drain_capped(stdout, stdout_cap));
    let stderr_reader = thread::spawn(move || drain_capped(stderr, stderr_cap));

    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            timed_out = true;
            terminate_child_tree(&mut child)?;
            break child.wait()?;
        }
        thread::sleep(WAIT_POLL_INTERVAL);
    };

    let stdout = join_reader(stdout_reader)?;
    let stderr = join_reader(stderr_reader)?;
    Ok(BoundedCommandOutput {
        exit_code: status.code(),
        stdout: redact_sensitive_text(&String::from_utf8_lossy(&stdout.bytes)),
        stderr: redact_sensitive_text(&String::from_utf8_lossy(&stderr.bytes)),
        stdout_truncated: stdout.truncated,
        stderr_truncated: stderr.truncated,
        timed_out,
    })
}

#[cfg(unix)]
fn configure_child_cleanup(command: &mut Command) {
    command.process_group(0);
}

#[cfg(not(unix))]
fn configure_child_cleanup(_command: &mut Command) {}

#[cfg(unix)]
fn terminate_child_tree(child: &mut std::process::Child) -> std::io::Result<()> {
    let child_pid = child.id();
    let process_group_id = match child_process_group_id(child_pid) {
        Ok(process_group_id) => process_group_id,
        Err(error) => {
            child.kill()?;
            return Err(error);
        }
    };
    if process_group_id != child_pid {
        child.kill()?;
        return Ok(());
    }
    let pgid = child_pid.to_string();
    let term_status = Command::new("/bin/kill")
        .args(["-TERM", "--", &format!("-{pgid}")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if !term_status.success() {
        child.kill()?;
        return Err(std::io::Error::other(format!(
            "failed to terminate git process group {pgid}: {term_status}"
        )));
    }
    let grace_deadline = Instant::now() + KILL_GROUP_GRACE;
    while Instant::now() < grace_deadline {
        if child.try_wait()?.is_some() {
            return Ok(());
        }
        thread::sleep(WAIT_POLL_INTERVAL);
    }
    let kill_status = Command::new("/bin/kill")
        .args(["-KILL", "--", &format!("-{pgid}")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if !kill_status.success() {
        child.kill()?;
        return Err(std::io::Error::other(format!(
            "failed to kill git process group {pgid}: {kill_status}"
        )));
    }
    if child.try_wait()?.is_none() {
        child.kill()?;
    }
    Ok(())
}

#[cfg(unix)]
fn child_process_group_id(pid: u32) -> std::io::Result<u32> {
    let output = Command::new("/bin/ps")
        .args(["-o", "pgid=", "-p", &pid.to_string()])
        .output()?;
    if !output.status.success() {
        return Err(std::io::Error::other(format!(
            "failed to inspect git process group for pid {pid}: {}",
            output.status
        )));
    }
    let pgid = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u32>()
        .map_err(|error| std::io::Error::other(format!("invalid process group id: {error}")))?;
    Ok(pgid)
}

#[cfg(not(unix))]
fn terminate_child_tree(child: &mut std::process::Child) -> std::io::Result<()> {
    child.kill()
}

fn drain_capped(mut reader: impl Read, cap: usize) -> std::io::Result<CappedRead> {
    let mut bytes = Vec::with_capacity(cap.min(READ_CHUNK_SIZE));
    let mut buffer = [0_u8; READ_CHUNK_SIZE];
    let mut truncated = false;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        let remaining = cap.saturating_sub(bytes.len());
        if remaining > 0 {
            let keep = read.min(remaining);
            bytes.extend_from_slice(&buffer[..keep]);
            if keep < read {
                truncated = true;
            }
        } else {
            truncated = true;
        }
    }
    Ok(CappedRead { bytes, truncated })
}

fn join_reader(
    handle: thread::JoinHandle<std::io::Result<CappedRead>>,
) -> std::io::Result<CappedRead> {
    handle
        .join()
        .map_err(|_| std::io::Error::other("reader thread panicked"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::plain_projection;
    use std::{fs, os::unix::fs::PermissionsExt};
    use tempfile::TempDir;

    #[test]
    fn parse_porcelain_status_rows() {
        let rows = parse_porcelain_status(
            " M src/lib.rs\0A  staged.txt\0?? new file.txt\0R  new name.txt\0old name.txt\0",
        );
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].path, "src/lib.rs");
        assert!(rows[0].unstaged);
        assert_eq!(rows[1].status, "A");
        assert!(rows[1].staged);
        assert_eq!(rows[2].path, "new file.txt");
        assert!(rows[2].untracked);
        assert_eq!(rows[3].path, "new name.txt");
    }

    #[test]
    fn parse_porcelain_status_preserves_paths_with_spaces() {
        let rows = parse_porcelain_status(" M dir/file with spaces.txt\0");
        assert_eq!(rows[0].path, "dir/file with spaces.txt");
        assert!(rows[0].unstaged);
    }

    #[test]
    fn parse_porcelain_status_preserves_special_characters_with_z_format() {
        let rows = parse_porcelain_status("?? weird -> name\nwith tab\tand quote \".txt\0");

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, "weird -> name\nwith tab\tand quote \".txt");
        assert!(rows[0].untracked);
    }

    #[test]
    fn status_command_uses_z_porcelain_output() {
        let command = status_command();
        assert!(command.args.iter().any(|arg| arg == "--porcelain=v1"));
        assert!(command.args.iter().any(|arg| arg == "-z"));
    }

    #[test]
    fn parse_porcelain_status_skips_incomplete_rename() {
        let rows = parse_porcelain_status("R  new-name.txt\0");
        assert!(rows.is_empty());
    }

    #[test]
    fn git_diff_redacts_fake_secret_before_state_storage() {
        let rows = parse_porcelain_status(" M api_key=secretvalue.txt\0");
        assert!(!rows[0].path.contains("secretvalue"));
        let text = redact_sensitive_text("diff --git a/x b/x\n+password=secretvalue");
        let rendered = crate::rendering::render(&text, crate::rendering::RenderInputKind::Diff);
        assert!(!plain_projection(&rendered).contains("secretvalue"));
    }

    #[test]
    fn status_collector_reports_clean_git_repository() {
        let repo = git_repo();
        let update = collect_status(repo.path());
        assert_eq!(update.status, GitPaneStatus::Clean);
        assert!(update.rows.is_empty());
    }

    #[test]
    fn status_collector_reports_ready_rows() {
        let repo = git_repo();
        fs::write(repo.path().join("changed file.txt"), "hello").unwrap();
        let update = collect_status(repo.path());
        assert_eq!(update.status, GitPaneStatus::Ready);
        assert_eq!(update.rows.len(), 1);
        assert_eq!(update.rows[0].path, "changed file.txt");
        assert!(update.rows[0].untracked);
    }

    #[test]
    fn diff_collector_returns_untracked_file_contents() {
        let repo = git_repo();
        fs::write(
            repo.path().join("new.txt"),
            "first untracked line\nsecond untracked line\nthird untracked line\n",
        )
        .unwrap();
        let row = GitChangedFile {
            status: "??".to_string(),
            path: "new.txt".to_string(),
            staged: false,
            unstaged: false,
            untracked: true,
        };

        let diff = collect_diff(repo.path(), &row);

        assert!(diff.contains("first untracked line"), "{diff}");
        assert!(diff.contains("second untracked line"), "{diff}");
        assert!(diff.contains("third untracked line"), "{diff}");
        assert!(
            !diff.contains("Untracked file; no diff until tracked by Git"),
            "{diff}"
        );
        assert!(!diff.contains("Staged diff"), "{diff}");
        assert!(!diff.contains("Unstaged diff"), "{diff}");
    }

    #[test]
    fn diff_collector_redacts_untracked_file_contents() {
        let repo = git_repo();
        fs::write(
            repo.path().join("secret.txt"),
            "visible line\npassword=supersecret123\n",
        )
        .unwrap();
        let row = GitChangedFile {
            status: "??".to_string(),
            path: "secret.txt".to_string(),
            staged: false,
            unstaged: false,
            untracked: true,
        };

        let diff = collect_diff(repo.path(), &row);

        assert!(diff.contains("visible line"), "{diff}");
        assert!(!diff.contains("supersecret123"), "{diff}");
        assert!(diff.contains("password=<redacted>"), "{diff}");
    }

    #[test]
    fn diff_collector_bounds_large_untracked_file_contents() {
        let repo = git_repo();
        fs::write(
            repo.path().join("large.txt"),
            vec![b'x'; DIFF_OUTPUT_CAP + 1],
        )
        .unwrap();
        let row = GitChangedFile {
            status: "??".to_string(),
            path: "large.txt".to_string(),
            staged: false,
            unstaged: false,
            untracked: true,
        };

        let diff = collect_diff(repo.path(), &row);

        assert!(diff.contains("preview limit"), "{diff}");
        assert!(!diff.contains(&"x".repeat(1024)), "{diff}");
    }

    #[test]
    fn diff_collector_refuses_untracked_path_traversal() {
        let repo = git_repo();
        let outside = tempfile::Builder::new()
            .prefix("outside")
            .tempdir_in(repo.path().parent().unwrap())
            .unwrap();
        fs::write(outside.path().join("outside.txt"), "outside secret\n").unwrap();
        let outside_dir = outside.path().file_name().unwrap().to_string_lossy();
        let row = GitChangedFile {
            status: "??".to_string(),
            path: format!("../{outside_dir}/outside.txt"),
            staged: false,
            unstaged: false,
            untracked: true,
        };

        let diff = collect_diff(repo.path(), &row);

        assert!(diff.contains("escapes repository"), "{diff}");
        assert!(!diff.contains("outside secret"), "{diff}");
    }

    #[cfg(unix)]
    #[test]
    fn diff_collector_refuses_untracked_symlink_to_outside_file() {
        let repo = git_repo();
        let outside = TempDir::new().unwrap();
        let outside_file = outside.path().join("outside.txt");
        fs::write(&outside_file, "outside secret\n").unwrap();
        std::os::unix::fs::symlink(&outside_file, repo.path().join("link.txt")).unwrap();
        let row = GitChangedFile {
            status: "??".to_string(),
            path: "link.txt".to_string(),
            staged: false,
            unstaged: false,
            untracked: true,
        };

        let diff = collect_diff(repo.path(), &row);

        assert!(diff.contains("symlink previews are not allowed"), "{diff}");
        assert!(!diff.contains("outside secret"), "{diff}");
    }

    #[test]
    fn untracked_preview_reader_caps_bytes_even_if_metadata_allows_read() {
        let repo = git_repo();
        let path = repo.path().join("cap.txt");
        fs::write(&path, vec![b'x'; DIFF_OUTPUT_CAP + 1]).unwrap();

        let (bytes, truncated) = read_untracked_preview(&path).unwrap();

        assert_eq!(bytes.len(), DIFF_OUTPUT_CAP);
        assert!(truncated);
    }

    #[test]
    fn git_command_result_bounds_stdout_and_stderr() {
        let output = run_shell("printf 'abcdef'; printf 'ghijkl' >&2", 3, 4);
        assert_eq!(output.stdout, "abc");
        assert_eq!(output.stderr, "ghij");
        assert!(output.stdout_truncated);
        assert!(output.stderr_truncated);
    }

    #[test]
    fn git_command_capture_drains_stdout_and_stderr_without_deadlock() {
        let output = run_shell(
            "i=0; while [ $i -lt 2000 ]; do printf 'stdout-line-%s\\n' $i; printf 'stderr-line-%s\\n' $i >&2; i=$((i+1)); done",
            1024,
            1024,
        );
        assert_eq!(output.exit_code, Some(0));
        assert!(output.stdout.contains("stdout-line-0"));
        assert!(output.stderr.contains("stderr-line-0"));
        assert!(output.stdout_truncated);
        assert!(output.stderr_truncated);
    }

    #[test]
    fn git_command_timeout_kills_child_and_joins_readers() {
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg("printf start; exec sleep 5")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let output = run_bounded_command(command, Duration::from_millis(50), 1024, 1024).unwrap();
        assert!(output.timed_out);
        assert!(output.stdout.contains("start"));
        assert!(!output.stdout.contains("end"));
    }

    #[cfg(unix)]
    #[test]
    fn git_command_timeout_kills_descendant_pipe_holders() {
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg("printf start; sleep 5 & wait")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let started = Instant::now();
        let output = run_bounded_command(command, Duration::from_millis(50), 1024, 1024).unwrap();

        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(output.timed_out);
        assert!(output.stdout.contains("start"));
    }

    #[test]
    fn git_command_output_is_sanitized_and_truncation_marked() {
        let output = run_shell(
            "printf 'Authorization: Bearer tokenvalue123 trailing'; printf 'password=secretvalue' >&2",
            34,
            1024,
        );
        let message = command_message("failed", &output);
        assert!(!output.stdout.contains("tokenvalue123"));
        assert!(!message.contains("secretvalue"));
        assert!(output.stdout_truncated);
        assert!(
            output_with_truncation(&output.stdout, output.stdout_truncated)
                .contains("[output truncated]")
        );
    }

    #[test]
    fn collect_rendered_diff_returns_worker_ready_projection() {
        let repo = git_repo();
        fs::write(repo.path().join("changed.txt"), "before\n").unwrap();
        git(repo.path(), ["add", "changed.txt"]);
        fs::write(repo.path().join("changed.txt"), "before\nafter\n").unwrap();
        let row = GitChangedFile {
            status: "M".to_string(),
            path: "changed.txt".to_string(),
            staged: false,
            unstaged: true,
            untracked: false,
        };

        let rendered = collect_rendered_diff(repo.path(), &row);

        assert!(rendered.text.contains("Unstaged diff"), "{}", rendered.text);
        assert!(rendered.text.contains("+after"), "{}", rendered.text);
        assert_eq!(rendered.lines.len(), rendered.line_widths.len());
        assert!(rendered.line_widths.iter().all(|width| *width > 0));
    }

    #[test]
    fn git_diff_command_uses_double_dash_path_argument() {
        let staged = diff_command("file with spaces.txt", DiffKind::Staged);
        assert_eq!(staged.program, "git");
        assert_eq!(
            staged.args,
            vec![
                "--no-pager",
                "-c",
                "core.quotepath=false",
                "diff",
                "--no-ext-diff",
                "--cached",
                "--",
                "file with spaces.txt"
            ]
        );
        let unstaged = diff_command("file.txt", DiffKind::Unstaged);
        assert_eq!(
            unstaged.args,
            vec![
                "--no-pager",
                "-c",
                "core.quotepath=false",
                "diff",
                "--no-ext-diff",
                "--",
                "file.txt"
            ]
        );
    }

    #[test]
    fn diff_collector_combines_staged_and_unstaged_sections() {
        let repo = git_repo();
        let path = repo.path().join("both.txt");
        fs::write(&path, "staged\n").unwrap();
        git(repo.path(), ["add", "both.txt"]);
        fs::write(&path, "staged\nunstaged\n").unwrap();
        let row = GitChangedFile {
            status: "AM".to_string(),
            path: "both.txt".to_string(),
            staged: true,
            unstaged: true,
            untracked: false,
        };

        let diff = collect_diff(repo.path(), &row);

        assert!(diff.contains("Staged diff"), "{diff}");
        assert!(diff.contains("Unstaged diff"), "{diff}");
        assert!(diff.contains("+staged"), "{diff}");
        assert!(diff.contains("+unstaged"), "{diff}");
    }

    #[test]
    fn diff_collector_ignores_repo_external_diff_command() {
        let repo = git_repo();
        let diff_script = repo.path().join("external-diff.sh");
        let marker = repo.path().join("external-diff-invoked");
        fs::write(
            &diff_script,
            format!(
                "#!/bin/sh\nprintf invoked > '{}'\nsleep 5\n",
                marker.display()
            ),
        )
        .unwrap();
        let script_mode = fs::Permissions::from_mode(0o755);
        fs::set_permissions(&diff_script, script_mode).unwrap();
        git(
            repo.path(),
            ["config", "diff.external", diff_script.to_str().unwrap()],
        );
        fs::write(repo.path().join("tracked.txt"), "before\n").unwrap();
        git(repo.path(), ["add", "tracked.txt"]);
        fs::write(repo.path().join("tracked.txt"), "before\nafter\n").unwrap();
        let row = GitChangedFile {
            status: "M".to_string(),
            path: "tracked.txt".to_string(),
            staged: false,
            unstaged: true,
            untracked: false,
        };

        let started = Instant::now();
        let diff = collect_diff(repo.path(), &row);

        assert!(started.elapsed() < GIT_TIMEOUT, "{diff}");
        assert!(diff.contains("Unstaged diff"), "{diff}");
        assert!(!marker.exists(), "external diff command should not run");
    }

    fn run_shell(script: &str, stdout_cap: usize, stderr_cap: usize) -> BoundedCommandOutput {
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(script)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        run_bounded_command(command, Duration::from_secs(2), stdout_cap, stderr_cap).unwrap()
    }

    fn git_repo() -> TempDir {
        let dir = TempDir::new().unwrap();
        git(dir.path(), ["init"]);
        dir
    }

    fn git<const N: usize>(cwd: &Path, args: [&str; N]) {
        let status = Command::new("git")
            .args(args)
            .current_dir(cwd)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
    }
}
