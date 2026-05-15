use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ProviderEvent {
    TextDelta(String),
    ToolCall(ToolCall),
    ResponseItem(Value),
    Usage(Usage),
    Done,
}

#[derive(Debug, Default)]
pub(crate) struct StreamParser {
    event_buffer: String,
    tool_calls: BTreeMap<String, PendingToolCall>,
    emitted_response_item_keys: BTreeSet<String>,
    emitted_text_delta: bool,
}

#[derive(Debug, Default)]
struct PendingToolCall {
    call_id: Option<String>,
    name: Option<String>,
    arguments_text: String,
    emitted: bool,
}

impl StreamParser {
    pub(crate) fn push_chunk(&mut self, chunk: &str) -> Vec<ProviderEvent> {
        self.event_buffer.push_str(chunk);
        let mut events = Vec::new();
        while let Some(boundary) = self.event_buffer.find("\n\n") {
            let raw_event = self.event_buffer[..boundary].to_string();
            self.event_buffer.drain(..boundary + 2);
            if let Some(data) = sse_data(&raw_event) {
                events.extend(self.parse_data_event(&data));
            }
        }
        events
    }

    pub(crate) fn finish(&mut self) -> Vec<ProviderEvent> {
        if self.event_buffer.trim().is_empty() {
            return Vec::new();
        }
        let raw_event = std::mem::take(&mut self.event_buffer);
        sse_data(&raw_event)
            .map(|data| self.parse_data_event(&data))
            .unwrap_or_default()
    }

    fn parse_data_event(&mut self, data: &str) -> Vec<ProviderEvent> {
        let mut events = Vec::new();
        if data == "[DONE]" {
            events.push(ProviderEvent::Done);
            return events;
        }
        let Ok(value) = serde_json::from_str::<Value>(data) else {
            return events;
        };
        let item_type = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !matches!(item_type, "response.function_call_arguments.delta") {
            if let Some(delta) = self.text_delta_from_event(&value, item_type) {
                self.emitted_text_delta = true;
                events.push(ProviderEvent::TextDelta(delta.to_string()));
            }
        }
        events.extend(
            self.parse_response_items(&value, item_type)
                .into_iter()
                .map(ProviderEvent::ResponseItem),
        );
        events.extend(
            self.parse_tool_calls(&value)
                .into_iter()
                .map(ProviderEvent::ToolCall),
        );
        if let Some(usage) = parse_usage(&value) {
            events.push(ProviderEvent::Usage(usage));
        }
        events
    }

