use super::{
    AgentOutputSink, AgentRunOutput,
    session_persistence::SessionPersistence,
    tool_continuation::{activity_id_for_call, tool_activity_metadata},
    turn_state::AgentTurnState,
};
use crate::{
    cancellation::AgentCancellation,
    hooks::{HookAction, HookDiagnostic, HookRuntime},
    output::{
        ActivityEvent, ActivityId, ActivityKind, ActivitySender, ActivityStatus, OutputEvent,
        ToolDispatchContext, tool_display_summary,
    },
    providers::{ProviderToolResult, ToolCall},
    sessions::{Session, SessionEventKind, try_record_session_event},
    tools::{ToolResult, ToolResultDisplay, ToolRuntime},
};
use serde_json::json;
use std::path::Path;

pub(super) struct StartedToolActivity {
    pub(super) activity_id: ActivityId,
    pub(super) activity_sender: Option<ActivitySender>,
    pub(super) display_call: ToolCall,
}

pub(super) fn emit_tool_started(
    output_sink: &mut Option<&mut dyn AgentOutputSink>,
    iteration: usize,
    tool_index: usize,
    call: &ToolCall,
) -> anyhow::Result<StartedToolActivity> {
    let activity_id = activity_id_for_call(iteration, tool_index, call);
    let mut display_call = call.clone();
    if display_call.id.trim().is_empty() {
        display_call.id = activity_id.as_str().to_string();
    }
    let parent_activity_id = output_sink
        .as_deref()
        .and_then(AgentOutputSink::current_parent_activity_id);
    let activity_sender = output_sink
        .as_deref()
        .and_then(AgentOutputSink::activity_sender);
    let metadata = tool_activity_metadata(call, None);
    if let Some(sink) = output_sink.as_deref_mut() {
        sink.output_event(OutputEvent::ToolStarted {
            call: Box::new(display_call.clone()),
            label: crate::output::tool_display_label(call),
        })?;
        sink.activity_event(ActivityEvent::Started {
            id: activity_id.clone(),
            parent_id: parent_activity_id,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata,
        })?;
    }
    Ok(StartedToolActivity {
        activity_id,
        activity_sender,
        display_call,
    })
}

pub(super) fn emit_tool_finished(
    output_sink: &mut Option<&mut dyn AgentOutputSink>,
    activity_id: ActivityId,
    call: &ToolCall,
    result: &ToolResult,
) -> anyhow::Result<()> {
    if let Some(sink) = output_sink.as_deref_mut() {
        sink.activity_event(ActivityEvent::Finished {
            id: activity_id,
            status: if result.success {
                ActivityStatus::Success
            } else {
                ActivityStatus::Failed
            },
            metadata: Some(tool_activity_metadata(call, Some(result))),
        })?;
    }
    Ok(())
}

pub(super) enum ToolExecutionOutcome {
    Dispatched {
        provider_result: ProviderToolResult,
        tool_result: ToolResult,
        after_hook_failure: Option<HookDiagnostic>,
        hook_diagnostics: Vec<HookDiagnostic>,
        persistence_error: Option<anyhow::Error>,
    },
    BeforeHookFailed {
        diagnostic: HookDiagnostic,
        hook_diagnostics: Vec<HookDiagnostic>,
    },
}

pub(super) fn before_hook_failure_activity_result(
    call: &ToolCall,
    diagnostic: &HookDiagnostic,
) -> ToolResult {
    ToolResult {
        tool_name: call.name.clone(),
        success: false,
        content: format!(
            "tool call failed by local before_tool hook policy: tool={} hook=<redacted> category={}",
            call.name,
            diagnostic.category.as_str()
        ),
        metadata: json!({"call_id": call.id.clone(), "hook_failed": true}),
        display: ToolResultDisplay::default(),
    }
}

pub(super) fn execute_tool_call(
    tools: Option<&ToolRuntime>,
    hooks: Option<&HookRuntime>,
    session: Option<&Session>,
    cwd: &Path,
    call: ToolCall,
    context: ToolDispatchContext,
) -> anyhow::Result<ToolExecutionOutcome> {
    let mut diagnostics = Vec::new();
    if let Some(hooks) = hooks {
        let outcome = hooks.run_before(&call);
        diagnostics.extend(outcome.diagnostics);
        match outcome.action {
            HookAction::Continue => {}
            HookAction::Block(diagnostic) => {
                diagnostics.push(diagnostic.clone());
                let result = ToolResult {
                    tool_name: call.name.clone(),
                    success: false,
                    content: format!(
                        "tool call blocked by local before_tool hook policy: tool={} hook=<redacted> category={}",
                        call.name,
                        diagnostic.category.as_str()
                    ),
                    metadata: json!({"call_id": call.id.clone(), "hook_blocked": true}),
                    display: ToolResultDisplay::default(),
                };
                let persistence_error = try_record_session_event(
                    session,
                    cwd,
                    SessionEventKind::ToolResult,
                    json!({"call_id": call.id.clone(), "result": result.clone()}),
                )
                .err();
                let provider_result = ProviderToolResult {
                    call_id: call.id,
                    tool_name: result.tool_name.clone(),
                    success: false,
                    output: result.content.clone(),
                };
                return Ok(ToolExecutionOutcome::Dispatched {
                    provider_result,
                    tool_result: result,
                    after_hook_failure: None,
                    hook_diagnostics: diagnostics,
                    persistence_error,
                });
            }
            HookAction::Fail(diagnostic) => {
                diagnostics.push(diagnostic.clone());
                return Ok(ToolExecutionOutcome::BeforeHookFailed {
                    diagnostic,
                    hook_diagnostics: diagnostics,
                });
            }
        }
    }

    let result = tools.map_or_else(
        || ToolResult {
            tool_name: call.name.clone(),
            success: false,
            content: "tool runtime is not configured".to_string(),
            metadata: json!({"call_id": call.id.clone()}),
            display: ToolResultDisplay::default(),
        },
        |tools| tools.dispatch_with_context(&call.name, call.arguments.clone(), context),
    );
    let persistence_error = try_record_session_event(
        session,
        cwd,
        SessionEventKind::ToolResult,
        json!({"call_id": call.id.clone(), "result": result.clone()}),
    )
    .err();
    let provider_result = ProviderToolResult {
        call_id: call.id.clone(),
        tool_name: result.tool_name.clone(),
        success: result.success,
        output: result.content.clone(),
    };

    let mut after_hook_failure = None;
    if let Some(hooks) = hooks {
        let outcome = hooks.run_after(&call, &result);
        diagnostics.extend(outcome.diagnostics);
        match outcome.action {
            HookAction::Continue => {}
            HookAction::Block(diagnostic) | HookAction::Fail(diagnostic) => {
                diagnostics.push(diagnostic.clone());
                after_hook_failure = Some(diagnostic);
            }
        }
    }

    Ok(ToolExecutionOutcome::Dispatched {
        provider_result,
        tool_result: result,
        after_hook_failure,
        hook_diagnostics: diagnostics,
        persistence_error,
    })
}

