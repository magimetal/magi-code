mod anthropic;
pub(crate) mod error;
mod factory;
#[cfg(test)]
pub(crate) use error::ProviderError;
mod openai;
mod openai_stream;
mod prompt_dump;
mod replay_trace;
mod request;
mod sse;
mod stream;
mod transport;

pub use anthropic::AnthropicProvider;
pub(crate) use anthropic::anthropic_messages_body;
#[cfg(test)]
pub(crate) use factory::{
    provider_from_selection_with_settings,
    provider_from_selection_with_settings_with_codex_exchange,
};
pub(crate) use factory::{
    provider_from_selection_with_settings_for_workload,
    provider_from_selection_with_settings_for_workload_with_resolved_auth,
    supported_custom_provider,
};
pub(crate) use openai::{
    CodexRefreshedAuth, codex_account_id_for, codex_responses_body, codex_sse_headers,
    normalize_codex_model, openai_compatible_chat_completions_body,
};
pub use openai::{OpenAiCodexProvider, OpenAiCompatibleProvider, Provider};
#[cfg(test)]
pub(crate) use openai::{
    build_chat_completion_tools_json, chat_completion_tools_json, openai_compatible_responses_body,
};
pub(crate) use prompt_dump::{PromptDumpProviderTarget, provider_prompt_dump};
pub(crate) use request::default_model_for_provider;
pub use request::{
    ChatMessage, MessageRole, ProviderConversationItem, ProviderRequest, ProviderSelection,
    ProviderToolResult,
};
pub(crate) use stream::StreamParser;
pub use stream::{ProviderEvent, ReasoningSummary, ToolCall, Usage};
pub use transport::{HttpRequest, HttpTransport, ReqwestHttpTransport};

#[cfg(test)]
pub(crate) use transport::dispatch_utf8_bytes;

pub const OPENAI_CODEX_PROVIDER: &str = "openai-codex";
pub const ANTHROPIC_PROVIDER: &str = "anthropic";
pub const DEFAULT_CODEX_MODEL: &str = "gpt-5.5";
pub const DEFAULT_ANTHROPIC_MODEL: &str = "claude-sonnet-4-5-20250929";
pub const CODEX_RESPONSES_URL: &str = "https://chatgpt.com/backend-api/codex/responses";
pub const CODEX_MODELS_URL: &str = "https://chatgpt.com/backend-api/codex/models";

#[cfg(test)]
mod tests;
