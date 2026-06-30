use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use eval_core::{RunArtifacts, ToolCall};
use reqwest::blocking::Client;
use serde_json::{Value, json};

use crate::error::{EvalHarnessError, Result};
use crate::fixture::PromptFixture;
use crate::providers::anthropic::parse_anthropic_sse;
use crate::providers::transcript::provider_transcript;

const ANTHROPIC_MESSAGES_URL: &str = "https://api.anthropic.com/v1/messages";
const ANTHROPIC_VERSION: &str = "2023-06-01";
const CLAUDE_CODE_BETAS: &str = "interleaved-thinking-2025-05-14,fine-grained-tool-streaming-2025-05-14,claude-code-20250219,oauth-2025-04-20";
pub(crate) const CLAUDE_CODE_SYSTEM_PREFIX: &str =
    "You are Claude Code, Anthropic's official CLI for Claude.";
const DEFAULT_MAX_TOKENS: u32 = 4096;
const ERROR_BODY_LIMIT: usize = 8 * 1024;

#[derive(Clone, Debug)]
pub struct ClaudeCodeConfig {
    model: String,
    access_token: String,
    base_url: String,
    max_tokens: u32,
}

impl ClaudeCodeConfig {
    pub fn new(model: impl Into<String>, access_token: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            access_token: access_token.into(),
            base_url: ANTHROPIC_MESSAGES_URL.to_owned(),
            max_tokens: DEFAULT_MAX_TOKENS,
        }
    }

    pub fn from_env_or_auth_store(model: impl Into<String>) -> Result<Self> {
        let model = model.into();
        if let Some(config) = Self::from_env(&model) {
            return Ok(config);
        }
        if let Some(config) = Self::from_claude_credentials_file(&model)? {
            return Ok(config);
        }
        Self::from_auth_store(model)
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    fn from_env(model: &str) -> Option<Self> {
        let access_token = env::var("CLAUDE_CODE_ACCESS_TOKEN")
            .or_else(|_| env::var("MC_CLAUDE_CODE_ACCESS_TOKEN"))
            .ok()
            .filter(|token| !token.is_empty())?;
        Some(Self::new(model, access_token))
    }

    fn from_claude_credentials_file(model: &str) -> Result<Option<Self>> {
        let path = claude_code_credentials_path();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(EvalHarnessError::ProviderAuth(format!(
                    "failed to read Claude Code credentials {}: {source}",
                    path.display()
                )));
            }
        };
        let root: Value = serde_json::from_str(&text).map_err(|source| {
            EvalHarnessError::ProviderAuth(format!(
                "failed to parse Claude Code credentials {}: {source}",
                path.display()
            ))
        })?;
        let access_token = root
            .pointer("/claudeAiOauth/accessToken")
            .and_then(Value::as_str)
            .filter(|token| !token.is_empty())
            .ok_or_else(|| {
                EvalHarnessError::ProviderAuth(format!(
                    "Claude Code credentials {} missing claudeAiOauth.accessToken",
                    path.display()
                ))
            })?;
        Ok(Some(Self::new(model, access_token.to_owned())))
    }

    fn from_auth_store(model: String) -> Result<Self> {
        let auth_path = auth_file_path()?;
        let text = fs::read_to_string(&auth_path).map_err(|source| {
            EvalHarnessError::ProviderAuth(format!(
                "failed to read Claude Code auth store {}: {source}",
                auth_path.display()
            ))
        })?;
        let root: Value = serde_json::from_str(&text).map_err(|source| {
            EvalHarnessError::ProviderAuth(format!(
                "failed to parse Claude Code auth store {}: {source}",
                auth_path.display()
            ))
        })?;
        let record = root.get("claude-code").and_then(Value::as_object).ok_or_else(|| {
            EvalHarnessError::ProviderAuth(format!(
                "missing claude-code OAuth record in {}; set CLAUDE_CODE_ACCESS_TOKEN or use Claude Code credentials",
                auth_path.display()
            ))
        })?;
        let access = record
            .get("access")
            .or_else(|| record.get("key"))
            .and_then(Value::as_str)
            .filter(|token| !token.is_empty())
            .ok_or_else(|| {
                EvalHarnessError::ProviderAuth(
                    "claude-code auth requires non-empty access token".to_owned(),
                )
            })?;
        Ok(Self::new(model, access.to_owned()))
    }
}

#[derive(Debug)]
pub struct ClaudeCodeProvider {
    config: ClaudeCodeConfig,
    client: Client,
}

