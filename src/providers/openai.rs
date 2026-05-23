use crate::{
    model_catalog::ModelCatalogEntry,
    providers::{
        error::retryable_provider_error, stream::StreamParser, ChatMessage, HttpRequest,
        HttpTransport, MessageRole, ProviderConversationItem, ProviderEvent, ProviderRequest,
        ProviderToolResult, CODEX_MODELS_URL, CODEX_RESPONSES_URL,
    },
    tools::mvp_tool_definitions_json,
};
use base64::Engine;
use serde_json::{json, Value};
use std::{collections::BTreeMap, time::Duration};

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
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()>;
}

#[derive(Debug, Clone)]
pub struct OpenAiCompatibleProvider<T> {
    model: String,
    api_key: Option<String>,
    chat_completions_url: String,
    models_url: String,
    provider_id: String,
    transport: T,
}

impl<T> OpenAiCompatibleProvider<T> {
    pub fn custom(
        provider_id: impl Into<String>,
        model: impl Into<String>,
        api_key: Option<String>,
        base_url: impl Into<String>,
        transport: T,
    ) -> Self {
        let base_url = base_url.into();
        Self {
            model: model.into(),
            api_key,
            chat_completions_url: format!("{base_url}/chat/completions"),
            models_url: format!("{base_url}/models"),
            provider_id: provider_id.into(),
            transport,
        }
    }

    pub fn build_http_request(&self, request: &ProviderRequest) -> HttpRequest {
        HttpRequest {
            method: "POST".to_string(),
            url: self.chat_completions_url.clone(),
            headers: sse_json_headers(self.api_key.as_deref()),
            body: openai_compatible_chat_completions_body(&self.model, request),
        }
    }

    pub fn build_model_catalog_request(&self) -> HttpRequest {
        HttpRequest {
            method: "GET".to_string(),
            url: self.models_url.clone(),
            headers: model_catalog_headers(self.api_key.as_deref()),
            body: Value::Null,
        }
    }

    pub fn discover_model_catalog(&self) -> anyhow::Result<Vec<ModelCatalogEntry>> {
        let request = self.build_model_catalog_request();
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
                "{} model discovery failed with status {}",
                self.provider_id,
                response.status()
            );
        }
        parse_openai_compatible_model_catalog_response(&self.provider_id, &response.text()?)
    }
}

impl<T: HttpTransport + Send + Sync> Provider for OpenAiCompatibleProvider<T> {
    fn stream(
        &self,
        request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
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
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let http_request = self.build_http_request(&request)?;
        stream_with_transport(&self.transport, http_request, on_event)
    }
}

const PROVIDER_STREAM_MAX_ATTEMPTS: usize = 3;

fn stream_with_transport<T: HttpTransport>(
    transport: &T,
    http_request: HttpRequest,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let mut last_retryable_error = None;
    for attempt in 1..=PROVIDER_STREAM_MAX_ATTEMPTS {
        match stream_attempt(transport, http_request.clone(), on_event) {
            Ok(()) => return Ok(()),
            Err(error)
                if retryable_provider_error(&error) && attempt < PROVIDER_STREAM_MAX_ATTEMPTS =>
            {
                last_retryable_error = Some(error);
                std::thread::sleep(provider_retry_backoff(attempt));
            }
            Err(error) if retryable_provider_error(&error) => {
                return Err(anyhow::anyhow!(
                    "provider request failed after {PROVIDER_STREAM_MAX_ATTEMPTS} attempts: {error}"
                ));
            }
            Err(error) => return Err(error),
        }
    }
    let error = last_retryable_error
        .map(|error| error.to_string())
        .unwrap_or_else(|| "unknown provider retry failure".to_string());
    Err(anyhow::anyhow!(
        "provider request failed after {PROVIDER_STREAM_MAX_ATTEMPTS} attempts: {error}"
    ))
}

