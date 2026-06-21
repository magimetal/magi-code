use eval_core::ToolCall;
use serde_json::{Value, json};

pub(crate) fn provider_transcript(
    instruction: &str,
    final_text: Option<&str>,
    tool_calls: &[ToolCall],
    metadata: Value,
) -> Vec<Value> {
    // Token split metadata is intentionally omitted until parsers retain provider input/output counts.
    let mut assistant = json!({
        "role": "assistant",
        "content": final_text.unwrap_or_default(),
        "metadata": metadata,
    });

    if !tool_calls.is_empty() {
        assistant["tool_calls"] = Value::Array(
            tool_calls
                .iter()
                .enumerate()
                .map(|(index, call)| openai_tool_call(index, call))
                .collect(),
        );
    }

    vec![json!({"role": "user", "content": instruction}), assistant]
}

fn openai_tool_call(index: usize, call: &ToolCall) -> Value {
    json!({
        "id": format!("call_{index}"),
        "type": "function",
        "function": {
            "name": call.name,
            "arguments": serde_json::to_string(&call.args).unwrap_or_else(|_| "{}".to_owned()),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_transcript_uses_role_tagged_openai_tool_calls() {
        let transcript = provider_transcript(
            "use read",
            Some("Using read."),
            &[ToolCall::new("read", json!({"paths": ["README.md"]}))],
            json!({"provider": "synthetic", "system_chars": 12}),
        );

        assert_eq!(transcript.len(), 2);
        assert_eq!(transcript[0]["role"], "user");
        assert_eq!(transcript[0]["content"], "use read");
        assert_eq!(transcript[1]["role"], "assistant");
        assert_eq!(transcript[1]["content"], "Using read.");
        assert_eq!(transcript[1]["tool_calls"][0]["type"], "function");
        assert_eq!(transcript[1]["tool_calls"][0]["function"]["name"], "read");
        assert!(transcript[1]["tool_calls"][0]["function"]["arguments"].is_string());
        assert!(transcript.iter().all(|entry| entry.get("role").is_some()));
        assert!(transcript.iter().all(|entry| entry["role"] != "system"));
        assert!(
            !serde_json::to_string(&transcript)
                .expect("serialize transcript")
                .contains("synthetic system prompt")
        );
    }
}
