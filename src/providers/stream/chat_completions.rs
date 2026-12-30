use super::*;
use serde_json::Value;

impl StreamParser {
    pub(super) fn chat_content_delta_from_event<'a>(&self, value: &'a Value) -> Option<&'a str> {
        sent(value, "/choices/0/delta/content")
            .or_else(|| sent(value, "/choices/0/message/content"))
            .and_then(Value::as_str)
    }

    fn complete_pending_chat_tool_calls(&mut self) -> anyhow::Result<Vec<ToolCall>> {
        let mut pending: Vec<_> = self
            .tool_calls
            .iter_mut()
            .filter(|pending| {
                pending.is_call
                    && !pending.emitted
                    && pending.source == ToolCallSource::ChatCompletions
            })
            .collect();
        for call in &pending {
            call.ensure_identified()?;
        }
        pending.sort_by_key(|pending| pending.position.unwrap_or(u64::MAX));
        let mut calls = Vec::new();
        for pending in pending {
            pending.complete_arguments()?;
            calls.extend(pending.emit());
        }
        Ok(calls)
    }

    pub(super) fn emit_completed_chat_tool_calls(
        &mut self,
        events: &mut Vec<ProviderEvent>,
    ) -> anyhow::Result<()> {
        let tool_calls = self.complete_pending_chat_tool_calls()?;
        if !tool_calls.is_empty() {
            events.push(ProviderEvent::ResponseItem(chat_tool_call_response_item(
                &tool_calls,
            )));
            events.extend(tool_calls.into_iter().map(ProviderEvent::ToolCall));
        }
        Ok(())
    }

    /// Takes the older function_call field. Some servers always send it: null, or an object without
    /// any content, is no call.
    fn collect_legacy_function_call(
        &mut self,
        function_call: &Value,
        calls: &mut Vec<ToolCall>,
        is_whole: bool,
    ) -> anyhow::Result<bool> {
        let text = |path: &str| sent(function_call, path).and_then(Value::as_str);
        let call_id = text("/id").or_else(|| text("/call_id"));
        let name = text("/name").filter(|name| !is_blank(name));
        let arguments = sent(function_call, "/arguments").map(arguments_as_text);

        let known = self
            .tool_calls
            .iter()
            .position(|pending| pending.fallback_id.is_some());
        let has_content = name.is_some()
            || call_id.is_some_and(|id| !is_blank(id))
            || arguments.as_ref().is_some_and(|text| !is_blank(text));
        if known.is_none() && !has_content {
            return Ok(false);
        }
        let mut semantic_progress = known.is_none();
        let index = known.unwrap_or_else(|| {
            self.tool_calls.push(PendingToolCall::legacy_function());
            self.tool_calls.len() - 1
        });
        let pending = &mut self.tool_calls[index];
        if let Some(call_id) = call_id {
            semantic_progress |= pending.set_id(call_id)?;
        }
        if let Some(name) = name {
            semantic_progress |= pending.set_name(name)?;
        }
        if let Some(arguments) = arguments {
            semantic_progress |= pending.add_arguments(&arguments, is_whole)?;
        }
        if is_whole {
            pending.complete_arguments()?;
        }
        if let Some(call) = pending.emit() {
            semantic_progress = true;
            calls.push(call);
        }
        Ok(semantic_progress)
    }

    pub(super) fn parse_chat_tool_calls(
        &mut self,
        value: &Value,
        calls: &mut Vec<ToolCall>,
    ) -> anyhow::Result<bool> {
        let mut semantic_progress = false;
        for (path, stage) in [
            ("/choices/0/delta", Stage::Part),
            ("/choices/0/message", Stage::Whole),
        ] {
            let Some(message) = sent(value, path) else {
                continue;
            };
            for item in message["tool_calls"].as_array().into_iter().flatten() {
                let position = item.get("index").and_then(Value::as_u64);
                let source = ToolCallSource::ChatCompletions;
                let (_, progress) = self.collect_tool_call(item, source, position, stage, calls)?;
                semantic_progress |= progress;
            }
            if let Some(function_call) = sent(message, "/function_call") {
                let is_whole = stage == Stage::Whole;
                semantic_progress |=
                    self.collect_legacy_function_call(function_call, calls, is_whole)?;
            }
        }
        Ok(semantic_progress)
    }
}

/// Whether the calls of a Chat response are complete with this finish reason. The older
/// function_call field has a reason of its own.
pub(super) fn finishes_chat_calls(reason: &str) -> bool {
    matches!(reason, "stop" | "tool_calls" | "function_call")
}

pub(super) fn chat_finish_reason(value: &Value) -> Option<&str> {
    value
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str)
}

pub(super) fn chat_tool_call_response_item(tool_calls: &[ToolCall]) -> Value {
    let tool_calls = tool_calls
        .iter()
        .map(|call| {
            serde_json::json!({
                "id": call.id,
                "type": "function",
                "function": {
                    "name": call.name,
                    "arguments": call.arguments.to_string(),
                }
            })
        })
        .collect::<Vec<_>>();
    serde_json::json!({
        "role": "assistant",
        "content": null,
        "tool_calls": tool_calls,
    })
}