fn stream_attempt<T: HttpTransport>(
    transport: &T,
    http_request: HttpRequest,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let mut parser = StreamParser::default();
    let mut emitted_event = false;
    let mut parse_error = None;
    let stream_result = transport.stream_json(http_request, &mut |chunk| {
        if parse_error.is_some() {
            return Ok(());
        }
        match parser.push_chunk(chunk) {
            Ok(events) => {
                for event in events {
                    emitted_event = true;
                    on_event(event)?;
                }
            }
            Err(error) => parse_error = Some(error),
        }
        Ok(())
    });
    if let Err(error) = stream_result {
        return if emitted_event && !crate::cancellation::is_run_canceled(&error) {
            Err(anyhow::anyhow!(error.to_string()))
        } else {
            Err(error)
        };
    }
    if let Some(error) = parse_error {
        return if emitted_event {
            Err(anyhow::anyhow!(error.to_string()))
        } else {
            Err(error)
        };
    }
    let finish_events = match parser.finish() {
        Ok(events) => events,
        Err(error) if emitted_event => return Err(anyhow::anyhow!(error.to_string())),
        Err(error) => return Err(error),
    };
    for event in finish_events {
        on_event(event)?;
    }
    Ok(())
}

#[cfg(not(test))]
fn provider_retry_backoff(attempt: usize) -> Duration {
    match attempt {
        1 => Duration::from_millis(250),
        _ => Duration::from_millis(750),
    }
}

#[cfg(test)]
fn provider_retry_backoff(_attempt: usize) -> Duration {
    Duration::ZERO
}

fn package_user_agent() -> String {
    format!("magi-code/{}", env!("CARGO_PKG_VERSION"))
}

fn sse_json_headers(token: Option<&str>) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::from([
        ("accept".to_string(), "text/event-stream".to_string()),
        ("content-type".to_string(), "application/json".to_string()),
        ("user-agent".to_string(), package_user_agent()),
    ]);
    if let Some(token) = token.filter(|token| !token.is_empty()) {
        headers.insert("authorization".to_string(), format!("Bearer {token}"));
    }
    headers
}

fn model_catalog_headers(token: Option<&str>) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::from([
        ("accept".to_string(), "application/json".to_string()),
        ("user-agent".to_string(), package_user_agent()),
    ]);
    if let Some(token) = token.filter(|token| !token.is_empty()) {
        headers.insert("authorization".to_string(), format!("Bearer {token}"));
    }
    headers
}

fn codex_sse_headers(token: &str, account_id: &str) -> BTreeMap<String, String> {
    let mut headers = sse_json_headers(Some(token));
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
        ("user-agent".to_string(), package_user_agent()),
        ("accept".to_string(), "application/json".to_string()),
    ])
}

pub(crate) fn parse_openai_compatible_model_catalog_response(
    provider_id: &str,
    text: &str,
) -> anyhow::Result<Vec<ModelCatalogEntry>> {
    let value: Value = serde_json::from_str(text)?;
    let data = value.get("data").and_then(Value::as_array).ok_or_else(|| {
        anyhow::anyhow!("{provider_id} model discovery response missing data array")
    })?;
    let mut entries = Vec::new();
    for item in data {
        let Some(model) = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        entries.push(ModelCatalogEntry {
            provider: provider_id.to_string(),
            model: model.to_string(),
            id: format!("{provider_id}/{model}"),
            display_name: None,
            description: None,
            context_window: None,
            max_context_window: None,
            input_cost: None,
            output_cost: None,
            modalities: None,
        });
    }
    if entries.is_empty() {
        anyhow::bail!("{provider_id} model discovery returned no usable models");
    }
    Ok(entries)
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

pub(crate) fn openai_compatible_chat_completions_body(
    model: &str,
    request: &ProviderRequest,
) -> Value {
    let mut messages = Vec::new();
    for item in request.conversation_items() {
        append_conversation_item_as_chat_message(&mut messages, item);
    }
    let mut body = json!({
        "model": model,
        "stream": request.stream,
        "messages": messages,
    });
    if request.tools_enabled() {
        body["tools"] = chat_completion_tools_json();
        body["tool_choice"] = json!("auto");
    }
    body
}

fn append_conversation_item_as_chat_message(
    messages: &mut Vec<Value>,
    item: &ProviderConversationItem,
) {
    match item {
        ProviderConversationItem::Message(message) => {
            messages.push(chat_completion_message_json(message))
        }
        ProviderConversationItem::ResponseItem(item) => append_chat_response_item(messages, item),
        ProviderConversationItem::ToolResult(result) => {
            if !has_chat_tool_result(messages, &result.call_id) {
                messages.push(chat_tool_result_message(result));
            }
        }
        ProviderConversationItem::LegacyReplayNote {
            event_type,
            content,
        } => {
            messages.push(json!({
                "role": "user",
                "content": ProviderConversationItem::legacy_note_text(event_type, content),
            }));
        }
    }
}

fn chat_completion_message_json(message: &ChatMessage) -> Value {
    json!({
        "role": message.role.as_api_str(),
        "content": message.content,
    })
}

fn chat_completion_tools_json() -> Value {
    let tools = mvp_tool_definitions_json()
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|tool| {
            json!({
                "type": "function",
                "function": {
                    "name": tool.get("name").cloned().unwrap_or(Value::Null),
                    "description": tool.get("description").cloned().unwrap_or(Value::Null),
                    "parameters": tool.get("parameters").cloned().unwrap_or(Value::Null),
                }
            })
        })
        .collect::<Vec<_>>();
    Value::Array(tools)
}

