//! Environment variables that hold credentials magi-code reads or removes. Native agent
//! processes must not see them. `scripts/check_boundaries.sh` rejects any string literal
//! ending in `KEY`, `TOKEN`, `SECRET` or `PASSWORD` outside this file (vendor-only names are
//! allowlisted there), so a new credential name must be added here.
use crate::config::CustomProviderConfig;
use std::collections::BTreeMap;

pub(crate) const ANTHROPIC_API_KEY_ENV: &str = "ANTHROPIC_API_KEY";
pub(crate) const ANTHROPIC_AUTH_TOKEN_ENV: &str = "ANTHROPIC_AUTH_TOKEN";
pub(crate) const ANTHROPIC_FOUNDRY_API_KEY_ENV: &str = "ANTHROPIC_FOUNDRY_API_KEY";
pub(crate) const OPENAI_API_KEY_ENV: &str = "OPENAI_API_KEY";
pub(crate) const MC_API_KEY_ENV: &str = "MC_API_KEY";
pub(crate) const EXA_API_KEY_ENV: &str = "EXA_API_KEY";
pub(crate) const TYPESAFE_API_KEY_ENV: &str = "TYPESAFE_API_KEY";

/// Every fixed credential name magi-code owns, plus the Claude tokens that select Claude
/// billing for the Claude CLI.
const HOST_CREDENTIAL_ENV: [&str; 8] = [
    ANTHROPIC_API_KEY_ENV,
    ANTHROPIC_AUTH_TOKEN_ENV,
    ANTHROPIC_FOUNDRY_API_KEY_ENV,
    "CLAUDE_CODE_OAUTH_TOKEN",
    OPENAI_API_KEY_ENV,
    MC_API_KEY_ENV,
    EXA_API_KEY_ENV,
    TYPESAFE_API_KEY_ENV,
];

/// Fixed host credential names and each configured custom provider's `api_key_env_var`.
pub(crate) fn host_credential_env(
    custom_providers: &BTreeMap<String, CustomProviderConfig>,
) -> impl Iterator<Item = &str> {
    HOST_CREDENTIAL_ENV.into_iter().chain(
        custom_providers
            .values()
            .filter_map(|custom| custom.api_key_env_var.as_deref()),
    )
}
