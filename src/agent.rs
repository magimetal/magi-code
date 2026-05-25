mod prompt;
mod tool_continuation;
mod turn_state;
mod util;

use self::{
    prompt::{build_system_prompt, build_system_prompt_with_prompt_dir_and_subagents},
    tool_continuation::{activity_id_for_call, tool_activity_metadata},
    turn_state::AgentTurnState,
    util::{
        estimate_provider_request_input_tokens, normalize_agent_identifier, safe_error_message,
        AssistantChunkBatch, AssistantOnlySink,
    },
};
use crate::{
    cancellation::{AgentCancellation, AgentRunCanceled},
    context::{
        build_conversation_replay, conversation_cache_material, usage_input_tokens, ContextBudget,
        ContextCache, ContextCacheEntry,
    },
    hooks::{HookAction, HookDiagnostic, HookRuntime},
    instructions::InstructionFile,
    output::{
        tool_display_summary, ActivityEvent, ActivityId, ActivityKind, ActivitySender,
        ActivityStatus, OutputEvent, ToolDispatchContext,
    },
    providers::{
        ChatMessage, Provider, ProviderConversationItem, ProviderEvent, ProviderRequest,
        ProviderToolResult, ToolCall, Usage,
    },
    sessions::{
        record_session_event, try_record_session_event, Session, SessionEventKind,
        SessionReadDiagnostic,
    },
    skills::SkillDiscovery,
    tool_display::format_tool_block,
    tools::{ToolResult, ToolResultDisplay, ToolRuntime},
};
use serde_json::json;
use std::path::{Path, PathBuf};

pub(crate) use crate::cancellation::is_run_canceled;

#[allow(dead_code)]
pub type AssistantTextSink<'a> = dyn FnMut(&str) -> anyhow::Result<()> + 'a;

pub trait AgentOutputSink {
    fn assistant_delta(&mut self, text: &str) -> anyhow::Result<()>;
    fn activity_event(&mut self, _event: ActivityEvent) -> anyhow::Result<()> {
        Ok(())
    }
    fn activity_sender(&self) -> Option<ActivitySender> {
        None
    }
    fn current_parent_activity_id(&self) -> Option<ActivityId> {
        None
    }
    fn tool_result(&mut self, call: &ToolCall, result: &ToolResult) -> anyhow::Result<()> {
        let block = format_tool_block(call, result);
        self.tool_block(&block)
    }
    fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
        match event {
            OutputEvent::AssistantDelta { text } => self.assistant_delta(&text),
            OutputEvent::ToolResult { call, result, .. } => self.tool_result(&call, &result),
            OutputEvent::SessionHeader { .. }
            | OutputEvent::UserPrompt { .. }
            | OutputEvent::ContextUsage { .. }
            | OutputEvent::AssistantComplete { .. }
            | OutputEvent::Diagnostic { .. }
            | OutputEvent::HookDiagnostic { .. }
            | OutputEvent::ToolStarted { .. } => Ok(()),
        }
    }
    fn tool_block(&mut self, block: &str) -> anyhow::Result<()>;
}

