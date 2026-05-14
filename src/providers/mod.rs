use crate::config::{ConfigError, EffectiveConfig};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
};

pub const OPENAI_PROVIDER: &str = "openai";
pub const OPENAI_CODEX_PROVIDER: &str = "openai-codex";
pub const DEFAULT_CODEX_MODEL: &str = "gpt-5.5";
pub const OPENAI_RESPONSES_URL: &str = "https://api.openai.com/v1/responses";
pub const CODEX_RESPONSES_URL: &str = "https://chatgpt.com/backend-api/codex/responses";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSelection {
    pub provider: String,
    pub model: String,
}

impl ProviderSelection {
    pub fn from_config(config: &EffectiveConfig) -> Result<Self, ConfigError> {
        let provider = config
            .provider
            .clone()
            .unwrap_or_else(|| OPENAI_CODEX_PROVIDER.to_string());
        let model = config
            .model
            .clone()
            .unwrap_or_else(|| DEFAULT_CODEX_MODEL.to_string());
        if config
            .auth
            .as_ref()
            .is_none_or(|auth| !auth.is_configured())
        {
            return Err(ConfigError::MissingAuth {
                provider: provider.clone(),
            });
        }
        Ok(Self { provider, model })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum MessageRole {
    System,
    User,
    Assistant,
    Tool,
}

impl MessageRole {
    fn as_api_str(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: MessageRole,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::System,
            content: content.into(),
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::User,
            content: content.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderToolResult {
    pub call_id: String,
    pub tool_name: String,
    pub success: bool,
    pub output: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ProviderEvent {
    TextDelta(String),
    ToolCall(ToolCall),
    ResponseItem(Value),
    Usage(Usage),
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub response_items: Vec<Value>,
    pub tool_results: Vec<ProviderToolResult>,
    pub stream: bool,
}

impl ProviderRequest {
    pub fn new(model: impl Into<String>, messages: Vec<ChatMessage>) -> Self {
        Self {
            model: model.into(),
            messages,
            response_items: Vec::new(),
            tool_results: Vec::new(),
            stream: true,
        }
    }

    pub fn with_response_items(mut self, response_items: Vec<Value>) -> Self {
        self.response_items = response_items;
        self
    }

    pub fn with_tool_results(mut self, tool_results: Vec<ProviderToolResult>) -> Self {
        self.tool_results = tool_results;
        self
    }
}

pub trait Provider: Send + Sync {
    fn stream(
        &self,
        request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent),
    ) -> anyhow::Result<()>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub body: Value,
}

pub trait HttpTransport {
    fn stream_json(
        &self,
        request: HttpRequest,
        on_chunk: &mut dyn FnMut(&str),
    ) -> anyhow::Result<()>;
}

#[derive(Debug, Clone)]
pub struct OpenAiResponsesProvider<T> {
    model: String,
    api_key: String,
    transport: T,
}

impl<T> OpenAiResponsesProvider<T> {
    pub fn new(model: impl Into<String>, api_key: impl Into<String>, transport: T) -> Self {
        Self {
            model: model.into(),
            api_key: api_key.into(),
            transport,
        }
    }

    pub fn build_http_request(&self, request: &ProviderRequest) -> HttpRequest {
        HttpRequest {
            method: "POST".to_string(),
            url: OPENAI_RESPONSES_URL.to_string(),
            headers: sse_json_headers(&self.api_key),
            body: openai_responses_body(&self.model, request),
        }
    }
}

impl<T: HttpTransport + Send + Sync> Provider for OpenAiResponsesProvider<T> {
    fn stream(
        &self,
        request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent),
    ) -> anyhow::Result<()> {
        stream_with_transport(&self.transport, self.build_http_request(&request), on_event)
    }
}

#[derive(Debug, Clone)]
pub struct OpenAiCodexProvider<T> {
    model: String,
    access_token: String,
    account_id: Option<String>,
    transport: T,
}

impl<T> OpenAiCodexProvider<T> {
    pub fn new(
        model: impl Into<String>,
        access_token: impl Into<String>,
        account_id: Option<String>,
        transport: T,
    ) -> Self {
        Self {
            model: model.into(),
            access_token: access_token.into(),
            account_id,
            transport,
        }
    }

    pub fn build_http_request(&self, request: &ProviderRequest) -> anyhow::Result<HttpRequest> {
        let account_id = self
            .account_id
            .clone()
            .or_else(|| extract_chatgpt_account_id(&self.access_token).ok())
            .ok_or_else(|| anyhow::anyhow!("missing ChatGPT account id for provider 'openai-codex'; import provider-keyed OAuth auth with accountId or a JWT access token containing https://api.openai.com/auth.chatgpt_account_id"))?;
        Ok(HttpRequest {
            method: "POST".to_string(),
            url: CODEX_RESPONSES_URL.to_string(),
            headers: codex_sse_headers(&self.access_token, &account_id),
            body: codex_responses_body(&self.model, request),
        })
    }
}

impl<T: HttpTransport + Send + Sync> Provider for OpenAiCodexProvider<T> {
    fn stream(
        &self,
        request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent),
    ) -> anyhow::Result<()> {
        let http_request = self.build_http_request(&request)?;
        stream_with_transport(&self.transport, http_request, on_event)
    }
}

fn stream_with_transport<T: HttpTransport>(
    transport: &T,
    http_request: HttpRequest,
    on_event: &mut dyn FnMut(ProviderEvent),
) -> anyhow::Result<()> {
    let mut parser = StreamParser::default();
    transport.stream_json(http_request, &mut |chunk| {
        for event in parser.push_chunk(chunk) {
            on_event(event);
        }
    })?;
    for event in parser.finish() {
        on_event(event);
    }
    Ok(())
}

#[derive(Debug, Clone, Default)]
pub struct ReqwestHttpTransport;

impl HttpTransport for ReqwestHttpTransport {
    fn stream_json(
        &self,
        request: HttpRequest,
        on_chunk: &mut dyn FnMut(&str),
    ) -> anyhow::Result<()> {
        let client = reqwest::blocking::Client::new();
        let mut builder = client.post(&request.url);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        let response = builder.json(&request.body).send()?;
        if !response.status().is_success() {
            let status = response.status();
            let body = redact_response_body(&response.text().unwrap_or_default());
            anyhow::bail!(
                "provider request failed for {} with status {status}: {body}",
                request.url
            );
        }
        let mut response = response;
        let mut buffer = [0_u8; 8192];
        let mut pending_utf8 = Vec::new();
        loop {
            let read = response.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            dispatch_utf8_bytes(&mut pending_utf8, &buffer[..read], on_chunk)?;
        }
        if !pending_utf8.is_empty() {
            let chunk = std::str::from_utf8(&pending_utf8)?;
            on_chunk(chunk);
        }
        Ok(())
    }
}

fn dispatch_utf8_bytes(
    pending: &mut Vec<u8>,
    bytes: &[u8],
    on_chunk: &mut dyn FnMut(&str),
) -> anyhow::Result<()> {
    pending.extend_from_slice(bytes);
    match std::str::from_utf8(pending) {
        Ok(chunk) => {
            on_chunk(chunk);
            pending.clear();
            Ok(())
        }
        Err(error) => {
            let valid_up_to = error.valid_up_to();
            if valid_up_to > 0 {
                let valid = std::str::from_utf8(&pending[..valid_up_to])?;
                on_chunk(valid);
                pending.drain(..valid_up_to);
            }
            if error.error_len().is_some() {
                anyhow::bail!("provider stream contained invalid UTF-8");
            }
            Ok(())
        }
    }
}

fn sse_json_headers(token: &str) -> BTreeMap<String, String> {
    BTreeMap::from([
        ("authorization".to_string(), format!("Bearer {token}")),
        ("accept".to_string(), "text/event-stream".to_string()),
        ("content-type".to_string(), "application/json".to_string()),
        ("user-agent".to_string(), "magi-code/0.1".to_string()),
    ])
}

fn codex_sse_headers(token: &str, account_id: &str) -> BTreeMap<String, String> {
    let mut headers = sse_json_headers(token);
    headers.insert("chatgpt-account-id".to_string(), account_id.to_string());
    headers.insert("originator".to_string(), "pi".to_string());
    headers.insert(
        "openai-beta".to_string(),
        "responses=experimental".to_string(),
    );
    headers
}

pub fn extract_chatgpt_account_id(access_token: &str) -> anyhow::Result<String> {
    let payload = access_token
        .split('.')
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("Codex access token is not a JWT"))?;
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload)?;
    let value: Value = serde_json::from_slice(&decoded)?;
    value
        .get("https://api.openai.com/auth.chatgpt_account_id")
        .and_then(Value::as_str)
        .or_else(|| {
            value
                .get("https://api.openai.com/auth")
                .and_then(|auth| auth.get("chatgpt_account_id"))
                .and_then(Value::as_str)
        })
        .filter(|id| !id.is_empty())
        .map(ToString::to_string)
        .ok_or_else(|| anyhow::anyhow!("Codex access token is missing ChatGPT account id claim"))
}

