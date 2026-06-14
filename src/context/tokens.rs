use crate::{
    ChatMessage, Usage,
    output::ContextUsageSource,
    providers::{ProviderConversationItem, ProviderRequest},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct ContextBudget {
    #[serde(default = "default_context_enabled")]
    pub enabled: bool,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: usize,
    #[serde(default = "default_reserve_tokens")]
    pub reserve_tokens: usize,
    #[serde(default = "default_keep_recent_tokens")]
    pub keep_recent_tokens: usize,
}

impl Default for ContextBudget {
    fn default() -> Self {
        Self {
            enabled: true,
            max_tokens: default_max_tokens(),
            reserve_tokens: default_reserve_tokens(),
            keep_recent_tokens: default_keep_recent_tokens(),
        }
    }
}

fn default_context_enabled() -> bool {
    true
}
fn default_max_tokens() -> usize {
    128_000
}
fn default_reserve_tokens() -> usize {
    16_384
}
fn default_keep_recent_tokens() -> usize {
    20_000
}

impl ContextBudget {
    pub fn threshold_tokens(&self) -> usize {
        self.max_tokens.saturating_sub(self.reserve_tokens)
    }
}

pub fn estimate_text_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4).max(1)
}

pub fn estimate_messages_tokens(messages: &[ChatMessage]) -> usize {
    messages
        .iter()
        .map(|message| estimate_text_tokens(&message.content) + 4)
        .sum()
}

pub fn usage_input_tokens(usage: &Usage) -> usize {
    usize::try_from(usage.input).unwrap_or(usize::MAX)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ContextTokenCount {
    pub(crate) tokens: usize,
    pub(crate) source: ContextUsageSource,
}

#[cfg(test)]
pub(crate) fn estimate_provider_request_input_tokens(request: &ProviderRequest) -> usize {
    request
        .conversation_items_iter()
        .map(fallback_estimate_conversation_item_tokens)
        .sum()
}

pub(crate) fn project_provider_request_input_tokens(
    provider_id: &str,
    request: &ProviderRequest,
) -> ContextTokenCount {
    project_provider_conversation_item_tokens(
        provider_id,
        &request.model,
        request.conversation_items_iter(),
    )
}

pub(crate) fn project_provider_conversation_items_tokens(
    provider_id: &str,
    model: &str,
    items: &[ProviderConversationItem],
) -> ContextTokenCount {
    project_provider_conversation_item_tokens(provider_id, model, items.iter())
}

fn project_provider_conversation_item_tokens<'a>(
    provider_id: &str,
    model: &str,
    items: impl Iterator<Item = &'a ProviderConversationItem>,
) -> ContextTokenCount {
    let Some(bpe) = tokenizer_for_provider_model(provider_id, model) else {
        return ContextTokenCount {
            tokens: items.map(fallback_estimate_conversation_item_tokens).sum(),
            source: ContextUsageSource::FallbackEstimate,
        };
    };
    ContextTokenCount {
        tokens: items
            .map(|item| tokenizer_count_conversation_item_tokens(bpe, item))
            .sum(),
        source: ContextUsageSource::TokenizerEstimate,
    }
}

pub(crate) fn project_text_tokens(provider_id: &str, model: &str, text: &str) -> ContextTokenCount {
    if let Some(bpe) = tokenizer_for_provider_model(provider_id, model) {
        return ContextTokenCount {
            tokens: bpe.encode_with_special_tokens(text).len().max(1),
            source: ContextUsageSource::TokenizerProjection,
        };
    }
    ContextTokenCount {
        tokens: estimate_text_tokens(text),
        source: ContextUsageSource::FallbackProjection,
    }
}

fn tokenizer_for_provider_model(
    provider_id: &str,
    model: &str,
) -> Option<&'static tiktoken_rs::CoreBPE> {
    (provider_id == crate::providers::OPENAI_CODEX_PROVIDER)
        .then_some(())
        .and_then(|()| {
            tiktoken_rs::bpe_for_model(model)
                .ok()
                .or_else(|| openai_codex_fallback_tokenizer(model))
        })
}

