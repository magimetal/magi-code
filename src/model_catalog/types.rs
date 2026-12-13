use crate::thinking::ThinkingLevel;
use std::fmt;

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

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct ModelCatalogServiceTier {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports_reasoning: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_cost: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_cost: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modalities: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_tiers: Option<Vec<ModelCatalogServiceTier>>,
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
            supports_reasoning: None,
            input_cost: None,
            output_cost: None,
            modalities: None,
            service_tiers: None,
        }
    }

    pub(crate) fn thinking_metadata(&self) -> crate::thinking::CatalogThinkingMetadata {
        crate::thinking::CatalogThinkingMetadata {
            reasoning_efforts: self.reasoning_efforts.clone(),
            supports_reasoning: self.supports_reasoning,
        }
    }

    pub fn new_codex(model: impl Into<String>) -> Self {
        // Keep this type independent from the provider implementation so provider catalog
        // parsers can depend on the shared catalog types without creating a module cycle.
        Self::new("openai-codex", model)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogForUi {
    pub entries: Vec<ModelCatalogEntry>,
    pub stale: bool,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogSource {
    Live,
    LiveNoMatch {
        namespace: String,
        models: Vec<String>,
    },
    FreshCache,
    LivePartialMatch {
        namespace: String,
        matched: Vec<String>,
        unmatched: Vec<String>,
    },
    StaleCache {
        diagnostic: String,
    },
}

impl CatalogSource {
    pub(super) fn notice(&self) -> Option<String> {
        match self {
            Self::Live => None,
            Self::LiveNoMatch { namespace, models } => Some(format!(
                "models.dev returned no match for namespace '{namespace}' and model(s): {}",
                models.join(", ")
            )),
            Self::LivePartialMatch {
                namespace,
                matched,
                unmatched,
            } => Some(format!(
                "models.dev partially matched namespace '{namespace}'; matched: {}, unmatched: {}",
                matched.join(", "),
                unmatched.join(", ")
            )),
            Self::FreshCache => None,
            Self::StaleCache { diagnostic } => Some(diagnostic.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogLoadResult {
    pub entries: Vec<ModelCatalogEntry>,
    pub source: CatalogSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CachePreference {
    /// Read persisted entries; never fetch or refresh credentials.
    CacheOnly,
    /// Reuse valid persisted entries; fetch only when the cache is missing or invalid.
    CacheFirst,
    /// Fetch live entries; retain cached entries as fallback on failure.
    RefreshAllowStale,
}
