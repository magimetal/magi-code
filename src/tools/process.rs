use crate::agent::cancellation::AgentCancellation;
use std::{
    io::Read,
    process::{Child, Command, ExitStatus},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const CLEANUP_POLL_INTERVAL: Duration = Duration::from_millis(10);
const PROCESS_TABLE_PROBE_INTERVAL: Duration = Duration::from_millis(100);
const TERM_GRACE: Duration = Duration::from_millis(50);
const KILL_GRACE: Duration = Duration::from_millis(1000);
pub(crate) const PIPE_READER_JOIN_TIMEOUT: Duration = Duration::from_millis(500);
const PIPE_READER_JOIN_RETRY_TIMEOUT: Duration = Duration::from_millis(500);
static DETACHED_PIPE_READERS: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone)]
pub(crate) struct CleanupOutcome {
    pub(crate) status: Option<ExitStatus>,
    pub(crate) cleanup_warning: Option<String>,
}

impl CleanupOutcome {
    pub(crate) fn completed(status: Option<ExitStatus>) -> Self {
        Self {
            status,
            cleanup_warning: None,
        }
    }

    fn new(status: Option<ExitStatus>, warnings: Vec<&'static str>) -> Self {
        let cleanup_warning = (!warnings.is_empty())
            .then(|| format!("process cleanup incomplete: {}", warnings.join("; ")));
        Self {
            status,
            cleanup_warning,
        }
    }
}

pub(crate) fn terminate_child_tree_and_wait(child: &mut Child) -> anyhow::Result<CleanupOutcome> {
    #[cfg(unix)]
    {
        terminate_unix_process_group(child)
    }
    #[cfg(not(unix))]
    {
        terminate_direct_child(child)
    }
}

#[cfg(unix)]
fn terminate_unix_process_group(child: &mut Child) -> anyhow::Result<CleanupOutcome> {
    let pgid = child.id();
    let mut warnings = Vec::new();
    let mut observed_status = child.try_wait()?;

    match signal_process_group("-TERM", pgid) {
        SignalResult::NoSuchProcess => return Ok(CleanupOutcome::new(observed_status, warnings)),
        SignalResult::Signaled => {}
        SignalResult::Failed => warnings.push("TERM signal command failed"),
    }

    if poll_process_group_exit(child, pgid, TERM_GRACE, &mut observed_status, &mut warnings)? {
        return Ok(CleanupOutcome::new(observed_status, warnings));
    }

    match signal_process_group("-KILL", pgid) {
        SignalResult::NoSuchProcess => return Ok(CleanupOutcome::new(observed_status, warnings)),
        SignalResult::Signaled => {}
        SignalResult::Failed => warnings.push("KILL signal command failed"),
    }

    let exited =
        poll_process_group_exit(child, pgid, KILL_GRACE, &mut observed_status, &mut warnings)?;
    if !exited {
        warnings.push("process group still present after cleanup grace period");
    }
    Ok(CleanupOutcome::new(observed_status, warnings))
}

#[cfg(unix)]
fn poll_process_group_exit(
    child: &mut Child,
    pgid: u32,
    max_wait: Duration,
    observed_status: &mut Option<ExitStatus>,
    warnings: &mut Vec<&'static str>,
) -> anyhow::Result<bool> {
    let start = Instant::now();
    let mut last_process_table_probe = start;
    while start.elapsed() < max_wait {
        if observed_status.is_none() {
            *observed_status = child.try_wait()?;
        }
        match probe_process_group_with_process_table(
            pgid,
            last_process_table_probe.elapsed() >= PROCESS_TABLE_PROBE_INTERVAL,
        ) {
            SignalResult::NoSuchProcess => return Ok(true),
            SignalResult::Signaled => {
                if last_process_table_probe.elapsed() >= PROCESS_TABLE_PROBE_INTERVAL {
                    last_process_table_probe = Instant::now();
                }
            }
            SignalResult::Failed => warnings.push("process group exit probe command failed"),
        }
        thread::sleep(CLEANUP_POLL_INTERVAL);
    }
    if observed_status.is_none() {
        *observed_status = child.try_wait()?;
    }
    match probe_process_group(pgid) {
        SignalResult::NoSuchProcess => Ok(true),
        SignalResult::Signaled => Ok(false),
        SignalResult::Failed => {
            warnings.push("process group exit probe command failed");
            Ok(false)
        }
    }
}

#[cfg(unix)]
fn probe_process_group(pgid: u32) -> SignalResult {
    probe_process_group_with_process_table(pgid, true)
}

