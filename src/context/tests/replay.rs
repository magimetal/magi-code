use super::*;

fn user_message(text: &str) -> ProviderConversationItem {
    ProviderConversationItem::Message(ChatMessage::user(text))
}

fn assistant_message(text: &str) -> ProviderConversationItem {
    ProviderConversationItem::Message(ChatMessage::assistant(text))
}

fn function_call_item(call_id: &str, name: &str) -> Value {
    json!({
        "type": "function_call",
        "call_id": call_id,
        "name": name,
        "arguments": "{}",
        "status": "completed"
    })
}

fn tool_result(call_id: &str, tool_name: &str, output: &str) -> ProviderConversationItem {
    ProviderConversationItem::ToolResult(crate::providers::ProviderToolResult {
        call_id: call_id.to_string(),
        tool_name: tool_name.to_string(),
        success: true,
        output: output.to_string(),
        skill_reads: Vec::new(),
    })
}
mod compaction;
mod events;
mod failed_turns;
