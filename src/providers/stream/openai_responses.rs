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

    pub(super) fn parse_response_calls(
        &mut self,
        value: &Value,
        items: &mut Vec<Value>,
    ) -> anyhow::Result<bool> {
        let source = ToolCallSource::Responses;
        let event_type = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let is_announcement = event_type == "response.output_item.added";
        let is_done = matches!(
            event_type,
            "response.output_item.done" | "response.function_call_arguments.done"
        );
        let item = sent(value, "/item").unwrap_or(value);
        let is_whole = is_done || (!is_announcement && sent(item, "/arguments").is_some());
        let stage = if is_whole { Stage::Whole } else { Stage::Part };
        let (index, mut semantic_progress) =
            self.collect_tool_call(item, source, response_position(value), stage)?;
        if !is_announcement {
            self.collect_response_item(item, index, items);
        }
        for list in ["/response/output", "/output"] {
            if let Some(output) = value.pointer(list).and_then(Value::as_array) {
                semantic_progress |= self.collect_final_output(output, items)?;
            }
        }
        for item in value
            .pointer("/tool_calls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let position = response_position(item);
            let (_, progress) = self.collect_tool_call(item, source, position, Stage::Whole)?;
            semantic_progress |= progress;
        }
        Ok(semantic_progress)
    }

    /// The final output repeats the streamed calls. Servers can leave items out or change their
    /// order, so its positions prove nothing about which call an item is, nor about their order.
    /// It can add calls, but not in place of a streamed one. All of its items are matched before
    /// any call is released. Then their order is set apart from the matching: see
    /// order_final_calls.
    fn collect_final_output(
        &mut self,
        output: &[Value],
        items: &mut Vec<Value>,
    ) -> anyhow::Result<bool> {
        for pending in &mut self.tool_calls {
            pending.is_listed = false;
        }
        let streamed = self.tool_calls.len();
        let completed_from = self.ready_tool_calls.len();
        let mut semantic_progress = false;
        let mut indexes = vec![None; output.len()];
        // An item without an ID can only repeat a call that no other item names. An item without
        // arguments can only repeat a call that no item with arguments repeats.
        let mut order: Vec<_> = (0..output.len()).collect();
        order.sort_by_key(|&place| {
            let is_named = |path| {
                sent(&output[place], path)
                    .and_then(Value::as_str)
                    .is_some_and(|id| !is_blank(id))
            };
            let has_arguments = sent(&output[place], "/arguments")
                .is_some_and(|arguments| arguments.as_str().is_none_or(|text| !is_blank(text)));
            (!(is_named("/call_id") || is_named("/id")), !has_arguments)
        });
        for place in order {
            let source = ToolCallSource::Responses;
            let (index, progress) =
                self.collect_tool_call(&output[place], source, None, Stage::Final)?;
            indexes[place] = index;
            semantic_progress |= progress;
        }
        let order = self.order_final_calls(streamed, completed_from, &indexes);
        let (known, added) = self.tool_calls.split_at(streamed);
        let missing = known.iter().find(|call| {
            call.is_call && !call.is_listed && call.source == ToolCallSource::Responses
        });
        let added = added.iter().find(|call| call.is_call);
        if let (Some(missing), Some(added)) = (missing, added) {
            return Err(ProviderError::invalid_response(format!(
                "provider tool call {} was replaced by {} in the final response; no tool of this response was run",
                missing.label(),
                added.label()
            ))
            .into());
        }
        for place in order {
            self.collect_response_item(&output[place], indexes[place], items);
        }
        Ok(semantic_progress)
    }

    /// Hands on finished items for the history. index is the call that the item describes.
    fn collect_response_item(
        &mut self,
        item: &Value,
        index: Option<usize>,
        items: &mut Vec<Value>,
    ) {
        match item.get("type").and_then(Value::as_str) {
            Some("reasoning") => {
                let Some(key) = response_item_key(item) else {
                    return;
                };
                let summary = reasoning_summary_text(item).unwrap_or_default();
                if self.completed_reasoning_summary_keys.get(&key) != Some(&summary) {
                    items.push(item.clone());
                }
            }
            Some("function_call") => {
                items.extend(index.and_then(|index| self.finished_call_item(index, item)));
            }
            _ => {}
        }
    }
}

fn response_position(value: &Value) -> Option<u64> {
    sent(value, "/output_index")
        .or_else(|| sent(value, "/index"))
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
