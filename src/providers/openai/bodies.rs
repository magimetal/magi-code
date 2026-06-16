use crate::{
    providers::{
        ChatMessage, MessageRole, OPENAI_CODEX_PROVIDER, ProviderConversationItem, ProviderRequest,
        ProviderToolResult,
    },
    tools::mvp_tool_definitions_json_with_parallel_subagents,
};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::OnceLock};

pub(crate) fn openai_compatible_chat_completions_body(
    model: &str,
    request: &ProviderRequest,
) -> Value {
    let mut state = ChatBodyBuildState::default();
    for item in request.conversation_items_iter() {
        state.append_conversation_item(item);
    }
    let mut body = json!({
        "model": model,
        "stream": request.stream,
        "messages": state.messages,
    });
    if request.stream {
        body["stream_options"] = json!({"include_usage": true});
    }
    if request.tools_enabled() {
        body["tools"] = chat_completion_tools_json(request.parallel_subagents_tool_enabled());
        body["tool_choice"] = json!("auto");
    }
    if request.explicit_reasoning_supported()
        && let Some(effort) = request.thinking_level.explicit_effort()
    {
        body["reasoning_effort"] = json!(effort);
    }
    body
}

pub(crate) fn openai_compatible_responses_body(model: &str, request: &ProviderRequest) -> Value {
    let instructions = response_instructions(request);
    let mut input = Vec::new();
    for item in request.conversation_items_iter() {
        append_conversation_item_as_custom_response_input(&mut input, item);
    }
    let mut body = json!({
        "model": model,
        "store": false,
        "stream": request.stream,
        "instructions": instructions,
        "input": input,
        "include": ["reasoning.encrypted_content"],
    });
    if let Some(prompt_cache_key) = request.prompt_cache_key() {
        body["prompt_cache_key"] = json!(prompt_cache_key);
    }
    if request.tools_enabled() {
        body["tools"] = mvp_tool_definitions_json_with_parallel_subagents(
            request.parallel_subagents_tool_enabled(),
        );
        body["tool_choice"] = json!("auto");
    }
    if request.explicit_reasoning_supported() {
        let mut reasoning = json!({"summary": "auto"});
        if let Some(effort) = request.thinking_level.explicit_effort() {
            reasoning["effort"] = json!(effort);
        }
        body["reasoning"] = reasoning;
    }
    body
}

#[derive(Debug, Default)]
struct ChatBodyBuildState {
    messages: Vec<Value>,
    seen_tool_calls: HashSet<String>,
    seen_tool_results: HashSet<String>,
}

impl ChatBodyBuildState {
    fn append_conversation_item(&mut self, item: &ProviderConversationItem) {
        match item {
            ProviderConversationItem::Message(message) => {
                self.messages.push(chat_completion_message_json(message))
            }
            ProviderConversationItem::ResponseItem(item) => self.append_response_item(item),
            ProviderConversationItem::ToolResult(result) => {
                if self.seen_tool_results.insert(result.call_id.clone()) {
                    self.messages.push(chat_tool_result_message(result));
                }
            }
            ProviderConversationItem::LegacyReplayNote {
                event_type,
                content,
            } => {
                self.messages.push(json!({
                    "role": "user",
                    "content": ProviderConversationItem::legacy_note_text(event_type, content),
                }));
            }
        }
    }

    fn append_response_item(&mut self, item: &Value) {
        if item.get("type").and_then(Value::as_str) == Some("function_call") {
            let Some(call_id) = item.get("call_id").and_then(Value::as_str) else {
                return;
            };
            let Some(name) = item.get("name").and_then(Value::as_str) else {
                return;
            };
            if !self.seen_tool_calls.insert(call_id.to_string()) {
                return;
            }
            self.messages.push(json!({
                "role": "assistant",
                "content": " ",
                "tool_calls": [{
                    "id": call_id,
                    "type": "function",
                    "function": {
                        "name": name,
                        "arguments": chat_tool_arguments_text(item.get("arguments").unwrap_or(&Value::Null)),
                    }
                }],
            }));
            return;
        }

        if item.get("type").and_then(Value::as_str) == Some("function_call_output") {
            let Some(call_id) = item.get("call_id").and_then(Value::as_str) else {
                return;
            };
            if !self.seen_tool_results.insert(call_id.to_string()) {
                return;
            }
            self.messages.push(json!({
                "role": "tool",
                "tool_call_id": call_id,
                "content": chat_content_value(item.get("output")),
            }));
            return;
        }

        let Some(role) = item.get("role").and_then(Value::as_str) else {
            return;
        };
        if !matches!(role, "system" | "user" | "assistant" | "tool") {
            return;
        }
        let mut message = json!({
            "role": role,
            "content": chat_content_value(item.get("content")),
        });
        if role == "assistant" {
            if let Some(tool_calls) = item.get("tool_calls") {
                message["tool_calls"] = sanitize_chat_tool_calls(tool_calls);
                record_chat_tool_call_ids(&mut self.seen_tool_calls, &message["tool_calls"]);
            }
        } else if role == "tool"
            && let Some(tool_call_id) = item.get("tool_call_id").and_then(Value::as_str)
        {
            message["tool_call_id"] = json!(tool_call_id);
            self.seen_tool_results.insert(tool_call_id.to_string());
        }
        self.messages.push(message);
    }
}