#[cfg(unix)]
fn probe_process_group_with_process_table(pgid: u32, include_process_table: bool) -> SignalResult {
    match signal_process_group("-0", pgid) {
        SignalResult::Signaled if include_process_table => {
            match process_group_has_live_members(pgid) {
                Some(false) => SignalResult::NoSuchProcess,
                Some(true) | None => SignalResult::Signaled,
            }
        }
        other => other,
    }
}

#[cfg(unix)]
fn process_group_has_live_members(pgid: u32) -> Option<bool> {
    let output = Command::new("/bin/ps")
        .args(["-o", "stat=", "-o", "pgid=", "-ax"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(process_statuses_have_live_member(
        &String::from_utf8_lossy(&output.stdout),
        pgid,
    ))
}

#[cfg(unix)]
fn process_statuses_have_live_member(ps_output: &str, pgid: u32) -> bool {
    ps_output.lines().any(|line| {
        let mut fields = line.split_whitespace();
        let Some(status) = fields.next() else {
            return false;
        };
        let Some(process_group) = fields.next() else {
            return false;
        };
        process_group.parse::<u32>().ok() == Some(pgid) && !status.starts_with('Z')
    })
}

#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SignalResult {
    Signaled,
    NoSuchProcess,
    Failed,
}

#[cfg(unix)]
fn signal_process_group(signal: &str, pgid: u32) -> SignalResult {
    let process_group = format!("-{pgid}");
    match Command::new("/bin/kill")
        .arg(signal)
        .arg("--")
        .arg(process_group)
        .output()
    {
        Ok(output) if output.status.success() => SignalResult::Signaled,
        Ok(output) if is_no_such_process(&output.stderr) => SignalResult::NoSuchProcess,
        Ok(_) | Err(_) => SignalResult::Failed,
    }
}

#[cfg(unix)]
fn is_no_such_process(stderr: &[u8]) -> bool {
    String::from_utf8_lossy(stderr)
        .to_ascii_lowercase()
        .contains("no such process")
}

// ponytail: non-Unix cancellation kills only the direct child, not descendants; Windows has no
// process-group equivalent without Job Objects, upgrade path: use winapi Job Objects with
// JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE if Windows becomes a supported target.
#[cfg(not(unix))]
fn terminate_direct_child(child: &mut Child) -> anyhow::Result<CleanupOutcome> {
    let mut warnings = Vec::new();
    let mut observed_status = child.try_wait()?;
    if observed_status.is_none() {
        if let Err(_error) = child.kill() {
            warnings.push("direct child kill command failed");
        }
    }
    let start = Instant::now();
    while observed_status.is_none() && start.elapsed() < KILL_GRACE {
        observed_status = child.try_wait()?;
        if observed_status.is_some() {
            break;
        }
        thread::sleep(CLEANUP_POLL_INTERVAL);
    }
    if observed_status.is_none() {
        warnings.push("direct child still present after cleanup grace period");
    }
    Ok(CleanupOutcome::new(observed_status, warnings))
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BoundedChildProcessLimits {
    pub(crate) stdout_max_bytes: usize,
    pub(crate) stderr_max_bytes: usize,
    pub(crate) timeout: Duration,
    pub(crate) poll_interval: Duration,
}

#[derive(Debug)]
pub(crate) struct BoundedChildProcessOutput {
    pub(crate) stdout: String,
    pub(crate) stderr: String,
    pub(crate) stdout_truncated: bool,
    pub(crate) stderr_truncated: bool,
    pub(crate) timed_out: bool,
    pub(crate) status: Option<ExitStatus>,
    pub(crate) cleanup_warning: Option<String>,
}

pub(crate) fn run_bounded_child_process(
    mut child: Child,
    limits: BoundedChildProcessLimits,
    cancellation: &AgentCancellation,
) -> anyhow::Result<BoundedChildProcessOutput> {
    let stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("child stdout pipe unavailable"))?;
    let stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| anyhow::anyhow!("child stderr pipe unavailable"))?;
    let stdout_truncated = Arc::new(AtomicBool::new(false));
    let stdout_receiver = spawn_bounded_pipe_reader(
        stdout_pipe,
        limits.stdout_max_bytes,
        Arc::clone(&stdout_truncated),
    );
    let stderr_truncated = Arc::new(AtomicBool::new(false));
    let stderr_receiver = spawn_bounded_pipe_reader(
        stderr_pipe,
        limits.stderr_max_bytes,
        Arc::clone(&stderr_truncated),
    );

    let start = Instant::now();
    let mut timed_out = false;
    let cleanup = loop {
        if cancellation.is_canceled() {
            break terminate_child_tree_and_wait(&mut child)?;
        }
        if child.try_wait()?.is_some() {
            break terminate_child_tree_and_wait(&mut child)?;
        }
        if stdout_truncated.load(Ordering::Relaxed) || stderr_truncated.load(Ordering::Relaxed) {
            break terminate_child_tree_and_wait(&mut child)?;
        }
        if start.elapsed() >= limits.timeout {
            timed_out = true;
            break terminate_child_tree_and_wait(&mut child)?;
        }
        thread::sleep(limits.poll_interval);
    };
    if cancellation.is_canceled() {
        let _ = terminate_child_tree_and_wait(&mut child);
        cancellation.check()?;
    }

    let stdout_result = recv_pipe_reader_with_timeout(stdout_receiver);
    let stderr_result = recv_pipe_reader_with_timeout(stderr_receiver);
    let mut reader_warnings = Vec::new();
    if stdout_result.timed_out {
        reader_warnings.push("stdout reader still blocked after cleanup");
    }
    if stderr_result.timed_out {
        reader_warnings.push("stderr reader still blocked after cleanup");
    }
    if stdout_result.join_timed_out {
        reader_warnings.push("stdout pipe reader thread did not exit within grace period");
    }
    if stderr_result.join_timed_out {
        reader_warnings.push("stderr pipe reader thread did not exit within grace period");
    }
    let cleanup_warning =
        combine_cleanup_warning(cleanup.cleanup_warning.as_deref(), &reader_warnings);

    Ok(BoundedChildProcessOutput {
        stdout: stdout_result.output,
        stderr: stderr_result.output,
        stdout_truncated: stdout_truncated.load(Ordering::Relaxed),
        stderr_truncated: stderr_truncated.load(Ordering::Relaxed),
        timed_out,
        status: cleanup.status,
        cleanup_warning,
    })
}