    fn text_delta_from_event<'a>(&self, value: &'a Value, item_type: &str) -> Option<&'a str> {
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

    fn parse_response_items(&mut self, value: &Value, item_type: &str) -> Vec<Value> {
        let mut items = Vec::new();
        if matches!(
            item_type,
            "response.output_item.done" | "response.function_call_arguments.done"
        ) {
            if let Some(item) = value.pointer("/item") {
                self.collect_response_item(item, &mut items);
            }
        }
        if let Some(output) = value.pointer("/response/output").and_then(Value::as_array) {
            for item in output {
                self.collect_response_item(item, &mut items);
            }
        }
        if let Some(output) = value.pointer("/output").and_then(Value::as_array) {
            for item in output {
                self.collect_response_item(item, &mut items);
            }
        }
        self.collect_response_item(value, &mut items);
        items
    }

    fn collect_response_item(&mut self, value: &Value, items: &mut Vec<Value>) {
        let item_type = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !matches!(item_type, "function_call" | "reasoning") {
            return;
        }
        let Some(key) = response_item_key(value) else {
            return;
        };
        if self.emitted_response_item_keys.insert(key) {
            items.push(value.clone());
        }
    }

    fn parse_tool_calls(&mut self, value: &Value) -> Vec<ToolCall> {
        let mut calls = Vec::new();
        self.collect_tool_call(value, &mut calls);
        if let Some(item) = value.pointer("/item") {
            self.collect_tool_call(item, &mut calls);
        }
        if let Some(output) = value.pointer("/response/output").and_then(Value::as_array) {
            for item in output {
                self.collect_tool_call(item, &mut calls);
            }
        }
        if let Some(output) = value.pointer("/output").and_then(Value::as_array) {
            for item in output {
                self.collect_tool_call(item, &mut calls);
            }
        }
        if let Some(tool_calls) = value.pointer("/tool_calls").and_then(Value::as_array) {
            for item in tool_calls {
                self.collect_tool_call(item, &mut calls);
            }
        }
        calls
    }

    fn collect_tool_call(&mut self, value: &Value, calls: &mut Vec<ToolCall>) {
        let item_type = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let function = value.get("function");
        let item_id = value
            .get("item_id")
            .or_else(|| value.get("id"))
            .and_then(Value::as_str);
        let call_id = value
            .get("call_id")
            .or_else(|| function.and_then(|function| function.get("call_id")))
            .and_then(Value::as_str);
        let key = item_id.or(call_id);
        let name = value
            .get("name")
            .or_else(|| function.and_then(|function| function.get("name")))
            .and_then(Value::as_str);
        let raw_arguments = value
            .get("arguments")
            .or_else(|| function.and_then(|function| function.get("arguments")));

        if matches!(item_type, "response.function_call_arguments.delta") {
            if let (Some(key), Some(delta)) = (key, value.get("delta").and_then(Value::as_str)) {
                self.tool_calls
                    .entry(key.to_string())
                    .or_default()
                    .arguments_text
                    .push_str(delta);
            }
            return;
        }

        if let Some(key) = key {
            let pending = self.tool_calls.entry(key.to_string()).or_default();
            if let Some(call_id) = call_id {
                pending.call_id = Some(call_id.to_string());
            }
            if pending.call_id.is_none() && key.starts_with("call_") {
                pending.call_id = Some(key.to_string());
            }
            if let Some(name) = name {
                pending.name = Some(name.to_string());
            }
            if let Some(arguments) = raw_arguments {
                pending.arguments_text = arguments_as_text(arguments);
            }
            let has_arguments = !pending.arguments_text.trim().is_empty();
            let is_complete = matches!(
                item_type,
                "response.output_item.done" | "response.function_call_arguments.done"
            ) || (raw_arguments.is_some() && has_arguments);
            if is_complete && !pending.emitted {
                if let (Some(call_id), Some(name), Some(arguments)) = (
                    pending.call_id.clone(),
                    pending.name.clone(),
                    parse_arguments_text(&pending.arguments_text),
                ) {
                    pending.emitted = true;
                    calls.push(ToolCall {
                        id: call_id,
                        name,
                        arguments,
                    });
                }
            }
        }
    }
}

fn is_final_text_event(item_type: &str) -> bool {
    matches!(
        item_type,
        "response.output_text.done" | "response.output_item.done" | "response.completed"
    )
}

fn sse_data(raw_event: &str) -> Option<String> {
    let data = raw_event
        .lines()
        .filter_map(|line| line.strip_prefix("data:").map(str::trim))
        .collect::<Vec<_>>();
    (!data.is_empty()).then(|| data.join("\n"))
}

fn response_item_key(item: &Value) -> Option<String> {
    item.get("id")
        .and_then(Value::as_str)
        .map(|id| format!("id:{id}"))
        .or_else(|| {
            item.get("call_id")
                .and_then(Value::as_str)
                .map(|call_id| format!("call:{call_id}"))
        })
}

fn arguments_as_text(arguments: &Value) -> String {
    match arguments {
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}

fn parse_arguments_text(text: &str) -> Option<Value> {
    if text.trim().is_empty() {
        return Some(Value::Object(Default::default()));
    }
    serde_json::from_str::<Value>(text)
        .ok()
        .or_else(|| Some(json!({"raw": text})))
}

fn parse_usage(value: &Value) -> Option<Usage> {
    let usage = value
        .pointer("/usage")
        .or_else(|| value.pointer("/response/usage"))?;
    let input = usage
        .get("input_tokens")
        .or_else(|| usage.get("prompt_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let output = usage
        .get("output_tokens")
        .or_else(|| usage.get("completion_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let cache_read = usage
        .get("input_tokens_details")
        .and_then(|details| details.get("cached_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let cache_write = usage
        .get("cache_write_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let total = usage
        .get("total_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(input + output);
    Some(Usage {
        input,
        output,
        cache_read,
        cache_write,
        total,
    })
}
