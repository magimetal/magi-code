use crate::{
    model_catalog::ModelCatalogEntry,
    providers::{
        stream::StreamParser, ChatMessage, HttpRequest, HttpTransport, MessageRole, ProviderEvent,
        ProviderRequest, ProviderToolResult, CODEX_MODELS_URL, CODEX_RESPONSES_URL,
        OPENAI_RESPONSES_URL,
    },
    tools::mvp_tool_definitions_json,
};
use base64::Engine;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// ChatGPT/Codex backend compatibility version for model catalog discovery.
///
/// The Codex `/models` endpoint gates the returned account-available catalog by
/// client version. The crate package version is not a Codex client version and
/// can cause the backend to return an artificially narrow catalog.
pub(crate) const CODEX_MODEL_CATALOG_CLIENT_VERSION: &str = "0.128.0";

pub trait Provider: Send + Sync {
    fn stream(
        &self,
        request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent),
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
        let account_id = self.codex_account_id()?;
        Ok(HttpRequest {
            method: "POST".to_string(),
            url: CODEX_RESPONSES_URL.to_string(),
            headers: codex_sse_headers(&self.access_token, &account_id),
            body: codex_responses_body(&self.model, request),
        })
    }

    pub fn build_model_catalog_request(&self) -> anyhow::Result<HttpRequest> {
        let account_id = self.codex_account_id()?;
        Ok(HttpRequest {
            method: "GET".to_string(),
            url: format!(
                "{CODEX_MODELS_URL}?client_version={}",
                CODEX_MODEL_CATALOG_CLIENT_VERSION
            ),
            headers: codex_model_catalog_headers(&self.access_token, &account_id),
            body: Value::Null,
        })
    }

    pub fn discover_model_catalog(&self) -> anyhow::Result<Vec<ModelCatalogEntry>> {
        let request = self.build_model_catalog_request()?;
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(30))
            .build()?;
        let mut builder = client.get(&request.url);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        let response = builder.send()?;
        if !response.status().is_success() {
            anyhow::bail!(
                "openai-codex model discovery failed with status {}",
                response.status()
            );
        }
        parse_codex_model_catalog_response(&response.text()?)
    }

    fn codex_account_id(&self) -> anyhow::Result<String> {
        self.account_id
            .clone()
            .or_else(|| extract_chatgpt_account_id(&self.access_token).ok())
            .ok_or_else(|| anyhow::anyhow!("missing ChatGPT account id for provider 'openai-codex'; import provider-keyed OAuth auth with accountId or a JWT access token containing https://api.openai.com/auth.chatgpt_account_id"))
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
    let mut parse_error = None;
    transport.stream_json(http_request, &mut |chunk| {
        if parse_error.is_some() {
            return;
        }
        match parser.push_chunk(chunk) {
            Ok(events) => {
                for event in events {
                    on_event(event);
                }
            }
            Err(error) => parse_error = Some(error),
        }
    })?;
    if let Some(error) = parse_error {
        return Err(error);
    }
    for event in parser.finish()? {
        on_event(event);
    }
    Ok(())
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

fn codex_model_catalog_headers(token: &str, account_id: &str) -> BTreeMap<String, String> {
    BTreeMap::from([
        ("authorization".to_string(), format!("Bearer {token}")),
        ("chatgpt-account-id".to_string(), account_id.to_string()),
        ("originator".to_string(), "pi".to_string()),
        (
            "user-agent".to_string(),
            format!("magi-code/{}", env!("CARGO_PKG_VERSION")),
        ),
        ("accept".to_string(), "application/json".to_string()),
    ])
}

pub(crate) fn parse_codex_model_catalog_response(
    text: &str,
) -> anyhow::Result<Vec<ModelCatalogEntry>> {
    let value: Value = serde_json::from_str(text)?;
    let models = value
        .get("models")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            anyhow::anyhow!("openai-codex model discovery response missing models array")
        })?;
    let mut entries = Vec::new();
    for model in models {
        let Some(slug) = model.get("slug").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        if slug.is_empty() {
            continue;
        }
        if model
            .get("supported_in_api")
            .and_then(Value::as_bool)
            .is_some_and(|supported| !supported)
        {
            continue;
        }
        if model
            .get("visibility")
            .and_then(Value::as_str)
            .is_some_and(is_hidden_visibility)
        {
            continue;
        }
        let mut entry = ModelCatalogEntry::new_codex(slug);
        entry.display_name = model
            .get("display_name")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        entry.description = model
            .get("description")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        entry.context_window = model
            .get("context_window")
            .or_else(|| model.get("max_context_window"))
            .and_then(Value::as_u64);
        entry.max_context_window = model.get("max_context_window").and_then(Value::as_u64);
        entries.push(entry);
    }
    if entries.is_empty() {
        anyhow::bail!("openai-codex model discovery returned no usable models");
    }
    Ok(entries)
}

fn is_hidden_visibility(visibility: &str) -> bool {
    let visibility = visibility.trim();
    visibility.eq_ignore_ascii_case("hide") || visibility.eq_ignore_ascii_case("hidden")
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

pub(crate) fn openai_responses_body(model: &str, request: &ProviderRequest) -> Value {
    let mut input = request
        .messages
        .iter()
        .map(message_json)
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
        "tools": mvp_tool_definitions_json()
    });
    insert_default_reasoning(&mut body, model);
    body
}

pub(crate) fn codex_responses_body(model: &str, request: &ProviderRequest) -> Value {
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
        .map(message_json)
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
        "tools": mvp_tool_definitions_json(),
        "tool_choice": "auto",
        "parallel_tool_calls": true
    });
    insert_default_reasoning(&mut body, model);
    body
}

fn message_json(message: &ChatMessage) -> Value {
    json!({
        "role": message.role.as_api_str(),
        "content": message.content,
    })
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
