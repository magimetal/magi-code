use crate::providers::error::ProviderError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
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

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct StreamParseOutcome {
    pub(crate) events: Vec<ProviderEvent>,
    pub(crate) semantic_progress: bool,
}

#[derive(Debug, Default)]
pub(crate) struct StreamParser {
    event_buffer: String,
    tool_calls: BTreeMap<String, PendingToolCall>,
    chat_tool_call_indices: BTreeMap<String, String>,
    emitted_response_item_keys: BTreeSet<String>,
    emitted_text_delta: bool,
    saw_terminal_completion: bool,
    emitted_done: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct PendingToolCall {
    call_id: Option<String>,
    name: Option<String>,
    arguments_text: String,
    emitted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ParserSemanticState {
    tool_calls: BTreeMap<String, PendingToolCall>,
    chat_tool_call_indices: BTreeMap<String, String>,
    emitted_response_item_keys: BTreeSet<String>,
    emitted_text_delta: bool,
    saw_terminal_completion: bool,
    emitted_done: bool,
}

impl StreamParser {
    #[cfg(test)]
    pub(crate) fn push_chunk(&mut self, chunk: &str) -> anyhow::Result<Vec<ProviderEvent>> {
        Ok(self.push_chunk_outcome(chunk)?.events)
    }

    pub(crate) fn push_chunk_outcome(&mut self, chunk: &str) -> anyhow::Result<StreamParseOutcome> {
        self.event_buffer.push_str(chunk);
        let mut events = Vec::new();
        let mut semantic_progress = false;
        while let Some((boundary, boundary_len)) = next_sse_event_boundary(&self.event_buffer) {
            let raw_event = self.event_buffer[..boundary].to_string();
            self.event_buffer.drain(..boundary + boundary_len);
            if let Some(data) = sse_data(&raw_event) {
                let before = self.semantic_state();
                let parsed_events = self.parse_data_event(&data)?;
                let event_progress = !parsed_events.is_empty();
                events.extend(parsed_events);
                semantic_progress |= event_progress || before != self.semantic_state();
            }
        }
        Ok(StreamParseOutcome {
            events,
            semantic_progress,
        })
    }

    fn semantic_state(&self) -> ParserSemanticState {
        ParserSemanticState {
            tool_calls: self.tool_calls.clone(),
            chat_tool_call_indices: self.chat_tool_call_indices.clone(),
            emitted_response_item_keys: self.emitted_response_item_keys.clone(),
            emitted_text_delta: self.emitted_text_delta,
            saw_terminal_completion: self.saw_terminal_completion,
            emitted_done: self.emitted_done,
        }
    }

    pub(crate) fn finish(&mut self) -> anyhow::Result<Vec<ProviderEvent>> {
        if !self.event_buffer.trim().is_empty() {
            let raw_event = std::mem::take(&mut self.event_buffer);
            if let Some(data) = sse_data(&raw_event)
                && data == "[DONE]"
            {
                self.saw_terminal_completion = true;
                return Ok(self.done_event());
            }
            anyhow::bail!(
                "provider SSE stream ended with incomplete event buffer: {}",
                diagnostic_snippet(&raw_event)
            );
        }
        for (key, pending) in &self.tool_calls {
            if !pending.emitted && !pending.arguments_text.trim().is_empty() {
                serde_json::from_str::<Value>(&pending.arguments_text).map_err(|error| {
                    anyhow::anyhow!(
                        "provider SSE stream ended with incomplete tool call arguments for {key}: {error}: {}",
                        diagnostic_snippet(&pending.arguments_text)
                    )
                })?;
            }
        }
        if !self.saw_terminal_completion {
            return Err(ProviderError::stream_terminal(
                "missing provider stream completion before EOF",
            )
            .into());
        }
        Ok(Vec::new())
    }

    fn parse_data_event(&mut self, data: &str) -> anyhow::Result<Vec<ProviderEvent>> {
        let mut events = Vec::new();
        if data == "[DONE]" {
            self.saw_terminal_completion = true;
            return Ok(self.done_event());
        }
        let value = serde_json::from_str::<Value>(data).map_err(|error| {
            anyhow::anyhow!(
                "malformed provider SSE data JSON: {error}: {}",
                diagnostic_snippet(data)
            )
        })?;
        let item_type = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if is_whole_response_failure(&value, item_type) {
            return Err(ProviderError::stream_failed_incomplete(format!(
                "provider stream ended with failed or incomplete response: {}",
                diagnostic_snippet(data)
            ))
            .into());
        }
        let is_terminal_completion = is_whole_response_completion(&value, item_type);
        if !matches!(item_type, "response.function_call_arguments.delta")
            && let Some(delta) = self.text_delta_from_event(&value, item_type)
        {
            self.emitted_text_delta = true;
            events.push(ProviderEvent::TextDelta(delta.to_string()));
        }
        events.extend(
            self.parse_response_items(&value, item_type)
                .into_iter()
                .map(ProviderEvent::ResponseItem),
        );
        let tool_calls = self.parse_tool_calls(&value)?;
        if value
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
            == Some("tool_calls")
            && !tool_calls.is_empty()
        {
            events.push(ProviderEvent::ResponseItem(chat_tool_call_response_item(
                &tool_calls,
            )));
        }
        events.extend(tool_calls.into_iter().map(ProviderEvent::ToolCall));
        if let Some(usage) = parse_usage(&value) {
            events.push(ProviderEvent::Usage(usage));
        }
        if is_terminal_completion {
            self.saw_terminal_completion = true;
            events.extend(self.done_event());
        }
        Ok(events)
    }

    fn done_event(&mut self) -> Vec<ProviderEvent> {
        if self.emitted_done {
            Vec::new()
        } else {
            self.emitted_done = true;
            vec![ProviderEvent::Done]
        }
    }

    fn text_delta_from_event<'a>(&self, value: &'a Value, item_type: &str) -> Option<&'a str> {
        value
            .pointer("/delta")
            .or_else(|| value.pointer("/response/output_text/delta"))
            .or_else(|| value.pointer("/delta/text"))
            .or_else(|| value.pointer("/choices/0/delta/content"))
            .or_else(|| value.pointer("/choices/0/message/content"))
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
        ) && let Some(item) = value.pointer("/item")
        {
            self.collect_response_item(item, &mut items);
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

    fn parse_tool_calls(&mut self, value: &Value) -> anyhow::Result<Vec<ToolCall>> {
        let mut calls = Vec::new();
        let event_type = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let event_is_complete = matches!(
            event_type,
            "response.output_item.done" | "response.function_call_arguments.done"
        );
        self.collect_tool_call(value, &mut calls, event_is_complete, true)?;
        if let Some(item) = value.pointer("/item") {
            self.collect_tool_call(
                item,
                &mut calls,
                event_is_complete,
                !matches!(event_type, "response.output_item.added"),
            )?;
        }
        if let Some(output) = value.pointer("/response/output").and_then(Value::as_array) {
            for item in output {
                self.collect_tool_call(item, &mut calls, true, true)?;
            }
        }
        if let Some(output) = value.pointer("/output").and_then(Value::as_array) {
            for item in output {
                self.collect_tool_call(item, &mut calls, true, true)?;
            }
        }
        if let Some(tool_calls) = value.pointer("/tool_calls").and_then(Value::as_array) {
            for item in tool_calls {
                self.collect_tool_call(item, &mut calls, true, true)?;
            }
        }
        if let Some(tool_calls) = value
            .pointer("/choices/0/delta/tool_calls")
            .and_then(Value::as_array)
        {
            for item in tool_calls {
                self.collect_tool_call(item, &mut calls, false, false)?;
            }
        }
        if let Some(tool_calls) = value
            .pointer("/choices/0/message/tool_calls")
            .and_then(Value::as_array)
        {
            for item in tool_calls {
                self.collect_tool_call(item, &mut calls, true, true)?;
            }
        }
        if value
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
            == Some("tool_calls")
        {
            calls.extend(self.complete_pending_chat_tool_calls()?);
        }
        Ok(calls)
    }

    fn complete_pending_chat_tool_calls(&mut self) -> anyhow::Result<Vec<ToolCall>> {
        let mut calls = Vec::new();
        for pending in self.tool_calls.values_mut() {
            if pending.emitted {
                continue;
            }
            if let (Some(call_id), Some(name)) = (pending.call_id.clone(), pending.name.clone()) {
                let arguments = parse_arguments_text(&pending.arguments_text)?;
                pending.emitted = true;
                calls.push(ToolCall {
                    id: call_id,
                    name,
                    arguments,
                });
            }
        }
        Ok(calls)
    }

    fn collect_tool_call(
        &mut self,
        value: &Value,
        calls: &mut Vec<ToolCall>,
        event_is_complete: bool,
        raw_arguments_can_complete: bool,
    ) -> anyhow::Result<()> {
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
        let index_key = value
            .get("index")
            .and_then(Value::as_u64)
            .map(|index| format!("chat_index:{index}"));
        let key = item_id
            .map(ToString::to_string)
            .or_else(|| call_id.map(ToString::to_string))
            .or_else(|| {
                index_key
                    .as_ref()
                    .and_then(|index| self.chat_tool_call_indices.get(index).cloned())
            })
            .or_else(|| index_key.clone());
        if let (Some(index_key), Some(key)) = (&index_key, &key)
            && (item_id.is_some() || call_id.is_some())
        {
            self.chat_tool_call_indices
                .insert(index_key.clone(), key.clone());
        }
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
            return Ok(());
        }

        if let Some(key) = key {
            let pending = self.tool_calls.entry(key.to_string()).or_default();
            if let Some(call_id) = call_id {
                if let Some(existing) = &pending.call_id
                    && existing != call_id
                {
                    anyhow::bail!(
                        "conflicting duplicate provider tool call id for {key}: {existing} vs {call_id}"
                    );
                }
                pending.call_id = Some(call_id.to_string());
            }
            if pending.call_id.is_none() && key.starts_with("call_") {
                pending.call_id = Some(key.to_string());
            }
            if let Some(name) = name {
                if let Some(existing) = &pending.name
                    && existing != name
                {
                    anyhow::bail!(
                        "conflicting duplicate provider tool call name for {key}: {existing} vs {name}"
                    );
                }
                pending.name = Some(name.to_string());
            }
            if let Some(arguments) = raw_arguments {
                if raw_arguments_can_complete {
                    pending.arguments_text = arguments_as_text(arguments);
                } else {
                    pending
                        .arguments_text
                        .push_str(&arguments_as_text(arguments));
                }
            }
            let is_complete =
                event_is_complete || (raw_arguments_can_complete && raw_arguments.is_some());
            if is_complete
                && !pending.emitted
                && let (Some(call_id), Some(name)) = (pending.call_id.clone(), pending.name.clone())
            {
                let arguments = parse_arguments_text(&pending.arguments_text)?;
                pending.emitted = true;
                calls.push(ToolCall {
                    id: call_id,
                    name,
                    arguments,
                });
            }
        }
        Ok(())
    }
}

