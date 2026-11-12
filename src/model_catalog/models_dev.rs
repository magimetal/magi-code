use super::types::{CatalogSource, ModelCatalogEntry};
use crate::{
    config::CustomProviderConfig, support::http_body::read_bounded_response_text,
    thinking::ThinkingLevel,
};
use std::{sync::OnceLock, time::Duration};

const MODEL_CATALOG_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
// models.dev currently exceeds shared 2 MiB cap; 8 MiB adds bounded headroom without widening unrelated callers.
pub(super) const MODELS_DEV_BODY_MAX_BYTES: u64 = 8 * 1024 * 1024;
const MODEL_CATALOG_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

const CLAUDE_FABLE_5_2: &str = "claude-fable-5-2";

/// Subscription candidates listed even when models.dev omits them, with fallback display names.
/// Models without extended-context support are listed at standard context.
const CLAUDE_SUBSCRIPTION_SUPPLEMENTAL_MODELS: [(&str, &str); 5] = [
    (CLAUDE_FABLE_5_2, "Claude Fable 5.2"),
    ("claude-sonnet-5-5", "Claude Sonnet 5.5"),
    ("claude-haiku-5-5", "Claude Haiku 5.5"),
    ("claude-sonnet-5", "Claude Sonnet 5"),
    ("claude-haiku-4-5", "Claude Haiku 4.5"),
];

#[derive(Debug, Default)]
pub(super) struct SharedModelsDevLookup {
    value: OnceLock<Result<serde_json::Value, ModelsDevFetchError>>,
}

impl SharedModelsDevLookup {
    pub(super) fn get(&self) -> Result<&serde_json::Value, ModelsDevFetchError> {
        self.value
            .get_or_init(fetch_models_dev_catalog)
            .as_ref()
            .map_err(Clone::clone)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(super) enum ModelsDevFetchError {
    #[error("models.dev request transport failed")]
    Transport,
    #[error("models.dev request timed out")]
    Timeout,
    #[error("models.dev returned HTTP status {0}")]
    HttpStatus(u16),
    #[error("models.dev response exceeded configured body limit")]
    BodyLimit,
    #[error("models.dev returned invalid JSON")]
    JsonDecode,
}

pub(super) fn fetch_models_dev_catalog() -> Result<serde_json::Value, ModelsDevFetchError> {
    fetch_models_dev_catalog_with_timeouts(
        "https://models.dev/api.json",
        MODEL_CATALOG_CONNECT_TIMEOUT,
        MODEL_CATALOG_REQUEST_TIMEOUT,
    )
}

pub(super) fn fetch_models_dev_catalog_with_timeouts(
    url: &str,
    connect_timeout: Duration,
    request_timeout: Duration,
) -> Result<serde_json::Value, ModelsDevFetchError> {
    let response = reqwest::blocking::Client::builder()
        .connect_timeout(connect_timeout)
        .timeout(request_timeout)
        .build()
        .map_err(|error| {
            if error.is_timeout() {
                ModelsDevFetchError::Timeout
            } else {
                ModelsDevFetchError::Transport
            }
        })?
        .get(url)
        .header("accept", "application/json")
        .header(
            "user-agent",
            format!("magi-code/{}", env!("CARGO_PKG_VERSION")),
        )
        .send()
        .map_err(|error| {
            if error.is_timeout() {
                ModelsDevFetchError::Timeout
            } else {
                ModelsDevFetchError::Transport
            }
        })?;
    let status = response.status();
    if !status.is_success() {
        return Err(ModelsDevFetchError::HttpStatus(status.as_u16()));
    }
    let text =
        read_bounded_response_text(response, MODELS_DEV_BODY_MAX_BYTES).map_err(|error| {
            if error.to_string().contains("response exceeded") {
                ModelsDevFetchError::BodyLimit
            } else {
                ModelsDevFetchError::Transport
            }
        })?;
    serde_json::from_str::<serde_json::Value>(&text).map_err(|_| ModelsDevFetchError::JsonDecode)
}

pub(super) fn enrich_with_models_dev(
    entries: Vec<ModelCatalogEntry>,
) -> anyhow::Result<Vec<ModelCatalogEntry>> {
    let value = fetch_models_dev_catalog()?;
    Ok(enrich_with_models_dev_namespace(entries, &value, "openai"))
}

pub(super) fn enrich_anthropic_catalog(
    entries: Vec<ModelCatalogEntry>,
) -> anyhow::Result<Vec<ModelCatalogEntry>> {
    let value = fetch_models_dev_catalog()?;
    Ok(enrich_with_models_dev_namespace(
        entries,
        &value,
        "anthropic",
    ))
}

pub(super) fn enrich_custom_provider_catalog(
    entries: Vec<ModelCatalogEntry>,
    provider: &str,
    custom: &CustomProviderConfig,
) -> anyhow::Result<Vec<ModelCatalogEntry>> {
    let value = fetch_models_dev_catalog()?;
    Ok(enrich_custom_provider_catalog_with_models_dev_value(
        entries, provider, custom, &value,
    ))
}

pub(super) fn enrich_custom_provider_catalog_with_models_dev_value(
    entries: Vec<ModelCatalogEntry>,
    provider: &str,
    custom: &CustomProviderConfig,
    value: &serde_json::Value,
) -> Vec<ModelCatalogEntry> {
    let namespace = effective_custom_provider_models_dev_namespace(provider, custom);
    enrich_with_models_dev_namespace(entries, value, namespace)
}

pub(super) fn effective_custom_provider_models_dev_namespace<'a>(
    provider: &'a str,
    custom: &'a CustomProviderConfig,
) -> &'a str {
    custom.models_dev_provider.as_deref().unwrap_or(provider)
}