fn redact_response_body(body: &str) -> String {
    let mut text = body.to_string();
    for marker in ["sk-", "eyJ"] {
        if let Some(index) = text.find(marker) {
            text.replace_range(index..text.len().min(index + 32), "<redacted>");
        }
    }
    text
}

fn openai_responses_body(model: &str, request: &ProviderRequest) -> Value {
    let mut input = request
        .messages
        .iter()
        .map(|message| {
            json!({
                "role": message.role.as_api_str(),
                "content": message.content,
            })
        })
        .collect::<Vec<_>>();

    // Responses API tool continuations require prior response items (reasoning
    // and function_call) followed by matching function_call_output items.
    // Keep this isolated so transport tests catch API-shape adjustments without
    // changing AgentSession orchestration.
    append_response_items_and_tool_results(&mut input, request);

    let mut body = json!({
        "model": model,
        "stream": request.stream,
        "input": input,
        "tools": mvp_tool_definitions()
    });
    insert_default_reasoning(&mut body, model);
    body
}

fn codex_responses_body(model: &str, request: &ProviderRequest) -> Value {
    let instructions = request
        .messages
        .iter()
        .filter(|message| message.role == MessageRole::System)
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut input = request
        .messages
        .iter()
        .filter(|message| message.role != MessageRole::System)
        .map(|message| {
            json!({
                "role": message.role.as_api_str(),
                "content": message.content,
            })
        })
        .collect::<Vec<_>>();
    append_response_items_and_tool_results(&mut input, request);
    let mut body = json!({
        "model": model,
        "store": false,
        "stream": true,
        "instructions": instructions,
        "input": input,
        "text": {"verbosity": "low"},
        "include": ["reasoning.encrypted_content"],
        "tools": mvp_tool_definitions(),
        "tool_choice": "auto",
        "parallel_tool_calls": true
    });
    insert_default_reasoning(&mut body, model);
    body
}

