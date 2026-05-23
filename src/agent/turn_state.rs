use std::collections::{HashMap, HashSet};

use crate::providers::{ChatMessage, ProviderConversationItem, ProviderToolResult, ToolCall};

use super::tool_continuation::{function_call_item, ToolCallFingerprint};

#[derive(Debug, Default)]
pub(super) struct AgentTurnState {
    current_turn_items: Vec<ProviderConversationItem>,
    current_request_tool_results: Vec<ProviderToolResult>,
    current_assistant_segment: String,
    current_assistant_replay_pending: String,
    seen_tool_calls: HashSet<ToolCallFingerprint>,
    seen_tool_call_ids: HashMap<String, ToolCallFingerprint>,
    iteration: usize,
}

impl AgentTurnState {
    pub(super) fn request_items(&self) -> Vec<ProviderConversationItem> {
        self.current_turn_items.clone()
    }

    pub(super) fn request_tool_results(&self) -> Vec<ProviderToolResult> {
        self.current_request_tool_results.clone()
    }

    pub(super) fn iteration(&self) -> usize {
        self.iteration
    }

    pub(super) fn push_assistant_delta(&mut self, delta: &str) {
        self.current_assistant_segment.push_str(delta);
        self.current_assistant_replay_pending.push_str(delta);
    }

    pub(super) fn assistant_segment(&self) -> &str {
        &self.current_assistant_segment
    }

    pub(super) fn push_response_item(&mut self, item: serde_json::Value) {
        self.flush_pending_assistant_replay();
        self.current_turn_items
            .push(ProviderConversationItem::ResponseItem(item));
    }

    pub(super) fn prepare_tool_turn(&mut self) {
        if !self.current_assistant_segment.is_empty() {
            self.flush_pending_assistant_replay();
        }
    }

    pub(super) fn register_tool_call(&mut self, call: &ToolCall) -> anyhow::Result<()> {
        let fingerprint = ToolCallFingerprint::from(call);
        if !call.id.trim().is_empty() {
            if let Some(existing) = self.seen_tool_call_ids.get(&call.id) {
                if existing != &fingerprint {
                    anyhow::bail!("conflicting duplicate tool call id: {}", call.id);
                }
            } else {
                self.seen_tool_call_ids
                    .insert(call.id.clone(), fingerprint.clone());
            }
        }
        if !self.seen_tool_calls.insert(fingerprint) {
            anyhow::bail!("duplicate tool call suppressed");
        }
        Ok(())
    }

    pub(super) fn append_function_call_if_missing(&mut self, call: &ToolCall) {
        if !self.has_function_call_item(&call.id) {
            self.current_turn_items
                .push(ProviderConversationItem::ResponseItem(function_call_item(
                    call,
                )));
        }
    }

    pub(super) fn append_tool_result(&mut self, provider_result: ProviderToolResult) {
        self.current_turn_items
            .push(ProviderConversationItem::ToolResult(provider_result));
    }

    pub(super) fn finish_tool_iteration(
        &mut self,
        next_request_tool_results: Vec<ProviderToolResult>,
    ) {
        self.current_request_tool_results = next_request_tool_results;
        self.current_assistant_segment.clear();
        self.current_assistant_replay_pending.clear();
        self.iteration += 1;
    }

    fn flush_pending_assistant_replay(&mut self) {
        if self.current_assistant_replay_pending.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.current_assistant_replay_pending);
        self.current_turn_items
            .push(ProviderConversationItem::Message(ChatMessage::assistant(
                text,
            )));
    }

    fn has_function_call_item(&self, call_id: &str) -> bool {
        self.current_turn_items.iter().any(|item| match item {
            ProviderConversationItem::ResponseItem(value) => {
                value.get("type").and_then(serde_json::Value::as_str) == Some("function_call")
                    && value.get("call_id").and_then(serde_json::Value::as_str) == Some(call_id)
            }
            _ => false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read_call(id: &str) -> ToolCall {
        ToolCall {
            id: id.to_string(),
            name: "read".to_string(),
            arguments: json!({"path":"file.txt"}),
        }
    }

    #[test]
    fn response_item_flushes_pending_assistant_replay_first() {
        let mut state = AgentTurnState::default();
        let item = json!({"type":"function_call", "call_id":"call_1"});

        state.push_assistant_delta("I'll read.");
        state.push_response_item(item.clone());

        assert!(matches!(
            &state.current_turn_items[0],
            ProviderConversationItem::Message(message)
                if message.content == "I'll read."
        ));
        assert_eq!(
            state.current_turn_items[1],
            ProviderConversationItem::ResponseItem(item)
        );
    }

    #[test]
    fn duplicate_registration_blocks_replayed_tool_call_before_state_append() {
        let mut state = AgentTurnState::default();
        let call = read_call("call_1");

        state.register_tool_call(&call).unwrap();
        let error = state.register_tool_call(&call).unwrap_err().to_string();

        assert_eq!(error, "duplicate tool call suppressed");
        assert!(state.current_turn_items.is_empty());
    }

    #[test]
    fn existing_provider_function_call_item_is_not_duplicated() {
        let mut state = AgentTurnState::default();
        let call = read_call("call_1");
        let item = function_call_item(&call);

        state.push_response_item(item);
        state.append_function_call_if_missing(&call);

        let function_call_count = state
            .current_turn_items
            .iter()
            .filter(|item| matches!(item, ProviderConversationItem::ResponseItem(value) if value["call_id"] == "call_1"))
            .count();
        assert_eq!(function_call_count, 1);
    }
}