fn chat_completion_message_json(message: &ChatMessage) -> Value {
    json!({
        "role": message.role.as_api_str(),
        "content": message.content,
    })
}

static CHAT_COMPLETION_TOOLS_JSON: OnceLock<Value> = OnceLock::new();

pub(crate) fn chat_completion_tools_json(include_parallel_subagents: bool) -> Value {
    if include_parallel_subagents {
        CHAT_COMPLETION_TOOLS_JSON
            .get_or_init(|| build_chat_completion_tools_json(true))
            .clone()
    } else {
        build_chat_completion_tools_json(false)
    }
}

pub(crate) fn build_chat_completion_tools_json(include_parallel_subagents: bool) -> Value {
    let tools = mvp_tool_definitions_json_with_parallel_subagents(include_parallel_subagents)
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|tool| {
            json!({
                "type": "function",
                "function": {
                    "name": tool.get("name").cloned().unwrap_or(Value::Null),
                    "description": tool.get("description").cloned().unwrap_or(Value::Null),
                    "parameters": tool.get("parameters").cloned().unwrap_or(Value::Null),
                }
            })
        })
        .collect::<Vec<_>>();
    Value::Array(tools)
}

fn chat_tool_result_message(result: &ProviderToolResult) -> Value {
    json!({
        "role": "tool",
        "tool_call_id": result.call_id,
        "content": chat_content_value(Some(&Value::String(result.output.clone()))),
    })
}

fn sanitize_chat_tool_calls(tool_calls: &Value) -> Value {
    let calls = tool_calls
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|call| {
            let id = call.get("id")?.as_str()?;
            let function = call.get("function")?;
            let name = function.get("name")?.as_str()?;
            Some(json!({
                "id": id,
                "type": "function",
                "function": {
                    "name": name,
                    "arguments": chat_tool_arguments_text(function.get("arguments").unwrap_or(&Value::Null)),
                }
            }))
        })
        .collect::<Vec<_>>();
    Value::Array(calls)
}

fn record_chat_tool_call_ids(seen_tool_calls: &mut HashSet<String>, tool_calls: &Value) {
    for call in tool_calls.as_array().into_iter().flatten() {
        if let Some(id) = call.get("id").and_then(Value::as_str) {
            seen_tool_calls.insert(id.to_string());
        }
    }
}

fn chat_tool_arguments_text(arguments: &Value) -> String {
    match arguments {
        Value::String(text) => text.clone(),
        Value::Null => "{}".to_string(),
        value => value.to_string(),
    }
}

fn chat_content_value(content: Option<&Value>) -> Value {
    match content {
        Some(Value::String(text)) if !text.is_empty() => json!(text),
        Some(Value::Array(parts)) if !parts.is_empty() => Value::Array(parts.clone()),
        Some(Value::String(_)) | Some(Value::Null) | None => json!(" "),
        Some(value) => value.clone(),
    }
}

pub(crate) fn codex_responses_body(model: &str, request: &ProviderRequest) -> Value {
    let instructions = response_instructions(request);
    let mut input = Vec::new();
    for item in request.conversation_items_iter() {
        append_conversation_item_as_response_input(&mut input, item);
    }
    let mut body = json!({
        "model": model,
        "store": false,
        "stream": true,
        "instructions": instructions,
        "input": input,
        "text": {"verbosity": "low"},
        "include": ["reasoning.encrypted_content"],
    });
    if let Some(prompt_cache_key) = request.prompt_cache_key() {
        body["prompt_cache_key"] = json!(prompt_cache_key);
    }
    if request.tools_enabled() {
        body["tools"] = mvp_tool_definitions_json_with_parallel_subagents(
            request.parallel_subagents_tool_enabled(),
        );
        body["tool_choice"] = json!("auto");
        body["parallel_tool_calls"] = json!(true);
    }
    insert_reasoning(&mut body, model, request.thinking_level);
    body
}