fn append_response_items_and_tool_results(input: &mut Vec<Value>, request: &ProviderRequest) {
    input.extend(request.response_items.iter().cloned());
    let missing_tool_results = request
        .tool_results
        .iter()
        .filter(|result| !has_function_call_output(input, &result.call_id))
        .map(provider_tool_result_item)
        .collect::<Vec<_>>();
    input.extend(missing_tool_results);
}

fn provider_tool_result_item(result: &ProviderToolResult) -> Value {
    json!({
        "type": "function_call_output",
        "call_id": result.call_id,
        "output": result.output,
    })
}

fn has_function_call_output(input: &[Value], call_id: &str) -> bool {
    input.iter().any(|item| {
        item.get("type").and_then(Value::as_str) == Some("function_call_output")
            && item.get("call_id").and_then(Value::as_str) == Some(call_id)
    })
}

fn insert_default_reasoning(body: &mut Value, model: &str) {
    if supports_reasoning_effort(model) {
        body["reasoning"] = json!({"effort": "medium"});
    }
}

fn supports_reasoning_effort(model: &str) -> bool {
    model.starts_with("gpt-5") || model.starts_with('o')
}

fn mvp_tool_definitions() -> Value {
    json!([
        {
            "type": "function",
            "name": "read",
            "description": "Read a UTF-8 text file under the current working directory with optional 1-based line offset and limit.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "offset": {"type": "integer", "minimum": 1},
                    "limit": {"type": "integer", "minimum": 1}
                },
                "required": ["path"],
                "additionalProperties": false
            }
        },
        {
            "type": "function",
            "name": "bash",
            "description": "Run a non-interactive shell command in the current working directory and return stdout, stderr, and exit code.",
            "parameters": {
                "type": "object",
                "properties": {
                    "command": {"type": "string"},
                    "timeout": {"type": "integer", "minimum": 1, "maximum": 300}
                },
                "required": ["command"],
                "additionalProperties": false
            }
        },
        {
            "type": "function",
            "name": "edit",
            "description": "Apply exact unique non-overlapping text replacements to one UTF-8 file under the current working directory.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "edits": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "oldText": {"type": "string"},
                                "newText": {"type": "string"}
                            },
                            "required": ["oldText", "newText"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["path", "edits"],
                "additionalProperties": false
            }
        },
        {
            "type": "function",
            "name": "write",
            "description": "Create parent directories as needed and write full UTF-8 content to a file under the current working directory.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "content": {"type": "string"}
                },
                "required": ["path", "content"],
                "additionalProperties": false
            }
        },
        {
            "type": "function",
            "name": "ffgrep",
            "description": "Search files under the current working directory using ripgrep when available, otherwise a Rust regex walker.",
            "parameters": {
                "type": "object",
                "properties": {
                    "pattern": {"type": "string"},
                    "path": {"type": "string"},
                    "limit": {"type": "integer", "minimum": 1},
                    "context": {"type": "integer", "minimum": 0}
                },
                "required": ["pattern"],
                "additionalProperties": false
            }
        },
        {
            "type": "function",
            "name": "parallel_subagents",
            "description": "Run up to 10 isolated first-class subagent tasks in parallel with main-agent tool, skill, AGENTS.md, context/cache, and model parity. Results are returned in input order with stable ids g1..gN.",
            "parameters": {
                "type": "object",
                "properties": {
                    "tasks": {
                        "type": "array",
                        "maxItems": 10,
                        "items": {
                            "type": "object",
                            "properties": {
                                "intent": {"type": "string"},
                                "agent": {"type": "string"},
                                "context": {"type": "string"},
                                "cwd": {"type": "string"}
                            },
                            "required": ["intent"],
                            "additionalProperties": false
                        }
                    },
                    "concurrency": {"type": "integer", "minimum": 1, "maximum": 4}
                },
                "required": ["tasks"],
                "additionalProperties": false
            }
        }
    ])
}

