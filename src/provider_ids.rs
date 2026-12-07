//! Built-in provider identities, independent of provider execution.

pub(crate) const OPENAI_CODEX_PROVIDER: &str = "openai-codex";
pub(crate) const ANTHROPIC_PROVIDER: &str = "anthropic";
pub(crate) const CLAUDE_SUBSCRIPTION_PROVIDER: &str = "claude-subscription";
/// Runs turns natively inside the Google Antigravity CLI over ACP; never a host tool loop.
pub(crate) const ANTIGRAVITY_SUBSCRIPTION_PROVIDER: &str = "antigravity-subscription";
/// Native engine name saved in `native_agent_session` links for Antigravity sessions.
pub(crate) const ANTIGRAVITY_NATIVE_ENGINE: &str = "antigravity";
/// Every built-in provider; custom providers are configured separately.
pub(crate) const BUILT_IN_PROVIDERS: [&str; 4] = [
    OPENAI_CODEX_PROVIDER,
    ANTHROPIC_PROVIDER,
    CLAUDE_SUBSCRIPTION_PROVIDER,
    ANTIGRAVITY_SUBSCRIPTION_PROVIDER,
];

pub(crate) fn is_built_in_provider(provider: &str) -> bool {
    BUILT_IN_PROVIDERS.contains(&provider)
}

/// Providers signed in through an official vendor CLI instead of stored magi-code credentials.
pub(crate) fn is_cli_subscription_provider(provider: &str) -> bool {
    matches!(
        provider,
        CLAUDE_SUBSCRIPTION_PROVIDER | ANTIGRAVITY_SUBSCRIPTION_PROVIDER
    )
}

/// Native engine that owns turns for `provider`, or `None` for host-agent providers.
pub(crate) fn native_engine_for_provider(provider: &str) -> Option<&'static str> {
    (provider == ANTIGRAVITY_SUBSCRIPTION_PROVIDER).then_some(ANTIGRAVITY_NATIVE_ENGINE)
}

/// Providers whose input usage excludes cache reads and writes.
pub(crate) fn reports_anthropic_usage(provider_id: &str) -> bool {
    matches!(
        provider_id,
        ANTHROPIC_PROVIDER | CLAUDE_SUBSCRIPTION_PROVIDER
    )
}
