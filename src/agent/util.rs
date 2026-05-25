use super::{AgentOutputSink, AssistantTextSink};
use crate::{
    context::{estimate_messages_tokens, estimate_text_tokens},
    providers::{ProviderConversationItem, ProviderRequest},
    sessions::{Session, SessionEventKind, try_record_session_event},
};
use serde_json::json;
use std::path::Path;

pub(super) struct AssistantOnlySink<'a> {
    pub(super) on_text_delta: &'a mut AssistantTextSink<'a>,
}

impl AgentOutputSink for AssistantOnlySink<'_> {
    fn assistant_delta(&mut self, text: &str) -> anyhow::Result<()> {
        (self.on_text_delta)(text)
    }

    fn tool_block(&mut self, _block: &str) -> anyhow::Result<()> {
        Ok(())
    }
}

pub(super) fn normalize_agent_identifier(value: String, fallback: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

pub(super) fn safe_error_message(error: &anyhow::Error) -> String {
    error
        .chain()
        .next()
        .map(ToString::to_string)
        .unwrap_or_else(|| "unknown error".to_string())
}

pub(super) fn estimate_provider_request_input_tokens(request: &ProviderRequest) -> usize {
    request
        .conversation_items()
        .iter()
        .map(estimate_conversation_item_tokens)
        .sum()
}

fn estimate_conversation_item_tokens(item: &ProviderConversationItem) -> usize {
    match item {
        ProviderConversationItem::Message(message) => {
            estimate_messages_tokens(std::slice::from_ref(message))
        }
        ProviderConversationItem::ResponseItem(item) => estimate_text_tokens(&item.to_string()) + 4,
        ProviderConversationItem::ToolResult(result) => {
            estimate_text_tokens(&result.call_id)
                + estimate_text_tokens(&result.tool_name)
                + estimate_text_tokens(&result.output)
                + 4
        }
        ProviderConversationItem::LegacyReplayNote {
            event_type,
            content,
        } => estimate_text_tokens(event_type) + estimate_text_tokens(content) + 4,
    }
}

const ASSISTANT_CHUNK_BATCH_BYTES: usize = 4 * 1024;

pub(super) struct AssistantChunkBatch<'a> {
    session: Option<&'a Session>,
    cwd: &'a Path,
    text: String,
}

impl<'a> AssistantChunkBatch<'a> {
    pub(super) fn new(session: Option<&'a Session>, cwd: &'a Path) -> Self {
        Self {
            session,
            cwd,
            text: String::new(),
        }
    }

    pub(super) fn push(&mut self, delta: &str) {
        self.text.push_str(delta);
    }

    pub(super) fn flush_if_full(&mut self) -> anyhow::Result<()> {
        if self.text.len() >= ASSISTANT_CHUNK_BATCH_BYTES {
            self.flush()?;
        }
        Ok(())
    }

    pub(super) fn flush(&mut self) -> anyhow::Result<()> {
        if self.text.is_empty() {
            return Ok(());
        }
        let text = std::mem::take(&mut self.text);
        try_record_session_event(
            self.session,
            self.cwd,
            SessionEventKind::AssistantChunk,
            json!({"text": text}),
        )
    }
}
