//! Private wire boundary, deliberately independent of runtime/display/session enums.
#[cfg(any(unix, windows))]
mod catalog;
#[cfg(any(unix, windows))]
mod discovery;
#[cfg(any(unix, windows))]
mod selection;
#[cfg(any(unix, windows))]
mod service;
#[cfg(any(unix, windows))]
mod sessions;
#[cfg(any(unix, windows))]
mod startup;
#[cfg(any(unix, windows))]
mod tool_cards;
#[cfg(any(unix, windows))]
mod transport;
#[cfg(any(unix, windows))]
mod turns;

#[cfg(any(unix, windows))]
use serde::Deserialize;
#[cfg(any(unix, windows))]
use serde_json::{Value, json};
#[cfg(any(unix, windows))]
use std::collections::HashSet;

#[cfg(any(unix, windows))]
const PROTOCOL: &str = "magi-code.local-agent";
#[cfg(any(unix, windows))]
const VERSION: u32 = 1;
#[cfg(any(unix, windows))]
const MAX_FRAME_BYTES: usize = 65_536;
#[cfg(any(unix, windows))]
const MAX_REQUESTS: usize = 4096;
#[cfg(any(unix, windows))]
const CAPABILITIES: [&str; 16] = [
    "initialize",
    "status",
    "shutdown",
    "session.create",
    "session.open",
    "session.list",
    "model.catalog",
    "selection.set",
    "history.page",
    "turn.start",
    "turn.cancel",
    "approval.answer",
    "session.discover",
    "model.catalog.status",
    "model.refresh",
    "operation.cancel",
];

#[derive(Debug)]
pub(crate) struct TransportStopped;

impl std::fmt::Display for TransportStopped {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("local-agent transport stopped")
    }
}

impl std::error::Error for TransportStopped {}

pub(crate) fn run() -> anyhow::Result<()> {
    #[cfg(any(unix, windows))]
    {
        // Fail silently: even a fixed stderr diagnostic could block child cleanup.
        transport::run().map_err(|_| TransportStopped.into())
    }
    #[cfg(not(any(unix, windows)))]
    anyhow::bail!("serve --stdio requires Unix or Windows pipes")
}

#[cfg(any(unix, windows))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    protocol: String,
    version: u32,
    id: String,
    method: String,
    params: Box<serde_json::value::RawValue>,
}

#[cfg(any(unix, windows))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Initialize {
    required_capabilities: Vec<String>,
    #[serde(default, deserialize_with = "present_client_tools")]
    client_tools: Option<Vec<crate::tools::client::Descriptor>>,
}

#[cfg(any(unix, windows))]
fn present_client_tools<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<crate::tools::client::Descriptor>>, D::Error> {
    Vec::<crate::tools::client::Descriptor>::deserialize(deserializer).map(Some)
}

#[cfg(any(unix, windows))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CancelOperation {
    request_id: String,
}

#[cfg(any(unix, windows))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyParams {}

#[cfg(any(unix, windows))]
fn empty_params(params: &serde_json::value::RawValue) -> bool {
    params.get().starts_with('{') && serde_json::from_str::<EmptyParams>(params.get()).is_ok()
}

#[cfg(any(unix, windows))]
struct Connection {
    instance_id: String,
    cwd: std::path::PathBuf,
    context_id: Option<String>,
    selection: Option<crate::providers::ProviderSelection>,
    selection_details: Option<Value>,
    startup: Option<startup::StartupWorker>,
    runtime: Option<startup::RuntimeContext>,
    session_worker: Option<sessions::SessionWorker>,
    turn_worker: Option<turns::TurnWorker>,
    session_request_id: Option<String>,
    session_id: Option<String>,
    initialize_request_id: Option<String>,
    startup_error: Option<&'static str>,
    initialized: bool,
    request_ids: HashSet<String>,
    negotiated_capabilities: HashSet<String>,
    sequence: u64,
    client_tools: Option<std::sync::Arc<crate::tools::client::Registry>>,
    bash_jobs: Option<crate::tools::bash_jobs::BashJobs>,
    // Jobs of the running work context, reaped like the attached conversation's jobs.
    service_jobs: Option<crate::tools::bash_jobs::BashJobs>,
}

