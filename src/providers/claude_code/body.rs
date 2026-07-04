use crate::providers::anthropic::{
    ANTHROPIC_MESSAGES_URL, anthropic_messages_body_with_system_prefix_without_cache_control,
};
use crate::{model_catalog::resolve_claude_code_model_alias, providers::ProviderRequest};
use serde_json::Value;

pub(crate) const CLAUDE_CODE_SYSTEM_PREFIX: &str =
    "You are Claude Code, Anthropic's official CLI for Claude.";

pub(crate) fn claude_code_messages_body(model: &str, request: &ProviderRequest) -> Value {
    let resolved_model = resolve_claude_code_model_alias(model);
    anthropic_messages_body_with_system_prefix_without_cache_control(
        &resolved_model,
        request,
        Some(CLAUDE_CODE_SYSTEM_PREFIX),
    )
}

pub(crate) fn messages_url() -> String {
    ANTHROPIC_MESSAGES_URL.to_string()
}
