use std::collections::BTreeMap;
use std::time::Duration;

use eval_core::{RunArtifacts, ToolCall};
use reqwest::blocking::Client;
use serde_json::{Value, json};

use crate::error::{EvalHarnessError, Result};
use crate::fixture::PromptFixture;
use crate::providers::transcript::provider_transcript;

const ANTHROPIC_MESSAGES_URL: &str = "https://api.anthropic.com/v1/messages";
const ANTHROPIC_VERSION: &str = "2023-06-01";
const DEFAULT_MAX_TOKENS: u32 = 4096;
const ERROR_BODY_LIMIT: usize = 8 * 1024;
const MAX_TOOL_ARGUMENT_BYTES: usize = 1024 * 1024;
const SYNTHETIC_TOOL_RESULT: &str = "[eval harness: simulated read result]";

#[derive(Clone, Debug)]
pub struct AnthropicConfig {
    model: String,
    api_key: String,
    base_url: String,
    max_tokens: u32,
}

impl AnthropicConfig {
    pub fn new(model: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            api_key: api_key.into(),
            base_url: ANTHROPIC_MESSAGES_URL.to_owned(),
            max_tokens: DEFAULT_MAX_TOKENS,
        }
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }
}

#[derive(Debug)]
pub struct AnthropicProvider {
    config: AnthropicConfig,
    client: Client,
}

