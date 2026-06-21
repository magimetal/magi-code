pub(crate) mod cancellation;
mod prompt;
pub(crate) mod prompt_injections;
mod provider_stream;
pub(crate) mod runner;
mod session_persistence;
pub(crate) mod steering;
#[cfg(test)]
mod tests;
mod tool_continuation;
mod tool_lifecycle;
mod tool_output_compression;
mod turn_state;
mod util;

#[cfg(test)]
use self::util::AssistantOnlySink;
use self::{
    prompt::{build_system_prompt, build_system_prompt_with_prompt_dir_and_subagents},
    provider_stream::{ProviderEventCollector, ProviderStreamResult, collect_provider_events},
    session_persistence::{SessionPersistence, emit_replay_diagnostics},
    steering::AgentSteering,
    tool_lifecycle::{
        ToolLifecycleRun, record_provider_context_item, run_message_phase_hooks, run_tool_lifecycle,
    },
    turn_state::AgentTurnState,
    util::{AssistantChunkBatch, normalize_agent_identifier, safe_error_message},
};
use crate::{
    agent::cancellation::AgentCancellation,
    context::{
        ContextBudget, ContextCache, ContextCacheEntry, ContextTokenCount,
        build_conversation_replay, conversation_cache_material,
        project_provider_conversation_items_tokens,
    },
    herdr::{HerdrReporter, HerdrTurnReporter},
    hex::lower_hex,
    hooks::{HookPhase, HookPolicyError, HookRuntime},
    instructions::InstructionFile,
    output::{
        ActivityEvent, ActivityId, ActivitySender, HookContextMetadata, InvocationMode, OutputEvent,
    },
    providers::{
        ChatMessage, Provider, ProviderConversationItem, ProviderRequest, ToolCall, Usage,
    },
    sessions::{Session, SessionEventKind, SessionReadDiagnostic, try_record_session_event},
    skills::SkillDiscovery,
    tool_display::format_tool_block,
    tools::{ToolResult, ToolRuntime},
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

fn inject_steering_update_at_tool_boundary(
    steering: Option<&AgentSteering>,
    turn_state: &mut AgentTurnState,
    session_persistence: &SessionPersistence<'_>,
    output_sink: &mut Option<&mut dyn AgentOutputSink>,
) -> anyhow::Result<bool> {
    let Some(steering_text) = steering.and_then(AgentSteering::drain_collapsed) else {
        return Ok(false);
    };

    session_persistence
        .record_required(
            SessionEventKind::UserInput,
            json!({"text": steering_text.clone()}),
        )
        .map_err(|error| {
            anyhow::anyhow!(
                "failed to persist steering input before provider continuation: {error}"
            )
        })?;
    if let Some(sink) = output_sink.as_deref_mut() {
        sink.output_event(OutputEvent::UserPrompt {
            text: steering_text.clone(),
        })?;
    }
    turn_state.append_provider_context_items([ProviderConversationItem::Message(
        ChatMessage::user(steering_text),
    )]);
    Ok(true)
}

#[cfg(test)]
pub(crate) use self::cancellation::is_run_canceled;
pub(crate) use self::prompt::load_compact_prompt;

// Retained for crate-internal compatibility tests around text-delta callbacks;
// normal CLI/TUI paths use `AgentOutputSink`.
#[cfg(test)]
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
            | OutputEvent::BashCommand { .. }
            | OutputEvent::ContextUsage { .. }
            | OutputEvent::ThinkingSummaryDelta { .. }
            | OutputEvent::ThinkingSummaryComplete { .. }
            | OutputEvent::AssistantComplete { .. }
            | OutputEvent::Diagnostic { .. }
            | OutputEvent::HookDiagnostic { .. }
            | OutputEvent::ProviderContextInjection { .. }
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
    pub(crate) session_title_job: Option<crate::sessions::titles::SessionTitleJob>,
    pub(crate) semantic_progress_timeout: Option<Duration>,
    pub(crate) invocation_mode: InvocationMode,
    pub(crate) agent_id: Option<String>,
    pub(crate) herdr_reporter: Option<HerdrReporter>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSession {
    provider_id: String,
    model: String,
    system_prompt: String,
    context_budget: ContextBudget,
    thinking_level: crate::thinking::ThinkingLevel,
    thinking_levels: Vec<crate::thinking::ThinkingLevel>,
    send_default_reasoning_summary: bool,
    context_cache_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentSessionConfig {
    provider_id: String,
    model: String,
    context_budget: ContextBudget,
    thinking_level: crate::thinking::ThinkingLevel,
    thinking_levels: Vec<crate::thinking::ThinkingLevel>,
    send_default_reasoning_summary: bool,
    context_cache_dir: Option<PathBuf>,
}

impl AgentSessionConfig {
    pub(crate) fn new(provider_id: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            provider_id: normalize_agent_identifier(provider_id.into(), "provider"),
            model: normalize_agent_identifier(model.into(), "model"),
            context_budget: ContextBudget::default(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            thinking_levels: crate::thinking::default_thinking_levels(),
            send_default_reasoning_summary: false,
            context_cache_dir: None,
        }
    }

    fn for_model(model: impl Into<String>) -> Self {
        Self::new(crate::providers::OPENAI_CODEX_PROVIDER, model)
    }

    pub(crate) fn with_context_budget(mut self, budget: ContextBudget) -> Self {
        self.context_budget = budget;
        self
    }

    pub(crate) fn with_context_cache_dir(mut self, cache_dir: PathBuf) -> Self {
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

    pub(crate) fn with_thinking_levels(
        mut self,
        thinking_levels: Vec<crate::thinking::ThinkingLevel>,
    ) -> Self {
        self.thinking_levels = crate::thinking::normalize_thinking_levels(&thinking_levels);
        self.thinking_level =
            crate::thinking::resolve_thinking_level(&self.thinking_levels, self.thinking_level);
        self
    }

    pub(crate) fn with_default_reasoning_summary(mut self, supported: bool) -> Self {
        self.send_default_reasoning_summary = supported;
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentRunOutput {
    pub text: String,
    pub usage: Option<Usage>,
    pub total_tokens: Option<u64>,
    pub tool_results: Vec<ToolResult>,
}

struct InitialConversation {
    conversation: Vec<ProviderConversationItem>,
    session_read_diagnostics: Vec<SessionReadDiagnostic>,
}

fn should_expand_prompt_context(invocation_mode: InvocationMode) -> bool {
    matches!(
        invocation_mode,
        InvocationMode::Print | InvocationMode::Shell | InvocationMode::MissionControl
    )
}

fn prompt_cache_key_for_session_id(session_id: &str) -> String {
    let digest = Sha256::digest(session_id.as_bytes());
    format!("magi-code-session-{}", lower_hex(digest))
        .chars()
        .take("magi-code-session-".len() + 32)
        .collect()
}

fn finish_title_generation_for_mode(
    title_handle: &mut Option<std::thread::JoinHandle<()>>,
    invocation_mode: InvocationMode,
) {
    match invocation_mode {
        InvocationMode::Print => {
            if let Some(handle) = title_handle.take() {
                let _ = handle.join();
            }
        }
        InvocationMode::Shell | InvocationMode::MissionControl | InvocationMode::Subagent => {
            if title_handle
                .as_ref()
                .is_some_and(|handle| handle.is_finished())
            {
                let _ = title_handle.take().expect("checked title handle").join();
            }
        }
    }
}

struct TitleGenerationGuard {
    handle: Option<std::thread::JoinHandle<()>>,
    invocation_mode: InvocationMode,
    cancellation: AgentCancellation,
}

impl TitleGenerationGuard {
    fn new(
        handle: Option<std::thread::JoinHandle<()>>,
        invocation_mode: InvocationMode,
        cancellation: AgentCancellation,
    ) -> Self {
        Self {
            handle,
            invocation_mode,
            cancellation,
        }
    }

    fn finish(&mut self) {
        finish_title_generation_for_mode(&mut self.handle, self.invocation_mode);
    }
}

impl Drop for TitleGenerationGuard {
    fn drop(&mut self) {
        if !self.cancellation.is_canceled() {
            self.finish();
        }
    }
}

struct RequestTokenProjectionCache {
    provider_id: String,
    model: String,
    base_projection: ContextTokenCount,
    projected_turn_items: usize,
    projected_turn_tokens: usize,
}

impl RequestTokenProjectionCache {
    fn new(provider_id: &str, model: &str, base_items: &[ProviderConversationItem]) -> Self {
        Self {
            provider_id: provider_id.to_string(),
            model: model.to_string(),
            base_projection: project_provider_conversation_items_tokens(
                provider_id,
                model,
                base_items,
            ),
            projected_turn_items: 0,
            projected_turn_tokens: 0,
        }
    }

    fn initial_projection(&self) -> ContextTokenCount {
        self.base_projection
    }

    fn project_turn_items(&mut self, turn_items: &[ProviderConversationItem]) -> ContextTokenCount {
        if turn_items.len() < self.projected_turn_items {
            self.projected_turn_items = 0;
            self.projected_turn_tokens = 0;
        }
        if self.projected_turn_items < turn_items.len() {
            let new_projection = project_provider_conversation_items_tokens(
                &self.provider_id,
                &self.model,
                &turn_items[self.projected_turn_items..],
            );
            self.projected_turn_tokens = self
                .projected_turn_tokens
                .saturating_add(new_projection.tokens);
            self.projected_turn_items = turn_items.len();
        }
        ContextTokenCount {
            tokens: self
                .base_projection
                .tokens
                .saturating_add(self.projected_turn_tokens),
            source: self.base_projection.source,
        }
    }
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
        let system_prompt = match (prompt_dir, subagents_section) {
            (Some(prompt_dir), subagents_section) => {
                build_system_prompt_with_prompt_dir_and_subagents(
                    Some(prompt_dir),
                    instructions,
                    skills,
                    subagents_section,
                )?
            }
            (None, None) => build_system_prompt(instructions, skills)?,
            (None, Some(subagents_section)) => build_system_prompt_with_prompt_dir_and_subagents(
                None,
                instructions,
                skills,
                Some(subagents_section),
            )?,
        };
        Ok(Self::from_system_prompt(
            system_prompt,
            AgentSessionConfig::for_model(model),
        ))
    }

    fn from_system_prompt(system_prompt: String, config: AgentSessionConfig) -> Self {
        Self {
            provider_id: config.provider_id,
            model: config.model,
            system_prompt,
            context_budget: config.context_budget,
            thinking_level: config.thinking_level,
            thinking_levels: config.thinking_levels,
            send_default_reasoning_summary: config.send_default_reasoning_summary,
            context_cache_dir: config.context_cache_dir,
        }
    }

    pub(crate) fn with_config(mut self, config: AgentSessionConfig) -> Self {
        self.model = config.model;
        self.context_cache_dir = None;
        let mut agent = self
            .with_provider_id(config.provider_id)
            .with_thinking_level(config.thinking_level)
            .with_thinking_levels(config.thinking_levels)
            .with_default_reasoning_summary(config.send_default_reasoning_summary)
            .with_context_budget(config.context_budget);
        if let Some(cache_dir) = config.context_cache_dir {
            agent = agent.with_context_cache_dir(cache_dir);
        }
        agent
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

    pub(crate) fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = normalize_agent_identifier(model.into(), "model");
        self
    }

    pub(crate) fn with_thinking_level(
        mut self,
        thinking_level: crate::thinking::ThinkingLevel,
    ) -> Self {
        self.thinking_level = thinking_level;
        self
    }

    pub(crate) fn with_thinking_levels(
        mut self,
        thinking_levels: Vec<crate::thinking::ThinkingLevel>,
    ) -> Self {
        self.thinking_levels = crate::thinking::normalize_thinking_levels(&thinking_levels);
        self.thinking_level =
            crate::thinking::resolve_thinking_level(&self.thinking_levels, self.thinking_level);
        self
    }

    pub(crate) fn with_default_reasoning_summary(mut self, supported: bool) -> Self {
        self.send_default_reasoning_summary = supported;
        self
    }

    pub(crate) fn with_reasoning_override(
        mut self,
        thinking_level: crate::thinking::ThinkingLevel,
    ) -> Self {
        self.thinking_level =
            crate::thinking::resolve_thinking_level(&self.thinking_levels, thinking_level);
        self
    }

    pub(crate) fn with_provider_model_reasoning(
        self,
        provider_id: impl Into<String>,
        model: impl Into<String>,
        thinking_levels: Vec<crate::thinking::ThinkingLevel>,
        thinking_level: Option<crate::thinking::ThinkingLevel>,
    ) -> Self {
        let selected_thinking = thinking_level.unwrap_or(self.thinking_level);
        let send_default_reasoning_summary = thinking_levels.len() > 1;
        let effective_thinking =
            crate::thinking::resolve_thinking_level(&thinking_levels, selected_thinking);
        self.with_provider_id(provider_id)
            .with_model(model)
            .with_thinking_levels(thinking_levels)
            .with_default_reasoning_summary(send_default_reasoning_summary)
            .with_thinking_level(effective_thinking)
    }

    // Retained for crate-internal compatibility tests around simple print-mode runs;
    // structured CLI/TUI paths use output sinks.
    #[cfg(test)]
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

    // Retained for crate-internal compatibility tests around text-delta callbacks;
    // structured CLI/TUI paths use `run_print_with_tools_streaming_output`.
    #[cfg(test)]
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
        self.run_print_with_tools_streaming_output_inner(provider, request, None)
    }

    pub(crate) fn run_print_with_tools_streaming_output_cancellable_with_steering<
        P: Provider + ?Sized,
    >(
        &self,
        provider: &P,
        request: AgentRunRequest<'_, '_>,
        steering: AgentSteering,
    ) -> anyhow::Result<AgentRunOutput> {
        self.run_print_with_tools_streaming_output_inner(provider, request, Some(steering))
    }

    #[cfg(test)]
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
                semantic_progress_timeout: None,
                invocation_mode: InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
            },
            None,
        )
    }

    fn run_print_with_tools_streaming_output_inner<P: Provider + ?Sized>(
        &self,
        provider: &P,
        mut run: AgentRunRequest<'_, '_>,
        steering: Option<AgentSteering>,
    ) -> anyhow::Result<AgentRunOutput> {
        let steering = steering;
        let cancellation = run.cancellation;
        cancellation.check()?;
        let effective_prompt = if should_expand_prompt_context(run.invocation_mode) {
            run.tools.and_then(|tools| {
                crate::agent::prompt_injections::expand_prompt_with_context_injections(
                    run.prompt,
                    |definition| {
                        tools.dispatch(
                            "bash",
                            json!({"command": definition.command, "timeout": 30}),
                        )
                    },
                )
            })
        } else {
            None
        };
        let provider_prompt = effective_prompt.as_deref().unwrap_or(run.prompt);
        let initial_conversation = self.build_initial_conversation(provider_prompt, run.session)?;
        let base_conversation =
            Arc::<[ProviderConversationItem]>::from(initial_conversation.conversation);
        let prompt_cache_key = run
            .session
            .map(|session| prompt_cache_key_for_session_id(session.id()));
        let initial_request = self.request_from_conversation(
            base_conversation.iter().cloned().collect(),
            None,
            prompt_cache_key.as_deref(),
            run.tools,
        );
        let mut request_projection_cache =
            RequestTokenProjectionCache::new(&self.provider_id, &self.model, &base_conversation);
        let initial_context_projection = (self.context_budget.enabled
            || self.context_cache_dir.is_some())
        .then(|| self.ensure_request_context_fits(request_projection_cache.initial_projection()))
        .transpose()?;
        let mut session_persistence = SessionPersistence::new(run.session, run.cwd);
        if let Some(initial_context_projection) = initial_context_projection
            && let Err(error) = self.record_context_cache(
                &initial_request,
                initial_context_projection.tokens,
                run.session,
                run.cwd,
            )
        {
            session_persistence.warn_once(&mut run.output_sink, &error)?;
        }
        session_persistence
            .record_required(
                SessionEventKind::UserInput,
                json!({"text": provider_prompt}),
            )
            .map_err(|error| {
                anyhow::anyhow!("failed to persist user input before provider run: {error}")
            })?;
        let mut title_handle = None;
        if let (Some(session), Some(mut job)) = (run.session, run.session_title_job.take())
            && let Ok(metadata) =
                crate::sessions::titles::should_start_title_generation_metadata(session)
            && metadata.latest_title.is_none()
            && metadata.user_input_count == 1
        {
            if let Some(first_prompt) = metadata.first_user_input_text {
                job.first_prompt = first_prompt;
            }
            title_handle = Some(crate::sessions::titles::spawn_background(job));
        }
        let mut title_guard =
            TitleGenerationGuard::new(title_handle, run.invocation_mode, cancellation.clone());
        if let Some(sink) = run.output_sink.as_deref_mut() {
            sink.output_event(OutputEvent::UserPrompt {
                text: run.prompt.to_string(),
            })?;
        }
        emit_replay_diagnostics(
            &mut run.output_sink,
            &initial_conversation.session_read_diagnostics,
        )?;

        let mut herdr_turn = HerdrTurnReporter::start(
            (!matches!(run.invocation_mode, InvocationMode::Subagent))
                .then(|| run.herdr_reporter.clone())
                .flatten(),
        );
        let mut output = AgentRunOutput::default();
        let hook_context = HookContextMetadata {
            session_id: run.session.map(|session| session.id().to_string()),
            session_path: run.session.map(|session| session.path().to_path_buf()),
            provider_id: Some(self.provider_id.clone()),
            model_id: Some(self.model.clone()),
            agent_id: run.agent_id.clone(),
            invocation_mode: run.invocation_mode,
            turn_id: None,
            message_id: None,
            subagent: matches!(run.invocation_mode, InvocationMode::Subagent),
        };
        // Performance-sensitive: batch assistant_chunk persistence; only replace with proven faster behavior-preserving code.
        let mut assistant_chunk_batch = AssistantChunkBatch::new(run.session, run.cwd);
        let mut turn_state = AgentTurnState::default();
        let mut request_sequence = 0_u64;
        loop {
            cancellation.check()?;
            let request = self.request_from_shared_conversation(
                Arc::clone(&base_conversation),
                turn_state.request_items_slice(),
                run.semantic_progress_timeout,
                prompt_cache_key.as_deref(),
                run.tools,
            );
            let context_projection = self.ensure_request_context_fits(
                request_projection_cache.project_turn_items(turn_state.request_items_slice()),
            )?;
            let current_request_sequence = request_sequence;
            request_sequence = request_sequence.saturating_add(1);
            if let Some(sink) = run.output_sink.as_deref_mut() {
                sink.output_event(OutputEvent::ContextUsage {
                    current_tokens: context_projection.tokens,
                    max_tokens: self.context_budget.max_tokens,
                    reasoning_tokens: None,
                    source: context_projection.source,
                    request_sequence: current_request_sequence,
                })?;
            }
            let stream_result = collect_provider_events(
                provider,
                request,
                ProviderEventCollector {
                    cancellation: &cancellation,
                    output_sink: &mut run.output_sink,
                    output: &mut output,
                    turn_state: &mut turn_state,
                    assistant_chunk_batch: &mut assistant_chunk_batch,
                    session_persistence: &mut session_persistence,
                    context_budget_max_tokens: self.context_budget.max_tokens,
                    provider_id: &self.provider_id,
                    model: &self.model,
                    request_sequence: current_request_sequence,
                    request_input_tokens: context_projection.tokens,
                },
            )?;
            let ProviderStreamResult {
                tool_calls,
                reasoning_summaries,
            } = stream_result;

            for reasoning_text in &reasoning_summaries {
                let message_id = format!("reasoning-turn-{}", turn_state.iteration());
                let hook_outcome = run_message_phase_hooks(
                    run.hooks,
                    HookPhase::AfterReasoning,
                    &message_id,
                    reasoning_text,
                    &hook_context
                        .for_tool_call(format!("turn-{}", turn_state.iteration()), &message_id),
                    &cancellation,
                    &mut session_persistence,
                    &mut run.output_sink,
                )?;
                for item in &hook_outcome.context_items {
                    record_provider_context_item(
                        &mut session_persistence,
                        &mut run.output_sink,
                        item,
                    )?;
                }
                turn_state.append_provider_context_items(hook_outcome.context_items);
                if let Some(diagnostic) = hook_outcome.failure {
                    return Err(HookPolicyError::new(diagnostic).into());
                }
                cancellation.check()?;
            }

            if tool_calls.is_empty() {
                cancellation.check()?;
                if let Err(error) = assistant_chunk_batch.flush() {
                    session_persistence.warn_once(&mut run.output_sink, &error)?;
                }
                if let Some(sink) = run.output_sink.as_deref_mut() {
                    sink.output_event(OutputEvent::AssistantComplete {
                        text: turn_state.assistant_segment().to_string(),
                    })?;
                }
                if !output.text.is_empty() && output.text.trim().is_empty() {
                    output.text.clear();
                } else {
                    session_persistence.try_record(
                        SessionEventKind::AssistantOutput,
                        json!({"text": output.text, "usage": output.usage}),
                        &mut run.output_sink,
                    )?;
                }
                if !output.text.is_empty() {
                    let assistant_message_id = format!("assistant-turn-{}", turn_state.iteration());
                    let hook_outcome = run_message_phase_hooks(
                        run.hooks,
                        HookPhase::AfterAssistant,
                        &assistant_message_id,
                        &output.text,
                        &hook_context.for_tool_call(
                            format!("turn-{}", turn_state.iteration()),
                            &assistant_message_id,
                        ),
                        &cancellation,
                        &mut session_persistence,
                        &mut run.output_sink,
                    )?;
                    for item in &hook_outcome.context_items {
                        record_provider_context_item(
                            &mut session_persistence,
                            &mut run.output_sink,
                            item,
                        )?;
                    }
                    turn_state.append_provider_context_items(hook_outcome.context_items);
                    if let Some(diagnostic) = hook_outcome.failure {
                        return Err(HookPolicyError::new(diagnostic).into());
                    }
                    cancellation.check()?;
                }
                if let Some(steering) = steering.as_ref()
                    && steering.pending_count() > 0
                    && steering.clear() > 0
                    && let Some(sink) = run.output_sink.as_deref_mut()
                {
                    sink.output_event(OutputEvent::Diagnostic {
                        level: "info".to_string(),
                        message: "Steering not injected; no continuation boundary".to_string(),
                    })?;
                }
                herdr_turn.done();
                break;
            }

            let tool_turn_assistant_complete = if !turn_state.assistant_segment().trim().is_empty()
            {
                turn_state.prepare_tool_turn();
                if let Err(error) = assistant_chunk_batch.flush() {
                    session_persistence.warn_once(&mut run.output_sink, &error)?;
                }
                Some(turn_state.assistant_segment().to_string())
            } else {
                None
            };

            run_tool_lifecycle(ToolLifecycleRun {
                tool_calls,
                tools: run.tools,
                hooks: run.hooks,
                herdr_reporter: herdr_turn.reporter(),
                output_sink: &mut run.output_sink,
                cancellation: &cancellation,
                turn_state: &mut turn_state,
                output: &mut output,
                session_persistence: &mut session_persistence,
                hook_context: hook_context.clone(),
            })?;
            if let Some(text) = tool_turn_assistant_complete
                && let Some(sink) = run.output_sink.as_deref_mut()
            {
                sink.output_event(OutputEvent::AssistantComplete { text })?;
            }
            turn_state.finish_tool_iteration();
            cancellation.check()?;
            inject_steering_update_at_tool_boundary(
                steering.as_ref(),
                &mut turn_state,
                &session_persistence,
                &mut run.output_sink,
            )?;
        }
        title_guard.finish();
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
        semantic_progress_timeout: Option<Duration>,
        prompt_cache_key: Option<&str>,
        tools: Option<&ToolRuntime>,
    ) -> ProviderRequest {
        let parallel_subagents_tool_enabled = tools
            .map(ToolRuntime::parallel_subagents_schema_enabled)
            .unwrap_or(true);
        let mut request = ProviderRequest::from_conversation(self.model.clone(), conversation)
            .with_thinking_level(self.thinking_level)
            .with_default_reasoning_summary(self.send_default_reasoning_summary)
            .with_parallel_subagents_tool_enabled(parallel_subagents_tool_enabled)
            .with_dynamic_tool_definitions(
                tools
                    .map(ToolRuntime::dynamic_provider_tool_definitions)
                    .unwrap_or_default(),
            );
        if let Some(prompt_cache_key) = prompt_cache_key {
            request = request.with_prompt_cache_key(prompt_cache_key);
        }
        match semantic_progress_timeout {
            Some(timeout) => request.with_semantic_progress_timeout(timeout),
            None => request,
        }
    }

    fn request_from_shared_conversation(
        &self,
        base_conversation: Arc<[ProviderConversationItem]>,
        turn_items: &[ProviderConversationItem],
        semantic_progress_timeout: Option<Duration>,
        prompt_cache_key: Option<&str>,
        tools: Option<&ToolRuntime>,
    ) -> ProviderRequest {
        let parallel_subagents_tool_enabled = tools
            .map(ToolRuntime::parallel_subagents_schema_enabled)
            .unwrap_or(true);
        let mut request = ProviderRequest::from_shared_conversation(
            self.model.clone(),
            base_conversation,
            turn_items,
        )
        .with_thinking_level(self.thinking_level)
        .with_default_reasoning_summary(self.send_default_reasoning_summary)
        .with_parallel_subagents_tool_enabled(parallel_subagents_tool_enabled)
        .with_dynamic_tool_definitions(
            tools
                .map(ToolRuntime::dynamic_provider_tool_definitions)
                .unwrap_or_default(),
        );
        if let Some(prompt_cache_key) = prompt_cache_key {
            request = request.with_prompt_cache_key(prompt_cache_key);
        }
        match semantic_progress_timeout {
            Some(timeout) => request.with_semantic_progress_timeout(timeout),
            None => request,
        }
    }

    fn ensure_request_context_fits(
        &self,
        projection: ContextTokenCount,
    ) -> anyhow::Result<ContextTokenCount> {
        if !self.context_budget.enabled {
            return Ok(projection);
        }
        let estimated_tokens = projection.tokens;
        let threshold = self.context_budget.threshold_tokens();
        if estimated_tokens <= threshold {
            return Ok(projection);
        }
        anyhow::bail!(
            "full session history request is estimated at {estimated_tokens} tokens, exceeding threshold {threshold} tokens \
             (max_tokens={}, reserve_tokens={}); no history was omitted; run /compact, choose a larger compaction model, or start /new",
            self.context_budget.max_tokens,
            self.context_budget.reserve_tokens
        )
    }

    fn record_context_cache(
        &self,
        request: &ProviderRequest,
        token_estimate: usize,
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
        let (status, error) = match cache.read(&key) {
            Ok(Some(_)) => ("hit", None),
            Ok(None) => match cache.write(&ContextCacheEntry {
                key: key.clone(),
                token_estimate,
                messages: request.messages(),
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
