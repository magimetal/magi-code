use crate::{
    config::{HookFailurePolicy, InjectedContentSettings, InjectedContentStyle},
    hooks::{HookDiagnostic, HookFailureCategory, HookPhase},
    output::{
        ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivityStatus, OutputEvent,
        ProviderContextInjectionDisplay, redact_sensitive_text,
    },
    providers::ToolCall,
    sessions::{SessionEvent, SessionEventKind, TurnStatus},
    subagents::{
        MAX_SUBAGENT_TASKS, SubagentStatus, SubagentTask, SubagentTaskResult, SubagentsArgs,
        SubagentsOutput,
    },
    tools::{ToolResult, contract::tool_name},
    tui::{activity::ReasoningSummaryGroup, state},
};

const MAX_SUBAGENT_REPLAY_JSON_BYTES: usize = 4 * 1024 * 1024;
const HYDRATED_SUBAGENT_DEPTH: usize = 1;

pub(crate) fn hydrate_session_history(
    ui_state: &mut state::MissionControlState,
    events: &[SessionEvent],
    injected_content_settings: &InjectedContentSettings,
) {
    ui_state.session_active_time =
        crate::sessions::active_time::SessionActiveTime::from_events(events);
    if let Some(event) = events.first() {
        ui_state.session_files.session_id = Some(event.session_id.clone());
        ui_state.session_files.cwd = event.cwd.clone();
    }
    let assessments = crate::prompt_injection_protection::RecordedAssessments::new(events);
    // Read accounting first so legacy tool-result projections cannot duplicate journals.
    let mut primary_usage_since_output = false;
    let mut recorded_primary_outputs = std::collections::HashSet::new();
    for (index, event) in events.iter().enumerate() {
        if event.kind() == Some(SessionEventKind::Compaction)
            && let Some(value) = event.payload.get("session_usage")
        {
            match crate::sessions::usage::SessionUsageLedger::from_checkpoint(value.clone()) {
                Ok(ledger) => ui_state.session_usage = ledger,
                Err(_) => ui_state.session_usage.incomplete = true,
            }
            ui_state.refresh_session_cache_percent();
            primary_usage_since_output = event
                .payload
                .get("primary_usage_since_output")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
        }
        if event.kind() == Some(SessionEventKind::Compaction)
            && event.payload.get("aggregate").is_some()
            && event.payload.get("session_usage").is_none()
        {
            ui_state.session_usage.incomplete = true;
        }
        if event.kind() == Some(SessionEventKind::AssistantOutput) {
            if primary_usage_since_output {
                recorded_primary_outputs.insert(index);
            }
            primary_usage_since_output = false;
        }
        if event.turn_status_payload().is_some_and(|status| {
            matches!(status.status, TurnStatus::Cancelled | TurnStatus::Failed)
        }) {
            // Terminal partial responses in old logs have no recoverable usage.
            if !primary_usage_since_output {
                ui_state.session_usage.incomplete = true;
            }
            primary_usage_since_output = false;
        }
        if event.kind() == Some(SessionEventKind::SessionUsage) {
            match serde_json::from_value::<crate::tui::session_usage::SessionUsageRecord>(
                event.payload.clone(),
            ) {
                Ok(record) => {
                    if record.id.contains("/primary/") {
                        primary_usage_since_output = true;
                    }
                    ui_state.session_usage.observe(record);
                }
                Err(_) => ui_state.session_usage.incomplete = true,
            }
            ui_state.refresh_session_cache_percent();
        }
    }
    let provider_context_content =
        provider_context_content_pairs(events, injected_content_settings);
    let mut tool_calls = std::collections::HashMap::<String, ToolCall>::new();
    let mut tool_activity_ids = std::collections::HashMap::<String, ActivityId>::new();
    let mut hook_activity_sequence = 0usize;
    let mut started_hooks = std::collections::HashSet::<ActivityId>::new();
    let mut pending_assistant_text = String::new();
    let mut pending_assistant_timestamp = None;
    let mut projected_assistant_chunk_text = String::new();
    let mut assistant_chunks_in_current_response = false;
    let mut restored_terminal_assistant_text = false;
    let mut prior_assistant_chunk_text = String::new();
    let mut reasoning_group = ReasoningSummaryGroup::default();
    let mut reasoning_turn_sequence = 0usize;

    for (event_index, event) in events.iter().enumerate() {
        match event.kind() {
            Some(SessionEventKind::SessionUsage) => {}
            Some(SessionEventKind::Compaction) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut projected_assistant_chunk_text,
                    &mut pending_assistant_timestamp,
                );
                if let Some(summary) = event
                    .payload
                    .get("summary")
                    .and_then(serde_json::Value::as_str)
                {
                    ui_state.apply_compaction_history_summary_at(summary, Some(event.timestamp));
                }
            }
            Some(SessionEventKind::UserInput) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut projected_assistant_chunk_text,
                    &mut pending_assistant_timestamp,
                );
                projected_assistant_chunk_text.clear();
                prior_assistant_chunk_text.clear();
                reasoning_group.reset();
                reasoning_turn_sequence = reasoning_turn_sequence.saturating_add(1);
                assistant_chunks_in_current_response = false;
                restored_terminal_assistant_text = false;
                if let Some(text) = event
                    .payload
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                {
                    let output_event = if event
                        .payload
                        .get("origin")
                        .and_then(serde_json::Value::as_str)
                        == Some("automatic_compaction")
                    {
                        OutputEvent::AutomaticUserPrompt {
                            text: text.to_string(),
                        }
                    } else {
                        OutputEvent::UserPrompt {
                            text: text.to_string(),
                        }
                    };
                    ui_state.apply_output_event_at(&output_event, Some(event.timestamp));
                }
            }
            Some(SessionEventKind::AssistantChunk) => {
                if let Some(text) = event
                    .payload
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                {
                    if !text.trim().is_empty() {
                        assistant_chunks_in_current_response = true;
                    }
                    if !text.is_empty() {
                        pending_assistant_timestamp.get_or_insert(event.timestamp);
                    }
                    pending_assistant_text.push_str(text);
                }
            }
            Some(SessionEventKind::AssistantOutput) => {
                if !recorded_primary_outputs.contains(&event_index) {
                    // Old logs cannot establish effective input or complete run usage.
                    // Retain reported lower bounds, with cache coverage explicitly unknown.
                    let raw = event.payload.get("usage");
                    let tokens = |key| {
                        raw.and_then(|value| value.get(key))
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or_default()
                    };
                    ui_state.session_usage.incomplete = true;
                    ui_state
                        .session_usage
                        .observe(crate::tui::session_usage::SessionUsageRecord {
                            id: format!("legacy/primary/{event_index}"),
                            usage: crate::output::NormalizedUsageSnapshot {
                                effective_input: tokens("input"),
                                output: tokens("output"),
                                cache_read: tokens("cache_read"),
                                cache_known: false,
                            },
                            request_sequence: 0,
                            final_usage: true,
                        });
                }
                let output_text = event
                    .payload
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(&pending_assistant_text)
                    .to_string();
                pending_assistant_text.clear();
                let assistant_timestamp = pending_assistant_timestamp
                    .take()
                    .unwrap_or(event.timestamp);
                let cumulative_suffix = output_text.strip_prefix(&prior_assistant_chunk_text);
                let text = if !prior_assistant_chunk_text.is_empty()
                    && cumulative_suffix
                        .is_some_and(|suffix| suffix.starts_with(&projected_assistant_chunk_text))
                {
                    cumulative_suffix.unwrap_or_default().to_string()
                } else {
                    output_text
                };
                projected_assistant_chunk_text.clear();
                prior_assistant_chunk_text.clear();
                if !text.is_empty() {
                    ui_state.apply_output_event_at(
                        &OutputEvent::AssistantComplete { text },
                        Some(assistant_timestamp),
                    );
                }
            }
            Some(SessionEventKind::ReasoningSummary) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut projected_assistant_chunk_text,
                    &mut pending_assistant_timestamp,
                );
                if let Some(text) = event
                    .payload
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                {
                    let persisted_item_id = event
                        .payload
                        .get("item_id")
                        .and_then(serde_json::Value::as_str);
                    if let Some(item_id) = persisted_item_id {
                        let turn_id = event
                            .payload
                            .get("turn_id")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| reasoning_turn_sequence.to_string());
                        let activity_id =
                            ActivityId::new(format!("history/reasoning/{turn_id}/{item_id}"));
                        if let Some(activity_event) =
                            reasoning_group.append_identity_event(activity_id, None, text)
                        {
                            ui_state.apply_historical_activity_event(activity_event);
                        }
                        ui_state.apply_output_event_at(
                            &OutputEvent::ThinkingSummaryCompleteIdentified {
                                text: text.to_string(),
                                item_id: Some(item_id.to_string()),
                                turn_id: Some(turn_id),
                            },
                            Some(event.timestamp),
                        );
                    } else {
                        let item_id = format!("legacy-{reasoning_turn_sequence}-{event_index}");
                        let turn_id = reasoning_turn_sequence.to_string();
                        if let Some(activity_event) = reasoning_group.append_identity_event(
                            ActivityId::new(format!("history/reasoning/{turn_id}/{item_id}")),
                            None,
                            text,
                        ) {
                            ui_state.apply_historical_activity_event(activity_event);
                        }
                        ui_state.apply_output_event_at(
                            &OutputEvent::ThinkingSummaryCompleteIdentified {
                                text: text.to_string(),
                                item_id: Some(item_id),
                                turn_id: Some(turn_id),
                            },
                            Some(event.timestamp),
                        );
                    }
                }
            }
            Some(SessionEventKind::ToolCall | SessionEventKind::CodeModeToolCall) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut projected_assistant_chunk_text,
                    &mut pending_assistant_timestamp,
                );
                prior_assistant_chunk_text.push_str(&projected_assistant_chunk_text);
                projected_assistant_chunk_text.clear();
                let Some(call) = session_event_tool_call(event) else {
                    continue;
                };
                let activity_id = ActivityId::new(history_tool_activity_id(&call));
                let nested = event.kind() == Some(SessionEventKind::CodeModeToolCall);
                let parent_id = event.payload["parent_call_id"]
                    .as_str()
                    .and_then(|parent| tool_activity_ids.get(parent))
                    .cloned();
                if !call.id.trim().is_empty() {
                    tool_activity_ids.insert(call.id.clone(), activity_id.clone());
                    tool_calls.insert(call.id.clone(), call.clone());
                }
                ui_state.apply_historical_activity_event(ActivityEvent::Started {
                    id: activity_id.clone(),
                    parent_id,
                    kind: ActivityKind::Tool,
                    status: crate::output::pending_activity_status(&call),
                    metadata: ActivityMetadata::new(crate::output::tool_display_label(&call)),
                });
                let mut display_call = call.clone();
                display_call.id = activity_id.as_str().to_string();
                if nested {
                    ui_state.apply_historical_activity_event(ActivityEvent::ToolStartedDetail {
                        id: activity_id.clone(),
                        detail: crate::tool_display::tool_activity_detail_pending(
                            &display_call,
                            crate::output::tool_display_label(&call),
                            crate::output::pending_activity_status(&call),
                        ),
                    });
                    hydrate_subagent_tool_call(&mut *ui_state, &activity_id, &call);
                    continue;
                }
                ui_state.apply_output_event_at(
                    &OutputEvent::ToolStarted {
                        label: crate::output::tool_display_label(&call),
                        call: Box::new(display_call),
                    },
                    Some(event.timestamp),
                );
                hydrate_subagent_tool_call(&mut *ui_state, &activity_id, &call);
            }
            Some(
                SessionEventKind::ToolResult
                | SessionEventKind::ToolDisplayResult
                | SessionEventKind::CodeModeToolResult,
            ) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut projected_assistant_chunk_text,
                    &mut pending_assistant_timestamp,
                );
                prior_assistant_chunk_text.push_str(&projected_assistant_chunk_text);
                projected_assistant_chunk_text.clear();
                match session_event_tool_result(event, &tool_calls) {
                    Ok((call, mut result)) => {
                        let assessment = assessments.for_result(event_index);
                        if !assessment.is_null() {
                            result.metadata["prompt_injection_protection"] = assessment.clone();
                        }
                        tool_calls.remove(&call.id);
                        let activity_id = tool_activity_ids
                            .get(&call.id)
                            .cloned()
                            .unwrap_or_else(|| ActivityId::new(history_tool_activity_id(&call)));
                        if call.name == tool_name::SUBAGENTS {
                            hydrate_subagent_tool_result(
                                &mut *ui_state,
                                &activity_id,
                                &call,
                                &result,
                            );
                        }
                        let mut display_call = call.clone();
                        display_call.id = activity_id.as_str().to_string();
                        if event.kind() == Some(SessionEventKind::CodeModeToolResult) {
                            let status = if result.success {
                                ActivityStatus::Success
                            } else {
                                ActivityStatus::Failed
                            };
                            ui_state.apply_historical_activity_event(
                                ActivityEvent::ToolResultDetail {
                                    id: activity_id.clone(),
                                    detail: crate::tool_display::tool_activity_detail(
                                        &display_call,
                                        &result,
                                        crate::output::tool_display_label(&call),
                                        status,
                                    ),
                                },
                            );
                            ui_state.apply_historical_activity_event(ActivityEvent::Finished {
                                id: activity_id,
                                status,
                                metadata: None,
                            });
                            continue;
                        }
                        ui_state.apply_output_event_at(
                            &OutputEvent::ToolResult {
                                changed_paths: Vec::new(),
                                summary: Box::new(crate::output::tool_display_summary(
                                    &call, &result,
                                )),
                                call: Box::new(display_call),
                                result: Box::new(result),
                            },
                            Some(event.timestamp),
                        );
                    }
                    Err(message) => {
                        ui_state.apply_output_event_at(
                            &OutputEvent::Diagnostic {
                                level: "warning".to_string(),
                                message,
                            },
                            Some(event.timestamp),
                        );
                    }
                }
            }
            Some(SessionEventKind::TurnStatus) => {
                let Some(payload) = event.turn_status_payload() else {
                    continue;
                };
                if matches!(
                    payload.status,
                    TurnStatus::Cancelled | TurnStatus::Failed | TurnStatus::CompactionRequired
                ) && !assistant_chunks_in_current_response
                    && pending_assistant_text.trim().is_empty()
                    && !restored_terminal_assistant_text
                    && let Some(text) = payload.assistant_text.as_deref()
                    && !text.trim().is_empty()
                {
                    ui_state.apply_output_event_at(
                        &OutputEvent::AssistantComplete {
                            text: text.to_string(),
                        },
                        Some(event.timestamp),
                    );
                    restored_terminal_assistant_text = true;
                }
                let status = match payload.status {
                    TurnStatus::Cancelled => Some(ActivityStatus::Canceled),
                    TurnStatus::Failed => Some(ActivityStatus::Failed),
                    _ => None,
                };
                if let Some(status) = status {
                    for (call_id, call) in &tool_calls {
                        if let Some(id) = tool_activity_ids.get(call_id) {
                            if call.name == tool_name::SUBAGENTS {
                                finish_outstanding_subagent_tasks(&mut *ui_state, id, status);
                            }
                            ui_state.apply_historical_activity_event(ActivityEvent::Finished {
                                id: id.clone(),
                                status,
                                metadata: None,
                            });
                        }
                    }
                    tool_calls.clear();
                }
            }
            Some(SessionEventKind::HookLifecycle) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut projected_assistant_chunk_text,
                    &mut pending_assistant_timestamp,
                );
                hydrate_hook_lifecycle_event(
                    ui_state,
                    event,
                    &tool_activity_ids,
                    &mut started_hooks,
                    &mut hook_activity_sequence,
                );
            }
            Some(SessionEventKind::HookContextInjection) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut projected_assistant_chunk_text,
                    &mut pending_assistant_timestamp,
                );
                hydrate_hook_context_injection_event(
                    ui_state,
                    event,
                    injected_content_settings,
                    &provider_context_content,
                    &tool_activity_ids,
                );
            }
            Some(SessionEventKind::Diagnostic) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut projected_assistant_chunk_text,
                    &mut pending_assistant_timestamp,
                );
                hydrate_diagnostic_event(ui_state, event);
            }
            Some(SessionEventKind::HookDiagnostic) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut projected_assistant_chunk_text,
                    &mut pending_assistant_timestamp,
                );
                hydrate_hook_diagnostic_event(ui_state, event);
            }
            Some(SessionEventKind::SubdirInstructionLoad) => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut projected_assistant_chunk_text,
                    &mut pending_assistant_timestamp,
                );
                hydrate_subdir_instruction_load_event(ui_state, event, &tool_activity_ids);
            }
            _ => {}
        }
    }
    flush_pending_assistant_history(
        ui_state,
        &mut pending_assistant_text,
        &mut projected_assistant_chunk_text,
        &mut pending_assistant_timestamp,
    );
    ui_state.finish_assistant_streaming();
    ui_state.session_usage.fold_completed_run();
}