pub(crate) fn response_instructions(request: &ProviderRequest) -> String {
    request
        .conversation_items_iter()
        .filter_map(|item| match item {
            ProviderConversationItem::Message(message) if message.role == MessageRole::System => {
                Some(message.content.as_str())
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn append_conversation_item_as_response_input(
    input: &mut Vec<Value>,
    item: &ProviderConversationItem,
) {
    match item {
        ProviderConversationItem::Message(message) if message.role != MessageRole::System => {
            input.push(message_json(message));
        }
        ProviderConversationItem::Message(_) => {}
        ProviderConversationItem::ResponseItem(item) => {
            if item.get("type").and_then(Value::as_str) == Some("function_call_output") {
                let Some(call_id) = item.get("call_id").and_then(Value::as_str) else {
                    return;
                };
                if has_function_call_output(input, call_id) {
                    return;
                }
            }
            input.push(sanitize_codex_replayed_response_item(item));
        }
        ProviderConversationItem::ToolResult(result) => {
            if !has_function_call_output(input, &result.call_id) {
                input.push(provider_tool_result_item(result));
            }
        }
        ProviderConversationItem::LegacyReplayNote {
            event_type,
            content,
        } => {
            input.push(json!({
                "role": "user",
                "content": ProviderConversationItem::legacy_note_text(event_type, content),
            }));
        }
    }
}

fn append_conversation_item_as_custom_response_input(
    input: &mut Vec<Value>,
    item: &ProviderConversationItem,
) {
    match item {
        ProviderConversationItem::Message(message) if message.role != MessageRole::System => {
            input.push(message_json(message));
        }
        ProviderConversationItem::Message(_) => {}
        ProviderConversationItem::ResponseItem(item) => {
            if item.get("type").and_then(Value::as_str) == Some("function_call_output") {
                let Some(call_id) = item.get("call_id").and_then(Value::as_str) else {
                    return;
                };
                if has_function_call_output(input, call_id) {
                    return;
                }
            }
            input.push(sanitize_custom_stateless_response_item(item));
        }
        ProviderConversationItem::ToolResult(result) => {
            if !has_function_call_output(input, &result.call_id) {
                input.push(provider_tool_result_item(result));
            }
        }
        ProviderConversationItem::LegacyReplayNote {
            event_type,
            content,
        } => {
            input.push(json!({
                "role": "user",
                "content": ProviderConversationItem::legacy_note_text(event_type, content),
            }));
        }
    }
}

fn sanitize_codex_replayed_response_item(item: &Value) -> Value {
    let mut item = item.clone();
    if item.get("role").is_some()
        && item.get("content") == Some(&Value::Null)
        && let Value::Object(fields) = &mut item
    {
        fields.insert("content".to_string(), json!(" "));
    }
    item
}

fn sanitize_custom_stateless_response_item(item: &Value) -> Value {
    let mut item = item.clone();
    if matches!(
        item.get("type").and_then(Value::as_str),
        Some("reasoning" | "function_call")
    ) && let Value::Object(fields) = &mut item
    {
        fields.remove("id");
        fields.remove("status");
    }
    item
}

fn message_json(message: &ChatMessage) -> Value {
    json!({
        "role": message.role.as_api_str(),
        "content": message.content,
    })
}

fn provider_tool_result_item(result: &ProviderToolResult) -> Value {
    json!({
        "type": "function_call_output",
        "call_id": result.call_id,
        "output": result.output,
    })
}

fn has_function_call_output(input: &[Value], call_id: &str) -> bool {
    input.iter().any(|item| {
        item.get("type").and_then(Value::as_str) == Some("function_call_output")
            && item.get("call_id").and_then(Value::as_str) == Some(call_id)
    })
}

fn insert_reasoning(body: &mut Value, model: &str, thinking_level: crate::thinking::ThinkingLevel) {
    if !crate::thinking::supports_explicit_reasoning(OPENAI_CODEX_PROVIDER, model) {
        return;
    }
    let mut reasoning = json!({"summary": "auto"});
    if let Some(effort) = thinking_level.explicit_effort() {
        reasoning["effort"] = json!(effort);
    }
    body["reasoning"] = reasoning;
}
