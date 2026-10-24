use super::{ChatMessage, ProviderRequest, ProviderToolMode};

impl ProviderRequest {
    // Message-only baseline for profile_issue_379_repeated_setup_paths.
    pub fn new(model: impl Into<String>, messages: Vec<ChatMessage>) -> Self {
        Self::from_messages(model, messages, ProviderToolMode::Enabled)
    }
}