impl ClaudeCodeProvider {
    pub fn new(config: ClaudeCodeConfig) -> Self {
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
            .header(
                "authorization",
                format!("Bearer {}", self.config.access_token),
            )
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("anthropic-beta", CLAUDE_CODE_BETAS)
            .header("x-app", "cli")
            .header(
                "user-agent",
                format!("claude-cli/{} (external, cli)", env!("CARGO_PKG_VERSION")),
            )
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .json(body)
            .send()
            .map_err(|source| EvalHarnessError::ProviderHttp {
                provider: "claude-code".to_owned(),
                source,
            })?;

        let status = response.status();
        let response_text = response
            .text()
            .map_err(|source| EvalHarnessError::ProviderHttp {
                provider: "claude-code".to_owned(),
                source,
            })?;
        if !status.is_success() {
            return Err(EvalHarnessError::ProviderStatus {
                provider: "claude-code".to_owned(),
                status: status.as_u16(),
                body: bounded_text(&response_text, ERROR_BODY_LIMIT),
            });
        }

        let artifacts = parse_anthropic_sse(&response_text)?;
        let transcript = provider_transcript(
            instruction,
            artifacts.final_text.as_deref(),
            &artifacts.tool_calls,
            json!({
                "provider": "claude-code",
                "request": {
                    "url": self.config.base_url,
                    "model": self.config.model,
                    "max_tokens": self.config.max_tokens,
                    "stream": true,
                    "system_chars": effective_system_prompt(fixture).len(),
                    "tool_count": fixture.tool_schemas.as_array().map_or(0, Vec::len),
                    "instruction_chars": instruction.len(),
                    "continuation": continuation
                },
                "response": {
                    "tool_call_count": artifacts.tool_calls.len(),
                    "final_text_chars": artifacts.final_text.as_ref().map_or(0, String::len),
                    "tokens": artifacts.tokens
                }
            }),
        );
        Ok(artifacts.with_transcript(transcript))
    }

    fn request_body(&self, fixture: &PromptFixture, instruction: &str) -> Value {
        json!({
            "model": self.config.model,
            "max_tokens": self.config.max_tokens,
            "stream": true,
            "system": effective_system_prompt(fixture),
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
            .map(|(index, call)| {
                json!({
                    "type": "tool_result",
                    "tool_use_id": format!("toolu_{index}"),
                    "content": crate::providers::synthetic::synthetic_result(call)
                })
            })
            .collect::<Vec<_>>();

        json!({
            "model": self.config.model,
            "max_tokens": self.config.max_tokens,
            "stream": true,
            "system": effective_system_prompt(fixture),
            "messages": [
                {"role": "user", "content": instruction},
                {"role": "assistant", "content": tool_uses},
                {"role": "user", "content": tool_results}
            ],
            "tools": fixture.tool_schemas,
        })
    }
}

pub(crate) fn effective_system_prompt(fixture: &PromptFixture) -> String {
    format!("{CLAUDE_CODE_SYSTEM_PREFIX}\n\n{}", fixture.system_prompt)
}

fn claude_code_credentials_path() -> PathBuf {
    if let Some(path) =
        env::var_os("MC_CLAUDE_CODE_CREDENTIALS_PATH").filter(|value| !value.is_empty())
    {
        return PathBuf::from(path);
    }
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("~"))
        .join(".claude")
        .join(".credentials.json")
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
            "HOME is required to locate ~/.magi-code/auth.json; set MC_HOME or Claude Code env credentials"
                .to_owned(),
        )
    })?;
    Ok(PathBuf::from(home).join(".magi-code/auth.json"))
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
    fn claude_code_continuation_body_includes_tool_results() {
        let provider = ClaudeCodeProvider::new(ClaudeCodeConfig::new("claude-test", "token"));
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
        assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "toolu_0");
        assert!(
            body["messages"][2]["content"][0]["content"]
                .as_str()
                .is_some_and(|c| c.contains("README.md"))
        );
    }

    #[test]
    fn claude_code_sse_parser_reuses_anthropic_tool_call_parser() {
        let artifacts = parse_anthropic_sse(concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":11}}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Using read.\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"read\",\"input\":{}}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"paths\\\":[\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"README.md\\\"],\\\"offset\\\":1,\\\"limit\\\":20}\"}}\n\n",
            "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
            "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":7}}\n\n"
        ))
        .expect("parse sse");

        assert_eq!(artifacts.final_text.as_deref(), Some("Using read."));
        assert_eq!(artifacts.tokens, Some(18));
        assert_eq!(artifacts.tool_calls.len(), 1);
        assert_eq!(artifacts.tool_calls[0].name, "read");
        assert_eq!(artifacts.tool_calls[0].args["paths"][0], "README.md");
    }
}