#[cfg(any(unix, windows))]
impl Connection {
    fn new() -> anyhow::Result<Self> {
        let cwd = std::env::current_dir()?.canonicalize()?;
        Ok(Self {
            instance_id: uuid::Uuid::new_v4().to_string(),
            cwd,
            context_id: None,
            selection: None,
            selection_details: None,
            startup: None,
            runtime: None,
            session_worker: None,
            turn_worker: None,
            session_request_id: None,
            session_id: None,
            initialize_request_id: None,
            startup_error: None,
            initialized: false,
            request_ids: HashSet::new(),
            negotiated_capabilities: HashSet::new(),
            sequence: 0,
            client_tools: None,
            bash_jobs: None,
            service_jobs: None,
        })
    }

    fn response(&mut self, id: Option<&str>, result: Result<Value, &'static str>) -> Vec<u8> {
        self.sequence += 1;
        let mut frame = json!({
            "protocol": PROTOCOL, "version": VERSION, "type": "response",
            "instance_id": self.instance_id, "seq": self.sequence, "id": id,
        });
        match result {
            Ok(value) => frame["result"] = value,
            Err(code) => frame["error"] = json!({"code": code}),
        }
        let mut bytes = serde_json::to_vec(&frame).expect("wire values are serializable");
        bytes.push(b'\n');
        bytes
    }

