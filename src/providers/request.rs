use crate::{
    config::{ConfigError, EffectiveConfig},
    providers::{DEFAULT_CODEX_MODEL, OPENAI_CODEX_PROVIDER},
    thinking::ThinkingLevel,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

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

    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::Assistant,
            content: content.into(),
        }
    }

    pub fn tool(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::Tool,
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ProviderConversationItem {
    Message(ChatMessage),
    ResponseItem(Value),
    ToolResult(ProviderToolResult),
    LegacyReplayNote { event_type: String, content: String },
}

impl ProviderConversationItem {
    pub(crate) fn legacy_note_text(event_type: &str, content: &str) -> String {
        format!("Legacy session replay fallback (event_type={event_type}): {content}")
    }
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
    pub conversation_items: Vec<ProviderConversationItem>,
    pub stream: bool,
    pub tool_mode: ProviderToolMode,
    pub thinking_level: ThinkingLevel,
}

impl ProviderRequest {
    #[allow(dead_code)]
    pub fn new(model: impl Into<String>, messages: Vec<ChatMessage>) -> Self {
        Self::from_messages(model, messages, ProviderToolMode::Enabled)
    }

    pub fn new_without_tools(model: impl Into<String>, messages: Vec<ChatMessage>) -> Self {
        Self::from_messages(model, messages, ProviderToolMode::Disabled)
    }

    pub fn from_conversation(
        model: impl Into<String>,
        conversation_items: Vec<ProviderConversationItem>,
    ) -> Self {
        Self::from_conversation_with_tool_mode(model, conversation_items, ProviderToolMode::Enabled)
    }

    pub fn conversation_items(&self) -> &[ProviderConversationItem] {
        &self.conversation_items
    }

    pub fn tools_enabled(&self) -> bool {
        self.tool_mode == ProviderToolMode::Enabled
    }

    #[allow(dead_code)]
    pub fn with_response_items(mut self, response_items: Vec<Value>) -> Self {
        self.response_items = response_items;
        self.refresh_conversation_from_compat_fields();
        self
    }

    #[allow(dead_code)]
    pub fn with_tool_results(mut self, tool_results: Vec<ProviderToolResult>) -> Self {
        self.tool_results = tool_results;
        self.refresh_conversation_from_compat_fields();
        self
    }

    pub fn with_thinking_level(mut self, thinking_level: ThinkingLevel) -> Self {
        self.thinking_level = thinking_level;
        self
    }

    fn from_messages(
        model: impl Into<String>,
        messages: Vec<ChatMessage>,
        tool_mode: ProviderToolMode,
    ) -> Self {
        let conversation_items = messages
            .iter()
            .cloned()
            .map(ProviderConversationItem::Message)
            .collect();
        Self {
            model: model.into(),
            messages,
            response_items: Vec::new(),
            tool_results: Vec::new(),
            conversation_items,
            stream: true,
            tool_mode,
            thinking_level: ThinkingLevel::Default,
        }
    }

    fn from_conversation_with_tool_mode(
        model: impl Into<String>,
        conversation_items: Vec<ProviderConversationItem>,
        tool_mode: ProviderToolMode,
    ) -> Self {
        let mut request = Self {
            model: model.into(),
            messages: Vec::new(),
            response_items: Vec::new(),
            tool_results: Vec::new(),
            conversation_items,
            stream: true,
            tool_mode,
            thinking_level: ThinkingLevel::Default,
        };
        request.refresh_compat_fields_from_conversation();
        request
    }

    fn refresh_conversation_from_compat_fields(&mut self) {
        self.conversation_items = self
            .messages
            .iter()
            .cloned()
            .map(ProviderConversationItem::Message)
            .chain(
                self.response_items
                    .iter()
                    .cloned()
                    .map(ProviderConversationItem::ResponseItem),
            )
            .chain(
                self.tool_results
                    .iter()
                    .cloned()
                    .map(ProviderConversationItem::ToolResult),
            )
            .collect();
    }

    fn refresh_compat_fields_from_conversation(&mut self) {
        self.messages.clear();
        self.response_items.clear();
        self.tool_results.clear();
        for item in &self.conversation_items {
            match item {
                ProviderConversationItem::Message(message) => self.messages.push(message.clone()),
                ProviderConversationItem::ResponseItem(item) => {
                    self.response_items.push(item.clone())
                }
                ProviderConversationItem::ToolResult(result) => {
                    self.response_items
                        .push(provider_tool_result_response_item(result));
                    self.tool_results.push(result.clone());
                }
                ProviderConversationItem::LegacyReplayNote { .. } => {}
            }
        }
    }
}

fn provider_tool_result_response_item(result: &ProviderToolResult) -> Value {
    json!({
        "type": "function_call_output",
        "call_id": result.call_id,
        "output": result.output,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{McPaths, ProviderCredential};

    #[test]
    fn provider_request_preserves_ordered_conversation_items() {
        let items = vec![
            ProviderConversationItem::Message(ChatMessage::system("sys")),
            ProviderConversationItem::Message(ChatMessage::user("old")),
            ProviderConversationItem::ResponseItem(json!({
                "type": "function_call",
                "call_id": "call_1",
                "name": "read",
                "arguments": "{}"
            })),
            ProviderConversationItem::ToolResult(ProviderToolResult {
                call_id: "call_1".to_string(),
                tool_name: "read".to_string(),
                success: true,
                output: "ok".to_string(),
            }),
            ProviderConversationItem::Message(ChatMessage::user("new")),
        ];
        let request = ProviderRequest::from_conversation("model", items.clone());
        assert_eq!(request.conversation_items(), items.as_slice());
        assert_eq!(request.messages.len(), 3);
        assert_eq!(request.response_items.len(), 2);
        assert_eq!(request.tool_results.len(), 1);
    }

    #[test]
    fn provider_request_compat_constructors_seed_conversation_items() {
        let request = ProviderRequest::new("model", vec![ChatMessage::user("hello")])
            .with_response_items(vec![json!({"type":"reasoning"})])
            .with_tool_results(vec![ProviderToolResult {
                call_id: "call_1".to_string(),
                tool_name: "read".to_string(),
                success: true,
                output: "ok".to_string(),
            }]);
        assert!(matches!(
            request.conversation_items()[0],
            ProviderConversationItem::Message(_)
        ));
        assert!(matches!(
            request.conversation_items()[1],
            ProviderConversationItem::ResponseItem(_)
        ));
        assert!(matches!(
            request.conversation_items()[2],
            ProviderConversationItem::ToolResult(_)
        ));
    }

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
