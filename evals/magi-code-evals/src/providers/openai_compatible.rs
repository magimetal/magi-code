use std::collections::BTreeMap;
use std::env;
use std::time::Duration;

use eval_core::{RunArtifacts, ToolCall};
use reqwest::blocking::Client;
use serde_json::{Value, json};

use crate::error::{EvalHarnessError, Result};
use crate::fixture::PromptFixture;
use crate::providers::transcript::provider_transcript;

const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
const ERROR_BODY_LIMIT: usize = 8 * 1024;
const MAX_TOOL_ARGUMENT_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug)]
pub struct OpenAiCompatibleConfig {
    model: String,
    api_key: String,
    base_url: String,
}

impl OpenAiCompatibleConfig {
    pub fn new(model: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            api_key: api_key.into(),
            base_url: env::var("OPENAI_BASE_URL")
                .or_else(|_| env::var("MC_OPENAI_BASE_URL"))
                .ok()
                .filter(|url| !url.is_empty())
                .unwrap_or_else(|| DEFAULT_BASE_URL.to_owned()),
        }
    }

    pub fn from_env_or_auth_store(model: impl Into<String>) -> Result<Self> {
        let model = model.into();
        let api_key = env::var("OPENAI_API_KEY")
            .or_else(|_| env::var("MC_API_KEY"))
            .ok()
            .filter(|key| !key.is_empty())
            .ok_or_else(|| {
                EvalHarnessError::ProviderAuth(
                    "openai-compatible evals require OPENAI_API_KEY or MC_API_KEY".to_owned(),
                )
            })?;
        Ok(Self::new(model, api_key))
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    fn chat_completions_url(&self) -> String {
        format!("{}/chat/completions", self.base_url.trim_end_matches('/'))
    }
}

#[derive(Debug)]
pub struct OpenAiCompatibleProvider {
    config: OpenAiCompatibleConfig,
    client: Client,
}

