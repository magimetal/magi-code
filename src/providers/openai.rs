use crate::{
    agent::cancellation::AgentCancellation,
    login::OPENAI_CODEX_RELOGIN_GUIDANCE,
    model_catalog::ModelCatalogEntry,
    providers::{
        CODEX_MODELS_URL, CODEX_RESPONSES_URL, ChatMessage, HttpRequest, HttpTransport,
        MessageRole, ProviderConversationItem, ProviderEvent, ProviderRequest, ProviderToolResult,
        error::{codex_session_expired_provider_error, retryable_provider_error},
        stream::StreamParser,
        transport::{read_bounded_redacted_response_body, sanitize_provider_error_url},
    },
    tools::mvp_tool_definitions_json_with_parallel_subagents,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    fmt,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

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

    fn stream_cancellable(
        &self,
        request: ProviderRequest,
        cancellation: &AgentCancellation,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        cancellation.check()?;
        self.stream(request, on_event)
    }
}

#[derive(Debug, Clone)]
pub struct OpenAiCompatibleProvider<T> {
    model: String,
    api_key: Option<String>,
    chat_completions_url: String,
    responses_url: String,
    models_url: String,
    use_responses_endpoint: bool,
    provider_id: String,
    transport: T,
}

impl<T> OpenAiCompatibleProvider<T> {
    pub fn custom(
        provider_id: impl Into<String>,
        model: impl Into<String>,
        api_key: Option<String>,
        base_url: impl Into<String>,
        use_responses_endpoint: bool,
        transport: T,
    ) -> Self {
        let base_url = base_url.into();
        Self {
            model: model.into(),
            api_key,
            chat_completions_url: format!("{base_url}/chat/completions"),
            responses_url: format!("{base_url}/responses"),
            models_url: format!("{base_url}/models"),
            use_responses_endpoint,
            provider_id: provider_id.into(),
            transport,
        }
    }

    pub fn build_http_request(&self, request: &ProviderRequest) -> HttpRequest {
        let (url, body) = if self.use_responses_endpoint {
            (
                self.responses_url.clone(),
                openai_compatible_responses_body(&self.model, request),
            )
        } else {
            (
                self.chat_completions_url.clone(),
                openai_compatible_chat_completions_body(&self.model, request),
            )
        };
        HttpRequest {
            method: "POST".to_string(),
            url,
            headers: sse_json_headers(self.api_key.as_deref()),
            body,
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
        let text = fetch_model_catalog_response_text(
            self.build_model_catalog_request(),
            &self.provider_id,
        )?;
        parse_openai_compatible_model_catalog_response(&self.provider_id, &text)
    }
}

impl<T: HttpTransport + Send + Sync> Provider for OpenAiCompatibleProvider<T> {
    fn stream(
        &self,
        request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.stream_cancellable(request, &AgentCancellation::default(), on_event)
    }

    fn stream_cancellable(
        &self,
        request: ProviderRequest,
        cancellation: &AgentCancellation,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let semantic_progress_timeout = request
            .semantic_progress_timeout()
            .unwrap_or(PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT);
        stream_with_transport(
            &self.transport,
            self.build_http_request(&request),
            cancellation,
            semantic_progress_timeout,
            on_event,
        )
    }
}

#[derive(Clone)]
pub struct OpenAiCodexProvider<T> {
    model: String,
    access_token: String,
    account_id: Option<String>,
    transport: T,
    auth_refresh: Option<Arc<dyn Fn() -> anyhow::Result<CodexRefreshedAuth> + Send + Sync>>,
}

pub(crate) struct CodexRefreshedAuth {
    pub(crate) access_token: String,
    pub(crate) account_id: Option<String>,
}

impl<T: fmt::Debug> fmt::Debug for OpenAiCodexProvider<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OpenAiCodexProvider")
            .field("model", &self.model)
            .field("access_token", &"<redacted>")
            .field(
                "account_id",
                &self.account_id.as_ref().map(|_| "<redacted>"),
            )
            .field("auth_refresh", &self.auth_refresh.is_some())
            .field("transport", &self.transport)
            .finish()
    }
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
            auth_refresh: None,
        }
    }

    pub(crate) fn with_auth_refresh(
        mut self,
        refresh: impl Fn() -> anyhow::Result<CodexRefreshedAuth> + Send + Sync + 'static,
    ) -> Self {
        self.auth_refresh = Some(Arc::new(refresh));
        self
    }

    pub fn build_http_request(&self, request: &ProviderRequest) -> anyhow::Result<HttpRequest> {
        self.build_http_request_with_auth(request, &self.access_token, &self.account_id)
    }

    fn build_http_request_with_auth(
        &self,
        request: &ProviderRequest,
        access_token: &str,
        account_id: &Option<String>,
    ) -> anyhow::Result<HttpRequest> {
        let account_id = Self::codex_account_id_for(access_token, account_id)?;
        Ok(HttpRequest {
            method: "POST".to_string(),
            url: CODEX_RESPONSES_URL.to_string(),
            headers: codex_sse_headers(access_token, &account_id),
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
        let text =
            fetch_model_catalog_response_text(self.build_model_catalog_request()?, "openai-codex")?;
        parse_codex_model_catalog_response(&text)
    }

    fn codex_account_id(&self) -> anyhow::Result<String> {
        Self::codex_account_id_for(&self.access_token, &self.account_id)
    }

    fn codex_account_id_for(
        access_token: &str,
        account_id: &Option<String>,
    ) -> anyhow::Result<String> {
        account_id
            .clone()
            .or_else(|| extract_chatgpt_account_id(access_token).ok())
            .ok_or_else(|| anyhow::anyhow!("missing ChatGPT account id for provider 'openai-codex'; import provider-keyed OAuth auth with accountId or a JWT access token containing https://api.openai.com/auth.chatgpt_account_id"))
    }
}

impl<T: HttpTransport + Send + Sync> Provider for OpenAiCodexProvider<T> {
    fn stream(
        &self,
        request: ProviderRequest,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.stream_cancellable(request, &AgentCancellation::default(), on_event)
    }

    fn stream_cancellable(
        &self,
        request: ProviderRequest,
        cancellation: &AgentCancellation,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let semantic_progress_timeout = request
            .semantic_progress_timeout()
            .unwrap_or(PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT);
        let http_request = self.build_http_request(&request)?;
        let result = stream_with_transport_attempt_result(
            &self.transport,
            http_request,
            cancellation,
            semantic_progress_timeout,
            on_event,
        );
        match result {
            Err(attempt_error)
                if !attempt_error.made_semantic_progress
                    && codex_session_expired_provider_error(&attempt_error.error) =>
            {
                self.refresh_and_retry_session_expired_request(
                    &request,
                    cancellation,
                    semantic_progress_timeout,
                    on_event,
                )
            }
            Err(attempt_error) => Err(attempt_error.error),
            Ok(()) => Ok(()),
        }
    }
}

impl<T: HttpTransport + Send + Sync> OpenAiCodexProvider<T> {
    fn refresh_and_retry_session_expired_request(
        &self,
        request: &ProviderRequest,
        cancellation: &AgentCancellation,
        semantic_progress_timeout: Duration,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let Some(refresh) = &self.auth_refresh else {
            anyhow::bail!(
                "openai-codex session expired and automatic refresh is unavailable; {OPENAI_CODEX_RELOGIN_GUIDANCE}"
            );
        };
        let refreshed = refresh().map_err(|error| {
            anyhow::anyhow!(
                "automatic openai-codex session refresh failed; {OPENAI_CODEX_RELOGIN_GUIDANCE}: {error}"
            )
        })?;
        let retry_request = self.build_http_request_with_auth(
            request,
            &refreshed.access_token,
            &refreshed.account_id,
        )?;
        stream_with_transport(
            &self.transport,
            retry_request,
            cancellation,
            semantic_progress_timeout,
            on_event,
        )
        .map_err(|error| {
            anyhow::anyhow!(
                "automatic openai-codex session refresh/retry failed; {OPENAI_CODEX_RELOGIN_GUIDANCE}: {error}"
            )
        })
    }
}

const PROVIDER_STREAM_MAX_ATTEMPTS: usize = 3;

#[cfg(not(test))]
const PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(test)]
const PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT: Duration = Duration::from_millis(10);

