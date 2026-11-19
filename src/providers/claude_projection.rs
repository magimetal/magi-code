//! Claude subscription request projection. The host's current conversation, not
//! native session persistence, is the source of truth after edits and compaction.
use super::{
    ProviderConversationItem, ProviderRequest, anthropic::anthropic_messages_body_with_cache_ttl,
};
use crate::thinking::ThinkingLevel;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub(super) const CLAUDE_TOOL_PREFIX: &str = "mcp__magi__";
const MAX_HOST_TOOL_NAME: usize = 50;
const CLAUDE_TOOL_ALIAS_HASH_HEX_LEN: usize = 10;

fn is_tool_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

/// Host tool names Claude may see: nonempty ASCII identifiers of at most 50 bytes.
pub(super) fn is_valid_host_tool_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_HOST_TOOL_NAME && name.bytes().all(is_tool_name_byte)
}

/// Claude-visible name for a host tool. Names within the limit stay unchanged; longer
/// names (MCP allows 64 bytes) become a truncated prefix plus a hash of the full name,
/// so the alias stays stable across turns. `None` when the name is not an identifier.
fn claude_tool_alias(host_name: &str) -> Option<String> {
    if host_name.is_empty() || !host_name.bytes().all(is_tool_name_byte) {
        return None;
    }
    if host_name.len() <= MAX_HOST_TOOL_NAME {
        return Some(host_name.to_owned());
    }
    let hash = crate::support::hex::lower_hex(Sha256::digest(host_name));
    let prefix_len = MAX_HOST_TOOL_NAME - 1 - CLAUDE_TOOL_ALIAS_HASH_HEX_LEN;
    Some(format!(
        "{}_{}",
        &host_name[..prefix_len],
        &hash[..CLAUDE_TOOL_ALIAS_HASH_HEX_LEN]
    ))
}

pub(super) struct ClaudeProjection {
    pub(super) system: String,
    pub(super) messages: Vec<Value>,
    pub(super) manifest: Vec<Value>,
    /// Claude-visible tool name (without prefix) -> host tool name.
    pub(super) host_tool_names: HashMap<String, String>,
    pub(super) extra_body: Value,
}

impl ClaudeProjection {
    pub(super) fn from_request(request: &ProviderRequest) -> Result<Self> {
        let mut body = anthropic_messages_body_with_cache_ttl(
            &request.model,
            request,
            None,
            None,
            ThinkingLevel::Default,
        );
        let mut system = body
            .get("system")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        system.push_str("\n\n");
        system.push_str(super::claude_subscription::CLAUDE_CLI_PROMPT.trim());
        // Preserve native names, including rejected calls, across host replay.
        let native_tool_names: HashMap<&str, &str> = request
            .conversation_items_iter()
            .filter_map(|item| match item {
                ProviderConversationItem::ResponseItem(item) => Some((
                    item.get("call_id")?.as_str()?,
                    item.get("claude_tool_name")?.as_str()?,
                )),
                _ => None,
            })
            .collect();
        let source_messages = body
            .get("messages")
            .and_then(Value::as_array)
            .context("Claude conversation missing messages")?;
        let mut messages: Vec<Value> = Vec::new();
        for message in source_messages {
            let role = message
                .get("role")
                .and_then(Value::as_str)
                .context("Claude conversation message missing role")?;
            if !matches!(role, "user" | "assistant") {
                bail!("Claude conversation has unsupported role");
            }
            let mut content = message
                .get("content")
                .and_then(Value::as_array)
                .context("Claude conversation message missing content")?
                .clone();
            for block in &mut content {
                if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                    if let Some(name) = block
                        .get("id")
                        .and_then(Value::as_str)
                        .and_then(|id| native_tool_names.get(id))
                    {
                        block["name"] = json!(name);
                        continue;
                    }
                    let name = block
                        .get("name")
                        .and_then(Value::as_str)
                        .context("Claude replayed tool call missing name")?;
                    let alias =
                        claude_tool_alias(name).context("Claude replayed tool has invalid name")?;
                    block["name"] = json!(format!("{CLAUDE_TOOL_PREFIX}{alias}"));
                }
            }
            if content.is_empty() {
                continue;
            }
            if messages.last().and_then(|message| message["role"].as_str()) == Some(role) {
                if let Some(parts) = messages
                    .last_mut()
                    .and_then(|message| message["content"].as_array_mut())
                {
                    parts.extend(content);
                }
            } else {
                messages.push(json!({"role":role,"content":content}));
            }
        }
        if messages.last().and_then(|message| message["role"].as_str()) != Some("user")
            || messages
                .last()
                .and_then(|message| message["content"].as_array())
                .is_none_or(Vec::is_empty)
        {
            bail!("Claude conversation must end with a nonempty user or tool result message");
        }

        // One unusable tool is left out of the Claude request rather than failing it.
        let mut host_tool_names = HashMap::new();
        let mut manifest = Vec::new();
        let mut tools = Vec::new();
        for tool in body
            .get("tools")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(name) = tool.get("name").and_then(Value::as_str) else {
                continue;
            };
            let Some(alias) = claude_tool_alias(name) else {
                continue;
            };
            if host_tool_names.contains_key(&alias) {
                continue;
            }
            let Some(schema) = tool.get("input_schema").filter(|schema| {
                schema.is_object()
                    && ["oneOf", "allOf", "anyOf"]
                        .iter()
                        .all(|key| schema.get(*key).is_none())
            }) else {
                continue;
            };
            let description = tool
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("");
            manifest.push(json!({"name":alias,"description":description,"inputSchema":schema}));
            tools.push(json!({"name":format!("{CLAUDE_TOOL_PREFIX}{alias}"),"description":description,"input_schema":schema}));
            host_tool_names.insert(alias, name.to_owned());
        }
        body["tools"] = json!(tools);
        // CLI owns its output limit; builder's 4096-token fallback is not a subscription limit.
        let extra_body = json!({"tools":body["tools"]});
        Ok(Self {
            system,
            messages,
            manifest,
            host_tool_names,
            extra_body,
        })
    }
}