fn hydrate_diagnostic_event(ui_state: &mut state::MissionControlState, event: &SessionEvent) {
    let Some(message) = sanitized_payload_str(&event.payload, "message") else {
        return;
    };
    let level =
        sanitized_payload_str(&event.payload, "level").unwrap_or_else(|| "warning".to_string());
    ui_state.apply_output_event_at(
        &OutputEvent::Diagnostic { level, message },
        Some(event.timestamp),
    );
}

fn hydrate_hook_diagnostic_event(ui_state: &mut state::MissionControlState, event: &SessionEvent) {
    let payload = &event.payload;
    let Some(message) = sanitized_payload_str(payload, "message") else {
        return;
    };
    let diagnostic = HookDiagnostic {
        phase: parse_hook_phase(
            sanitized_payload_str(payload, "phase")
                .as_deref()
                .unwrap_or("after_tool"),
        ),
        tool_name: sanitized_payload_str(payload, "tool")
            .or_else(|| sanitized_payload_str(payload, "target_tool"))
            .unwrap_or_else(|| "unknown".to_string()),
        label: sanitized_payload_str(payload, "label").unwrap_or_else(|| "hook".to_string()),
        category: match sanitized_payload_str(payload, "category").as_deref() {
            Some("exit") => HookFailureCategory::Exit,
            Some("timeout") => HookFailureCategory::Timeout,
            Some("stdin") => HookFailureCategory::Stdin,
            Some("output-limit") => HookFailureCategory::OutputLimit,
            _ => HookFailureCategory::Runner,
        },
        policy: match sanitized_payload_str(payload, "policy").as_deref() {
            Some("ignore") => HookFailurePolicy::Ignore,
            Some("block") => HookFailurePolicy::Block,
            Some("fail") => HookFailurePolicy::Fail,
            _ => HookFailurePolicy::Warn,
        },
        target_ran: payload
            .get("target_ran")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        message,
    };
    ui_state.apply_output_event_at(
        &OutputEvent::HookDiagnostic {
            diagnostic: Box::new(diagnostic),
        },
        Some(event.timestamp),
    );
}

