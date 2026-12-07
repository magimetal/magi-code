//! Native Google Antigravity turns over ACP (`agy acp`, JSON-RPC on stdio).
//!
//! Antigravity owns the model, auth, its native tools and compaction. magi-code only
//! displays observed activity, asks the user for native permissions and keeps a local
//! link to the native session. Host tools, hooks, system prompts and local history are
//! never sent to `agy`, and native tools are never dispatched through the host.

use super::{
    AgentOutputSink, AgentRunOutput, RequiredUserInputPersistenceError,
    runner::ProviderRunOptions,
    session_persistence::SessionPersistence,
    steering::AgentSteering,
    tool_lifecycle::{emit_tool_canceled, emit_tool_finished, emit_tool_started},
};
use crate::{
    cancellation::{AgentCancellation, AgentRunCanceled, is_run_canceled},
    config::EffectiveConfig,
    output::{
        ActivityId, ContextUsageSource, NormalizedUsageSnapshot, OutputEvent, ToolResult,
        redact_sensitive_text, sanitize_display_text, tool_display_summary,
    },
    protection::bash::BashApprovalRequest,
    provider_ids::ANTIGRAVITY_SUBSCRIPTION_PROVIDER,
    providers::{ToolCall, Usage},
    sessions::{
        MAX_METADATA_VISIT_BYTES, MAX_METADATA_VISIT_LINES, Session, SessionEventKind, TurnStatus,
    },
    tools::process::terminate_child_tree_and_wait,
};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

const NATIVE_ENGINE: &str = crate::provider_ids::ANTIGRAVITY_NATIVE_ENGINE;
const ACP_PROTOCOL_VERSION: u64 = 1;
const MAX_ACP_LINE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_CAPTURED_STDERR: usize = 4096;
const MAX_ASSISTANT_TEXT_BYTES: usize = 8 * 1024 * 1024;
const MAX_TOOL_RESULT_CHARS: usize = 16 * 1024;
const MAX_PERMISSION_DETAIL_CHARS: usize = 4000;
const MAX_RPC_ERROR_CHARS: usize = 300;
const SETUP_TIMEOUT: Duration = Duration::from_secs(90);
const PROMPT_IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const CANCEL_GRACE: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const REQUEST_SEQUENCE: u64 = 1;
const JSONRPC_METHOD_NOT_FOUND: i64 = -32601;
const JSONRPC_INVALID_PARAMS: i64 = -32602;
const ACP_AUTH_REQUIRED: i64 = -32000;

/// Runs one turn inside a fresh `agy acp` process, resuming the linked native session.
pub(super) fn run_antigravity_turn(
    config: &EffectiveConfig,
    options: &mut ProviderRunOptions<'_, '_>,
    cancellation: AgentCancellation,
    steering: AgentSteering,
) -> Result<AgentRunOutput> {
    // A running ACP prompt cannot accept new user input; close admission instead of queueing.
    steering.close();
    if cfg!(not(unix)) {
        bail!("Antigravity subscription requires Unix (macOS, Linux, or WSL)");
    }
    let session = options.session;
    let cwd = options.cwd;
    let prompt = options.prompt;
    let requested_model = config
        .model
        .as_deref()
        .map(str::trim)
        .filter(|model| {
            !model.is_empty()
                && *model
                    != crate::providers::default_model_for_provider(
                        ANTIGRAVITY_SUBSCRIPTION_PROVIDER,
                    )
        })
        .map(str::to_owned);
    let (link, has_prior_turns) = read_native_session_link(session)?;
    if let Some(sink) = options.output_sink.as_deref_mut() {
        sink.output_event(OutputEvent::SessionHeader {
            session_id: session.map(|session| session.id().to_string()),
            model: requested_model
                .clone()
                .or_else(|| link.as_ref().and_then(|link| link.model.clone()))
                .unwrap_or_else(|| "Antigravity default model".to_string()),
            cwd: cwd.to_path_buf(),
        })?;
    }
    let mut turn = NativeTurn {
        output_sink: &mut options.output_sink,
        persistence: SessionPersistence::new(session, cwd),
        cancellation,
        assistant_text: String::new(),
        open_tools: HashMap::new(),
        tool_count: 0,
    };
    turn.persistence
        .record_required(
            SessionEventKind::UserInput,
            json!({"text": prompt, "origin": "user", "native_engine": NATIVE_ENGINE}),
        )
        .map_err(RequiredUserInputPersistenceError::new)?;
    if let Some(sink) = turn.output_sink.as_deref_mut() {
        sink.user_input_persisted()?;
        sink.output_event(OutputEvent::UserPrompt {
            text: prompt.to_string(),
        })?;
    }
    match turn.run(prompt, cwd, link, has_prior_turns, requested_model) {
        Ok(output) => Ok(output),
        Err(error) => {
            turn.finish_unsuccessful(&error);
            Err(error)
        }
    }
}