pub(crate) fn read_bounded_pipe(
    mut pipe: impl Read,
    max_bytes: usize,
    truncated: Arc<AtomicBool>,
) -> String {
    // Intentional bounded read: preserves truncation hardening; replace only with benchmarked faster behavior.
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 8192];
    while bytes.len() < max_bytes {
        let remaining = max_bytes - bytes.len();
        let read_len = remaining.min(buffer.len());
        match pipe.read(&mut buffer[..read_len]) {
            Ok(0) => break,
            Ok(count) => bytes.extend_from_slice(&buffer[..count]),
            Err(_) => break,
        }
    }
    if bytes.len() == max_bytes {
        let mut extra = [0u8; 1];
        if matches!(pipe.read(&mut extra), Ok(count) if count > 0) {
            truncated.store(true, Ordering::Relaxed);
        }
    }
    String::from_utf8_lossy(&bytes).to_string()
}

pub(crate) struct PipeReaderHandle {
    receiver: mpsc::Receiver<String>,
    done_receiver: mpsc::Receiver<()>,
    join_handle: JoinHandle<()>,
}

pub(crate) struct PipeReaderResult {
    pub(crate) output: String,
    pub(crate) timed_out: bool,
    pub(crate) join_timed_out: bool,
}

pub(crate) fn spawn_bounded_pipe_reader(
    pipe: impl Read + Send + 'static,
    max_bytes: usize,
    truncated: Arc<AtomicBool>,
) -> PipeReaderHandle {
    let (sender, receiver) = mpsc::sync_channel(1);
    let (done_sender, done_receiver) = mpsc::sync_channel(1);
    let join_handle = thread::spawn(move || {
        let output = read_bounded_pipe(pipe, max_bytes, truncated);
        let _ = sender.send(output);
        let _ = done_sender.send(());
    });
    PipeReaderHandle {
        receiver,
        done_receiver,
        join_handle,
    }
}

pub(crate) fn recv_thread_completion_with_timeout<T>(
    receiver: &mpsc::Receiver<T>,
    timeout: Duration,
) -> Option<T> {
    receiver.recv_timeout(timeout).ok()
}