fn provider_context_content_pairs(
    events: &[SessionEvent],
    settings: &InjectedContentSettings,
) -> std::collections::HashMap<String, String> {
    if settings.style != InjectedContentStyle::Content {
        return std::collections::HashMap::new();
    }

    let injections = events
        .iter()
        .filter(|event| event.kind() == Some(SessionEventKind::HookContextInjection))
        .filter_map(HydratedContextInjection::from_event)
        .collect::<Vec<_>>();
    let provider_items = events
        .iter()
        .filter(|event| event.kind() == Some(SessionEventKind::ProviderContextItem))
        .filter(|event| {
            event
                .payload
                .get("source")
                .and_then(serde_json::Value::as_str)
                != Some("subdir_agents")
        })
        .filter_map(provider_context_item_content)
        .collect::<Vec<_>>();

    let successful = injections
        .iter()
        .filter(|injection| injection.status == "success" && injection.item_count > 0)
        .collect::<Vec<_>>();
    let total_items = successful
        .iter()
        .map(|injection| injection.item_count)
        .sum::<usize>();
    if successful.is_empty() || total_items != provider_items.len() {
        return std::collections::HashMap::new();
    }
    let can_pair_by_order = successful
        .iter()
        .all(|injection| injection.injection_id.is_some())
        || successful.len() == 1;
    if !can_pair_by_order {
        return std::collections::HashMap::new();
    }

    let mut pairs = std::collections::HashMap::new();
    let mut cursor = 0usize;
    for injection in successful {
        let end = cursor.saturating_add(injection.item_count);
        let content = provider_items[cursor..end].join("\n");
        if !content.is_empty() {
            pairs.insert(injection.content_key(), bounded_injected_content(&content));
        }
        cursor = end;
    }
    pairs
}