pub(super) fn emit_hook_diagnostics(
    session_persistence: &mut SessionPersistence<'_>,
    output_sink: &mut Option<&mut dyn AgentOutputSink>,
    diagnostics: &[HookDiagnostic],
) -> anyhow::Result<()> {
    for diagnostic in diagnostics {
        session_persistence.try_record(
            SessionEventKind::HookDiagnostic,
            json!({
                "phase": diagnostic.phase.as_str(),
                "tool": diagnostic.tool_name,
                "label": diagnostic.label,
                "category": diagnostic.category.as_str(),
                "policy": diagnostic.policy.as_str(),
                "target_ran": diagnostic.target_ran,
                "message": diagnostic.sanitized_message(),
            }),
            output_sink,
        )?;
        if let Some(sink) = output_sink.as_deref_mut() {
            sink.output_event(OutputEvent::HookDiagnostic {
                diagnostic: Box::new(diagnostic.clone()),
            })?;
        }
    }
    Ok(())
}

pub(super) struct ToolLifecycleRun<'a, 'sink, 'run> {
    pub(super) tool_calls: Vec<ToolCall>,
    pub(super) tools: Option<&'run ToolRuntime>,
    pub(super) hooks: Option<&'run HookRuntime>,
    pub(super) session: Option<&'run Session>,
    pub(super) cwd: &'run Path,
    pub(super) output_sink: &'a mut Option<&'sink mut dyn AgentOutputSink>,
    pub(super) cancellation: &'a AgentCancellation,
    pub(super) turn_state: &'a mut AgentTurnState,
    pub(super) output: &'a mut AgentRunOutput,
    pub(super) session_persistence: &'a mut SessionPersistence<'run>,
}

pub(super) fn run_tool_lifecycle(
    run: ToolLifecycleRun<'_, '_, '_>,
) -> anyhow::Result<Vec<ProviderToolResult>> {
    let mut next_request_tool_results = Vec::new();
    for (tool_index, call) in run.tool_calls.into_iter().enumerate() {
        run.cancellation.check()?;
        run.turn_state.register_tool_call(&call)?;
        run.session_persistence.try_record(
            SessionEventKind::ToolCall,
            json!({"id": call.id.clone(), "name": call.name.clone(), "arguments": call.arguments.clone()}),
            run.output_sink,
        )?;
        run.turn_state.append_function_call_if_missing(&call);
        let activity = emit_tool_started(
            run.output_sink,
            run.turn_state.iteration(),
            tool_index,
            &call,
        )?;
        let dispatch_context = ToolDispatchContext::new(
            Some(activity.activity_id.clone()),
            activity.activity_sender.clone(),
        );
        let outcome = execute_tool_call(
            run.tools,
            run.hooks,
            run.session,
            run.cwd,
            call.clone(),
            dispatch_context,
        )?;
        match outcome {
            ToolExecutionOutcome::Dispatched {
                provider_result,
                tool_result,
                after_hook_failure,
                hook_diagnostics,
                persistence_error,
            } => {
                if let Some(error) = persistence_error {
                    run.session_persistence.warn_once(run.output_sink, &error)?;
                }
                emit_hook_diagnostics(run.session_persistence, run.output_sink, &hook_diagnostics)?;
                let summary = tool_display_summary(&call, &tool_result);
                emit_tool_finished(run.output_sink, activity.activity_id, &call, &tool_result)?;
                run.turn_state.append_tool_result(provider_result.clone());
                next_request_tool_results.push(provider_result);
                run.output.tool_results.push(tool_result.clone());
                if let Some(sink) = run.output_sink.as_deref_mut() {
                    sink.output_event(OutputEvent::ToolResult {
                        summary: Box::new(summary),
                        call: Box::new(activity.display_call),
                        result: Box::new(tool_result),
                    })?;
                }

                if let Some(diagnostic) = after_hook_failure {
                    anyhow::bail!(diagnostic.sanitized_message());
                }
            }
            ToolExecutionOutcome::BeforeHookFailed {
                diagnostic,
                hook_diagnostics,
            } => {
                emit_hook_diagnostics(run.session_persistence, run.output_sink, &hook_diagnostics)?;
                let local_result = before_hook_failure_activity_result(&call, &diagnostic);
                emit_tool_finished(run.output_sink, activity.activity_id, &call, &local_result)?;
                anyhow::bail!(diagnostic.sanitized_message());
            }
        }
    }
    Ok(next_request_tool_results)
}