    // The boolean requests connection closure after bounded output draining.
    fn receive(&mut self, frame: &[u8]) -> (Option<Vec<u8>>, bool) {
        if !bounded_json_depth(frame) {
            return (Some(self.response(None, Err("invalid_frame"))), false);
        }
        if frame.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
            return (Some(self.response(None, Err("invalid_request"))), false);
        }
        let request: Request = match serde_json::from_slice(frame) {
            Ok(request) => request,
            Err(_) => return (Some(self.response(None, Err("invalid_request"))), false),
        };
        if !valid_id(&request.id) || !valid_id(&request.method) {
            return (Some(self.response(None, Err("invalid_request"))), false);
        }
        let id = Some(request.id.as_str());
        if request.protocol != PROTOCOL || request.version != VERSION {
            return (Some(self.response(id, Err("protocol_mismatch"))), true);
        }
        if self.request_ids.contains(&request.id) {
            return (Some(self.response(id, Err("duplicate_id"))), false);
        }
        if self.request_ids.len() == MAX_REQUESTS {
            return (Some(self.response(id, Err("request_limit"))), true);
        }
        self.request_ids.insert(request.id.clone());
        let result = match request.method.as_str() {
            "shutdown" if empty_params(&request.params) => {
                return (
                    Some(self.response(id, Ok(json!({"state": "stopping"})))),
                    true,
                );
            }
            "initialize" => match self.initialize(&request.params) {
                Ok(()) => {
                    self.initialize_request_id = Some(request.id.clone());
                    return (None, false);
                }
                Err(code) => Err(code),
            },
            "session.create"
            | "session.open"
            | "session.list"
            | "history.page"
            | "session.discover"
            | "model.catalog.status"
            | "model.refresh"
            | "model.catalog"
            | "service.turn.start"
            | "service.attempt.get"
            | "selection.set" => {
                match self.start_session_request(&request.method, &request.params) {
                    Ok(()) => {
                        self.session_request_id = Some(request.id.clone());
                        return (None, false);
                    }
                    Err(code) => Err(code),
                }
            }
            "operation.cancel" => self.cancel_operation(&request.params),
            "turn.start" => self.start_turn(&request.params),
            "turn.cancel" => self.cancel_turn(&request.params),
            "approval.answer" => self.answer_approval(&request.params),
            "client.tool.result" => self.answer_client_tool(&request.params),
            "status" if !self.initialized => Err("not_initialized"),
            "status" if empty_params(&request.params) => Ok(self.status()),
            "status" | "shutdown" => Err("invalid_params"),
            _ => Err("unsupported_method"),
        };
        (Some(self.response(id, result)), false)
    }

    fn initialize(&mut self, params: &serde_json::value::RawValue) -> Result<(), &'static str> {
        if self.initialized {
            return Err("already_initialized");
        }
        if !params.get().starts_with('{') {
            return Err("invalid_params");
        }
        let params: Initialize =
            serde_json::from_str(params.get()).map_err(|_| "invalid_params")?;
        let client_tools_enabled = params
            .required_capabilities
            .iter()
            .any(|name| name == "client.tools");
        let service_turns = params
            .required_capabilities
            .iter()
            .any(|name| name == service::CAPABILITY);
        let limit = if client_tools_enabled { 18 } else { 16 } + usize::from(service_turns);
        if params.required_capabilities.len() > limit
            || params
                .required_capabilities
                .iter()
                .any(|name| !valid_id(name))
        {
            return Err("invalid_params");
        }
        if params.required_capabilities.iter().any(|name| {
            name != "tool.cards"
                && name != "client.tools"
                && name != service::CAPABILITY
                && !CAPABILITIES.contains(&name.as_str())
        }) {
            return Err("unsupported_capability");
        }
        let registry = match (client_tools_enabled, params.client_tools) {
            (true, Some(tools)) => Some(std::sync::Arc::new(crate::tools::client::Registry::new(
                tools,
            )?)),
            (false, None) => None,
            _ => return Err("invalid_params"),
        };
        self.negotiated_capabilities = params.required_capabilities.into_iter().collect();
        self.startup =
            Some(startup::StartupWorker::start(self.cwd.clone()).map_err(|_| "startup_failed")?);
        self.client_tools = registry;
        self.initialized = true;
        Ok(())
    }

    fn initialization_result(&self) -> Value {
        let mut result = json!({
            "capabilities": CAPABILITIES,
            "limits": {
                "frame_bytes": MAX_FRAME_BYTES, "json_depth": 32, "id_bytes": 64,
                "prompt_bytes": 16_384, "history_page_bytes": 32_768,
                "history_page_entries": 100, "content_chunk_bytes": 16_384,
                "pending_responses": 32, "requests_per_child": MAX_REQUESTS,
                "output_deadline_ms": 2000,
                "discovery_page_bytes": 32_768, "discovery_page_entries": 100,
                "discovery_directory_entries": 4096, "discovery_sessions": 256,
                "discovery_session_bytes": 8 * 1024 * 1024, "discovery_session_lines": 10_000,
                "discovery_scan_bytes": 64 * 1024 * 1024, "discovery_scan_lines": 100_000,
                "discovery_scan_ms": 2000, "discovery_title_bytes": 256,
                "catalog_page_bytes": 32_768, "catalog_page_entries": 100,
                "catalog_providers": 32, "catalog_models": 2048,
                "catalog_file_bytes": 1024 * 1024, "catalog_scan_bytes": 8 * 1024 * 1024,
                "catalog_snapshot_bytes": 1024 * 1024, "catalog_string_bytes": 256,
                "catalog_scan_ms": 2000, "selection_append_bytes": 4096,
            },
            "status": self.status(),
        });
        if self.negotiated_capabilities.contains("session.discover") {
            result["extensions"]["session.discover"] = json!({
                "consistency":"provisional_until_complete", "ordering":"directory",
                "step_directory_entries":256,"step_lines":10_000,"step_bytes":8 * 1024 * 1024,
                "record_bytes":8 * 1024 * 1024,"step_ms":2000,
                "page_entries":100,"page_bytes":32_768,
            });
        }
        if self.negotiated_capabilities.contains("model.refresh") {
            result["extensions"]["model.refresh"] = json!({
                "providers_per_request":1,"cache_bytes":1024 * 1024,
                "models":2048,"preferences":"unchanged",
            });
        }
        if self.negotiated_capabilities.contains("tool.cards") {
            result["capabilities"]
                .as_array_mut()
                .expect("capability list")
                .push(json!("tool.cards"));
            result["extensions"]["tool.cards"] = tool_cards::descriptor();
        }
        if let Some(registry) = &self.client_tools {
            result["capabilities"]
                .as_array_mut()
                .expect("capability list")
                .push(json!("client.tools"));
            let descriptor = registry.descriptor();
            result["client_tools"] =
                json!({"tools":descriptor["tools"],"limits":descriptor["limits"]});
            result["extensions"]["client.tools"] = descriptor;
        }
        if self.negotiated_capabilities.contains(service::CAPABILITY) {
            result["capabilities"]
                .as_array_mut()
                .expect("capability list")
                .push(json!(service::CAPABILITY));
            result["extensions"][service::CAPABILITY] = service::descriptor();
        }
        result
    }

    fn status(&self) -> Value {
        let service_run = self
            .turn_worker
            .as_ref()
            .and_then(|worker| worker.attempt_key.as_ref().map(|key| (key, worker)));
        let mut status = json!({
            "state": if self.initialize_request_id.is_some() { "starting" } else if self.startup_error.is_some() { "failed" } else if self.turn_worker.is_some() { "running" } else { "idle" },
            "readiness": if self.initialize_request_id.is_some() { "initializing" } else { self.startup_error.unwrap_or("ready") },
            "provider": self.selection.as_ref().and_then(|selection| safe_name(&selection.provider)),
            "model": self.selection.as_ref().and_then(|selection| safe_name(&selection.model)),
            "selection": self.selection_details,
            "standard_speed_forced": crate::providers::standard_speed_forced(),
            "capability_restrictions": {
                "skills_disabled": crate::config::skills_disabled(),
                "mcp_disabled": crate::config::mcp_disabled(),
                "subagents_disabled": crate::config::subagents_disabled(),
            },
            "context_id": self.context_id, "session_id": self.session_id,
            "run_id": self.turn_worker.as_ref().filter(|w| w.attempt_key.is_none()).map(|w| &w.run_id),
        });
        // Never pair the attached session with a run that belongs to a work context.
        if self.negotiated_capabilities.contains(service::CAPABILITY) {
            status["service_run"] = json!(service_run.map(|(key, worker)| json!({
                "attempt_key": key, "work_session_id": worker.session_id, "run_id": worker.run_id,
            })));
        }
        status
    }

    fn poll_startup(&mut self) -> Option<Vec<u8>> {
        let loaded = self.startup.as_mut()?.poll()?;
        self.context_id = loaded.context_id;
        self.selection = loaded.selection;
        let id = self.initialize_request_id.take()?;
        let result = match loaded.result {
            Ok(mut runtime) => {
                runtime.rich_cards = self.negotiated_capabilities.contains("tool.cards");
                self.selection_details = Some(runtime.selection_details.clone());
                self.runtime = Some(runtime);
                Ok(self.initialization_result())
            }
            Err(code) => {
                self.startup_error = Some(code);
                Err(code)
            }
        };
        Some(self.response(Some(&id), result))
    }

    fn cancel_operation(
        &mut self,
        params: &serde_json::value::RawValue,
    ) -> Result<Value, &'static str> {
        if !self.negotiated_capabilities.contains("operation.cancel") {
            return Err("unsupported_capability");
        }
        let params: CancelOperation = turns::parse(params)?;
        if !valid_id(&params.request_id) {
            return Err("invalid_params");
        }
        if self.session_request_id.as_ref() != Some(&params.request_id) {
            return Err("operation_missing");
        }
        self.session_worker
            .as_ref()
            .ok_or("operation_missing")?
            .cancel();
        Ok(json!({"state":"cancelling","request_id":params.request_id}))
    }

    fn start_session_request(
        &mut self,
        method: &str,
        params: &serde_json::value::RawValue,
    ) -> Result<(), &'static str> {
        if self.initialize_request_id.is_some()
            && matches!(method, "model.catalog" | "selection.set")
        {
            return Err("busy");
        }
        if !self.initialized || self.initialize_request_id.is_some() {
            return Err("not_initialized");
        }
        if let Some(code) = self.startup_error {
            return Err(code);
        }
        if self.session_worker.is_some() {
            return Err("busy");
        }
        if matches!(
            method,
            "session.discover" | "model.catalog.status" | "model.refresh"
        ) && !self.negotiated_capabilities.contains(method)
        {
            return Err("unsupported_capability");
        }
        if method.starts_with("service.")
            && !self.negotiated_capabilities.contains(service::CAPABILITY)
        {
            return Err("unsupported_method");
        }
        let action = sessions::Action::parse(method, params)?;
        let runtime = self.runtime.take().ok_or("busy")?;
        match sessions::SessionWorker::start(runtime, action) {
            Ok(worker) => {
                self.session_worker = Some(worker);
                Ok(())
            }
            Err((runtime, code)) => {
                self.runtime = Some(*runtime);
                Err(code)
            }
        }
    }

    fn poll_session(&mut self) -> Option<Vec<u8>> {
        let (mut runtime, mut result) = self.session_worker.as_mut()?.poll()?;
        self.session_worker = None;
        self.session_id = runtime
            .attachment
            .as_ref()
            .map(|a| a.session.id().to_owned());
        self.bash_jobs = runtime
            .attachment
            .as_ref()
            .map(|attachment| attachment.bash_jobs.clone());
        self.selection = Some(
            crate::providers::ProviderSelection::from_config_without_auth(
                runtime.effective_config(),
            ),
        );
        self.selection_details = Some(runtime.selection_details.clone());
        if let Some(prepared) = &runtime.service {
            let jobs = prepared.attachment.bash_jobs.clone();
            match self.spawn_turn(runtime, String::new()) {
                Ok(_) => self.service_jobs = Some(jobs),
                Err((returned, code)) => {
                    runtime = *returned;
                    self.runtime = Some(runtime);
                    result = Err(code);
                }
            }
        } else {
            self.runtime = Some(runtime);
        }
        let id = self.session_request_id.take()?;
        Some(self.response(Some(&id), result))
    }

    fn require_ready(&self) -> Result<(), &'static str> {
        if !self.initialized || self.initialize_request_id.is_some() {
            return Err("not_initialized");
        }
        if let Some(code) = self.startup_error {
            return Err(code);
        }
        Ok(())
    }
    fn start_turn(&mut self, params: &serde_json::value::RawValue) -> Result<Value, &'static str> {
        self.require_ready()?;
        let params: turns::StartParams = turns::parse(params)?;
        if crate::sessions::validate_session_id(params.session_id.clone()).is_err()
            || params.session_id.len() > 64
            || params.prompt.len() > 16_384
            || params.prompt.trim().is_empty()
        {
            return Err("invalid_params");
        }
        if self.turn_worker.is_some() || self.session_worker.is_some() {
            return Err("busy");
        }
        let attached = self.session_id.as_ref().ok_or("session_missing")?;
        if attached != &params.session_id {
            return Err("stale_session");
        }
        let runtime = self.runtime.take().ok_or("busy")?;
        match self.spawn_turn(runtime, params.prompt) {
            Ok(run_id) => Ok(json!({"run_id":run_id,"accepted":true})),
            Err((runtime, code)) => {
                self.runtime = Some(*runtime);
                Err(code)
            }
        }
    }
    fn spawn_turn(
        &mut self,
        runtime: startup::RuntimeContext,
        prompt: String,
    ) -> Result<String, (Box<startup::RuntimeContext>, &'static str)> {
        let worker = turns::TurnWorker::start(
            runtime,
            prompt,
            self.negotiated_capabilities.contains("tool.cards"),
            self.client_tools
                .clone()
                .map(|registry| (registry, self.instance_id.clone())),
        )?;
        let run_id = worker.run_id.clone();
        self.turn_worker = Some(worker);
        Ok(run_id)
    }
    fn active_run(
        &self,
        session_id: &str,
        run_id: &str,
    ) -> Result<&turns::TurnWorker, &'static str> {
        self.require_ready()?;
        if !valid_id(session_id) || !valid_id(run_id) {
            return Err("invalid_params");
        }
        let worker = self.turn_worker.as_ref().ok_or("stale_run")?;
        if worker.session_id != session_id || worker.run_id != run_id {
            return Err("stale_run");
        }
        Ok(worker)
    }
    fn cancel_turn(&self, params: &serde_json::value::RawValue) -> Result<Value, &'static str> {
        let params: turns::RunParams = turns::parse(params)?;
        self.active_run(&params.session_id, &params.run_id)?
            .cancel();
        Ok(json!({"cancellation_requested":true}))
    }
    fn answer_client_tool(
        &self,
        params: &serde_json::value::RawValue,
    ) -> Result<Value, &'static str> {
        let registry = self.client_tools.as_ref().ok_or("unsupported_method")?;
        self.require_ready()?;
        registry.answer(turns::parse(params)?)?;
        Ok(json!({"accepted":true}))
    }
    fn answer_approval(&self, params: &serde_json::value::RawValue) -> Result<Value, &'static str> {
        let params: turns::AnswerParams = turns::parse(params)?;
        if !valid_id(&params.approval_id) {
            return Err("invalid_params");
        }
        self.active_run(&params.session_id, &params.run_id)
            .map_err(|code| {
                if code == "stale_run" {
                    "stale_approval"
                } else {
                    code
                }
            })?
            .answer(&params.approval_id, params.allow)?;
        Ok(json!({"recorded":true}))
    }
    fn event(&mut self, name: &str, data: Value) -> Vec<u8> {
        self.sequence += 1;
        let mut bytes = serde_json::to_vec(&json!({"protocol":PROTOCOL,"version":VERSION,"type":"event","instance_id":self.instance_id,"seq":self.sequence,"event":name,"data":data})).expect("wire values serializable");
        bytes.push(b'\n');
        bytes
    }
    fn poll_turn(&mut self) -> Option<Vec<u8>> {
        let worker = self.turn_worker.as_mut()?;
        if let Some(event) = worker.next_event() {
            return Some(self.event(event.name, event.data));
        }
        let (runtime, mut terminal) = worker.poll()?;
        terminal["session_id"] = json!(worker.session_id);
        terminal["run_id"] = json!(worker.run_id);
        self.turn_worker = None;
        self.service_jobs = None;
        self.selection_details = Some(runtime.selection_details.clone());
        self.runtime = Some(runtime);
        Some(self.event("run.finished", terminal))
    }
    fn cancel_startup(&self) {
        if let Some(worker) = &self.startup {
            worker.cancel();
        }
        if let Some(worker) = &self.session_worker {
            worker.cancel();
        }
        if let Some(worker) = &self.turn_worker {
            worker.shutdown();
        }
    }

    fn begin_shutdown(&mut self) -> Option<Vec<u8>> {
        self.cancel_startup();
        for jobs in [&self.bash_jobs, &self.service_jobs].into_iter().flatten() {
            jobs.request_shutdown();
        }
        if let Some(id) = self.initialize_request_id.take() {
            Some(self.response(Some(&id), Err("startup_cancelled")))
        } else {
            let id = self.session_request_id.take()?;
            Some(self.response(Some(&id), Err("operation_cancelled")))
        }
    }
}