fn openai_codex_fallback_tokenizer(model: &str) -> Option<&'static tiktoken_rs::CoreBPE> {
    let model = model.to_ascii_lowercase();
    let o200k = model.starts_with("gpt-5")
        || model.starts_with("gpt-4.1")
        || model.starts_with("gpt-4o")
        || model.starts_with("gpt-4.5")
        || model.starts_with("o1")
        || model.starts_with("o3")
        || model.starts_with("o4")
        || model.starts_with("codex-");
    o200k.then(tiktoken_rs::o200k_base_singleton)
}

fn tokenizer_count_text_tokens(bpe: &tiktoken_rs::CoreBPE, text: &str) -> usize {
    bpe.encode_with_special_tokens(text).len().max(1)
}

fn tokenizer_count_json_value_tokens(
    bpe: &tiktoken_rs::CoreBPE,
    value: &serde_json::Value,
) -> usize {
    match value {
        serde_json::Value::String(text) => tokenizer_count_text_tokens(bpe, text),
        serde_json::Value::Array(items) => items
            .iter()
            .map(|item| tokenizer_count_json_value_tokens(bpe, item))
            .sum::<usize>()
            .max(1),
        serde_json::Value::Object(fields) => fields
            .iter()
            .map(|(key, value)| {
                tokenizer_count_text_tokens(bpe, key)
                    + tokenizer_count_json_value_tokens(bpe, value)
            })
            .sum::<usize>()
            .max(1),
        serde_json::Value::Null => 1,
        other => tokenizer_count_text_tokens(bpe, &other.to_string()),
    }
}

fn tokenizer_count_response_item_tokens(
    bpe: &tiktoken_rs::CoreBPE,
    item: &serde_json::Value,
) -> usize {
    match item.get("type").and_then(serde_json::Value::as_str) {
        Some("function_call") => {
            tokenizer_count_text_tokens(bpe, "function_call")
                + item
                    .get("call_id")
                    .and_then(serde_json::Value::as_str)
                    .map(|text| tokenizer_count_text_tokens(bpe, text))
                    .unwrap_or(0)
                + item
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(|text| tokenizer_count_text_tokens(bpe, text))
                    .unwrap_or(0)
                + item
                    .get("arguments")
                    .map(|value| tokenizer_count_json_value_tokens(bpe, value))
                    .unwrap_or(0)
        }
        Some("function_call_output") => {
            tokenizer_count_text_tokens(bpe, "function_call_output")
                + item
                    .get("call_id")
                    .and_then(serde_json::Value::as_str)
                    .map(|text| tokenizer_count_text_tokens(bpe, text))
                    .unwrap_or(0)
                + item
                    .get("output")
                    .map(|value| tokenizer_count_json_value_tokens(bpe, value))
                    .unwrap_or(0)
        }
        Some("reasoning") => {
            tokenizer_count_text_tokens(bpe, "reasoning")
                + item
                    .get("summary")
                    .map(|value| tokenizer_count_json_value_tokens(bpe, value))
                    .unwrap_or(0)
                + item
                    .get("content")
                    .map(|value| tokenizer_count_json_value_tokens(bpe, value))
                    .unwrap_or(0)
        }
        _ => {
            if let Some(role) = item.get("role").and_then(serde_json::Value::as_str) {
                tokenizer_count_text_tokens(bpe, role)
                    + item
                        .get("content")
                        .map(|value| tokenizer_count_json_value_tokens(bpe, value))
                        .unwrap_or(0)
                    + item
                        .get("tool_calls")
                        .map(|value| tokenizer_count_json_value_tokens(bpe, value))
                        .unwrap_or(0)
                    + item
                        .get("tool_call_id")
                        .and_then(serde_json::Value::as_str)
                        .map(|text| tokenizer_count_text_tokens(bpe, text))
                        .unwrap_or(0)
            } else {
                tokenizer_count_text_tokens(bpe, &item.to_string())
            }
        }
    }
}