pub(crate) fn recv_pipe_reader_with_timeout(handle: PipeReaderHandle) -> PipeReaderResult {
    let (output, timed_out) =
        match recv_thread_completion_with_timeout(&handle.receiver, PIPE_READER_JOIN_TIMEOUT) {
            Some(output) => (output, false),
            None => (String::new(), true),
        };
    let join_timed_out = match handle.done_receiver.recv_timeout(PIPE_READER_JOIN_TIMEOUT) {
        Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => {
            let _ = handle.join_handle.join();
            false
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            match handle
                .done_receiver
                .recv_timeout(PIPE_READER_JOIN_RETRY_TIMEOUT)
            {
                Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let _ = handle.join_handle.join();
                    false
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let detached_count = DETACHED_PIPE_READERS.fetch_add(1, Ordering::Relaxed) + 1;
                    eprintln!(
                        "magi-code warning: pipe reader thread did not exit after cleanup; detaching reader (detached pipe readers: {detached_count})"
                    );
                    // ponytail: Rust JoinHandle has no timeout; caller already attempted process cleanup to close pipe FDs before this last-resort detach.
                    true
                }
            }
        }
    };
    PipeReaderResult {
        output,
        timed_out,
        join_timed_out,
    }
}

pub(crate) fn combine_cleanup_warning(
    base: Option<&str>,
    extra_warnings: &[&'static str],
) -> Option<String> {
    let mut warnings = Vec::new();
    if let Some(base) = base.filter(|warning| !warning.is_empty()) {
        warnings.push(base.to_string());
    }
    warnings.extend(extra_warnings.iter().map(|warning| (*warning).to_string()));
    (!warnings.is_empty()).then(|| warnings.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[cfg(unix)]
    fn bounded_child_limits(timeout: Duration) -> BoundedChildProcessLimits {
        BoundedChildProcessLimits {
            stdout_max_bytes: 64,
            stderr_max_bytes: 64,
            timeout,
            poll_interval: Duration::from_millis(10),
        }
    }

    #[cfg(unix)]
    #[test]
    fn run_bounded_child_process_captures_stdout_and_stderr() {
        use std::{os::unix::process::CommandExt, process::Stdio};

        let child = Command::new("/bin/sh")
            .arg("-c")
            .arg("printf out; printf err >&2")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();

        let output = run_bounded_child_process(
            child,
            bounded_child_limits(Duration::from_secs(1)),
            &AgentCancellation::default(),
        )
        .unwrap();

        assert_eq!(output.stdout, "out");
        assert_eq!(output.stderr, "err");
        assert!(!output.stdout_truncated);
        assert!(!output.stderr_truncated);
        assert!(!output.timed_out);
        assert!(output.status.unwrap().success());
        assert!(output.cleanup_warning.is_none());
    }

    #[cfg(unix)]
    #[test]
    fn run_bounded_child_process_reports_stdout_truncation() {
        use std::{os::unix::process::CommandExt, process::Stdio};

        let child = Command::new("/bin/sh")
            .arg("-c")
            .arg("printf 12345")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();

        let output = run_bounded_child_process(
            child,
            BoundedChildProcessLimits {
                stdout_max_bytes: 4,
                stderr_max_bytes: 64,
                timeout: Duration::from_secs(1),
                poll_interval: Duration::from_millis(10),
            },
            &AgentCancellation::default(),
        )
        .unwrap();

        assert_eq!(output.stdout, "1234");
        assert!(output.stdout_truncated);
        assert!(!output.stderr_truncated);
    }

    #[cfg(unix)]
    #[test]
    fn run_bounded_child_process_reports_timeout() {
        use std::{os::unix::process::CommandExt, process::Stdio};

        let child = Command::new("/bin/sh")
            .arg("-c")
            .arg("sleep 5")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();

        let output = run_bounded_child_process(
            child,
            bounded_child_limits(Duration::from_millis(30)),
            &AgentCancellation::default(),
        )
        .unwrap();

        assert!(output.timed_out);
    }

    #[cfg(unix)]
    #[test]
    fn run_bounded_child_process_preserves_prompt_canceled_error() {
        use std::{os::unix::process::CommandExt, process::Stdio, thread};

        let cancel = Arc::new(AtomicBool::new(false));
        let cancellation = AgentCancellation::new(Arc::clone(&cancel));
        let child = Command::new("/bin/sh")
            .arg("-c")
            .arg("sleep 5")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            cancel.store(true, Ordering::SeqCst);
        });

        let error = run_bounded_child_process(
            child,
            bounded_child_limits(Duration::from_secs(1)),
            &cancellation,
        )
        .unwrap_err();

        assert!(error.to_string().contains("prompt canceled"));
    }

    #[test]
    fn read_bounded_pipe_exact_limit_not_truncated() {
        let truncated = Arc::new(AtomicBool::new(false));
        let output = read_bounded_pipe(Cursor::new(b"1234"), 4, Arc::clone(&truncated));

        assert_eq!(output, "1234");
        assert!(!truncated.load(Ordering::Relaxed));
    }

    #[test]
    fn read_bounded_pipe_over_limit_sets_truncated() {
        let truncated = Arc::new(AtomicBool::new(false));
        let output = read_bounded_pipe(Cursor::new(b"12345"), 4, Arc::clone(&truncated));

        assert_eq!(output, "1234");
        assert!(truncated.load(Ordering::Relaxed));
    }

    #[test]
    fn recv_thread_completion_timeout_returns_without_joining_worker() {
        let (_sender, receiver) = mpsc::sync_channel::<String>(1);
        let start = Instant::now();

        let result = recv_thread_completion_with_timeout(&receiver, Duration::from_millis(20));

        assert!(result.is_none());
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn spawn_bounded_pipe_reader_reports_completion_over_channel() {
        let truncated = Arc::new(AtomicBool::new(false));
        let handle = spawn_bounded_pipe_reader(Cursor::new(b"reader done"), 64, truncated);

        let result = recv_pipe_reader_with_timeout(handle);

        assert_eq!(result.output, "reader done");
        assert!(!result.timed_out);
        assert!(!result.join_timed_out);
    }

    #[test]
    fn recv_pipe_reader_with_timeout_retries_join_after_initial_timeout() {
        struct BlockingRead(mpsc::Receiver<()>);

        impl Read for BlockingRead {
            fn read(&mut self, _buffer: &mut [u8]) -> std::io::Result<usize> {
                let _ = self.0.recv();
                Ok(0)
            }
        }

        let (block_sender, block_receiver) = mpsc::channel();
        let truncated = Arc::new(AtomicBool::new(false));
        let handle = spawn_bounded_pipe_reader(BlockingRead(block_receiver), 64, truncated);
        thread::spawn(move || {
            thread::sleep(PIPE_READER_JOIN_TIMEOUT + Duration::from_millis(50));
            drop(block_sender);
        });

        let result = recv_pipe_reader_with_timeout(handle);

        assert_eq!(result.output, "");
        assert!(result.timed_out);
        assert!(!result.join_timed_out);
    }

    #[test]
    fn recv_pipe_reader_with_timeout_reports_repeated_join_timeout() {
        struct BlockingRead(mpsc::Receiver<()>);

        impl Read for BlockingRead {
            fn read(&mut self, _buffer: &mut [u8]) -> std::io::Result<usize> {
                let _ = self.0.recv();
                Ok(0)
            }
        }

        let (_block_sender, block_receiver) = mpsc::channel();
        let truncated = Arc::new(AtomicBool::new(false));
        let handle = spawn_bounded_pipe_reader(BlockingRead(block_receiver), 64, truncated);
        let start = Instant::now();

        let result = recv_pipe_reader_with_timeout(handle);

        assert_eq!(result.output, "");
        assert!(result.timed_out);
        assert!(result.join_timed_out);
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[cfg(unix)]
    #[test]
    fn process_group_status_parser_ignores_zombies() {
        assert!(!process_statuses_have_live_member("Z 123\nZ+ 123\n", 123));
        assert!(process_statuses_have_live_member("S 123\nZ 123\n", 123));
        assert!(!process_statuses_have_live_member("S 456\n", 123));
    }

    #[cfg(unix)]
    #[test]
    fn pipe_reader_joins_after_process_group_cleanup_closes_descendant_pipe() {
        use std::{
            os::unix::process::CommandExt,
            process::{Command, Stdio},
            thread,
        };

        let mut child = Command::new("/bin/bash")
            .arg("-lc")
            .arg("(sleep 5) & wait")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let truncated = Arc::new(AtomicBool::new(false));
        let reader = spawn_bounded_pipe_reader(stdout, 64, truncated);

        thread::sleep(Duration::from_millis(50));
        let _ = terminate_child_tree_and_wait(&mut child).unwrap();
        let result = recv_pipe_reader_with_timeout(reader);

        assert!(!result.join_timed_out);
    }

    #[cfg(unix)]
    #[test]
    fn terminate_child_tree_kills_descendant_after_direct_child_exit() {
        use std::{
            os::unix::process::CommandExt,
            process::{Command, Stdio},
            thread,
            time::Duration,
        };

        let temp = tempfile::TempDir::new().unwrap();
        let marker = temp.path().join("late-marker");
        let script = "(sleep 0.3; printf late > late-marker) &";
        let mut child = Command::new("/bin/bash")
            .arg("-lc")
            .arg(script)
            .current_dir(temp.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap();

        thread::sleep(Duration::from_millis(50));
        let _ = terminate_child_tree_and_wait(&mut child).unwrap();
        thread::sleep(Duration::from_millis(500));

        assert!(
            !marker.exists(),
            "process-group descendant survived cleanup and wrote marker"
        );
    }
}
