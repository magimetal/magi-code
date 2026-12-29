mod anthropic;
pub(crate) mod antigravity_subscription;
pub(crate) mod call_occurrences;
mod claude_admission;
pub(crate) mod claude_inert;
mod claude_projection;
pub(crate) mod claude_subscription;
pub(crate) mod claude_usage;
mod codex_session;
pub(crate) use codex_session::CodexTurnContext;
pub(crate) mod codex_usage;
pub(crate) mod error;
mod factory;
mod fast;
pub(crate) mod file_read_provenance;
mod openai;
mod openai_stream;
mod replay_trace;
mod request;
mod skill_projection;
mod sse;
mod stream;
mod transport;

pub use anthropic::AnthropicProvider;
pub(crate) use factory::{
    anthropic_thinking_level, provider_from_selection_with_settings_for_workload,
    provider_from_selection_with_settings_for_workload_with_resolved_auth,
    supported_custom_provider,
};
#[cfg(any(unix, windows))]
pub(crate) use fast::standard_speed_forced;
pub(crate) use fast::{
    FastObservation, FastObservationOrder, FastOutcome, FastRequestState, FastWarningKey,
    FastWorkload, canonical_fast_observation_key, canonical_fast_warning_key,
    compare_fast_observation_order, fast_observation_warning, fast_outcome,
    resolve_fast_capability, speed_command_status,
};
#[cfg(any(unix, windows))]
pub(crate) use openai::ModelCatalogRequestFailure;
pub(crate) use openai::{
    CODEX_MODEL_CATALOG_CLIENT_VERSION, codex_account_id_for, codex_sse_headers_with_routing_hint,
    normalize_codex_model,
};
pub use openai::{OpenAiCodexProvider, OpenAiCompatibleProvider, Provider};
pub use request::{
    ChatMessage, MessageRole, ProviderConversationItem, ProviderRequest, ProviderSelection,
    ProviderToolResult,
};
pub(crate) use request::{MessageOrigin, conversation_id_for_session, default_model_for_provider};
pub use stream::{ProviderEvent, ReasoningSummary, ToolCall, Usage};
pub(crate) use stream::{StreamParser, UsageObservation, UsagePresence, parse_arguments_text};
pub use transport::{HttpRequest, HttpResponseMetadata, HttpTransport, ReqwestHttpTransport};

pub(crate) use crate::provider_ids::{
    ANTHROPIC_PROVIDER, ANTIGRAVITY_SUBSCRIPTION_PROVIDER, CLAUDE_SUBSCRIPTION_PROVIDER,
    OPENAI_CODEX_PROVIDER,
};

/// Whether the vendor CLI behind a CLI subscription provider is installed and signed in.
pub(crate) fn cli_subscription_ready(provider: &str) -> bool {
    match provider {
        CLAUDE_SUBSCRIPTION_PROVIDER => claude_subscription::cli_subscription_ready(),
        ANTIGRAVITY_SUBSCRIPTION_PROVIDER => antigravity_subscription::cli_subscription_ready(),
        _ => false,
    }
}

fn is_executable_file(path: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// Vendor CLI `name` from `PATH`, else installer default `~/.local/bin/<name>`
/// (installers do not always put it on `PATH`, e.g. non-login shells or WSL).
/// Non-executable entries are skipped, matching shell lookup.
pub(crate) fn find_cli_program(name: &str) -> std::path::PathBuf {
    std::env::var_os("PATH")
        .and_then(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join(name))
                .find(|path| is_executable_file(path))
        })
        .or_else(|| {
            dirs::home_dir()
                .map(|home| home.join(".local/bin").join(name))
                .filter(|path| is_executable_file(path))
        })
        .and_then(|path| std::fs::canonicalize(path).ok())
        .unwrap_or_else(|| name.into())
}

/// Conservative input ceiling for Claude CLI selections without extended context.
pub(crate) const CLAUDE_SUBSCRIPTION_MAX_PROMPT_TOKENS: usize = 202_000;

/// Versioned Opus 4.6+, Fable 5+, Sonnet 5.5+ and Haiku 5.5+ models support explicit extended context.
pub(crate) fn claude_subscription_supports_extended_context(model: &str) -> bool {
    let (version, minimum) = if let Some(version) = model.strip_prefix("claude-opus-") {
        (version, (4, 6))
    } else if let Some(version) = model.strip_prefix("claude-fable-") {
        (version, (5, 0))
    } else if let Some(version) = model
        .strip_prefix("claude-sonnet-")
        .or_else(|| model.strip_prefix("claude-haiku-"))
    {
        (version, (5, 5))
    } else {
        return false;
    };
    let mut components = version.split('-');
    let Some(major) = components
        .next()
        .and_then(|value| value.parse::<u32>().ok())
    else {
        return false;
    };
    let minor = match components.next() {
        Some(value) => match value.parse::<u32>() {
            Ok(minor) => minor,
            Err(_) => return false,
        },
        None => 0,
    };
    (major, minor) >= minimum
        && components.all(|value| !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()))
}

/// Explicit eligible `[1m]` selections use a one-million-token input ceiling.
pub(crate) fn claude_subscription_prompt_limit(model: &str) -> usize {
    if model
        .strip_suffix("[1m]")
        .is_some_and(claude_subscription_supports_extended_context)
    {
        1_000_000
    } else {
        CLAUDE_SUBSCRIPTION_MAX_PROMPT_TOKENS
    }
}

pub const DEFAULT_CODEX_MODEL: &str = "gpt-6.1-sol";
pub const DEFAULT_ANTHROPIC_MODEL: &str = "claude-opus-5-5";
/// Placeholder meaning "keep the model Antigravity already selected"; never sent to `agy`.
pub const DEFAULT_ANTIGRAVITY_MODEL: &str = "antigravity-default";
pub const CODEX_RESPONSES_URL: &str = "https://chatgpt.com/backend-api/codex/responses";
pub const CODEX_MODELS_URL: &str = "https://chatgpt.com/backend-api/codex/models";

#[cfg(test)]
pub(crate) mod profiling_support;
