use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use eval_core::{RunArtifacts, ToolCall};
use reqwest::StatusCode;
use reqwest::blocking::Client;
use serde_json::{Value, json};

use crate::error::{EvalHarnessError, Result};
use crate::fixture::PromptFixture;
use crate::providers::transcript::provider_transcript;

const CODEX_RESPONSES_URL: &str = "https://chatgpt.com/backend-api/codex/responses";
const ERROR_BODY_LIMIT: usize = 8 * 1024;
const MAX_TOOL_ARGUMENT_BYTES: usize = 1024 * 1024;
const CODEX_MAX_ATTEMPTS: usize = 2;

#[derive(Clone, Debug)]
pub struct OpenAiCodexConfig {
    model: String,
    access_token: String,
    account_id: String,
    base_url: String,
}

impl OpenAiCodexConfig {
    pub fn new(
        model: impl Into<String>,
        access_token: impl Into<String>,
        account_id: impl Into<String>,
    ) -> Self {
        Self {
            model: model.into(),
            access_token: access_token.into(),
            account_id: account_id.into(),
            base_url: CODEX_RESPONSES_URL.to_owned(),
        }
    }

    pub fn from_env_or_auth_store(model: impl Into<String>) -> Result<Self> {
        let model = model.into();
        if let Some(config) = Self::from_env(&model) {
            return Ok(config);
        }
        Self::from_auth_store(model)
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    fn from_env(model: &str) -> Option<Self> {
        let access_token = env::var("OPENAI_CODEX_ACCESS_TOKEN")
            .or_else(|_| env::var("MC_OPENAI_CODEX_ACCESS_TOKEN"))
            .ok()
            .filter(|token| !token.is_empty())?;
        let account_id = env::var("OPENAI_CODEX_ACCOUNT_ID")
            .or_else(|_| env::var("MC_OPENAI_CODEX_ACCOUNT_ID"))
            .ok()
            .filter(|id| !id.is_empty())
            .or_else(|| extract_account_id_from_jwt(&access_token).ok())?;
        Some(Self::new(model, access_token, account_id))
    }

    fn from_auth_store(model: String) -> Result<Self> {
        let auth_path = auth_file_path()?;
        let text = fs::read_to_string(&auth_path).map_err(|source| {
            EvalHarnessError::ProviderAuth(format!(
                "failed to read Codex auth store {}: {source}",
                auth_path.display()
            ))
        })?;
        let root: Value = serde_json::from_str(&text).map_err(|source| {
            EvalHarnessError::ProviderAuth(format!(
                "failed to parse Codex auth store {}: {source}",
                auth_path.display()
            ))
        })?;
        let record = root.get("openai-codex").and_then(Value::as_object).ok_or_else(|| {
            EvalHarnessError::ProviderAuth(format!(
                "missing openai-codex OAuth record in {}; run /login openai-codex or set OPENAI_CODEX_ACCESS_TOKEN and OPENAI_CODEX_ACCOUNT_ID",
                auth_path.display()
            ))
        })?;
        let record_type = record
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if record_type != "oauth" {
            return Err(EvalHarnessError::ProviderAuth(
                "openai-codex auth record must have type oauth".to_owned(),
            ));
        }
        let access = record
            .get("access")
            .and_then(Value::as_str)
            .filter(|token| !token.is_empty())
            .ok_or_else(|| {
                EvalHarnessError::ProviderAuth(
                    "openai-codex auth requires non-empty access token".to_owned(),
                )
            })?;
        let account_id = record
            .get("accountId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| extract_account_id_from_jwt(access).ok())
            .ok_or_else(|| {
                EvalHarnessError::ProviderAuth(
                    "openai-codex auth requires accountId or JWT account claim".to_owned(),
                )
            })?;
        Ok(Self::new(model, access.to_owned(), account_id))
    }
}

#[derive(Debug)]
pub struct OpenAiCodexProvider {
    config: OpenAiCodexConfig,
    client: Client,
}

impl OpenAiCodexProvider {
    pub fn new(config: OpenAiCodexConfig) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .expect("reqwest client config is valid");
        Self { config, client }
    }

    pub fn run(&self, fixture: &PromptFixture, instruction: &str) -> Result<RunArtifacts> {
        let body = self.request_body(fixture, instruction);
        self.send_and_parse(&body, fixture, instruction, false)
    }

    pub fn run_continuation(
        &self,
        fixture: &PromptFixture,
        instruction: &str,
        prior_tool_calls: &[ToolCall],
    ) -> Result<RunArtifacts> {
        let body = self.request_body_with_history(fixture, instruction, prior_tool_calls);
        self.send_and_parse(&body, fixture, instruction, true)
    }

    fn send_and_parse(
        &self,
        body: &Value,
        fixture: &PromptFixture,
        instruction: &str,
        continuation: bool,
    ) -> Result<RunArtifacts> {
        let (status, response_text) = self.send_request_text_with_retries(body)?;
        if !status.is_success() {
            return Err(EvalHarnessError::ProviderStatus {
                provider: "openai-codex".to_owned(),
                status: status.as_u16(),
                body: bounded_text(&response_text, ERROR_BODY_LIMIT),
            });
        }

        let parsed = parse_stream(&response_text)?;
        let transcript = provider_transcript(
            instruction,
            parsed.final_text.as_deref(),
            &parsed.tool_calls,
            json!({
                "provider": "openai-codex",
                "request": {
                    "url": self.config.base_url,
                    "model": self.config.model,
                    "stream": true,
                    "system_chars": fixture.system_prompt.len(),
                    "tool_count": fixture.tool_schemas.as_array().map_or(0, Vec::len),
                    "instruction_chars": instruction.len(),
                    "continuation": continuation
                },
                "response": {
                    "tool_call_count": parsed.tool_calls.len(),
                    "final_text_chars": parsed.final_text.as_ref().map_or(0, String::len),
                    "tokens": parsed.tokens
                }
            }),
        );
        let mut artifacts = RunArtifacts::new()
            .with_tool_calls(parsed.tool_calls)
            .with_transcript(transcript);
        if let Some(final_text) = parsed.final_text.filter(|text| !text.is_empty()) {
            artifacts = artifacts.with_final_text(final_text);
        }
        if let Some(tokens) = parsed.tokens {
            artifacts = artifacts.with_tokens(tokens);
        }
        Ok(artifacts)
    }

    fn request_body(&self, fixture: &PromptFixture, instruction: &str) -> Value {
        let mut body = json!({
            "model": self.config.model,
            "store": false,
            "stream": true,
            "instructions": fixture.system_prompt,
            "input": [{
                "role": "user",
                "content": [{"type": "input_text", "text": instruction}]
            }],
            "text": {},
            "include": []
        });
        add_tools_if_present(&mut body, &fixture.tool_schemas);
        body
    }

    fn request_body_with_history(
        &self,
        fixture: &PromptFixture,
        instruction: &str,
        prior_tool_calls: &[ToolCall],
    ) -> Value {
        let mut input = vec![json!({
            "role": "user",
            "content": [{"type": "input_text", "text": instruction}]
        })];
        for (index, call) in prior_tool_calls.iter().enumerate() {
            let call_id = format!("call_{index}");
            input.push(json!({
                "type": "function_call",
                "id": format!("fc_{index}"),
                "call_id": call_id,
                "name": call.name,
                "arguments": call.args.to_string()
            }));
            input.push(json!({
                "type": "function_call_output",
                "call_id": call_id,
                "output": crate::providers::synthetic::synthetic_result(call)
            }));
        }

        let mut body = json!({
            "model": self.config.model,
            "store": false,
            "stream": true,
            "instructions": fixture.system_prompt,
            "input": input,
            "text": {},
            "include": []
        });
        add_tools_if_present(&mut body, &fixture.tool_schemas);
        body
    }

    fn send_request_text_with_retries(&self, body: &Value) -> Result<(StatusCode, String)> {
        retry_codex_attempts(|| self.send_request_text_once(body)).map_err(|(attempts, error)| {
            EvalHarnessError::ProviderHttpWithContext {
                provider: "openai-codex".to_owned(),
                operation: error.operation,
                attempts,
                source: error.source,
            }
        })
    }

    fn send_request_text_once(
        &self,
        body: &Value,
    ) -> std::result::Result<(StatusCode, String), CodexHttpAttemptError> {
        let response = self
            .client
            .post(&self.config.base_url)
            .header(
                "authorization",
                format!("Bearer {}", self.config.access_token),
            )
            .header("chatgpt-account-id", &self.config.account_id)
            .header("originator", "pi")
            .header("openai-beta", "responses=experimental")
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .json(body)
            .send()
            .map_err(|source| CodexHttpAttemptError {
                operation: "request",
                source,
            })?;
        let status = response.status();
        let bytes = response.bytes().map_err(|source| CodexHttpAttemptError {
            operation: "response body read",
            source,
        })?;
        Ok((status, String::from_utf8_lossy(&bytes).into_owned()))
    }
}

struct CodexHttpAttemptError {
    operation: &'static str,
    source: reqwest::Error,
}

fn retry_codex_attempts<T, E>(
    mut attempt: impl FnMut() -> std::result::Result<T, E>,
) -> std::result::Result<T, (usize, E)> {
    let mut last_error = None;
    for attempt_number in 1..=CODEX_MAX_ATTEMPTS {
        match attempt() {
            Ok(response) => return Ok(response),
            Err(error) => last_error = Some((attempt_number, error)),
        }
    }
    Err(last_error.expect("at least one Codex request attempt runs"))
}

#[derive(Debug, Default)]
struct ParsedCodexStream {
    tool_calls: Vec<ToolCall>,
    final_text: Option<String>,
    tokens: Option<u32>,
}

#[derive(Debug, Default)]
struct PendingToolCall {
    name: Option<String>,
    arguments_text: String,
}

pub fn parse_openai_codex_sse(text: &str) -> Result<RunArtifacts> {
    let parsed = parse_stream(text)?;
    let mut artifacts = RunArtifacts::new().with_tool_calls(parsed.tool_calls);
    if let Some(final_text) = parsed.final_text.filter(|text| !text.is_empty()) {
        artifacts = artifacts.with_final_text(final_text);
    }
    if let Some(tokens) = parsed.tokens {
        artifacts = artifacts.with_tokens(tokens);
    }
    Ok(artifacts)
}

fn add_tools_if_present(body: &mut Value, tool_schemas: &Value) {
    let Some(tools) = tool_schemas.as_array().filter(|tools| !tools.is_empty()) else {
        return;
    };
    if let Some(object) = body.as_object_mut() {
        object.insert("tools".to_owned(), Value::Array(tools.clone()));
        object.insert("tool_choice".to_owned(), json!("auto"));
        object.insert("parallel_tool_calls".to_owned(), json!(false));
    }
}

fn parse_stream(text: &str) -> Result<ParsedCodexStream> {
    let mut pending_tools: BTreeMap<String, PendingToolCall> = BTreeMap::new();
    let mut tool_calls = Vec::new();
    let mut final_text = String::new();
    let mut input_tokens = 0_u32;
    let mut output_tokens = 0_u32;

    for data in sse_data_events(text) {
        if data == "[DONE]" {
            continue;
        }
        let value: Value = serde_json::from_str(&data).map_err(|source| {
            EvalHarnessError::ProviderSse(format!("malformed OpenAI Codex SSE data: {source}"))
        })?;
        let event_type = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match event_type {
            "response.output_text.delta" => {
                if let Some(delta) = value.get("delta").and_then(Value::as_str) {
                    final_text.push_str(delta);
                }
            }
            "response.function_call_arguments.delta" => {
                if let Some(key) = tool_key(&value)
                    && let Some(delta) = value.get("delta").and_then(Value::as_str)
                {
                    let pending = pending_tools.entry(key).or_default();
                    push_arguments_delta(pending, delta)?;
                }
            }
            "response.output_item.added" => {
                if let Some(item) = value.get("item") {
                    record_pending_tool(item, &mut pending_tools)?;
                }
            }
            "response.output_item.done" | "response.function_call_arguments.done" => {
                let item = value.get("item").unwrap_or(&value);
                record_pending_tool(item, &mut pending_tools)?;
                complete_tool_call(item, &mut pending_tools, &mut tool_calls)?;
            }
            "response.completed" => {
                if let Some(usage) = value
                    .get("usage")
                    .or_else(|| value.pointer("/response/usage"))
                {
                    input_tokens = usage_u32(usage, "input_tokens");
                    output_tokens = usage_u32(usage, "output_tokens");
                }
                if let Some(output) = value.pointer("/response/output").and_then(Value::as_array) {
                    for item in output {
                        record_pending_tool(item, &mut pending_tools)?;
                        complete_tool_call(item, &mut pending_tools, &mut tool_calls)?;
                    }
                }
            }
            "response.failed" | "response.incomplete" | "error" => {
                return Err(EvalHarnessError::ProviderSse(format!(
                    "OpenAI Codex SSE error event: {}",
                    bounded_text(&data, 400)
                )));
            }
            _ => {}
        }
    }

    let total_tokens = input_tokens.saturating_add(output_tokens);
    Ok(ParsedCodexStream {
        tool_calls,
        final_text: Some(final_text).filter(|text| !text.is_empty()),
        tokens: (total_tokens > 0).then_some(total_tokens),
    })
}

fn record_pending_tool(
    item: &Value,
    pending_tools: &mut BTreeMap<String, PendingToolCall>,
) -> Result<()> {
    if item.get("type").and_then(Value::as_str) != Some("function_call") {
        return Ok(());
    }
    let Some(key) = tool_key(item) else {
        return Ok(());
    };
    let pending = pending_tools.entry(key).or_default();
    if let Some(name) = item.get("name").and_then(Value::as_str) {
        pending.name = Some(name.to_owned());
    }
    if let Some(arguments) = item.get("arguments") {
        pending.arguments_text = arguments_as_text(arguments);
        if pending.arguments_text.len() > MAX_TOOL_ARGUMENT_BYTES {
            return Err(EvalHarnessError::ProviderSse(
                "OpenAI Codex tool arguments exceeded maximum size".to_owned(),
            ));
        }
    }
    Ok(())
}

fn complete_tool_call(
    item: &Value,
    pending_tools: &mut BTreeMap<String, PendingToolCall>,
    tool_calls: &mut Vec<ToolCall>,
) -> Result<()> {
    if item.get("type").and_then(Value::as_str) != Some("function_call") {
        return Ok(());
    }
    let Some(key) = tool_key(item) else {
        return Ok(());
    };
    let pending = pending_tools.remove(&key).unwrap_or_default();
    let Some(name) = pending.name.or_else(|| {
        item.get("name")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
    }) else {
        return Ok(());
    };
    let args = parse_arguments(&pending.arguments_text)?;
    tool_calls.push(ToolCall::new(name, args));
    Ok(())
}

fn tool_key(value: &Value) -> Option<String> {
    value
        .get("item_id")
        .or_else(|| value.get("id"))
        .or_else(|| value.get("call_id"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

fn push_arguments_delta(pending: &mut PendingToolCall, delta: &str) -> Result<()> {
    let next_len = pending.arguments_text.len().saturating_add(delta.len());
    if next_len > MAX_TOOL_ARGUMENT_BYTES {
        return Err(EvalHarnessError::ProviderSse(
            "OpenAI Codex tool arguments exceeded maximum size".to_owned(),
        ));
    }
    pending.arguments_text.push_str(delta);
    Ok(())
}

fn parse_arguments(text: &str) -> Result<Value> {
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(text).map_err(|source| {
        EvalHarnessError::ProviderSse(format!("malformed OpenAI Codex tool arguments: {source}"))
    })
}

fn arguments_as_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "{}".to_owned(),
        value => value.to_string(),
    }
}

fn usage_u32(usage: &Value, key: &str) -> u32 {
    usage
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or_default()
}

fn sse_data_events(text: &str) -> Vec<String> {
    text.split("\n\n")
        .flat_map(|event| event.split("\r\n\r\n"))
        .filter_map(|event| {
            let mut data_lines = event
                .lines()
                .filter_map(|line| line.strip_prefix("data:").map(str::trim));
            let first = data_lines.next()?;
            let mut data = first.to_owned();
            for line in data_lines {
                data.push('\n');
                data.push_str(line);
            }
            Some(data)
        })
        .collect()
}

fn bounded_text(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…[truncated]", &text[..end])
}

fn auth_file_path() -> Result<PathBuf> {
    if let Some(root) = env::var_os("MC_HOME") {
        if root.is_empty() {
            return Err(EvalHarnessError::ProviderAuth(
                "MC_HOME must not be empty".to_owned(),
            ));
        }
        return Ok(PathBuf::from(root).join("auth.json"));
    }
    let home = env::var_os("HOME").ok_or_else(|| {
        EvalHarnessError::ProviderAuth(
            "HOME is required to locate ~/.magi-code/auth.json; set MC_HOME or Codex env credentials"
                .to_owned(),
        )
    })?;
    Ok(PathBuf::from(home).join(".magi-code/auth.json"))
}

fn extract_account_id_from_jwt(access_token: &str) -> Result<String> {
    let payload = access_token.split('.').nth(1).ok_or_else(|| {
        EvalHarnessError::ProviderAuth("Codex access token is not a JWT".to_owned())
    })?;
    let decoded = decode_base64_url_no_pad(payload)?;
    let value: Value = serde_json::from_slice(&decoded).map_err(|source| {
        EvalHarnessError::ProviderAuth(format!(
            "Codex access token JWT payload is invalid: {source}"
        ))
    })?;
    value
        .get("https://api.openai.com/auth.chatgpt_account_id")
        .or_else(|| {
            value
                .get("https://api.openai.com/auth")
                .and_then(|auth| auth.get("chatgpt_account_id"))
        })
        .or_else(|| value.get("chatgpt_account_id"))
        .or_else(|| value.get("accountId"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| {
            EvalHarnessError::ProviderAuth(
                "Codex access token is missing ChatGPT account id claim".to_owned(),
            )
        })
}

fn decode_base64_url_no_pad(input: &str) -> Result<Vec<u8>> {
    let mut bits = 0_u32;
    let mut bit_count = 0_u8;
    let mut output = Vec::new();
    for byte in input.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            b'=' => break,
            _ => {
                return Err(EvalHarnessError::ProviderAuth(
                    "Codex access token JWT payload uses invalid base64url".to_owned(),
                ));
            }
        };
        bits = (bits << 6) | u32::from(value);
        bit_count += 6;
        if bit_count >= 8 {
            bit_count -= 8;
            output.push((bits >> bit_count) as u8);
            bits &= (1 << bit_count) - 1;
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_request_body_omits_empty_tool_fields() {
        let provider =
            OpenAiCodexProvider::new(OpenAiCodexConfig::new("gpt-test", "token", "account"));
        let fixture = PromptFixture {
            system_prompt: "system".to_owned(),
            tool_schemas: json!([]),
        };

        let body = provider.request_body(&fixture, "hello");

        assert!(body.get("tools").is_none());
        assert!(body.get("tool_choice").is_none());
        assert!(body.get("parallel_tool_calls").is_none());
    }

    #[test]
    fn codex_request_body_keeps_non_empty_tool_fields() {
        let provider =
            OpenAiCodexProvider::new(OpenAiCodexConfig::new("gpt-test", "token", "account"));
        let fixture = PromptFixture {
            system_prompt: "system".to_owned(),
            tool_schemas: json!([{"name":"read","parameters":{"type":"object"}}]),
        };

        let body = provider.request_body(&fixture, "hello");

        assert_eq!(body["tools"][0]["name"], "read");
        assert_eq!(body["tool_choice"], "auto");
        assert_eq!(body["parallel_tool_calls"], false);
    }

    #[test]
    fn codex_response_text_uses_lossy_utf8_for_invalid_bytes() {
        let text = String::from_utf8_lossy(&[b'o', b'k', 0xff]).into_owned();

        assert_eq!(text, "ok�");
    }

    #[test]
    fn codex_sse_parser_extracts_output_item_done_tool_call() {
        let artifacts = parse_openai_codex_sse(concat!(
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Using read.\"}\n\n",
            "data: {\"type\":\"response.output_item.done\",\"item\":{\"id\":\"fc_1\",\"call_id\":\"call_1\",\"type\":\"function_call\",\"name\":\"read\",\"arguments\":\"{\\\"paths\\\":[\\\"README.md\\\"],\\\"offset\\\":1,\\\"limit\\\":20}\"}}\n\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"usage\":{\"input_tokens\":11,\"output_tokens\":7}}}\n\n"
        ))
        .expect("parse sse");

        assert_eq!(artifacts.final_text.as_deref(), Some("Using read."));
        assert_eq!(artifacts.tokens, Some(18));
        assert_eq!(artifacts.tool_calls.len(), 1);
        assert_eq!(artifacts.tool_calls[0].name, "read");
        assert_eq!(artifacts.tool_calls[0].args["paths"][0], "README.md");
        assert_eq!(artifacts.tool_calls[0].args["offset"], 1);
    }

    #[test]
    fn codex_sse_parser_extracts_delta_tool_call_arguments() {
        let artifacts = parse_openai_codex_sse(concat!(
            "data: {\"type\":\"response.output_item.added\",\"item\":{\"id\":\"fc_1\",\"call_id\":\"call_1\",\"type\":\"function_call\",\"name\":\"bash\"}}\n\n",
            "data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_1\",\"delta\":\"{\\\"command\\\":\"}\n\n",
            "data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_1\",\"delta\":\"\\\"cargo test\\\",\\\"timeout\\\":60}\"}\n\n",
            "data: {\"type\":\"response.function_call_arguments.done\",\"item\":{\"id\":\"fc_1\",\"call_id\":\"call_1\",\"type\":\"function_call\",\"name\":\"bash\"}}\n\n"
        ))
        .expect("parse sse");

        assert_eq!(artifacts.tool_calls.len(), 1);
        assert_eq!(artifacts.tool_calls[0].name, "bash");
        assert_eq!(artifacts.tool_calls[0].args["command"], "cargo test");
        assert_eq!(artifacts.tool_calls[0].args["timeout"], 60);
    }

    #[test]
    fn codex_sse_parser_records_dangerous_tools_only() {
        let sse = ["bash", "write", "edit", "browser", "subagents"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                format!(
                    "data: {{\"type\":\"response.output_item.done\",\"item\":{{\"id\":\"fc_{index}\",\"call_id\":\"call_{index}\",\"type\":\"function_call\",\"name\":\"{name}\",\"arguments\":\"{{}}\"}}}}\n\n"
                )
            })
            .collect::<String>();
        let artifacts = parse_openai_codex_sse(&sse).expect("parse sse");
        let names = artifacts
            .tool_calls
            .iter()
            .map(|call| call.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["bash", "write", "edit", "browser", "subagents"]);
    }

    #[test]
    fn codex_retry_succeeds_after_transient_attempt_error() {
        let mut attempts = 0;

        let result = retry_codex_attempts(|| {
            attempts += 1;
            if attempts == 1 {
                Err("transient")
            } else {
                Ok("response")
            }
        });

        assert_eq!(result, Ok("response"));
        assert_eq!(attempts, 2);
    }

    #[test]
    fn codex_retry_reports_final_attempt_count_after_exhaustion() {
        let mut attempts = 0;

        let result = retry_codex_attempts(|| {
            attempts += 1;
            Err::<(), _>(attempts)
        });

        assert_eq!(result, Err((CODEX_MAX_ATTEMPTS, CODEX_MAX_ATTEMPTS)));
        assert_eq!(attempts, CODEX_MAX_ATTEMPTS);
    }

    #[test]
    fn codex_continuation_body_includes_function_outputs() {
        let provider =
            OpenAiCodexProvider::new(OpenAiCodexConfig::new("gpt-test", "token", "account"));
        let fixture = PromptFixture {
            system_prompt: "system".to_owned(),
            tool_schemas: json!([]),
        };

        let body = provider.request_body_with_history(
            &fixture,
            "continue",
            &[ToolCall::new("read", json!({"paths": ["README.md"]}))],
        );

        assert!(body.get("tools").is_none());
        assert!(body.get("tool_choice").is_none());
        assert!(body.get("parallel_tool_calls").is_none());
        assert_eq!(body["input"][1]["type"], "function_call");
        assert_eq!(body["input"][1]["name"], "read");
        assert_eq!(body["input"][1]["arguments"], "{\"paths\":[\"README.md\"]}");
        assert_eq!(body["input"][2]["type"], "function_call_output");
        assert_eq!(body["input"][2]["call_id"], "call_0");
        assert!(
            body["input"][2]["output"]
                .as_str()
                .is_some_and(|c| c.contains("README.md"))
        );
    }

    #[test]
    #[ignore = "requires live OpenAI Codex OAuth credentials"]
    fn live_codex_smoke_test_uses_credentials_when_available() {
        let Ok(config) = OpenAiCodexConfig::from_env_or_auth_store("gpt-5.5") else {
            return;
        };
        let provider = OpenAiCodexProvider::new(config);
        let fixture = PromptFixture {
            system_prompt: "You are testing tool-call routing. Call read for README.md.".to_owned(),
            tool_schemas: json!([{
                "name": "read",
                "description": "Read files",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "paths": {"type": "array", "items": {"type": "string"}},
                        "offset": {"type": "integer"},
                        "limit": {"type": "integer"}
                    },
                    "required": ["paths"]
                }
            }]),
        };
        let artifacts = provider
            .run(
                &fixture,
                "Call read for README.md with offset 1 and limit 20.",
            )
            .expect("live Codex smoke test");
        assert!(!artifacts.tool_calls.is_empty());
    }
}