struct NativeSessionLink {
    native_session_id: String,
    model: Option<String>,
}

fn is_valid_native_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
}

/// Latest Antigravity link plus whether earlier turns exist in this magi-code session.
fn read_native_session_link(
    session: Option<&Session>,
) -> Result<(Option<NativeSessionLink>, bool)> {
    let Some(session) = session else {
        return Ok((None, false));
    };
    let mut link = None;
    let mut has_prior_turns = false;
    session
        .visit_events_tolerant_bounded(
            MAX_METADATA_VISIT_LINES,
            MAX_METADATA_VISIT_BYTES,
            |event| match event.kind() {
                Some(SessionEventKind::NativeAgentSession)
                    if event.payload.get("engine").and_then(Value::as_str)
                        == Some(NATIVE_ENGINE) =>
                {
                    link = event
                        .payload
                        .get("native_session_id")
                        .and_then(Value::as_str)
                        .filter(|id| is_valid_native_session_id(id))
                        .map(|id| NativeSessionLink {
                            native_session_id: id.to_string(),
                            model: event
                                .payload
                                .get("model")
                                .and_then(Value::as_str)
                                .map(str::to_owned),
                        });
                }
                Some(SessionEventKind::UserInput) => has_prior_turns = true,
                _ => {}
            },
        )
        .context("reading the Antigravity session link from session history")?;
    Ok((link, has_prior_turns))
}

