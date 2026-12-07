//! One `agy acp` child process speaking newline-delimited JSON-RPC on stdio.

use super::truncate_chars;
use crate::{
    cancellation::{AgentCancellation, AgentRunCanceled},
    config::CustomProviderConfig,
    output::{redact_sensitive_text, sanitize_display_text},
    tools::process::terminate_child_tree_and_wait,
};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

const MAX_ACP_LINE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_CAPTURED_STDERR: usize = 4096;
const MAX_RPC_ERROR_CHARS: usize = 300;
const SETUP_TIMEOUT: Duration = Duration::from_secs(90);
const PROMPT_IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const CANCEL_GRACE: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Debug)]
pub(super) struct RpcError {
    pub(super) code: i64,
    message: String,
}

impl RpcError {
    fn from_value(error: &Value) -> Self {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        Self {
            code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
            message: redact_sensitive_text(&sanitize_display_text(&truncate_chars(
                message,
                MAX_RPC_ERROR_CHARS,
            ))),
        }
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} (code {})", self.message, self.code)
    }
}

#[derive(Clone, Copy)]
pub(super) enum WaitPolicy<'a> {
    /// Short bounded setup request; cancellation stops immediately.
    Setup,
    /// Long prompt; cancellation asks `agy` to stop first so partial output stays consistent.
    Prompt { session_id: &'a str },
}

enum AcpLine {
    Message(Value),
    TooLong,
    Closed,
}

/// One owned `agy acp` process; dropping it closes input and terminates its process group.
pub(super) struct AcpConnection {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: mpsc::Receiver<AcpLine>,
    stderr: Arc<Mutex<Vec<u8>>>,
    next_request_id: u64,
}

impl Drop for AcpConnection {
    fn drop(&mut self) {
        self.stdin.take();
        let _ = terminate_child_tree_and_wait(&mut self.child);
    }
}

fn spawn_stdout_reader(stdout: ChildStdout, sender: mpsc::SyncSender<AcpLine>) {
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut line = Vec::new();
            match Read::take(&mut reader, MAX_ACP_LINE_BYTES + 1).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => {
                    let _ = sender.send(AcpLine::Closed);
                    return;
                }
                Ok(_) if line.len() as u64 > MAX_ACP_LINE_BYTES => {
                    let _ = sender.send(AcpLine::TooLong);
                    return;
                }
                // Non-JSON stdout lines are ignored; ACP messages are one JSON object per line.
                Ok(_) => {
                    if let Ok(message) = serde_json::from_slice::<Value>(&line)
                        && sender.send(AcpLine::Message(message)).is_err()
                    {
                        return;
                    }
                }
            }
        }
    });
}

fn spawn_stderr_reader(mut stderr: ChildStderr, captured: Arc<Mutex<Vec<u8>>>) {
    thread::spawn(move || {
        let mut buffer = [0u8; 4096];
        while let Ok(read) = stderr.read(&mut buffer) {
            if read == 0 {
                return;
            }
            let mut captured = captured.lock().unwrap_or_else(|p| p.into_inner());
            let room = MAX_CAPTURED_STDERR.saturating_sub(captured.len());
            captured.extend_from_slice(&buffer[..read.min(room)]);
        }
    });
}

