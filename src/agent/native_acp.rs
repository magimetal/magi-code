//! Native Google Antigravity turns over ACP (`agy acp`, JSON-RPC on stdio).
//!
//! Antigravity owns the model, auth, its native tools and compaction. magi-code only
//! displays observed activity, asks the user for native permissions and keeps a local
//! link to the native session. Host tools, hooks, system prompts and local history are
//! never sent to `agy`, and native tools are never dispatched through the host.

mod transport;

use super::{
    AgentOutputSink, AgentRunOutput, RequiredUserInputPersistenceError,
    runner::ProviderRunOptions,
    session_persistence::SessionPersistence,
    steering::AgentSteering,
    tool_lifecycle::{emit_tool_canceled, emit_tool_finished, emit_tool_started},
};
use crate::{
    cancellation::{AgentCancellation, AgentRunCanceled, is_run_canceled},
    config::{CustomProviderConfig, EffectiveConfig, Settings},
    output::{
        ActivityId, ContextUsageSource, NormalizedUsageSnapshot, OutputEvent, ToolResult,
        redact_sensitive_text, sanitize_display_text, tool_display_summary,
    },
    protection::approval::UserApprovalRequest,
    providers::{ToolCall, Usage},
    sessions::{NativeSessionLink, SessionEventKind, TurnStatus, is_valid_native_session_id},
};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};
use transport::{AcpConnection, RpcError, WaitPolicy};

const NATIVE_ENGINE: &str = crate::provider_ids::ANTIGRAVITY_NATIVE_ENGINE;
const ACP_PROTOCOL_VERSION: u64 = 1;
const MAX_ASSISTANT_TEXT_BYTES: usize = 8 * 1024 * 1024;
const MAX_TOOL_RESULT_CHARS: usize = 16 * 1024;
const MAX_PERMISSION_DETAIL_CHARS: usize = 4000;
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
    let settings = match options.settings.take() {
        Some(settings) => settings,
        None => crate::config::read_settings(&config.paths)?,
    };
    let ignored_controls = ignored_host_controls(&settings, options);
    let requested_model = config
        .model
        .as_deref()
        .map(str::trim)
        .filter(|model| !model.is_empty() && *model != crate::providers::DEFAULT_ANTIGRAVITY_MODEL)
        .map(str::to_owned);
    // Read before this turn's input is recorded, so the count covers earlier turns only.
    let (link, has_prior_turns) = match session {
        Some(session) => {
            let binding = crate::sessions::session_engine_binding(session)?;
            (
                binding.native_session(NATIVE_ENGINE).cloned(),
                binding.user_input_count() > 0,
            )
        }
        None => (None, false),
    };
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
        assistant_output_finished: false,
        reported_usage: None,
        open_tools: HashMap::new(),
        tool_count: 0,
    };
    turn.persistence
        .record_required(
            SessionEventKind::UserInput,
            json!({"text": prompt, "origin": options.prompt_origin.label(), "native_engine": NATIVE_ENGINE}),
        )
        .map_err(RequiredUserInputPersistenceError::new)?;
    if let Some(sink) = turn.output_sink.as_deref_mut() {
        sink.user_input_persisted()?;
        let text = prompt.to_string();
        sink.output_event(
            if options.prompt_origin == crate::output::UserPromptOrigin::Service {
                OutputEvent::AutomaticUserPrompt { text }
            } else {
                OutputEvent::UserPrompt { text }
            },
        )?;
    }
    if !ignored_controls.is_empty() {
        turn.diagnostic(
            "warning",
            format!(
                "Antigravity runs its own native tools, so these magi-code controls do not apply to this turn: {}. Antigravity still asks for permission before its native tools run",
                ignored_controls.join(", ")
            ),
        )?;
    }
    match turn.run(
        prompt,
        cwd,
        &config.custom_providers,
        link,
        has_prior_turns,
        requested_model,
    ) {
        Ok(output) => Ok(output),
        Err(error) => {
            turn.finish_unsuccessful(&error);
            Err(error)
        }
    }
}

