use crate::{
    config::{
        AuthState, CustomProviderConfig, McPaths, ProviderCredential, read_settings,
        set_selected_model,
    },
    persistence::atomic_write,
    providers::{self, AnthropicProvider, OpenAiCodexProvider, ReqwestHttpTransport},
    thinking::ThinkingLevel,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::{
    fmt, fs,
    path::PathBuf,
    sync::{Arc, OnceLock},
    thread,
    time::Duration as StdDuration,
};

const MODEL_CATALOG_CONNECT_TIMEOUT: StdDuration = StdDuration::from_secs(10);
const MODEL_CATALOG_REQUEST_TIMEOUT: StdDuration = StdDuration::from_secs(30);
// Version 5 adds custom-provider extra_models to cache fingerprints so provider-scoped
// catalog overrides cannot be hidden by stale discovered-only caches.
const CACHE_SCHEMA_VERSION: u32 = 5;
const CATALOG_TTL_HOURS: i64 = 24;
const MAX_CUSTOM_PROVIDER_CATALOG_WORKERS: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelId {
    provider: String,
    model: String,
}

impl ModelId {
    pub fn parse(input: &str) -> Result<Self, ModelIdError> {
        let (provider, model) = input.split_once('/').ok_or(ModelIdError::MissingSlash)?;
        Self::from_parts(provider, model)
    }

    pub fn from_parts(provider: &str, model: &str) -> Result<Self, ModelIdError> {
        if provider.is_empty() {
            return Err(ModelIdError::EmptyProvider);
        }
        if model.is_empty() {
            return Err(ModelIdError::EmptyModel);
        }
        Ok(Self {
            provider: provider.to_string(),
            model: model.to_string(),
        })
    }

    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub fn model(&self) -> &str {
        &self.model
    }
}

impl fmt::Display for ModelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.provider, self.model)
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ModelIdError {
    #[error("model id must use provider/model-name format")]
    MissingSlash,
    #[error("model id provider is empty")]
    EmptyProvider,
    #[error("model id model name is empty")]
    EmptyModel,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelCatalogEntry {
    pub provider: String,
    pub model: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_efforts: Option<Vec<ThinkingLevel>>,
    #[serde(default, rename = "supports_reasoning_effort", skip_serializing)]
    pub legacy_supports_reasoning_effort: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_cost: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_cost: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modalities: Option<Vec<String>>,
}

impl ModelCatalogEntry {
    pub fn new(provider: impl Into<String>, model: impl Into<String>) -> Self {
        let provider = provider.into();
        let model = model.into();
        let id = ModelId::from_parts(&provider, &model)
            .map(|id| id.to_string())
            .unwrap_or_else(|_| format!("{provider}/{model}"));
        Self {
            id,
            provider,
            model,
            display_name: None,
            description: None,
            context_window: None,
            max_context_window: None,
            max_output_tokens: None,
            reasoning_efforts: None,
            legacy_supports_reasoning_effort: None,
            input_cost: None,
            output_cost: None,
            modalities: None,
        }
    }

    pub fn new_codex(model: impl Into<String>) -> Self {
        Self::new(providers::OPENAI_CODEX_PROVIDER, model)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogForUi {
    pub entries: Vec<ModelCatalogEntry>,
    pub stale: bool,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
struct CatalogCacheFingerprint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    models_dev_provider: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    extra_models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedCatalog {
    schema_version: u32,
    provider: String,
    #[serde(default)]
    cache_fingerprint: CatalogCacheFingerprint,
    fetched_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    entries: Vec<ModelCatalogEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogSource {
    Live,
    FreshCache,
    StaleCache { diagnostic: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogLoadResult {
    pub entries: Vec<ModelCatalogEntry>,
    pub source: CatalogSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CachePreference {
    AllowStale,
}

#[derive(Debug, Default)]
struct ModelsDevLookup {
    attempted: bool,
    value: Option<serde_json::Value>,
}

impl ModelsDevLookup {
    #[cfg(test)]
    fn get_or_fetch(
        &mut self,
        fetch: impl FnOnce() -> anyhow::Result<serde_json::Value>,
    ) -> Option<&serde_json::Value> {
        if !self.attempted {
            self.attempted = true;
            self.value = fetch().ok();
        }
        self.value.as_ref()
    }
}

#[derive(Debug, Default)]
struct SharedModelsDevLookup {
    value: OnceLock<Option<serde_json::Value>>,
}

impl SharedModelsDevLookup {
    fn from_seeded(lookup: &ModelsDevLookup) -> Self {
        let shared = Self::default();
        if lookup.attempted {
            let _ = shared.value.set(lookup.value.clone());
        }
        shared
    }

    fn get(&self) -> Option<&serde_json::Value> {
        self.value
            .get_or_init(|| fetch_models_dev_catalog().ok())
            .as_ref()
    }
}

pub fn validate_openai_codex_active(auth_state: &AuthState) -> Result<(), String> {
    let provider = auth_state.provider();
    if provider != providers::OPENAI_CODEX_PROVIDER {
        return Err(format!(
            "/model requires active provider '{}'; current provider is '{provider}'",
            providers::OPENAI_CODEX_PROVIDER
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
    let mut models_dev = ModelsDevLookup::default();
    load_aggregated_catalog_with_models_dev(paths, preference, &mut models_dev)
}

pub(crate) fn resolve_claude_code_model_alias(model: &str) -> String {
    match model.strip_prefix("claude-code/").unwrap_or(model) {
        // Anthropic docs search verified these direct Messages model ids on 2026-06-16.
        "sonnet" => "claude-sonnet-4-5-20250929".to_string(),
        "opus" => "claude-opus-4-8".to_string(),
        "haiku" => "claude-haiku-4-5-20251001".to_string(),
        other => other.to_string(),
    }
}

pub(crate) fn claude_code_static_catalog() -> Vec<ModelCatalogEntry> {
    ["sonnet", "opus", "haiku"]
        .into_iter()
        .map(|model| {
            let mut entry = ModelCatalogEntry::new(providers::CLAUDE_CODE_PROVIDER, model);
            entry.display_name = Some(format!("Claude Code {model}"));
            let resolved = resolve_claude_code_model_alias(model);
            entry.description = Some(format!(
                "Claude Code direct Anthropic Messages alias; sends model id {resolved}. OAuth uses Claude Code subscription credentials; API-key fallback bills Anthropic API credits"
            ));
            entry
        })
        .collect()
}

fn load_aggregated_catalog_with_models_dev(
    paths: &McPaths,
    preference: CachePreference,
    models_dev: &mut ModelsDevLookup,
) -> AggregatedCatalogForUi {
    let mut entries = Vec::new();
    let mut notices = Vec::new();
    let mut stale = false;
    entries.extend(claude_code_static_catalog());
    let settings = match read_settings(paths) {
        Ok(settings) => settings,
        Err(error) => {
            notices.push(format!(
                "settings.json could not be read; custom providers are unavailable until settings are fixed: {error}"
            ));
            Default::default()
        }
    };
    let auth = match crate::config::read_auth(paths) {
        Ok(auth) => auth,
        Err(error) => {
            notices.push(format!(
                "auth.json could not be read; openai-codex model discovery is unavailable until auth is fixed: {error}"
            ));
            Default::default()
        }
    };
    let credential = crate::config::resolve_provider_credential(
        providers::OPENAI_CODEX_PROVIDER,
        &auth,
        None,
        &settings.custom_providers,
    )
    .ok()
    .flatten();
    let openai_state =
        AuthState::for_provider(providers::OPENAI_CODEX_PROVIDER, credential.as_ref());
    let anthropic_credential = crate::config::resolve_provider_credential(
        providers::ANTHROPIC_PROVIDER,
        &auth,
        None,
        &settings.custom_providers,
    )
    .ok()
    .flatten();
    let anthropic_state =
        AuthState::for_provider(providers::ANTHROPIC_PROVIDER, anthropic_credential.as_ref());
    let shared_models_dev = Arc::new(SharedModelsDevLookup::from_seeded(models_dev));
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
                if let CatalogSource::StaleCache { diagnostic } = result.source {
                    stale = true;
                    notices.push(diagnostic);
                }
            }
            Err(error) => notices.push(error),
        }
    }
    AggregatedCatalogForUi {
        entries,
        notices,
        stale,
    }
}

fn custom_provider_catalog_api_key(
    provider: &str,
    credential: Option<&ProviderCredential>,
) -> Result<Option<String>, String> {
    match credential {
        Some(ProviderCredential::ApiKey { key }) => Ok(Some(key.clone())),
        Some(ProviderCredential::NoAuth) => Ok(None),
        Some(ProviderCredential::OAuth { .. }) => Err(format!(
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
    if let Some(cached) = read_custom_provider_catalog_cache(paths, provider, custom)
        && cached.expires_at > Utc::now()
    {
        return Ok(CatalogLoadResult {
            entries: cached.entries,
            source: CatalogSource::FreshCache,
        });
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
    .map(|items| match models_dev {
        Some(lookup) => match lookup.get() {
            Some(value) => {
                enrich_custom_provider_catalog_with_models_dev_value(items, provider, custom, value)
            }
            None => items,
        },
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
        Ok(entries) => Ok(CatalogLoadResult {
            entries,
            source: CatalogSource::Live,
        }),
        Err(error) => {
            if preference == CachePreference::AllowStale
                && let Some(cached) = read_custom_provider_catalog_cache(paths, provider, custom)
            {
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
    if let Some(cached) = read_catalog_cache(paths, providers::OPENAI_CODEX_PROVIDER)
        && cached.expires_at > Utc::now()
    {
        return Ok(CatalogLoadResult {
            entries: cached.entries,
            source: CatalogSource::FreshCache,
        });
    }

    let live_result = crate::login::refreshed_auth_state(paths, auth_state)
        .map_err(|error| format!("credential refresh failed: {error}"))
        .and_then(|refreshed_auth_state| {
            fetch_live_openai_codex_catalog_with_models_dev(&refreshed_auth_state, models_dev)
        })
        .and_then(|entries| {
            write_catalog_cache(paths, providers::OPENAI_CODEX_PROVIDER, &entries).map_err(
                |error| format!("openai-codex model catalog cache write failed: {error}"),
            )?;
            Ok(entries)
        });

    match live_result {
        Ok(entries) => Ok(CatalogLoadResult {
            entries,
            source: CatalogSource::Live,
        }),
        Err(error) => {
            if preference == CachePreference::AllowStale
                && let Some(cached) = read_catalog_cache(paths, providers::OPENAI_CODEX_PROVIDER)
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
                "openai-codex model discovery unavailable: {error}; run /login openai-codex and retry /model when network access is available"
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
    if provider != providers::OPENAI_CODEX_PROVIDER {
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
        .map(|entries| match models_dev {
            Some(lookup) => match lookup.get() {
                Some(value) => enrich_with_models_dev_namespace(entries, value, "openai"),
                None => entries,
            },
            None => enrich_with_models_dev(entries),
        })
}

pub fn load_anthropic_catalog(
    paths: &McPaths,
    auth_state: &AuthState,
    preference: CachePreference,
) -> Result<CatalogLoadResult, String> {
    if let Some(cached) = read_catalog_cache(paths, providers::ANTHROPIC_PROVIDER)
        && cached.expires_at > Utc::now()
    {
        return Ok(CatalogLoadResult {
            entries: cached.entries,
            source: CatalogSource::FreshCache,
        });
    }

    let live_result = fetch_live_anthropic_catalog(auth_state).and_then(|entries| {
        write_catalog_cache(paths, providers::ANTHROPIC_PROVIDER, &entries)
            .map_err(|error| format!("anthropic model catalog cache write failed: {error}"))?;
        Ok(entries)
    });

    match live_result {
        Ok(entries) => Ok(CatalogLoadResult {
            entries,
            source: CatalogSource::Live,
        }),
        Err(error) => {
            if preference == CachePreference::AllowStale
                && let Some(cached) = read_catalog_cache(paths, providers::ANTHROPIC_PROVIDER)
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
                "anthropic model discovery unavailable: {error}; set ANTHROPIC_API_KEY and retry /model when network access is available"
            ))
        }
    }
}

fn fetch_live_anthropic_catalog(auth_state: &AuthState) -> Result<Vec<ModelCatalogEntry>, String> {
    let AuthState::Ready {
        provider,
        credential,
    } = auth_state
    else {
        return Err("provider auth is not configured".to_string());
    };
    if provider != providers::ANTHROPIC_PROVIDER {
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
    .map_err(|error| error.to_string())
}

fn fetch_models_dev_catalog() -> anyhow::Result<serde_json::Value> {
    fetch_models_dev_catalog_with_timeouts(
        "https://models.dev/api.json",
        MODEL_CATALOG_CONNECT_TIMEOUT,
        MODEL_CATALOG_REQUEST_TIMEOUT,
    )
}

fn fetch_models_dev_catalog_with_timeouts(
    url: &str,
    connect_timeout: StdDuration,
    request_timeout: StdDuration,
) -> anyhow::Result<serde_json::Value> {
    let response = reqwest::blocking::Client::builder()
        .connect_timeout(connect_timeout)
        .timeout(request_timeout)
        .build()?
        .get(url)
        .header("accept", "application/json")
        .header(
            "user-agent",
            format!("magi-code/{}", env!("CARGO_PKG_VERSION")),
        )
        .send()?;
    Ok(response.json::<serde_json::Value>()?)
}

fn enrich_with_models_dev(entries: Vec<ModelCatalogEntry>) -> Vec<ModelCatalogEntry> {
    let Ok(value) = fetch_models_dev_catalog() else {
        return entries;
    };
    enrich_with_models_dev_namespace(entries, &value, "openai")
}

fn enrich_custom_provider_catalog(
    entries: Vec<ModelCatalogEntry>,
    provider: &str,
    custom: &CustomProviderConfig,
) -> Vec<ModelCatalogEntry> {
    let Ok(value) = fetch_models_dev_catalog() else {
        return entries;
    };
    enrich_custom_provider_catalog_with_models_dev_value(entries, provider, custom, &value)
}

fn enrich_custom_provider_catalog_with_models_dev_value(
    entries: Vec<ModelCatalogEntry>,
    provider: &str,
    custom: &CustomProviderConfig,
    value: &serde_json::Value,
) -> Vec<ModelCatalogEntry> {
    let namespace = effective_custom_provider_models_dev_namespace(provider, custom);
    enrich_with_models_dev_namespace(entries, value, namespace)
}

fn effective_custom_provider_models_dev_namespace<'a>(
    provider: &'a str,
    custom: &'a CustomProviderConfig,
) -> &'a str {
    custom.models_dev_provider.as_deref().unwrap_or(provider)
}

fn merge_custom_provider_extra_models(
    mut entries: Vec<ModelCatalogEntry>,
    provider: &str,
    extra_models: &[String],
) -> Result<Vec<ModelCatalogEntry>, String> {
    for model in extra_models {
        if !entries
            .iter()
            .any(|entry| entry.provider == provider && entry.model == *model)
        {
            entries.push(ModelCatalogEntry::new(provider, model));
        }
    }
    Ok(entries)
}

fn enrich_with_models_dev_namespace(
    mut entries: Vec<ModelCatalogEntry>,
    value: &serde_json::Value,
    namespace: &str,
) -> Vec<ModelCatalogEntry> {
    for entry in &mut entries {
        let Some(model) = value
            .get(namespace)
            .and_then(|provider| provider.get("models"))
            .and_then(|models| models.get(&entry.model))
        else {
            continue;
        };
        entry.description = entry.description.take().or_else(|| {
            model
                .get("description")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        });
        if let Some(limit) = model.get("limit") {
            entry.context_window = entry.context_window.or_else(|| {
                limit
                    .get("context")
                    .or_else(|| limit.get("input"))
                    .and_then(serde_json::Value::as_u64)
            });
            entry.max_output_tokens = entry
                .max_output_tokens
                .or_else(|| limit.get("output").and_then(serde_json::Value::as_u64));
        }
        if let Some(efforts) = explicit_reasoning_efforts(model) {
            entry.reasoning_efforts = entry.reasoning_efforts.take().or(Some(efforts));
        }
        if let Some(cost) = model.get("cost") {
            entry.input_cost = entry
                .input_cost
                .take()
                .or_else(|| cost.get("input").map(|v| v.to_string()));
            entry.output_cost = entry
                .output_cost
                .take()
                .or_else(|| cost.get("output").map(|v| v.to_string()));
        }
        entry.modalities = entry.modalities.take().or_else(|| {
            model
                .get("modalities")
                .and_then(serde_json::Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
        });
    }
    entries
}

fn explicit_reasoning_efforts(model: &serde_json::Value) -> Option<Vec<ThinkingLevel>> {
    if let Some(efforts) = model
        .pointer("/reasoning/efforts")
        .and_then(serde_json::Value::as_array)
    {
        let levels = efforts
            .iter()
            .filter_map(serde_json::Value::as_str)
            .filter_map(|level| level.parse::<ThinkingLevel>().ok())
            .collect::<Vec<_>>();
        let normalized = crate::thinking::normalize_thinking_levels(&levels);
        return (normalized != crate::thinking::default_thinking_levels()).then_some(normalized);
    }
    if model
        .pointer("/reasoning/effort")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
        || model
            .get("reasoning")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    {
        return Some(ThinkingLevel::GENERIC_EXPLICIT.to_vec());
    }
    None
}

pub fn persist_selected_model(paths: &McPaths, provider: &str, model: &str) -> anyhow::Result<()> {
    set_selected_model(paths, provider, model)
}

pub fn cached_model_context_window(paths: &McPaths, provider: &str, model: &str) -> Option<usize> {
    let cached = read_catalog_cache_for_configured_provider(paths, provider)?;
    let context_window = cached
        .entries
        .iter()
        .find(|entry| entry.provider == provider && entry.model == model)
        .and_then(|entry| entry.context_window)?;
    usize::try_from(context_window).ok()
}

pub(crate) fn cached_model_thinking_levels(
    paths: &McPaths,
    provider: &str,
    model: &str,
) -> Option<Vec<ThinkingLevel>> {
    let cached = read_catalog_cache_for_configured_provider(paths, provider)?;
    cached
        .entries
        .iter()
        .find(|entry| entry.provider == provider && entry.model == model)
        .and_then(|entry| {
            entry.reasoning_efforts.clone().or_else(|| {
                entry
                    .legacy_supports_reasoning_effort
                    .filter(|supported| *supported)
                    .map(|_| ThinkingLevel::GENERIC_EXPLICIT.to_vec())
            })
        })
}

pub fn switch_model(
    paths: &McPaths,
    _auth_state: &AuthState,
    model_id: &str,
) -> anyhow::Result<(String, String, Option<String>)> {
    let model_id = ModelId::parse(model_id)?;
    let settings = read_settings(paths)?;
    let auth = crate::config::read_auth(paths)?;
    let target_credential = crate::config::resolve_provider_credential(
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
    let catalog = if model_id.provider() == providers::CLAUDE_CODE_PROVIDER {
        CatalogLoadResult {
            entries: claude_code_static_catalog(),
            source: CatalogSource::FreshCache,
        }
    } else if model_id.provider() == providers::OPENAI_CODEX_PROVIDER {
        load_openai_codex_catalog(paths, &target_auth_state, CachePreference::AllowStale)
            .map_err(|e| anyhow::anyhow!(e))?
    } else if model_id.provider() == providers::ANTHROPIC_PROVIDER {
        load_anthropic_catalog(paths, &target_auth_state, CachePreference::AllowStale)
            .map_err(|e| anyhow::anyhow!(e))?
    } else if let Some(custom) = settings.custom_providers.get(model_id.provider()) {
        load_custom_provider_catalog(
            paths,
            model_id.provider(),
            custom,
            target_credential.as_ref(),
            CachePreference::AllowStale,
        )
        .map_err(|e| anyhow::anyhow!(e))?
    } else {
        anyhow::bail!(
            "unsupported provider '{}'; configure it with /login custom-provider before selecting models",
            model_id.provider()
        );
    };
    if !catalog
        .entries
        .iter()
        .any(|entry| entry.provider == model_id.provider() && entry.model == model_id.model())
    {
        anyhow::bail!("model '{model_id}' is not available in the discovered provider catalog");
    }
    persist_selected_model(paths, model_id.provider(), model_id.model())?;
    let notice = match catalog.source {
        CatalogSource::StaleCache { diagnostic } => Some(diagnostic),
        CatalogSource::Live => Some("model catalog refreshed".to_string()),
        CatalogSource::FreshCache => None,
    };
    Ok((
        model_id.provider().to_string(),
        model_id.model().to_string(),
        notice,
    ))
}

pub fn model_usage() -> &'static str {
    "usage: /model <provider>/<model-name> (examples: /model openai-codex/<model-name>, /model anthropic/<model-name>, /model claude-code/sonnet, /model custom-local/<model-name>)"
}

pub fn catalog_cache_path(paths: &McPaths, provider: &str) -> Option<PathBuf> {
    if provider
        .chars()
        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
    {
        Some(
            paths
                .cache
                .join("model-catalog")
                .join(format!("{provider}.json")),
        )
    } else {
        None
    }
}

fn read_catalog_cache(paths: &McPaths, provider: &str) -> Option<CachedCatalog> {
    read_catalog_cache_with_fingerprint(paths, provider, &CatalogCacheFingerprint::default())
}

fn read_custom_provider_catalog_cache(
    paths: &McPaths,
    provider: &str,
    custom: &CustomProviderConfig,
) -> Option<CachedCatalog> {
    let fingerprint = custom_provider_catalog_cache_fingerprint(provider, custom).ok()?;
    read_catalog_cache_with_fingerprint(paths, provider, &fingerprint)
}

fn read_catalog_cache_for_configured_provider(
    paths: &McPaths,
    provider: &str,
) -> Option<CachedCatalog> {
    if provider == providers::OPENAI_CODEX_PROVIDER || provider == providers::ANTHROPIC_PROVIDER {
        return read_catalog_cache(paths, provider);
    }
    let settings = read_settings(paths).ok()?;
    let custom = settings.custom_providers.get(provider)?;
    read_custom_provider_catalog_cache(paths, provider, custom)
}

fn read_catalog_cache_with_fingerprint(
    paths: &McPaths,
    provider: &str,
    expected_fingerprint: &CatalogCacheFingerprint,
) -> Option<CachedCatalog> {
    let path = catalog_cache_path(paths, provider)?;
    let text = fs::read_to_string(path).ok()?;
    let cache: CachedCatalog = serde_json::from_str(&text).ok()?;
    if cache.schema_version != CACHE_SCHEMA_VERSION
        || cache.provider != provider
        || cache.cache_fingerprint != *expected_fingerprint
        || cache.entries.is_empty()
    {
        return None;
    }
    if cache.entries.iter().any(|entry| {
        entry.provider != provider
            || ModelId::from_parts(provider, &entry.model)
                .map(|model_id| entry.id != model_id.to_string())
                .unwrap_or(true)
    }) {
        return None;
    }
    Some(cache)
}

fn custom_provider_catalog_cache_fingerprint(
    provider: &str,
    custom: &CustomProviderConfig,
) -> anyhow::Result<CatalogCacheFingerprint> {
    Ok(CatalogCacheFingerprint {
        models_dev_provider: Some(
            effective_custom_provider_models_dev_namespace(provider, custom).to_string(),
        ),
        extra_models: crate::config::normalized_extra_models(&custom.extra_models)?,
    })
}

pub fn write_catalog_cache(
    paths: &McPaths,
    provider: &str,
    entries: &[ModelCatalogEntry],
) -> anyhow::Result<()> {
    write_catalog_cache_with_fingerprint(
        paths,
        provider,
        &CatalogCacheFingerprint::default(),
        entries,
    )
}

#[cfg(test)]
pub(crate) fn write_catalog_cache_for_configured_provider(
    paths: &McPaths,
    provider: &str,
    entries: &[ModelCatalogEntry],
) -> anyhow::Result<()> {
    if provider == providers::OPENAI_CODEX_PROVIDER {
        return write_catalog_cache(paths, provider, entries);
    }
    let settings = read_settings(paths)?;
    let Some(custom) = settings.custom_providers.get(provider) else {
        return write_catalog_cache(paths, provider, entries);
    };
    write_custom_provider_catalog_cache(paths, provider, custom, entries)
}

fn write_custom_provider_catalog_cache(
    paths: &McPaths,
    provider: &str,
    custom: &CustomProviderConfig,
    entries: &[ModelCatalogEntry],
) -> anyhow::Result<()> {
    let fingerprint = custom_provider_catalog_cache_fingerprint(provider, custom)?;
    write_catalog_cache_with_fingerprint(paths, provider, &fingerprint, entries)
}

fn write_catalog_cache_with_fingerprint(
    paths: &McPaths,
    provider: &str,
    cache_fingerprint: &CatalogCacheFingerprint,
    entries: &[ModelCatalogEntry],
) -> anyhow::Result<()> {
    let path = catalog_cache_path(paths, provider)
        .ok_or_else(|| anyhow::anyhow!("invalid model catalog provider cache name"))?;
    let now = Utc::now();
    let cache = CachedCatalog {
        schema_version: CACHE_SCHEMA_VERSION,
        provider: provider.to_string(),
        cache_fingerprint: cache_fingerprint.clone(),
        fetched_at: now,
        expires_at: now + Duration::hours(CATALOG_TTL_HOURS),
        entries: entries.to_vec(),
    };
    atomic_write(&path, serde_json::to_string_pretty(&cache)?.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AuthState;
    use std::sync::Arc;
    use tempfile::TempDir;

    #[test]
    fn aggregated_catalog_includes_claude_code_static_models() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));

        let catalog = load_aggregated_catalog(&paths, CachePreference::AllowStale);
        let ids = catalog
            .entries
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>();

        assert!(ids.contains(&"claude-code/sonnet"));
        assert!(ids.contains(&"claude-code/opus"));
        assert!(ids.contains(&"claude-code/haiku"));
    }

    #[test]
    fn switch_model_accepts_claude_code_static_model() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let auth = AuthState::Missing {
            provider: providers::OPENAI_CODEX_PROVIDER.to_string(),
        };

        let (_provider, model, notice) = switch_model(&paths, &auth, "claude-code/sonnet").unwrap();

        assert_eq!(model, "sonnet");
        assert!(notice.is_none());
        let saved = crate::config::read_settings(&paths).unwrap();
        assert_eq!(
            saved.selected_model.provider.as_deref(),
            Some(providers::CLAUDE_CODE_PROVIDER)
        );
        assert_eq!(saved.selected_model.model.as_deref(), Some("sonnet"));
    }

    #[test]
    fn claude_code_model_aliases_resolve_to_real_anthropic_model_ids() {
        assert_eq!(
            resolve_claude_code_model_alias("sonnet"),
            "claude-sonnet-4-5-20250929"
        );
        assert_eq!(resolve_claude_code_model_alias("opus"), "claude-opus-4-8");
        assert_eq!(
            resolve_claude_code_model_alias("haiku"),
            "claude-haiku-4-5-20251001"
        );
        assert_eq!(
            resolve_claude_code_model_alias("claude-code/sonnet"),
            "claude-sonnet-4-5-20250929"
        );
        assert_eq!(
            resolve_claude_code_model_alias("custom-model"),
            "custom-model"
        );
    }

    #[test]
    fn model_usage_mentions_claude_code() {
        assert!(model_usage().contains("claude-code/sonnet"));
    }

    #[test]
    fn model_catalog_parses_exact_reasoning_efforts_in_canonical_order() {
        let model =
            serde_json::json!({"reasoning": {"efforts": ["max", "unknown", "high", "high"]}});
        assert_eq!(
            explicit_reasoning_efforts(&model),
            Some(vec![
                crate::thinking::ThinkingLevel::Default,
                crate::thinking::ThinkingLevel::High,
                crate::thinking::ThinkingLevel::Max,
            ])
        );
        let model = serde_json::json!({"reasoning": {"efforts": ["medium", "low", "high"]}});
        assert_eq!(
            explicit_reasoning_efforts(&model),
            Some(crate::thinking::ThinkingLevel::GENERIC_EXPLICIT.to_vec())
        );
        let model = serde_json::json!({"reasoning": {"efforts": ["unknown"]}});
        assert_eq!(explicit_reasoning_efforts(&model), None);
    }

    #[test]
    fn model_catalog_legacy_reasoning_booleans_preserve_generic_levels() {
        for model in [
            serde_json::json!({"reasoning": {"effort": true}}),
            serde_json::json!({"reasoning": true}),
        ] {
            assert_eq!(
                explicit_reasoning_efforts(&model),
                Some(crate::thinking::ThinkingLevel::GENERIC_EXPLICIT.to_vec())
            );
        }
    }

    #[test]
    fn aggregated_catalog_reports_settings_and_auth_read_failures() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(&paths.settings_file, "not json").unwrap();
        fs::write(&paths.auth_file, "not json").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = fs::metadata(&paths.auth_file).unwrap().permissions();
            permissions.set_mode(0o600);
            fs::set_permissions(&paths.auth_file, permissions).unwrap();
        }

        let catalog = load_aggregated_catalog(&paths, CachePreference::AllowStale);

        assert!(
            catalog
                .entries
                .iter()
                .any(|entry| entry.id == "claude-code/sonnet")
        );
        assert!(
            catalog
                .notices
                .iter()
                .any(|notice| notice.contains("settings.json could not be read"))
        );
        assert!(
            catalog
                .notices
                .iter()
                .any(|notice| notice.contains("auth.json could not be read"))
        );
        let notices = catalog.notices.join("\n");
        assert!(!notices.contains("sk-"));
        assert!(!notices.contains("access_token"));
    }

    #[test]
    fn aggregated_catalog_reuses_seeded_models_dev_lookup_across_custom_providers() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let (provider_a_url, provider_a_handle) = spawn_model_catalog_server("shared-model");
        let (provider_b_url, provider_b_handle) = spawn_model_catalog_server("shared-model");
        crate::config::write_settings(
            &paths,
            &crate::config::Settings {
                custom_providers: std::collections::BTreeMap::from([
                    (
                        "provider-a".to_string(),
                        CustomProviderConfig {
                            label: "Provider A".to_string(),
                            base_url: provider_a_url,
                            api_key_env_var: None,
                            models_dev_provider: Some("provider-a-meta".to_string()),
                            use_responses_endpoint: false,
                            extra_models: Vec::new(),
                        },
                    ),
                    (
                        "provider-b".to_string(),
                        CustomProviderConfig {
                            label: "Provider B".to_string(),
                            base_url: provider_b_url,
                            api_key_env_var: None,
                            models_dev_provider: Some("provider-b-meta".to_string()),
                            use_responses_endpoint: false,
                            extra_models: Vec::new(),
                        },
                    ),
                ]),
                ..Default::default()
            },
        )
        .unwrap();
        let mut models_dev = ModelsDevLookup {
            attempted: true,
            value: Some(serde_json::json!({
                "provider-a-meta": {"models": {"shared-model": {"description": "provider a metadata", "limit": {"context": 111_u64}}}},
                "provider-b-meta": {"models": {"shared-model": {"description": "provider b metadata", "limit": {"context": 222_u64}}}}
            })),
        };

        let catalog = load_aggregated_catalog_with_models_dev(
            &paths,
            CachePreference::AllowStale,
            &mut models_dev,
        );
        provider_a_handle.join().unwrap();
        provider_b_handle.join().unwrap();

        assert!(
            catalog
                .entries
                .iter()
                .any(|entry| entry.id == "claude-code/sonnet")
        );
        assert_eq!(
            catalog
                .entries
                .iter()
                .filter(|entry| entry.provider == "provider-a" || entry.provider == "provider-b")
                .count(),
            2,
            "notices={:?}",
            catalog.notices
        );
        let provider_a = catalog
            .entries
            .iter()
            .find(|entry| entry.provider == "provider-a")
            .unwrap();
        let provider_b = catalog
            .entries
            .iter()
            .find(|entry| entry.provider == "provider-b")
            .unwrap();
        assert_eq!(
            provider_a.description.as_deref(),
            Some("provider a metadata")
        );
        assert_eq!(provider_a.context_window, Some(111));
        assert_eq!(
            provider_b.description.as_deref(),
            Some("provider b metadata")
        );
        assert_eq!(provider_b.context_window, Some(222));
    }

    #[test]
    fn aggregated_catalog_loads_custom_providers_in_parallel() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let (seen_tx, seen_rx) = std::sync::mpsc::channel();
        let (provider_a_url, provider_a_handle) = spawn_delayed_model_catalog_server(
            Some("parallel-a"),
            200,
            std::time::Duration::from_millis(300),
            Some(seen_tx.clone()),
        );
        let (provider_b_url, provider_b_handle) = spawn_delayed_model_catalog_server(
            Some("parallel-b"),
            200,
            std::time::Duration::from_millis(300),
            Some(seen_tx),
        );
        crate::config::write_settings(
            &paths,
            &crate::config::Settings {
                custom_providers: std::collections::BTreeMap::from([
                    (
                        "provider-a".to_string(),
                        CustomProviderConfig {
                            label: "Provider A".to_string(),
                            base_url: provider_a_url,
                            api_key_env_var: None,
                            models_dev_provider: Some("provider-a-meta".to_string()),
                            use_responses_endpoint: false,
                            extra_models: Vec::new(),
                        },
                    ),
                    (
                        "provider-b".to_string(),
                        CustomProviderConfig {
                            label: "Provider B".to_string(),
                            base_url: provider_b_url,
                            api_key_env_var: None,
                            models_dev_provider: Some("provider-b-meta".to_string()),
                            use_responses_endpoint: false,
                            extra_models: Vec::new(),
                        },
                    ),
                ]),
                ..Default::default()
            },
        )
        .unwrap();
        let mut models_dev = ModelsDevLookup {
            attempted: true,
            value: Some(serde_json::json!({})),
        };

        let started = std::time::Instant::now();
        let catalog = load_aggregated_catalog_with_models_dev(
            &paths,
            CachePreference::AllowStale,
            &mut models_dev,
        );
        let elapsed = started.elapsed();
        provider_a_handle.join().unwrap();
        provider_b_handle.join().unwrap();
        let first_seen = seen_rx.recv().unwrap();
        let second_seen = seen_rx.recv().unwrap();

        assert!(
            elapsed < std::time::Duration::from_millis(550),
            "catalog discovery was not parallel enough: elapsed={elapsed:?}, notices={:?}",
            catalog.notices
        );
        assert!(
            second_seen.duration_since(first_seen) < std::time::Duration::from_millis(200),
            "provider requests did not overlap: first={first_seen:?}, second={second_seen:?}"
        );
        for id in ["provider-a/parallel-a", "provider-b/parallel-b"] {
            assert!(
                catalog.entries.iter().any(|entry| entry.id == id),
                "missing {id}; notices={:?}",
                catalog.notices
            );
        }
    }

    #[test]
    fn aggregated_catalog_bounds_custom_provider_worker_concurrency() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let active = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let peak = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut providers = std::collections::BTreeMap::new();
        let mut handles = Vec::new();

        for index in 0..(MAX_CUSTOM_PROVIDER_CATALOG_WORKERS + 3) {
            let provider = format!("provider-{index}");
            let model = format!("bounded-{index}");
            let (url, handle) = spawn_counted_model_catalog_server(
                &model,
                std::time::Duration::from_millis(100),
                Arc::clone(&active),
                Arc::clone(&peak),
            );
            handles.push(handle);
            providers.insert(
                provider,
                CustomProviderConfig {
                    label: format!("Provider {index}"),
                    base_url: url,
                    api_key_env_var: None,
                    models_dev_provider: None,
                    use_responses_endpoint: false,
                    extra_models: Vec::new(),
                },
            );
        }
        crate::config::write_settings(
            &paths,
            &crate::config::Settings {
                custom_providers: providers,
                ..Default::default()
            },
        )
        .unwrap();
        let mut models_dev = ModelsDevLookup {
            attempted: true,
            value: Some(serde_json::json!({})),
        };

        let catalog = load_aggregated_catalog_with_models_dev(
            &paths,
            CachePreference::AllowStale,
            &mut models_dev,
        );
        for handle in handles {
            handle.join().unwrap();
        }

        assert!(
            peak.load(std::sync::atomic::Ordering::SeqCst) <= MAX_CUSTOM_PROVIDER_CATALOG_WORKERS,
            "peak custom provider requests exceeded cap; notices={:?}",
            catalog.notices
        );
        for index in 0..(MAX_CUSTOM_PROVIDER_CATALOG_WORKERS + 3) {
            let id = format!("provider-{index}/bounded-{index}");
            assert!(
                catalog.entries.iter().any(|entry| entry.id == id),
                "missing {id}; notices={:?}",
                catalog.notices
            );
        }
    }

    #[test]
    fn aggregated_catalog_preserves_order_with_mixed_custom_success_and_failure() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let (provider_a_url, provider_a_handle) = spawn_delayed_model_catalog_server(
            Some("success-a"),
            200,
            std::time::Duration::from_millis(50),
            None,
        );
        let (provider_b_url, provider_b_handle) = spawn_delayed_model_catalog_server(
            None,
            500,
            std::time::Duration::from_millis(50),
            None,
        );
        crate::config::write_settings(
            &paths,
            &crate::config::Settings {
                custom_providers: std::collections::BTreeMap::from([
                    (
                        "provider-a".to_string(),
                        CustomProviderConfig {
                            label: "Provider A".to_string(),
                            base_url: provider_a_url,
                            api_key_env_var: None,
                            models_dev_provider: None,
                            use_responses_endpoint: false,
                            extra_models: Vec::new(),
                        },
                    ),
                    (
                        "provider-b".to_string(),
                        CustomProviderConfig {
                            label: "Provider B".to_string(),
                            base_url: provider_b_url,
                            api_key_env_var: None,
                            models_dev_provider: None,
                            use_responses_endpoint: false,
                            extra_models: Vec::new(),
                        },
                    ),
                ]),
                ..Default::default()
            },
        )
        .unwrap();
        let mut models_dev = ModelsDevLookup {
            attempted: true,
            value: Some(serde_json::json!({})),
        };

        let catalog = load_aggregated_catalog_with_models_dev(
            &paths,
            CachePreference::AllowStale,
            &mut models_dev,
        );
        provider_a_handle.join().unwrap();
        provider_b_handle.join().unwrap();
        let ids = catalog
            .entries
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>();

        assert_eq!(
            &ids[..4],
            [
                "claude-code/sonnet",
                "claude-code/opus",
                "claude-code/haiku",
                "provider-a/success-a"
            ]
        );
        assert!(catalog.notices.iter().any(|notice| {
            notice.contains("provider-b model discovery unavailable") && notice.contains("500")
        }));
        assert!(!ids.iter().any(|id| id.starts_with("provider-b/")));
    }

    fn spawn_model_catalog_server(model: &str) -> (String, std::thread::JoinHandle<()>) {
        spawn_delayed_model_catalog_server(Some(model), 200, std::time::Duration::ZERO, None)
    }

    fn spawn_delayed_model_catalog_server(
        model: Option<&str>,
        status: u16,
        delay: std::time::Duration,
        seen: Option<std::sync::mpsc::Sender<std::time::Instant>>,
    ) -> (String, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let model = model.map(str::to_string);
        let handle = std::thread::spawn(move || {
            use std::io::{Read, Write};

            listener.set_nonblocking(true).unwrap();
            let started = std::time::Instant::now();
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(accepted) => break accepted,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        if started.elapsed() > std::time::Duration::from_secs(5) {
                            return;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    Err(error) => panic!("model catalog server accept failed: {error}"),
                }
            };
            let mut request = [0_u8; 1024];
            let _ = stream.read(&mut request);
            if let Some(seen) = seen {
                let _ = seen.send(std::time::Instant::now());
            }
            std::thread::sleep(delay);
            let body = match model {
                Some(model) if (200..300).contains(&status) => {
                    serde_json::json!({"data": [{"id": model}]}).to_string()
                }
                _ => serde_json::json!({"error": "catalog unavailable"}).to_string(),
            };
            write!(
                stream,
                "HTTP/1.1 {status} OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        (format!("http://{address}/v1"), handle)
    }

    fn spawn_counted_model_catalog_server(
        model: &str,
        delay: std::time::Duration,
        active: Arc<std::sync::atomic::AtomicUsize>,
        peak: Arc<std::sync::atomic::AtomicUsize>,
    ) -> (String, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let model = model.to_string();
        let handle = std::thread::spawn(move || {
            use std::io::{Read, Write};

            let (mut stream, _) = listener.accept().unwrap();
            let current = active.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            peak.fetch_max(current, std::sync::atomic::Ordering::SeqCst);
            let mut request = [0_u8; 1024];
            let _ = stream.read(&mut request);
            std::thread::sleep(delay);
            active.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            let body = serde_json::json!({"data": [{"id": model}]}).to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        (format!("http://{address}/v1"), handle)
    }

    #[test]
    fn models_dev_fetch_uses_observable_request_timeout() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let _accepted = listener.accept();
            std::thread::sleep(std::time::Duration::from_secs(2));
        });
        let started = std::time::Instant::now();
        let error = fetch_models_dev_catalog_with_timeouts(
            &format!("http://{address}/api.json"),
            std::time::Duration::from_millis(100),
            std::time::Duration::from_millis(100),
        )
        .unwrap_err()
        .to_string();

        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        assert!(error.contains("sending request"), "{error}");
        handle.join().unwrap();
    }

    #[test]
    fn models_dev_lookup_fetches_at_most_once_per_instance() {
        let calls = std::cell::Cell::new(0);
        let mut lookup = ModelsDevLookup::default();

        let first = lookup
            .get_or_fetch(|| {
                calls.set(calls.get() + 1);
                Ok(serde_json::json!({"openai": {"models": {}}}))
            })
            .is_some();
        let second = lookup
            .get_or_fetch(|| panic!("models.dev fetch repeated after success"))
            .is_some();

        assert!(first);
        assert!(second);
        assert_eq!(calls.get(), 1);

        let failed_calls = std::cell::Cell::new(0);
        let mut failed_lookup = ModelsDevLookup::default();
        assert!(
            failed_lookup
                .get_or_fetch(|| {
                    failed_calls.set(failed_calls.get() + 1);
                    anyhow::bail!("offline")
                })
                .is_none()
        );
        assert!(
            failed_lookup
                .get_or_fetch(|| panic!("models.dev fetch repeated after failure"))
                .is_none()
        );
        assert_eq!(failed_calls.get(), 1);
    }

    #[test]
    fn model_catalog_model_id_parses_strict_provider_model_shape() {
        let id = ModelId::parse("openai-codex/gpt-5.5").unwrap();
        assert_eq!(id.provider(), "openai-codex");
        assert_eq!(id.model(), "gpt-5.5");
        assert_eq!(id.to_string(), "openai-codex/gpt-5.5");
        assert_eq!(ModelId::parse("gpt-5.5"), Err(ModelIdError::MissingSlash));
        assert_eq!(ModelId::parse("/gpt-5.5"), Err(ModelIdError::EmptyProvider));
        assert_eq!(
            ModelId::parse("openai-codex/"),
            Err(ModelIdError::EmptyModel)
        );
        let slash_model = ModelId::parse("openai-codex/a/b").unwrap();
        assert_eq!(slash_model.provider(), "openai-codex");
        assert_eq!(slash_model.model(), "a/b");
        let openai = ModelId::parse("openai/gpt-4").unwrap();
        assert_eq!(openai.provider(), "openai");
        assert_eq!(openai.model(), "gpt-4");
        let foundry = ModelId::parse("foundry/minimaxai/minimax-m2.7").unwrap();
        assert_eq!(foundry.provider(), "foundry");
        assert_eq!(foundry.model(), "minimaxai/minimax-m2.7");
        assert_eq!(foundry.to_string(), "foundry/minimaxai/minimax-m2.7");
        let from_parts = ModelId::from_parts("foundry", "minimaxai/minimax-m2.7").unwrap();
        assert_eq!(from_parts, foundry);
        let entry = ModelCatalogEntry::new("foundry", "minimaxai/minimax-m2.7");
        assert_eq!(entry.id, "foundry/minimaxai/minimax-m2.7");
    }

    #[test]
    fn model_catalog_cache_round_trips_under_mc_cache_without_secrets() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let entries = vec![ModelCatalogEntry::new_codex("gpt-test")];
        write_catalog_cache(&paths, providers::OPENAI_CODEX_PROVIDER, &entries).unwrap();
        let path = catalog_cache_path(&paths, providers::OPENAI_CODEX_PROVIDER).unwrap();
        assert!(path.starts_with(paths.cache.join("model-catalog")));
        let text = fs::read_to_string(&path).unwrap();
        for secret_word in [
            "authorization",
            "access",
            "refresh",
            "api_key",
            "accountId",
            "chatgpt-account-id",
        ] {
            assert!(
                !text.contains(secret_word),
                "cache leaked {secret_word}: {text}"
            );
        }
        let loaded = read_catalog_cache(&paths, providers::OPENAI_CODEX_PROVIDER).unwrap();
        assert_eq!(loaded.entries, entries);
    }

    #[test]
    fn custom_provider_catalog_enriches_from_explicit_models_dev_namespace() {
        let fixture = serde_json::json!({
            "openrouter": {
                "models": {
                    "gpt-test": {
                        "description": "metadata description",
                        "limit": {"context": 128000_u64, "output": 4096_u64},
                        "reasoning": {"effort": true},
                        "modalities": ["text"]
                    }
                }
            }
        });
        let entry = ModelCatalogEntry::new("local-ai", "gpt-test");

        let entries = enrich_with_models_dev_namespace(vec![entry], &fixture, "openrouter");
        let enriched = &entries[0];

        assert_eq!(enriched.provider, "local-ai");
        assert_eq!(
            enriched.description.as_deref(),
            Some("metadata description")
        );
        assert_eq!(enriched.context_window, Some(128000));
        assert_eq!(enriched.max_context_window, None);
        assert_eq!(enriched.max_output_tokens, Some(4096));
        assert_eq!(
            enriched.reasoning_efforts,
            Some(crate::thinking::ThinkingLevel::GENERIC_EXPLICIT.to_vec())
        );
        assert_eq!(enriched.modalities, Some(vec!["text".to_string()]));
    }

    #[test]
    fn custom_provider_openai_enriches_from_fixture_and_preserves_provider_id() {
        let fixture = serde_json::json!({
            "openai": {
                "models": {
                    "gpt-5.5": {
                        "description": "fixture description",
                        "limit": {"context": 400000_u64, "output": 32768_u64},
                        "reasoning": {"effort": true},
                        "cost": {"input": 1, "output": 8},
                        "modalities": ["text", "image"]
                    }
                }
            }
        });
        let custom = CustomProviderConfig {
            label: "OpenAI Compatible".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            api_key_env_var: Some("OPENAI_COMPATIBLE_API_KEY".to_string()),
            models_dev_provider: Some("openai".to_string()),
            use_responses_endpoint: false,
            extra_models: Vec::new(),
        };
        let entry = ModelCatalogEntry::new("openai", "gpt-5.5");

        let entries = enrich_custom_provider_catalog_with_models_dev_value(
            vec![entry],
            "openai",
            &custom,
            &fixture,
        );
        let enriched = &entries[0];

        assert_eq!(enriched.provider, "openai");
        assert_eq!(enriched.id, "openai/gpt-5.5");
        assert_eq!(enriched.description.as_deref(), Some("fixture description"));
        assert_eq!(enriched.context_window, Some(400000));
        assert_eq!(enriched.max_output_tokens, Some(32768));
        assert_eq!(
            enriched.reasoning_efforts,
            Some(crate::thinking::ThinkingLevel::GENERIC_EXPLICIT.to_vec())
        );
        assert_eq!(enriched.input_cost.as_deref(), Some("1"));
        assert_eq!(enriched.output_cost.as_deref(), Some("8"));
        assert_eq!(
            enriched.modalities,
            Some(vec!["text".to_string(), "image".to_string()])
        );
    }

    #[test]
    fn custom_provider_missing_models_dev_provider_falls_back_to_provider_id() {
        let fixture = serde_json::json!({
            "hosted-provider": {
                "models": {
                    "gpt-5.5": {
                        "description": "fixture description",
                        "limit": {"context": 400000_u64, "output": 32768_u64},
                        "reasoning": {"effort": true},
                        "modalities": ["text"]
                    }
                }
            }
        });
        let custom = CustomProviderConfig {
            label: "Hosted Provider".to_string(),
            base_url: "https://provider.example/v1".to_string(),
            api_key_env_var: Some("HOSTED_PROVIDER_API_KEY".to_string()),
            models_dev_provider: None,
            use_responses_endpoint: false,
            extra_models: Vec::new(),
        };
        let entry = ModelCatalogEntry::new("hosted-provider", "gpt-5.5");

        let entries = enrich_custom_provider_catalog_with_models_dev_value(
            vec![entry],
            "hosted-provider",
            &custom,
            &fixture,
        );
        let enriched = &entries[0];

        assert_eq!(enriched.provider, "hosted-provider");
        assert_eq!(enriched.id, "hosted-provider/gpt-5.5");
        assert_eq!(enriched.description.as_deref(), Some("fixture description"));
        assert_eq!(enriched.context_window, Some(400000));
        assert_eq!(enriched.max_output_tokens, Some(32768));
        assert_eq!(
            enriched.reasoning_efforts,
            Some(crate::thinking::ThinkingLevel::GENERIC_EXPLICIT.to_vec())
        );
        assert_eq!(enriched.modalities, Some(vec!["text".to_string()]));
    }

    #[test]
    fn custom_provider_invalid_base_url_falls_back_to_provider_id_namespace() {
        let fixture = serde_json::json!({
            "invalid-provider": {
                "models": {
                    "gpt-5.5": {
                        "description": "fixture description",
                        "limit": {"context": 400000_u64}
                    }
                }
            }
        });
        let custom = CustomProviderConfig {
            label: "Invalid Provider".to_string(),
            base_url: "not a url".to_string(),
            api_key_env_var: None,
            models_dev_provider: None,
            use_responses_endpoint: false,
            extra_models: Vec::new(),
        };
        let entry = ModelCatalogEntry::new("invalid-provider", "gpt-5.5");

        let entries = enrich_custom_provider_catalog_with_models_dev_value(
            vec![entry],
            "invalid-provider",
            &custom,
            &fixture,
        );
        let enriched = &entries[0];

        assert_eq!(enriched.provider, "invalid-provider");
        assert_eq!(enriched.id, "invalid-provider/gpt-5.5");
        assert_eq!(enriched.description.as_deref(), Some("fixture description"));
        assert_eq!(enriched.context_window, Some(400000));
    }

    #[test]
    fn custom_provider_openai_base_does_not_override_provider_id_fallback() {
        let fixture = serde_json::json!({
            "openai": {
                "models": {
                    "gpt-5.5": {
                        "description": "openai description",
                        "limit": {"context": 400000_u64}
                    }
                }
            },
            "custom-openai": {
                "models": {
                    "gpt-5.5": {
                        "description": "custom namespace description",
                        "limit": {"context": 123000_u64, "output": 4096_u64}
                    }
                }
            }
        });
        let custom = CustomProviderConfig {
            label: "OpenAI Compatible".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            api_key_env_var: Some("OPENAI_COMPATIBLE_API_KEY".to_string()),
            models_dev_provider: None,
            use_responses_endpoint: false,
            extra_models: Vec::new(),
        };
        let entry = ModelCatalogEntry::new("custom-openai", "gpt-5.5");

        let entries = enrich_custom_provider_catalog_with_models_dev_value(
            vec![entry],
            "custom-openai",
            &custom,
            &fixture,
        );
        let enriched = &entries[0];

        assert_eq!(enriched.provider, "custom-openai");
        assert_eq!(enriched.id, "custom-openai/gpt-5.5");
        assert_eq!(
            enriched.description.as_deref(),
            Some("custom namespace description")
        );
        assert_eq!(enriched.context_window, Some(123000));
        assert_eq!(enriched.max_output_tokens, Some(4096));
    }

    #[test]
    fn custom_provider_id_openai_falls_back_to_openai_namespace() {
        let fixture = serde_json::json!({
            "openai": {
                "models": {
                    "gpt-5.5": {
                        "description": "fixture description",
                        "limit": {"context": 400000_u64, "output": 32768_u64},
                        "reasoning": {"effort": true},
                        "modalities": ["text", "image"]
                    }
                }
            }
        });
        let custom = CustomProviderConfig {
            label: "OpenAI Compatible".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            api_key_env_var: Some("OPENAI_COMPATIBLE_API_KEY".to_string()),
            models_dev_provider: None,
            use_responses_endpoint: false,
            extra_models: Vec::new(),
        };
        let entry = ModelCatalogEntry::new("openai", "gpt-5.5");

        let entries = enrich_custom_provider_catalog_with_models_dev_value(
            vec![entry],
            "openai",
            &custom,
            &fixture,
        );
        let enriched = &entries[0];

        assert_eq!(enriched.provider, "openai");
        assert_eq!(enriched.id, "openai/gpt-5.5");
        assert_eq!(enriched.description.as_deref(), Some("fixture description"));
        assert_eq!(enriched.context_window, Some(400000));
        assert_eq!(enriched.max_output_tokens, Some(32768));
        assert_eq!(
            enriched.reasoning_efforts,
            Some(crate::thinking::ThinkingLevel::GENERIC_EXPLICIT.to_vec())
        );
        assert_eq!(
            enriched.modalities,
            Some(vec!["text".to_string(), "image".to_string()])
        );
    }

    #[test]
    fn custom_provider_explicit_models_dev_provider_overrides_provider_id_fallback() {
        let fixture = serde_json::json!({
            "hosted-provider": {
                "models": {
                    "gpt-5.5": {
                        "description": "provider-id description",
                        "limit": {"context": 400000_u64}
                    }
                }
            },
            "openrouter": {
                "models": {
                    "gpt-5.5": {
                        "description": "openrouter description",
                        "limit": {"context": 128000_u64}
                    }
                }
            }
        });
        let custom = CustomProviderConfig {
            label: "Hosted Provider".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            api_key_env_var: Some("HOSTED_PROVIDER_API_KEY".to_string()),
            models_dev_provider: Some("openrouter".to_string()),
            use_responses_endpoint: false,
            extra_models: Vec::new(),
        };
        let entry = ModelCatalogEntry::new("hosted-provider", "gpt-5.5");

        let entries = enrich_custom_provider_catalog_with_models_dev_value(
            vec![entry],
            "hosted-provider",
            &custom,
            &fixture,
        );
        let enriched = &entries[0];

        assert_eq!(enriched.provider, "hosted-provider");
        assert_eq!(enriched.id, "hosted-provider/gpt-5.5");
        assert_eq!(
            enriched.description.as_deref(),
            Some("openrouter description")
        );
        assert_eq!(enriched.context_window, Some(128000));
    }

    fn custom_provider_config_with_models_dev_provider(
        models_dev_provider: Option<&str>,
    ) -> CustomProviderConfig {
        CustomProviderConfig {
            label: "Local AI".to_string(),
            base_url: "http://127.0.0.1:1/v1".to_string(),
            api_key_env_var: None,
            models_dev_provider: models_dev_provider.map(str::to_string),
            use_responses_endpoint: false,
            extra_models: Vec::new(),
        }
    }

    #[test]
    fn model_catalog_cache_ignores_custom_provider_endpoint_mode() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let chat_mode = custom_provider_config_with_models_dev_provider(None);
        write_custom_provider_catalog_cache(
            &paths,
            "local-ai",
            &chat_mode,
            &[ModelCatalogEntry::new("local-ai", "cached-model")],
        )
        .unwrap();

        let responses_mode = CustomProviderConfig {
            use_responses_endpoint: true,
            extra_models: Vec::new(),
            ..chat_mode
        };
        let cached = read_custom_provider_catalog_cache(&paths, "local-ai", &responses_mode)
            .expect("endpoint mode must not affect model catalog cache identity");

        assert_eq!(cached.entries[0].model, "cached-model");
    }

    #[test]
    fn custom_provider_cache_invalidates_when_models_dev_provider_added() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let unmapped = custom_provider_config_with_models_dev_provider(None);
        write_custom_provider_catalog_cache(
            &paths,
            "local-ai",
            &unmapped,
            &[ModelCatalogEntry::new("local-ai", "cached-model")],
        )
        .unwrap();

        let mapped = custom_provider_config_with_models_dev_provider(Some("openai"));
        let result = load_custom_provider_catalog(
            &paths,
            "local-ai",
            &mapped,
            Some(&crate::config::ProviderCredential::NoAuth),
            CachePreference::AllowStale,
        );

        assert!(
            result.is_err(),
            "fresh unmapped cache was reused after models_dev_provider was added: {result:?}"
        );
        let cached = read_custom_provider_catalog_cache(&paths, "local-ai", &unmapped).unwrap();
        assert_eq!(cached.entries[0].model, "cached-model");
        assert_eq!(unmapped.models_dev_provider, None);
    }

    #[test]
    fn custom_provider_cache_rejects_legacy_none_fingerprint_for_provider_id_fallback() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let custom = CustomProviderConfig {
            label: "OpenAI Compatible".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            api_key_env_var: Some("OPENAI_COMPATIBLE_API_KEY".to_string()),
            models_dev_provider: None,
            use_responses_endpoint: false,
            extra_models: Vec::new(),
        };
        let legacy_fingerprint = CatalogCacheFingerprint {
            models_dev_provider: None,
            extra_models: Vec::new(),
        };
        write_catalog_cache_with_fingerprint(
            &paths,
            "openai",
            &legacy_fingerprint,
            &[ModelCatalogEntry::new("openai", "cached-model")],
        )
        .unwrap();

        assert!(read_catalog_cache(&paths, "openai").is_some());
        assert!(read_custom_provider_catalog_cache(&paths, "openai", &custom).is_none());
    }

    #[test]
    fn custom_provider_cache_rejects_old_openai_base_namespace_when_provider_id_differs() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let custom = CustomProviderConfig {
            label: "OpenAI Compatible".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            api_key_env_var: Some("OPENAI_COMPATIBLE_API_KEY".to_string()),
            models_dev_provider: None,
            use_responses_endpoint: false,
            extra_models: Vec::new(),
        };
        let old_fingerprint = CatalogCacheFingerprint {
            models_dev_provider: Some("openai".to_string()),
            extra_models: Vec::new(),
        };
        write_catalog_cache_with_fingerprint(
            &paths,
            "custom-openai",
            &old_fingerprint,
            &[ModelCatalogEntry::new("custom-openai", "cached-model")],
        )
        .unwrap();

        assert!(read_custom_provider_catalog_cache(&paths, "custom-openai", &custom).is_none());

        let explicit_openai = CustomProviderConfig {
            models_dev_provider: Some("openai".to_string()),
            ..custom
        };
        assert!(
            read_custom_provider_catalog_cache(&paths, "custom-openai", &explicit_openai).is_some()
        );
    }

    #[test]
    fn custom_provider_cache_invalidates_when_models_dev_provider_removed_or_changed() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let path = catalog_cache_path(&paths, "local-ai").unwrap();
        let mut entry = ModelCatalogEntry::new("local-ai", "cached-model");
        entry.description = Some("stale enriched metadata".to_string());
        let mapped = custom_provider_config_with_models_dev_provider(Some("openai"));
        write_custom_provider_catalog_cache(&paths, "local-ai", &mapped, &[entry]).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("cache_fingerprint"));
        assert!(text.contains("models_dev_provider"));
        assert!(text.contains("openai"));

        for custom in [
            custom_provider_config_with_models_dev_provider(None),
            custom_provider_config_with_models_dev_provider(Some("openrouter")),
        ] {
            let result = load_custom_provider_catalog(
                &paths,
                "local-ai",
                &custom,
                Some(&crate::config::ProviderCredential::NoAuth),
                CachePreference::AllowStale,
            );
            assert!(
                result.is_err(),
                "fresh mapped cache was reused after models_dev_provider became {:?}: {result:?}",
                custom.models_dev_provider
            );
        }
    }

    #[test]
    fn custom_provider_cache_invalidates_when_extra_models_change() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let without_extra = custom_provider_config_with_models_dev_provider(None);
        write_custom_provider_catalog_cache(
            &paths,
            "local-ai",
            &without_extra,
            &[ModelCatalogEntry::new("local-ai", "cached-model")],
        )
        .unwrap();

        let with_extra = CustomProviderConfig {
            extra_models: vec!["glm-5.2".to_string()],
            ..without_extra.clone()
        };
        let result = load_custom_provider_catalog(
            &paths,
            "local-ai",
            &with_extra,
            Some(&crate::config::ProviderCredential::NoAuth),
            CachePreference::AllowStale,
        );
        assert!(
            result.is_err(),
            "fresh cache without extra_models was reused after override was added: {result:?}"
        );

        write_custom_provider_catalog_cache(
            &paths,
            "local-ai",
            &with_extra,
            &[ModelCatalogEntry::new("local-ai", "glm-5.2")],
        )
        .unwrap();
        let result = load_custom_provider_catalog(
            &paths,
            "local-ai",
            &without_extra,
            Some(&crate::config::ProviderCredential::NoAuth),
            CachePreference::AllowStale,
        );
        assert!(
            result.is_err(),
            "fresh cache with extra_models was reused after override was removed: {result:?}"
        );
    }

    #[test]
    fn custom_provider_invalid_extra_models_do_not_reach_catalog_cache() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let invalid = CustomProviderConfig {
            extra_models: vec!["sk-secret-looking".to_string()],
            ..custom_provider_config_with_models_dev_provider(None)
        };

        let error = load_custom_provider_catalog(
            &paths,
            "local-ai",
            &invalid,
            Some(&crate::config::ProviderCredential::NoAuth),
            CachePreference::AllowStale,
        )
        .unwrap_err();

        assert!(error.contains("custom provider 'local-ai'"), "{error}");
        assert!(error.contains("extra_models"), "{error}");
        assert!(!error.contains("sk-secret-looking"), "{error}");
        assert!(catalog_cache_path(&paths, "local-ai").is_some_and(|path| !path.exists()));
    }

    #[test]
    fn custom_provider_catalog_includes_extra_models_and_dedupes_live_models() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let (base_url, handle) = spawn_model_catalog_server("glm-5.1");
        let custom = CustomProviderConfig {
            label: "Z.ai".to_string(),
            base_url,
            api_key_env_var: None,
            models_dev_provider: None,
            use_responses_endpoint: false,
            extra_models: vec!["glm-5.2".to_string(), "glm-5.1".to_string()],
        };
        let models_dev = SharedModelsDevLookup::from_seeded(&ModelsDevLookup {
            attempted: true,
            value: Some(serde_json::json!({})),
        });

        let result = load_custom_provider_catalog_with_models_dev(
            &paths,
            "zai",
            &custom,
            Some(&crate::config::ProviderCredential::NoAuth),
            CachePreference::AllowStale,
            Some(&models_dev),
        )
        .unwrap();
        handle.join().unwrap();

        let ids = result
            .entries
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(ids, vec!["zai/glm-5.1", "zai/glm-5.2"]);
        assert_eq!(
            result
                .entries
                .iter()
                .filter(|entry| entry.model == "glm-5.1")
                .count(),
            1
        );
    }

    #[test]
    fn switch_model_accepts_custom_provider_extra_model_from_fresh_cache() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let custom = CustomProviderConfig {
            extra_models: vec!["glm-5.2".to_string()],
            ..custom_provider_config_with_models_dev_provider(None)
        };
        crate::config::write_settings(
            &paths,
            &crate::config::Settings {
                custom_providers: std::collections::BTreeMap::from([(
                    "zai".to_string(),
                    custom.clone(),
                )]),
                ..Default::default()
            },
        )
        .unwrap();
        write_custom_provider_catalog_cache(
            &paths,
            "zai",
            &custom,
            &[
                ModelCatalogEntry::new("zai", "glm-5.1"),
                ModelCatalogEntry::new("zai", "glm-5.2"),
            ],
        )
        .unwrap();
        let auth = AuthState::Missing {
            provider: "zai".to_string(),
        };

        let (_provider, model, notice) = switch_model(&paths, &auth, "zai/glm-5.2").unwrap();

        assert_eq!(model, "glm-5.2");
        assert!(notice.is_none());
        let saved = crate::config::read_settings(&paths).unwrap();
        assert_eq!(saved.selected_model.provider.as_deref(), Some("zai"));
        assert_eq!(saved.selected_model.model.as_deref(), Some("glm-5.2"));
    }

    #[test]
    fn switch_model_rejects_missing_custom_provider_extra_model() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        crate::config::write_settings(
            &paths,
            &crate::config::Settings {
                custom_providers: std::collections::BTreeMap::from([(
                    "zai".to_string(),
                    custom_provider_config_with_models_dev_provider(None),
                )]),
                ..Default::default()
            },
        )
        .unwrap();
        let settings = crate::config::read_settings(&paths).unwrap();
        let custom = settings.custom_providers.get("zai").unwrap();
        write_custom_provider_catalog_cache(
            &paths,
            "zai",
            custom,
            &[ModelCatalogEntry::new("zai", "glm-5.1")],
        )
        .unwrap();
        let auth = AuthState::Missing {
            provider: "zai".to_string(),
        };

        let error = switch_model(&paths, &auth, "zai/glm-5.2").unwrap_err();

        assert!(
            error
                .to_string()
                .contains("model 'zai/glm-5.2' is not available"),
            "{error}"
        );
    }

    #[test]
    fn custom_provider_catalog_skips_unknown_models_dev_namespace() {
        let fixture = serde_json::json!({
            "openrouter": {"models": {"gpt-test": {"limit": {"context": 128000_u64}}}}
        });
        let custom = CustomProviderConfig {
            label: "Missing Provider".to_string(),
            base_url: "https://provider.example/v1".to_string(),
            api_key_env_var: None,
            models_dev_provider: None,
            use_responses_endpoint: false,
            extra_models: Vec::new(),
        };
        let entry = ModelCatalogEntry::new("missing-provider", "gpt-test");

        let entries = enrich_custom_provider_catalog_with_models_dev_value(
            vec![entry.clone()],
            "missing-provider",
            &custom,
            &fixture,
        );

        assert_eq!(entries, vec![entry]);
    }

    #[test]
    fn models_dev_output_limit_does_not_become_context_window() {
        let fixture = serde_json::json!({
            "openrouter": {"models": {"gpt-test": {"limit": {"output": 4096_u64}}}}
        });
        let entry = ModelCatalogEntry::new("local-ai", "gpt-test");

        let entries = enrich_with_models_dev_namespace(vec![entry], &fixture, "openrouter");
        let enriched = &entries[0];

        assert_eq!(enriched.context_window, None);
        assert_eq!(enriched.max_context_window, None);
        assert_eq!(enriched.max_output_tokens, Some(4096));
    }

    #[test]
    fn cached_model_context_window_ignores_output_token_limit() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let mut entry = ModelCatalogEntry::new("local-ai", "gpt-test");
        entry.max_output_tokens = Some(4096);
        write_catalog_cache(&paths, "local-ai", &[entry]).unwrap();

        assert_eq!(
            cached_model_context_window(&paths, "local-ai", "gpt-test"),
            None
        );
    }

    #[test]
    fn custom_metadata_supported_model_exposes_thinking_levels() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        crate::config::write_settings(
            &paths,
            &crate::config::Settings {
                custom_providers: std::collections::BTreeMap::from([(
                    "local-ai".to_string(),
                    custom_provider_config_with_models_dev_provider(None),
                )]),
                ..Default::default()
            },
        )
        .unwrap();
        let mut supported = ModelCatalogEntry::new("local-ai", "gpt-test");
        supported.reasoning_efforts =
            Some(crate::thinking::ThinkingLevel::GENERIC_EXPLICIT.to_vec());
        let unsupported = ModelCatalogEntry::new("local-ai", "plain-test");
        let settings = crate::config::read_settings(&paths).unwrap();
        let custom = settings.custom_providers.get("local-ai").unwrap();
        write_custom_provider_catalog_cache(&paths, "local-ai", custom, &[supported, unsupported])
            .unwrap();

        assert_eq!(
            cached_model_thinking_levels(&paths, "local-ai", "gpt-test"),
            Some(crate::thinking::ThinkingLevel::GENERIC_EXPLICIT.to_vec())
        );
        assert_eq!(
            crate::thinking::available_thinking_levels(
                "local-ai",
                "gpt-test",
                Some(&crate::thinking::ThinkingLevel::GENERIC_EXPLICIT),
            ),
            crate::thinking::ThinkingLevel::GENERIC_EXPLICIT
        );
        assert_eq!(
            cached_model_thinking_levels(&paths, "local-ai", "plain-test"),
            None
        );
        assert_eq!(
            crate::thinking::available_thinking_levels("local-ai", "plain-test", None),
            vec![crate::thinking::ThinkingLevel::Default]
        );
    }

    #[test]
    fn cached_model_context_window_reads_selected_catalog_entry() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let mut entry = ModelCatalogEntry::new_codex("gpt-test");
        entry.context_window = Some(196_000);
        write_catalog_cache(&paths, providers::OPENAI_CODEX_PROVIDER, &[entry]).unwrap();

        assert_eq!(
            cached_model_context_window(&paths, providers::OPENAI_CODEX_PROVIDER, "gpt-test"),
            Some(196_000)
        );
        assert_eq!(
            cached_model_context_window(&paths, providers::OPENAI_CODEX_PROVIDER, "missing"),
            None
        );
    }

    #[test]
    fn model_catalog_cache_rejects_bad_provider_path_corrupt_json_and_old_schema() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        assert!(catalog_cache_path(&paths, "../bad").is_none());
        let path = catalog_cache_path(&paths, providers::OPENAI_CODEX_PROVIDER).unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "not json").unwrap();
        assert!(read_catalog_cache(&paths, providers::OPENAI_CODEX_PROVIDER).is_none());

        let now = Utc::now();
        fs::write(
            &path,
            serde_json::json!({
                "schema_version": 1,
                "provider": providers::OPENAI_CODEX_PROVIDER,
                "fetched_at": now,
                "expires_at": now + Duration::hours(CATALOG_TTL_HOURS),
                "entries": [ModelCatalogEntry::new_codex("gpt-5.2")]
            })
            .to_string(),
        )
        .unwrap();
        assert!(read_catalog_cache(&paths, providers::OPENAI_CODEX_PROVIDER).is_none());
    }

    #[test]
    fn model_catalog_switch_uses_fresh_cache_and_preserves_settings() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let settings = crate::config::Settings {
            selected_model: crate::config::SelectedModelSettings {
                provider: Some(providers::OPENAI_CODEX_PROVIDER.to_string()),
                ..Default::default()
            },
            no_color: Some(true),
            ..Default::default()
        };
        crate::config::write_settings(&paths, &settings).unwrap();
        write_catalog_cache(
            &paths,
            providers::OPENAI_CODEX_PROVIDER,
            &[ModelCatalogEntry::new_codex("gpt-next")],
        )
        .unwrap();
        let auth = AuthState::Missing {
            provider: providers::OPENAI_CODEX_PROVIDER.to_string(),
        };
        let (_provider, model, notice) =
            switch_model(&paths, &auth, "openai-codex/gpt-next").unwrap();
        assert_eq!(model, "gpt-next");
        assert!(notice.is_none());
        let saved = crate::config::read_settings(&paths).unwrap();
        assert_eq!(
            saved.selected_model.provider.as_deref(),
            Some(providers::OPENAI_CODEX_PROVIDER)
        );
        assert_eq!(saved.selected_model.model.as_deref(), Some("gpt-next"));
        assert_eq!(saved.no_color, Some(true));
    }

    #[test]
    fn model_catalog_switch_preserves_unknown_top_level_settings_fields() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(
            &paths.settings_file,
            r#"{"provider":"openai-codex","future_setting":{"keep":true},"model":"old-model"}"#,
        )
        .unwrap();
        write_catalog_cache(
            &paths,
            providers::OPENAI_CODEX_PROVIDER,
            &[ModelCatalogEntry::new_codex("gpt-next")],
        )
        .unwrap();
        let auth = AuthState::Missing {
            provider: providers::OPENAI_CODEX_PROVIDER.to_string(),
        };

        let (_provider, model, notice) =
            switch_model(&paths, &auth, "openai-codex/gpt-next").unwrap();

        assert_eq!(model, "gpt-next");
        assert!(notice.is_none());
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
        assert_eq!(
            value["selected_model"]["provider"],
            providers::OPENAI_CODEX_PROVIDER
        );
        assert_eq!(value["selected_model"]["model"], "gpt-next");
        assert_eq!(value["future_setting"]["keep"], true);
    }

    #[test]
    fn model_catalog_switch_resolves_target_provider_not_active_provider() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let settings = crate::config::Settings {
            selected_model: crate::config::SelectedModelSettings {
                provider: Some("openai".to_string()),
                model: Some("gpt-4o".to_string()),
                ..Default::default()
            },
            ..Default::default()
        };
        crate::config::write_settings(&paths, &settings).unwrap();
        write_catalog_cache(
            &paths,
            providers::OPENAI_CODEX_PROVIDER,
            &[ModelCatalogEntry::new_codex("gpt-next")],
        )
        .unwrap();
        let auth = AuthState::Missing {
            provider: "openai".to_string(),
        };

        let (_provider, model, notice) =
            switch_model(&paths, &auth, "openai-codex/gpt-next").unwrap();

        assert_eq!(model, "gpt-next");
        assert!(notice.is_none());
        let saved = crate::config::read_settings(&paths).unwrap();
        assert_eq!(
            saved.selected_model.provider.as_deref(),
            Some(providers::OPENAI_CODEX_PROVIDER)
        );
        assert_eq!(saved.selected_model.model.as_deref(), Some("gpt-next"));
    }

    #[test]
    fn model_catalog_no_cache_failure_does_not_persist() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let auth = AuthState::Missing {
            provider: providers::OPENAI_CODEX_PROVIDER.to_string(),
        };
        let error = switch_model(&paths, &auth, "openai-codex/gpt-next").unwrap_err();
        assert!(
            error
                .to_string()
                .contains("openai-codex model discovery unavailable")
        );
        assert_eq!(
            crate::config::read_settings(&paths)
                .unwrap()
                .selected_model
                .model,
            None
        );
    }

    #[test]
    fn switch_model_accepts_anthropic_catalog_model() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let mut entry = ModelCatalogEntry::new(providers::ANTHROPIC_PROVIDER, "claude-test");
        entry.context_window = Some(200_000);
        write_catalog_cache(&paths, providers::ANTHROPIC_PROVIDER, &[entry]).unwrap();
        let mut stored_auth = crate::config::Auth::default();
        stored_auth.providers.insert(
            providers::ANTHROPIC_PROVIDER.to_string(),
            crate::config::AuthProviderRecord::ApiKey {
                key: "anthropic-key".to_string(),
            },
        );
        crate::config::write_auth(&paths, &stored_auth).unwrap();
        let auth = AuthState::Ready {
            provider: providers::ANTHROPIC_PROVIDER.to_string(),
            credential: ProviderCredential::ApiKey {
                key: "anthropic-key".to_string(),
            },
        };

        let (_provider, model, notice) =
            switch_model(&paths, &auth, "anthropic/claude-test").unwrap();

        assert_eq!(model, "claude-test");
        assert!(notice.is_none());
        let saved = crate::config::read_settings(&paths).unwrap();
        assert_eq!(
            saved.selected_model.provider.as_deref(),
            Some(providers::ANTHROPIC_PROVIDER)
        );
        assert_eq!(
            cached_model_context_window(&paths, providers::ANTHROPIC_PROVIDER, "claude-test"),
            Some(200_000)
        );
    }

    #[test]
    fn custom_model_switch_uses_target_fresh_cache_without_live_discovery() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        crate::config::write_settings(
            &paths,
            &crate::config::Settings {
                custom_providers: std::collections::BTreeMap::from([
                    (
                        "local-ai".to_string(),
                        crate::config::CustomProviderConfig {
                            label: "Local AI".to_string(),
                            base_url: "http://127.0.0.1:1/v1".to_string(),
                            api_key_env_var: None,
                            models_dev_provider: None,
                            use_responses_endpoint: false,
                            extra_models: Vec::new(),
                        },
                    ),
                    (
                        "other-ai".to_string(),
                        crate::config::CustomProviderConfig {
                            label: "Other AI".to_string(),
                            base_url: "http://127.0.0.1:2/v1".to_string(),
                            api_key_env_var: None,
                            models_dev_provider: None,
                            use_responses_endpoint: false,
                            extra_models: Vec::new(),
                        },
                    ),
                ]),
                ..Default::default()
            },
        )
        .unwrap();
        let settings = crate::config::read_settings(&paths).unwrap();
        let custom = settings.custom_providers.get("local-ai").unwrap();
        write_custom_provider_catalog_cache(
            &paths,
            "local-ai",
            custom,
            &[ModelCatalogEntry::new("local-ai", "cached-model")],
        )
        .unwrap();
        let auth = AuthState::Missing {
            provider: "local-ai".to_string(),
        };

        let (_provider, model, notice) =
            switch_model(&paths, &auth, "local-ai/cached-model").unwrap();

        assert_eq!(model, "cached-model");
        assert!(notice.is_none());
        let saved = crate::config::read_settings(&paths).unwrap();
        assert_eq!(saved.selected_model.provider.as_deref(), Some("local-ai"));
        assert_eq!(saved.selected_model.model.as_deref(), Some("cached-model"));
    }

    #[test]
    fn model_catalog_switch_rejects_uppercase_unsupported_provider() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let auth = AuthState::Missing {
            provider: "OpenAI".to_string(),
        };

        let error = switch_model(&paths, &auth, "OpenAI/gpt-5.5").unwrap_err();

        assert!(
            error.to_string().contains("unsupported provider 'OpenAI'"),
            "{error}"
        );
    }

    #[test]
    fn custom_provider_missing_env_is_not_selectable_from_stale_cache() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let env_var = "MC_TEST_MISSING_ENV";
        crate::config::write_settings(
            &paths,
            &crate::config::Settings {
                custom_providers: std::collections::BTreeMap::from([(
                    "local-ai".to_string(),
                    crate::config::CustomProviderConfig {
                        label: "Local AI".to_string(),
                        base_url: "http://localhost:8080/v1".to_string(),
                        api_key_env_var: Some(env_var.to_string()),
                        models_dev_provider: None,
                        use_responses_endpoint: false,
                        extra_models: Vec::new(),
                    },
                )]),
                ..Default::default()
            },
        )
        .unwrap();
        write_catalog_cache(
            &paths,
            "local-ai",
            &[ModelCatalogEntry {
                id: "local-ai/stale-model".to_string(),
                provider: "local-ai".to_string(),
                model: "stale-model".to_string(),
                display_name: None,
                description: None,
                context_window: None,
                max_context_window: None,
                max_output_tokens: None,
                reasoning_efforts: None,
                legacy_supports_reasoning_effort: None,
                input_cost: None,
                output_cost: None,
                modalities: None,
            }],
        )
        .unwrap();

        let catalog = load_aggregated_catalog(&paths, CachePreference::AllowStale);
        assert!(
            catalog
                .entries
                .iter()
                .all(|entry| entry.provider != "local-ai")
        );
        assert!(
            catalog
                .notices
                .iter()
                .any(|notice| notice.contains("configured but not ready")
                    && notice.contains(env_var))
        );
        let auth = AuthState::Missing {
            provider: "local-ai".to_string(),
        };
        let error = switch_model(&paths, &auth, "local-ai/stale-model").unwrap_err();
        assert!(error.to_string().contains("configured but not ready"));
        assert!(error.to_string().contains(env_var));
        let saved = crate::config::read_settings(&paths).unwrap();
        assert!(saved.selected_model.provider.is_none());
        assert!(saved.selected_model.model.is_none());
    }
}
