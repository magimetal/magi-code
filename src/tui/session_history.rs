use super::state;
use crate::{
    output::{
        ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivityStatus, OutputEvent,
    },
    providers::ToolCall,
    sessions::{SessionEvent, SessionEventKind},
    tools::ToolResult,
};

pub(crate) fn hydrate_session_history(
    ui_state: &mut state::MissionControlState,
    events: &[SessionEvent],
) {
    let mut tool_calls = std::collections::HashMap::<String, ToolCall>::new();
    let mut pending_assistant_text = String::new();
    let mut flushed_assistant_text = String::new();

    for event in events {
        match event.kind() {
            Some(SessionEventKind::UserInput) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut flushed_assistant_text,
                );
                flushed_assistant_text.clear();
                if let Some(text) = event
                    .payload
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                {
                    ui_state.apply_output_event(&OutputEvent::UserPrompt {
                        text: text.to_string(),
                    });
                }
            }
            Some(SessionEventKind::AssistantChunk) => {
                if let Some(text) = event
                    .payload
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                {
                    pending_assistant_text.push_str(text);
                }
            }
            Some(SessionEventKind::AssistantOutput) => {
                let text = event
                    .payload
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                    .map(|full_text| {
                        full_text
                            .strip_prefix(&flushed_assistant_text)
                            .unwrap_or(full_text)
                            .to_string()
                    })
                    .unwrap_or_else(|| pending_assistant_text.clone());
                pending_assistant_text.clear();
                if !text.is_empty() {
                    flushed_assistant_text.push_str(&text);
                    ui_state.apply_output_event(&OutputEvent::AssistantComplete { text });
                }
            }
            Some(SessionEventKind::ToolCall) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut flushed_assistant_text,
                );
                let Some(call) = session_event_tool_call(event) else {
                    continue;
                };
                if !call.id.trim().is_empty() {
                    tool_calls.insert(call.id.clone(), call.clone());
                }
                ui_state.apply_activity_event(ActivityEvent::Started {
                    id: ActivityId::new(history_tool_activity_id(&call)),
                    parent_id: None,
                    kind: ActivityKind::Tool,
                    status: ActivityStatus::Running,
                    metadata: ActivityMetadata::new(crate::output::tool_display_label(&call)),
                });
            }
            Some(SessionEventKind::ToolResult) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut flushed_assistant_text,
                );
                let Some((call, result)) = session_event_tool_result(event, &tool_calls) else {
                    continue;
                };
                let summary = crate::output::tool_display_summary(&call, &result);
                ui_state.apply_output_event(&OutputEvent::ToolResult {
                    call: Box::new(call),
                    result: Box::new(result),
                    summary: Box::new(summary),
                });
            }
            _ => {}
        }
    }
    flush_pending_assistant_history(
        ui_state,
        &mut pending_assistant_text,
        &mut flushed_assistant_text,
    );
    ui_state.finish_assistant_streaming();
}

fn flush_pending_assistant_history(
    ui_state: &mut state::MissionControlState,
    pending_assistant_text: &mut String,
    flushed_assistant_text: &mut String,
) {
    if !pending_assistant_text.is_empty() {
        let text = std::mem::take(pending_assistant_text);
        flushed_assistant_text.push_str(&text);
        ui_state.apply_output_event(&OutputEvent::AssistantComplete { text });
    }
}

fn session_event_tool_call(event: &SessionEvent) -> Option<ToolCall> {
    Some(ToolCall {
        id: event.payload.get("id")?.as_str()?.to_string(),
        name: event.payload.get("name")?.as_str()?.to_string(),
        arguments: event
            .payload
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({})),
    })
}

fn session_event_tool_result(
    event: &SessionEvent,
    tool_calls: &std::collections::HashMap<String, ToolCall>,
) -> Option<(ToolCall, ToolResult)> {
    let result: ToolResult = serde_json::from_value(event.payload.get("result")?.clone()).ok()?;
    let call_id = event
        .payload
        .get("call_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let call = tool_calls
        .get(call_id)
        .cloned()
        .unwrap_or_else(|| ToolCall {
            id: call_id.to_string(),
            name: result.tool_name.clone(),
            arguments: serde_json::json!({}),
        });
    Some((call, result))
}

fn history_tool_activity_id(call: &ToolCall) -> String {
    if call.id.trim().is_empty() {
        format!("history/tool-{}", call.name)
    } else {
        call.id.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hydrate_session_history_preserves_assistant_turn_with_repeated_prefix() {
        let temp = tempfile::TempDir::new().unwrap();
        let session_id = "prefix-session";
        let events = vec![
            crate::sessions::SessionEvent::new(
                "user_input",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"first prompt"}),
            ),
            crate::sessions::SessionEvent::new(
                "assistant_output",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"shared prefix"}),
            ),
            crate::sessions::SessionEvent::new(
                "user_input",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"second prompt"}),
            ),
            crate::sessions::SessionEvent::new(
                "assistant_output",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"shared prefix and new content"}),
            ),
        ];
        let mut ui_state = state::MissionControlState::default();

        hydrate_session_history(&mut ui_state, &events);

        assert_eq!(
            ui_state.transcript,
            vec![
                "you: first prompt".to_string(),
                "assistant: shared prefix".to_string(),
                "you: second prompt".to_string(),
                "assistant: shared prefix and new content".to_string(),
            ]
        );
    }

    #[test]
    fn hydrate_session_history_tool_result_detail_uses_formatted_failure_output() {
        let temp = tempfile::TempDir::new().unwrap();
        let session_id = "tool-session";
        let events = vec![
            crate::sessions::SessionEvent::new(
                "tool_call",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"id":"call_bash","name":"bash","arguments":{"command":"false","timeout":5}}),
            ),
            crate::sessions::SessionEvent::new(
                "tool_result",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"call_id":"call_bash","result":{"tool_name":"bash","success":false,"content":"stderr: boom","metadata":{"exit_code":1}}}),
            ),
        ];
        let mut ui_state = state::MissionControlState::default();

        hydrate_session_history(&mut ui_state, &events);

        let detail = ui_state.selected_activity_text();
        assert!(detail.contains("--- TOOL START: bash ---"));
        assert!(detail.contains("STATUS: failure"));
        assert!(detail.contains("COMMAND: false"));
        assert!(detail.contains("OUTPUT:\nstderr: boom"));
        assert!(detail.contains("--- TOOL END: bash ---"));
    }
}