fn is_final_text_event(item_type: &str) -> bool {
    matches!(
        item_type,
        "response.output_text.done" | "response.output_item.done" | "response.completed"
    )
}

fn is_whole_response_completion(value: &Value, item_type: &str) -> bool {
    item_type == "response.completed" || response_status(value) == Some("completed")
}

fn is_whole_response_failure(value: &Value, item_type: &str) -> bool {
    matches!(item_type, "response.failed" | "response.incomplete")
        || matches!(response_status(value), Some("failed" | "incomplete"))
}

fn response_status(value: &Value) -> Option<&str> {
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

fn next_sse_event_boundary(buffer: &str) -> Option<(usize, usize)> {
    ["\r\n\r\n", "\n\r\n", "\r\n\n", "\n\n"]
        .into_iter()
        .filter_map(|boundary| buffer.find(boundary).map(|index| (index, boundary.len())))
        .min_by_key(|(index, _)| *index)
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

fn chat_tool_call_response_item(tool_calls: &[ToolCall]) -> Value {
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

fn arguments_as_text(arguments: &Value) -> String {
    match arguments {
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}

fn parse_arguments_text(text: &str) -> anyhow::Result<Value> {
    if text.trim().is_empty() {
        return Ok(Value::Object(Default::default()));
    }
    serde_json::from_str::<Value>(text).map_err(|error| {
        anyhow::anyhow!(
            "malformed non-empty provider tool call arguments: {error}: {}",
            diagnostic_snippet(text)
        )
    })
}

fn diagnostic_snippet(text: &str) -> String {
    let redacted = crate::output::redact_sensitive_text(text);
    let mut snippet = redacted.chars().take(200).collect::<String>();
    if redacted.chars().count() > 200 {
        snippet.push_str("...");
    }
    snippet.replace('\n', "\\n")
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stream_parser_accepts_crlf_framed_events() {
        let mut parser = StreamParser::default();
        let events = parser
            .push_chunk("data: {\"delta\":\"hello\"}\r\n\r\ndata: [DONE]\r\n\r\n")
            .unwrap();

        assert_eq!(
            events,
            vec![
                ProviderEvent::TextDelta("hello".to_string()),
                ProviderEvent::Done
            ]
        );
        assert_eq!(parser.finish().unwrap(), Vec::<ProviderEvent>::new());
    }

    #[test]
    fn stream_parser_accepts_mixed_line_endings() {
        let mut parser = StreamParser::default();
        let events = parser
            .push_chunk(concat!(
                "data: {\"delta\":\"one\"}\n\n",
                "data: {\"delta\":\"two\"}\r\n\r\n",
                "data: {\"delta\":\"three\"}\n\r\n",
                "data: [DONE]\r\n\n"
            ))
            .unwrap();

        assert_eq!(
            events,
            vec![
                ProviderEvent::TextDelta("one".to_string()),
                ProviderEvent::TextDelta("two".to_string()),
                ProviderEvent::TextDelta("three".to_string()),
                ProviderEvent::Done
            ]
        );
        assert_eq!(parser.finish().unwrap(), Vec::<ProviderEvent>::new());
    }

    #[test]
    fn stream_parser_reports_malformed_json() {
        let mut parser = StreamParser::default();
        let error = parser
            .push_chunk("data: {bad}\n\n")
            .unwrap_err()
            .to_string();
        assert!(error.contains("malformed provider SSE data JSON"));
    }

    #[test]
    fn stream_parser_reports_incomplete_event_buffer() {
        let mut parser = StreamParser::default();
        parser.push_chunk("data: {\"type\"").unwrap();
        let error = parser.finish().unwrap_err().to_string();
        assert!(error.contains("incomplete event buffer"));
    }

    #[test]
    fn stream_parser_accepts_done_event() {
        let mut parser = StreamParser::default();
        assert_eq!(
            parser.push_chunk("data: [DONE]\n\n").unwrap(),
            vec![ProviderEvent::Done]
        );
        assert_eq!(parser.finish().unwrap(), Vec::<ProviderEvent>::new());
    }

    #[test]
    fn stream_parser_errors_on_empty_eof_without_terminal_completion() {
        let mut parser = StreamParser::default();
        let error = parser.finish().unwrap_err().to_string();
        assert!(error.contains("missing provider stream completion"));
    }

    #[test]
    fn stream_parser_errors_on_clean_eof_after_partial_text_without_terminal_completion() {
        let mut parser = StreamParser::default();
        assert_eq!(
            parser
                .push_chunk("data: {\"delta\":\"partial\"}\n\n")
                .unwrap(),
            vec![ProviderEvent::TextDelta("partial".to_string())]
        );
        let error = parser.finish().unwrap_err().to_string();
        assert!(error.contains("missing provider stream completion"));
    }

    #[test]
    fn stream_parser_emits_done_once_for_response_completed_and_done_sentinel() {
        let mut parser = StreamParser::default();
        let events = parser
            .push_chunk(concat!(
                "data: {\"type\":\"response.completed\"}\n\n",
                "data: [DONE]\n\n"
            ))
            .unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| **event == ProviderEvent::Done)
                .count(),
            1
        );
        assert_eq!(parser.finish().unwrap(), Vec::<ProviderEvent>::new());
    }

    #[test]
    fn stream_parser_parses_terminal_response_completed_payload_before_done() {
        let mut parser = StreamParser::default();
        let events = parser
            .push_chunk(concat!(
                "data: {\"type\":\"response.completed\",",
                "\"response\":{\"usage\":{\"input_tokens\":2,\"output_tokens\":3,\"total_tokens\":5},",
                "\"output\":[{\"type\":\"function_call\",\"call_id\":\"call_1\",",
                "\"name\":\"read\",\"arguments\":{\"path\":\"src/lib.rs\"}}]}}\n\n"
            ))
            .unwrap();
        assert_eq!(
            events,
            vec![
                ProviderEvent::ResponseItem(json!({
                    "type":"function_call",
                    "call_id":"call_1",
                    "name":"read",
                    "arguments":{"path":"src/lib.rs"}
                })),
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_1".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"src/lib.rs"}),
                }),
                ProviderEvent::Usage(Usage {
                    input: 2,
                    output: 3,
                    cache_read: 0,
                    cache_write: 0,
                    total: 5,
                }),
                ProviderEvent::Done,
            ]
        );
    }

    #[test]
    fn stream_parser_accepts_response_status_completed_as_terminal() {
        let mut parser = StreamParser::default();
        let events = parser
            .push_chunk("data: {\"response\":{\"status\":\"completed\"}}\n\n")
            .unwrap();
        assert_eq!(events, vec![ProviderEvent::Done]);
        assert_eq!(parser.finish().unwrap(), Vec::<ProviderEvent>::new());
    }

    #[test]
    fn stream_parser_rejects_item_level_done_as_terminal_completion() {
        let mut parser = StreamParser::default();
        parser
            .push_chunk("data: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"message\",\"status\":\"completed\"}}\n\n")
            .unwrap();
        let error = parser.finish().unwrap_err().to_string();
        assert!(error.contains("missing provider stream completion"));
    }

    #[test]
    fn stream_parser_errors_on_failed_or_incomplete_response_events() {
        for event_type in ["response.failed", "response.incomplete"] {
            let mut parser = StreamParser::default();
            let error = parser
                .push_chunk(&format!("data: {{\"type\":\"{event_type}\"}}\n\n"))
                .unwrap_err()
                .to_string();
            assert!(error.contains("failed or incomplete response"));
        }

        let mut parser = StreamParser::default();
        let error = parser
            .push_chunk("data: {\"response\":{\"status\":\"failed\"}}\n\n")
            .unwrap_err()
            .to_string();
        assert!(error.contains("failed or incomplete response"));
    }

    #[test]
    fn stream_parser_reports_incomplete_tool_call_arguments() {
        let mut parser = StreamParser::default();
        parser
            .push_chunk("data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"call_1\",\"delta\":\"{bad\"}\n\n")
            .unwrap();
        let error = parser.finish().unwrap_err().to_string();
        assert!(error.contains("incomplete tool call arguments"));
    }

    #[test]
    fn stream_parser_rejects_malformed_non_empty_tool_arguments() {
        let mut parser = StreamParser::default();
        let error = parser
            .push_chunk(concat!(
                "data: {\"type\":\"response.output_item.done\",",
                "\"item\":{\"type\":\"function_call\",\"call_id\":\"call_1\",",
                "\"name\":\"read\",\"arguments\":\"{bad\"}}\n\n"
            ))
            .unwrap_err()
            .to_string();
        assert!(error.contains("malformed non-empty provider tool call arguments"));
        assert!(error.contains("{bad"));
    }

    #[test]
    fn stream_parser_keeps_empty_tool_arguments_as_object() {
        let mut parser = StreamParser::default();
        let events = parser
            .push_chunk(concat!(
                "data: {\"type\":\"response.output_item.done\",",
                "\"item\":{\"type\":\"function_call\",\"call_id\":\"call_1\",",
                "\"name\":\"read\",\"arguments\":\"   \"}}\n\n"
            ))
            .unwrap();
        assert_eq!(
            events,
            vec![
                ProviderEvent::ResponseItem(json!({
                    "type":"function_call",
                    "call_id":"call_1",
                    "name":"read",
                    "arguments":"   "
                })),
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_1".to_string(),
                    name: "read".to_string(),
                    arguments: json!({}),
                })
            ]
        );
    }

    #[test]
    fn stream_parser_rejects_conflicting_duplicate_call_ids() {
        let mut parser = StreamParser::default();
        let error = parser
            .push_chunk(concat!(
                "data: {\"type\":\"response.output_item.done\",",
                "\"item\":{\"id\":\"item_1\",\"type\":\"function_call\",",
                "\"call_id\":\"call_1\",\"name\":\"read\",\"arguments\":{}}}\n\n",
                "data: {\"type\":\"response.output_item.done\",",
                "\"item\":{\"id\":\"item_1\",\"type\":\"function_call\",",
                "\"call_id\":\"call_2\",\"name\":\"read\",\"arguments\":{}}}\n\n"
            ))
            .unwrap_err()
            .to_string();
        assert!(error.contains("conflicting duplicate provider tool call id"));
    }
}