#[derive(Debug, Default)]
struct StreamParser {
    event_buffer: String,
    tool_calls: BTreeMap<String, PendingToolCall>,
    emitted_response_item_keys: BTreeSet<String>,
    emitted_text_delta: bool,
}

#[derive(Debug, Default)]
struct PendingToolCall {
    call_id: Option<String>,
    name: Option<String>,
    arguments_text: String,
    emitted: bool,
}

impl StreamParser {
    fn push_chunk(&mut self, chunk: &str) -> Vec<ProviderEvent> {
        self.event_buffer.push_str(chunk);
        let mut events = Vec::new();
        while let Some(boundary) = self.event_buffer.find("\n\n") {
            let raw_event = self.event_buffer[..boundary].to_string();
            self.event_buffer.drain(..boundary + 2);
            if let Some(data) = sse_data(&raw_event) {
                events.extend(self.parse_data_event(&data));
            }
        }
        events
    }

    fn finish(&mut self) -> Vec<ProviderEvent> {
        if self.event_buffer.trim().is_empty() {
            return Vec::new();
        }
        let raw_event = std::mem::take(&mut self.event_buffer);
        sse_data(&raw_event)
            .map(|data| self.parse_data_event(&data))
            .unwrap_or_default()
    }

    fn parse_data_event(&mut self, data: &str) -> Vec<ProviderEvent> {
        let mut events = Vec::new();
        if data == "[DONE]" {
            events.push(ProviderEvent::Done);
            return events;
        }
        let Ok(value) = serde_json::from_str::<Value>(data) else {
            return events;
        };
        let item_type = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !matches!(item_type, "response.function_call_arguments.delta") {
            if let Some(delta) = self.text_delta_from_event(&value, item_type) {
                self.emitted_text_delta = true;
                events.push(ProviderEvent::TextDelta(delta.to_string()));
            }
        }
        events.extend(
            self.parse_response_items(&value, item_type)
                .into_iter()
                .map(ProviderEvent::ResponseItem),
        );
        events.extend(
            self.parse_tool_calls(&value)
                .into_iter()
                .map(ProviderEvent::ToolCall),
        );
        if let Some(usage) = parse_usage(&value) {
            events.push(ProviderEvent::Usage(usage));
        }
        events
    }

