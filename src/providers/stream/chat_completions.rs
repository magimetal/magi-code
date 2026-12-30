use super::*;
use serde_json::Value;

impl StreamParser {
    pub(super) fn chat_content_delta_from_event<'a>(&self, value: &'a Value) -> Option<&'a str> {
        value
            .pointer("/choices/0/delta/content")
            .or_else(|| value.pointer("/choices/0/message/content"))
            .and_then(Value::as_str)
    }

    pub(super) fn complete_pending_chat_tool_calls(
        &mut self,
    ) -> anyhow::Result<(Vec<ToolCall>, bool)> {
        let mut pending: Vec<_> = self
            .tool_calls
            .iter_mut()
            .filter(|pending| !pending.emitted && pending.source == ToolCallSource::ChatCompletions)
            .collect();
        for call in &pending {
            call.ensure_identified()?;
        }
        pending.sort_by_key(|pending| pending.position.unwrap_or(u64::MAX));
        let mut calls = Vec::new();
        for pending in pending {
            calls.extend(pending.complete()?);
        }
        let semantic_progress = !calls.is_empty();
        Ok((calls, semantic_progress))
    }

    pub(super) fn emit_completed_chat_tool_calls(
        &mut self,
        events: &mut Vec<ProviderEvent>,
    ) -> anyhow::Result<bool> {
        let (tool_calls, progress) = self.complete_pending_chat_tool_calls()?;
        if !tool_calls.is_empty() {
            events.push(ProviderEvent::ResponseItem(chat_tool_call_response_item(
                &tool_calls,
            )));
            events.extend(tool_calls.into_iter().map(ProviderEvent::ToolCall));
        }
        Ok(progress)
    }

    pub(super) fn collect_legacy_function_call(
        &mut self,
        function_call: &Value,
        calls: &mut Vec<ToolCall>,
        event_is_complete: bool,
        raw_arguments_can_complete: bool,
    ) -> anyhow::Result<bool> {
        let call_id = function_call
            .get("id")
            .or_else(|| function_call.get("call_id"))
            .and_then(Value::as_str);
        let name = function_call
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty());
        let raw_arguments = function_call.get("arguments");

        let known = self
            .tool_calls
            .iter()
            .position(|pending| pending.fallback_id.is_some());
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
        if let Some(arguments) = raw_arguments {
            let arguments_text = arguments_as_text(arguments);
            if raw_arguments_can_complete {
                if Self::set_tool_arguments_text(pending, arguments_text)? {
                    semantic_progress = true;
                }
            } else if Self::push_tool_arguments_delta(pending, &arguments_text)? {
                semantic_progress = true;
            }
        }
        let is_complete =
            event_is_complete || (raw_arguments_can_complete && raw_arguments.is_some());
        if is_complete && let Some(call) = pending.complete()? {
            semantic_progress = true;
            calls.push(call);
        }
        Ok(semantic_progress)
    }

    fn collect_chat_tool_call(
        &mut self,
        item: &Value,
        calls: &mut Vec<ToolCall>,
        is_whole: bool,
    ) -> anyhow::Result<bool> {
        let position = item.get("index").and_then(Value::as_u64);
        let source = ToolCallSource::ChatCompletions;
        self.collect_tool_call(item, source, position, is_whole, is_whole, calls)
    }

    pub(super) fn parse_chat_tool_calls(
        &mut self,
        value: &Value,
        calls: &mut Vec<ToolCall>,
    ) -> anyhow::Result<bool> {
        let mut semantic_progress = false;
        if let Some(tool_calls) = value
            .pointer("/choices/0/delta/tool_calls")
            .and_then(Value::as_array)
        {
            for item in tool_calls {
                semantic_progress |= self.collect_chat_tool_call(item, calls, false)?;
            }
        }
        if let Some(tool_calls) = value
            .pointer("/choices/0/message/tool_calls")
            .and_then(Value::as_array)
        {
            for item in tool_calls {
                semantic_progress |= self.collect_chat_tool_call(item, calls, true)?;
            }
        }
        if let Some(function_call) = value.pointer("/choices/0/delta/function_call") {
            semantic_progress |=
                self.collect_legacy_function_call(function_call, calls, false, false)?;
        }
        if let Some(function_call) = value.pointer("/choices/0/message/function_call") {
            semantic_progress |=
                self.collect_legacy_function_call(function_call, calls, true, true)?;
        }
        Ok(semantic_progress)
    }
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
