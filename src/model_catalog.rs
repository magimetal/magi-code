mod cache;
mod models_dev;
#[cfg(unix)]
mod refresh;
#[cfg(unix)]
pub(crate) use refresh::refresh_provider_catalog;
pub(crate) mod types;

use crate::{
    auth::{AuthState, ProviderCredential},
    config::{CustomProviderConfig, McPaths, read_settings, set_selected_model},
    providers::{self, AnthropicProvider, OpenAiCodexProvider, ReqwestHttpTransport},
};
use std::{sync::Arc, thread};

#[cfg(unix)]
pub(crate) use cache::read_selection_catalog;
pub(crate) use cache::write_catalog_cache;
use cache::{
    metadata_entries_for_provider, read_catalog_cache, read_catalog_cache_for_configured_provider,
    read_custom_provider_catalog_cache, write_custom_provider_catalog_cache,
};
use models_dev::{
    SharedModelsDevLookup, claude_subscription_candidates,
    effective_custom_provider_models_dev_namespace, enrich_custom_provider_catalog,
    enrich_custom_provider_catalog_with_models_dev_value, enrich_with_models_dev,
    enrich_with_models_dev_namespace, merge_custom_provider_extra_models, models_dev_source,
};
#[expect(
    unused_imports,
    reason = "Retained as part of the model catalog type API."
)]
pub use types::ModelCatalogServiceTier;
pub use types::{
    CachePreference, CatalogForUi, CatalogLoadResult, CatalogSource, ModelCatalogEntry, ModelId,
    ModelIdError,
};

const MAX_CUSTOM_PROVIDER_CATALOG_WORKERS: usize = 4;