    fn text_delta_from_event<'a>(&self, value: &'a Value, item_type: &str) -> Option<&'a str> {
        value
            .pointer("/delta")
            .or_else(|| value.pointer("/response/output_text/delta"))
            .or_else(|| value.pointer("/delta/text"))
            .and_then(Value::as_str)
            .or_else(|| {
                if self.emitted_text_delta || is_final_text_event(item_type) {
                    None
                } else {
                    value.pointer("/text").and_then(Value::as_str)
                }
            })
    }

    fn parse_response_items(&mut self, value: &Value, item_type: &str) -> Vec<Value> {
        let mut items = Vec::new();
        if matches!(
            item_type,
            "response.output_item.done" | "response.function_call_arguments.done"
        ) {
            if let Some(item) = value.pointer("/item") {
                self.collect_response_item(item, &mut items);
            }
        }
        if let Some(output) = value.pointer("/response/output").and_then(Value::as_array) {
            for item in output {
                self.collect_response_item(item, &mut items);
            }
        }
        if let Some(output) = value.pointer("/output").and_then(Value::as_array) {
            for item in output {
                self.collect_response_item(item, &mut items);
            }
        }
        self.collect_response_item(value, &mut items);
        items
    }

    fn collect_response_item(&mut self, value: &Value, items: &mut Vec<Value>) {
        let item_type = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !matches!(item_type, "function_call" | "reasoning") {
            return;
        }
        let Some(key) = response_item_key(value) else {
            return;
        };
        if self.emitted_response_item_keys.insert(key) {
            items.push(value.clone());
        }
    }

    fn parse_tool_calls(&mut self, value: &Value) -> Vec<ToolCall> {
        let mut calls = Vec::new();
        self.collect_tool_call(value, &mut calls);
        if let Some(item) = value.pointer("/item") {
            self.collect_tool_call(item, &mut calls);
        }
        if let Some(output) = value.pointer("/response/output").and_then(Value::as_array) {
            for item in output {
                self.collect_tool_call(item, &mut calls);
            }
        }
        if let Some(output) = value.pointer("/output").and_then(Value::as_array) {
            for item in output {
                self.collect_tool_call(item, &mut calls);
            }
        }
        if let Some(tool_calls) = value.pointer("/tool_calls").and_then(Value::as_array) {
            for item in tool_calls {
                self.collect_tool_call(item, &mut calls);
            }
        }
        calls
    }

    fn collect_tool_call(&mut self, value: &Value, calls: &mut Vec<ToolCall>) {
        let item_type = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let function = value.get("function");
        let item_id = value
            .get("item_id")
            .or_else(|| value.get("id"))
            .and_then(Value::as_str);
        let call_id = value
            .get("call_id")
            .or_else(|| function.and_then(|function| function.get("call_id")))
            .and_then(Value::as_str);
        let key = item_id.or(call_id);
        let name = value
            .get("name")
            .or_else(|| function.and_then(|function| function.get("name")))
            .and_then(Value::as_str);
        let raw_arguments = value
            .get("arguments")
            .or_else(|| function.and_then(|function| function.get("arguments")));

        if matches!(item_type, "response.function_call_arguments.delta") {
            if let (Some(key), Some(delta)) = (key, value.get("delta").and_then(Value::as_str)) {
                self.tool_calls
                    .entry(key.to_string())
                    .or_default()
                    .arguments_text
                    .push_str(delta);
            }
            return;
        }

        if let Some(key) = key {
            let pending = self.tool_calls.entry(key.to_string()).or_default();
            if let Some(call_id) = call_id {
                pending.call_id = Some(call_id.to_string());
            }
            if pending.call_id.is_none() && key.starts_with("call_") {
                pending.call_id = Some(key.to_string());
            }
            if let Some(name) = name {
                pending.name = Some(name.to_string());
            }
            if let Some(arguments) = raw_arguments {
                pending.arguments_text = arguments_as_text(arguments);
            }
            let has_arguments = !pending.arguments_text.trim().is_empty();
            let is_complete = matches!(
                item_type,
                "response.output_item.done" | "response.function_call_arguments.done"
            ) || (raw_arguments.is_some() && has_arguments);
            if is_complete && !pending.emitted {
                if let (Some(call_id), Some(name), Some(arguments)) = (
                    pending.call_id.clone(),
                    pending.name.clone(),
                    parse_arguments_text(&pending.arguments_text),
                ) {
                    pending.emitted = true;
                    calls.push(ToolCall {
                        id: call_id,
                        name,
                        arguments,
                    });
                }
            }
        }
    }
}

fn is_final_text_event(item_type: &str) -> bool {
    matches!(
        item_type,
        "response.output_text.done" | "response.output_item.done" | "response.completed"
    )
}

fn sse_data(raw_event: &str) -> Option<String> {
    let data = raw_event
        .lines()
        .filter_map(|line| line.strip_prefix("data:").map(str::trim))
        .collect::<Vec<_>>();
    (!data.is_empty()).then(|| data.join("\n"))
}

fn response_item_key(item: &Value) -> Option<String> {
    item.get("id")
        .and_then(Value::as_str)
        .map(|id| format!("id:{id}"))
        .or_else(|| {
            item.get("call_id")
                .and_then(Value::as_str)
                .map(|call_id| format!("call:{call_id}"))
        })
}