/// Host controls that do not reach native Antigravity tools; listed so users do not think
/// they still guard the turn.
fn ignored_host_controls(
    settings: &Settings,
    options: &ProviderRunOptions<'_, '_>,
) -> Vec<&'static str> {
    let hooks = &settings.hooks;
    let hook_lists = [
        &hooks.before_tool,
        &hooks.after_tool,
        &hooks.after_assistant,
        &hooks.after_reasoning,
    ];
    let mcp_configured = options.mcp.as_ref().is_some_and(|mcp| {
        !mcp.lock()
            .unwrap_or_else(|p| p.into_inner())
            .statuses()
            .is_empty()
    });
    [
        (
            hooks.enabled && hook_lists.iter().any(|list| !list.is_empty()),
            "hooks",
        ),
        (settings.jev.bash_protection.enabled, "Jev bash protection"),
        (
            options.selected_primary_agent.is_some(),
            "the selected primary agent",
        ),
        (mcp_configured, "MCP servers"),
        (options.client_tools.is_some(), "client tools"),
    ]
    .into_iter()
    .filter_map(|(active, name)| active.then_some(name))
    .collect()
}

struct NativeTurn<'run, 'sink> {
    output_sink: &'run mut Option<&'sink mut dyn AgentOutputSink>,
    persistence: SessionPersistence<'run>,
    cancellation: AgentCancellation,
    assistant_text: String,
    /// Set once the final assistant output is shown and saved, so failure cleanup does not
    /// repeat it.
    assistant_output_finished: bool,
    /// Usage `agy` reported for the prompt; kept for cancellation and failure cleanup.
    reported_usage: Option<Usage>,
    open_tools: HashMap<String, ToolCall>,
    tool_count: usize,
}