pub(super) fn merge_custom_provider_extra_models(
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

pub(super) fn enrich_with_models_dev_namespace(
    mut entries: Vec<ModelCatalogEntry>,
    value: &serde_json::Value,
    namespace: &str,
) -> Vec<ModelCatalogEntry> {
    // Release metadata until models.dev catches up; upstream metadata takes precedence.
    // https://platform.claude.com/docs/en/models/fable-5-2/overview
    let fable_5_2 = serde_json::json!({
        "limit": { "context": 1_000_000, "output": 128_000 },
        "reasoning": true,
        "reasoning_options": [{ "type": "effort", "values": ["low", "medium", "high", "xhigh", "max"] }],
        "cost": { "input": 8, "output": 40 },
    });
    for entry in &mut entries {
        let preserve_provider_reasoning =
            entry.provider == crate::provider_ids::OPENAI_CODEX_PROVIDER;
        let provider_reasoning_efforts = preserve_provider_reasoning
            .then(|| entry.reasoning_efforts.clone())
            .flatten();
        let provider_supports_reasoning = preserve_provider_reasoning
            .then_some(entry.supports_reasoning)
            .flatten()
            .or_else(|| {
                preserve_provider_reasoning
                    .then_some(entry.legacy_supports_reasoning_effort)
                    .flatten()
            });
        if !preserve_provider_reasoning {
            entry.reasoning_efforts = None;
            entry.supports_reasoning = None;
            entry.legacy_supports_reasoning_effort = None;
        }
        let Some(model) = value
            .get(namespace)
            .and_then(|provider| provider.get("models"))
            .and_then(|models| models.get(&entry.model))
            .or_else(|| {
                (namespace == "anthropic" && entry.model == CLAUDE_FABLE_5_2).then_some(&fable_5_2)
            })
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
        entry.reasoning_efforts =
            provider_reasoning_efforts.or_else(|| explicit_reasoning_efforts(model));
        entry.supports_reasoning = provider_supports_reasoning
            .or_else(|| model.get("reasoning").and_then(serde_json::Value::as_bool))
            .or_else(|| supports_reasoning(model).then_some(true));
        if let Some(cost) = model.get("cost") {
            entry.input_cost = entry
                .input_cost
                .take()
                .or_else(|| cost.get("input").map(|value| value.to_string()));
            entry.output_cost = entry
                .output_cost
                .take()
                .or_else(|| cost.get("output").map(|value| value.to_string()));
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

/// models.dev lists candidate CLI model names, not subscription entitlements.
pub(super) fn claude_subscription_candidates(
    value: &serde_json::Value,
) -> Result<Vec<ModelCatalogEntry>, String> {
    let models = value
        .pointer("/anthropic/models")
        .and_then(serde_json::Value::as_object)
        .ok_or("models.dev Anthropic model list is missing")?;
    let mut names = models
        .keys()
        .map(String::as_str)
        .chain(CLAUDE_SUBSCRIPTION_SUPPLEMENTAL_MODELS.map(|(model, _)| model))
        .filter(|name| {
            (crate::providers::claude_subscription_supports_extended_context(name)
                || CLAUDE_SUBSCRIPTION_SUPPLEMENTAL_MODELS
                    .iter()
                    .any(|(model, _)| model == name))
                && name.len() <= 128
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
        .collect::<Vec<_>>();
    names.sort_unstable();
    names.dedup();
    names.truncate(64);
    let provider = crate::provider_ids::CLAUDE_SUBSCRIPTION_PROVIDER;
    let entries = names
        .into_iter()
        .map(|name| {
            let mut entry = ModelCatalogEntry::new(provider, name);
            entry.display_name = models
                .get(name)
                .and_then(|model| model.get("name"))
                .and_then(serde_json::Value::as_str)
                .filter(|name| name.len() <= 128)
                .map(str::to_string)
                .or_else(|| {
                    CLAUDE_SUBSCRIPTION_SUPPLEMENTAL_MODELS
                        .iter()
                        .find(|(model, _)| *model == name)
                        .map(|(_, display_name)| (*display_name).to_owned())
                });
            entry
        })
        .collect();
    let mut entries = enrich_with_models_dev_namespace(entries, value, "anthropic");
    for entry in &mut entries {
        if crate::providers::claude_subscription_supports_extended_context(&entry.model) {
            entry.display_name = Some(format!(
                "{} (extended context)",
                entry.display_name.as_deref().unwrap_or(&entry.model)
            ));
            entry.model.push_str("[1m]");
            entry.id = format!("{provider}/{}", entry.model);
        }
        entry.context_window =
            Some(crate::providers::claude_subscription_prompt_limit(&entry.model) as u64);
        // API token prices do not represent subscription billing.
        entry.input_cost = None;
        entry.output_cost = None;
    }
    Ok(entries)
}

pub(super) fn models_dev_source(
    entries: &[ModelCatalogEntry],
    lookup: Option<&SharedModelsDevLookup>,
    namespace: &str,
) -> CatalogSource {
    let Some(lookup) = lookup else {
        return CatalogSource::Live;
    };
    let Ok(value) = lookup.get() else {
        return CatalogSource::Live;
    };
    let models = value
        .get(namespace)
        .and_then(|provider| provider.get("models"));
    let matched = entries
        .iter()
        .filter(|entry| models.and_then(|models| models.get(&entry.model)).is_some())
        .map(|entry| entry.model.clone())
        .take(8)
        .collect::<Vec<_>>();
    let unmatched = entries
        .iter()
        .filter(|entry| models.and_then(|models| models.get(&entry.model)).is_none())
        .map(|entry| entry.model.clone())
        .take(8)
        .collect::<Vec<_>>();
    if matched.is_empty() && !unmatched.is_empty() {
        CatalogSource::LiveNoMatch {
            namespace: namespace.to_string(),
            models: unmatched,
        }
    } else if !matched.is_empty() && !unmatched.is_empty() {
        CatalogSource::LivePartialMatch {
            namespace: namespace.to_string(),
            matched,
            unmatched,
        }
    } else {
        CatalogSource::Live
    }
}

pub(super) fn explicit_reasoning_efforts(model: &serde_json::Value) -> Option<Vec<ThinkingLevel>> {
    let efforts = (model.get("reasoning").and_then(serde_json::Value::as_bool) == Some(true))
        .then(|| {
            model
                .pointer("/reasoning_options")
                .and_then(serde_json::Value::as_array)
                .and_then(|options| {
                    options.iter().find_map(|option| {
                        (option.get("type").and_then(serde_json::Value::as_str) == Some("effort"))
                            .then(|| option.get("values"))
                            .flatten()
                            .and_then(serde_json::Value::as_array)
                    })
                })
        })
        .flatten()
        .or_else(|| {
            model
                .pointer("/reasoning/efforts")
                .and_then(serde_json::Value::as_array)
        })?;
    let levels = efforts
        .iter()
        .filter_map(serde_json::Value::as_str)
        .filter_map(|level| {
            (level == "none")
                .then_some(ThinkingLevel::Default)
                .or_else(|| level.parse().ok())
        })
        .collect::<Vec<_>>();
    let normalized = crate::thinking::normalize_thinking_levels(&levels);
    (normalized != crate::thinking::default_thinking_levels()).then_some(normalized)
}

pub(super) fn supports_reasoning(model: &serde_json::Value) -> bool {
    model
        .pointer("/reasoning/effort")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
        || model
            .get("reasoning")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
}