pub fn validate_openai_codex_active(auth_state: &AuthState) -> Result<(), String> {
    let provider = auth_state.provider();
    if provider != crate::provider_ids::OPENAI_CODEX_PROVIDER {
        return Err(format!(
            "/model requires active provider '{}'; current provider is '{provider}'",
            crate::provider_ids::OPENAI_CODEX_PROVIDER
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AggregatedCatalogForUi {
    pub entries: Vec<ModelCatalogEntry>,
    pub notices: Vec<String>,
    pub stale: bool,
}

pub fn load_aggregated_catalog(
    paths: &McPaths,
    preference: CachePreference,
) -> AggregatedCatalogForUi {
    load_aggregated_catalog_with_models_dev(paths, preference, SharedModelsDevLookup::default())
}

fn load_aggregated_catalog_with_models_dev(
    paths: &McPaths,
    preference: CachePreference,
    models_dev: SharedModelsDevLookup,
) -> AggregatedCatalogForUi {
    let mut entries = Vec::new();
    let mut notices = Vec::new();
    let mut stale = false;
    let settings = match read_settings(paths) {
        Ok(settings) => settings,
        Err(error) => {
            notices.push(format!(
                "settings.json could not be read; custom providers are unavailable until settings are fixed: {error}"
            ));
            Default::default()
        }
    };
    let auth = match crate::auth::read_auth(paths) {
        Ok(auth) => auth,
        Err(error) => {
            notices.push(format!(
                "auth.json could not be read; openai-codex model discovery is unavailable until auth is fixed: {error}"
            ));
            Default::default()
        }
    };
    let credential = crate::auth::resolve_provider_credential(
        crate::provider_ids::OPENAI_CODEX_PROVIDER,
        &auth,
        None,
        &settings.custom_providers,
    )
    .ok()
    .flatten();
    let openai_state = AuthState::for_provider(
        crate::provider_ids::OPENAI_CODEX_PROVIDER,
        credential.as_ref(),
    );
    let anthropic_credential = crate::auth::resolve_provider_credential(
        crate::provider_ids::ANTHROPIC_PROVIDER,
        &auth,
        None,
        &settings.custom_providers,
    )
    .ok()
    .flatten();
    let anthropic_state = AuthState::for_provider(
        crate::provider_ids::ANTHROPIC_PROVIDER,
        anthropic_credential.as_ref(),
    );
    let shared_models_dev = Arc::new(models_dev);
    let mut custom_jobs = Vec::new();
    for (provider, custom) in settings.custom_providers {
        if let Err(error) = crate::config::normalize_custom_provider_base_url(&custom.base_url) {
            notices.push(format!(
                "custom provider '{provider}' has invalid base_url and was skipped: {error}"
            ));
            continue;
        }
        let credential = match &custom.api_key_env_var {
            Some(env_var) => match std::env::var(env_var).ok().filter(|v| !v.is_empty()) {
                Some(key) => Some(ProviderCredential::ApiKey { key }),
                None => {
                    notices.push(format!(
                        "custom provider '{provider}' configured but not ready; set {env_var}"
                    ));
                    None
                }
            },
            None => Some(ProviderCredential::NoAuth),
        };
        let Some(credential) = credential else {
            continue;
        };
        custom_jobs.push((provider, custom, credential));
    }

    let provider_results = thread::scope(|scope| {
        let mut base_handles = Vec::new();
        {
            let paths = paths.clone();
            let shared_models_dev = Arc::clone(&shared_models_dev);
            base_handles.push(scope.spawn(move || {
                load_openai_codex_catalog_with_models_dev(
                    &paths,
                    &openai_state,
                    preference,
                    Some(&*shared_models_dev),
                )
            }));
        }
        {
            let paths = paths.clone();
            base_handles.push(
                scope.spawn(move || load_anthropic_catalog(&paths, &anthropic_state, preference)),
            );
        }

        let mut custom_results = Vec::new();
        for chunk in custom_jobs.chunks(MAX_CUSTOM_PROVIDER_CATALOG_WORKERS) {
            let handles = chunk
                .iter()
                .map(|(provider, custom, credential)| {
                    let paths = paths.clone();
                    let shared_models_dev = Arc::clone(&shared_models_dev);
                    scope.spawn(move || {
                        load_custom_provider_catalog_with_models_dev(
                            &paths,
                            provider,
                            custom,
                            Some(credential),
                            preference,
                            Some(&*shared_models_dev),
                        )
                    })
                })
                .collect::<Vec<_>>();
            custom_results.extend(handles.into_iter().map(|handle| match handle.join() {
                Ok(result) => result,
                Err(_) => Err("model catalog worker panicked".to_string()),
            }));
        }
        let mut results = base_handles
            .into_iter()
            .map(|handle| match handle.join() {
                Ok(result) => result,
                Err(_) => Err("model catalog worker panicked".to_string()),
            })
            .collect::<Vec<_>>();
        results.extend(custom_results);
        results
    });

    for result in provider_results {
        match result {
            Ok(result) => {
                entries.extend(result.entries);
                match result.source {
                    CatalogSource::StaleCache { diagnostic } => {
                        stale = true;
                        notices.push(diagnostic);
                    }
                    source => {
                        if let Some(notice) = source.notice() {
                            notices.push(notice);
                        }
                    }
                }
            }
            Err(error) => notices.push(error),
        }
    }
    match load_claude_subscription_catalog(paths, preference, &shared_models_dev, || {
        crate::providers::claude_subscription::cli_subscription_ready()
    }) {
        Ok(result) => {
            entries.extend(result.entries);
            if let CatalogSource::StaleCache { diagnostic } = result.source {
                stale = true;
                notices.push(diagnostic);
            }
        }
        Err(error) => notices.push(error),
    }
    match load_antigravity_subscription_catalog(paths, preference) {
        Ok(result) => {
            entries.extend(result.entries);
            if let CatalogSource::StaleCache { diagnostic } = result.source {
                stale = true;
                notices.push(diagnostic);
            }
        }
        Err(error) => notices.push(error),
    }
    AggregatedCatalogForUi {
        entries,
        notices,
        stale,
    }
}
fn load_claude_subscription_catalog(
    paths: &McPaths,
    preference: CachePreference,
    models_dev: &SharedModelsDevLookup,
    cli_ready: impl FnOnce() -> bool,
) -> Result<CatalogLoadResult, String> {
    let provider = crate::provider_ids::CLAUDE_SUBSCRIPTION_PROVIDER;
    if preference != CachePreference::RefreshAllowStale {
        let cached = read_catalog_cache(paths, provider);
        if preference == CachePreference::CacheOnly || cached.is_some() {
            return Ok(load_cached_catalog(cached));
        }
    }
    if !cli_ready() {
        return Err("Claude subscription CLI is not ready; run `claude auth login`, or `claude setup-token` and set `CLAUDE_CODE_OAUTH_TOKEN`".into());
    }
    let live = models_dev
        .get()
        .map_err(|error| error.to_string())
        .and_then(claude_subscription_candidates)
        .and_then(|entries| {
            write_catalog_cache(paths, provider, &entries).map_err(|error| {
                format!("Claude subscription model cache could not be saved: {error}")
            })?;
            Ok(entries)
        });
    match live {
        Ok(entries) => Ok(CatalogLoadResult {
            entries,
            source: CatalogSource::Live,
        }),
        Err(error) => {
            if let Some(cached) = read_catalog_cache(paths, provider)
                && !cached.entries.is_empty()
            {
                return Ok(CatalogLoadResult {
                    entries: cached.entries,
                    source: CatalogSource::StaleCache {
                        diagnostic: format!(
                            "using stale Claude subscription model candidates; refresh failed: {error}"
                        ),
                    },
                });
            }
            Err(format!(
                "Claude subscription model candidates unavailable: {error}"
            ))
        }
    }
}

/// Lists models from the signed-in `agy` CLI. Cache-only loads never start `agy`.
fn load_antigravity_subscription_catalog(
    paths: &McPaths,
    preference: CachePreference,
) -> Result<CatalogLoadResult, String> {
    let provider = crate::provider_ids::ANTIGRAVITY_SUBSCRIPTION_PROVIDER;
    if preference != CachePreference::RefreshAllowStale {
        let cached = read_catalog_cache(paths, provider);
        if preference == CachePreference::CacheOnly || cached.is_some() {
            return Ok(load_cached_catalog(cached));
        }
    }
    let live =
        crate::providers::antigravity_subscription::probe_cli_subscription().and_then(|entries| {
            write_catalog_cache(paths, provider, &entries).map_err(|error| {
                format!("Antigravity subscription model cache could not be saved: {error}")
            })?;
            Ok(entries)
        });
    match live {
        Ok(entries) => Ok(CatalogLoadResult {
            entries,
            source: CatalogSource::Live,
        }),
        Err(error) => {
            if let Some(cached) = read_catalog_cache(paths, provider)
                && !cached.entries.is_empty()
            {
                return Ok(CatalogLoadResult {
                    entries: cached.entries,
                    source: CatalogSource::StaleCache {
                        diagnostic: format!(
                            "using stale Antigravity subscription models; refresh failed: {error}"
                        ),
                    },
                });
            }
            Err(format!(
                "Antigravity subscription models unavailable: {error}"
            ))
        }
    }
}

fn load_cached_catalog(cached: Option<cache::CachedCatalog>) -> CatalogLoadResult {
    CatalogLoadResult {
        entries: cached.map_or_else(Vec::new, |cached| cached.entries),
        source: CatalogSource::FreshCache,
    }
}

fn custom_provider_catalog_api_key(
    provider: &str,
    credential: Option<&ProviderCredential>,
) -> Result<Option<String>, String> {
    match credential {
        Some(ProviderCredential::ApiKey { key }) => Ok(Some(key.clone())),
        Some(ProviderCredential::NoAuth) => Ok(None),
        Some(_) => Err(format!(
            "provider '{provider}' requires custom-provider auth mode, not OAuth token"
        )),
        None => Err(format!(
            "custom provider '{provider}' is configured but not ready"
        )),
    }
}

fn load_custom_provider_catalog(
    paths: &McPaths,
    provider: &str,
    custom: &CustomProviderConfig,
    credential: Option<&ProviderCredential>,
    preference: CachePreference,
) -> Result<CatalogLoadResult, String> {
    load_custom_provider_catalog_with_models_dev(
        paths, provider, custom, credential, preference, None,
    )
}

fn load_custom_provider_catalog_with_models_dev(
    paths: &McPaths,
    provider: &str,
    custom: &CustomProviderConfig,
    credential: Option<&ProviderCredential>,
    preference: CachePreference,
    models_dev: Option<&SharedModelsDevLookup>,
) -> Result<CatalogLoadResult, String> {
    crate::config::normalize_custom_provider_base_url(&custom.base_url)
        .map_err(|error| format!("custom provider '{provider}' has invalid base_url: {error}"))?;
    let extra_models =
        crate::config::normalized_extra_models(&custom.extra_models).map_err(|error| {
            format!("custom provider '{provider}' has invalid extra_models: {error}")
        })?;
    let api_key = custom_provider_catalog_api_key(provider, credential)?;
    if preference != CachePreference::RefreshAllowStale {
        let cached = read_custom_provider_catalog_cache(paths, provider, custom);
        if preference == CachePreference::CacheOnly || cached.is_some() {
            return Ok(load_cached_catalog(cached));
        }
    }
    let live = crate::providers::OpenAiCompatibleProvider::custom(
        provider.to_string(),
        providers::DEFAULT_CODEX_MODEL,
        api_key,
        custom.base_url.clone(),
        custom.use_responses_endpoint,
        crate::providers::ReqwestHttpTransport,
    )
    .discover_model_catalog()
    .and_then(|items| match models_dev {
        Some(lookup) => lookup
            .get()
            .map(|value| {
                enrich_custom_provider_catalog_with_models_dev_value(items, provider, custom, value)
            })
            .map_err(|error| anyhow::anyhow!("models.dev enrichment fetch failed: {error}")),
        None => enrich_custom_provider_catalog(items, provider, custom),
    })
    .and_then(|items| {
        merge_custom_provider_extra_models(items, provider, &extra_models)
            .map_err(anyhow::Error::msg)
    })
    .and_then(|items| {
        write_custom_provider_catalog_cache(paths, provider, custom, &items)?;
        Ok(items)
    });
    match live {
        Ok(entries) => {
            let namespace = effective_custom_provider_models_dev_namespace(provider, custom);
            Ok(CatalogLoadResult {
                source: models_dev_source(&entries, models_dev, namespace),
                entries,
            })
        }

        Err(error) => {
            if let Some(cached) = read_custom_provider_catalog_cache(paths, provider, custom) {
                return Ok(CatalogLoadResult {
                    entries: cached.entries,
                    source: CatalogSource::StaleCache {
                        diagnostic: format!(
                            "using stale {provider} model catalog; live refresh failed: {error}"
                        ),
                    },
                });
            }
            Err(format!("{provider} model discovery unavailable: {error}"))
        }
    }
}

pub fn load_openai_codex_catalog(
    paths: &McPaths,
    auth_state: &AuthState,
    preference: CachePreference,
) -> Result<CatalogLoadResult, String> {
    load_openai_codex_catalog_with_models_dev(paths, auth_state, preference, None)
}

fn load_openai_codex_catalog_with_models_dev(
    paths: &McPaths,
    auth_state: &AuthState,
    preference: CachePreference,
    models_dev: Option<&SharedModelsDevLookup>,
) -> Result<CatalogLoadResult, String> {
    validate_openai_codex_active(auth_state)?;
    if preference != CachePreference::RefreshAllowStale {
        let cached = read_catalog_cache(paths, crate::provider_ids::OPENAI_CODEX_PROVIDER);
        if preference == CachePreference::CacheOnly || cached.is_some() {
            return Ok(load_cached_catalog(cached));
        }
    }

    let live_result = crate::auth::refreshed_codex_auth_state(paths, auth_state)
        .map_err(|error| format!("credential refresh failed: {error}"))
        .and_then(|refreshed_auth_state| {
            fetch_live_openai_codex_catalog_with_models_dev(&refreshed_auth_state, models_dev)
        })
        .and_then(|entries| {
            write_catalog_cache(paths, crate::provider_ids::OPENAI_CODEX_PROVIDER, &entries)
                .map_err(|error| {
                    format!("openai-codex model catalog cache write failed: {error}")
                })?;
            Ok(entries)
        });

    match live_result {
        Ok(entries) => Ok(CatalogLoadResult {
            source: models_dev_source(&entries, models_dev, "openai"),
            entries,
        }),
        Err(error) => {
            if let Some(cached) =
                read_catalog_cache(paths, crate::provider_ids::OPENAI_CODEX_PROVIDER)
                && !cached.entries.is_empty()
            {
                return Ok(CatalogLoadResult {
                    entries: cached.entries,
                    source: CatalogSource::StaleCache {
                        diagnostic: format!(
                            "using stale openai-codex model catalog; live refresh failed: {error}"
                        ),
                    },
                });
            }
            Err(format!(
                "openai-codex model discovery unavailable: {error}; run /login openai-codex then /settings → Models → Refresh catalog when network access is available"
            ))
        }
    }
}

fn fetch_live_openai_codex_catalog_with_models_dev(
    auth_state: &AuthState,
    models_dev: Option<&SharedModelsDevLookup>,
) -> Result<Vec<ModelCatalogEntry>, String> {
    let AuthState::Ready {
        provider,
        credential,
    } = auth_state
    else {
        return Err("provider auth is not configured".to_string());
    };
    if provider != crate::provider_ids::OPENAI_CODEX_PROVIDER {
        return Err(format!(
            "provider '{provider}' does not support dynamic model discovery"
        ));
    }
    let ProviderCredential::OAuth { access, account_id } = credential else {
        return Err(
            "openai-codex model discovery requires provider-keyed OAuth auth, not an API key"
                .to_string(),
        );
    };
    let provider = OpenAiCodexProvider::new(
        providers::DEFAULT_CODEX_MODEL,
        access.clone(),
        account_id.clone(),
        ReqwestHttpTransport,
    );
    provider
        .discover_model_catalog()
        .map_err(|error| error.to_string())
        .and_then(|entries| match models_dev {
            Some(lookup) => lookup
                .get()
                .map(|value| enrich_with_models_dev_namespace(entries, value, "openai"))
                .map_err(|error| format!("models.dev enrichment fetch failed: {error}")),
            None => enrich_with_models_dev(entries)
                .map_err(|error| format!("models.dev enrichment fetch failed: {error}")),
        })
}

fn fetch_live_anthropic_catalog(auth_state: &AuthState) -> Result<Vec<ModelCatalogEntry>, String> {
    let AuthState::Ready {
        provider,
        credential,
    } = auth_state
    else {
        return Err("provider auth is not configured".to_string());
    };
    if provider != crate::provider_ids::ANTHROPIC_PROVIDER {
        return Err(format!(
            "provider '{provider}' does not support Anthropic model discovery"
        ));
    }
    let ProviderCredential::ApiKey { key } = credential else {
        return Err(
            "anthropic model discovery requires API-key auth, not OAuth or no-auth".to_string(),
        );
    };
    AnthropicProvider::new(
        providers::DEFAULT_ANTHROPIC_MODEL,
        key.clone(),
        ReqwestHttpTransport,
    )
    .discover_model_catalog()
    .and_then(models_dev::enrich_anthropic_catalog)
    .map_err(|error| error.to_string())
}
pub fn load_anthropic_catalog(
    paths: &McPaths,
    auth_state: &AuthState,
    preference: CachePreference,
) -> Result<CatalogLoadResult, String> {
    if preference != CachePreference::RefreshAllowStale {
        let cached = read_catalog_cache(paths, crate::provider_ids::ANTHROPIC_PROVIDER);
        if preference == CachePreference::CacheOnly || cached.is_some() {
            return Ok(load_cached_catalog(cached));
        }
    }
    let live_result = fetch_live_anthropic_catalog(auth_state).and_then(|entries| {
        write_catalog_cache(paths, crate::provider_ids::ANTHROPIC_PROVIDER, &entries)
            .map_err(|error| format!("anthropic model catalog cache write failed: {error}"))?;
        Ok(entries)
    });
    match live_result {
        Ok(entries) => Ok(CatalogLoadResult {
            entries,
            source: CatalogSource::Live,
        }),
        Err(error) => {
            if let Some(cached) = read_catalog_cache(paths, crate::provider_ids::ANTHROPIC_PROVIDER)
                && !cached.entries.is_empty()
            {
                return Ok(CatalogLoadResult {
                    entries: cached.entries,
                    source: CatalogSource::StaleCache {
                        diagnostic: format!(
                            "using stale anthropic model catalog; live refresh failed: {error}"
                        ),
                    },
                });
            }
            Err(format!(
                "anthropic model discovery unavailable: {error}; set ANTHROPIC_API_KEY then use /settings → Models → Refresh catalog when network access is available"
            ))
        }
    }
}

pub(crate) fn cached_model_thinking_metadata(
    paths: &McPaths,
    provider: &str,
    model: &str,
) -> Option<crate::thinking::CatalogThinkingMetadata> {
    let cache = read_catalog_cache_for_configured_provider(paths, provider)?;
    thinking_metadata_for_model(&cache.entries, provider, model)
}

pub(crate) fn cached_model_thinking_metadata_with_settings(
    paths: &McPaths,
    provider: &str,
    model: &str,
    settings: &crate::config::Settings,
) -> Option<crate::thinking::CatalogThinkingMetadata> {
    let cache = match settings.custom_providers.get(provider) {
        Some(custom) => read_custom_provider_catalog_cache(paths, provider, custom),
        None => read_catalog_cache(paths, provider),
    }?;
    thinking_metadata_for_model(&cache.entries, provider, model)
}

fn thinking_metadata_for_model(
    entries: &[ModelCatalogEntry],
    provider: &str,
    model: &str,
) -> Option<crate::thinking::CatalogThinkingMetadata> {
    entries
        .iter()
        .find(|entry| entry.provider == provider && entry.model == model)
        .map(|entry| crate::thinking::CatalogThinkingMetadata {
            reasoning_efforts: entry.reasoning_efforts.clone(),
            supports_reasoning: entry
                .supports_reasoning
                .or(entry.legacy_supports_reasoning_effort),
        })
}

pub fn persist_selected_model(paths: &McPaths, provider: &str, model: &str) -> anyhow::Result<()> {
    set_selected_model(paths, provider, model)
}

pub(crate) fn resolve_codex_fast_service_tier(
    provider: &str,
    model: &str,
    entry: &ModelCatalogEntry,
) -> Option<String> {
    if provider != crate::provider_ids::OPENAI_CODEX_PROVIDER
        || entry.provider != crate::provider_ids::OPENAI_CODEX_PROVIDER
    {
        return None;
    }
    if let Some(service_tiers) = &entry.service_tiers {
        return service_tiers.iter().find_map(|tier| {
            (tier.name.trim().eq_ignore_ascii_case("fast") && !tier.id.trim().is_empty())
                .then(|| tier.id.clone())
        });
    }
    codex_model_supports_fast(model).then(|| "priority".to_string())
}

pub(crate) fn resolve_codex_fast_service_tier_from_entries(
    provider: &str,
    model: &str,
    entries: Option<&[ModelCatalogEntry]>,
) -> Option<String> {
    if provider != crate::provider_ids::OPENAI_CODEX_PROVIDER {
        return None;
    }
    let Some(entries) = entries else {
        return codex_model_supports_fast(model).then(|| "priority".to_string());
    };
    let normalized = providers::normalize_codex_model(model);
    let Some(entry) = entries.iter().find(|entry| {
        entry.provider == crate::provider_ids::OPENAI_CODEX_PROVIDER
            && (entry.model == model
                || entry.model == normalized
                || providers::normalize_codex_model(&entry.model) == normalized)
    }) else {
        return codex_model_supports_fast(model).then(|| "priority".to_string());
    };
    resolve_codex_fast_service_tier(provider, model, entry)
}

pub(crate) fn resolve_codex_fast_service_tier_from_catalog_entries(
    provider: &str,
    model: &str,
    entries: &[ModelCatalogEntry],
) -> Option<String> {
    resolve_codex_fast_service_tier_from_entries(provider, model, Some(entries))
}

pub(crate) fn cached_codex_fast_service_tier(paths: &McPaths, model: &str) -> Option<String> {
    let cached = metadata_entries_for_provider(paths, crate::provider_ids::OPENAI_CODEX_PROVIDER);
    resolve_codex_fast_service_tier_from_entries(
        crate::provider_ids::OPENAI_CODEX_PROVIDER,
        model,
        cached.as_deref(),
    )
}

pub(crate) fn cached_codex_ultrafast_service_tier(paths: &McPaths, model: &str) -> Option<String> {
    let entries = metadata_entries_for_provider(paths, crate::provider_ids::OPENAI_CODEX_PROVIDER)?;
    let normalized = providers::normalize_codex_model(model);
    let entry = entries.iter().find(|entry| {
        entry.provider == crate::provider_ids::OPENAI_CODEX_PROVIDER
            && providers::normalize_codex_model(&entry.model) == normalized
    })?;
    entry
        .service_tiers
        .as_ref()?
        .iter()
        .find_map(|tier| (tier.id == "ultrafast").then(|| tier.id.clone()))
}

fn codex_model_supports_fast(model: &str) -> bool {
    let model = providers::normalize_codex_model(model);
    let Some((major, minor_and_variant)) = model
        .strip_prefix("gpt-")
        .and_then(|model| model.split_once('.'))
    else {
        return false;
    };
    let Some(major) = (!major.is_empty())
        .then(|| major.parse::<u64>().ok())
        .flatten()
    else {
        return false;
    };
    let minor_end = minor_and_variant
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(minor_and_variant.len());
    let minor_text = &minor_and_variant[..minor_end];
    let Some(minor) = (!minor_text.is_empty())
        .then(|| minor_text.parse::<u64>().ok())
        .flatten()
    else {
        return false;
    };
    let variant = &minor_and_variant[minor_end..];
    if !variant.is_empty() && !matches!(variant.as_bytes().first(), Some(b'.' | b'-' | b'_')) {
        return false;
    }
    major > 5 || (major == 5 && minor >= 4)
}

pub fn cached_model_context_window(paths: &McPaths, provider: &str, model: &str) -> Option<usize> {
    let cached = metadata_entries_for_provider(paths, provider)?;
    let context_window = cached
        .iter()
        .find(|entry| entry.provider == provider && entry.model == model)
        .and_then(|entry| entry.context_window)?;
    usize::try_from(context_window).ok()
}

pub fn cached_model_max_output_tokens(paths: &McPaths, provider: &str, model: &str) -> Option<u64> {
    let cached = metadata_entries_for_provider(paths, provider)?;
    cached
        .iter()
        .find(|entry| entry.provider == provider && entry.model == model)
        .and_then(|entry| entry.max_output_tokens)
}

fn normalize_switch_model_id(model_id: ModelId) -> Result<ModelId, ModelIdError> {
    if model_id.provider() == crate::provider_ids::OPENAI_CODEX_PROVIDER {
        let normalized = providers::normalize_codex_model(model_id.model());
        if normalized != model_id.model() {
            return ModelId::from_parts(model_id.provider(), normalized);
        }
    }
    Ok(model_id)
}

pub fn switch_model(
    paths: &McPaths,
    auth_state: &AuthState,
    model_id: &str,
) -> anyhow::Result<(String, String, Option<String>)> {
    let (model_id, catalog) = switch_model_internal(paths, auth_state, model_id)?;
    let notice = catalog.source.notice();
    persist_selected_model(paths, model_id.provider(), model_id.model())?;
    Ok((
        model_id.provider().to_string(),
        model_id.model().to_string(),
        notice,
    ))
}

pub(crate) fn resolve_model_with_fast_service_tier(
    paths: &McPaths,
    auth_state: &AuthState,
    model_id: &str,
) -> anyhow::Result<(String, String, Option<String>, Option<String>)> {
    resolve_model_with_settings(paths, auth_state, model_id, &read_settings(paths)?)
}

pub(crate) fn resolve_model_with_settings(
    paths: &McPaths,
    _auth_state: &AuthState,
    model_id: &str,
    settings: &crate::config::Settings,
) -> anyhow::Result<(String, String, Option<String>, Option<String>)> {
    let (model_id, catalog) = switch_model_with_settings(paths, model_id, settings)?;
    let service_tier = resolve_codex_fast_service_tier_from_catalog_entries(
        model_id.provider(),
        model_id.model(),
        &catalog.entries,
    );
    Ok((
        model_id.provider().to_string(),
        model_id.model().to_string(),
        catalog.source.notice(),
        service_tier,
    ))
}

fn switch_model_internal(
    paths: &McPaths,
    _auth_state: &AuthState,
    model_id: &str,
) -> anyhow::Result<(ModelId, CatalogLoadResult)> {
    switch_model_with_settings(paths, model_id, &read_settings(paths)?)
}

fn switch_model_with_settings(
    paths: &McPaths,
    model_id: &str,
    settings: &crate::config::Settings,
) -> anyhow::Result<(ModelId, CatalogLoadResult)> {
    let model_id = normalize_switch_model_id(ModelId::parse(model_id)?)?;
    crate::config::reject_retired_provider_selection(model_id.provider(), model_id.model())?;
    let normalized_model_id = model_id.to_string();
    if !crate::config::enabled_model_ids_from_settings(settings).contains(&normalized_model_id) {
        anyhow::bail!(
            "cannot select disabled model: {normalized_model_id}; enable it in /settings → Models"
        );
    }
    let catalog = if matches!(
        model_id.provider(),
        crate::provider_ids::CLAUDE_SUBSCRIPTION_PROVIDER
            | crate::provider_ids::ANTIGRAVITY_SUBSCRIPTION_PROVIDER
    ) {
        load_cached_catalog(read_catalog_cache(paths, model_id.provider()))
    } else {
        let auth = crate::auth::read_auth(paths)?;
        let target_credential = crate::auth::resolve_provider_credential(
            model_id.provider(),
            &auth,
            None,
            &settings.custom_providers,
        )?;
        if let Some(custom) = settings.custom_providers.get(model_id.provider())
            && target_credential.is_none()
        {
            let Some(env_var) = &custom.api_key_env_var else {
                anyhow::bail!(
                    "custom provider '{}' is configured for no-auth but is not ready",
                    model_id.provider()
                );
            };
            anyhow::bail!(
                "custom provider '{}' is configured but not ready; set {env_var} before selecting models",
                model_id.provider()
            );
        }
        let target_auth_state = AuthState::for_provider_with_custom(
            model_id.provider(),
            target_credential.as_ref(),
            &settings.custom_providers,
        );
        if model_id.provider() == crate::provider_ids::OPENAI_CODEX_PROVIDER {
            load_openai_codex_catalog(paths, &target_auth_state, CachePreference::CacheOnly)
                .map_err(|e| anyhow::anyhow!(e))?
        } else if model_id.provider() == crate::provider_ids::ANTHROPIC_PROVIDER {
            load_anthropic_catalog(paths, &target_auth_state, CachePreference::CacheOnly)
                .map_err(|e| anyhow::anyhow!(e))?
        } else if let Some(custom) = settings.custom_providers.get(model_id.provider()) {
            load_custom_provider_catalog(
                paths,
                model_id.provider(),
                custom,
                target_credential.as_ref(),
                CachePreference::CacheOnly,
            )
            .map_err(|e| anyhow::anyhow!(e))?
        } else {
            anyhow::bail!(
                "unsupported provider '{}'; configure it with /login custom-provider before selecting models",
                model_id.provider()
            );
        }
    };
    if !catalog
        .entries
        .iter()
        .any(|entry| entry.provider == model_id.provider() && entry.model == model_id.model())
    {
        anyhow::bail!(
            "model '{model_id}' is not available in the cached provider catalog; use /settings → Models → Refresh catalog"
        );
    }
    Ok((model_id, catalog))
}

pub fn model_usage() -> &'static str {
    "usage: /model <provider>/<model-name> (examples: /model openai-codex/<model-name>, /model anthropic/<model-name>, /model claude-subscription/<model-name>, /model antigravity-subscription/<model-name>, /model custom-local/<model-name>)"
}
