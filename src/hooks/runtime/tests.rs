#[cfg(unix)]
use super::{HOOK_MAX_STDIN_BYTES, HookLifecycleStatus, cleanup_payload_ref_path};
use super::{
    HOOK_SCHEMA, HOOK_SCHEMA_VERSION, HookAction, HookContextInjectionRecord,
    HookContextInjectionRecordInput, HookContextInjectionStatus, HookDiagnostic,
    HookFailureCategory, HookPathPolicies, HookPhase, HookRuntime, MAX_AFFECTED_PATHS,
    affected_paths_for_call, hook_activity_metadata, parse_provider_context_stdout,
    payload_ref_root,
};
use crate::providers::{ChatMessage, ProviderConversationItem, ToolCall};
use crate::tools::ToolSettings;
#[cfg(unix)]
use crate::tools::{
    ToolResult, ToolResultDisplay,
    process::{recv_pipe_reader_with_timeout, spawn_blocking_test_pipe_reader},
};
#[cfg(unix)]
use crate::{
    cancellation::AgentCancellation,
    output::{ActivityEvent, ActivityKind, ActivitySender, HookContextMetadata, InvocationMode},
};
use crate::{
    config::{HookDefinition, HookFailurePolicy, HookPayloadMode, HookSettings},
    output::{ActivityId, ActivityStatus, ToolDispatchContext},
};
use serde_json::{Value, json};
use std::io;
use std::{
    fs,
    path::{Component, Path},
};
#[cfg(unix)]
use std::{
    io::Read,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

fn call(name: &str, arguments: Value) -> ToolCall {
    ToolCall {
        id: "call_1".to_string(),
        name: name.to_string(),
        arguments,
    }
}

fn build_payload(
    cwd: &Path,
    phase: HookPhase,
    hook: &HookDefinition,
    call: &ToolCall,
    result: Option<&crate::tools::ToolResult>,
    settings: &HookSettings,
) -> Value {
    let runtime = HookRuntime::new(cwd, settings.clone(), false).unwrap();
    let artifacts = runtime
        .build_payload(phase, hook, 0, call, result, None)
        .unwrap();
    serde_json::from_str(&artifacts.stdin_json).unwrap()
}

fn affected_path_values(
    cwd: &Path,
    tool_name: &str,
    path: &Path,
    policies: HookPathPolicies,
) -> Value {
    serde_json::to_value(affected_paths_for_call(
        cwd,
        &call(tool_name, json!({"path": path.display().to_string()})),
        policies,
    ))
    .unwrap()
}

fn affected_paths_from_args(
    cwd: &Path,
    tool_name: &str,
    arguments: Value,
    policies: HookPathPolicies,
) -> Value {
    serde_json::to_value(affected_paths_for_call(
        cwd,
        &call(tool_name, arguments),
        policies,
    ))
    .unwrap()
}

#[cfg(unix)]
fn collect_activity_context() -> (
    ToolDispatchContext,
    Arc<std::sync::Mutex<Vec<ActivityEvent>>>,
) {
    let events = Arc::new(std::sync::Mutex::new(Vec::new()));
    let captured = Arc::clone(&events);
    let sender: ActivitySender = Arc::new(move |event| {
        captured.lock().unwrap().push(event);
    });
    (
        ToolDispatchContext::new(Some(ActivityId::new("tool-parent")), Some(sender)),
        events,
    )
}

#[cfg(unix)]
fn hook_event_count(events: &Arc<std::sync::Mutex<Vec<ActivityEvent>>>) -> usize {
    events.lock().unwrap().len()
}

#[cfg(unix)]
fn result() -> ToolResult {
    ToolResult {
        tool_name: "read".to_string(),
        success: true,
        content: "tool output".to_string(),
        metadata: json!({}),
        display: ToolResultDisplay::default(),
    }
}

#[cfg(unix)]
fn write_stdout_hook(temp: &tempfile::TempDir, stdout: &str) {
    fs::write(temp.path().join("hook.out"), stdout).unwrap();
}

// --- after_assistant / after_reasoning phase tests ---

#[cfg(unix)]
fn message_hook_settings(
    phase: &str,
    command: &str,
    injection: bool,
    failure_policy: Option<HookFailurePolicy>,
) -> HookSettings {
    let mut settings = HookSettings {
        enabled: true,
        provider_context_injection: injection,
        ..HookSettings::default()
    };
    let hook = HookDefinition {
        label: Some(format!("{phase}-memory")),
        command: command.to_string(),
        failure_policy,
        ..HookDefinition::default()
    };
    match phase {
        "after_assistant" => settings.after_assistant = vec![hook],
        "after_reasoning" => settings.after_reasoning = vec![hook],
        _ => {}
    }
    settings
}
mod activity;
mod context_injection;
mod execution;
mod payloads;
