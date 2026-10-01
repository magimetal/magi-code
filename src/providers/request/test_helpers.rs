use super::ProviderToolResult;
use serde_json::{Value, json};

pub(super) fn provider_tool_result_response_item(result: &ProviderToolResult) -> Value {
    json!({
        "type": "function_call_output",
        "call_id": result.call_id,
        "output": result.output,
    })
}
