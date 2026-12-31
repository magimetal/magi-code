use super::*;
use serde_json::Value;

impl StreamParser {
    pub(super) fn chat_content_delta_from_event<'a>(&self, value: &'a Value) -> Option<&'a str> {
        sent(value, "/choices/0/delta/content")
            .or_else(|| sent(value, "/choices/0/message/content"))
            .and_then(Value::as_str)
    }

    /// Completes the open Chat calls in the order of their positions, once the response says that
    /// they are complete. They wait for the end of the response.
    pub(super) fn complete_pending_chat_tool_calls(&mut self) -> anyhow::Result<()> {
        let mut pending: Vec<_> = self
            .tool_calls
            .iter_mut()
            .filter(|pending| {
                pending.is_call
                    && !pending.is_complete
                    && pending.source == ToolCallSource::ChatCompletions
            })
            .collect();
        for call in &pending {
            call.ensure_identified()?;
        }
        pending.sort_by_key(|pending| pending.position.unwrap_or(u64::MAX));
        let mut calls = Vec::new();
        for pending in pending {
            // The response completed without a cut, so its arguments are final.
            pending.complete_arguments().map_err(|error| {
                invalid_call(format_args!(
                    "{} has malformed arguments: {error}",
                    pending.label()
                ))
            })?;
            calls.extend(pending.complete());
        }
        self.ready_tool_calls
            .extend(calls.into_iter().map(|call| (call, true)));
        Ok(())
    }

    /// Takes the older function_call field. Some servers always send it: null, or an object without
    /// any content, is no call.
    fn collect_legacy_function_call(
        &mut self,
        function_call: &Value,
        is_whole: bool,
    ) -> anyhow::Result<bool> {
        let text = |path: &str| sent(function_call, path).and_then(Value::as_str);
        let call_id = text("/id").or_else(|| text("/call_id"));
        let name = text("/name").filter(|name| !is_blank(name));
        let arguments = sent(function_call, "/arguments").map(arguments_as_text);

        let known = self.tool_calls.iter().position(|pending| pending.is_legacy);
        let has_content = name.is_some()
            || call_id.is_some_and(|id| !is_blank(id))
            || arguments.as_ref().is_some_and(|text| !is_blank(text));
        if known.is_none() && !has_content {
            return Ok(false);
        }
        if known.is_none() && self.saw_terminal_completion {
            return Err(invalid_call(format_args!(
                "of the function_call field was declared after the response was complete"
            )));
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
            self.tool_calls[index].close_arguments();
        }
        Ok(semantic_progress)
    }

    pub(super) fn parse_chat_tool_calls(&mut self, value: &Value) -> anyhow::Result<bool> {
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
                let (_, progress) = self.collect_tool_call(item, source, position, stage)?;
                semantic_progress |= progress;
            }
            if let Some(function_call) = sent(message, "/function_call") {
                let is_whole = stage == Stage::Whole;
                semantic_progress |= self.collect_legacy_function_call(function_call, is_whole)?;
            }
        }
        self.ensure_one_call_format()?;
        Ok(semantic_progress)
    }

    /// One response uses one format: the tool_calls field, the older function_call field or calls
    /// in its text. A call in two of them could run twice.
    pub(super) fn ensure_one_call_format(&self) -> anyhow::Result<()> {
        let has_legacy = self.tool_calls.iter().any(|pending| pending.is_legacy);
        let has_modern = self.tool_calls.iter().any(|pending| {
            pending.source == ToolCallSource::ChatCompletions
                && pending.is_call
                && !pending.is_legacy
        });
        let field = match (has_modern, has_legacy) {
            (true, true) => {
                return Err(invalid_call(format_args!(
                    "was sent in both the tool_calls and the function_call field"
                )));
            }
            (true, false) => "tool_calls",
            (false, true) => "function_call",
            (false, false) => return Ok(()),
        };
        if self.has_inline_calls {
            return Err(invalid_call(format_args!(
                "was sent in both the text and the {field} field"
            )));
        }
        Ok(())
    }
}

/// Whether the calls of a Chat response are complete with this finish reason. The older
/// function_call field has a reason of its own.
pub(super) fn finishes_chat_calls(reason: &str) -> bool {
    matches!(reason, "stop" | "tool_calls" | "function_call")
}

/// The finish reason of a Chat chunk. A blank one is a missing one.
pub(super) fn chat_finish_reason(value: &Value) -> Option<&str> {
    value
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str)
        .filter(|reason| !is_blank(reason))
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
