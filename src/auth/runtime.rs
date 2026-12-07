//! Credential preparation for effective runtime configuration.

use super::{
    AuthState, ProviderCredential, codex_credential_from_store, read_auth,
    readiness::resolve_provider_credential_with_readiness, resolve_provider_credential,
};
use crate::config::{
    CliConfigOverrides, ConfigError, EffectiveConfig, McPaths, Settings, read_settings,
    reject_retired_provider_selection, resolve_output_style,
};

/// Providers with a known default model, in the order tried when the saved provider is inactive.
const DEFAULT_PROVIDER_FALLBACK_ORDER: [&str; 4] = [
    crate::provider_ids::OPENAI_CODEX_PROVIDER,
    super::login::OPENAI_PRESET_LOGIN_ID,
    crate::provider_ids::ANTHROPIC_PROVIDER,
    crate::provider_ids::CLAUDE_SUBSCRIPTION_PROVIDER,
];

impl EffectiveConfig {
    pub(crate) fn from_loaded_settings(
        paths: McPaths,
        cli: CliConfigOverrides,
        settings: Settings,
    ) -> anyhow::Result<Self> {
        let (color_enabled, _) = resolve_output_style(&settings, cli.color);
        let provider_is_explicit =
            cli.provider.is_some() || std::env::var_os("MC_PROVIDER").is_some();
        let explicit_model = cli.model.or_else(|| std::env::var("MC_MODEL").ok());
        let (provider, model) = Self::selected_provider_model(&settings);
        let mut provider = cli.provider.or(provider);
        let mut model = explicit_model.clone().or(model);
        let selected_provider_id = provider
            .as_deref()
            .unwrap_or(crate::provider_ids::OPENAI_CODEX_PROVIDER);
        reject_retired_provider_selection(selected_provider_id, model.as_deref().unwrap_or(""))?;
        let auth_file = read_auth(&paths)?;
        let provider_is_active = |provider: &str| -> anyhow::Result<bool> {
            let is_configured = provider != super::login::OPENAI_PRESET_LOGIN_ID
                || settings.custom_providers.contains_key(provider);
            Ok(is_configured
                && resolve_provider_credential_with_readiness(
                    provider,
                    &auth_file,
                    cli.api_key.clone(),
                    &settings.custom_providers,
                )?
                .readiness
                .is_ready())
        };
        // A saved or built-in default must never start a session on an inactive provider.
        if !provider_is_explicit && !provider_is_active(selected_provider_id)? {
            for candidate in DEFAULT_PROVIDER_FALLBACK_ORDER {
                if candidate != selected_provider_id && provider_is_active(candidate)? {
                    model = explicit_model.or_else(|| {
                        Some(crate::providers::default_model_for_provider(candidate).to_string())
                    });
                    provider = Some(candidate.to_string());
                    break;
                }
            }
        }
        let provider_id = provider
            .as_deref()
            .unwrap_or(crate::provider_ids::OPENAI_CODEX_PROVIDER);
        let auth = resolve_provider_credential(
            provider_id,
            &auth_file,
            cli.api_key,
            &settings.custom_providers,
        )?;
        Ok(Self {
            provider,
            model,
            no_color: !color_enabled,
            file_autocomplete_respects_gitignore: settings.file_autocomplete_respects_gitignore,
            custom_providers: settings.custom_providers,
            thinking_level: settings.selected_model.thinking_level.unwrap_or_default(),
            auth,
            paths,
        })
    }

    pub(crate) fn auth_state(&self) -> AuthState {
        AuthState::for_provider_with_custom(
            self.provider_id(),
            self.auth.as_ref(),
            &self.custom_providers,
        )
    }

    pub(crate) fn require_auth(&self) -> Result<ProviderCredential, ConfigError> {
        self.auth_state()
            .credential()
            .cloned()
            .ok_or_else(|| self.missing_auth_error())
    }

    pub(crate) fn resolve_provider_auth_for_runtime(&self) -> anyhow::Result<ProviderCredential> {
        self.resolve_provider_auth_for_runtime_with(codex_credential_from_store)
    }

    fn resolve_provider_auth_for_runtime_with(
        &self,
        prepare_codex_auth: impl FnOnce(&McPaths) -> anyhow::Result<ProviderCredential>,
    ) -> anyhow::Result<ProviderCredential> {
        if self.provider_id() == crate::provider_ids::ANTHROPIC_PROVIDER {
            // Long-lived configs must not reuse a stored key after logout or replacement.
            return resolve_provider_credential(
                self.provider_id(),
                &read_auth(&self.paths)?,
                None,
                &self.custom_providers,
            )?
            .ok_or_else(|| self.missing_auth_error().into());
        }

        if self.provider_id() == crate::provider_ids::CLAUDE_SUBSCRIPTION_PROVIDER
            || self.provider_id() == crate::provider_ids::ANTIGRAVITY_SUBSCRIPTION_PROVIDER
        {
            return resolve_provider_credential(
                self.provider_id(),
                &read_auth(&self.paths)?,
                None,
                &self.custom_providers,
            )?
            .ok_or_else(|| self.missing_auth_error().into());
        }
        if self.provider_id() != crate::provider_ids::OPENAI_CODEX_PROVIDER {
            return self.require_auth().map_err(Into::into);
        }

        // ProviderCredential intentionally omits expiry, so Codex runtime auth must come from
        // the current store and be classified/refreshed before provider construction.
        prepare_codex_auth(&self.paths)
    }
}

pub(crate) fn load_effective_provider_selection(
    paths: &McPaths,
    provider: &str,
    model: &str,
) -> anyhow::Result<EffectiveConfig> {
    load_effective_provider_selection_with_settings(paths, provider, model, &read_settings(paths)?)
}

pub(crate) fn load_effective_provider_selection_with_settings(
    paths: &McPaths,
    provider: &str,
    model: &str,
    settings: &Settings,
) -> anyhow::Result<EffectiveConfig> {
    reject_retired_provider_selection(provider, model)?;
    let auth_file = read_auth(paths)?;
    let auth = resolve_provider_credential(provider, &auth_file, None, &settings.custom_providers)?;
    let (color_enabled, _) = resolve_output_style(settings, None);
    Ok(EffectiveConfig {
        provider: Some(provider.to_string()),
        model: Some(model.to_string()),
        no_color: !color_enabled,
        file_autocomplete_respects_gitignore: settings.file_autocomplete_respects_gitignore,
        custom_providers: settings.custom_providers.clone(),
        thinking_level: settings.selected_model.thinking_level.unwrap_or_default(),
        auth,
        paths: paths.clone(),
    })
}
