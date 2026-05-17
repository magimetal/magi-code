use super::{AgentOutputSink, AssistantTextSink};
use crate::{
    context::{estimate_messages_tokens, estimate_text_tokens},
    providers::ProviderRequest,
    sessions::{try_record_session_event, Session},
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
    let message_tokens = estimate_messages_tokens(&request.messages);
    let response_item_tokens: usize = request
        .response_items
        .iter()
        .map(|item| estimate_text_tokens(&item.to_string()) + 4)
        .sum();
    let tool_result_tokens: usize = request
        .tool_results
        .iter()
        .map(|result| {
            estimate_text_tokens(&result.call_id)
                + estimate_text_tokens(&result.tool_name)
                + estimate_text_tokens(&result.output)
                + 4
        })
        .sum();
    message_tokens
        .saturating_add(response_item_tokens)
        .saturating_add(tool_result_tokens)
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

    pub(super) fn flush_if_full(&mut self) {
        if self.text.len() >= ASSISTANT_CHUNK_BATCH_BYTES {
            self.flush();
        }
    }

    pub(super) fn flush(&mut self) {
        if self.text.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.text);
        try_record_session_event(
            self.session,
            self.cwd,
            "assistant_chunk",
            json!({"text": text}),
        );
    }
}
