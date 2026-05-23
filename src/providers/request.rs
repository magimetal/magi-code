use crate::{
    config::{ConfigError, EffectiveConfig},
    providers::{DEFAULT_CODEX_MODEL, OPENAI_CODEX_PROVIDER},
    thinking::ThinkingLevel,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSelection {
    pub provider: String,
    pub model: String,
}

impl ProviderSelection {
    pub fn from_config(config: &EffectiveConfig) -> Result<Self, ConfigError> {
        let provider = config
            .provider
            .clone()
            .unwrap_or_else(|| OPENAI_CODEX_PROVIDER.to_string());
        let model = config
            .model
            .clone()
            .unwrap_or_else(|| DEFAULT_CODEX_MODEL.to_string());
        if !config.auth_state().is_ready() {
            return Err(ConfigError::missing_auth(&provider));
        }
        Ok(Self { provider, model })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum MessageRole {
    System,
    User,
    Assistant,
    Tool,
}

impl MessageRole {
    pub(crate) fn as_api_str(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: MessageRole,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::System,
            content: content.into(),
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::User,
            content: content.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderToolResult {
    pub call_id: String,
    pub tool_name: String,
    pub success: bool,
    pub output: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderToolMode {
    Enabled,
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub response_items: Vec<Value>,
    pub tool_results: Vec<ProviderToolResult>,
    pub stream: bool,
    pub tool_mode: ProviderToolMode,
    pub thinking_level: ThinkingLevel,
}

impl ProviderRequest {
    pub fn new(model: impl Into<String>, messages: Vec<ChatMessage>) -> Self {
        Self {
            model: model.into(),
            messages,
            response_items: Vec::new(),
            tool_results: Vec::new(),
            stream: true,
            tool_mode: ProviderToolMode::Enabled,
            thinking_level: ThinkingLevel::Default,
        }
    }

    pub fn new_without_tools(model: impl Into<String>, messages: Vec<ChatMessage>) -> Self {
        Self {
            model: model.into(),
            messages,
            response_items: Vec::new(),
            tool_results: Vec::new(),
            stream: true,
            tool_mode: ProviderToolMode::Disabled,
            thinking_level: ThinkingLevel::Default,
        }
    }

    pub fn tools_enabled(&self) -> bool {
        self.tool_mode == ProviderToolMode::Enabled
    }

    pub fn with_response_items(mut self, response_items: Vec<Value>) -> Self {
        self.response_items = response_items;
        self
    }

    pub fn with_tool_results(mut self, tool_results: Vec<ProviderToolResult>) -> Self {
        self.tool_results = tool_results;
        self
    }

    pub fn with_thinking_level(mut self, thinking_level: ThinkingLevel) -> Self {
        self.thinking_level = thinking_level;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{McPaths, ProviderCredential};

    #[test]
    fn provider_selection_accepts_configured_no_auth_custom_provider() {
        let temp = tempfile::TempDir::new().unwrap();
        let mut custom_providers = std::collections::BTreeMap::new();
        custom_providers.insert(
            "local-ai".to_string(),
            crate::config::CustomProviderConfig {
                label: "Local AI".to_string(),
                base_url: "http://localhost:8080/v1".to_string(),
                api_key_env_var: None,
            },
        );
        let config = EffectiveConfig {
            provider: Some("local-ai".to_string()),
            model: Some("model-a".to_string()),
            no_color: false,
            file_autocomplete_respects_gitignore: true,
            custom_providers,
            thinking_level: crate::thinking::ThinkingLevel::Default,
            api_key: None,
            auth: Some(ProviderCredential::NoAuth),
            paths: McPaths::from_root(temp.path().join("mc")),
        };

        assert_eq!(
            ProviderSelection::from_config(&config).unwrap(),
            ProviderSelection {
                provider: "local-ai".to_string(),
                model: "model-a".to_string(),
            }
        );
    }

    #[test]
    fn provider_selection_rejects_codex_api_key() {
        let temp = tempfile::TempDir::new().unwrap();
        let config = EffectiveConfig {
            provider: Some(OPENAI_CODEX_PROVIDER.to_string()),
            model: Some(DEFAULT_CODEX_MODEL.to_string()),
            no_color: false,
            file_autocomplete_respects_gitignore: true,
            custom_providers: std::collections::BTreeMap::new(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            api_key: Some("not-for-codex".to_string()),
            auth: Some(ProviderCredential::ApiKey {
                key: "not-for-codex".to_string(),
            }),
            paths: McPaths::from_root(temp.path().join("mc")),
        };

        assert_eq!(
            ProviderSelection::from_config(&config),
            Err(ConfigError::missing_auth(OPENAI_CODEX_PROVIDER))
        );
    }
}