impl AcpConnection {
    /// Every magi-code credential, including `custom_providers` keys, is removed from `agy`.
    pub(super) fn spawn(
        cwd: &Path,
        custom_providers: &BTreeMap<String, CustomProviderConfig>,
    ) -> Result<Self> {
        let mut command =
            Command::new(crate::providers::antigravity_subscription::agy_cli_program());
        command
            .arg("acp")
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        crate::providers::antigravity_subscription::remove_host_credentials(
            &mut command,
            custom_providers,
        );
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().context(
            "cannot run `agy acp`; install the Google Antigravity CLI and put `agy` on PATH",
        )?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = terminate_child_tree_and_wait(&mut child);
            bail!("`agy acp` started without piped stdio");
        };
        let (sender, lines) = mpsc::sync_channel(256);
        let captured = Arc::new(Mutex::new(Vec::new()));
        spawn_stdout_reader(stdout, sender);
        spawn_stderr_reader(stderr, Arc::clone(&captured));
        Ok(Self {
            child,
            stdin: Some(stdin),
            lines,
            stderr: captured,
            next_request_id: 1,
        })
    }

    fn send(&mut self, message: &Value) -> Result<()> {
        let stdin = self.stdin.as_mut().context("`agy acp` input is closed")?;
        let mut line = serde_json::to_vec(message)?;
        line.push(b'\n');
        stdin
            .write_all(&line)
            .and_then(|()| stdin.flush())
            .context("writing to `agy acp`")
    }

    fn notify(&mut self, method: &str, params: Value) -> Result<()> {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    pub(super) fn reply(&mut self, id: Value, result: Value) -> Result<()> {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    pub(super) fn reply_error(&mut self, id: Value, code: i64, message: &str) -> Result<()> {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}))
    }

    fn stderr_summary(&self) -> String {
        let captured = self.stderr.lock().unwrap_or_else(|p| p.into_inner());
        let text = String::from_utf8_lossy(&captured);
        let text = text.trim();
        if text.is_empty() {
            String::new()
        } else {
            format!(
                ": {}",
                redact_sensitive_text(&sanitize_display_text(&truncate_chars(text, 500)))
            )
        }
    }

    /// Sends one request and passes agent messages to `on_agent_message` until its response
    /// arrives.
    pub(super) fn request(
        &mut self,
        method: &str,
        params: Value,
        cancellation: &AgentCancellation,
        on_agent_message: &mut dyn FnMut(&mut AcpConnection, Value) -> Result<()>,
        policy: WaitPolicy<'_>,
    ) -> Result<std::result::Result<Value, RpcError>> {
        let id = self.next_request_id;
        self.next_request_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let started = Instant::now();
        let mut last_activity = started;
        let mut cancel_deadline: Option<Instant> = None;
        loop {
            let now = Instant::now();
            if cancellation.is_canceled() {
                match (policy, cancel_deadline) {
                    (WaitPolicy::Setup, _) => return Err(AgentRunCanceled.into()),
                    (WaitPolicy::Prompt { session_id }, None) => {
                        // Closed `agy` input means the prompt already stopped; the user still
                        // canceled, so the turn is recorded as canceled, not failed.
                        if self
                            .notify("session/cancel", json!({"sessionId": session_id}))
                            .is_err()
                        {
                            return Err(AgentRunCanceled.into());
                        }
                        cancel_deadline = Some(now + CANCEL_GRACE);
                    }
                    (WaitPolicy::Prompt { .. }, Some(deadline)) if now >= deadline => {
                        return Err(AgentRunCanceled.into());
                    }
                    (WaitPolicy::Prompt { .. }, Some(_)) => {}
                }
            }
            let progress_deadline = match policy {
                WaitPolicy::Setup => started + SETUP_TIMEOUT,
                WaitPolicy::Prompt { .. } => last_activity + PROMPT_IDLE_TIMEOUT,
            };
            if now >= progress_deadline {
                bail!("`agy acp` sent no progress for `{method}` before the timeout");
            }
            let line = match self.lines.recv_timeout(POLL_INTERVAL) {
                Ok(line) => line,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => AcpLine::Closed,
            };
            let message = match line {
                AcpLine::Message(message) => message,
                AcpLine::TooLong => {
                    bail!("`agy acp` sent a message larger than {MAX_ACP_LINE_BYTES} bytes")
                }
                AcpLine::Closed if cancellation.is_canceled() => {
                    return Err(AgentRunCanceled.into());
                }
                AcpLine::Closed => bail!(
                    "`agy acp` exited before answering `{method}`{}",
                    self.stderr_summary()
                ),
            };
            if message.get("method").is_some() {
                on_agent_message(self, message)?;
            } else if message.get("id").and_then(Value::as_u64) == Some(id) {
                return Ok(match message.get("error") {
                    Some(error) => Err(RpcError::from_value(error)),
                    None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
                });
            }
            last_activity = Instant::now();
        }
    }
}