fn append_chat_response_item(messages: &mut Vec<Value>, item: &Value) {
    if item.get("type").and_then(Value::as_str) == Some("function_call") {
        let Some(call_id) = item.get("call_id").and_then(Value::as_str) else {
            return;
        };
        if has_chat_tool_call(messages, call_id) {
            return;
        }
        let Some(name) = item.get("name").and_then(Value::as_str) else {
            return;
        };
        messages.push(json!({
            "role": "assistant",
            "content": " ",
            "tool_calls": [{
                "id": call_id,
                "type": "function",
                "function": {
                    "name": name,
                    "arguments": chat_tool_arguments_text(item.get("arguments").unwrap_or(&Value::Null)),
                }
            }],
        }));
        return;
    }

    if item.get("type").and_then(Value::as_str) == Some("function_call_output") {
        let Some(call_id) = item.get("call_id").and_then(Value::as_str) else {
            return;
        };
        if has_chat_tool_result(messages, call_id) {
            return;
        }
        messages.push(json!({
            "role": "tool",
            "tool_call_id": call_id,
            "content": chat_content_value(item.get("output")),
        }));
        return;
    }

    let Some(role) = item.get("role").and_then(Value::as_str) else {
        return;
    };
    if !matches!(role, "system" | "user" | "assistant" | "tool") {
        return;
    }
    let mut message = json!({
        "role": role,
        "content": chat_content_value(item.get("content")),
    });
    if role == "assistant" {
        if let Some(tool_calls) = item.get("tool_calls") {
            message["tool_calls"] = sanitize_chat_tool_calls(tool_calls);
        }
    } else if role == "tool" {
        if let Some(tool_call_id) = item.get("tool_call_id").and_then(Value::as_str) {
            message["tool_call_id"] = json!(tool_call_id);
        }
    }
    messages.push(message);
}

fn chat_tool_result_message(result: &ProviderToolResult) -> Value {
    json!({
        "role": "tool",
        "tool_call_id": result.call_id,
        "content": chat_content_value(Some(&Value::String(result.output.clone()))),
    })
}

fn sanitize_chat_tool_calls(tool_calls: &Value) -> Value {
    let calls = tool_calls
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|call| {
            let id = call.get("id")?.as_str()?;
            let function = call.get("function")?;
            let name = function.get("name")?.as_str()?;
            Some(json!({
                "id": id,
                "type": "function",
                "function": {
                    "name": name,
                    "arguments": chat_tool_arguments_text(function.get("arguments").unwrap_or(&Value::Null)),
                }
            }))
        })
        .collect::<Vec<_>>();
    Value::Array(calls)
}