#[derive(Debug, Clone)]
struct HydratedContextInjection {
    phase: HookPhase,
    label: String,
    target: String,
    status: String,
    item_count: usize,
    byte_count: usize,
    hook_index: usize,
    tool_call_id: Option<String>,
    injection_id: Option<String>,
}

impl HydratedContextInjection {
    fn from_event(event: &SessionEvent) -> Option<Self> {
        let payload = &event.payload;
        Some(Self {
            phase: parse_hook_phase(payload.get("phase")?.as_str()?),
            label: sanitized_payload_str(payload, "label").unwrap_or_else(|| "hook".to_string()),
            target: sanitized_payload_str(payload, "target_tool")
                .or_else(|| sanitized_payload_str(payload, "target"))
                .unwrap_or_else(|| "unknown".to_string()),
            status: sanitized_payload_str(payload, "status")
                .unwrap_or_else(|| "unknown".to_string()),
            item_count: payload
                .get("item_count")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0) as usize,
            byte_count: payload
                .get("byte_count")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0) as usize,
            hook_index: payload
                .get("hook_index")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0) as usize,
            tool_call_id: sanitized_payload_str(payload, "tool_call_id"),
            injection_id: sanitized_payload_str(payload, "injection_id"),
        })
    }

    fn content_key(&self) -> String {
        self.injection_id.clone().unwrap_or_else(|| {
            format!(
                "{}:{}:{}",
                self.phase.as_str(),
                self.target,
                self.hook_index
            )
        })
    }
}