fn estimate_json_value_tokens(value: &serde_json::Value) -> usize {
    match value {
        serde_json::Value::String(text) => estimate_text_tokens(text),
        serde_json::Value::Array(items) => items
            .iter()
            .map(estimate_json_value_tokens)
            .sum::<usize>()
            .max(1),
        serde_json::Value::Object(fields) => fields
            .iter()
            .map(|(key, value)| estimate_text_tokens(key) + estimate_json_value_tokens(value))
            .sum::<usize>()
            .max(1),
        serde_json::Value::Null => 1,
        other => estimate_text_tokens(&other.to_string()),
    }
}

fn estimate_response_item_tokens(item: &serde_json::Value) -> usize {
    match item.get("type").and_then(serde_json::Value::as_str) {
        Some("function_call") => {
            estimate_text_tokens("function_call")
                + item
                    .get("call_id")
                    .and_then(serde_json::Value::as_str)
                    .map(estimate_text_tokens)
                    .unwrap_or(0)
                + item
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(estimate_text_tokens)
                    .unwrap_or(0)
                + item
                    .get("arguments")
                    .map(estimate_json_value_tokens)
                    .unwrap_or(0)
        }
        Some("function_call_output") => {
            estimate_text_tokens("function_call_output")
                + item
                    .get("call_id")
                    .and_then(serde_json::Value::as_str)
                    .map(estimate_text_tokens)
                    .unwrap_or(0)
                + item
                    .get("output")
                    .map(estimate_json_value_tokens)
                    .unwrap_or(0)
        }
        Some("reasoning") => {
            estimate_text_tokens("reasoning")
                + item
                    .get("summary")
                    .map(estimate_json_value_tokens)
                    .unwrap_or(0)
                + item
                    .get("content")
                    .map(estimate_json_value_tokens)
                    .unwrap_or(0)
        }
        _ => {
            if let Some(role) = item.get("role").and_then(serde_json::Value::as_str) {
                estimate_text_tokens(role)
                    + item
                        .get("content")
                        .map(estimate_json_value_tokens)
                        .unwrap_or(0)
                    + item
                        .get("tool_calls")
                        .map(estimate_json_value_tokens)
                        .unwrap_or(0)
                    + item
                        .get("tool_call_id")
                        .and_then(serde_json::Value::as_str)
                        .map(estimate_text_tokens)
                        .unwrap_or(0)
            } else {
                estimate_text_tokens(&item.to_string())
            }
        }
    }
}

fn tokenizer_count_conversation_item_tokens(
    bpe: &tiktoken_rs::CoreBPE,
    item: &ProviderConversationItem,
) -> usize {
    match item {
        ProviderConversationItem::Message(message) => {
            tokenizer_count_text_tokens(bpe, message.role.as_api_str())
                + tokenizer_count_text_tokens(bpe, &message.content)
                + 4
        }
        ProviderConversationItem::ResponseItem(item) => {
            tokenizer_count_response_item_tokens(bpe, item) + 4
        }
        ProviderConversationItem::ToolResult(result) => {
            tokenizer_count_text_tokens(bpe, &result.call_id)
                + tokenizer_count_text_tokens(bpe, &result.tool_name)
                + tokenizer_count_text_tokens(bpe, &result.output)
                + 4
        }
        ProviderConversationItem::LegacyReplayNote {
            event_type,
            content,
        } => {
            tokenizer_count_text_tokens(bpe, event_type)
                + tokenizer_count_text_tokens(bpe, content)
                + 4
        }
    }
}

fn fallback_estimate_conversation_item_tokens(item: &ProviderConversationItem) -> usize {
    match item {
        ProviderConversationItem::Message(message) => {
            estimate_messages_tokens(std::slice::from_ref(message))
        }
        ProviderConversationItem::ResponseItem(item) => estimate_response_item_tokens(item) + 4,
        ProviderConversationItem::ToolResult(result) => {
            estimate_text_tokens(&result.call_id)
                + estimate_text_tokens(&result.tool_name)
                + estimate_text_tokens(&result.output)
                + 4
        }
        ProviderConversationItem::LegacyReplayNote {
            event_type,
            content,
        } => estimate_text_tokens(event_type) + estimate_text_tokens(content) + 4,
    }
}
