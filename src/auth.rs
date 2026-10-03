mod codex_oauth;
pub(crate) mod login;
mod readiness;

pub(crate) use codex_oauth::{
    NormalizedToken, OPENAI_CODEX_CLIENT_ID, OPENAI_CODEX_REDIRECT_URI,
    OPENAI_CODEX_RELOGIN_GUIDANCE, codex_credential_from_store,
    codex_credential_from_store_with_exchange, exchange_codex_code,
    force_refresh_codex_credential_from_store, persist_codex_token, refresh_codex_token,
    refreshed_codex_auth_state,
};
#[cfg(test)]
pub(crate) use readiness::Auth;
#[cfg(test)]
pub(crate) use readiness::write_auth;
pub(crate) use readiness::{
    AuthProviderRecord, AuthState, ProviderCredential, read_auth, read_auth_store,
    remove_provider_auth, resolve_provider_credential,
};
pub(crate) use readiness::{
    CredentialReadiness, classify_provider_auth_record, extract_chatgpt_account_id_from_jwt,
};
#[cfg(test)]
pub(crate) use readiness::{
    classify_codex_oauth_record, custom_provider_auth_readiness, extract_oauth_account_id_from_jwt,
};