fn parse_hook_phase(value: &str) -> HookPhase {
    match value {
        "before_tool" => HookPhase::Before,
        "after_assistant" => HookPhase::AfterAssistant,
        "after_reasoning" => HookPhase::AfterReasoning,
        _ => HookPhase::After,
    }
}

fn provider_context_item_content(event: &SessionEvent) -> Option<String> {
    let role = event.payload.get("role")?.as_str()?;
    if role != "user" {
        return None;
    }
    event
        .payload
        .get("content")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

fn hydrate_hook_context_injection_event(
    ui_state: &mut state::MissionControlState,
    event: &SessionEvent,
    settings: &InjectedContentSettings,
    content_pairs: &std::collections::HashMap<String, String>,
    tool_activity_ids: &std::collections::HashMap<String, ActivityId>,
) {
    if !settings.show_in_transcript && !settings.show_in_activity_tree {
        return;
    }
    let Some(injection) = HydratedContextInjection::from_event(event) else {
        return;
    };
    let content =
        if settings.style == InjectedContentStyle::Content && injection.status == "success" {
            injection
                .injection_id
                .as_ref()
                .and_then(|id| content_pairs.get(id).cloned())
                .or_else(|| content_pairs.get(&injection.content_key()).cloned())
        } else {
            None
        };
    let display = ProviderContextInjectionDisplay::new(
        injection.phase,
        injection.label.clone(),
        injection.target.clone(),
        injection.status.clone(),
        injection.item_count,
        injection.byte_count,
        content,
    );
    if settings.show_in_transcript {
        ui_state.apply_output_event_at(
            &OutputEvent::ProviderContextInjection {
                metadata: display.clone(),
            },
            Some(event.timestamp),
        );
    }
    if settings.show_in_activity_tree {
        hydrate_provider_context_injection_activity(
            ui_state,
            &injection,
            &display,
            tool_activity_ids,
        );
    }
}

fn hydrate_provider_context_injection_activity(
    ui_state: &mut state::MissionControlState,
    injection: &HydratedContextInjection,
    display: &ProviderContextInjectionDisplay,
    tool_activity_ids: &std::collections::HashMap<String, ActivityId>,
) {
    let parent_id = injection
        .tool_call_id
        .as_deref()
        .and_then(|call_id| tool_activity_ids.get(call_id).cloned());
    let id = provider_context_injection_activity_id(parent_id.as_ref(), injection);
    let metadata = provider_context_injection_activity_metadata(display);
    let status = if injection.status == "success" {
        ActivityStatus::Success
    } else {
        ActivityStatus::Failed
    };
    ui_state.apply_historical_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id,
        kind: ActivityKind::ProviderContextInjection,
        status: ActivityStatus::Running,
        metadata: metadata.clone(),
    });
    ui_state.apply_historical_activity_event(ActivityEvent::Finished {
        id,
        status,
        metadata: Some(metadata),
    });
}