impl NativeTurn<'_, '_> {
    fn run(
        &mut self,
        prompt: &str,
        cwd: &Path,
        custom_providers: &BTreeMap<String, CustomProviderConfig>,
        link: Option<NativeSessionLink>,
        has_prior_turns: bool,
        requested_model: Option<String>,
    ) -> Result<AgentRunOutput> {
        let cwd_text = cwd
            .to_str()
            .context("Antigravity requires a UTF-8 workspace path")?;
        let mut connection = AcpConnection::spawn(cwd, custom_providers)?;
        let initialized = self
            .request(
                &mut connection,
                "initialize",
                json!({
                    "protocolVersion": ACP_PROTOCOL_VERSION,
                    "clientCapabilities": {
                        "fs": {"readTextFile": false, "writeTextFile": false},
                        "terminal": false,
                    },
                    "clientInfo": {"name": "magi-code", "version": env!("CARGO_PKG_VERSION")},
                }),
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
        // Model saved in the native session link, so the link is saved again only on change.
        let (native_session_id, mut model, saved_link_model) = match link {
            Some(link) => {
                let mut params = session_params;
                params["sessionId"] = link.native_session_id.clone().into();
                let resumed = self
                    .request(&mut connection, "session/resume", params, WaitPolicy::Setup)?
                    .map_err(|error| {
                        auth_required_error(&error).unwrap_or_else(|| anyhow!(
                            "could not resume Antigravity session {}: {error}. magi-code did not start a new native session, so earlier Antigravity context was not dropped silently; start a new magi-code session to continue with a fresh Antigravity session",
                            link.native_session_id
                        ))
                    })?;
                let model = current_model_id(&resumed).or_else(|| link.model.clone());
                (link.native_session_id, model, link.model)
            }
            None => {
                let created = self
                    .request(
                        &mut connection,
                        "session/new",
                        session_params,
                        WaitPolicy::Setup,
                    )?
                    .map_err(|error| {
                        auth_required_error(&error).unwrap_or_else(|| {
                            anyhow!("could not start an Antigravity session: {error}")
                        })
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
                // Save the link before any later setup step can fail, so the created native
                // session is resumed next turn instead of orphaned.
                let model = current_model_id(&created);
                self.record_native_session_link(&id, &model)?;
                (id, model.clone(), model)
            }
        };
        if let Some(requested) =
            requested_model.filter(|requested| model.as_ref() != Some(requested))
        {
            match self.request(
                &mut connection,
                "session/set_model",
                json!({"sessionId": native_session_id, "modelId": requested}),
                WaitPolicy::Setup,
            )? {
                Ok(_) => model = Some(requested),
                Err(error) if error.code == JSONRPC_INVALID_PARAMS => bail!(
                    "Antigravity model '{requested}' is unavailable for this account ({error}); refresh the catalog in /settings → Models and select a listed model. No other model was used"
                ),
                Err(error) => bail!("could not select Antigravity model '{requested}': {error}"),
            }
        }
        if saved_link_model != model {
            self.record_native_session_link(&native_session_id, &model)?;
        }
        let response = self
            .request(
                &mut connection,
                "session/prompt",
                json!({"sessionId": native_session_id, "prompt": [{"type": "text", "text": prompt}]}),
                WaitPolicy::Prompt {
                    session_id: &native_session_id,
                },
            )?
            .map_err(|error| {
                // ACP answers a cancelled prompt with stopReason "cancelled"; an error reply
                // after session/cancel still ends the turn as cancelled, not failed.
                if self.cancellation.is_canceled() {
                    AgentRunCanceled.into()
                } else {
                    anyhow!("Antigravity prompt failed: {error}")
                }
            })?;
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
        self.reported_usage = usage.clone();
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
            let recorded = self.persistence.try_record(
                SessionEventKind::AssistantOutput,
                json!({"text": text, "usage": usage}),
                self.output_sink,
            );
            // Set after the save attempt, so failure cleanup neither repeats nor skips it.
            self.assistant_output_finished = true;
            recorded?;
        }
        self.persistence
            .record_terminal_status(TurnStatus::Complete, &text, self.output_sink)?;
        Ok(AgentRunOutput {
            text,
            total_tokens: usage
                .as_ref()
                .map(|usage| usage.total)
                .filter(|total| *total != 0),
            usage,
            ..Default::default()
        })
    }

    /// Keeps partial output visible and durable after cancellation or failure.
    fn finish_unsuccessful(&mut self, error: &anyhow::Error) {
        let _ = self.cancel_open_tools();
        let text = self.assistant_text.clone();
        if !self.assistant_output_finished && !text.trim().is_empty() {
            self.assistant_output_finished = true;
            let _ = self.output_event(OutputEvent::AssistantComplete { text: text.clone() });
            let _ = self.persistence.try_record(
                SessionEventKind::AssistantOutput,
                json!({"text": text, "usage": self.reported_usage}),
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

    /// Sends one ACP request; agent messages that arrive meanwhile are handled by this turn.
    fn request(
        &mut self,
        connection: &mut AcpConnection,
        method: &str,
        params: Value,
        policy: WaitPolicy<'_>,
    ) -> Result<std::result::Result<Value, RpcError>> {
        let cancellation = self.cancellation.clone();
        connection.request(
            method,
            params,
            &cancellation,
            &mut |connection, message| self.handle_agent_message(connection, message),
            policy,
        )
    }

    fn diagnostic(&mut self, level: &str, message: String) -> Result<()> {
        self.output_event(OutputEvent::Diagnostic {
            level: level.to_string(),
            message,
        })
    }

    fn record_native_session_link(
        &mut self,
        native_session_id: &str,
        model: &Option<String>,
    ) -> Result<()> {
        self.persistence
            .record_required(
                SessionEventKind::NativeAgentSession,
                json!({"engine": NATIVE_ENGINE, "native_session_id": native_session_id, "model": model}),
            )
            .context("could not save the Antigravity session link; the prompt was not sent")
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
            // Native calls never become ToolCall events (those replay to providers), so the
            // arguments ride with the display result for history replay.
            json!({"call_id": call.id, "arguments": call.arguments, "result": result}),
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
        let request = UserApprovalRequest::native_agent_permission(
            format!("Antigravity asks permission to: {action}"),
            permission_details(tool),
        );
        let decision = match self.output_sink.as_deref_mut() {
            Some(sink) => sink.request_user_approval(request, &self.cancellation),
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

fn auth_required_error(error: &RpcError) -> Option<anyhow::Error> {
    (error.code == ACP_AUTH_REQUIRED).then(|| {
        anyhow!(
            "Antigravity is not signed in ({error}); run `agy` once and complete Google sign-in"
        )
    })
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

/// Only fields `agy` reports; no estimate is added. A missing total stays 0, which means
/// unknown, as for host providers.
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
            total: field("totalTokens").unwrap_or(0),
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