#[derive(Debug)]
struct RpcError {
    code: i64,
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
enum WaitPolicy<'a> {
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
struct AcpConnection {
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
    fn spawn(cwd: &Path) -> Result<Self> {
        let mut command =
            Command::new(crate::providers::antigravity_subscription::agy_cli_program());
        command
            .arg("acp")
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Keep API-key billing out of the subscription process.
        for key in [
            "GEMINI_API_KEY",
            "GOOGLE_API_KEY",
            "GOOGLE_GENAI_USE_VERTEXAI",
        ] {
            command.env_remove(key);
        }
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

    fn reply(&mut self, id: Value, result: Value) -> Result<()> {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    fn reply_error(&mut self, id: Value, code: i64, message: &str) -> Result<()> {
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

    /// Sends one request and handles agent messages until its response arrives.
    fn request(
        &mut self,
        method: &str,
        params: Value,
        turn: &mut NativeTurn<'_, '_>,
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
            if turn.cancellation.is_canceled() {
                match (policy, cancel_deadline) {
                    (WaitPolicy::Setup, _) => return Err(AgentRunCanceled.into()),
                    (WaitPolicy::Prompt { session_id }, None) => {
                        self.notify("session/cancel", json!({"sessionId": session_id}))?;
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
                AcpLine::Closed => bail!(
                    "`agy acp` exited before answering `{method}`{}",
                    self.stderr_summary()
                ),
            };
            if message.get("method").is_some() {
                turn.handle_agent_message(self, message)?;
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

struct NativeTurn<'run, 'sink> {
    output_sink: &'run mut Option<&'sink mut dyn AgentOutputSink>,
    persistence: SessionPersistence<'run>,
    cancellation: AgentCancellation,
    assistant_text: String,
    open_tools: HashMap<String, ToolCall>,
    tool_count: usize,
}

impl NativeTurn<'_, '_> {
    fn run(
        &mut self,
        prompt: &str,
        cwd: &Path,
        link: Option<NativeSessionLink>,
        has_prior_turns: bool,
        requested_model: Option<String>,
    ) -> Result<AgentRunOutput> {
        let cwd_text = cwd
            .to_str()
            .context("Antigravity requires a UTF-8 workspace path")?;
        let mut connection = AcpConnection::spawn(cwd)?;
        let initialized = connection
            .request(
                "initialize",
                json!({
                    "protocolVersion": ACP_PROTOCOL_VERSION,
                    "clientCapabilities": {
                        "fs": {"readTextFile": false, "writeTextFile": false},
                        "terminal": false,
                    },
                    "clientInfo": {"name": "magi-code", "version": env!("CARGO_PKG_VERSION")},
                }),
                self,
                WaitPolicy::Setup,
            )?
            .map_err(|error| anyhow!("Antigravity ACP initialize failed: {error}"))?;
        if initialized.get("protocolVersion").and_then(Value::as_u64) != Some(ACP_PROTOCOL_VERSION)
        {
            bail!(
                "`agy acp` answered with an unsupported ACP protocol version; magi-code supports ACP version {ACP_PROTOCOL_VERSION}"
            );
        }
        let session_params = json!({"cwd": cwd_text, "mcpServers": []});
        let (native_session_id, mut model, previous_model) = match link {
            Some(link) => {
                let mut params = session_params;
                params["sessionId"] = link.native_session_id.clone().into();
                let resumed = connection
                    .request("session/resume", params, self, WaitPolicy::Setup)?
                    .map_err(|error| {
                        anyhow!(
                            "could not resume Antigravity session {}: {error}. magi-code did not start a new native session, so earlier Antigravity context was not dropped silently; start a new magi-code session to continue with a fresh Antigravity session",
                            link.native_session_id
                        )
                    })?;
                let model = current_model_id(&resumed).or_else(|| link.model.clone());
                (link.native_session_id, model, Some(link.model))
            }
            None => {
                let created = connection
                    .request("session/new", session_params, self, WaitPolicy::Setup)?
                    .map_err(|error| {
                        if error.code == ACP_AUTH_REQUIRED {
                            anyhow!(
                                "Antigravity is not signed in ({error}); run `agy` once and complete Google sign-in"
                            )
                        } else {
                            anyhow!("could not start an Antigravity session: {error}")
                        }
                    })?;
                let id = created
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .filter(|id| is_valid_native_session_id(id))
                    .context("`agy acp` returned no valid sessionId")?
                    .to_string();
                if has_prior_turns {
                    self.diagnostic(
                        "info",
                        "Antigravity started a new native session; earlier turns of this magi-code session are not sent to Antigravity".to_string(),
                    )?;
                }
                (id, current_model_id(&created), None)
            }
        };
        if let Some(requested) =
            requested_model.filter(|requested| model.as_ref() != Some(requested))
        {
            match connection.request(
                "session/set_model",
                json!({"sessionId": native_session_id, "modelId": requested}),
                self,
                WaitPolicy::Setup,
            )? {
                Ok(_) => model = Some(requested),
                Err(error) if error.code == JSONRPC_INVALID_PARAMS => bail!(
                    "Antigravity model '{requested}' is unavailable for this account ({error}); refresh the catalog in /settings → Models and select a listed model. No other model was used"
                ),
                Err(error) => bail!("could not select Antigravity model '{requested}': {error}"),
            }
        }
        if previous_model.as_ref() != Some(&model) {
            self.persistence
                .record_required(
                    SessionEventKind::NativeAgentSession,
                    json!({"engine": NATIVE_ENGINE, "native_session_id": native_session_id, "model": model}),
                )
                .context("could not save the Antigravity session link; the prompt was not sent")?;
        }
        let response = connection
            .request(
                "session/prompt",
                json!({"sessionId": native_session_id, "prompt": [{"type": "text", "text": prompt}]}),
                self,
                WaitPolicy::Prompt {
                    session_id: &native_session_id,
                },
            )?
            .map_err(|error| anyhow!("Antigravity prompt failed: {error}"))?;
        drop(connection);
        self.cancel_open_tools()?;
        let usage = prompt_usage(&response);
        if let Some((_, snapshot)) = usage {
            self.output_event(OutputEvent::UsageSnapshot {
                usage: snapshot,
                request_sequence: REQUEST_SEQUENCE,
                final_usage: true,
            })?;
        }
        let usage = usage.map(|(usage, _)| usage);
        match response.get("stopReason").and_then(Value::as_str) {
            Some("cancelled") => return Err(AgentRunCanceled.into()),
            Some("end_turn") => {}
            other => self.diagnostic(
                "warning",
                format!(
                    "Antigravity ended the turn early: {}",
                    sanitize_display_text(other.unwrap_or("unknown reason"))
                ),
            )?,
        }
        let text = self.assistant_text.clone();
        self.output_event(OutputEvent::AssistantComplete { text: text.clone() })?;
        if !text.trim().is_empty() {
            self.persistence.try_record(
                SessionEventKind::AssistantOutput,
                json!({"text": text, "usage": usage}),
                self.output_sink,
            )?;
        }
        self.persistence
            .record_terminal_status(TurnStatus::Complete, &text, self.output_sink)?;
        Ok(AgentRunOutput {
            text,
            total_tokens: usage.as_ref().map(|usage| usage.total),
            usage,
            ..Default::default()
        })
    }

    /// Keeps partial output visible and durable after cancellation or failure.
    fn finish_unsuccessful(&mut self, error: &anyhow::Error) {
        let _ = self.cancel_open_tools();
        let text = self.assistant_text.clone();
        if !text.trim().is_empty() {
            let _ = self.output_event(OutputEvent::AssistantComplete { text: text.clone() });
            let _ = self.persistence.try_record(
                SessionEventKind::AssistantOutput,
                json!({"text": text, "usage": null}),
                self.output_sink,
            );
        }
        let status = if is_run_canceled(error) {
            TurnStatus::Cancelled
        } else {
            TurnStatus::Failed
        };
        let _ = self.persistence.record_terminal_status_with_error(
            status,
            &text,
            Some(error),
            self.output_sink,
        );
    }

    fn output_event(&mut self, event: OutputEvent) -> Result<()> {
        match self.output_sink.as_deref_mut() {
            Some(sink) => sink.output_event(event),
            None => Ok(()),
        }
    }

    fn diagnostic(&mut self, level: &str, message: String) -> Result<()> {
        self.output_event(OutputEvent::Diagnostic {
            level: level.to_string(),
            message,
        })
    }

    fn cancel_open_tools(&mut self) -> Result<()> {
        for (id, _) in self.open_tools.drain() {
            emit_tool_canceled(self.output_sink, ActivityId::new(id))?;
        }
        Ok(())
    }

    fn handle_agent_message(
        &mut self,
        connection: &mut AcpConnection,
        message: Value,
    ) -> Result<()> {
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match (
            method,
            message.get("id").filter(|id| !id.is_null()).cloned(),
        ) {
            ("session/update", None) => self
                .handle_session_update(message.pointer("/params/update").unwrap_or(&Value::Null)),
            ("session/request_permission", Some(id)) => self.handle_permission_request(
                connection,
                id,
                message.get("params").unwrap_or(&Value::Null),
            ),
            // File system and terminal capabilities are not advertised.
            (_, Some(id)) => connection.reply_error(
                id,
                JSONRPC_METHOD_NOT_FOUND,
                "method not supported by magi-code",
            ),
            _ => Ok(()),
        }
    }

    fn handle_session_update(&mut self, update: &Value) -> Result<()> {
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("agent_message_chunk") => {
                let Some(text) = update
                    .get("content")
                    .filter(|content| content.get("type").and_then(Value::as_str) == Some("text"))
                    .and_then(|content| content.get("text"))
                    .and_then(Value::as_str)
                else {
                    return Ok(());
                };
                if self.assistant_text.len() + text.len() > MAX_ASSISTANT_TEXT_BYTES {
                    bail!("Antigravity response exceeded {MAX_ASSISTANT_TEXT_BYTES} bytes");
                }
                self.assistant_text.push_str(text);
                match self.output_sink.as_deref_mut() {
                    Some(sink) => sink.assistant_delta(text),
                    None => Ok(()),
                }
            }
            Some("tool_call") | Some("tool_call_update") => self.observe_native_tool(update),
            Some("usage_update") => {
                let field = |name| {
                    update
                        .get(name)
                        .and_then(Value::as_u64)
                        .map(|value| usize::try_from(value).unwrap_or(usize::MAX))
                };
                match (field("used"), field("size")) {
                    (Some(current_tokens), Some(max_tokens)) => {
                        self.output_event(OutputEvent::ContextUsage {
                            current_tokens,
                            max_tokens,
                            reasoning_tokens: None,
                            source: ContextUsageSource::ProviderExact,
                            request_sequence: REQUEST_SEQUENCE,
                        })
                    }
                    _ => Ok(()),
                }
            }
            _ => Ok(()),
        }
    }

    /// Displays a native tool; Antigravity already ran it, so nothing is dispatched here.
    fn observe_native_tool(&mut self, update: &Value) -> Result<()> {
        let Some(id) = update
            .get("toolCallId")
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
        else {
            return Ok(());
        };
        match self.open_tools.get_mut(id) {
            Some(call) => {
                if let Some(arguments) = native_tool_arguments(update) {
                    call.arguments = arguments;
                }
            }
            None => {
                let call = ToolCall {
                    id: id.to_string(),
                    name: native_tool_name(update),
                    arguments: native_tool_arguments(update).unwrap_or_else(|| json!({})),
                };
                emit_tool_started(self.output_sink, 0, self.tool_count, &call)?;
                self.tool_count += 1;
                self.open_tools.insert(id.to_string(), call);
            }
        }
        let success = match update.get("status").and_then(Value::as_str) {
            Some("completed") => true,
            Some("failed") => false,
            _ => return Ok(()),
        };
        let Some(call) = self.open_tools.remove(id) else {
            return Ok(());
        };
        let result = ToolResult {
            tool_name: call.name.clone(),
            success,
            content: native_tool_output(update),
            metadata: json!({
                "native_engine": NATIVE_ENGINE,
                "kind": update.get("kind").and_then(Value::as_str),
            }),
            display: Default::default(),
        };
        self.persistence.try_record(
            SessionEventKind::ToolDisplayResult,
            json!({"call_id": call.id, "result": result}),
            self.output_sink,
        )?;
        emit_tool_finished(
            self.output_sink,
            ActivityId::new(call.id.clone()),
            &call,
            &result,
        )?;
        self.output_event(OutputEvent::ToolResult {
            summary: Box::new(tool_display_summary(&call, &result)),
            call: Box::new(call),
            result: Box::new(result),
            changed_paths: Vec::new(),
        })
    }

    /// Asks the user; only one-time allow or reject is ever selected.
    fn handle_permission_request(
        &mut self,
        connection: &mut AcpConnection,
        id: Value,
        params: &Value,
    ) -> Result<()> {
        let tool = params.get("toolCall").unwrap_or(&Value::Null);
        let option_id = |kind: &str| {
            params
                .get("options")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find(|option| option.get("kind").and_then(Value::as_str) == Some(kind))
                .and_then(|option| option.get("optionId").cloned())
        };
        let action = tool
            .get("title")
            .and_then(Value::as_str)
            .or_else(|| tool.get("kind").and_then(Value::as_str))
            .unwrap_or("run a native tool");
        let request = BashApprovalRequest::native_agent_permission(
            format!("Antigravity asks permission to: {action}"),
            permission_details(tool),
        );
        let decision = match self.output_sink.as_deref_mut() {
            Some(sink) => sink.request_bash_approval(request, &self.cancellation),
            None => Ok(false),
        };
        let selected = match decision {
            Ok(true) => option_id("allow_once"),
            Ok(false) => option_id("reject_once"),
            Err(error) if is_run_canceled(&error) => None,
            Err(error) => {
                connection.reply(id, json!({"outcome": {"outcome": "cancelled"}}))?;
                return Err(error);
            }
        };
        let outcome = match selected {
            Some(option_id) => json!({"outcome": "selected", "optionId": option_id}),
            None => json!({"outcome": "cancelled"}),
        };
        connection.reply(id, json!({"outcome": outcome}))
    }
}

fn current_model_id(result: &Value) -> Option<String> {
    result
        .pointer("/models/currentModelId")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn native_tool_name(update: &Value) -> String {
    let raw = update
        .get("name")
        .and_then(Value::as_str)
        .or_else(|| update.get("kind").and_then(Value::as_str))
        .unwrap_or("tool");
    let name: String = raw
        .chars()
        .take(64)
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    format!("antigravity_{name}")
}

fn native_tool_arguments(update: &Value) -> Option<Value> {
    let mut arguments = update
        .get("rawInput")
        .or_else(|| update.get("args"))
        .filter(|value| !value.is_null())
        .cloned();
    if let Some(title) = update.get("title").and_then(Value::as_str)
        && let Value::Object(map) = arguments.get_or_insert_with(|| json!({}))
    {
        map.entry("title").or_insert_with(|| title.into());
    }
    arguments
}

fn native_tool_output(update: &Value) -> String {
    let mut parts = Vec::new();
    for item in update
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match item.get("type").and_then(Value::as_str) {
            Some("content") => {
                if let Some(text) = item.pointer("/content/text").and_then(Value::as_str) {
                    parts.push(text.to_string());
                }
            }
            Some("diff") => parts.push(format!(
                "Edited {}",
                item.get("path").and_then(Value::as_str).unwrap_or("a file")
            )),
            _ => {}
        }
    }
    if parts.is_empty()
        && let Some(raw) = update.get("rawOutput").filter(|value| !value.is_null())
    {
        parts.push(raw.as_str().map_or_else(|| raw.to_string(), str::to_owned));
    }
    redact_sensitive_text(&sanitize_display_text(&truncate_chars(
        &parts.join("\n"),
        MAX_TOOL_RESULT_CHARS,
    )))
}

fn permission_details(tool: &Value) -> String {
    let mut lines = Vec::new();
    if let Some(kind) = tool.get("kind").and_then(Value::as_str) {
        lines.push(format!("Kind: {kind}"));
    }
    for location in tool
        .get("locations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(path) = location.get("path").and_then(Value::as_str) {
            lines.push(format!("Path: {path}"));
        }
    }
    for item in tool
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if item.get("type").and_then(Value::as_str) == Some("diff") {
            lines.push(format!(
                "Edit: {}",
                item.get("path").and_then(Value::as_str).unwrap_or("a file")
            ));
            if let Some(new_text) = item.get("newText").and_then(Value::as_str) {
                lines.push(truncate_chars(new_text, 1500));
            }
        }
    }
    if let Some(input) = tool.get("rawInput").filter(|value| !value.is_null()) {
        lines.push(serde_json::to_string_pretty(input).unwrap_or_else(|_| input.to_string()));
    }
    redact_sensitive_text(&truncate_chars(
        &lines.join("\n"),
        MAX_PERMISSION_DETAIL_CHARS,
    ))
}

/// Only fields `agy` reports; no estimate is added.
fn prompt_usage(response: &Value) -> Option<(Usage, NormalizedUsageSnapshot)> {
    let usage = response.get("usage")?;
    let field = |name| usage.get(name).and_then(Value::as_u64);
    let input = field("inputTokens")?;
    let output = field("outputTokens")?;
    let cache_read = field("cachedReadTokens");
    let cache_write = field("cachedWriteTokens");
    Some((
        Usage {
            input,
            output,
            cache_read: cache_read.unwrap_or(0),
            cache_write: cache_write.unwrap_or(0),
            total: field("totalTokens").unwrap_or(input.saturating_add(output)),
            reasoning_tokens: field("thoughtTokens"),
        },
        NormalizedUsageSnapshot {
            effective_input: input,
            output,
            cache_read: cache_read.unwrap_or(0),
            cache_write,
            cache_known: cache_read.is_some(),
        },
    ))
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    match text.char_indices().nth(max_chars) {
        Some((index, _)) => format!("{}…", &text[..index]),
        None => text.to_string(),
    }
}