pub(crate) struct AgentRunRequest<'a, 'sink> {
    pub(crate) prompt: &'a str,
    pub(crate) tools: Option<&'a ToolRuntime>,
    pub(crate) hooks: Option<&'a HookRuntime>,
    pub(crate) session: Option<&'a Session>,
    pub(crate) cwd: &'a Path,
    pub(crate) output_sink: Option<&'sink mut dyn AgentOutputSink>,
    pub(crate) cancellation: AgentCancellation,
    pub(crate) session_title_job: Option<crate::session_titles::SessionTitleJob>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSession {
    provider_id: String,
    model: String,
    system_prompt: String,
    context_budget: ContextBudget,
    thinking_level: crate::thinking::ThinkingLevel,
    context_cache_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentRunOutput {
    pub text: String,
    pub usage: Option<Usage>,
    pub tool_results: Vec<ToolResult>,
}

struct InitialConversation {
    conversation: Vec<ProviderConversationItem>,
    session_read_diagnostics: Vec<SessionReadDiagnostic>,
}

impl AgentSession {
    #[cfg(test)]
    pub fn new(
        model: impl Into<String>,
        instructions: &[InstructionFile],
        skills: &SkillDiscovery,
    ) -> Self {
        Self::try_new(model, instructions, skills)
            .expect("bundled prompt templates must render successfully")
    }

    #[cfg(test)]
    pub fn try_new(
        model: impl Into<String>,
        instructions: &[InstructionFile],
        skills: &SkillDiscovery,
    ) -> anyhow::Result<Self> {
        Self::new_with_prompt_dir(model, None, instructions, skills)
    }

    pub fn new_with_prompt_dir(
        model: impl Into<String>,
        prompt_dir: Option<&Path>,
        instructions: &[InstructionFile],
        skills: &SkillDiscovery,
    ) -> anyhow::Result<Self> {
        Self::new_with_prompt_dir_and_subagents(model, prompt_dir, instructions, skills, None)
    }

    pub(crate) fn new_with_prompt_dir_and_subagents(
        model: impl Into<String>,
        prompt_dir: Option<&Path>,
        instructions: &[InstructionFile],
        skills: &SkillDiscovery,
        subagents_section: Option<&str>,
    ) -> anyhow::Result<Self> {
        let model = normalize_agent_identifier(model.into(), "model");
        Ok(Self {
            provider_id: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            model,
            system_prompt: match (prompt_dir, subagents_section) {
                (Some(prompt_dir), subagents_section) => {
                    build_system_prompt_with_prompt_dir_and_subagents(
                        Some(prompt_dir),
                        instructions,
                        skills,
                        subagents_section,
                    )?
                }
                (None, None) => build_system_prompt(instructions, skills)?,
                (None, Some(subagents_section)) => {
                    build_system_prompt_with_prompt_dir_and_subagents(
                        None,
                        instructions,
                        skills,
                        Some(subagents_section),
                    )?
                }
            },
            context_budget: ContextBudget::default(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            context_cache_dir: None,
        })
    }

    pub(crate) fn system_prompt(&self) -> &str {
        &self.system_prompt
    }

    pub(crate) fn with_appended_system_prompt(&self, section: &str) -> Self {
        let mut cloned = self.clone();
        let section = section.trim();
        if !section.is_empty() {
            cloned.system_prompt.push_str("\n\n");
            cloned.system_prompt.push_str(section);
        }
        cloned
    }

    pub fn with_provider_id(mut self, provider_id: impl Into<String>) -> Self {
        self.provider_id = normalize_agent_identifier(provider_id.into(), "provider");
        self
    }

    pub fn with_context_budget(mut self, budget: ContextBudget) -> Self {
        self.context_budget = budget;
        self
    }

    pub fn with_context_cache_dir(mut self, cache_dir: PathBuf) -> Self {
        self.context_cache_dir = Some(cache_dir);
        self
    }

    pub(crate) fn with_thinking_level(
        mut self,
        thinking_level: crate::thinking::ThinkingLevel,
    ) -> Self {
        self.thinking_level = thinking_level;
        self
    }

    // Compatibility wrapper used by external/simple callers; structured CLI uses output sinks.
    #[allow(dead_code)]
    pub fn run_print_with_tools<P: Provider + ?Sized>(
        &self,
        provider: &P,
        prompt: &str,
        tools: Option<&ToolRuntime>,
        session: Option<&Session>,
        cwd: &Path,
    ) -> anyhow::Result<AgentRunOutput> {
        self.run_print_with_tools_streaming(provider, prompt, tools, session, cwd, None)
    }

    // Compatibility wrapper for text-delta callbacks.
    #[allow(dead_code)]
    pub fn run_print_with_tools_streaming<P: Provider + ?Sized>(
        &self,
        provider: &P,
        prompt: &str,
        tools: Option<&ToolRuntime>,
        session: Option<&Session>,
        cwd: &Path,
        on_text_delta: Option<&mut AssistantTextSink<'_>>,
    ) -> anyhow::Result<AgentRunOutput> {
        match on_text_delta {
            Some(sink) => {
                let mut sink = AssistantOnlySink {
                    on_text_delta: sink,
                };
                self.run_print_with_tools_streaming_output(
                    provider,
                    prompt,
                    tools,
                    session,
                    cwd,
                    Some(&mut sink),
                )
            }
            None => self
                .run_print_with_tools_streaming_output(provider, prompt, tools, session, cwd, None),
        }
    }

    pub(crate) fn run_print_with_tools_streaming_output_cancellable<P: Provider + ?Sized>(
        &self,
        provider: &P,
        request: AgentRunRequest<'_, '_>,
    ) -> anyhow::Result<AgentRunOutput> {
        self.run_print_with_tools_streaming_output_inner(provider, request)
    }

    pub fn run_print_with_tools_streaming_output<P: Provider + ?Sized>(
        &self,
        provider: &P,
        prompt: &str,
        tools: Option<&ToolRuntime>,
        session: Option<&Session>,
        cwd: &Path,
        output_sink: Option<&mut dyn AgentOutputSink>,
    ) -> anyhow::Result<AgentRunOutput> {
        self.run_print_with_tools_streaming_output_inner(
            provider,
            AgentRunRequest {
                prompt,
                tools,
                hooks: None,
                session,
                cwd,
                output_sink,
                cancellation: AgentCancellation::default(),
                session_title_job: None,
            },
        )
    }

    fn run_print_with_tools_streaming_output_inner<P: Provider + ?Sized>(
        &self,
        provider: &P,
        mut run: AgentRunRequest<'_, '_>,
    ) -> anyhow::Result<AgentRunOutput> {
        let cancellation = run.cancellation;
        cancellation.check()?;
        let initial_conversation = self.build_initial_conversation(run.prompt, run.session)?;
        let base_conversation = initial_conversation.conversation;
        let initial_request = self.request_from_conversation(base_conversation.clone());
        self.ensure_request_context_fits(&initial_request)?;
        let mut session_persistence_warning_emitted = false;
        if let Err(error) = self.record_context_cache(&initial_request, run.session, run.cwd) {
            emit_session_persistence_warning_once(
                &mut run.output_sink,
                &mut session_persistence_warning_emitted,
                &error,
            )?;
        }
        record_session_event(
            run.session,
            run.cwd,
            SessionEventKind::UserInput,
            json!({"text": run.prompt}),
        )
        .map_err(|error| {
            anyhow::anyhow!("failed to persist user input before provider run: {error}")
        })?;
        if let (Some(session), Some(job)) = (run.session, run.session_title_job.take()) {
            if crate::session_titles::should_start_title_generation(session) {
                crate::session_titles::spawn_background(job);
            }
        }
        if let Some(sink) = run.output_sink.as_deref_mut() {
            sink.output_event(OutputEvent::UserPrompt {
                text: run.prompt.to_string(),
            })?;
        }
        emit_session_replay_diagnostics(
            &mut run.output_sink,
            &initial_conversation.session_read_diagnostics,
        )?;

        let mut output = AgentRunOutput::default();
        // Performance-sensitive: batch assistant_chunk persistence; only replace with proven faster behavior-preserving code.
        let mut assistant_chunk_batch = AssistantChunkBatch::new(run.session, run.cwd);
        let mut turn_state = AgentTurnState::default();
        loop {
            cancellation.check()?;
            let mut request_conversation = base_conversation.clone();
            request_conversation.extend(turn_state.request_items());
            let mut request = self.request_from_conversation(request_conversation);
            request.tool_results = turn_state.request_tool_results();
            self.ensure_request_context_fits(&request)?;
            if let Some(sink) = run.output_sink.as_deref_mut() {
                sink.output_event(OutputEvent::ContextUsage {
                    current_tokens: estimate_provider_request_input_tokens(&request),
                    max_tokens: self.context_budget.max_tokens,
                })?;
            }
            let mut tool_calls = Vec::new();
            let stream_result = provider.stream(request, &mut |event| {
                if cancellation.is_canceled() {
                    return Err(AgentRunCanceled.into());
                }
                match event {
                    ProviderEvent::TextDelta(delta) => {
                        output.text.push_str(&delta);
                        turn_state.push_assistant_delta(&delta);
                        assistant_chunk_batch.push(&delta);
                        if let Some(sink) = run.output_sink.as_deref_mut() {
                            if let Err(error) = sink.output_event(OutputEvent::AssistantDelta {
                                text: delta.clone(),
                            }) {
                                if let Err(persistence_error) = assistant_chunk_batch.flush() {
                                    emit_session_persistence_warning_once(
                                        &mut run.output_sink,
                                        &mut session_persistence_warning_emitted,
                                        &persistence_error,
                                    )?;
                                }
                                return Err(error);
                            }
                        }
                        if let Err(error) = assistant_chunk_batch.flush_if_full() {
                            emit_session_persistence_warning_once(
                                &mut run.output_sink,
                                &mut session_persistence_warning_emitted,
                                &error,
                            )?;
                        }
                    }
                    ProviderEvent::Usage(usage) => {
                        if let Some(sink) = run.output_sink.as_deref_mut() {
                            if let Err(error) = sink.output_event(OutputEvent::ContextUsage {
                                current_tokens: usage_input_tokens(&usage),
                                max_tokens: self.context_budget.max_tokens,
                            }) {
                                if let Err(persistence_error) = assistant_chunk_batch.flush() {
                                    emit_session_persistence_warning_once(
                                        &mut run.output_sink,
                                        &mut session_persistence_warning_emitted,
                                        &persistence_error,
                                    )?;
                                }
                                return Err(error);
                            }
                        }
                        output.usage = Some(usage);
                    }
                    ProviderEvent::ToolCall(call) => {
                        // Intentional ordering: flush text before tool processing; do not simplify unless equally ordered and faster.
                        if let Err(error) = assistant_chunk_batch.flush() {
                            emit_session_persistence_warning_once(
                                &mut run.output_sink,
                                &mut session_persistence_warning_emitted,
                                &error,
                            )?;
                        }
                        tool_calls.push(call);
                    }
                    ProviderEvent::ResponseItem(item) => {
                        turn_state.push_response_item(item.clone());
                        if let Err(error) = assistant_chunk_batch.flush() {
                            emit_session_persistence_warning_once(
                                &mut run.output_sink,
                                &mut session_persistence_warning_emitted,
                                &error,
                            )?;
                        }
                        if let Err(error) = try_record_session_event(
                            run.session,
                            run.cwd,
                            SessionEventKind::ProviderResponseItem,
                            json!({"item": item}),
                        ) {
                            emit_session_persistence_warning_once(
                                &mut run.output_sink,
                                &mut session_persistence_warning_emitted,
                                &error,
                            )?;
                        }
                    }
                    ProviderEvent::Done => {}
                }
                cancellation.check()
            });
            cancellation.check()?;
            if let Err(error) = stream_result {
                if let Err(persistence_error) = assistant_chunk_batch.flush() {
                    emit_session_persistence_warning_once(
                        &mut run.output_sink,
                        &mut session_persistence_warning_emitted,
                        &persistence_error,
                    )?;
                }
                return Err(error);
            }

            if tool_calls.is_empty() {
                cancellation.check()?;
                if let Err(error) = assistant_chunk_batch.flush() {
                    emit_session_persistence_warning_once(
                        &mut run.output_sink,
                        &mut session_persistence_warning_emitted,
                        &error,
                    )?;
                }
                if let Some(sink) = run.output_sink.as_deref_mut() {
                    sink.output_event(OutputEvent::AssistantComplete {
                        text: turn_state.assistant_segment().to_string(),
                    })?;
                }
                if let Err(error) = try_record_session_event(
                    run.session,
                    run.cwd,
                    SessionEventKind::AssistantOutput,
                    json!({"text": output.text, "usage": output.usage}),
                ) {
                    emit_session_persistence_warning_once(
                        &mut run.output_sink,
                        &mut session_persistence_warning_emitted,
                        &error,
                    )?;
                }
                break;
            }

            if !turn_state.assistant_segment().is_empty() {
                turn_state.prepare_tool_turn();
                if let Err(error) = assistant_chunk_batch.flush() {
                    emit_session_persistence_warning_once(
                        &mut run.output_sink,
                        &mut session_persistence_warning_emitted,
                        &error,
                    )?;
                }
                if let Some(sink) = run.output_sink.as_deref_mut() {
                    sink.output_event(OutputEvent::AssistantComplete {
                        text: turn_state.assistant_segment().to_string(),
                    })?;
                }
            }

            let mut next_request_tool_results = Vec::new();
            for (tool_index, call) in tool_calls.into_iter().enumerate() {
                cancellation.check()?;
                turn_state.register_tool_call(&call)?;
                if let Err(error) = append_tool_call_event(run.session, run.cwd, &call) {
                    emit_session_persistence_warning_once(
                        &mut run.output_sink,
                        &mut session_persistence_warning_emitted,
                        &error,
                    )?;
                }
                turn_state.append_function_call_if_missing(&call);
                let activity = emit_tool_started(
                    &mut run.output_sink,
                    turn_state.iteration(),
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
                            emit_session_persistence_warning_once(
                                &mut run.output_sink,
                                &mut session_persistence_warning_emitted,
                                &error,
                            )?;
                        }
                        emit_hook_diagnostics(
                            run.session,
                            run.cwd,
                            &mut run.output_sink,
                            &mut session_persistence_warning_emitted,
                            &hook_diagnostics,
                        )?;
                        let summary = tool_display_summary(&call, &tool_result);
                        emit_tool_finished(
                            &mut run.output_sink,
                            activity.activity_id,
                            &call,
                            &tool_result,
                        )?;
                        turn_state.append_tool_result(provider_result.clone());
                        next_request_tool_results.push(provider_result);
                        output.tool_results.push(tool_result.clone());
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
                        emit_hook_diagnostics(
                            run.session,
                            run.cwd,
                            &mut run.output_sink,
                            &mut session_persistence_warning_emitted,
                            &hook_diagnostics,
                        )?;
                        let local_result = before_hook_failure_activity_result(&call, &diagnostic);
                        emit_tool_finished(
                            &mut run.output_sink,
                            activity.activity_id,
                            &call,
                            &local_result,
                        )?;
                        anyhow::bail!(diagnostic.sanitized_message());
                    }
                }
            }
            turn_state.finish_tool_iteration(next_request_tool_results);
            cancellation.check()?;
        }
        Ok(output)
    }

    fn build_initial_conversation(
        &self,
        prompt: &str,
        session: Option<&Session>,
    ) -> anyhow::Result<InitialConversation> {
        let replay = build_conversation_replay(session)?;
        let _legacy_lossy_events = replay.legacy_lossy_events;
        let mut conversation = Vec::with_capacity(replay.items.len() + 2);
        conversation.push(ProviderConversationItem::Message(ChatMessage::system(
            self.system_prompt.clone(),
        )));
        conversation.extend(replay.items);
        conversation.push(ProviderConversationItem::Message(ChatMessage::user(
            prompt.to_string(),
        )));
        Ok(InitialConversation {
            conversation,
            session_read_diagnostics: replay.session_read_diagnostics,
        })
    }

    fn request_from_conversation(
        &self,
        conversation: Vec<ProviderConversationItem>,
    ) -> ProviderRequest {
        ProviderRequest::from_conversation(self.model.clone(), conversation)
            .with_thinking_level(self.thinking_level)
    }

    fn ensure_request_context_fits(&self, request: &ProviderRequest) -> anyhow::Result<()> {
        if !self.context_budget.enabled {
            return Ok(());
        }
        let estimated_tokens = estimate_provider_request_input_tokens(request);
        let threshold = self.context_budget.threshold_tokens();
        if estimated_tokens <= threshold {
            return Ok(());
        }
        anyhow::bail!(
            "full session history request is estimated at {estimated_tokens} tokens, exceeding threshold {threshold} tokens \
             (max_tokens={}, reserve_tokens={}); no history was omitted; start a new session or use a future explicit compaction feature",
            self.context_budget.max_tokens,
            self.context_budget.reserve_tokens
        )
    }

    fn record_context_cache(
        &self,
        request: &ProviderRequest,
        session: Option<&Session>,
        cwd: &Path,
    ) -> anyhow::Result<()> {
        let Some(cache_dir) = &self.context_cache_dir else {
            return Ok(());
        };
        let cache = ContextCache::new(cache_dir.clone());
        let input_material = conversation_cache_material(
            &self.provider_id,
            &self.model,
            &self.system_prompt,
            request.conversation_items(),
        );
        let key = ContextCache::key_for_material(&input_material, &[]);
        let token_estimate = estimate_provider_request_input_tokens(request);
        let (status, error) = match cache.read(&key) {
            Ok(Some(_)) => ("hit", None),
            Ok(None) => match cache.write(&ContextCacheEntry {
                key: key.clone(),
                token_estimate,
                messages: request.messages.clone(),
                input_material,
            }) {
                Ok(()) => ("miss_write", None),
                Err(error) => ("write_error", Some(safe_error_message(&error))),
            },
            Err(error) => ("read_error", Some(safe_error_message(&error))),
        };
        let mut payload = json!({"status": status, "key": key, "token_estimate": token_estimate});
        if let Some(error) = error {
            payload["error"] = json!(error);
        }
        try_record_session_event(session, cwd, SessionEventKind::ContextCache, payload)
    }
}

fn emit_session_replay_diagnostics(
    output_sink: &mut Option<&mut dyn AgentOutputSink>,
    diagnostics: &[SessionReadDiagnostic],
) -> anyhow::Result<()> {
    if diagnostics.is_empty() {
        return Ok(());
    }
    if let Some(sink) = output_sink.as_deref_mut() {
        sink.output_event(OutputEvent::Diagnostic {
            level: "warning".to_string(),
            message: format!(
                "session replay skipped {} unreadable JSONL line(s); continuing with valid session events only",
                diagnostics.len()
            ),
        })?;
    }
    Ok(())
}

fn emit_session_persistence_warning_once(
    output_sink: &mut Option<&mut dyn AgentOutputSink>,
    warning_emitted: &mut bool,
    error: &anyhow::Error,
) -> anyhow::Result<()> {
    if *warning_emitted {
        return Ok(());
    }
    *warning_emitted = true;
    if let Some(sink) = output_sink.as_deref_mut() {
        sink.output_event(OutputEvent::Diagnostic {
            level: "warning".to_string(),
            message: format!(
                "session persistence failed; future resume may be incomplete: {}",
                safe_error_message(error)
            ),
        })?;
    }
    Ok(())
}

struct StartedToolActivity {
    activity_id: ActivityId,
    activity_sender: Option<ActivitySender>,
    display_call: ToolCall,
}

fn emit_tool_started(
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

fn emit_tool_finished(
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

enum ToolExecutionOutcome {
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

fn before_hook_failure_activity_result(call: &ToolCall, diagnostic: &HookDiagnostic) -> ToolResult {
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

fn execute_tool_call(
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

fn emit_hook_diagnostics(
    session: Option<&Session>,
    cwd: &Path,
    output_sink: &mut Option<&mut dyn AgentOutputSink>,
    warning_emitted: &mut bool,
    diagnostics: &[HookDiagnostic],
) -> anyhow::Result<()> {
    for diagnostic in diagnostics {
        if let Err(error) = try_record_session_event(
            session,
            cwd,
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
        ) {
            emit_session_persistence_warning_once(output_sink, warning_emitted, &error)?;
        }
        if let Some(sink) = output_sink.as_deref_mut() {
            sink.output_event(OutputEvent::HookDiagnostic {
                diagnostic: Box::new(diagnostic.clone()),
            })?;
        }
    }
    Ok(())
}

fn append_tool_call_event(
    session: Option<&Session>,
    cwd: &Path,
    call: &ToolCall,
) -> anyhow::Result<()> {
    try_record_session_event(
        session,
        cwd,
        SessionEventKind::ToolCall,
        json!({"id": call.id.clone(), "name": call.name.clone(), "arguments": call.arguments.clone()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::SessionEvent;
    use serde_json::json;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    };

    #[derive(Default)]
    struct CapturingOutputSink {
        text: String,
        blocks: Vec<String>,
        outputs: Vec<OutputEvent>,
        activities: Vec<ActivityEvent>,
    }

    impl AgentOutputSink for CapturingOutputSink {
        fn assistant_delta(&mut self, text: &str) -> anyhow::Result<()> {
            self.text.push_str(text);
            Ok(())
        }

        fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
            match &event {
                OutputEvent::AssistantDelta { text } => self.text.push_str(text),
                OutputEvent::AssistantComplete { .. }
                | OutputEvent::ContextUsage { .. }
                | OutputEvent::Diagnostic { .. }
                | OutputEvent::HookDiagnostic { .. }
                | OutputEvent::ToolStarted { .. } => {}
                OutputEvent::ToolResult { call, result, .. } => {
                    self.blocks.push(format_tool_block(call, result));
                }
                OutputEvent::SessionHeader { .. } | OutputEvent::UserPrompt { .. } => {}
            }
            self.outputs.push(event);
            Ok(())
        }

        fn activity_event(&mut self, event: ActivityEvent) -> anyhow::Result<()> {
            self.activities.push(event);
            Ok(())
        }

        fn tool_block(&mut self, block: &str) -> anyhow::Result<()> {
            self.blocks.push(block.to_string());
            Ok(())
        }
    }

    #[derive(Clone, Copy)]
    enum SinkFailurePoint {
        ActivityStarted,
        ActivityFinished,
        ToolResult,
    }

    struct FailingOutputSink {
        failure_point: SinkFailurePoint,
        activities: Vec<ActivityEvent>,
        outputs: Vec<OutputEvent>,
    }

    impl FailingOutputSink {
        fn new(failure_point: SinkFailurePoint) -> Self {
            Self {
                failure_point,
                activities: Vec::new(),
                outputs: Vec::new(),
            }
        }
    }

    impl AgentOutputSink for FailingOutputSink {
        fn assistant_delta(&mut self, _text: &str) -> anyhow::Result<()> {
            Ok(())
        }

        fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
            if matches!(
                (&self.failure_point, &event),
                (SinkFailurePoint::ToolResult, OutputEvent::ToolResult { .. })
            ) {
                anyhow::bail!("sink tool result broke");
            }
            self.outputs.push(event);
            Ok(())
        }

        fn activity_event(&mut self, event: ActivityEvent) -> anyhow::Result<()> {
            if matches!(
                (&self.failure_point, &event),
                (
                    SinkFailurePoint::ActivityStarted,
                    ActivityEvent::Started { .. }
                ) | (
                    SinkFailurePoint::ActivityFinished,
                    ActivityEvent::Finished { .. }
                )
            ) {
                anyhow::bail!("sink activity broke");
            }
            self.activities.push(event);
            Ok(())
        }

        fn tool_block(&mut self, _block: &str) -> anyhow::Result<()> {
            Ok(())
        }
    }

    struct ScriptedProvider {
        responses: Mutex<Vec<Vec<ProviderEvent>>>,
        requests: Mutex<Vec<ProviderRequest>>,
    }

    impl ScriptedProvider {
        fn new(responses: Vec<Vec<ProviderEvent>>) -> Self {
            Self {
                responses: Mutex::new(responses.into_iter().rev().collect()),
                requests: Mutex::new(Vec::new()),
            }
        }

        fn requests(&self) -> Vec<ProviderRequest> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl Provider for ScriptedProvider {
        fn stream(
            &self,
            request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.requests.lock().unwrap().push(request);
            let events = self.responses.lock().unwrap().pop().unwrap_or_default();
            for event in events {
                on_event(event)?;
            }
            Ok(())
        }
    }

    struct CancelingProvider {
        cancel: Arc<AtomicBool>,
        requests: Mutex<Vec<ProviderRequest>>,
    }

    impl CancelingProvider {
        fn new(cancel: Arc<AtomicBool>) -> Self {
            Self {
                cancel,
                requests: Mutex::new(Vec::new()),
            }
        }
    }

    impl Provider for CancelingProvider {
        fn stream(
            &self,
            request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.requests.lock().unwrap().push(request);
            on_event(read_call("cancel_read"))?;
            self.cancel.store(true, Ordering::SeqCst);
            on_event(ProviderEvent::TextDelta("ignored".to_string()))?;
            Ok(())
        }
    }

    struct ActiveCancelingProvider {
        cancel: Arc<AtomicBool>,
        sent_events: Arc<Mutex<usize>>,
        total_events: usize,
    }

    impl ActiveCancelingProvider {
        fn new(cancel: Arc<AtomicBool>, total_events: usize) -> Self {
            Self {
                cancel,
                sent_events: Arc::new(Mutex::new(0)),
                total_events,
            }
        }

        fn sent_events(&self) -> usize {
            *self.sent_events.lock().unwrap()
        }
    }

    impl Provider for ActiveCancelingProvider {
        fn stream(
            &self,
            _request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            for index in 0..self.total_events {
                *self.sent_events.lock().unwrap() += 1;
                on_event(ProviderEvent::TextDelta(format!("chunk-{index}")))?;
                if index == 0 {
                    self.cancel.store(true, Ordering::SeqCst);
                }
            }
            Ok(())
        }
    }

    struct FailingProvider {
        events: Vec<ProviderEvent>,
    }

    struct SessionBreakingProvider {
        session_path: std::path::PathBuf,
    }

    impl Provider for SessionBreakingProvider {
        fn stream(
            &self,
            request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            let _ = request;
            if self.session_path.exists() {
                std::fs::remove_file(&self.session_path)?;
            }
            std::fs::create_dir(&self.session_path)?;
            on_event(ProviderEvent::TextDelta("still runs".to_string()))?;
            on_event(ProviderEvent::Done)?;
            Ok(())
        }
    }

    impl Provider for FailingProvider {
        fn stream(
            &self,
            _request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            for event in self.events.clone() {
                on_event(event)?;
            }
            anyhow::bail!("provider broke")
        }
    }

    fn assistant_chunk_text(events: &[SessionEvent]) -> String {
        events
            .iter()
            .filter(|event| event.event_type == "assistant_chunk")
            .filter_map(|event| event.payload["text"].as_str())
            .collect::<String>()
    }

    fn read_call(id: &str) -> ProviderEvent {
        ProviderEvent::ToolCall(ToolCall {
            id: id.to_string(),
            name: "read".to_string(),
            arguments: json!({"path":"file.txt"}),
        })
    }

    #[test]
    fn session_persistence_warning_is_emitted_once_per_run() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let provider = SessionBreakingProvider {
            session_path: session.path().to_path_buf(),
        };
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let output = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "prompt",
                None,
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(output.text, "still runs");
        let warnings = sink
            .outputs
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    OutputEvent::Diagnostic { level, message }
                        if level == "warning"
                            && message.contains("session persistence failed")
                            && message.contains("future resume may be incomplete")
                )
            })
            .count();
        assert_eq!(warnings, 1);
    }

    #[test]
    fn session_replay_read_diagnostics_emit_local_warning_without_provider_leak() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("safe").unwrap();
        let previous_user = SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"previous user text"}),
        );
        let previous_assistant = SessionEvent::new(
            "assistant_output",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"previous assistant text"}),
        );
        std::fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        std::fs::write(
            session.path(),
            format!(
                "{}\n{{\"access_token\":\"MALFORMED_LEAK_MARKER\",\n{}\n{{\"event_type\":\"truncated\"\n",
                serde_json::to_string(&previous_user).unwrap(),
                serde_json::to_string(&previous_assistant).unwrap()
            ),
        )
        .unwrap();
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("done".to_string()),
            ProviderEvent::Done,
        ]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "current prompt",
                None,
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        let requests = provider.requests();
        assert_eq!(requests.len(), 1);
        let request_debug = format!("{:?}", requests[0]);
        assert!(request_debug.contains("previous user text"));
        assert!(request_debug.contains("previous assistant text"));
        assert!(request_debug.contains("current prompt"));
        let diagnostic_messages = sink
            .outputs
            .iter()
            .filter_map(|event| match event {
                OutputEvent::Diagnostic { level, message } if level == "warning" => {
                    Some(message.as_str())
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(diagnostic_messages
            .iter()
            .any(|message| message.contains("session replay") && message.contains("2")));
        for forbidden in [
            "MALFORMED_LEAK_MARKER",
            "failed to parse",
            "line 2",
            "line 4",
            "session replay",
        ] {
            assert!(
                !request_debug.contains(forbidden),
                "request leaked {forbidden}"
            );
        }
    }

    #[test]
    fn optimization_harness_executes_large_synthetic_tool_set_before_continuation() {
        // Large count is fixture data for optimization measurement, not a runtime ceiling.
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "file text").unwrap();
        let tool_call_count = 128;
        let first_turn = (0..tool_call_count)
            .map(|index| read_call(&format!("call_{index}")))
            .chain(std::iter::once(ProviderEvent::Done))
            .collect::<Vec<_>>();
        let provider = ScriptedProvider::new(vec![
            first_turn,
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read many files",
                Some(&tools),
                None,
                temp.path(),
                None,
            )
            .unwrap();
        let requests = provider.requests();

        assert_eq!(output.tool_results.len(), tool_call_count);
        assert!(output.tool_results.iter().all(|result| result.success));
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1].tool_results.len(), tool_call_count);
        assert!(requests[1]
            .tool_results
            .iter()
            .any(|result| result.call_id == format!("call_{}", tool_call_count - 1)));
    }

    fn write_call(id: &str, path: &str, content: &str) -> ProviderEvent {
        ProviderEvent::ToolCall(ToolCall {
            id: id.to_string(),
            name: "write".to_string(),
            arguments: json!({"path": path, "content": content}),
        })
    }

    fn edit_call(id: &str, path: &str, old_text: &str, new_text: &str) -> ProviderEvent {
        ProviderEvent::ToolCall(ToolCall {
            id: id.to_string(),
            name: "edit".to_string(),
            arguments: json!({"path": path, "edits": [{"oldText": old_text, "newText": new_text}]}),
        })
    }

    #[test]
    fn cancellation_before_start_skips_provider_request() {
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let cancel = Arc::new(AtomicBool::new(true));

        let error = agent
            .run_print_with_tools_streaming_output_cancellable(
                &provider,
                AgentRunRequest {
                    prompt: "say hi",
                    tools: None,
                    hooks: None,
                    session: None,
                    cwd: Path::new("."),
                    output_sink: None,
                    cancellation: AgentCancellation::new(cancel),
                    session_title_job: None,
                },
            )
            .unwrap_err();

        assert!(is_run_canceled(&error));
        assert!(provider.requests().is_empty());
    }

    #[test]
    fn cancellation_during_provider_callback_stops_before_tool_dispatch() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "secret").unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let provider = CancelingProvider::new(Arc::clone(&cancel));
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let error = agent
            .run_print_with_tools_streaming_output_cancellable(
                &provider,
                AgentRunRequest {
                    prompt: "read file",
                    tools: Some(&tools),
                    hooks: None,
                    session: None,
                    cwd: temp.path(),
                    output_sink: Some(&mut sink),
                    cancellation: AgentCancellation::new(cancel),
                    session_title_job: None,
                },
            )
            .unwrap_err();

        assert!(is_run_canceled(&error));
        assert!(sink.blocks.is_empty());
        assert!(sink.outputs.iter().all(|event| !matches!(
            event,
            OutputEvent::ToolStarted { .. } | OutputEvent::ToolResult { .. }
        )));
    }

    #[test]
    fn cancellation_during_provider_callback_stops_active_stream_promptly() {
        let cancel = Arc::new(AtomicBool::new(false));
        let provider = ActiveCancelingProvider::new(Arc::clone(&cancel), 100);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let error = agent
            .run_print_with_tools_streaming_output_cancellable(
                &provider,
                AgentRunRequest {
                    prompt: "stream forever",
                    tools: None,
                    hooks: None,
                    session: None,
                    cwd: Path::new("."),
                    output_sink: None,
                    cancellation: AgentCancellation::new(cancel),
                    session_title_job: None,
                },
            )
            .unwrap_err();

        assert!(is_run_canceled(&error));
        assert!(
            provider.sent_events() < 100,
            "provider should stop when cancellation is observed instead of draining the script"
        );
    }

    #[cfg(unix)]
    #[test]
    fn hooks_warn_continue_and_do_not_change_provider_tool_output() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let hooks = HookRuntime::new(
            temp.path(),
            crate::config::HookSettings {
                enabled: true,
                before_tool: vec![crate::config::HookDefinition {
                    label: Some("noisy".into()),
                    command: "printf hook-secret; exit 7".into(),
                    failure_policy: Some(crate::config::HookFailurePolicy::Warn),
                    ..crate::config::HookDefinition::default()
                }],
                ..crate::config::HookSettings::default()
            },
            true,
        )
        .unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output_inner(
                &provider,
                AgentRunRequest {
                    prompt: "read file",
                    tools: Some(&tools),
                    hooks: Some(&hooks),
                    session: None,
                    cwd: temp.path(),
                    output_sink: Some(&mut sink),
                    cancellation: AgentCancellation::default(),
                    session_title_job: None,
                },
            )
            .unwrap();

        let requests = provider.requests();
        assert_eq!(requests[1].tool_results[0].output, "hello");
        assert!(!format!("{:?}", requests[1]).contains("hook-secret"));
        assert!(sink
            .outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::HookDiagnostic { .. })));
    }

    #[cfg(unix)]
    #[test]
    fn before_hook_block_prevents_target_tool_dispatch() {
        let temp = tempfile::TempDir::new().unwrap();
        let target = temp.path().join("blocked.txt");
        let provider = ScriptedProvider::new(vec![
            vec![
                write_call("call_write", "blocked.txt", "should-not-write"),
                ProviderEvent::Done,
            ],
            vec![ProviderEvent::Done],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let hooks = HookRuntime::new(
            temp.path(),
            crate::config::HookSettings {
                enabled: true,
                before_tool: vec![crate::config::HookDefinition {
                    label: Some("gate".into()),
                    command: "exit 9".into(),
                    failure_policy: Some(crate::config::HookFailurePolicy::Block),
                    ..crate::config::HookDefinition::default()
                }],
                ..crate::config::HookSettings::default()
            },
            true,
        )
        .unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        agent
            .run_print_with_tools_streaming_output_inner(
                &provider,
                AgentRunRequest {
                    prompt: "write file",
                    tools: Some(&tools),
                    hooks: Some(&hooks),
                    session: None,
                    cwd: temp.path(),
                    output_sink: None,
                    cancellation: AgentCancellation::default(),
                    session_title_job: None,
                },
            )
            .unwrap();

        assert!(!target.exists());
        let requests = provider.requests();
        assert!(requests[1].tool_results[0]
            .output
            .contains("blocked by local before_tool hook policy"));
        assert!(!requests[1].tool_results[0].output.contains("exit 9"));
    }

    #[cfg(unix)]
    #[test]
    fn before_hook_fail_emits_local_diagnostic_and_skips_tool_dispatch() {
        let temp = tempfile::TempDir::new().unwrap();
        let target = temp.path().join("blocked.txt");
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                write_call("call_write", "blocked.txt", "should-not-write"),
                ProviderEvent::Done,
            ],
            vec![ProviderEvent::Done],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let hooks = HookRuntime::new(
            temp.path(),
            crate::config::HookSettings {
                enabled: true,
                before_tool: vec![crate::config::HookDefinition {
                    label: Some("strict".into()),
                    command: "printf before-secret; exit 9".into(),
                    failure_policy: Some(crate::config::HookFailurePolicy::Fail),
                    ..crate::config::HookDefinition::default()
                }],
                ..crate::config::HookSettings::default()
            },
            true,
        )
        .unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let error = agent
            .run_print_with_tools_streaming_output_inner(
                &provider,
                AgentRunRequest {
                    prompt: "write file",
                    tools: Some(&tools),
                    hooks: Some(&hooks),
                    session: Some(&session),
                    cwd: temp.path(),
                    output_sink: Some(&mut sink),
                    cancellation: AgentCancellation::default(),
                    session_title_job: None,
                },
            )
            .unwrap_err()
            .to_string();

        assert!(error.contains("before_tool"));
        assert!(!error.contains("before-secret"));
        assert!(!target.exists());
        assert_eq!(provider.requests().len(), 1);
        assert_eq!(
            sink.outputs
                .iter()
                .filter(|event| matches!(event, OutputEvent::HookDiagnostic { .. }))
                .count(),
            1
        );
        assert!(!sink
            .outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::ToolResult { .. })));
        assert!(sink.activities.iter().any(|event| matches!(
            event,
            ActivityEvent::Finished {
                status: ActivityStatus::Failed,
                ..
            }
        )));
        let events = session.read_events().unwrap();
        assert_eq!(
            events
                .iter()
                .map(|event| event.event_type.as_str())
                .collect::<Vec<_>>(),
            vec!["user_input", "tool_call", "hook_diagnostic"]
        );
        let hook_event = events
            .iter()
            .find(|event| event.event_type == "hook_diagnostic")
            .unwrap();
        assert_eq!(hook_event.payload["phase"], "before_tool");
        assert_eq!(hook_event.payload["policy"], "fail");
        assert_eq!(hook_event.payload["target_ran"], false);
        assert!(!hook_event.payload["message"]
            .as_str()
            .unwrap()
            .contains("before-secret"));
        let request_debug = format!("{:?}", provider.requests());
        let cache_material = conversation_cache_material(
            "provider",
            "model",
            agent.system_prompt(),
            provider.requests()[0].conversation_items(),
        );
        for forbidden in [
            "before-secret",
            "hook_diagnostic",
            "before_tool",
            "hook exited with status",
        ] {
            assert!(
                !request_debug.contains(forbidden),
                "request leaked {forbidden}"
            );
            assert!(
                !cache_material.contains(forbidden),
                "material leaked {forbidden}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn after_hook_fail_preserves_tool_result_and_stops_before_provider_continuation() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("should-not-continue".into()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let hooks = HookRuntime::new(
            temp.path(),
            crate::config::HookSettings {
                enabled: true,
                after_tool: vec![crate::config::HookDefinition {
                    label: Some("strict".into()),
                    command: "printf after-secret; exit 4".into(),
                    failure_policy: Some(crate::config::HookFailurePolicy::Fail),
                    ..crate::config::HookDefinition::default()
                }],
                ..crate::config::HookSettings::default()
            },
            true,
        )
        .unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let error = agent
            .run_print_with_tools_streaming_output_inner(
                &provider,
                AgentRunRequest {
                    prompt: "read file",
                    tools: Some(&tools),
                    hooks: Some(&hooks),
                    session: None,
                    cwd: temp.path(),
                    output_sink: None,
                    cancellation: AgentCancellation::default(),
                    session_title_job: None,
                },
            )
            .unwrap_err()
            .to_string();

        assert!(error.contains("after_tool"));
        assert!(!error.contains("after-secret"));
        assert_eq!(provider.requests().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn after_hook_block_action_stops_before_provider_continuation() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("should-not-continue".into()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let hooks = HookRuntime::new(
            temp.path(),
            crate::config::HookSettings {
                enabled: true,
                after_tool: vec![crate::config::HookDefinition {
                    label: Some("invalid-after-block".into()),
                    command: "exit 4".into(),
                    failure_policy: Some(crate::config::HookFailurePolicy::Block),
                    ..crate::config::HookDefinition::default()
                }],
                ..crate::config::HookSettings::default()
            },
            true,
        )
        .unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let error = agent
            .run_print_with_tools_streaming_output_inner(
                &provider,
                AgentRunRequest {
                    prompt: "read file",
                    tools: Some(&tools),
                    hooks: Some(&hooks),
                    session: None,
                    cwd: temp.path(),
                    output_sink: None,
                    cancellation: AgentCancellation::default(),
                    session_title_job: None,
                },
            )
            .unwrap_err()
            .to_string();

        assert!(error.contains("after_tool"));
        assert_eq!(provider.requests().len(), 1);
    }

    #[test]
    fn thinking_level_is_attached_to_initial_and_continuation_requests() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("gpt-5", &[], &SkillDiscovery::default())
            .with_thinking_level(crate::thinking::ThinkingLevel::High);

        agent
            .run_print_with_tools(&provider, "read file", Some(&tools), None, temp.path())
            .unwrap();

        let requests = provider.requests();
        assert_eq!(requests.len(), 2);
        assert!(requests
            .iter()
            .all(|request| request.thinking_level == crate::thinking::ThinkingLevel::High));
    }

    #[test]
    fn text_only_run_does_not_continue() {
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("hello".to_string()),
            ProviderEvent::Done,
        ]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools(&provider, "say hi", None, None, Path::new("."))
            .unwrap();

        assert_eq!(output.text, "hello");
        assert_eq!(provider.requests().len(), 1);
    }

    #[test]
    fn text_only_run_streams_deltas_and_preserves_output() {
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("hel".to_string()),
            ProviderEvent::TextDelta("lo".to_string()),
            ProviderEvent::Done,
        ]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut streamed = Vec::new();
        let mut sink = |delta: &str| {
            streamed.push(delta.to_string());
            Ok(())
        };

        let output = agent
            .run_print_with_tools_streaming(
                &provider,
                "say hi",
                None,
                None,
                Path::new("."),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(streamed, vec!["hel", "lo"]);
        assert_eq!(output.text, "hello");
        assert_eq!(provider.requests().len(), 1);
    }

    #[test]
    fn assistant_delta_reaches_sink_before_best_effort_session_chunk_recording() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("hello".to_string()),
            ProviderEvent::Done,
        ]]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut event_types_seen_by_sink = Vec::new();
        let mut sink = |delta: &str| {
            assert_eq!(delta, "hello");
            event_types_seen_by_sink = session
                .read_events()
                .unwrap()
                .into_iter()
                .map(|event| event.event_type)
                .collect::<Vec<_>>();
            Ok(())
        };

        let output = agent
            .run_print_with_tools_streaming(
                &provider,
                "say hi",
                None,
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(output.text, "hello");
        assert_eq!(event_types_seen_by_sink, vec!["user_input"]);
        let final_event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(
            final_event_types,
            vec!["user_input", "assistant_chunk", "assistant_output"]
        );
    }

    #[test]
    fn streaming_sink_error_returns_after_provider_callback_without_final_output() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("ok".to_string()),
            ProviderEvent::TextDelta("fail".to_string()),
            read_call("call_after_error"),
            ProviderEvent::TextDelta("after".to_string()),
            ProviderEvent::Done,
        ]]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut streamed = Vec::new();
        let mut sink = |delta: &str| {
            streamed.push(delta.to_string());
            if delta == "fail" {
                anyhow::bail!("sink broke");
            }
            Ok(())
        };

        let error = agent
            .run_print_with_tools_streaming(
                &provider,
                "say hi",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap_err()
            .to_string();

        assert_eq!(error, "sink broke");
        assert_eq!(streamed, vec!["ok", "fail"]);
        let events = session.read_events().unwrap();
        assert_eq!(
            events
                .iter()
                .map(|event| event.event_type.as_str())
                .collect::<Vec<_>>(),
            vec!["user_input", "assistant_chunk"]
        );
        assert_eq!(assistant_chunk_text(&events), "okfail");
    }

    #[test]
    fn streaming_preserves_usage_accounting() {
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("hello".to_string()),
            ProviderEvent::Usage(Usage {
                input: 1,
                output: 2,
                cache_read: 3,
                cache_write: 4,
                total: 10,
            }),
            ProviderEvent::Done,
        ]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut streamed = String::new();
        let mut sink = |delta: &str| {
            streamed.push_str(delta);
            Ok(())
        };

        let output = agent
            .run_print_with_tools_streaming(
                &provider,
                "say hi",
                None,
                None,
                Path::new("."),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(streamed, "hello");
        assert_eq!(output.usage.unwrap().total, 10);
    }

    #[test]
    fn agent_streaming_batches_assistant_chunk_persistence() {
        let temp = tempfile::TempDir::new().unwrap();
        let deltas = (0..100)
            .map(|index| ProviderEvent::TextDelta(format!("{index},")))
            .chain(std::iter::once(ProviderEvent::Done))
            .collect::<Vec<_>>();
        let provider = ScriptedProvider::new(vec![deltas]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let output = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "count",
                None,
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        let expected = (0..100)
            .map(|index| format!("{index},"))
            .collect::<String>();
        assert_eq!(output.text, expected);
        let streamed = sink
            .outputs
            .iter()
            .filter_map(|event| match event {
                OutputEvent::AssistantDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(streamed.len(), 100);
        assert_eq!(streamed.concat(), expected);
        let events = session.read_events().unwrap();
        let assistant_chunks = events
            .iter()
            .filter(|event| event.event_type == "assistant_chunk")
            .count();
        assert!(assistant_chunks < 100);
        assert_eq!(assistant_chunk_text(&events), expected);
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "assistant_output")
                .count(),
            1
        );
    }

    #[test]
    fn text_then_tool_flushes_assistant_chunk_before_tool_call() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::TextDelta("before ".to_string()),
                ProviderEvent::TextDelta("tool".to_string()),
                read_call("call_1"),
                ProviderEvent::Done,
            ],
            vec![ProviderEvent::Done],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        agent
            .run_print_with_tools(&provider, "read", Some(&tools), Some(&session), temp.path())
            .unwrap();

        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(event_types[1], "assistant_chunk");
        assert_eq!(event_types[2], "tool_call");
    }

    #[test]
    fn provider_error_flushes_pending_assistant_chunk() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = FailingProvider {
            events: vec![ProviderEvent::TextDelta("partial".to_string())],
        };
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let error = agent
            .run_print_with_tools(&provider, "say", None, Some(&session), temp.path())
            .unwrap_err()
            .to_string();

        assert_eq!(error, "provider broke");
        let events = session.read_events().unwrap();
        assert_eq!(assistant_chunk_text(&events), "partial");
        assert!(!events
            .iter()
            .any(|event| event.event_type == "assistant_output"));
    }

    #[test]
    fn provider_error_does_not_emit_assistant_complete_for_partial_output() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = FailingProvider {
            events: vec![ProviderEvent::TextDelta("partial".to_string())],
        };
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let error = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "say",
                None,
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap_err()
            .to_string();

        assert_eq!(error, "provider broke");
        assert!(sink.outputs.iter().any(
            |event| matches!(event, OutputEvent::AssistantDelta { text } if text == "partial")
        ));
        assert!(!sink
            .outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::AssistantComplete { .. })));
        let events = session.read_events().unwrap();
        assert_eq!(assistant_chunk_text(&events), "partial");
        assert!(!events
            .iter()
            .any(|event| event.event_type == "assistant_output"));
    }

    #[test]
    fn streaming_tool_turn_preserves_session_event_order() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("read ".to_string()),
                ProviderEvent::TextDelta("complete".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut streamed = String::new();
        let mut sink = |delta: &str| {
            streamed.push_str(delta);
            Ok(())
        };

        let output = agent
            .run_print_with_tools_streaming(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(streamed, "read complete");
        assert_eq!(output.text, "read complete");
        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(
            event_types,
            vec![
                "user_input",
                "tool_call",
                "tool_result",
                "assistant_chunk",
                "assistant_output"
            ]
        );
    }

    #[test]
    fn sink_error_during_activity_started_stops_before_dispatch() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = FailingOutputSink::new(SinkFailurePoint::ActivityStarted);

        let error = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap_err()
            .to_string();

        assert_eq!(error, "sink activity broke");
        assert_eq!(provider.requests().len(), 1);
        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(event_types, vec!["user_input", "tool_call"]);
    }

    #[test]
    fn sink_error_during_activity_finished_stops_without_continuation() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = FailingOutputSink::new(SinkFailurePoint::ActivityFinished);

        let error = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap_err()
            .to_string();

        assert_eq!(error, "sink activity broke");
        assert_eq!(provider.requests().len(), 1);
        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(event_types, vec!["user_input", "tool_call", "tool_result"]);
    }

    #[test]
    fn sink_error_during_tool_result_stops_without_continuation() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = FailingOutputSink::new(SinkFailurePoint::ToolResult);

        let error = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap_err()
            .to_string();

        assert_eq!(error, "sink tool result broke");
        assert_eq!(provider.requests().len(), 1);
        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(event_types, vec!["user_input", "tool_call", "tool_result"]);
    }

    #[test]
    fn context_usage_estimate_emits_before_first_provider_response_with_budget_max() {
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("hello".to_string()),
            ProviderEvent::Done,
        ]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_budget(crate::context::ContextBudget {
                max_tokens: 777,
                reserve_tokens: 0,
                ..crate::context::ContextBudget::default()
            });
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "say hi",
                None,
                None,
                Path::new("."),
                Some(&mut sink),
            )
            .unwrap();

        assert!(matches!(sink.outputs[0], OutputEvent::UserPrompt { .. }));
        assert!(matches!(
            sink.outputs[1],
            OutputEvent::ContextUsage {
                current_tokens,
                max_tokens: 777,
            } if current_tokens > 0
        ));
        assert!(matches!(
            sink.outputs[2],
            OutputEvent::AssistantDelta { .. }
        ));
    }

    #[test]
    fn context_usage_emits_again_before_tool_continuation_request() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_budget(crate::context::ContextBudget {
                max_tokens: 888,
                reserve_tokens: 0,
                ..crate::context::ContextBudget::default()
            });
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        let usage_positions = sink
            .outputs
            .iter()
            .enumerate()
            .filter_map(|(index, event)| match event {
                OutputEvent::ContextUsage { max_tokens, .. } => {
                    assert_eq!(*max_tokens, 888);
                    Some(index)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(usage_positions.len(), 2);
        let tool_result_position = sink
            .outputs
            .iter()
            .position(|event| matches!(event, OutputEvent::ToolResult { .. }))
            .unwrap();
        let second_delta_position = sink
            .outputs
            .iter()
            .position(
                |event| matches!(event, OutputEvent::AssistantDelta { text } if text == "done"),
            )
            .unwrap();
        assert!(tool_result_position < usage_positions[1]);
        assert!(usage_positions[1] < second_delta_position);
    }

    #[test]
    fn context_usage_refreshes_from_provider_usage_input_tokens() {
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::Usage(Usage {
                input: 42,
                output: 9000,
                total: 9042,
                ..Usage::default()
            }),
            ProviderEvent::Done,
        ]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_budget(crate::context::ContextBudget {
                max_tokens: 999,
                reserve_tokens: 0,
                ..crate::context::ContextBudget::default()
            });
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "usage",
                None,
                None,
                Path::new("."),
                Some(&mut sink),
            )
            .unwrap();

        assert!(sink.outputs.iter().any(|event| matches!(
            event,
            OutputEvent::ContextUsage {
                current_tokens: 42,
                max_tokens: 999,
            }
        )));
    }

    #[test]
    fn assistant_complete_after_tool_interleave_contains_current_segment_only() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "file contents").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::TextDelta("I'll read.".to_string()),
                read_call("call_1"),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("Done.".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let output = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "inspect file",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(output.text, "I'll read.Done.");
        assert_eq!(sink.text, "I'll read.Done.");
        assert!(matches!(
            sink.outputs.as_slice(),
            [
                OutputEvent::UserPrompt { .. },
                OutputEvent::ContextUsage { .. },
                OutputEvent::AssistantDelta { text: first },
                OutputEvent::AssistantComplete { text: first_complete },
                OutputEvent::ToolStarted { .. },
                OutputEvent::ToolResult { .. },
                OutputEvent::ContextUsage { .. },
                OutputEvent::AssistantDelta { text: second },
                OutputEvent::AssistantComplete { text: complete },
            ] if first == "I'll read."
                && first_complete == "I'll read."
                && second == "Done."
                && complete == "Done."
        ));
        assert!(matches!(
            provider.requests()[1].conversation_items()[2],
            ProviderConversationItem::Message(ref message)
                if message.role == crate::providers::MessageRole::Assistant
                    && message.content == "I'll read."
        ));
        assert!(matches!(
            provider.requests()[1].conversation_items()[3],
            ProviderConversationItem::ResponseItem(ref item)
                if item["type"] == "function_call" && item["call_id"] == "call_1"
        ));
        assert!(matches!(
            provider.requests()[1].conversation_items()[4],
            ProviderConversationItem::ToolResult(ref result)
                if result.call_id == "call_1" && result.output == "file contents"
        ));
    }

    #[test]
    fn assistant_complete_emitted_before_tool_result_for_pre_tool_segment_recovery() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "file contents").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::TextDelta("I'll read.".to_string()),
                read_call("call_1"),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("Done.".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let output = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "inspect file",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(output.text, "I'll read.Done.");
        assert!(matches!(
            sink.outputs.as_slice(),
            [
                OutputEvent::UserPrompt { .. },
                OutputEvent::ContextUsage { .. },
                OutputEvent::AssistantDelta { text: first_delta },
                OutputEvent::AssistantComplete { text: first_complete },
                OutputEvent::ToolStarted { .. },
                OutputEvent::ToolResult { .. },
                OutputEvent::ContextUsage { .. },
                OutputEvent::AssistantDelta { text: second_delta },
                OutputEvent::AssistantComplete { text: second_complete },
            ] if first_delta == "I'll read."
                && first_complete == "I'll read."
                && second_delta == "Done."
                && second_complete == "Done."
        ));
    }

    #[test]
    fn write_tool_start_event_precedes_result_and_provider_gets_raw_output() {
        let temp = tempfile::TempDir::new().unwrap();
        let target = temp.path().join("new.txt");
        let provider = ScriptedProvider::new(vec![
            vec![
                write_call("call_write", "new.txt", "secret payload"),
                ProviderEvent::Done,
            ],
            vec![ProviderEvent::Done],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "write file",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        let start_position = sink
            .outputs
            .iter()
            .position(|event| matches!(event, OutputEvent::ToolStarted { call, .. } if call.id == "call_write"))
            .unwrap();
        let result_position = sink
            .outputs
            .iter()
            .position(|event| matches!(event, OutputEvent::ToolResult { call, .. } if call.id == "call_write"))
            .unwrap();
        assert!(start_position < result_position);
        assert_eq!(std::fs::read_to_string(target).unwrap(), "secret payload");
        let requests = provider.requests();
        assert!(requests[1].tool_results[0].output.contains("wrote"));
        assert!(!requests[1].tool_results[0].output.contains("RUNNING"));
        assert!(!requests[1].tool_results[0].output.contains("TOOL START"));
    }

    #[test]
    fn edit_tool_start_event_precedes_failure_result_and_provider_gets_raw_error() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                edit_call("call_edit", "file.txt", "missing", "secret replacement"),
                ProviderEvent::Done,
            ],
            vec![ProviderEvent::Done],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "edit file",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        let start_position = sink
            .outputs
            .iter()
            .position(|event| matches!(event, OutputEvent::ToolStarted { call, .. } if call.id == "call_edit"))
            .unwrap();
        let result_position = sink
            .outputs
            .iter()
            .position(|event| matches!(event, OutputEvent::ToolResult { call, result, .. } if call.id == "call_edit" && !result.success))
            .unwrap();
        assert!(start_position < result_position);
        let requests = provider.requests();
        assert_eq!(
            requests[1].tool_results[0].output,
            sink.outputs
                .iter()
                .find_map(|event| match event {
                    OutputEvent::ToolResult { result, .. } => Some(result.content.clone()),
                    _ => None,
                })
                .unwrap()
        );
        assert!(!requests[1].tool_results[0].output.contains("RUNNING"));
        assert!(!requests[1].tool_results[0].output.contains("TOOL START"));
    }

    #[test]
    fn write_start_activity_happens_before_file_mutation_and_session_order_is_unchanged() {
        struct FileAbsentOnStartSink {
            target: std::path::PathBuf,
            outputs: Vec<OutputEvent>,
            activities: Vec<ActivityEvent>,
        }

        impl AgentOutputSink for FileAbsentOnStartSink {
            fn assistant_delta(&mut self, _text: &str) -> anyhow::Result<()> {
                Ok(())
            }

            fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
                self.outputs.push(event);
                Ok(())
            }

            fn activity_event(&mut self, event: ActivityEvent) -> anyhow::Result<()> {
                if matches!(event, ActivityEvent::Started { .. }) {
                    assert!(
                        !self.target.exists(),
                        "write executed before started activity event"
                    );
                }
                self.activities.push(event);
                Ok(())
            }

            fn tool_block(&mut self, _block: &str) -> anyhow::Result<()> {
                Ok(())
            }
        }

        let temp = tempfile::TempDir::new().unwrap();
        let target = temp.path().join("new.txt");
        let provider = ScriptedProvider::new(vec![
            vec![
                write_call("call_write", "new.txt", "hello"),
                ProviderEvent::Done,
            ],
            vec![ProviderEvent::Done],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = FileAbsentOnStartSink {
            target,
            outputs: Vec::new(),
            activities: Vec::new(),
        };

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "write file",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert!(matches!(
            sink.activities.as_slice(),
            [
                ActivityEvent::Started { .. },
                ActivityEvent::Finished { .. }
            ]
        ));
        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(
            event_types,
            vec!["user_input", "tool_call", "tool_result", "assistant_output"]
        );
    }

    #[test]
    fn lifecycle_events_wrap_tool_result_without_persistence_or_provider_changes() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert!(matches!(sink.outputs[0], OutputEvent::UserPrompt { .. }));
        assert!(
            matches!(sink.activities[0], ActivityEvent::Started { ref id, .. } if id.as_str() == "call_1")
        );
        assert!(
            matches!(sink.activities[1], ActivityEvent::Finished { ref id, status: ActivityStatus::Success, .. } if id.as_str() == "call_1")
        );
        assert_eq!(sink.activities.len(), 2);
        assert!(matches!(
            sink.outputs
                .iter()
                .find(|event| matches!(event, OutputEvent::ToolResult { .. })),
            Some(OutputEvent::ToolResult { .. })
        ));

        let requests = provider.requests();
        assert_eq!(requests[1].tool_results[0].output, "hello");
        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(
            event_types,
            vec![
                "user_input",
                "tool_call",
                "tool_result",
                "assistant_chunk",
                "assistant_output"
            ]
        );
    }

    #[test]
    fn tool_result_reconciliation_does_not_emit_redundant_final_activity_delta() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert!(sink
            .activities
            .iter()
            .all(|event| !matches!(event, ActivityEvent::Delta { .. })));
        assert!(sink
            .outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::ToolResult { .. })));
    }

    #[test]
    fn fallback_tool_result_uses_display_activity_id_without_provider_continuation_change() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call(""), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert!(matches!(
            sink.outputs.iter().find(|event| matches!(event, OutputEvent::ToolResult { .. })),
            Some(OutputEvent::ToolResult { call, .. }) if call.id == "turn-0/tool-0-read"
        ));
        let requests = provider.requests();
        assert_eq!(requests[1].tool_results[0].call_id, "");
    }

    #[test]
    fn agent_continues_after_one_tool_result_and_records_session_events() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("read complete".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
            )
            .unwrap();

        assert_eq!(output.text, "read complete");
        assert_eq!(output.tool_results[0].content, "hello");
        let requests = provider.requests();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].tool_results.is_empty());
        assert_eq!(requests[1].response_items[0]["type"], "function_call");
        assert_eq!(requests[1].response_items[0]["call_id"], "call_1");
        assert_eq!(
            requests[1].response_items[1]["type"],
            "function_call_output"
        );
        assert_eq!(requests[1].response_items[1]["output"], "hello");
        assert_eq!(requests[1].tool_results[0].call_id, "call_1");
        assert_eq!(requests[1].tool_results[0].output, "hello");

        let event_types = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        assert_eq!(
            event_types,
            vec![
                "user_input",
                "tool_call",
                "tool_result",
                "assistant_chunk",
                "assistant_output"
            ]
        );
    }

    #[test]
    fn visible_tool_blocks_do_not_change_provider_continuation() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let output = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(sink.blocks.len(), 1);
        assert!(sink.blocks[0].contains("--- TOOL START: read ---"));
        assert!(sink.blocks[0].contains("OUTPUT:\nhello"));
        assert_eq!(output.tool_results[0].content, "hello");
        assert!(!output.tool_results[0].content.contains("TOOL START"));
        let requests = provider.requests();
        assert_eq!(requests[1].tool_results[0].output, "hello");
        assert_eq!(requests[1].response_items[1]["output"], "hello");
        assert!(!requests[1].tool_results[0].output.contains("TOOL START"));
    }

    #[test]
    fn visible_tool_blocks_capture_two_iterations_in_order() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        std::fs::write(temp.path().join("other.txt"), "world").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_2".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"other.txt"}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read twice",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(sink.blocks.len(), 2);
        assert!(sink.blocks[0].contains("PATH: file.txt"));
        assert!(sink.blocks[1].contains("PATH: other.txt"));
        assert!(sink.blocks[0].contains("OUTPUT:\nhello"));
        assert!(sink.blocks[1].contains("OUTPUT:\nworld"));
    }

    #[test]
    fn visible_tool_blocks_display_failures_and_preserve_raw_failure_content() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_bad".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"missing.txt"}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("handled".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let output = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read missing",
                Some(&tools),
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        assert_eq!(sink.blocks.len(), 1);
        assert!(sink.blocks[0].contains("STATUS: failure"));
        assert!(sink.blocks[0].contains("OUTPUT:"));
        assert_eq!(output.tool_results.len(), 1);
        let requests = provider.requests();
        assert_eq!(
            requests[1].tool_results[0].output,
            output.tool_results[0].content
        );
        assert!(!requests[1].tool_results[0].output.contains("TOOL START"));
    }

    #[test]
    fn visible_tool_blocks_preserve_session_tool_result_content() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();

        let events = session.read_events().unwrap();
        let tool_result = events
            .iter()
            .find(|event| event.event_type == "tool_result")
            .unwrap();
        assert_eq!(tool_result.payload["result"]["content"], "hello");
        assert!(!tool_result.payload.to_string().contains("TOOL START"));
    }

    #[test]
    fn agent_executes_parallel_subagents_tool_call_and_continues() {
        let temp = tempfile::TempDir::new().unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_subagents".to_string(),
                    name: "parallel_subagents".to_string(),
                    arguments: json!({"tasks":[{"intent":"inspect"}],"concurrency":1}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("aggregated".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let captured_args = Arc::new(Mutex::new(Vec::new()));
        let captured_args_for_runner = Arc::clone(&captured_args);
        let tools = ToolRuntime::new(temp.path())
            .unwrap()
            .with_parallel_subagents(move |arguments, _context| {
                captured_args_for_runner.lock().unwrap().push(arguments);
                ToolResult {
                    tool_name: "parallel_subagents".to_string(),
                    success: true,
                    content: "{\"summary\":{\"total\":1,\"completed\":1}}".to_string(),
                    metadata: json!({}),
                    display: crate::tools::ToolResultDisplay::default(),
                }
            });
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools(&provider, "delegate", Some(&tools), None, temp.path())
            .unwrap();

        assert_eq!(output.text, "aggregated");
        assert_eq!(
            captured_args.lock().unwrap()[0]["tasks"][0]["intent"],
            "inspect"
        );
        let requests = provider.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1].tool_results[0].call_id, "call_subagents");
        assert_eq!(requests[1].tool_results[0].tool_name, "parallel_subagents");
    }

    #[test]
    fn duplicate_tool_call_is_blocked_before_second_dispatch() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("unreachable".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let error = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read twice",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap_err()
            .to_string();

        assert_eq!(error, "duplicate tool call suppressed");
        assert_eq!(provider.requests().len(), 2);
        assert_eq!(sink.activities.len(), 2);
        assert_eq!(sink.blocks.len(), 1);
        let events = session.read_events().unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "tool_call")
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "tool_result")
                .count(),
            1
        );
        assert!(!error.contains("file.txt"));
        assert!(!error.contains("hello"));
    }

    #[test]
    fn same_turn_duplicate_tool_call_is_blocked() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![vec![
            read_call("call_1"),
            read_call("call_1"),
            ProviderEvent::Done,
        ]]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let mut sink = CapturingOutputSink::default();

        let error = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read twice",
                Some(&tools),
                Some(&session),
                temp.path(),
                Some(&mut sink),
            )
            .unwrap_err()
            .to_string();

        assert_eq!(error, "duplicate tool call suppressed");
        assert_eq!(provider.requests().len(), 1);
        assert_eq!(sink.activities.len(), 2);
        let events = session.read_events().unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "tool_call")
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "tool_result")
                .count(),
            1
        );
    }

    #[test]
    fn tool_calls_with_different_ids_are_not_duplicates() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_1".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"file.txt","offset":0}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_2".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"file.txt","offset":1}),
                }),
                ProviderEvent::Done,
            ],
            vec![ProviderEvent::Done],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools(&provider, "read offsets", Some(&tools), None, temp.path())
            .unwrap();

        assert_eq!(output.tool_results.len(), 2);
        assert_eq!(provider.requests().len(), 3);
    }

    #[test]
    fn conflicting_duplicate_tool_call_id_stops_before_second_dispatch() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "same_id".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"file.txt","offset":0}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "same_id".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"file.txt","offset":1}),
                }),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let error = agent
            .run_print_with_tools(&provider, "read offsets", Some(&tools), None, temp.path())
            .unwrap_err()
            .to_string();

        assert!(error.contains("conflicting duplicate tool call id"));
        assert_eq!(provider.requests().len(), 2);
    }

    #[test]
    fn agent_supports_multiple_tool_iterations() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![read_call("call_2"), ProviderEvent::Done],
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools(&provider, "read twice", Some(&tools), None, temp.path())
            .unwrap();

        assert_eq!(output.text, "done");
        assert_eq!(output.tool_results.len(), 2);
        assert_eq!(provider.requests().len(), 3);
    }

    #[test]
    fn agent_continues_past_eight_tool_iterations() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let mut responses = (0..9)
            .map(|index| vec![read_call(&format!("call_{index}")), ProviderEvent::Done])
            .collect::<Vec<_>>();
        responses.push(vec![
            ProviderEvent::TextDelta("done".to_string()),
            ProviderEvent::Done,
        ]);
        let provider = ScriptedProvider::new(responses);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools(&provider, "loop", Some(&tools), Some(&session), temp.path())
            .unwrap();

        assert_eq!(output.text, "done");
        assert_eq!(output.tool_results.len(), 9);
        assert_eq!(provider.requests().len(), 10);
        let events = session.read_events().unwrap();
        assert!(!events.iter().any(|event| event.event_type == "diagnostic"));
    }

    #[test]
    fn agent_continues_past_former_provider_tool_budget() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let mut responses = (0..40)
            .map(|index| vec![read_call(&format!("call_{index}")), ProviderEvent::Done])
            .collect::<Vec<_>>();
        responses.push(vec![
            ProviderEvent::TextDelta("done".to_string()),
            ProviderEvent::Done,
        ]);
        let provider = ScriptedProvider::new(responses);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools(&provider, "loop", Some(&tools), None, temp.path())
            .unwrap();

        assert_eq!(output.text, "done");
        assert_eq!(output.tool_results.len(), 40);
        assert!(output.tool_results.iter().all(|result| result.success));
        let requests = provider.requests();
        assert_eq!(requests.len(), 41);
        let continuation_call_ids = requests
            .iter()
            .skip(1)
            .map(|request| request.tool_results[0].call_id.as_str())
            .collect::<Vec<_>>();
        let expected_call_ids = (0..40)
            .map(|index| format!("call_{index}"))
            .collect::<Vec<_>>();
        assert_eq!(
            continuation_call_ids,
            expected_call_ids
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
        );
        assert_eq!(requests[32].tool_results[0].call_id, "call_31");
        assert_eq!(requests[33].tool_results[0].call_id, "call_32");
        assert!(requests[33].response_items.len() >= requests[32].response_items.len());
        assert!(requests[33].response_items.iter().any(|item| {
            item.get("type").and_then(serde_json::Value::as_str) == Some("function_call")
                && item.get("call_id").and_then(serde_json::Value::as_str) == Some("call_32")
        }));
        assert!(requests[33].response_items.iter().any(|item| {
            item.get("type").and_then(serde_json::Value::as_str) == Some("function_call_output")
                && item.get("call_id").and_then(serde_json::Value::as_str) == Some("call_32")
        }));
    }

    #[test]
    fn required_user_input_append_failure_blocks_provider_run() {
        let temp = tempfile::TempDir::new().unwrap();
        let sessions_root = temp.path().join("sessions");
        let manager = crate::sessions::SessionManager::new(sessions_root.clone());
        let session = manager.create().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&sessions_root, std::fs::Permissions::from_mode(0o500))
                .unwrap();
        }
        #[cfg(not(unix))]
        std::fs::create_dir_all(session.path()).unwrap();
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let error = agent
            .run_print_with_tools(&provider, "persist me", None, Some(&session), temp.path())
            .unwrap_err()
            .to_string();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&sessions_root, std::fs::Permissions::from_mode(0o700))
                .unwrap();
        }
        assert!(error.contains("failed to persist user input before provider run"));
        assert_eq!(provider.requests().len(), 0);
    }

    #[test]
    fn resumed_session_replays_prior_history_before_current_prompt() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        for (event_type, payload) in [
            ("user_input", json!({"text":"prior request"})),
            ("assistant_output", json!({"text":"prior answer"})),
        ] {
            session
                .append(&SessionEvent::new(
                    event_type,
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    payload,
                ))
                .unwrap();
        }
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        agent
            .run_print_with_tools(
                &provider,
                "current request",
                None,
                Some(&session),
                temp.path(),
            )
            .unwrap();

        let items = provider.requests()[0].conversation_items().to_vec();
        assert!(matches!(
            &items[0],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::System
        ));
        assert!(matches!(
            &items[1],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User && message.content == "prior request"
        ));
        assert!(matches!(
            &items[2],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::Assistant && message.content == "prior answer"
        ));
        assert!(matches!(
            items.last().unwrap(),
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User && message.content == "current request"
        ));
    }

    #[test]
    fn old_plan_before_recent_slice_remains_provider_visible() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let marker = "ANCIENT_PLAN_MARKER";
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text": marker}),
            ))
            .unwrap();
        for index in 0..80 {
            session
                .append(&SessionEvent::new(
                    "user_input",
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    json!({"text": format!("recent filler {index} {}", "x".repeat(1200))}),
                ))
                .unwrap();
        }
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_budget(crate::context::ContextBudget {
                enabled: false,
                keep_recent_tokens: 1,
                ..crate::context::ContextBudget::default()
            });

        agent
            .run_print_with_tools(&provider, "current", None, Some(&session), temp.path())
            .unwrap();

        assert!(provider.requests()[0]
            .conversation_items()
            .iter()
            .any(|item| matches!(
                item,
                ProviderConversationItem::Message(message) if message.content == marker
            )));
    }

    #[test]
    fn provider_response_items_are_persisted_for_replay() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let response_item = json!({
            "type": "function_call",
            "call_id": "call_1",
            "name": "read",
            "arguments": "{\"path\":\"file.txt\"}",
            "status": "completed"
        });
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::ResponseItem(response_item.clone()),
                read_call("call_1"),
                ProviderEvent::Done,
            ],
            vec![ProviderEvent::Done],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        agent
            .run_print_with_tools(&provider, "read", Some(&tools), Some(&session), temp.path())
            .unwrap();

        let events = session.read_events().unwrap();
        assert!(events.iter().any(|event| {
            event.event_type == "provider_response_item" && event.payload["item"] == response_item
        }));
    }

    #[test]
    fn current_turn_replay_preserves_text_response_item_tool_result_order() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "file body").unwrap();
        let response_item = json!({
            "type": "function_call",
            "call_id": "call_1",
            "name": "read",
            "arguments": "{\"path\":\"file.txt\"}",
            "status": "completed"
        });
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::TextDelta("I'll read.".to_string()),
                ProviderEvent::ResponseItem(response_item.clone()),
                read_call("call_1"),
                ProviderEvent::Done,
            ],
            vec![ProviderEvent::Done],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                None,
                temp.path(),
                None,
            )
            .unwrap();

        let requests = provider.requests();
        assert_eq!(requests.len(), 2);
        let continuation = requests[1].conversation_items();
        let assistant_index = continuation
            .iter()
            .position(|item| {
                matches!(
                    item,
                    ProviderConversationItem::Message(message)
                        if message.role == crate::providers::MessageRole::Assistant
                            && message.content == "I'll read."
                )
            })
            .unwrap();
        let response_index = continuation
            .iter()
            .position(|item| item == &ProviderConversationItem::ResponseItem(response_item.clone()))
            .unwrap();
        let tool_result_index = continuation
            .iter()
            .position(|item| {
                matches!(
                    item,
                    ProviderConversationItem::ToolResult(result)
                        if result.call_id == "call_1" && result.output == "file body"
                )
            })
            .unwrap();

        assert!(assistant_index < response_index);
        assert!(response_index < tool_result_index);
    }

    #[test]
    fn durable_response_item_order_flushes_assistant_chunk_before_provider_item() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "file body").unwrap();
        let response_item = json!({
            "type": "function_call",
            "call_id": "call_1",
            "name": "read",
            "arguments": "{\"path\":\"file.txt\"}",
            "status": "completed"
        });
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::TextDelta("I'll read.".to_string()),
                ProviderEvent::ResponseItem(response_item.clone()),
                read_call("call_1"),
                ProviderEvent::Done,
            ],
            vec![ProviderEvent::Done],
        ]);
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "read file",
                Some(&tools),
                Some(&session),
                temp.path(),
                None,
            )
            .unwrap();

        let events = session.read_events().unwrap();
        let event_types = events
            .iter()
            .map(|event| event.event_type.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            event_types,
            vec![
                "user_input",
                "assistant_chunk",
                "provider_response_item",
                "tool_call",
                "tool_result",
                "assistant_output",
            ]
        );
        assert_eq!(events[1].payload["text"], "I'll read.");
        assert_eq!(events[2].payload["item"], response_item);

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let assistant_index = replay
            .items
            .iter()
            .position(|item| {
                matches!(
                    item,
                    ProviderConversationItem::Message(message)
                        if message.role == crate::providers::MessageRole::Assistant
                            && message.content == "I'll read."
                )
            })
            .unwrap();
        let response_index = replay
            .items
            .iter()
            .position(|item| item == &ProviderConversationItem::ResponseItem(response_item.clone()))
            .unwrap();
        let tool_result_index = replay
            .items
            .iter()
            .position(|item| {
                matches!(
                    item,
                    ProviderConversationItem::ToolResult(result)
                        if result.call_id == "call_1" && result.output == "file body"
                )
            })
            .unwrap();
        assert!(assistant_index < response_index);
        assert!(response_index < tool_result_index);
        assert_eq!(
            replay
                .items
                .iter()
                .filter(|item| matches!(item, ProviderConversationItem::Message(message) if message.role == crate::providers::MessageRole::Assistant && message.content == "I'll read."))
                .count(),
            1
        );

        let requests = provider.requests();
        let continuation = requests[1].conversation_items();
        let assistant_index = continuation
            .iter()
            .position(|item| {
                matches!(
                    item,
                    ProviderConversationItem::Message(message)
                        if message.role == crate::providers::MessageRole::Assistant
                            && message.content == "I'll read."
                )
            })
            .unwrap();
        let response_index = continuation
            .iter()
            .position(|item| item == &ProviderConversationItem::ResponseItem(response_item.clone()))
            .unwrap();
        let tool_result_index = continuation
            .iter()
            .position(|item| {
                matches!(
                    item,
                    ProviderConversationItem::ToolResult(result)
                        if result.call_id == "call_1" && result.output == "file body"
                )
            })
            .unwrap();
        assert!(assistant_index < response_index);
        assert!(response_index < tool_result_index);
    }

    #[test]
    fn continuation_over_window_fails_before_provider_dispatch() {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "x".repeat(60_000)).unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![read_call("call_1"), ProviderEvent::Done],
            vec![ProviderEvent::Done],
        ]);
        let tools = ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_budget(crate::context::ContextBudget {
                max_tokens: 20_000,
                reserve_tokens: 10_000,
                ..crate::context::ContextBudget::default()
            });

        let error = agent
            .run_print_with_tools(&provider, "read", Some(&tools), None, temp.path())
            .unwrap_err()
            .to_string();

        assert!(error.contains("no history was omitted"));
        assert_eq!(provider.requests().len(), 1);
    }

    #[test]
    fn prompt_context_replays_full_structured_session_events() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let old_type = format!("{}_{}", "context", "compaction");
        session
            .append(&SessionEvent::new(
                old_type.clone(),
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"summary":"old summary line"}),
            ))
            .unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"recent line"}),
            ))
            .unwrap();
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        agent
            .run_print_with_tools(&provider, "next", None, Some(&session), temp.path())
            .unwrap();

        let requests = provider.requests();
        assert!(matches!(
            &requests[0].conversation_items()[0],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::System
                    && !message.content.contains("Session context for continuity")
        ));
        assert!(requests[0].conversation_items().iter().any(|item| matches!(
            item,
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User
                    && message.content == "recent line"
        )));
        assert!(matches!(
            requests[0].conversation_items().last().unwrap(),
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User && message.content == "next"
        ));
    }

    #[test]
    fn context_cache_entry_reuses_material_for_key() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let response_item = json!({
            "type": "function_call",
            "call_id": "call_1",
            "name": "read",
            "arguments": "{\"path\":\"a.txt\"}",
            "status": "completed"
        });
        for (event_type, payload) in [
            ("user_input", json!({"text":"prior request"})),
            (
                "provider_response_item",
                json!({"item": response_item.clone()}),
            ),
            (
                "tool_call",
                json!({"id":"call_1","name":"read","arguments":{"path":"a.txt"}}),
            ),
            (
                "tool_result",
                json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"file contents"}}),
            ),
            ("assistant_output", json!({"text":"done"})),
        ] {
            session
                .append(&SessionEvent::new(
                    event_type,
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    payload,
                ))
                .unwrap();
        }
        let cache_dir = temp.path().join("cache");
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_provider_id("provider")
            .with_context_cache_dir(cache_dir.clone());
        let conversation = agent
            .build_initial_conversation("next request", Some(&session))
            .unwrap();
        let expected_material = conversation_cache_material(
            &agent.provider_id,
            &agent.model,
            &agent.system_prompt,
            &conversation.conversation,
        );
        let expected_key = ContextCache::key_for_material(&expected_material, &[]);

        agent
            .run_print_with_tools(&provider, "next request", None, Some(&session), temp.path())
            .unwrap();

        let cache_event = session
            .read_events()
            .unwrap()
            .into_iter()
            .find(|event| event.event_type == "context_cache")
            .unwrap();
        assert_eq!(cache_event.payload["status"], "miss_write");
        assert_eq!(cache_event.payload["key"], expected_key);
        let entry = ContextCache::new(cache_dir)
            .read(&expected_key)
            .unwrap()
            .unwrap();
        assert_eq!(entry.key, expected_key);
        assert_eq!(entry.input_material, expected_material);
    }

    #[test]
    fn context_cache_records_write_error_status() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let cache_file = temp.path().join("cache-file");
        std::fs::write(&cache_file, "not a directory").unwrap();
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_cache_dir(cache_file);

        agent
            .run_print_with_tools(&provider, "same", None, Some(&session), temp.path())
            .unwrap();

        let cache_event = session
            .read_events()
            .unwrap()
            .into_iter()
            .find(|event| event.event_type == "context_cache")
            .unwrap();
        assert_eq!(cache_event.payload["status"], "write_error");
        assert!(cache_event.payload["key"].as_str().is_some());
        assert!(cache_event.payload["token_estimate"].as_u64().is_some());
        let diagnostic = cache_event.payload.to_string();
        assert!(!diagnostic.contains("same"));
        assert!(!diagnostic.contains("not a directory"));
    }

    #[test]
    fn context_cache_records_read_error_status() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let cache_dir = temp.path().join("cache");
        std::fs::create_dir(&cache_dir).unwrap();
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_cache_dir(cache_dir.clone());
        let conversation = agent
            .build_initial_conversation("same", Some(&session))
            .unwrap();
        let key = ContextCache::key_for_conversation(
            &agent.provider_id,
            &agent.model,
            &agent.system_prompt,
            &conversation.conversation,
            &[],
        );
        std::fs::write(cache_dir.join(format!("{key}.json")), "not json").unwrap();

        agent
            .run_print_with_tools(&provider, "same", None, Some(&session), temp.path())
            .unwrap();

        let cache_event = session
            .read_events()
            .unwrap()
            .into_iter()
            .find(|event| event.event_type == "context_cache")
            .unwrap();
        assert_eq!(cache_event.payload["status"], "read_error");
        assert_eq!(cache_event.payload["key"], key);
        assert!(!cache_event.payload.to_string().contains("same"));
    }

    #[test]
    fn agent_session_normalizes_empty_provider_and_model() {
        let agent = AgentSession::new("  ", &[], &SkillDiscovery::default()).with_provider_id("  ");

        assert_eq!(agent.model, "model");
        assert_eq!(agent.provider_id, "provider");
    }

    #[test]
    fn context_cache_records_provider_aware_keys() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let openai_session = manager.create().unwrap();
        let codex_session = manager.create().unwrap();
        let cache_dir = temp.path().join("cache");
        let openai_provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let codex_provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let openai_agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_provider_id("openai")
            .with_context_cache_dir(cache_dir.clone());
        let codex_agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_provider_id("openai-codex")
            .with_context_cache_dir(cache_dir);

        openai_agent
            .run_print_with_tools(
                &openai_provider,
                "same",
                None,
                Some(&openai_session),
                temp.path(),
            )
            .unwrap();
        codex_agent
            .run_print_with_tools(
                &codex_provider,
                "same",
                None,
                Some(&codex_session),
                temp.path(),
            )
            .unwrap();

        let openai_key = openai_session
            .read_events()
            .unwrap()
            .into_iter()
            .find(|event| event.event_type == "context_cache")
            .unwrap()
            .payload["key"]
            .as_str()
            .unwrap()
            .to_string();
        let codex_key = codex_session
            .read_events()
            .unwrap()
            .into_iter()
            .find(|event| event.event_type == "context_cache")
            .unwrap()
            .payload["key"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(openai_key, codex_key);
    }

    #[test]
    fn over_window_full_history_fails_before_provider_dispatch() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"x".repeat(1200)}),
            ))
            .unwrap();
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_budget(crate::context::ContextBudget {
                max_tokens: 220,
                reserve_tokens: 20,
                keep_recent_tokens: 400,
                ..crate::context::ContextBudget::default()
            });

        let error = agent
            .run_print_with_tools(&provider, "next", None, Some(&session), temp.path())
            .unwrap_err()
            .to_string();

        assert!(error.contains("full session history request is estimated"));
        assert!(error.contains("exceeding threshold"));
        assert_eq!(provider.requests().len(), 0);
        let events = session.read_events().unwrap();
        assert!(!events
            .iter()
            .any(|event| event.event_type == "context_cache"));
        assert!(!events
            .iter()
            .any(|event| event.event_type == "user_input" && event.payload["text"] == "next"));
    }

    #[test]
    fn extremely_small_context_budget_fails_before_provider() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"tiny"}),
            ))
            .unwrap();
        let provider = ScriptedProvider::new(vec![vec![ProviderEvent::Done]]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default())
            .with_context_budget(crate::context::ContextBudget {
                max_tokens: 1,
                reserve_tokens: 0,
                keep_recent_tokens: 1,
                ..crate::context::ContextBudget::default()
            });

        let error = agent
            .run_print_with_tools(&provider, "next", None, Some(&session), temp.path())
            .unwrap_err()
            .to_string();

        assert!(error.contains("full session history request is estimated"));
        assert!(error.contains("exceeding threshold"));
        assert!(provider.requests().is_empty());
    }
}
