use crate::{
    output::{
        ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivityStatus, OutputEvent,
        redact_sensitive_text,
    },
    providers::ToolCall,
    sessions::{SessionEvent, SessionEventKind},
    tools::ToolResult,
    tui::{activity::ReasoningSummaryGroup, state},
};

pub(crate) fn hydrate_session_history(
    ui_state: &mut state::MissionControlState,
    events: &[SessionEvent],
) {
    let mut tool_calls = std::collections::HashMap::<String, ToolCall>::new();
    let mut tool_activity_ids = std::collections::HashMap::<String, ActivityId>::new();
    let mut hook_activity_sequence = 0usize;
    let mut started_hooks = std::collections::HashSet::<ActivityId>::new();
    let mut pending_assistant_text = String::new();
    let mut flushed_assistant_text = String::new();
    let mut reasoning_group = ReasoningSummaryGroup::default();
    let mut reasoning_group_sequence = 0usize;

    for event in events {
        match event.kind() {
            Some(SessionEventKind::UserInput) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut flushed_assistant_text,
                );
                flushed_assistant_text.clear();
                reasoning_group.reset();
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
            Some(SessionEventKind::ReasoningSummary) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut flushed_assistant_text,
                );
                if let Some(text) = event
                    .payload
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                {
                    if let Some(activity_event) = reasoning_group.append_event(
                        || {
                            reasoning_group_sequence = reasoning_group_sequence.saturating_add(1);
                            ActivityId::new(format!("history/reasoning/{reasoning_group_sequence}"))
                        },
                        None,
                        text,
                    ) {
                        ui_state.apply_activity_event(activity_event);
                    }
                    ui_state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
                        text: text.to_string(),
                    });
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
                let activity_id = ActivityId::new(history_tool_activity_id(&call));
                if !call.id.trim().is_empty() {
                    tool_activity_ids.insert(call.id.clone(), activity_id.clone());
                    tool_calls.insert(call.id.clone(), call.clone());
                }
                ui_state.apply_activity_event(ActivityEvent::Started {
                    id: activity_id,
                    parent_id: None,
                    kind: ActivityKind::Tool,
                    status: crate::output::pending_activity_status(&call),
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
            Some(SessionEventKind::HookLifecycle) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut flushed_assistant_text,
                );
                hydrate_hook_lifecycle_event(
                    ui_state,
                    event,
                    &tool_activity_ids,
                    &mut started_hooks,
                    &mut hook_activity_sequence,
                );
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

fn hydrate_hook_lifecycle_event(
    ui_state: &mut state::MissionControlState,
    event: &SessionEvent,
    tool_activity_ids: &std::collections::HashMap<String, ActivityId>,
    started_hooks: &mut std::collections::HashSet<ActivityId>,
    hook_activity_sequence: &mut usize,
) {
    let payload = &event.payload;
    let status = payload
        .get("status")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let id = payload
        .get("activity_id")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(ActivityId::new)
        .unwrap_or_else(|| {
            *hook_activity_sequence = hook_activity_sequence.saturating_add(1);
            ActivityId::new(format!("history/hook-lifecycle-{hook_activity_sequence}"))
        });
    let parent_id = payload
        .get("tool_call_id")
        .and_then(serde_json::Value::as_str)
        .and_then(|call_id| tool_activity_ids.get(call_id).cloned());
    let metadata = hook_lifecycle_metadata(payload);
    match status {
        "started" => {
            started_hooks.insert(id.clone());
            ui_state.apply_activity_event(ActivityEvent::Started {
                id,
                parent_id,
                kind: ActivityKind::Hook,
                status: ActivityStatus::Running,
                metadata,
            });
        }
        "success" | "failed" | "blocked" | "ignored" => {
            if !started_hooks.contains(&id) {
                ui_state.apply_activity_event(ActivityEvent::Started {
                    id: id.clone(),
                    parent_id,
                    kind: ActivityKind::Hook,
                    status: ActivityStatus::Running,
                    metadata: metadata.clone(),
                });
                started_hooks.insert(id.clone());
            }
            ui_state.apply_activity_event(ActivityEvent::Finished {
                id,
                status: if status == "success" {
                    ActivityStatus::Success
                } else {
                    ActivityStatus::Failed
                },
                metadata: Some(metadata),
            });
        }
        _ => {}
    }
}

fn hook_lifecycle_metadata(payload: &serde_json::Value) -> ActivityMetadata {
    let phase = sanitized_payload_str(payload, "phase").unwrap_or_else(|| "hook".to_string());
    let label = sanitized_payload_str(payload, "label").unwrap_or_else(|| "hook".to_string());
    let target_tool =
        sanitized_payload_str(payload, "target_tool").unwrap_or_else(|| "unknown".to_string());
    let status = sanitized_payload_str(payload, "status").unwrap_or_else(|| "unknown".to_string());
    let policy = sanitized_payload_str(payload, "policy").unwrap_or_else(|| "warn".to_string());
    let category = sanitized_payload_str(payload, "category");
    let mut fields = vec![
        ("phase".to_string(), phase.clone()),
        ("hook_label".to_string(), label.clone()),
        ("target_tool".to_string(), target_tool.clone()),
        ("status".to_string(), status.clone()),
        ("policy".to_string(), policy.clone()),
    ];
    if let Some(category) = &category {
        fields.push(("category".to_string(), category.clone()));
    }
    if let Some(target_ran) = payload
        .get("target_ran")
        .and_then(serde_json::Value::as_bool)
    {
        fields.push(("target_ran".to_string(), target_ran.to_string()));
    }
    if let Some(elapsed_ms) = payload
        .get("elapsed_ms")
        .and_then(serde_json::Value::as_u64)
    {
        fields.push(("elapsed_ms".to_string(), elapsed_ms.to_string()));
    }
    let mut detail = format!("recorded {phase} hook '{label}' for tool '{target_tool}' {status}");
    if let Some(category) = category {
        detail.push_str(&format!(" category={category} policy={policy}"));
    }
    if let Some(message) = sanitized_payload_str(payload, "message") {
        detail.push_str(&format!(": {message}"));
    }
    ActivityMetadata {
        label: format!("{phase} hook {label} on {target_tool}"),
        detail: Some(redact_sensitive_text(&detail)),
        fields,
    }
}

fn sanitized_payload_str(payload: &serde_json::Value, key: &str) -> Option<String> {
    payload
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(redact_sensitive_text)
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
    fn hydrate_session_history_replays_reasoning_summary_in_order() {
        let temp = tempfile::TempDir::new().unwrap();
        let session_id = "reasoning-session";
        let events = vec![
            crate::sessions::SessionEvent::new(
                "user_input",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"first prompt"}),
            ),
            crate::sessions::SessionEvent::new(
                "reasoning_summary",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"provider summary"}),
            ),
            crate::sessions::SessionEvent::new(
                "reasoning_summary",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"planned tool"}),
            ),
            crate::sessions::SessionEvent::new(
                "assistant_output",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"answer"}),
            ),
        ];
        let mut ui_state = state::MissionControlState::default();

        hydrate_session_history(&mut ui_state, &events);

        assert_eq!(
            ui_state.transcript,
            vec![
                "you: first prompt".to_string(),
                "thinking: provider summary".to_string(),
                "thinking: planned tool".to_string(),
                "assistant: answer".to_string(),
            ]
        );
        assert_eq!(ui_state.roots, vec![ActivityId::new("history/reasoning/1")]);
        let reasoning = ui_state
            .nodes
            .get(&ActivityId::new("history/reasoning/1"))
            .unwrap();
        assert_eq!(reasoning.metadata.label, "reasoning summaries ×2");
        assert_eq!(
            reasoning.metadata.detail.as_deref(),
            Some("1. provider summary\n2. planned tool")
        );
    }

    #[test]
    fn hydrate_session_history_resets_reasoning_group_per_user_turn() {
        let temp = tempfile::TempDir::new().unwrap();
        let session_id = "reasoning-session";
        let events = vec![
            crate::sessions::SessionEvent::new(
                "user_input",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"first prompt"}),
            ),
            crate::sessions::SessionEvent::new(
                "reasoning_summary",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"first summary"}),
            ),
            crate::sessions::SessionEvent::new(
                "user_input",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"second prompt"}),
            ),
            crate::sessions::SessionEvent::new(
                "reasoning_summary",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"second summary"}),
            ),
        ];
        let mut ui_state = state::MissionControlState::default();

        hydrate_session_history(&mut ui_state, &events);

        assert_eq!(
            ui_state.roots,
            vec![
                ActivityId::new("history/reasoning/1"),
                ActivityId::new("history/reasoning/2")
            ]
        );
        assert_eq!(
            ui_state.nodes[&ActivityId::new("history/reasoning/1")]
                .metadata
                .detail
                .as_deref(),
            Some("1. first summary")
        );
        assert_eq!(
            ui_state.nodes[&ActivityId::new("history/reasoning/2")]
                .metadata
                .detail
                .as_deref(),
            Some("1. second summary")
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
        assert!(!detail.contains("TOOL START"));
        assert!(detail.contains("Status: failure"));
        assert!(detail.contains("Command: false"));
        assert!(detail.contains("Output preview\nstderr: boom"));
        assert!(!detail.contains("TOOL END"));
    }

    #[test]
    fn hydrate_session_history_hook_lifecycle_nests_under_tool() {
        let temp = tempfile::TempDir::new().unwrap();
        let session_id = "hook-session";
        let events = vec![
            crate::sessions::SessionEvent::new(
                "tool_call",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"id":"call_bash","name":"bash","arguments":{"command":"true"}}),
            ),
            crate::sessions::SessionEvent::new(
                "hook_lifecycle",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({
                    "phase":"before_tool",
                    "label":"audit",
                    "target_tool":"bash",
                    "status":"started",
                    "policy":"warn",
                    "target_ran":false,
                    "tool_call_id":"call_bash",
                    "activity_id":"call_bash/before_tool-hook-0",
                    "hook_index":0
                }),
            ),
            crate::sessions::SessionEvent::new(
                "hook_lifecycle",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({
                    "phase":"before_tool",
                    "label":"audit",
                    "target_tool":"bash",
                    "status":"success",
                    "policy":"warn",
                    "target_ran":false,
                    "tool_call_id":"call_bash",
                    "activity_id":"call_bash/before_tool-hook-0",
                    "hook_index":0,
                    "elapsed_ms":1
                }),
            ),
        ];
        let mut ui_state = state::MissionControlState::default();

        hydrate_session_history(&mut ui_state, &events);

        let hook_id = ActivityId::new("call_bash/before_tool-hook-0");
        assert_eq!(
            ui_state.nodes.get(&hook_id).unwrap().kind,
            ActivityKind::Hook
        );
        assert_eq!(
            ui_state.nodes.get(&hook_id).unwrap().parent_id,
            Some(ActivityId::new("call_bash"))
        );
        assert_eq!(
            ui_state.nodes.get(&hook_id).unwrap().status,
            ActivityStatus::Success
        );
    }

    #[test]
    fn hydrate_session_history_hook_lifecycle_missing_correlation_is_root() {
        let temp = tempfile::TempDir::new().unwrap();
        let event = crate::sessions::SessionEvent::new(
            "hook_lifecycle",
            "hook-session".to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({
                "phase":"after_tool",
                "label":"orphan",
                "target_tool":"bash",
                "status":"failed",
                "policy":"warn",
                "category":"exit",
                "message":"failed without correlation"
            }),
        );
        let mut ui_state = state::MissionControlState::default();

        hydrate_session_history(&mut ui_state, &[event]);

        assert_eq!(ui_state.roots.len(), 1);
        let root = ui_state.roots[0].clone();
        assert_eq!(ui_state.nodes.get(&root).unwrap().kind, ActivityKind::Hook);
        assert_eq!(
            ui_state.nodes.get(&root).unwrap().status,
            ActivityStatus::Failed
        );
    }

    #[test]
    fn hydrate_session_history_hook_lifecycle_detail_is_sanitized() {
        let temp = tempfile::TempDir::new().unwrap();
        let secret = "sk-hookSecret123456";
        let event = crate::sessions::SessionEvent::new(
            "hook_lifecycle",
            "hook-session".to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({
                "phase":"before_tool",
                "label":format!("audit {secret}"),
                "target_tool":"bash",
                "status":"failed",
                "policy":"warn",
                "category":"exit",
                "message":format!("Authorization: Bearer {secret}"),
                "command":format!("echo {secret}"),
                "stdout":secret,
                "stderr":secret
            }),
        );
        let mut ui_state = state::MissionControlState::default();

        hydrate_session_history(&mut ui_state, &[event]);

        let detail = ui_state.selected_activity_text();
        assert!(detail.contains("<redacted>"));
        assert!(!detail.contains(secret));
        assert!(!detail.contains("echo"));
        assert!(!detail.contains("stdout"));
        assert!(!detail.contains("stderr"));
    }
}
