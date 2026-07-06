use std::env;
use std::path::PathBuf;
use std::time::Duration;

use eval_core::{RunArtifacts, ToolCall};
use reqwest::blocking::Client;
use serde_json::{Value, json};

use crate::error::{EvalHarnessError, Result};

const MAX_TOOL_ARGUMENT_BYTES: usize = 1024 * 1024;

pub(crate) fn blocking_client() -> Client {
    Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .expect("reqwest client config is valid")
}

pub(crate) fn bounded_text(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…[truncated]", &text[..end])
}

pub(crate) fn sse_data_events(text: &str) -> Vec<String> {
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

pub(crate) fn push_limited_tool_arguments(
    buffer: &mut String,
    delta: &str,
    provider: &'static str,
) -> Result<()> {
    let next_len = buffer.len().saturating_add(delta.len());
    if next_len > MAX_TOOL_ARGUMENT_BYTES {
        return Err(EvalHarnessError::ProviderSse(format!(
            "{provider} tool arguments exceeded maximum size"
        )));
    }
    buffer.push_str(delta);
    Ok(())
}

pub(crate) fn magi_code_auth_file_path(provider_hint: &'static str) -> Result<PathBuf> {
    if let Some(root) = env::var_os("MC_HOME") {
        if root.is_empty() {
            return Err(EvalHarnessError::ProviderAuth(
                "MC_HOME must not be empty".to_owned(),
            ));
        }
        return Ok(PathBuf::from(root).join("auth.json"));
    }
    let home = env::var_os("HOME").ok_or_else(|| {
        EvalHarnessError::ProviderAuth(format!(
            "HOME is required to locate ~/.magi-code/auth.json; set MC_HOME or {provider_hint}"
        ))
    })?;
    Ok(PathBuf::from(home).join(".magi-code/auth.json"))
}

pub(crate) fn artifacts_from_parts(
    tool_calls: Vec<ToolCall>,
    final_text: Option<String>,
    tokens: Option<u32>,
) -> RunArtifacts {
    let mut artifacts = RunArtifacts::new().with_tool_calls(tool_calls);
    if let Some(final_text) = final_text.filter(|text| !text.is_empty()) {
        artifacts = artifacts.with_final_text(final_text);
    }
    if let Some(tokens) = tokens {
        artifacts = artifacts.with_tokens(tokens);
    }
    artifacts
}

pub(crate) fn anthropic_messages_body(
    model: &str,
    max_tokens: u32,
    system: &str,
    instruction: &str,
    tools: &Value,
) -> Value {
    json!({
        "model": model,
        "max_tokens": max_tokens,
        "stream": true,
        "system": system,
        "messages": [{"role": "user", "content": instruction}],
        "tools": tools,
    })
}

pub(crate) fn anthropic_messages_body_with_history(
    model: &str,
    max_tokens: u32,
    system: &str,
    instruction: &str,
    tools: &Value,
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
        "model": model,
        "max_tokens": max_tokens,
        "stream": true,
        "system": system,
        "messages": [
            {"role": "user", "content": instruction},
            {"role": "assistant", "content": tool_uses},
            {"role": "user", "content": tool_results}
        ],
        "tools": tools,
    })
}
