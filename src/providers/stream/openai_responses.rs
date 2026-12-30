use super::*;
use serde_json::Value;

impl StreamParser {
    pub(super) fn text_delta_from_event<'a>(
        &self,
        value: &'a Value,
        item_type: &str,
    ) -> Option<&'a str> {
        value
            .pointer("/delta")
            .or_else(|| value.pointer("/response/output_text/delta"))
            .or_else(|| value.pointer("/delta/text"))
            .and_then(Value::as_str)
            .or_else(|| {
                if self.emitted_text_delta || is_final_text_event(item_type) {
                    None
                } else {
                    value.pointer("/text").and_then(Value::as_str)
                }
            })
    }

    pub(super) fn parse_response_items(&mut self, value: &Value, item_type: &str) -> Vec<Value> {
        let mut items = Vec::new();
        if matches!(
            item_type,
            "response.output_item.done" | "response.function_call_arguments.done"
        ) && let Some(item) = value.pointer("/item")
        {
            self.collect_response_item(item, response_position(value), &mut items);
        }
        for list in ["/response/output", "/output"] {
            for item in value
                .pointer(list)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                self.collect_response_item(item, None, &mut items);
            }
        }
        self.collect_response_item(value, response_position(value), &mut items);
        items
    }

    fn collect_response_item(
        &mut self,
        value: &Value,
        position: Option<u64>,
        items: &mut Vec<Value>,
    ) {
        let is_new = match value.get("type").and_then(Value::as_str) {
            Some("reasoning") => {
                let Some(key) = response_item_key(value) else {
                    return;
                };
                let summary = reasoning_summary_text(value).unwrap_or_default();
                self.completed_reasoning_summary_keys
                    .get(&key)
                    .is_none_or(|previous| previous != &summary)
            }
            Some("function_call") => self.is_first_item_of_call(value, position),
            _ => false,
        };
        if is_new {
            items.push(value.clone());
        }
    }

    pub(super) fn parse_response_tool_calls(
        &mut self,
        value: &Value,
        calls: &mut Vec<ToolCall>,
    ) -> anyhow::Result<bool> {
        let source = ToolCallSource::Responses;
        let position = response_position(value);
        let event_type = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let is_complete = matches!(
            event_type,
            "response.output_item.done" | "response.function_call_arguments.done"
        );
        let mut semantic_progress = if let Some(item) = value.pointer("/item") {
            let is_whole = event_type != "response.output_item.added";
            self.collect_tool_call(item, source, position, is_complete, is_whole, calls)?
        } else {
            self.collect_tool_call(value, source, position, is_complete, true, calls)?
        };
        for list in ["/response/output", "/output"] {
            if let Some(output) = value.pointer(list).and_then(Value::as_array) {
                semantic_progress |= self.collect_final_output(output, calls)?;
            }
        }
        for item in value
            .pointer("/tool_calls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let position = response_position(item);
            semantic_progress |=
                self.collect_tool_call(item, source, position, true, true, calls)?;
        }
        Ok(semantic_progress)
    }

    /// The final output repeats the streamed calls. Servers can leave items out or change their
    /// order, so its positions prove nothing. It can add calls, but not in place of a streamed one.
    fn collect_final_output(
        &mut self,
        output: &[Value],
        calls: &mut Vec<ToolCall>,
    ) -> anyhow::Result<bool> {
        let streamed = self.response_call_ids();
        let mut semantic_progress = false;
        for item in output {
            semantic_progress |=
                self.collect_tool_call(item, ToolCallSource::Responses, None, true, true, calls)?;
        }
        let listed: Vec<_> = output
            .iter()
            .filter(|item| item["type"] == "function_call")
            .filter_map(|item| item["call_id"].as_str())
            .collect();
        let missing = streamed.iter().find(|id| !listed.contains(&id.as_str()));
        let added = listed
            .iter()
            .find(|id| !streamed.iter().any(|known| known == *id));
        if let (Some(missing), Some(added)) = (missing, added) {
            return Err(ProviderError::invalid_response(format!(
                "provider tool call {missing} was replaced by {added} in the final response; no tool of this response was run"
            ))
            .into());
        }
        Ok(semantic_progress)
    }
}

fn response_position(value: &Value) -> Option<u64> {
    value
        .get("output_index")
        .or_else(|| value.get("index"))
        .and_then(Value::as_u64)
}

pub(super) fn is_final_text_event(item_type: &str) -> bool {
    matches!(
        item_type,
        "response.output_text.done" | "response.output_item.done" | "response.completed"
    )
}

pub(super) fn is_whole_response_completion(value: &Value, item_type: &str) -> bool {
    item_type == "response.completed" || response_status(value) == Some("completed")
}

pub(super) fn is_whole_response_failure(value: &Value, item_type: &str) -> bool {
    matches!(item_type, "response.failed" | "response.incomplete")
        || matches!(response_status(value), Some("failed" | "incomplete"))
}

const MAX_WHOLE_RESPONSE_FAILURE_DETAIL_CHARS: usize = 400;

pub(super) fn whole_response_failure_detail(value: &Value) -> Option<String> {
    let response_error = value.pointer("/response/error");
    let code = response_error
        .and_then(|error| error.get("code"))
        .and_then(Value::as_str)
        .or_else(|| value.pointer("/error/code").and_then(Value::as_str))
        .map(crate::output::redact_sensitive_text);
    let message = response_error
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
        .or_else(|| value.pointer("/error/message").and_then(Value::as_str))
        .map(crate::output::redact_sensitive_text);
    let param = response_error
        .and_then(|error| error.get("param"))
        .and_then(Value::as_str)
        .map(crate::output::redact_sensitive_text);
    let incomplete_reason = value
        .pointer("/response/incomplete_details/reason")
        .and_then(Value::as_str)
        .map(crate::output::redact_sensitive_text);

    let mut parts = Vec::new();
    if let Some(code) = code {
        parts.push(format!("code={code}"));
    }
    if let Some(message) = message {
        parts.push(format!("message={message:?}"));
    }
    if let Some(param) = param {
        parts.push(format!("param={param}"));
    }
    if let Some(reason) = incomplete_reason {
        parts.push(format!("incomplete_reason={reason}"));
    }

    let detail = parts.join(" ");
    (!detail.is_empty()).then(|| {
        detail
            .chars()
            .take(MAX_WHOLE_RESPONSE_FAILURE_DETAIL_CHARS)
            .collect()
    })
}

pub(super) fn response_status(value: &Value) -> Option<&str> {
    value
        .pointer("/response/status")
        .and_then(Value::as_str)
        .or_else(|| {
            let is_response_object = matches!(
                value.get("type").and_then(Value::as_str),
                Some("response" | "response.completed" | "response.failed" | "response.incomplete")
            ) || value.get("object").and_then(Value::as_str)
                == Some("response");
            is_response_object
                .then(|| value.get("status").and_then(Value::as_str))
                .flatten()
        })
}

pub(super) fn response_item_key(item: &Value) -> Option<String> {
    item.get("id")
        .and_then(Value::as_str)
        .map(|id| format!("id:{id}"))
        .or_else(|| {
            item.get("call_id")
                .and_then(Value::as_str)
                .map(|call_id| format!("call:{call_id}"))
        })
}