#[cfg(any(unix, windows))]
impl Drop for Connection {
    fn drop(&mut self) {
        self.cancel_startup();
        // Jobs must be reaped before exit even if provider/MCP teardown detaches.
        for jobs in [&self.bash_jobs, &self.service_jobs].into_iter().flatten() {
            jobs.shutdown();
        }
        if let Some(worker) = self.startup.take() {
            worker.cleanup(
                self.runtime.take(),
                self.session_worker.take(),
                self.turn_worker.take(),
                std::time::Instant::now() + std::time::Duration::from_secs(2),
            );
        }
    }
}

#[cfg(any(unix, windows))]
fn safe_name(name: &str) -> Option<String> {
    let redacted = crate::output::redact_sensitive_text(name);
    (name.len() <= 256
        && !name.chars().any(char::is_control)
        && redacted == name
        && !crate::config::looks_like_secret_value(name))
    .then(|| name.to_owned())
}

#[cfg(any(unix, windows))]
fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

#[cfg(any(unix, windows))]
fn bounded_json_depth(bytes: &[u8]) -> bool {
    let (mut depth, mut quoted, mut escaped) = (0usize, false, false);
    for &byte in bytes {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
        } else {
            match byte {
                b'"' => quoted = true,
                b'{' | b'[' => {
                    depth += 1;
                    if depth > 32 {
                        return false;
                    }
                }
                b'}' | b']' => {
                    let Some(next) = depth.checked_sub(1) else {
                        return false;
                    };
                    depth = next;
                }
                _ => {}
            }
        }
    }
    depth == 0 && !quoted
}
