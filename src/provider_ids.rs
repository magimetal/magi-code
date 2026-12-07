//! Built-in provider identities, independent of provider execution.

pub(crate) const OPENAI_CODEX_PROVIDER: &str = "openai-codex";
pub(crate) const ANTHROPIC_PROVIDER: &str = "anthropic";
pub(crate) const CLAUDE_SUBSCRIPTION_PROVIDER: &str = "claude-subscription";
/// Runs turns natively inside the Google Antigravity CLI over ACP; never a host tool loop.
pub(crate) const ANTIGRAVITY_SUBSCRIPTION_PROVIDER: &str = "antigravity-subscription";
/// Native engine name saved in `native_agent_session` links for Antigravity sessions.
pub(crate) const ANTIGRAVITY_NATIVE_ENGINE: &str = "antigravity";

/// Providers whose input usage excludes cache reads and writes.
pub(crate) fn reports_anthropic_usage(provider_id: &str) -> bool {
    matches!(
        provider_id,
        ANTHROPIC_PROVIDER | CLAUDE_SUBSCRIPTION_PROVIDER
    )
}