fn chat_tool_arguments_text(arguments: &Value) -> String {
    match arguments {
        Value::String(text) => text.clone(),
        Value::Null => "{}".to_string(),
        value => value.to_string(),
    }
}

fn chat_content_value(content: Option<&Value>) -> Value {
    match content {
        Some(Value::String(text)) if !text.is_empty() => json!(text),
        Some(Value::Array(parts)) if !parts.is_empty() => Value::Array(parts.clone()),
        Some(Value::String(_)) | Some(Value::Null) | None => json!(" "),
        Some(value) => value.clone(),
    }
}

fn has_chat_tool_call(messages: &[Value], call_id: &str) -> bool {
    messages.iter().any(|message| {
        message
            .get("tool_calls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|call| call.get("id").and_then(Value::as_str) == Some(call_id))
    })
}

fn has_chat_tool_result(messages: &[Value], call_id: &str) -> bool {
    messages.iter().any(|item| {
        item.get("role").and_then(Value::as_str) == Some("tool")
            && item.get("tool_call_id").and_then(Value::as_str) == Some(call_id)
    })
}

pub(crate) fn codex_responses_body(model: &str, request: &ProviderRequest) -> Value {
    let instructions = request
        .conversation_items()
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::Message(message) if message.role == MessageRole::System => {
                Some(message.content.as_str())
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut input = Vec::new();
    for item in request.conversation_items() {
        append_conversation_item_as_response_input(&mut input, item);
    }
    let mut body = json!({
        "model": model,
        "store": false,
        "stream": true,
        "instructions": instructions,
        "input": input,
        "text": {"verbosity": "low"},
        "include": ["reasoning.encrypted_content"],
    });
    if request.tools_enabled() {
        body["tools"] = mvp_tool_definitions_json();
        body["tool_choice"] = json!("auto");
        body["parallel_tool_calls"] = json!(true);
    }
    insert_reasoning(&mut body, model, request.thinking_level);
    body
}

fn append_conversation_item_as_response_input(
    input: &mut Vec<Value>,
    item: &ProviderConversationItem,
) {
    match item {
        ProviderConversationItem::Message(message) if message.role != MessageRole::System => {
            input.push(message_json(message));
        }
        ProviderConversationItem::Message(_) => {}
        ProviderConversationItem::ResponseItem(item) => {
            if item.get("type").and_then(Value::as_str) == Some("function_call_output") {
                let Some(call_id) = item.get("call_id").and_then(Value::as_str) else {
                    return;
                };
                if has_function_call_output(input, call_id) {
                    return;
                }
            }
            input.push(item.clone());
        }
        ProviderConversationItem::ToolResult(result) => {
            if !has_function_call_output(input, &result.call_id) {
                input.push(provider_tool_result_item(result));
            }
        }
        ProviderConversationItem::LegacyReplayNote {
            event_type,
            content,
        } => {
            input.push(json!({
                "role": "user",
                "content": ProviderConversationItem::legacy_note_text(event_type, content),
            }));
        }
    }
}

fn message_json(message: &ChatMessage) -> Value {
    json!({
        "role": message.role.as_api_str(),
        "content": message.content,
    })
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

fn insert_reasoning(body: &mut Value, model: &str, thinking_level: crate::thinking::ThinkingLevel) {
    if crate::thinking::supports_explicit_reasoning(crate::providers::OPENAI_CODEX_PROVIDER, model)
    {
        if let Some(effort) = thinking_level.explicit_effort() {
            body["reasoning"] = json!({"effort": effort});
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{ChatMessage, ProviderRequest};

    #[derive(Debug, Clone)]
    struct NoopTransport;

    #[test]
    fn provider_headers_use_package_user_agent_for_runtime_requests() {
        let expected = format!("magi-code/{}", env!("CARGO_PKG_VERSION"));

        assert_eq!(sse_json_headers(None)["user-agent"], expected);
        assert_eq!(model_catalog_headers(None)["user-agent"], expected);
        assert_eq!(codex_sse_headers("token", "acct")["user-agent"], expected);
        assert_eq!(
            codex_model_catalog_headers("token", "acct")["user-agent"],
            expected
        );
    }

    #[test]
    fn custom_no_auth_requests_omit_authorization_headers() {
        let provider = OpenAiCompatibleProvider::custom(
            "local-ai",
            "model-a",
            None,
            "http://localhost:8080/v1",
            NoopTransport,
        );
        let request = ProviderRequest::new("model-a", vec![ChatMessage::user("hello")]);
        let http = provider.build_http_request(&request);
        assert_eq!(http.url, "http://localhost:8080/v1/chat/completions");
        assert!(!http.headers.contains_key("authorization"));
        assert_eq!(
            provider.build_model_catalog_request().url,
            "http://localhost:8080/v1/models"
        );
        assert!(!provider
            .build_model_catalog_request()
            .headers
            .contains_key("authorization"));
    }

    #[test]
    fn custom_env_backed_requests_include_bearer_header() {
        let provider = OpenAiCompatibleProvider::custom(
            "local-ai",
            "model-a",
            Some("runtime-key".to_string()),
            "http://localhost:8080/v1",
            NoopTransport,
        );
        let request = ProviderRequest::new("model-a", vec![ChatMessage::user("hello")]);
        assert_eq!(
            provider
                .build_http_request(&request)
                .headers
                .get("authorization"),
            Some(&"Bearer runtime-key".to_string())
        );
        assert_eq!(
            provider
                .build_model_catalog_request()
                .headers
                .get("authorization"),
            Some(&"Bearer runtime-key".to_string())
        );
    }

    #[test]
    fn no_tools_requests_omit_tool_fields_from_provider_bodies() {
        let request =
            ProviderRequest::new_without_tools("model-a", vec![ChatMessage::user("title")]);

        let chat_provider = OpenAiCompatibleProvider::custom(
            "local-ai",
            "model-a",
            None,
            "http://localhost:8080/v1",
            NoopTransport,
        );
        let chat_body = chat_provider.build_http_request(&request).body;
        assert!(chat_body.get("tools").is_none());
        assert!(chat_body.get("tool_choice").is_none());
        assert!(chat_body.get("parallel_tool_calls").is_none());

        let codex_provider = OpenAiCodexProvider::new(
            "gpt-5",
            "not-a-real-token",
            Some("acct".to_string()),
            NoopTransport,
        );
        let codex_body = codex_provider.build_http_request(&request).unwrap().body;
        assert!(codex_body.get("tools").is_none());
        assert!(codex_body.get("tool_choice").is_none());
        assert!(codex_body.get("parallel_tool_calls").is_none());
    }

    #[test]
    fn default_requests_include_tool_fields_in_provider_bodies() {
        let request = ProviderRequest::new("model-a", vec![ChatMessage::user("inspect")]);

        let chat_body = openai_compatible_chat_completions_body("model-a", &request);
        assert!(chat_body.get("tools").is_some());
        assert_eq!(chat_body["tool_choice"], "auto");

        let codex_body = codex_responses_body("gpt-5", &request);
        assert!(codex_body.get("tools").is_some());
        assert_eq!(codex_body["tool_choice"], "auto");
        assert_eq!(codex_body["parallel_tool_calls"], true);
    }

    #[test]
    fn codex_reasoning_effort_serializes_only_for_supported_explicit_levels() {
        for (level, expected) in [
            (crate::thinking::ThinkingLevel::Low, "low"),
            (crate::thinking::ThinkingLevel::Medium, "medium"),
            (crate::thinking::ThinkingLevel::High, "high"),
        ] {
            let request = ProviderRequest::new("gpt-5", vec![ChatMessage::user("think")])
                .with_thinking_level(level);
            let body = codex_responses_body("gpt-5", &request);
            assert_eq!(body["reasoning"]["effort"], expected);
        }

        let default = ProviderRequest::new("gpt-5", vec![ChatMessage::user("think")])
            .with_thinking_level(crate::thinking::ThinkingLevel::Default);
        assert!(codex_responses_body("gpt-5", &default)
            .get("reasoning")
            .is_none());

        let unsupported = ProviderRequest::new("gpt-4.1", vec![ChatMessage::user("think")])
            .with_thinking_level(crate::thinking::ThinkingLevel::High);
        assert!(codex_responses_body("gpt-4.1", &unsupported)
            .get("reasoning")
            .is_none());
    }

    #[test]
    fn custom_provider_bodies_omit_reasoning_even_when_request_has_thinking_level() {
        let request = ProviderRequest::new("gpt-5", vec![ChatMessage::user("think")])
            .with_thinking_level(crate::thinking::ThinkingLevel::High);
        let body = openai_compatible_chat_completions_body("gpt-5", &request);
        assert!(body.get("reasoning").is_none());
    }

    #[test]
    fn chat_ordered_conversation_replay_preserves_tool_boundaries() {
        let request = ProviderRequest::from_conversation(
            "model-a",
            vec![
                ProviderConversationItem::Message(ChatMessage::system("sys")),
                ProviderConversationItem::Message(ChatMessage::user("old")),
                ProviderConversationItem::ResponseItem(json!({
                    "type": "function_call",
                    "call_id": "call_1",
                    "name": "read",
                    "arguments": {"path":"a.txt"},
                    "status": "completed"
                })),
                ProviderConversationItem::ToolResult(ProviderToolResult {
                    call_id: "call_1".to_string(),
                    tool_name: "read".to_string(),
                    success: true,
                    output: "file contents".to_string(),
                }),
                ProviderConversationItem::Message(ChatMessage::assistant("done")),
                ProviderConversationItem::Message(ChatMessage::user("current")),
            ],
        );

        let body = openai_compatible_chat_completions_body("model-a", &request);
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(messages[0]["role"], "system");
        assert_eq!(messages[1]["role"], "user");
        assert_eq!(messages[2]["role"], "assistant");
        assert_eq!(messages[2]["tool_calls"][0]["id"], "call_1");
        assert_eq!(messages[3]["role"], "tool");
        assert_eq!(messages[3]["tool_call_id"], "call_1");
        assert_eq!(messages[4]["role"], "assistant");
        assert_eq!(messages[5]["content"], "current");
    }

    #[test]
    fn codex_ordered_conversation_replay_preserves_tool_boundaries() {
        let request = ProviderRequest::from_conversation(
            "gpt-5",
            vec![
                ProviderConversationItem::Message(ChatMessage::system("sys")),
                ProviderConversationItem::Message(ChatMessage::user("old")),
                ProviderConversationItem::ResponseItem(json!({
                    "type": "function_call",
                    "call_id": "call_1",
                    "name": "read",
                    "arguments": "{\"path\":\"a.txt\"}",
                    "status": "completed"
                })),
                ProviderConversationItem::ToolResult(ProviderToolResult {
                    call_id: "call_1".to_string(),
                    tool_name: "read".to_string(),
                    success: true,
                    output: "file contents".to_string(),
                }),
                ProviderConversationItem::Message(ChatMessage::assistant("done")),
                ProviderConversationItem::Message(ChatMessage::user("current")),
            ],
        );

        let body = codex_responses_body("gpt-5", &request);
        assert_eq!(body["instructions"], "sys");
        let input = body["input"].as_array().unwrap();
        assert_eq!(input[0]["role"], "user");
        assert_eq!(input[1]["type"], "function_call");
        assert_eq!(input[1]["call_id"], "call_1");
        assert_eq!(input[2]["type"], "function_call_output");
        assert_eq!(input[2]["call_id"], "call_1");
        assert_eq!(input[3]["role"], "assistant");
        assert_eq!(input[4]["content"], "current");
    }

    #[test]
    fn openai_compatible_chat_body_converts_response_tool_items_to_chat_messages() {
        let request = ProviderRequest::new("model-a", vec![ChatMessage::user("inspect")])
            .with_response_items(vec![
                json!({
                    "type": "function_call",
                    "call_id": "call_1",
                    "name": "read",
                    "arguments": {"path": "src/lib.rs"},
                    "status": "completed"
                }),
                json!({
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": "file contents"
                }),
            ])
            .with_tool_results(vec![ProviderToolResult {
                call_id: "call_1".to_string(),
                tool_name: "read".to_string(),
                success: true,
                output: "file contents".to_string(),
            }]);

        let body = openai_compatible_chat_completions_body("model-a", &request);
        let messages = body["messages"].as_array().unwrap();

        assert_eq!(messages[1]["role"], "assistant");
        assert_eq!(messages[1]["content"], " ");
        assert_eq!(messages[1]["tool_calls"][0]["id"], "call_1");
        assert_eq!(messages[1]["tool_calls"][0]["type"], "function");
        assert_eq!(messages[1]["tool_calls"][0]["function"]["name"], "read");
        assert_eq!(
            messages[1]["tool_calls"][0]["function"]["arguments"],
            r#"{"path":"src/lib.rs"}"#
        );
        assert_eq!(messages[2]["role"], "tool");
        assert_eq!(messages[2]["tool_call_id"], "call_1");
        assert_eq!(messages[2]["content"], "file contents");
        assert_eq!(
            messages
                .iter()
                .filter(|message| message["role"] == "tool")
                .count(),
            1
        );

        for message in messages {
            assert!(message.get("role").and_then(Value::as_str).is_some());
            assert!(!message.as_object().unwrap().contains_key("type"));
            assert!(!message.as_object().unwrap().contains_key("call_id"));
            assert!(!message.as_object().unwrap().contains_key("arguments"));
            assert!(!message.as_object().unwrap().contains_key("status"));
            assert!(!message.as_object().unwrap().contains_key("output"));
        }
    }

    #[test]
    fn openai_compatible_chat_body_deduplicates_chat_and_response_tool_calls() {
        let request = ProviderRequest::new("model-a", vec![ChatMessage::user("inspect")])
            .with_response_items(vec![
                json!({
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": {"name": "read", "arguments": "{\"path\":\"src/lib.rs\"}"}
                    }]
                }),
                json!({
                    "type": "function_call",
                    "call_id": "call_1",
                    "name": "read",
                    "arguments": {"path": "src/lib.rs"},
                    "status": "completed"
                }),
            ]);

        let body = openai_compatible_chat_completions_body("model-a", &request);
        let messages = body["messages"].as_array().unwrap();

        assert_eq!(
            messages
                .iter()
                .filter(|message| message.get("tool_calls").is_some())
                .count(),
            1
        );
        assert_eq!(messages[1]["content"], " ");
    }

    #[test]
    fn parse_openai_compatible_model_catalog_response_preserves_provider_native_slash_ids() {
        let entries = parse_openai_compatible_model_catalog_response(
            "foundry",
            r#"{"data":[{"id":"gpt-5-nano"},{"id":"minimaxai/minimax-m2.7"},{"id":"moonshotai/kimi-k2.5"},{"id":"qwen3.5:9b"},{"id":"Qwen/Qwen3.6-35B-A3B-FP8"}]}"#,
        )
        .unwrap();

        assert_eq!(
            entries
                .iter()
                .map(|entry| (
                    entry.provider.as_str(),
                    entry.model.as_str(),
                    entry.id.as_str()
                ))
                .collect::<Vec<_>>(),
            vec![
                ("foundry", "gpt-5-nano", "foundry/gpt-5-nano"),
                (
                    "foundry",
                    "minimaxai/minimax-m2.7",
                    "foundry/minimaxai/minimax-m2.7"
                ),
                (
                    "foundry",
                    "moonshotai/kimi-k2.5",
                    "foundry/moonshotai/kimi-k2.5"
                ),
                ("foundry", "qwen3.5:9b", "foundry/qwen3.5:9b"),
                (
                    "foundry",
                    "Qwen/Qwen3.6-35B-A3B-FP8",
                    "foundry/Qwen/Qwen3.6-35B-A3B-FP8"
                ),
            ]
        );
    }
}