fn provider_context_injection_activity_id(
    parent_activity_id: Option<&ActivityId>,
    injection: &HydratedContextInjection,
) -> ActivityId {
    let phase = injection.phase.as_str();
    if let Some(parent_activity_id) = parent_activity_id {
        parent_activity_id.child(format!(
            "{phase}-provider-context-injection-{}",
            injection.content_key()
        ))
    } else {
        ActivityId::new(format!(
            "provider-context-injection/{}/{}/{}",
            injection.target,
            phase,
            injection.content_key()
        ))
    }
}

fn provider_context_injection_activity_metadata(
    display: &ProviderContextInjectionDisplay,
) -> ActivityMetadata {
    ActivityMetadata {
        label: format!("provider context injection {}", display.label),
        detail: Some(format!(
            "provider context injection '{}' for {} {}: {} {} {} bytes",
            display.label,
            display.target,
            display.phase.as_str(),
            display.status,
            item_count_text(display.item_count),
            display.byte_count
        )),
        fields: vec![
            ("phase".to_string(), display.phase.as_str().to_string()),
            ("hook_label".to_string(), display.label.clone()),
            ("target".to_string(), display.target.clone()),
            ("status".to_string(), display.status.clone()),
            ("item_count".to_string(), display.item_count.to_string()),
            ("bytes".to_string(), display.byte_count.to_string()),
        ],
    }
}

fn item_count_text(count: usize) -> String {
    if count == 1 {
        "1 item".to_string()
    } else {
        format!("{count} items")
    }
}

fn bounded_injected_content(text: &str) -> String {
    const MAX_INJECTED_CONTENT_CHARS: usize = 2000;
    let redacted = redact_sensitive_text(text);
    let mut chars = redacted.chars();
    let truncated = chars
        .by_ref()
        .take(MAX_INJECTED_CONTENT_CHARS)
        .collect::<String>();
    if chars.next().is_some() {
        format!("{truncated}…")
    } else {
        truncated
    }
}

fn flush_pending_assistant_history(
    ui_state: &mut state::MissionControlState,
    pending_assistant_text: &mut String,
    projected_assistant_chunk_text: &mut String,
    pending_assistant_timestamp: &mut Option<chrono::DateTime<chrono::Utc>>,
) {
    if !pending_assistant_text.is_empty() {
        let text = std::mem::take(pending_assistant_text);
        projected_assistant_chunk_text.push_str(&text);
        let timestamp = pending_assistant_timestamp.take();
        ui_state.apply_output_event_at(&OutputEvent::AssistantDelta { text }, timestamp);
    } else {
        pending_assistant_timestamp.take();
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
) -> Result<(ToolCall, ToolResult), String> {
    let result_value = event.payload.get("result").ok_or_else(|| {
        "session replay warning: tool_result event missing result payload".to_string()
    })?;
    let result: ToolResult = serde_json::from_value(result_value.clone()).map_err(|_| {
        "session replay warning: tool_result event has malformed result payload".to_string()
    })?;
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
    Ok((call, result))
}

fn hydrate_subagent_tool_call(
    ui_state: &mut state::MissionControlState,
    parent_id: &ActivityId,
    call: &ToolCall,
) {
    if call.name != tool_name::SUBAGENTS {
        return;
    }
    let Some(arguments) = parse_bounded_subagents_args(&call.arguments) else {
        return;
    };
    for (index, task) in arguments.tasks.iter().enumerate() {
        let task_id = format!("g{}", index + 1);
        ui_state.apply_historical_activity_event(ActivityEvent::Started {
            id: ActivityId::new(format!("{}/{}", parent_id.as_str(), task_id)),
            parent_id: Some(parent_id.clone()),
            kind: ActivityKind::SubagentTask,
            status: ActivityStatus::Running,
            metadata: hydrated_subagent_task_metadata(&task_id, task),
        });
    }
}

fn hydrate_subagent_tool_result(
    ui_state: &mut state::MissionControlState,
    parent_id: &ActivityId,
    call: &ToolCall,
    result: &ToolResult,
) {
    let output = parse_bounded_subagents_output(&result.content);
    if let Some(output) = output.as_ref() {
        ensure_hydrated_subagent_parent(ui_state, parent_id, call);
        for task_result in &output.results {
            let Some(task_activity_id) =
                hydrated_subagent_task_activity_id(parent_id, &task_result.id)
            else {
                continue;
            };
            if !ui_state.nodes.contains_key(&task_activity_id) {
                ui_state.apply_historical_activity_event(ActivityEvent::Started {
                    id: task_activity_id,
                    parent_id: Some(parent_id.clone()),
                    kind: ActivityKind::SubagentTask,
                    status: ActivityStatus::Running,
                    metadata: hydrated_subagent_result_metadata(task_result),
                });
            }
        }
    }

    let task_ids = subagent_task_children(ui_state, parent_id);
    if task_ids.is_empty() {
        return;
    }

    let fallback_status = if result.success {
        ActivityStatus::Success
    } else {
        ActivityStatus::Failed
    };
    let mut reconciled = std::collections::HashSet::new();
    if let Some(output) = output {
        for task_result in &output.results {
            let Some(task_activity_id) =
                hydrated_subagent_task_activity_id(parent_id, &task_result.id)
            else {
                continue;
            };
            if !task_ids.contains(&task_activity_id) || !reconciled.insert(task_activity_id.clone())
            {
                continue;
            }
            finish_hydrated_subagent_task(
                ui_state,
                task_activity_id,
                Some(task_result),
                fallback_status,
            );
        }
    }

    for task_activity_id in task_ids {
        if !reconciled.contains(&task_activity_id) {
            finish_hydrated_subagent_task(ui_state, task_activity_id, None, fallback_status);
        }
    }
}

fn ensure_hydrated_subagent_parent(
    ui_state: &mut state::MissionControlState,
    parent_id: &ActivityId,
    call: &ToolCall,
) {
    if ui_state.nodes.contains_key(parent_id) {
        return;
    }
    ui_state.apply_historical_activity_event(ActivityEvent::Started {
        id: parent_id.clone(),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: crate::output::pending_activity_status(call),
        metadata: ActivityMetadata::new(crate::output::tool_display_label(call)),
    });
}

fn subagent_task_children(
    ui_state: &state::MissionControlState,
    parent_id: &ActivityId,
) -> Vec<ActivityId> {
    ui_state
        .children
        .get(parent_id)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|id| {
            ui_state
                .nodes
                .get(id)
                .is_some_and(|node| node.kind == ActivityKind::SubagentTask)
        })
        .collect()
}