impl OpenAiCompatibleProvider {
    pub fn new(config: OpenAiCompatibleConfig) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .expect("reqwest client config is valid");
        Self { config, client }
    }

    pub fn run(&self, fixture: &PromptFixture, instruction: &str) -> Result<RunArtifacts> {
        let body = self.request_body(fixture, instruction);
        let url = self.config.chat_completions_url();
        self.send_and_parse(&body, fixture, instruction, &url, false)
    }

    pub fn run_continuation(
        &self,
        fixture: &PromptFixture,
        instruction: &str,
        prior_tool_calls: &[ToolCall],
    ) -> Result<RunArtifacts> {
        let body = self.request_body_with_history(fixture, instruction, prior_tool_calls);
        let url = self.config.chat_completions_url();
        self.send_and_parse(&body, fixture, instruction, &url, true)
    }

    fn send_and_parse(
        &self,
        body: &Value,
        fixture: &PromptFixture,
        instruction: &str,
        url: &str,
        continuation: bool,
    ) -> Result<RunArtifacts> {
        let response = self
            .client
            .post(url)
            .header("authorization", format!("Bearer {}", self.config.api_key))
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .json(body)
            .send()
            .map_err(|source| EvalHarnessError::ProviderHttp {
                provider: "openai-compatible".to_owned(),
                source,
            })?;

        let status = response.status();
        let response_text = response
            .text()
            .map_err(|source| EvalHarnessError::ProviderHttp {
                provider: "openai-compatible".to_owned(),
                source,
            })?;
        if !status.is_success() {
            return Err(EvalHarnessError::ProviderStatus {
                provider: "openai-compatible".to_owned(),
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
                "provider": "openai-compatible",
                "request": {
                    "url": url,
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
        json!({
            "model": self.config.model,
            "stream": true,
            "messages": [
                {"role": "system", "content": fixture.system_prompt},
                {"role": "user", "content": instruction}
            ],
            "tools": fixture.tool_schemas.clone(),
            "tool_choice": "auto"
        })
    }

    fn request_body_with_history(
        &self,
        fixture: &PromptFixture,
        instruction: &str,
        prior_tool_calls: &[ToolCall],
    ) -> Value {
        let tool_calls = prior_tool_calls
            .iter()
            .enumerate()
            .map(|(index, call)| {
                json!({
                    "id": format!("call_{index}"),
                    "type": "function",
                    "function": {
                        "name": &call.name,
                        "arguments": call.args.to_string()
                    }
                })
            })
            .collect::<Vec<_>>();
        let mut messages = vec![
            json!({"role": "system", "content": fixture.system_prompt}),
            json!({"role": "user", "content": instruction}),
            json!({"role": "assistant", "content": ".", "tool_calls": tool_calls}),
        ];
        for (index, call) in prior_tool_calls.iter().enumerate() {
            messages.push(json!({
                "role": "tool",
                "tool_call_id": format!("call_{index}"),
                "content": crate::providers::synthetic::synthetic_result(call)
            }));
        }

        json!({
            "model": self.config.model,
            "stream": true,
            "messages": messages,
            "tools": fixture.tool_schemas.clone(),
            "tool_choice": "auto"
        })
    }
}

#[derive(Debug, Default)]
struct ParsedChatStream {
    tool_calls: Vec<ToolCall>,
    final_text: Option<String>,
    tokens: Option<u32>,
}

#[derive(Debug, Default)]
struct PendingToolCall {
    name: String,
    arguments_text: String,
}

pub fn parse_openai_compatible_sse(text: &str) -> Result<RunArtifacts> {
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

fn parse_stream(text: &str) -> Result<ParsedChatStream> {
    let mut pending_tools: BTreeMap<u64, PendingToolCall> = BTreeMap::new();
    let mut final_text = String::new();
    let mut tokens = None;

    for data in sse_data_events(text) {
        if data == "[DONE]" {
            continue;
        }
        let value: Value = serde_json::from_str(&data).map_err(|source| {
            EvalHarnessError::ProviderSse(format!("malformed OpenAI-compatible SSE data: {source}"))
        })?;
        if value.get("error").is_some() {
            return Err(EvalHarnessError::ProviderSse(format!(
                "OpenAI-compatible SSE error event: {}",
                bounded_text(&data, 400)
            )));
        }
        if let Some(total) = value
            .pointer("/usage/total_tokens")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
        {
            tokens = Some(total);
        }
        for choice in value
            .get("choices")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(content) = choice.pointer("/delta/content").and_then(Value::as_str) {
                final_text.push_str(content);
            }
            for tool_call in choice
                .pointer("/delta/tool_calls")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                record_tool_delta(tool_call, &mut pending_tools)?;
            }
        }
    }

    let tool_calls = pending_tools
        .into_values()
        .filter(|pending| !pending.name.is_empty())
        .map(|pending| {
            parse_arguments(&pending.arguments_text).map(|args| ToolCall::new(pending.name, args))
        })
        .collect::<Result<Vec<_>>>()?;

    Ok(ParsedChatStream {
        tool_calls,
        final_text: Some(final_text).filter(|text| !text.is_empty()),
        tokens,
    })
}

fn record_tool_delta(
    tool_call: &Value,
    pending_tools: &mut BTreeMap<u64, PendingToolCall>,
) -> Result<()> {
    let index = tool_call
        .get("index")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let pending = pending_tools.entry(index).or_default();
    if let Some(name) = tool_call.pointer("/function/name").and_then(Value::as_str) {
        pending.name.push_str(name);
    }
    if let Some(arguments) = tool_call
        .pointer("/function/arguments")
        .and_then(Value::as_str)
    {
        let next_len = pending.arguments_text.len().saturating_add(arguments.len());
        if next_len > MAX_TOOL_ARGUMENT_BYTES {
            return Err(EvalHarnessError::ProviderSse(
                "OpenAI-compatible tool arguments exceeded maximum size".to_owned(),
            ));
        }
        pending.arguments_text.push_str(arguments);
    }
    Ok(())
}

fn parse_arguments(text: &str) -> Result<Value> {
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(text).map_err(|source| {
        EvalHarnessError::ProviderSse(format!(
            "malformed OpenAI-compatible tool arguments: {source}"
        ))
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
    fn request_body_preserves_fixture_tool_function_names() {
        let provider =
            OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new("qwen-test", "test-key"));
        let fixture = PromptFixture {
            system_prompt: "system".to_owned(),
            tool_schemas: json!([{
                "type": "function",
                "function": {
                    "name": "read",
                    "description": "Read files",
                    "parameters": {"type": "object"}
                }
            }]),
        };

        let body = provider.request_body(&fixture, "use read");

        assert_eq!(body["tools"][0]["function"]["name"], "read");
    }

    #[test]
    fn openai_compatible_continuation_body_includes_tool_messages() {
        let provider =
            OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new("qwen-test", "test-key"));
        let fixture = PromptFixture {
            system_prompt: "system".to_owned(),
            tool_schemas: json!([]),
        };

        let body = provider.request_body_with_history(
            &fixture,
            "continue",
            &[ToolCall::new("read", json!({"paths": ["README.md"]}))],
        );

        assert_eq!(body["messages"][2]["role"], "assistant");
        assert_eq!(body["messages"][2]["tool_calls"][0]["id"], "call_0");
        assert_eq!(
            body["messages"][2]["tool_calls"][0]["function"]["name"],
            "read"
        );
        assert_eq!(body["messages"][3]["role"], "tool");
        assert_eq!(body["messages"][3]["tool_call_id"], "call_0");
        assert!(body["messages"][3]["content"]
            .as_str()
            .is_some_and(|c| c.contains("README.md")));
    }

    #[test]
    fn openai_compatible_sse_parser_extracts_tool_call_text_and_tokens() {
        let artifacts = parse_openai_compatible_sse(concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"Using read.\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"read\",\"arguments\":\"{\\\"paths\\\":[\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"README.md\\\"],\\\"offset\\\":1,\\\"limit\\\":20}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"finish_reason\":\"tool_calls\",\"delta\":{}}],\"usage\":{\"total_tokens\":18}}\n\n",
            "data: [DONE]\n\n"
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
    fn openai_compatible_sse_parser_records_dangerous_tools_only() {
        let sse = ["bash", "write", "edit", "browser", "parallel_subagents"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                format!(
                    "data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{{\"index\":{index},\"type\":\"function\",\"function\":{{\"name\":\"{name}\",\"arguments\":\"{{}}\"}}}}]}}}}]}}\n\n"
                )
            })
            .collect::<String>();
        let artifacts = parse_openai_compatible_sse(&sse).expect("parse sse");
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