impl AnthropicProvider {
    pub fn new(config: AnthropicConfig) -> Self {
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
        let response = self
            .client
            .post(&self.config.base_url)
            .header("x-api-key", &self.config.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .json(body)
            .send()
            .map_err(|source| EvalHarnessError::ProviderHttp {
                provider: "anthropic".to_owned(),
                source,
            })?;

        let status = response.status();
        let response_text = response
            .text()
            .map_err(|source| EvalHarnessError::ProviderHttp {
                provider: "anthropic".to_owned(),
                source,
            })?;
        if !status.is_success() {
            return Err(EvalHarnessError::ProviderStatus {
                provider: "anthropic".to_owned(),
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
                "provider": "anthropic",
                "request": {
                    "url": self.config.base_url,
                    "model": self.config.model,
                    "max_tokens": self.config.max_tokens,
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
        json!({
            "model": self.config.model,
            "max_tokens": self.config.max_tokens,
            "stream": true,
            "system": fixture.system_prompt,
            "messages": [{"role": "user", "content": instruction}],
            "tools": fixture.tool_schemas,
        })
    }

    fn request_body_with_history(
        &self,
        fixture: &PromptFixture,
        instruction: &str,
        prior_tool_calls: &[ToolCall],
    ) -> Value {
        let tool_uses = prior_tool_calls
            .iter()
            .enumerate()
            .map(|(index, call)| {
                json!({
                    "type": "tool_use",
                    "id": format!("toolu_{index}"),
                    "name": &call.name,
                    "input": call.args.clone()
                })
            })
            .collect::<Vec<_>>();
        let tool_results = prior_tool_calls
            .iter()
            .enumerate()
            .map(|(index, _)| {
                json!({
                    "type": "tool_result",
                    "tool_use_id": format!("toolu_{index}"),
                    "content": SYNTHETIC_TOOL_RESULT
                })
            })
            .collect::<Vec<_>>();

        json!({
            "model": self.config.model,
            "max_tokens": self.config.max_tokens,
            "stream": true,
            "system": fixture.system_prompt,
            "messages": [
                {"role": "user", "content": instruction},
                {"role": "assistant", "content": tool_uses},
                {"role": "user", "content": tool_results}
            ],
            "tools": fixture.tool_schemas,
        })
    }
}

#[derive(Debug, Default)]
struct ParsedAnthropicStream {
    tool_calls: Vec<ToolCall>,
    final_text: Option<String>,
    tokens: Option<u32>,
}

#[derive(Debug, Default)]
struct PendingToolCall {
    name: String,
    arguments_text: String,
}

pub fn parse_anthropic_sse(text: &str) -> Result<RunArtifacts> {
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

fn parse_stream(text: &str) -> Result<ParsedAnthropicStream> {
    let mut pending_tools: BTreeMap<u64, PendingToolCall> = BTreeMap::new();
    let mut tool_calls = Vec::new();
    let mut final_text = String::new();
    let mut input_tokens = 0_u32;
    let mut output_tokens = 0_u32;

    for data in sse_data_events(text) {
        if data == "[DONE]" {
            continue;
        }
        let value: Value = serde_json::from_str(&data).map_err(|source| {
            EvalHarnessError::ProviderSse(format!("malformed Anthropic SSE data: {source}"))
        })?;
        match value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "message_start" | "message_delta" => {
                if let Some(usage) = value
                    .get("usage")
                    .or_else(|| value.pointer("/message/usage"))
                {
                    if let Some(input) = usage.get("input_tokens").and_then(Value::as_u64) {
                        input_tokens = u32::try_from(input).unwrap_or(u32::MAX);
                    }
                    if let Some(output) = usage.get("output_tokens").and_then(Value::as_u64) {
                        output_tokens = u32::try_from(output).unwrap_or(u32::MAX);
                    }
                }
            }
            "content_block_start"
                if value.pointer("/content_block/type").and_then(Value::as_str)
                    == Some("tool_use") =>
            {
                let index = value
                    .get("index")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let name = value
                    .pointer("/content_block/name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let arguments_text = value
                    .pointer("/content_block/input")
                    .filter(|input| !input.as_object().is_some_and(serde_json::Map::is_empty))
                    .map_or_else(String::new, Value::to_string);
                pending_tools.insert(
                    index,
                    PendingToolCall {
                        name,
                        arguments_text,
                    },
                );
            }
            "content_block_delta" => match value.pointer("/delta/type").and_then(Value::as_str) {
                Some("text_delta") => {
                    if let Some(text) = value.pointer("/delta/text").and_then(Value::as_str) {
                        final_text.push_str(text);
                    }
                }
                Some("input_json_delta") => {
                    let index = value
                        .get("index")
                        .and_then(Value::as_u64)
                        .unwrap_or_default();
                    if let Some(delta) =
                        value.pointer("/delta/partial_json").and_then(Value::as_str)
                        && let Some(pending) = pending_tools.get_mut(&index)
                    {
                        let next_len = pending.arguments_text.len().saturating_add(delta.len());
                        if next_len > MAX_TOOL_ARGUMENT_BYTES {
                            return Err(EvalHarnessError::ProviderSse(
                                "Anthropic tool arguments exceeded maximum size".to_owned(),
                            ));
                        }
                        pending.arguments_text.push_str(delta);
                    }
                }
                _ => {}
            },
            "content_block_stop" => {
                let index = value
                    .get("index")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                if let Some(pending) = pending_tools.remove(&index) {
                    let args = parse_arguments(&pending.arguments_text)?;
                    tool_calls.push(ToolCall::new(pending.name, args));
                }
            }
            "error" => {
                return Err(EvalHarnessError::ProviderSse(format!(
                    "Anthropic SSE error event: {}",
                    bounded_text(&data, 400)
                )));
            }
            _ => {}
        }
    }

    let total_tokens = input_tokens.saturating_add(output_tokens);
    Ok(ParsedAnthropicStream {
        tool_calls,
        final_text: Some(final_text).filter(|text| !text.is_empty()),
        tokens: (total_tokens > 0).then_some(total_tokens),
    })
}

fn parse_arguments(text: &str) -> Result<Value> {
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(text).map_err(|source| {
        EvalHarnessError::ProviderSse(format!("malformed Anthropic tool arguments: {source}"))
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anthropic_continuation_body_includes_tool_results() {
        let provider = AnthropicProvider::new(AnthropicConfig::new("claude-test", "test-key"));
        let fixture = PromptFixture {
            system_prompt: "system".to_owned(),
            tool_schemas: json!([]),
        };

        let body = provider.request_body_with_history(
            &fixture,
            "continue",
            &[ToolCall::new("read", json!({"paths": ["README.md"]}))],
        );

        assert_eq!(body["messages"][1]["role"], "assistant");
        assert_eq!(body["messages"][1]["content"][0]["type"], "tool_use");
        assert_eq!(body["messages"][1]["content"][0]["name"], "read");
        assert_eq!(
            body["messages"][1]["content"][0]["input"]["paths"][0],
            "README.md"
        );
        assert_eq!(body["messages"][2]["role"], "user");
        assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
        assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "toolu_0");
        assert_eq!(
            body["messages"][2]["content"][0]["content"],
            SYNTHETIC_TOOL_RESULT
        );
    }

    #[test]
    fn anthropic_sse_parser_extracts_tool_call_text_and_tokens() {
        let artifacts = parse_anthropic_sse(concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":11}}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Using read.\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"read\",\"input\":{}}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"paths\\\":[\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"README.md\\\"],\\\"offset\\\":1,\\\"limit\\\":20}\"}}\n\n",
            "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
            "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":7}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n"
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
    fn no_local_tool_execution_parser_records_dangerous_tools_only() {
        let sse = ["bash", "write", "edit", "browser", "parallel_subagents"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                format!(
                    "data: {{\"type\":\"content_block_start\",\"index\":{index},\"content_block\":{{\"type\":\"tool_use\",\"id\":\"toolu_{index}\",\"name\":\"{name}\",\"input\":{{}}}}}}\n\n\
                     data: {{\"type\":\"content_block_delta\",\"index\":{index},\"delta\":{{\"type\":\"input_json_delta\",\"partial_json\":\"{{}}\"}}}}\n\n\
                     data: {{\"type\":\"content_block_stop\",\"index\":{index}}}\n\n"
                )
            })
            .collect::<String>();
        let artifacts = parse_anthropic_sse(&sse).expect("parse sse");
        let names = artifacts
            .tool_calls
            .iter()
            .map(|call| call.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            vec!["bash", "write", "edit", "browser", "parallel_subagents"]
        );
    }
}