fn finish_outstanding_subagent_tasks(
    ui_state: &mut state::MissionControlState,
    parent_id: &ActivityId,
    status: ActivityStatus,
) {
    for id in subagent_task_children(ui_state, parent_id) {
        let outstanding = ui_state.nodes.get(&id).is_some_and(|node| {
            matches!(
                node.status,
                ActivityStatus::Queued | ActivityStatus::Running | ActivityStatus::Writing
            )
        });
        if outstanding {
            ui_state.apply_historical_activity_event(ActivityEvent::Finished {
                id,
                status,
                metadata: None,
            });
        }
    }
}

fn finish_hydrated_subagent_task(
    ui_state: &mut state::MissionControlState,
    id: ActivityId,
    result: Option<&SubagentTaskResult>,
    fallback_status: ActivityStatus,
) {
    let status = result
        .map(subagent_result_activity_status)
        .unwrap_or(fallback_status);
    if let Some(result) = result {
        if let Some(usage) = result.usage {
            let request_sequence = usage.latest_request_sequence.unwrap_or_default();
            let final_usage = usage.latest_final;
            if !ui_state.session_usage.has_recorded_activity(id.as_str()) {
                ui_state
                    .session_usage
                    .observe(crate::tui::session_usage::SessionUsageRecord {
                        id: format!("legacy/activity/{}", id.as_str()),
                        usage: usage.whole_run,
                        request_sequence,
                        final_usage,
                    });
            }
            ui_state.apply_historical_activity_event(ActivityEvent::UsageSnapshot {
                id: id.clone(),
                usage,
                request_sequence,
                final_usage,
            });
        } else if !ui_state.session_usage.has_recorded_activity(id.as_str()) {
            ui_state.session_usage.incomplete = true;
        }
        ui_state.apply_historical_activity_event(ActivityEvent::FinalPreview {
            id: id.clone(),
            preview: subagent_result_preview(result),
            metadata: None,
            status: Some(status),
        });
    }
    ui_state.apply_historical_activity_event(ActivityEvent::Finished {
        id,
        status,
        metadata: None,
    });
}

fn parse_bounded_subagents_args(arguments: &serde_json::Value) -> Option<SubagentsArgs> {
    let serialized = serde_json::to_vec(arguments).ok()?;
    if serialized.len() > MAX_SUBAGENT_REPLAY_JSON_BYTES {
        return None;
    }
    let arguments: SubagentsArgs = serde_json::from_slice(&serialized).ok()?;
    arguments.validated_concurrency().ok()?;
    Some(arguments)
}

fn parse_bounded_subagents_output(content: &str) -> Option<SubagentsOutput> {
    if content.len() > MAX_SUBAGENT_REPLAY_JSON_BYTES {
        return None;
    }
    let output: SubagentsOutput = serde_json::from_str(content).ok()?;
    (output.results.len() <= MAX_SUBAGENT_TASKS).then_some(output)
}

fn hydrated_subagent_task_metadata(task_id: &str, task: &SubagentTask) -> ActivityMetadata {
    hydrated_subagent_metadata(
        task_id,
        &task.intent,
        task.identity.as_deref(),
        task.agent.as_deref(),
    )
}

fn hydrated_subagent_result_metadata(result: &SubagentTaskResult) -> ActivityMetadata {
    hydrated_subagent_metadata(
        &result.id,
        &result.intent,
        result.identity.as_deref(),
        result.agent.as_deref(),
    )
}