fn arguments_as_text(arguments: &Value) -> String {
    match arguments {
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}

fn parse_arguments_text(text: &str) -> Option<Value> {
    if text.trim().is_empty() {
        return Some(Value::Object(Default::default()));
    }
    serde_json::from_str::<Value>(text)
        .ok()
        .or_else(|| Some(json!({"raw": text})))
}

fn parse_usage(value: &Value) -> Option<Usage> {
    let usage = value
        .pointer("/usage")
        .or_else(|| value.pointer("/response/usage"))?;
    let input = usage
        .get("input_tokens")
        .or_else(|| usage.get("prompt_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let output = usage
        .get("output_tokens")
        .or_else(|| usage.get("completion_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let cache_read = usage
        .get("input_tokens_details")
        .and_then(|details| details.get("cached_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let cache_write = usage
        .get("cache_write_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let total = usage
        .get("total_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(input + output);
    Some(Usage {
        input,
        output,
        cache_read,
        cache_write,
        total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct CapturingTransport {
        chunks: Vec<String>,
    }

    impl HttpTransport for CapturingTransport {
        fn stream_json(
            &self,
            _request: HttpRequest,
            on_chunk: &mut dyn FnMut(&str),
        ) -> anyhow::Result<()> {
            for chunk in &self.chunks {
                on_chunk(chunk);
            }
            Ok(())
        }
    }

    #[test]
    fn utf8_dispatch_buffers_split_multibyte_sequences() {
        let text = "data: {\"delta\":\"snowman ☃\"}\n\n";
        let split = text.find('☃').unwrap() + 1;
        let bytes = text.as_bytes();
        let mut pending = Vec::new();
        let mut chunks = Vec::new();

        dispatch_utf8_bytes(&mut pending, &bytes[..split], &mut |chunk| {
            chunks.push(chunk.to_string())
        })
        .unwrap();
        dispatch_utf8_bytes(&mut pending, &bytes[split..], &mut |chunk| {
            chunks.push(chunk.to_string())
        })
        .unwrap();

        assert_eq!(chunks.concat(), text);
        assert!(pending.is_empty());
    }

    #[test]
    fn request_construction_targets_openai_responses_streaming() {
        let provider =
            OpenAiResponsesProvider::new("codex-test", "secret", CapturingTransport::default());
        let request = ProviderRequest::new(
            "ignored",
            vec![ChatMessage::system("system"), ChatMessage::user("hello")],
        );
        let http = provider.build_http_request(&request);
        assert_eq!(http.method, "POST");
        assert_eq!(http.url, OPENAI_RESPONSES_URL);
        assert_eq!(http.headers["authorization"], "Bearer secret");
        assert_eq!(http.body["model"], "codex-test");
        assert_eq!(http.body["stream"], true);
        assert_eq!(http.body["input"][0]["role"], "system");
        assert_eq!(http.body["input"][1]["content"], "hello");
        assert_eq!(http.body["tools"].as_array().unwrap().len(), 6);
        assert_eq!(http.body["tools"][0]["name"], "read");
    }

    fn fake_jwt(account_id: &str) -> String {
        let header = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#);
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!(
            r#"{{"https://api.openai.com/auth.chatgpt_account_id":"{account_id}"}}"#
        ));
        format!("{header}.{payload}.")
    }

    fn pi_style_fake_jwt(account_id: &str) -> String {
        let header = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#);
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!(
            r#"{{"https://api.openai.com/auth":{{"chatgpt_account_id":"{account_id}"}}}}"#
        ));
        format!("{header}.{payload}.")
    }

    #[test]
    fn codex_compatible_request_construction_targets_chatgpt_backend() {
        let token = fake_jwt("acct_123");
        let provider = OpenAiCodexProvider::new(
            "codex-test",
            token.clone(),
            None,
            CapturingTransport::default(),
        );
        let request = ProviderRequest::new(
            "ignored",
            vec![ChatMessage::system("system"), ChatMessage::user("hello")],
        );
        let http = provider.build_http_request(&request).unwrap();
        assert_eq!(http.method, "POST");
        assert_eq!(http.url, CODEX_RESPONSES_URL);
        assert_eq!(http.headers["authorization"], format!("Bearer {token}"));
        assert_eq!(http.headers["chatgpt-account-id"], "acct_123");
        assert_eq!(http.headers["originator"], "pi");
        assert_eq!(http.headers["openai-beta"], "responses=experimental");
        assert_eq!(http.body["model"], "codex-test");
        assert_eq!(http.body["store"], false);
        assert_eq!(http.body["stream"], true);
        assert_eq!(http.body["instructions"], "system");
        assert_eq!(http.body["input"][0]["role"], "user");
        assert_eq!(http.body["include"][0], "reasoning.encrypted_content");
        assert_eq!(http.body["tool_choice"], "auto");
        assert_eq!(http.body["parallel_tool_calls"], true);
    }

    #[test]
    fn codex_token_is_not_routed_to_standard_openai_endpoint() {
        let token = fake_jwt("acct_123");
        let provider =
            OpenAiCodexProvider::new("codex-test", token, None, CapturingTransport::default());
        let http = provider
            .build_http_request(&ProviderRequest::new(
                "ignored",
                vec![ChatMessage::user("hello")],
            ))
            .unwrap();
        assert_ne!(http.url, OPENAI_RESPONSES_URL);
        assert_eq!(http.url, CODEX_RESPONSES_URL);
    }

    #[test]
    fn invalid_codex_token_fails_before_transport() {
        let provider = OpenAiCodexProvider::new(
            "codex-test",
            "not-a-jwt",
            None,
            CapturingTransport::default(),
        );
        let error = provider
            .build_http_request(&ProviderRequest::new("ignored", vec![]))
            .unwrap_err()
            .to_string();
        assert!(error.contains("missing ChatGPT account id"));
    }

    #[test]
    fn account_id_extracts_from_fake_jwt() {
        assert_eq!(
            extract_chatgpt_account_id(&fake_jwt("acct_456")).unwrap(),
            "acct_456"
        );
        assert_eq!(
            extract_chatgpt_account_id(&pi_style_fake_jwt("acct_pi")).unwrap(),
            "acct_pi"
        );
    }

    #[test]
    fn request_construction_includes_tool_result_continuation_items() {
        let provider =
            OpenAiResponsesProvider::new("codex-test", "secret", CapturingTransport::default());
        let request = ProviderRequest::new(
            "ignored",
            vec![ChatMessage::system("system"), ChatMessage::user("hello")],
        )
        .with_tool_results(vec![ProviderToolResult {
            call_id: "call_1".to_string(),
            tool_name: "read".to_string(),
            success: true,
            output: "file text".to_string(),
        }]);

        let http = provider.build_http_request(&request);

        assert_eq!(http.body["input"][2]["type"], "function_call_output");
        assert_eq!(http.body["input"][2]["call_id"], "call_1");
        assert_eq!(http.body["input"][2]["output"], "file text");
    }

    #[test]
    fn request_construction_preserves_function_call_before_tool_output() {
        let provider =
            OpenAiResponsesProvider::new("codex-test", "secret", CapturingTransport::default());
        let request = ProviderRequest::new(
            "ignored",
            vec![ChatMessage::system("system"), ChatMessage::user("hello")],
        )
        .with_response_items(vec![json!({
            "type": "function_call",
            "call_id": "call_1",
            "name": "read",
            "arguments": "{\"path\":\"file.txt\"}",
            "status": "completed"
        })])
        .with_tool_results(vec![ProviderToolResult {
            call_id: "call_1".to_string(),
            tool_name: "read".to_string(),
            success: true,
            output: "file text".to_string(),
        }]);

        let http = provider.build_http_request(&request);

        assert_eq!(http.body["input"][2]["type"], "function_call");
        assert_eq!(http.body["input"][2]["call_id"], "call_1");
        assert_eq!(http.body["input"][3]["type"], "function_call_output");
        assert_eq!(http.body["input"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn gpt5_requests_default_to_medium_reasoning_effort() {
        let provider =
            OpenAiResponsesProvider::new("gpt-5.5", "secret", CapturingTransport::default());
        let http = provider.build_http_request(&ProviderRequest::new(
            "ignored",
            vec![ChatMessage::user("hello")],
        ));

        assert_eq!(http.body["model"], "gpt-5.5");
        assert_eq!(http.body["reasoning"]["effort"], "medium");
    }

    #[test]
    fn stream_parser_emits_text_and_usage_events_without_double_done() {
        let transport = CapturingTransport {
            chunks: vec![concat!(
                "data: {\"delta\":\"hi\",",
                "\"usage\":{\"input_tokens\":2,\"output_tokens\":3,\"total_tokens\":5}}\n\n",
                "data: [DONE]\n"
            )
            .to_string()],
        };
        let provider = OpenAiResponsesProvider::new("codex-test", "secret", transport);
        let mut events = Vec::new();
        provider
            .stream(ProviderRequest::new("codex-test", vec![]), &mut |event| {
                events.push(event)
            })
            .unwrap();
        assert!(events.contains(&ProviderEvent::TextDelta("hi".to_string())));
        assert!(events.contains(&ProviderEvent::Usage(Usage {
            input: 2,
            output: 3,
            cache_read: 0,
            cache_write: 0,
            total: 5,
        })));
        assert_eq!(
            events
                .iter()
                .filter(|event| **event == ProviderEvent::Done)
                .count(),
            1
        );
    }

    #[test]
    fn stream_parser_does_not_duplicate_final_full_text_after_delta() {
        let transport = CapturingTransport {
            chunks: vec![concat!(
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"MC_LIVE_OK_2026\"}\n\n",
                "data: {\"type\":\"response.output_text.done\",\"text\":\"MC_LIVE_OK_2026\"}\n\n",
                "data: [DONE]\n\n"
            )
            .to_string()],
        };
        let provider = OpenAiResponsesProvider::new("codex-test", "secret", transport);
        let mut text = String::new();
        let mut events = Vec::new();
        provider
            .stream(ProviderRequest::new("codex-test", vec![]), &mut |event| {
                if let ProviderEvent::TextDelta(delta) = &event {
                    text.push_str(delta);
                }
                events.push(event);
            })
            .unwrap();

        assert_eq!(text, "MC_LIVE_OK_2026");
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, ProviderEvent::TextDelta(_)))
                .count(),
            1
        );
    }

    #[test]
    fn stream_parser_emits_responses_function_call_events() {
        let transport = CapturingTransport {
            chunks: vec![concat!(
                "data: {\"type\":\"response.output_item.done\",",
                "\"item\":{\"type\":\"function_call\",\"call_id\":\"call_1\",",
                "\"name\":\"shell\",\"arguments\":\"{\\\"cmd\\\":\\\"pwd\\\"}\"}}\n\n",
                "data: {\"response\":{\"output\":[{\"type\":\"function_call\",",
                "\"call_id\":\"call_2\",\"name\":\"read\",\"arguments\":{\"path\":\"src/lib.rs\"}}]}}\n\n"
            )
            .to_string()],
        };
        let provider = OpenAiResponsesProvider::new("codex-test", "secret", transport);
        let mut events = Vec::new();
        provider
            .stream(ProviderRequest::new("codex-test", vec![]), &mut |event| {
                events.push(event)
            })
            .unwrap();
        assert!(events.contains(&ProviderEvent::ToolCall(ToolCall {
            id: "call_2".to_string(),
            name: "read".to_string(),
            arguments: json!({"path":"src/lib.rs"}),
        })));
    }

    #[test]
    fn stream_parser_buffers_split_sse_data_events_across_chunks() {
        let transport = CapturingTransport {
            chunks: vec![
                "data: {\"delta\":\"hel".to_string(),
                "lo\"}\n\ndata: [DO".to_string(),
                "NE]\n\n".to_string(),
            ],
        };
        let provider = OpenAiResponsesProvider::new("codex-test", "secret", transport);
        let mut events = Vec::new();
        provider
            .stream(ProviderRequest::new("codex-test", vec![]), &mut |event| {
                events.push(event)
            })
            .unwrap();
        assert_eq!(
            events,
            vec![
                ProviderEvent::TextDelta("hello".to_string()),
                ProviderEvent::Done,
            ]
        );
    }

    #[test]
    fn responses_tool_call_sequence_with_item_id_emits_full_arguments() {
        let transport = CapturingTransport {
            chunks: vec![concat!(
                "data: {\"type\":\"response.output_item.added\",",
                "\"item\":{\"type\":\"function_call\",\"id\":\"fc_1\",",
                "\"call_id\":\"call_1\",\"name\":\"bash\",\"arguments\":\"\"}}\n\n",
                "data: {\"type\":\"response.function_call_arguments.delta\",",
                "\"item_id\":\"fc_1\",\"delta\":\"{\\\"command\\\":\"}\n\n",
                "data: {\"type\":\"response.function_call_arguments.done\",",
                "\"item_id\":\"fc_1\",\"arguments\":\"{\\\"command\\\":\\\"pwd\\\"}\"}\n\n"
            )
            .to_string()],
        };
        let provider = OpenAiResponsesProvider::new("codex-test", "secret", transport);
        let mut events = Vec::new();
        provider
            .stream(ProviderRequest::new("codex-test", vec![]), &mut |event| {
                events.push(event)
            })
            .unwrap();
        assert_eq!(
            events,
            vec![ProviderEvent::ToolCall(ToolCall {
                id: "call_1".to_string(),
                name: "bash".to_string(),
                arguments: json!({"command":"pwd"}),
            })]
        );
    }

    #[test]
    fn responses_tool_call_sequence_emits_once_when_arguments_complete() {
        let transport = CapturingTransport {
            chunks: vec![
                concat!(
                    "data: {\"type\":\"response.output_item.added\",",
                    "\"item\":{\"type\":\"function_call\",\"call_id\":\"call_1\",",
                    "\"name\":\"shell\"}}\n\n",
                    "data: {\"type\":\"response.function_call_arguments.delta\",",
                    "\"call_id\":\"call_1\",\"delta\":\"{\\\"cmd\\\":\"}\n\n"
                )
                .to_string(),
                concat!(
                    "data: {\"type\":\"response.function_call_arguments.delta\",",
                    "\"call_id\":\"call_1\",\"delta\":\"\\\"pwd\\\"}\"}\n\n",
                    "data: {\"type\":\"response.function_call_arguments.done\",",
                    "\"call_id\":\"call_1\"}\n\n"
                )
                .to_string(),
            ],
        };
        let provider = OpenAiResponsesProvider::new("codex-test", "secret", transport);
        let mut events = Vec::new();
        provider
            .stream(ProviderRequest::new("codex-test", vec![]), &mut |event| {
                events.push(event)
            })
            .unwrap();
        assert_eq!(
            events,
            vec![ProviderEvent::ToolCall(ToolCall {
                id: "call_1".to_string(),
                name: "shell".to_string(),
                arguments: json!({"cmd":"pwd"}),
            })]
        );
    }
}