struct StreamAttemptError {
    error: anyhow::Error,
    made_semantic_progress: bool,
}

fn stream_with_transport<T: HttpTransport>(
    transport: &T,
    http_request: HttpRequest,
    cancellation: &AgentCancellation,
    semantic_progress_timeout: Duration,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    stream_with_transport_attempt_result(
        transport,
        http_request,
        cancellation,
        semantic_progress_timeout,
        on_event,
    )
    .map_err(|attempt_error| attempt_error.error)
}

fn stream_with_transport_attempt_result<T: HttpTransport>(
    transport: &T,
    http_request: HttpRequest,
    cancellation: &AgentCancellation,
    semantic_progress_timeout: Duration,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> Result<(), StreamAttemptError> {
    let mut last_retryable_error = None;
    for attempt in 1..=PROVIDER_STREAM_MAX_ATTEMPTS {
        if let Err(error) = cancellation.check() {
            return Err(StreamAttemptError {
                error,
                made_semantic_progress: false,
            });
        }
        match stream_attempt(
            transport,
            http_request.clone(),
            cancellation,
            semantic_progress_timeout,
            on_event,
        ) {
            Ok(()) => return Ok(()),
            Err(attempt_error)
                if !attempt_error.made_semantic_progress
                    && retryable_provider_error(&attempt_error.error)
                    && attempt < PROVIDER_STREAM_MAX_ATTEMPTS =>
            {
                last_retryable_error = Some(attempt_error.error);
                if let Err(error) = sleep_cancellable(provider_retry_backoff(attempt), cancellation)
                {
                    return Err(StreamAttemptError {
                        error,
                        made_semantic_progress: false,
                    });
                }
            }
            Err(attempt_error)
                if !attempt_error.made_semantic_progress
                    && retryable_provider_error(&attempt_error.error) =>
            {
                let error = attempt_error.error;
                return Err(StreamAttemptError {
                    error: anyhow::anyhow!(
                        "provider request failed after {PROVIDER_STREAM_MAX_ATTEMPTS} attempts: {error}"
                    ),
                    made_semantic_progress: false,
                });
            }
            Err(attempt_error) => return Err(attempt_error),
        }
    }
    let error = last_retryable_error
        .map(|error| error.to_string())
        .unwrap_or_else(|| "unknown provider retry failure".to_string());
    Err(StreamAttemptError {
        error: anyhow::anyhow!(
            "provider request failed after {PROVIDER_STREAM_MAX_ATTEMPTS} attempts: {error}"
        ),
        made_semantic_progress: false,
    })
}

fn stream_attempt<T: HttpTransport>(
    transport: &T,
    http_request: HttpRequest,
    cancellation: &AgentCancellation,
    semantic_progress_timeout: Duration,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> Result<(), StreamAttemptError> {
    let mut parser = StreamParser::default();
    let mut made_semantic_progress = false;
    let mut last_semantic_progress = Instant::now();
    let stream_result =
        transport.stream_json_cancellable(http_request, cancellation, &mut |chunk| {
            cancellation.check()?;
            let outcome = parser.push_chunk_outcome(chunk)?;
            if outcome.semantic_progress {
                made_semantic_progress = true;
                last_semantic_progress = Instant::now();
            } else if last_semantic_progress.elapsed() >= semantic_progress_timeout {
                return Err(crate::providers::error::ProviderError::stream_terminal(
                    "provider stream no semantic progress before timeout",
                )
                .into());
            }
            cancellation.check()?;
            for event in outcome.events {
                on_event(event)?;
                cancellation.check()?;
            }
            cancellation.check()?;
            Ok(())
        });
    if let Err(error) = stream_result {
        return Err(StreamAttemptError {
            error,
            made_semantic_progress,
        });
    }
    let finish_events = match parser.finish() {
        Ok(events) => events,
        Err(error) => {
            return Err(StreamAttemptError {
                error,
                made_semantic_progress,
            });
        }
    };
    if !finish_events.is_empty() {
        made_semantic_progress = true;
    }
    for event in finish_events {
        if let Err(error) = on_event(event) {
            return Err(StreamAttemptError {
                error,
                made_semantic_progress,
            });
        }
        if let Err(error) = cancellation.check() {
            return Err(StreamAttemptError {
                error,
                made_semantic_progress,
            });
        }
    }
    Ok(())
}

fn sleep_cancellable(duration: Duration, cancellation: &AgentCancellation) -> anyhow::Result<()> {
    const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(25);
    let start = Instant::now();
    loop {
        cancellation.check()?;
        let elapsed = start.elapsed();
        if elapsed >= duration {
            return Ok(());
        }
        std::thread::sleep(duration.saturating_sub(elapsed).min(CANCEL_POLL_INTERVAL));
    }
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
    Duration::from_millis(100)
}

fn package_user_agent() -> String {
    format!("magi-code/{}", env!("CARGO_PKG_VERSION"))
}

fn fetch_model_catalog_response_text(
    request: HttpRequest,
    provider_id: &str,
) -> anyhow::Result<String> {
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
        let status = response.status();
        let endpoint = sanitize_provider_error_url(&request.url);
        let body = read_bounded_redacted_response_body(response);
        anyhow::bail!(
            "{provider_id} model discovery failed for {endpoint} with status {status}: {body}"
        );
    }
    Ok(response.text()?)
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
        entries.push(ModelCatalogEntry::new(provider_id, model));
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
    crate::config::extract_chatgpt_account_id_from_jwt(access_token)
}

pub(crate) fn openai_compatible_chat_completions_body(
    model: &str,
    request: &ProviderRequest,
) -> Value {
    let mut state = ChatBodyBuildState::default();
    for item in request.conversation_items() {
        state.append_conversation_item(item);
    }
    let mut body = json!({
        "model": model,
        "stream": request.stream,
        "messages": state.messages,
    });
    if request.stream {
        body["stream_options"] = json!({"include_usage": true});
    }
    if request.tools_enabled() {
        body["tools"] = chat_completion_tools_json(request.parallel_subagents_tool_enabled());
        body["tool_choice"] = json!("auto");
    }
    if request.explicit_reasoning_supported()
        && let Some(effort) = request.thinking_level.explicit_effort()
    {
        body["reasoning_effort"] = json!(effort);
    }
    body
}

pub(crate) fn openai_compatible_responses_body(model: &str, request: &ProviderRequest) -> Value {
    let instructions = response_instructions(request);
    let mut input = Vec::new();
    for item in request.conversation_items() {
        append_conversation_item_as_custom_response_input(&mut input, item);
    }
    let mut body = json!({
        "model": model,
        "store": false,
        "stream": request.stream,
        "instructions": instructions,
        "input": input,
        "include": ["reasoning.encrypted_content"],
    });
    if let Some(prompt_cache_key) = request.prompt_cache_key() {
        body["prompt_cache_key"] = json!(prompt_cache_key);
    }
    if request.tools_enabled() {
        body["tools"] = mvp_tool_definitions_json_with_parallel_subagents(
            request.parallel_subagents_tool_enabled(),
        );
        body["tool_choice"] = json!("auto");
    }
    if request.explicit_reasoning_supported() {
        let mut reasoning = json!({"summary": "auto"});
        if let Some(effort) = request.thinking_level.explicit_effort() {
            reasoning["effort"] = json!(effort);
        }
        body["reasoning"] = reasoning;
    }
    body
}

#[derive(Debug, Default)]
struct ChatBodyBuildState {
    messages: Vec<Value>,
    seen_tool_calls: HashSet<String>,
    seen_tool_results: HashSet<String>,
}

impl ChatBodyBuildState {
    fn append_conversation_item(&mut self, item: &ProviderConversationItem) {
        match item {
            ProviderConversationItem::Message(message) => {
                self.messages.push(chat_completion_message_json(message))
            }
            ProviderConversationItem::ResponseItem(item) => self.append_response_item(item),
            ProviderConversationItem::ToolResult(result) => {
                if self.seen_tool_results.insert(result.call_id.clone()) {
                    self.messages.push(chat_tool_result_message(result));
                }
            }
            ProviderConversationItem::LegacyReplayNote {
                event_type,
                content,
            } => {
                self.messages.push(json!({
                    "role": "user",
                    "content": ProviderConversationItem::legacy_note_text(event_type, content),
                }));
            }
        }
    }

    fn append_response_item(&mut self, item: &Value) {
        if item.get("type").and_then(Value::as_str) == Some("function_call") {
            let Some(call_id) = item.get("call_id").and_then(Value::as_str) else {
                return;
            };
            let Some(name) = item.get("name").and_then(Value::as_str) else {
                return;
            };
            if !self.seen_tool_calls.insert(call_id.to_string()) {
                return;
            }
            self.messages.push(json!({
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
            if !self.seen_tool_results.insert(call_id.to_string()) {
                return;
            }
            self.messages.push(json!({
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
                record_chat_tool_call_ids(&mut self.seen_tool_calls, &message["tool_calls"]);
            }
        } else if role == "tool"
            && let Some(tool_call_id) = item.get("tool_call_id").and_then(Value::as_str)
        {
            message["tool_call_id"] = json!(tool_call_id);
            self.seen_tool_results.insert(tool_call_id.to_string());
        }
        self.messages.push(message);
    }
}

fn chat_completion_message_json(message: &ChatMessage) -> Value {
    json!({
        "role": message.role.as_api_str(),
        "content": message.content,
    })
}

static CHAT_COMPLETION_TOOLS_JSON: OnceLock<Value> = OnceLock::new();

fn chat_completion_tools_json(include_parallel_subagents: bool) -> Value {
    if include_parallel_subagents {
        CHAT_COMPLETION_TOOLS_JSON
            .get_or_init(|| build_chat_completion_tools_json(true))
            .clone()
    } else {
        build_chat_completion_tools_json(false)
    }
}

fn build_chat_completion_tools_json(include_parallel_subagents: bool) -> Value {
    let tools = mvp_tool_definitions_json_with_parallel_subagents(include_parallel_subagents)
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

fn record_chat_tool_call_ids(seen_tool_calls: &mut HashSet<String>, tool_calls: &Value) {
    for call in tool_calls.as_array().into_iter().flatten() {
        if let Some(id) = call.get("id").and_then(Value::as_str) {
            seen_tool_calls.insert(id.to_string());
        }
    }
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

pub(crate) fn codex_responses_body(model: &str, request: &ProviderRequest) -> Value {
    let instructions = response_instructions(request);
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
    if let Some(prompt_cache_key) = request.prompt_cache_key() {
        body["prompt_cache_key"] = json!(prompt_cache_key);
    }
    if request.tools_enabled() {
        body["tools"] = mvp_tool_definitions_json_with_parallel_subagents(
            request.parallel_subagents_tool_enabled(),
        );
        body["tool_choice"] = json!("auto");
        body["parallel_tool_calls"] = json!(true);
    }
    insert_reasoning(&mut body, model, request.thinking_level);
    body
}

fn response_instructions(request: &ProviderRequest) -> String {
    request
        .conversation_items()
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::Message(message) if message.role == MessageRole::System => {
                Some(message.content.as_str())
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n\n")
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

fn append_conversation_item_as_custom_response_input(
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
            input.push(sanitize_custom_stateless_response_item(item));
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

fn sanitize_custom_stateless_response_item(item: &Value) -> Value {
    let mut item = item.clone();
    if matches!(
        item.get("type").and_then(Value::as_str),
        Some("reasoning" | "function_call")
    ) && let Value::Object(fields) = &mut item
    {
        fields.remove("id");
        fields.remove("status");
    }
    item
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
    if !crate::thinking::supports_explicit_reasoning(crate::providers::OPENAI_CODEX_PROVIDER, model)
    {
        return;
    }
    let mut reasoning = json!({"summary": "auto"});
    if let Some(effort) = thinking_level.explicit_effort() {
        reasoning["effort"] = json!(effort);
    }
    body["reasoning"] = reasoning;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::cancellation::{AgentCancellationHandle, is_run_canceled};
    use crate::tools::mvp_tool_definitions_json;

    #[derive(Debug, Clone)]
    struct NoopTransport;

    fn compressed_tool_request() -> ProviderRequest {
        ProviderRequest::from_conversation(
            "model-a",
            vec![ProviderConversationItem::ToolResult(ProviderToolResult {
                call_id: "call_1".to_string(),
                tool_name: "bash".to_string(),
                success: true,
                output: "[tool_output_compression]\ntool: bash\nrule: bash.git_status\nRAW_ABSENT_SUMMARY".to_string(),
            })],
        )
    }

    #[test]
    fn responses_body_uses_curated_provider_tool_result_output() {
        let body = codex_responses_body("model-a", &compressed_tool_request());
        let item = body["input"].as_array().unwrap().first().unwrap();

        assert_eq!(item["type"], "function_call_output");
        assert_eq!(
            item["output"],
            "[tool_output_compression]\ntool: bash\nrule: bash.git_status\nRAW_ABSENT_SUMMARY"
        );
        assert!(body.to_string().contains("[tool_output_compression]"));
        assert!(!body.to_string().contains("RAW_TOOL_OUTPUT_POISON"));
    }

    #[test]
    fn chat_body_uses_curated_provider_tool_result_output() {
        let body = openai_compatible_chat_completions_body("model-a", &compressed_tool_request());
        let message = body["messages"].as_array().unwrap().first().unwrap();

        assert_eq!(message["role"], "tool");
        assert_eq!(
            message["content"],
            "[tool_output_compression]\ntool: bash\nrule: bash.git_status\nRAW_ABSENT_SUMMARY"
        );
        assert!(body.to_string().contains("[tool_output_compression]"));
        assert!(!body.to_string().contains("RAW_TOOL_OUTPUT_POISON"));
    }

    #[test]
    fn chat_completion_tools_cache_matches_uncached_transform_and_preserves_order() {
        let cached = chat_completion_tools_json(true);
        let rebuilt = build_chat_completion_tools_json(true);

        assert_eq!(cached, rebuilt);
        assert_eq!(chat_completion_tools_json(true), cached);
        let chat_names = cached
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["function"]["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        let response_tools = mvp_tool_definitions_json();
        let response_names = response_tools
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(chat_names, response_names);
    }

    #[test]
    fn edit_tool_schema_exposes_optional_allow_multiple_matches() {
        let definitions = mvp_tool_definitions_json();
        let edit = definitions
            .as_array()
            .unwrap()
            .iter()
            .find(|definition| definition["name"] == "edit")
            .expect("edit tool definition");
        let parameters = &edit["parameters"];

        assert_eq!(
            parameters["properties"]["allow_multiple_matches"]["type"],
            "boolean"
        );
        assert_eq!(parameters["required"], json!(["path", "edits"]));
        assert_eq!(parameters["additionalProperties"], false);
        assert_eq!(
            parameters["properties"]["edits"]["items"]["required"],
            json!(["oldText", "newText"])
        );
        assert_eq!(
            parameters["properties"]["edits"]["items"]["additionalProperties"],
            false
        );

        let chat_tools = chat_completion_tools_json(true);
        let chat_edit = chat_tools
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["function"]["name"] == "edit")
            .expect("chat edit tool definition");
        assert_eq!(chat_edit["function"]["parameters"], *parameters);
    }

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

    #[derive(Debug, Clone)]
    struct ChunkTransport {
        chunks: Vec<&'static str>,
        delivered: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    impl HttpTransport for ChunkTransport {
        fn stream_json(
            &self,
            _request: HttpRequest,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            for chunk in &self.chunks {
                self.delivered
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                on_chunk(chunk)?;
            }
            Ok(())
        }
    }

    #[test]
    fn stream_with_transport_returns_stream_parser_errors() {
        let delivered = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let transport = ChunkTransport {
            chunks: vec!["data: {bad}\n\n", "data: {\"delta\":\"late\"}\n\n"],
            delivered: std::sync::Arc::clone(&delivered),
        };
        let request = HttpRequest {
            method: "POST".to_string(),
            url: "https://provider.test/v1/chat/completions".to_string(),
            headers: BTreeMap::new(),
            body: Value::Null,
        };

        let error = stream_with_transport(
            &transport,
            request,
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            &mut |_| Ok(()),
        )
        .unwrap_err()
        .to_string();

        assert!(
            error.contains("malformed provider SSE data JSON"),
            "{error}"
        );
        assert_eq!(delivered.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn retry_backoff_sleep_observes_cancellation_promptly() {
        let (cancellation, handle): (AgentCancellation, AgentCancellationHandle) =
            AgentCancellation::default().child_token();
        let started = Instant::now();
        let canceler = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            handle.cancel();
        });

        let error = sleep_cancellable(Duration::from_secs(5), &cancellation).unwrap_err();
        canceler.join().unwrap();

        assert!(is_run_canceled(&error));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn custom_no_auth_requests_omit_authorization_headers() {
        let provider = OpenAiCompatibleProvider::custom(
            "local-ai",
            "model-a",
            None,
            "http://localhost:8080/v1",
            false,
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
        assert!(
            !provider
                .build_model_catalog_request()
                .headers
                .contains_key("authorization")
        );
    }

    #[test]
    fn custom_env_backed_requests_include_bearer_header() {
        let provider = OpenAiCompatibleProvider::custom(
            "local-ai",
            "model-a",
            Some("runtime-key".to_string()),
            "http://localhost:8080/v1",
            false,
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
    fn request_construction_selects_custom_chat_or_responses_endpoint_mode() {
        let messages = vec![ChatMessage::system("system"), ChatMessage::user("hello")];
        let request = ProviderRequest::new("ignored", messages);
        let chat_provider = OpenAiCompatibleProvider::custom(
            "local-ai",
            "model-a",
            Some("runtime-key".to_string()),
            "http://localhost:8080/v1",
            false,
            NoopTransport,
        );
        let chat = chat_provider.build_http_request(&request);
        assert_eq!(chat.url, "http://localhost:8080/v1/chat/completions");
        assert!(chat.body.get("messages").is_some());
        assert!(chat.body.get("input").is_none());
        assert!(chat.body.get("include").is_none());

        let responses_provider = OpenAiCompatibleProvider::custom(
            "local-ai",
            "model-a",
            Some("runtime-key".to_string()),
            "http://localhost:8080/v1",
            true,
            NoopTransport,
        );
        let responses = responses_provider.build_http_request(&request);
        assert_eq!(responses.url, "http://localhost:8080/v1/responses");
        let expected_bearer = ["Bearer", "runtime-key"].join(" ");
        assert_eq!(responses.headers["authorization"], expected_bearer);
        assert_eq!(responses.body["model"], "model-a");
        assert_eq!(responses.body["store"], false);
        assert_eq!(responses.body["stream"], true);
        assert_eq!(responses.body["instructions"], "system");
        assert_eq!(responses.body["input"][0]["role"], "user");
        assert_eq!(responses.body["tool_choice"], "auto");
        assert!(responses.body.get("tools").is_some());
        assert!(responses.body.get("messages").is_none());
        assert!(responses.body.get("reasoning_effort").is_none());
        assert_eq!(
            responses.body["include"],
            json!(["reasoning.encrypted_content"])
        );
        assert!(responses.body.get("text").is_none());
        assert!(responses.body.get("parallel_tool_calls").is_none());
    }

    #[test]
    fn prompt_cache_responses_and_codex_bodies_include_key_when_present() {
        let base_request = ProviderRequest::new("model-a", vec![ChatMessage::user("hello")]);
        let request = base_request
            .clone()
            .with_prompt_cache_key("magi-code-session-0123456789abcdef0123456789abcdef");

        let custom_with_key = openai_compatible_responses_body("model-a", &request);
        let custom_without_key = openai_compatible_responses_body("model-a", &base_request);
        let codex_with_key = codex_responses_body("gpt-5", &request);

        assert_eq!(
            custom_with_key["prompt_cache_key"],
            "magi-code-session-0123456789abcdef0123456789abcdef"
        );
        assert!(custom_without_key.get("prompt_cache_key").is_none());
        assert_eq!(
            codex_with_key["prompt_cache_key"],
            "magi-code-session-0123456789abcdef0123456789abcdef"
        );
    }

    #[test]
    fn prompt_cache_chat_body_requests_stream_usage_without_cache_key() {
        let mut streaming = ProviderRequest::new("model-a", vec![ChatMessage::user("hello")])
            .with_prompt_cache_key("magi-code-session-0123456789abcdef0123456789abcdef");
        streaming.stream = true;
        let mut non_streaming = streaming.clone();
        non_streaming.stream = false;

        let streaming_body = openai_compatible_chat_completions_body("model-a", &streaming);
        let non_streaming_body = openai_compatible_chat_completions_body("model-a", &non_streaming);

        assert_eq!(streaming_body["stream_options"]["include_usage"], true);
        assert!(streaming_body.get("prompt_cache_key").is_none());
        assert!(non_streaming_body.get("stream_options").is_none());
    }

    #[test]
    fn custom_responses_headers_stay_custom_provider_only() {
        let request = ProviderRequest::new("model-a", vec![ChatMessage::user("hello")]);
        let no_key = OpenAiCompatibleProvider::custom(
            "local-ai",
            "model-a",
            None,
            "http://localhost:8080/v1",
            true,
            NoopTransport,
        )
        .build_http_request(&request);
        assert_eq!(
            no_key.headers.keys().cloned().collect::<Vec<_>>(),
            vec!["accept", "content-type", "user-agent"]
        );
        assert!(!no_key.headers.contains_key("authorization"));

        let with_key = OpenAiCompatibleProvider::custom(
            "local-ai",
            "model-a",
            Some("runtime-key".to_string()),
            "http://localhost:8080/v1",
            true,
            NoopTransport,
        )
        .build_http_request(&request);
        assert_eq!(
            with_key.headers.keys().cloned().collect::<Vec<_>>(),
            vec!["accept", "authorization", "content-type", "user-agent"]
        );
        let expected_bearer = ["Bearer", "runtime-key"].join(" ");
        assert_eq!(with_key.headers["authorization"], expected_bearer);
        assert!(!with_key.headers.contains_key("chatgpt-account-id"));
        assert!(!with_key.headers.contains_key("originator"));
        assert!(!with_key.headers.contains_key("openai-beta"));
    }

    #[test]
    fn custom_responses_catalog_request_still_targets_models() {
        let provider = OpenAiCompatibleProvider::custom(
            "local-ai",
            "model-a",
            Some("runtime-key".to_string()),
            "http://localhost:8080/v1",
            true,
            NoopTransport,
        );

        let http = provider.build_model_catalog_request();

        assert_eq!(http.method, "GET");
        assert_eq!(http.url, "http://localhost:8080/v1/models");
        let expected_bearer = ["Bearer", "runtime-key"].join(" ");
        assert_eq!(http.headers["authorization"], expected_bearer);
        assert_eq!(http.body, Value::Null);
    }

    #[test]
    fn custom_responses_body_scrubs_unstored_response_item_ids() {
        let request = ProviderRequest::from_conversation(
            "model-a",
            vec![
                ProviderConversationItem::Message(ChatMessage::user("hello")),
                ProviderConversationItem::ResponseItem(json!({
                    "id": "rs_issue36",
                    "type": "reasoning",
                    "summary": [],
                    "encrypted_content": "enc_issue36",
                    "status": null
                })),
                ProviderConversationItem::ResponseItem(json!({
                    "id": "fc_issue36",
                    "type": "function_call",
                    "call_id": "call_issue36",
                    "name": "read",
                    "arguments": "{\"path\":\"a.txt\"}",
                    "status": "completed"
                })),
                ProviderConversationItem::ToolResult(ProviderToolResult {
                    call_id: "call_issue36".to_string(),
                    tool_name: "read".to_string(),
                    success: true,
                    output: "file contents".to_string(),
                }),
            ],
        );

        let body = openai_compatible_responses_body("model-a", &request);
        let input = body["input"].as_array().unwrap();
        let reasoning = &input[1];
        let function_call = &input[2];
        let tool_output = &input[3];

        assert_eq!(body["store"], false);
        assert_eq!(body["include"], json!(["reasoning.encrypted_content"]));
        assert_eq!(reasoning["type"], "reasoning");
        assert_eq!(reasoning["summary"], json!([]));
        assert_eq!(reasoning["encrypted_content"], "enc_issue36");
        assert!(reasoning.get("id").is_none());
        assert!(reasoning.get("status").is_none());
        assert_eq!(function_call["type"], "function_call");
        assert_eq!(function_call["call_id"], "call_issue36");
        assert_eq!(function_call["name"], "read");
        assert_eq!(function_call["arguments"], "{\"path\":\"a.txt\"}");
        assert!(function_call.get("id").is_none());
        assert!(function_call.get("status").is_none());
        assert_eq!(tool_output["type"], "function_call_output");
        assert_eq!(tool_output["call_id"], "call_issue36");
        assert_eq!(tool_output["output"], "file contents");
        assert_eq!(input.len(), 4);
    }

    #[test]
    fn custom_responses_body_preserves_tool_continuation_and_reasoning_shape() {
        let request = ProviderRequest::from_conversation(
            "model-a",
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
            ],
        )
        .with_thinking_level(crate::thinking::ThinkingLevel::High)
        .with_explicit_reasoning_support(true);

        let body = openai_compatible_responses_body("model-a", &request);
        let input = body["input"].as_array().unwrap();

        assert_eq!(body["instructions"], "sys");
        assert_eq!(body["reasoning"]["effort"], "high");
        assert_eq!(input[0]["role"], "user");
        assert_eq!(input[1]["type"], "function_call");
        assert_eq!(input[1]["call_id"], "call_1");
        assert_eq!(input[2]["type"], "function_call_output");
        assert_eq!(input[2]["call_id"], "call_1");
        assert_eq!(input.len(), 3);

        let unsupported = ProviderRequest::new("model-a", vec![ChatMessage::user("think")])
            .with_thinking_level(crate::thinking::ThinkingLevel::High);
        assert!(
            openai_compatible_responses_body("model-a", &unsupported)
                .get("reasoning")
                .is_none()
        );
    }

    #[test]
    fn codex_responses_body_keeps_replayed_response_item_metadata() {
        let request = ProviderRequest::from_conversation(
            "model-a",
            vec![
                ProviderConversationItem::Message(ChatMessage::user("hello")),
                ProviderConversationItem::ResponseItem(json!({
                    "id": "rs_codex",
                    "type": "reasoning",
                    "summary": [],
                    "status": null
                })),
                ProviderConversationItem::ResponseItem(json!({
                    "id": "fc_codex",
                    "type": "function_call",
                    "call_id": "call_codex",
                    "name": "read",
                    "arguments": "{\"path\":\"a.txt\"}",
                    "status": "completed"
                })),
            ],
        );

        let body = codex_responses_body("model-a", &request);
        let input = body["input"].as_array().unwrap();

        assert_eq!(body["include"], json!(["reasoning.encrypted_content"]));
        assert_eq!(input[1]["id"], "rs_codex");
        assert!(input[1].get("status").is_some());
        assert_eq!(input[2]["id"], "fc_codex");
        assert_eq!(input[2]["status"], "completed");
    }

    #[test]
    fn custom_responses_failure_diagnostic_redacts_secrets() {
        let api_key = "runtime-header-secret";
        let body_secret = ["sk", "fakeKeyOnlyForRedactionCoverage123"].join("-");
        let jwt = "eyJfakeHeader.eyJfakePayload.fakeSignature";
        let bearer = ["Bearer", "bodySecret123"].join(" ");
        let account_id = "acct-secret-123";
        let mut body_json = serde_json::Map::new();
        body_json.insert("error".to_string(), Value::String("invalid".to_string()));
        body_json.insert("api_key".to_string(), Value::String(body_secret.clone()));
        body_json.insert("authorization".to_string(), Value::String(bearer));
        body_json.insert("token".to_string(), Value::String(jwt.to_string()));
        body_json.insert(
            "accountId".to_string(),
            Value::String(account_id.to_string()),
        );
        let response_body = Value::Object(body_json).to_string();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!(
            "http://127.0.0.1:{}/v1",
            listener.local_addr().unwrap().port()
        );
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request_bytes = [0_u8; 2048];
            let _ = std::io::Read::read(&mut stream, &mut request_bytes);
            let headers = format!(
                "HTTP/1.1 401 Unauthorized\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                response_body.len()
            );
            let _ = std::io::Write::write_all(&mut stream, headers.as_bytes());
            let _ = std::io::Write::write_all(&mut stream, response_body.as_bytes());
        });
        let provider = OpenAiCompatibleProvider::custom(
            "local-ai",
            "model-a",
            Some(api_key.to_string()),
            base_url,
            true,
            crate::providers::ReqwestHttpTransport,
        );

        let error = provider
            .stream(
                ProviderRequest::new_without_tools("model-a", vec![ChatMessage::user("hello")]),
                &mut |_| Ok(()),
            )
            .unwrap_err()
            .to_string();
        handle.join().unwrap();

        assert!(error.contains("/v1/responses"), "{error}");
        assert!(error.contains("401 Unauthorized"), "{error}");
        assert!(error.contains("invalid"), "{error}");
        assert!(!error.contains(api_key), "{error}");
        assert!(!error.contains(&body_secret), "{error}");
        assert!(!error.contains("bodySecret123"), "{error}");
        assert!(!error.contains(jwt), "{error}");
        assert!(!error.contains(account_id), "{error}");
    }

    #[test]
    fn model_catalog_failure_body_is_bounded() {
        let secret = "sk-fakeKeyOnlyForRedactionCoverage123";
        let body = format!(
            r#"{{"error":"invalid","api_key":"{secret}","detail":"{}"}}"#,
            "x".repeat(crate::providers::transport::PROVIDER_ERROR_BODY_MAX_BYTES + 512)
        );
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://127.0.0.1:{}/v1/models?api_key=query-secret#fragment",
            listener.local_addr().unwrap().port()
        );
        let response_body = body.clone();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request_bytes = [0_u8; 1024];
            let _ = std::io::Read::read(&mut stream, &mut request_bytes);
            let headers = format!(
                "HTTP/1.1 500 Internal Server Error\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                response_body.len()
            );
            let _ = std::io::Write::write_all(&mut stream, headers.as_bytes());
            let _ = std::io::Write::write_all(&mut stream, response_body.as_bytes());
        });
        let request = HttpRequest {
            method: "GET".to_string(),
            url,
            headers: BTreeMap::new(),
            body: Value::Null,
        };

        let error = fetch_model_catalog_response_text(request, "local-ai")
            .unwrap_err()
            .to_string();
        handle.join().unwrap();

        assert!(error.contains("local-ai model discovery failed"), "{error}");
        assert!(error.contains("500 Internal Server Error"), "{error}");
        assert!(error.contains("http://127.0.0.1:"), "{error}");
        assert!(!error.contains("query-secret"), "{error}");
        assert!(!error.contains("fragment"), "{error}");
        assert!(!error.contains(secret), "{error}");
        assert!(error.contains("<truncated provider error body>"), "{error}");
        assert!(
            error.len() < crate::providers::transport::PROVIDER_ERROR_BODY_MAX_BYTES + 1024,
            "{}",
            error.len()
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
            false,
            NoopTransport,
        );
        let chat_body = chat_provider.build_http_request(&request).body;
        assert!(chat_body.get("tools").is_none());
        assert!(chat_body.get("tool_choice").is_none());
        assert!(chat_body.get("parallel_tool_calls").is_none());

        let responses_provider = OpenAiCompatibleProvider::custom(
            "local-ai",
            "model-a",
            None,
            "http://localhost:8080/v1",
            true,
            NoopTransport,
        );
        let responses_body = responses_provider.build_http_request(&request).body;
        assert!(responses_body.get("tools").is_none());
        assert!(responses_body.get("tool_choice").is_none());
        assert!(responses_body.get("parallel_tool_calls").is_none());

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
    fn provider_bodies_hide_parallel_subagents_when_request_disables_it() {
        let request = ProviderRequest::new("model-a", vec![ChatMessage::user("inspect")])
            .with_parallel_subagents_tool_enabled(false);

        let chat_body = openai_compatible_chat_completions_body("model-a", &request);
        let chat_names = chat_body["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["function"]["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert!(!chat_names.contains(&"parallel_subagents"));
        assert!(chat_names.contains(&"read"));

        let custom_body = openai_compatible_responses_body("model-a", &request);
        let custom_names = custom_body["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert!(!custom_names.contains(&"parallel_subagents"));
        assert!(custom_names.contains(&"read"));

        let codex_body = codex_responses_body("gpt-5", &request);
        let codex_names = codex_body["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert!(!codex_names.contains(&"parallel_subagents"));
        assert!(codex_names.contains(&"read"));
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
            assert_eq!(body["reasoning"]["summary"], "auto");
        }

        let default = ProviderRequest::new("gpt-5", vec![ChatMessage::user("think")])
            .with_thinking_level(crate::thinking::ThinkingLevel::Default);
        let default_body = codex_responses_body("gpt-5", &default);
        assert_eq!(default_body["reasoning"]["summary"], "auto");
        assert!(default_body["reasoning"].get("effort").is_none());

        let unsupported = ProviderRequest::new("gpt-4.1", vec![ChatMessage::user("think")])
            .with_thinking_level(crate::thinking::ThinkingLevel::High);
        assert!(
            codex_responses_body("gpt-4.1", &unsupported)
                .get("reasoning")
                .is_none()
        );
    }

    #[test]
    fn custom_provider_bodies_serialize_reasoning_only_when_supported() {
        let request = ProviderRequest::new("gpt-5", vec![ChatMessage::user("think")])
            .with_thinking_level(crate::thinking::ThinkingLevel::High)
            .with_explicit_reasoning_support(true);
        let body = openai_compatible_chat_completions_body("gpt-5", &request);
        assert_eq!(body["reasoning_effort"], "high");
        assert!(body.get("reasoning").is_none());
        assert!(body.get("summary").is_none());

        let default = ProviderRequest::new("gpt-5", vec![ChatMessage::user("think")])
            .with_thinking_level(crate::thinking::ThinkingLevel::Default)
            .with_explicit_reasoning_support(true);
        let default_body = openai_compatible_chat_completions_body("gpt-5", &default);
        assert!(default_body.get("reasoning_effort").is_none());
        assert!(default_body.get("reasoning").is_none());
        assert!(default_body.get("summary").is_none());

        let responses_body = openai_compatible_responses_body("gpt-5", &request);
        assert_eq!(responses_body["reasoning"]["effort"], "high");
        assert_eq!(responses_body["reasoning"]["summary"], "auto");

        let default_responses_body = openai_compatible_responses_body("gpt-5", &default);
        assert_eq!(default_responses_body["reasoning"]["summary"], "auto");
        assert!(default_responses_body["reasoning"].get("effort").is_none());
    }

    #[test]
    fn custom_responses_body_requests_reasoning_summary_when_supported() {
        let request = ProviderRequest::new("gpt-5", vec![ChatMessage::user("think")])
            .with_thinking_level(crate::thinking::ThinkingLevel::High)
            .with_explicit_reasoning_support(true);

        let body = openai_compatible_responses_body("gpt-5", &request);

        assert_eq!(body["reasoning"]["effort"], "high");
        assert_eq!(body["reasoning"]["summary"], "auto");
        assert_eq!(body["include"], json!(["reasoning.encrypted_content"]));
    }

    #[test]
    fn custom_provider_bodies_omit_reasoning_without_capability() {
        let request = ProviderRequest::new("gpt-5", vec![ChatMessage::user("think")])
            .with_thinking_level(crate::thinking::ThinkingLevel::High);
        let body = openai_compatible_chat_completions_body("gpt-5", &request);
        assert!(body.get("reasoning_effort").is_none());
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
    fn openai_compatible_chat_body_deduplicates_long_interleaved_tool_history() {
        let tool_pair_count = 96;
        let mut items = vec![
            ProviderConversationItem::Message(ChatMessage::user("inspect")),
            ProviderConversationItem::ResponseItem(json!({
                "role": "assistant",
                "content": null,
                "tool_calls": [{
                    "id": "call_chat_prior",
                    "type": "function",
                    "function": {"name": "read", "arguments": "{\"path\":\"prior.txt\"}"}
                }]
            })),
            ProviderConversationItem::ResponseItem(json!({
                "type": "function_call",
                "call_id": "call_chat_prior",
                "name": "duplicate_read",
                "arguments": {"path": "duplicate.txt"},
                "status": "completed"
            })),
            ProviderConversationItem::ResponseItem(json!({
                "role": "tool",
                "tool_call_id": "call_tool_prior",
                "content": "prior output"
            })),
            ProviderConversationItem::ToolResult(ProviderToolResult {
                call_id: "call_tool_prior".to_string(),
                tool_name: "read".to_string(),
                success: true,
                output: "duplicate prior output".to_string(),
            }),
        ];
        for index in 0..tool_pair_count {
            let call_id = format!("call_{index}");
            items.push(ProviderConversationItem::ResponseItem(json!({
                "type": "function_call",
                "call_id": call_id,
                "name": "read",
                "arguments": {"path": format!("fixtures/{index}.txt")},
                "status": "completed"
            })));
            if index % 12 == 0 {
                items.push(ProviderConversationItem::ResponseItem(json!({
                    "type": "function_call",
                    "call_id": format!("call_{index}"),
                    "name": "duplicate_read",
                    "arguments": {"path": "duplicate.txt"},
                    "status": "completed"
                })));
            }
            items.push(ProviderConversationItem::ToolResult(ProviderToolResult {
                call_id: format!("call_{index}"),
                tool_name: "read".to_string(),
                success: true,
                output: format!("file contents {index}"),
            }));
            if index % 12 == 0 {
                items.push(ProviderConversationItem::ResponseItem(json!({
                    "type": "function_call_output",
                    "call_id": format!("call_{index}"),
                    "output": "duplicate output"
                })));
                items.push(ProviderConversationItem::ToolResult(ProviderToolResult {
                    call_id: format!("call_{index}"),
                    tool_name: "read".to_string(),
                    success: true,
                    output: "duplicate output".to_string(),
                }));
            }
        }
        let request = ProviderRequest::from_conversation("model-a", items);

        let body = openai_compatible_chat_completions_body("model-a", &request);
        let messages = body["messages"].as_array().unwrap();
        let assistant_tool_calls = messages
            .iter()
            .filter(|message| message.get("tool_calls").is_some())
            .count();
        let tool_results = messages
            .iter()
            .filter(|message| message.get("role").and_then(Value::as_str) == Some("tool"))
            .count();

        assert_eq!(assistant_tool_calls, tool_pair_count + 1);
        assert_eq!(tool_results, tool_pair_count + 1);
        assert_eq!(messages.len(), 1 + 2 + tool_pair_count * 2);
        assert!(messages.iter().all(|message| {
            message
                .pointer("/tool_calls/0/function/name")
                .and_then(Value::as_str)
                != Some("duplicate_read")
        }));
        assert!(
            messages
                .iter()
                .all(|message| message.get("content").and_then(Value::as_str)
                    != Some("duplicate output"))
        );
        assert!(messages.iter().any(|message| {
            message["role"] == "assistant"
                && message["tool_calls"][0]["id"] == format!("call_{}", tool_pair_count - 1)
        }));
        assert!(messages.iter().any(|message| {
            message["role"] == "tool"
                && message["tool_call_id"] == format!("call_{}", tool_pair_count - 1)
        }));
    }

    #[test]
    fn optimization_harness_chat_body_keeps_large_synthetic_tool_pairs() {
        // Large count is fixture data for optimization measurement, not a runtime ceiling.
        let tool_pair_count = 384;
        let mut items = vec![
            ProviderConversationItem::Message(ChatMessage::system("system")),
            ProviderConversationItem::Message(ChatMessage::user("inspect all")),
        ];
        for index in 0..tool_pair_count {
            let call_id = format!("call_{index}");
            items.push(ProviderConversationItem::ResponseItem(json!({
                "type": "function_call",
                "call_id": call_id,
                "name": "read",
                "arguments": {"path": format!("fixtures/{index}.txt")},
                "status": "completed"
            })));
            items.push(ProviderConversationItem::ToolResult(ProviderToolResult {
                call_id: format!("call_{index}"),
                tool_name: "read".to_string(),
                success: true,
                output: format!("file contents {index}"),
            }));
        }
        let request = ProviderRequest::from_conversation("model-a", items);

        let body = openai_compatible_chat_completions_body("model-a", &request);
        let messages = body["messages"].as_array().unwrap();
        let assistant_tool_calls = messages
            .iter()
            .filter(|message| message.get("tool_calls").is_some())
            .count();
        let tool_results = messages
            .iter()
            .filter(|message| message.get("role").and_then(Value::as_str) == Some("tool"))
            .count();

        assert_eq!(assistant_tool_calls, tool_pair_count);
        assert_eq!(tool_results, tool_pair_count);
        assert_eq!(messages.len(), 2 + tool_pair_count * 2);
        assert!(messages.iter().any(|message| {
            message["role"] == "assistant"
                && message["tool_calls"][0]["id"] == format!("call_{}", tool_pair_count - 1)
        }));
        assert!(messages.iter().any(|message| {
            message["role"] == "tool"
                && message["tool_call_id"] == format!("call_{}", tool_pair_count - 1)
        }));
    }

    #[test]
    #[ignore = "diagnostic-only optimization measurement; run explicitly with --ignored --nocapture"]
    fn optimization_harness_measures_large_chat_body_construction() {
        // Large count is fixture data for optimization measurement, not a runtime ceiling.
        let tool_pair_count = 2_000;
        let mut items = vec![ProviderConversationItem::Message(ChatMessage::user(
            "measure body construction",
        ))];
        for index in 0..tool_pair_count {
            items.push(ProviderConversationItem::ResponseItem(json!({
                "type": "function_call",
                "call_id": format!("call_{index}"),
                "name": "read",
                "arguments": {"path": format!("fixtures/{index}.txt")},
                "status": "completed"
            })));
            items.push(ProviderConversationItem::ToolResult(ProviderToolResult {
                call_id: format!("call_{index}"),
                tool_name: "read".to_string(),
                success: true,
                output: format!("file contents {index}"),
            }));
        }
        let request = ProviderRequest::from_conversation("model-a", items);

        let started = std::time::Instant::now();
        let body = openai_compatible_chat_completions_body("model-a", &request);
        let elapsed = started.elapsed();
        let messages = body["messages"].as_array().unwrap();

        println!(
            "optimization_harness chat_body tool_pairs={} messages={} elapsed={elapsed:?}",
            tool_pair_count,
            messages.len()
        );
        assert_eq!(messages.len(), 1 + tool_pair_count * 2);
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