fn hydrated_subagent_metadata(
    task_id: &str,
    intent: &str,
    identity: Option<&str>,
    agent: Option<&str>,
) -> ActivityMetadata {
    let intent = bounded_subagent_metadata_value(intent);
    let intent = if intent.is_empty() {
        "task"
    } else {
        intent.as_str()
    };
    let label = format!("{task_id} · depth {HYDRATED_SUBAGENT_DEPTH} · {intent}");
    let mut metadata = ActivityMetadata::new(bounded_subagent_metadata_value(&label));
    metadata
        .fields
        .push(("depth".to_string(), HYDRATED_SUBAGENT_DEPTH.to_string()));
    if let Some(identity) = identity {
        let identity = bounded_subagent_metadata_value(identity);
        if !identity.is_empty() {
            metadata.fields.push(("identity".to_string(), identity));
        }
    }
    if let Some(agent) = agent {
        let agent = bounded_subagent_metadata_value(agent);
        if !agent.is_empty() {
            metadata.fields.push(("agent".to_string(), agent));
        }
    }
    metadata
}

fn bounded_subagent_metadata_value(value: &str) -> String {
    crate::tui::activity::sanitize_and_bound_preview(value)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn hydrated_subagent_task_activity_id(parent_id: &ActivityId, task_id: &str) -> Option<ActivityId> {
    let digits = task_id.strip_prefix('g')?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let index = digits.parse::<usize>().ok()?;
    if !(1..=MAX_SUBAGENT_TASKS).contains(&index) || format!("g{index}") != task_id {
        return None;
    }
    Some(ActivityId::new(format!(
        "{}/{}",
        parent_id.as_str(),
        task_id
    )))
}

fn subagent_result_activity_status(result: &SubagentTaskResult) -> ActivityStatus {
    match &result.status {
        SubagentStatus::Completed => ActivityStatus::Success,
        SubagentStatus::Failed => ActivityStatus::Failed,
    }
}

fn subagent_result_preview(result: &SubagentTaskResult) -> String {
    let preview = match &result.status {
        SubagentStatus::Completed => result.output.as_str(),
        SubagentStatus::Failed => result
            .error
            .as_deref()
            .filter(|error| !error.trim().is_empty())
            .unwrap_or(result.output.as_str()),
    };
    crate::tui::activity::sanitize_and_bound_preview(preview)
}

fn hydrate_subdir_instruction_load_event(
    ui_state: &mut state::MissionControlState,
    event: &SessionEvent,
    tool_activity_ids: &std::collections::HashMap<String, ActivityId>,
) {
    let payload = &event.payload;
    if payload.get("source").and_then(serde_json::Value::as_str) != Some("subdir_agents") {
        return;
    }
    if payload.get("status").and_then(serde_json::Value::as_str) != Some("success") {
        return;
    }
    let Some(path) = sanitized_payload_str(payload, "path") else {
        return;
    };
    let bytes = payload
        .get("bytes")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0) as usize;
    let parent_activity_id = payload
        .get("tool_call_id")
        .and_then(serde_json::Value::as_str)
        .and_then(|call_id| tool_activity_ids.get(call_id))
        .map(|id| id.as_str().to_string());
    ui_state.apply_output_event_at(
        &OutputEvent::SubdirInstructionInjection {
            path: std::path::PathBuf::from(&path),
            bytes,
            parent_activity_id: parent_activity_id.clone(),
        },
        Some(event.timestamp),
    );
    let id = ActivityId::new(format!(
        "history/subdir-instruction-load/{}",
        event.timestamp.timestamp_micros()
    ));
    let metadata = ActivityMetadata {
        label: format!("Loaded subdirectory instructions: {path}"),
        detail: Some(format!(
            "Loaded subdirectory instructions: {path} ({bytes} bytes)"
        )),
        fields: vec![
            ("source".to_string(), "subdir_agents".to_string()),
            ("path".to_string(), path),
            ("status".to_string(), "success".to_string()),
            ("bytes".to_string(), bytes.to_string()),
        ],
    };
    ui_state.apply_historical_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: parent_activity_id.map(ActivityId::new),
        kind: ActivityKind::ProviderContextInjection,
        status: ActivityStatus::Running,
        metadata: metadata.clone(),
    });
    ui_state.apply_historical_activity_event(ActivityEvent::Finished {
        id,
        status: ActivityStatus::Success,
        metadata: Some(metadata),
    });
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
            ui_state.apply_historical_activity_event(ActivityEvent::Started {
                id,
                parent_id,
                kind: ActivityKind::Hook,
                status: ActivityStatus::Running,
                metadata,
            });
        }
        "success" | "failed" | "blocked" | "ignored" => {
            if !started_hooks.contains(&id) {
                ui_state.apply_historical_activity_event(ActivityEvent::Started {
                    id: id.clone(),
                    parent_id,
                    kind: ActivityKind::Hook,
                    status: ActivityStatus::Running,
                    metadata: metadata.clone(),
                });
                started_hooks.insert(id.clone());
            }
            ui_state.apply_historical_activity_event(ActivityEvent::Finished {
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
mod tests;
