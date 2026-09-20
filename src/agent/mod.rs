mod completion_verification;
mod prompt;
pub(crate) mod prompt_injections;
pub(crate) mod provider_stream;
pub(crate) mod recovery;
pub(crate) mod runner;
mod session_persistence;
pub(crate) mod steering;
mod subdir_instructions;
#[cfg(test)]
mod tests;
mod tool_continuation;
mod tool_lifecycle;
mod tool_result_diagnostics;
pub(crate) mod ttsr;
mod turn_state;
mod util;

use self::completion_verification::{CompletionVerificationDecision, verify_completion};
#[cfg(test)]
use self::util::AssistantOnlySink;
use self::{
    prompt::build_system_prompt_with_prompt_dir_and_subagents,
    provider_stream::{
        ProviderEventCollector, ProviderStreamFailure, ProviderStreamResult,
        collect_provider_events,
    },
    recovery::{
        DANGLING_TOOL_INTENT_PROMPT, DANGLING_TOOL_INTENT_REASON, ToolExecutionExpectation,
        completion_needs_tool_recovery_for_expectation,
    },
    session_persistence::{SessionPersistence, emit_replay_diagnostics},
    steering::{AgentSteering, SteeringBatch},
    subdir_instructions::SubdirInstructionState,
    tool_lifecycle::{
        ToolLifecycleRun, record_provider_context_item, run_message_phase_hooks, run_tool_lifecycle,
    },
    turn_state::AgentTurnState,
    util::{AssistantChunkBatch, normalize_agent_identifier},
};
#[cfg(test)]
use crate::context::{build_conversation_replay, conversation_cache_material};
use crate::{
    cancellation::{AgentCancellation, is_run_canceled},
    config::{CompletionVerificationSettings, ContextRankingSettings, TextVerbosity},
    context::{
        ContextBudget, ContextTokenCount, ConversationReplayCache,
        project_provider_conversation_items_tokens, project_provider_request_input_tokens,
    },
    herdr::{HerdrReporter, HerdrTurnReporter},
    hex::lower_hex,
    hooks::{HookPhase, HookPolicyError, HookRuntime},
    instructions::InstructionFile,
    output::{
        ActivityEvent, ActivityId, ActivityMetadata, ActivitySender, ActivityStatus,
        ContextUsageSource, HookContextMetadata, InvocationMode, OutputEvent,
    },
    providers::{
        ChatMessage, Provider, ProviderConversationItem, ProviderRequest, ToolCall, Usage,
    },
    sessions::{Session, SessionEventKind, SessionReadDiagnostic, TurnStatus},
    skills::SkillDiscovery,
    tool_display::format_tool_block,
    tools::{ToolResult, ToolRuntime},
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

const DANGLING_TOOL_INTENT_DIAGNOSTIC: &str = "Provider said it would invoke tools but emitted no tool call; auto-continuing once (reason: dangling_tool_intent).";

#[derive(Clone, Copy)]
enum AutoContinuePersistence {
    Ephemeral,
    Prompt,
    PromptAndDiagnostic,
}

fn inject_steering_update_at_continuation_boundary(
    steering: Option<&AgentSteering>,
    batch: Option<SteeringBatch>,
    turn_state: &mut AgentTurnState,
    session_persistence: &SessionPersistence<'_>,
    output_sink: &mut Option<&mut dyn AgentOutputSink>,
    expand_prompt: impl FnOnce(&str) -> String,
) -> anyhow::Result<bool> {
    let (Some(steering), Some(batch)) = (steering, batch) else {
        return Ok(false);
    };
    let provider_text = expand_prompt(&batch.text);

    let persisted = steering.persist_and_acknowledge(&batch, || {
        session_persistence
            .record_required(
                SessionEventKind::UserInput,
                json!({"text": provider_text, "origin": "steering"}),
            )
            .map_err(|error| {
                anyhow::anyhow!(
                    "failed to persist steering input before provider continuation: {error}"
                )
            })
    })?;
    if !persisted {
        return Ok(false);
    }
    if let Some(sink) = output_sink.as_deref_mut() {
        sink.steering_prompts_acknowledged(&batch.original_prompts);
        sink.output_event(OutputEvent::SteeringInjected {
            text: provider_text.clone(),
        })?;
    }
    turn_state.append_provider_context_items([ProviderConversationItem::Message(
        ChatMessage::user(provider_text),
    )]);
    Ok(true)
}

pub(crate) use self::prompt::{
    SystemPromptSection, build_system_prompt_sections_with_prompt_dir_and_subagents,
    load_compact_prompt,
};

// Retained for crate-internal compatibility tests around text-delta callbacks;
// normal CLI/TUI paths use `AgentOutputSink`.
#[cfg(test)]
pub type AssistantTextSink<'a> = dyn FnMut(&str) -> anyhow::Result<()> + 'a;

pub trait AgentOutputSink {
    fn assistant_delta(&mut self, text: &str) -> anyhow::Result<()>;
    /// Original individual steering inputs, only after required persistence and acknowledgement.
    fn steering_prompts_acknowledged(&mut self, _prompts: &[String]) {}
    /// Receives only completed summaries from explicit provider summary fields.
    /// Generic thinking output may contain raw reasoning and must not use this callback.
    fn provider_reasoning_summary(&mut self, _text: &str) -> anyhow::Result<()> {
        Ok(())
    }
    /// Reports the latest known token total for one provider request.
    fn request_token_total(&mut self, _sequence: u64, _total: u64) -> anyhow::Result<()> {
        Ok(())
    }
    fn activity_event(&mut self, _event: ActivityEvent) -> anyhow::Result<()> {
        Ok(())
    }
    fn activity_sender(&self) -> Option<ActivitySender> {
        None
    }
    fn current_parent_activity_id(&self) -> Option<ActivityId> {
        None
    }
    fn request_bash_approval(
        &mut self,
        _request: crate::bash_protection::BashApprovalRequest,
        _cancellation: &crate::cancellation::AgentCancellation,
    ) -> anyhow::Result<bool> {
        Ok(false)
    }
    fn tool_result(&mut self, call: &ToolCall, result: &ToolResult) -> anyhow::Result<()> {
        let block = format_tool_block(call, result);
        self.tool_block(&block)
    }
    fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
        match event {
            OutputEvent::AssistantDelta { text } => self.assistant_delta(&text),
            OutputEvent::ToolResult { call, result, .. } => self.tool_result(&call, &result),
            OutputEvent::SubdirInstructionInjection { path, .. } => self.tool_block(&format!(
                "Loaded subdirectory instructions: {}",
                path.display()
            )),
            OutputEvent::SessionHeader { .. }
            | OutputEvent::UserPrompt { .. }
            | OutputEvent::SteeringInjected { .. }
            | OutputEvent::AutomaticUserPrompt { .. }
            | OutputEvent::CompactionTriggered { .. }
            | OutputEvent::CompactionStarted
            | OutputEvent::CompactionCompleted { .. }
            | OutputEvent::CompactionFailed { .. }
            | OutputEvent::FastObservation { .. }
            | OutputEvent::BashCommand { .. }
            | OutputEvent::ContextUsage { .. }
            | OutputEvent::UsageSnapshot { .. }
            | OutputEvent::ThinkingSummaryDelta { .. }
            | OutputEvent::ThinkingSummaryComplete { .. }
            | OutputEvent::ThinkingSummaryCompleteIdentified { .. }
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
    pub(crate) prompt_origin: crate::output::UserPromptOrigin,
    pub(crate) effective_prompt: Option<&'a str>,
    pub(crate) tools: Option<&'a ToolRuntime>,
    pub(crate) hooks: Option<&'a HookRuntime>,
    pub(crate) session: Option<&'a Session>,
    pub(crate) cwd: &'a Path,
    pub(crate) output_sink: Option<&'sink mut dyn AgentOutputSink>,
    pub(crate) cancellation: AgentCancellation,
    pub(crate) session_title_job: Option<crate::session_titles::SessionTitleJob>,
    pub(crate) semantic_progress_timeout: Option<Duration>,
    pub(crate) invocation_mode: InvocationMode,
    pub(crate) agent_id: Option<String>,
    pub(crate) initial_instructions: &'a [InstructionFile],
    pub(crate) ttsr: crate::config::TtsrSettings,
    pub(crate) herdr_reporter: Option<HerdrReporter>,
    pub(crate) continuation_auto_compaction_policy: Option<(usize, String)>,
}

#[derive(Debug)]
pub struct AgentSession {
    provider_id: String,
    model: String,
    system_prompt: String,
    context_budget: ContextBudget,
    thinking_level: crate::thinking::ThinkingLevel,
    text_verbosity: Option<TextVerbosity>,
    thinking_levels: Vec<crate::thinking::ThinkingLevel>,
    send_default_reasoning_summary: bool,
    reasoning_updates_enabled: bool,
    replay_cache: Arc<Mutex<ConversationReplayCache>>,
    completion_verification: CompletionVerificationSettings,
    context_ranking: ContextRankingSettings,
}

impl Clone for AgentSession {
    fn clone(&self) -> Self {
        Self {
            provider_id: self.provider_id.clone(),
            model: self.model.clone(),
            system_prompt: self.system_prompt.clone(),
            context_budget: self.context_budget.clone(),
            thinking_level: self.thinking_level,
            text_verbosity: self.text_verbosity,
            thinking_levels: self.thinking_levels.clone(),
            send_default_reasoning_summary: self.send_default_reasoning_summary,
            reasoning_updates_enabled: self.reasoning_updates_enabled,
            // Cloned agents can run concurrently for unrelated child sessions. Keep each cache
            // bounded and independent rather than serializing or thrashing across children.
            replay_cache: Arc::new(Mutex::new(ConversationReplayCache::default())),
            completion_verification: self.completion_verification.clone(),
            context_ranking: self.context_ranking.clone(),
        }
    }
}

impl PartialEq for AgentSession {
    fn eq(&self, other: &Self) -> bool {
        self.provider_id == other.provider_id
            && self.model == other.model
            && self.system_prompt == other.system_prompt
            && self.context_budget == other.context_budget
            && self.thinking_level == other.thinking_level
            && self.text_verbosity == other.text_verbosity
            && self.thinking_levels == other.thinking_levels
            && self.send_default_reasoning_summary == other.send_default_reasoning_summary
            && self.reasoning_updates_enabled == other.reasoning_updates_enabled
            && self.completion_verification == other.completion_verification
            && self.context_ranking == other.context_ranking
    }
}

impl Eq for AgentSession {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentSessionConfig {
    provider_id: String,
    model: String,
    context_budget: ContextBudget,
    thinking_level: crate::thinking::ThinkingLevel,
    text_verbosity: Option<TextVerbosity>,
    thinking_levels: Vec<crate::thinking::ThinkingLevel>,
    send_default_reasoning_summary: bool,
}

impl AgentSessionConfig {
    pub(crate) fn new(provider_id: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            provider_id: normalize_agent_identifier(provider_id.into(), "provider"),
            model: normalize_agent_identifier(model.into(), "model"),
            context_budget: ContextBudget::default(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            text_verbosity: None,
            thinking_levels: crate::thinking::default_thinking_levels(),
            send_default_reasoning_summary: false,
        }
    }

    fn for_model(model: impl Into<String>) -> Self {
        Self::new(crate::providers::OPENAI_CODEX_PROVIDER, model)
    }

    pub(crate) fn with_context_budget(mut self, budget: ContextBudget) -> Self {
        self.context_budget = budget;
        self
    }

    pub(crate) fn with_thinking_level(
        mut self,
        thinking_level: crate::thinking::ThinkingLevel,
    ) -> Self {
        self.thinking_level = thinking_level;
        self
    }

    pub(crate) fn with_text_verbosity(mut self, text_verbosity: Option<TextVerbosity>) -> Self {
        self.text_verbosity = text_verbosity;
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
    pub(crate) fast_outcome: crate::fast::FastOutcome,
    pub tool_results: Vec<ToolResult>,
    pub(crate) persistence_degraded: bool,
    pub(crate) recovered_incomplete_stream: bool,
    pub(crate) auto_compaction_blocked_by_recovery: bool,
    pub(crate) manual_compaction_requested: bool,
}

pub(crate) fn filtered_herdr_reporter(
    invocation_mode: InvocationMode,
    reporter: Option<HerdrReporter>,
) -> Option<HerdrReporter> {
    (!matches!(invocation_mode, InvocationMode::Subagent))
        .then_some(reporter)
        .flatten()
}

pub(crate) fn run_with_herdr_turn<T>(
    invocation_mode: InvocationMode,
    reporter: Option<HerdrReporter>,
    body: impl FnOnce(Option<HerdrReporter>) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let reporter = filtered_herdr_reporter(invocation_mode, reporter);
    let mut turn = HerdrTurnReporter::start(reporter.clone());
    let result = body(reporter);
    turn.finish_result(&result);
    result
}
pub(crate) fn report_preflight_blocked(
    invocation_mode: InvocationMode,
    reporter: Option<HerdrReporter>,
) {
    report_preflight_outcome(invocation_mode, reporter, false);
}

pub(crate) fn report_preflight_cancelled(
    invocation_mode: InvocationMode,
    reporter: Option<HerdrReporter>,
) {
    report_preflight_outcome(invocation_mode, reporter, true);
}

fn report_preflight_outcome(
    invocation_mode: InvocationMode,
    reporter: Option<HerdrReporter>,
    cancelled: bool,
) {
    let mut turn = HerdrTurnReporter::start(filtered_herdr_reporter(invocation_mode, reporter));
    if cancelled {
        turn.finish_cancelled();
    } else {
        turn.finish_blocked();
    }
}

#[derive(Debug)]
pub(crate) struct RequiredUserInputPersistenceError {
    message: String,
}

impl RequiredUserInputPersistenceError {
    fn new(error: impl std::fmt::Display) -> Self {
        let message = crate::output::redact_sensitive_text(&error.to_string())
            .chars()
            .take(240)
            .collect();
        Self { message }
    }
}

impl std::fmt::Display for RequiredUserInputPersistenceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "failed to persist user input before provider run: {}",
            self.message
        )
    }
}

impl std::error::Error for RequiredUserInputPersistenceError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextBudgetPhase {
    Initial,
    Continuation,
}

#[derive(Debug)]
pub(crate) struct ContextBudgetError {
    phase: ContextBudgetPhase,
    estimated_tokens: usize,
    threshold_tokens: usize,
    partial_output: Option<AgentRunOutput>,
    message: String,
}

impl ContextBudgetError {
    fn new(
        phase: ContextBudgetPhase,
        estimated_tokens: usize,
        threshold_tokens: usize,
        max_tokens: usize,
        reserve_tokens: usize,
    ) -> Self {
        Self {
            phase,
            estimated_tokens,
            threshold_tokens,
            partial_output: None,
            message: format!(
                "full session history request is estimated at {estimated_tokens} tokens, exceeding threshold {threshold_tokens} tokens (max_tokens={max_tokens}, reserve_tokens={reserve_tokens}); no history was omitted; run /compact, choose a larger compaction model, or start /new"
            ),
        }
    }

    fn with_partial_output(mut self, output: AgentRunOutput) -> Self {
        self.partial_output = Some(output);
        self
    }

    pub(crate) fn phase(&self) -> ContextBudgetPhase {
        self.phase
    }

    pub(crate) fn estimated_tokens(&self) -> usize {
        self.estimated_tokens
    }

    pub(crate) fn threshold_tokens(&self) -> usize {
        self.threshold_tokens
    }

    pub(crate) fn into_partial_output(self) -> Option<AgentRunOutput> {
        self.partial_output
    }
}

impl std::fmt::Display for ContextBudgetError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.message)
    }
}

impl std::error::Error for ContextBudgetError {}

struct InitialConversation {
    conversation: Vec<ProviderConversationItem>,
    session_read_diagnostics: Vec<SessionReadDiagnostic>,
}

struct PreparedInitialRun<'run> {
    provider_prompt: String,
    session_read_diagnostics: Vec<SessionReadDiagnostic>,
    base_conversation: Arc<[ProviderConversationItem]>,
    prompt_cache_key: Option<String>,
    conversation_id: Option<String>,
    request_projection_cache: RequestTokenProjectionCache,
    session_persistence: SessionPersistence<'run>,
    tool_request_configuration: ToolRequestConfiguration,
}

// A single-use handoff, never a substitute for current session replay validation.
struct PreflightRequestProjection {
    provider_id: String,
    session_id: String,
    session_path: PathBuf,
    replay_generation: u64,
    request: ProviderRequest,
    projection: ContextTokenCount,
}

impl PreflightRequestProjection {
    fn matching_projection(
        self,
        provider_id: &str,
        request: &ProviderRequest,
        session: Option<&Session>,
    ) -> Option<ContextTokenCount> {
        let session = session?;
        (self.provider_id == provider_id
            && self.session_id == session.id()
            && self.session_path == session.path()
            && self.replay_generation == session.replay_generation()
            && self.request == *request)
            .then_some(self.projection)
    }
}

struct PrintTurnState<'run> {
    base_conversation: Arc<[ProviderConversationItem]>,
    tool_request_configuration: ToolRequestConfiguration,
    prompt_cache_key: Option<String>,
    conversation_id: Option<String>,
    codex_turn_context: crate::providers::CodexTurnContext,
    session_persistence: SessionPersistence<'run>,
    subdir_instruction_state: SubdirInstructionState,
    assistant_chunk_batch: AssistantChunkBatch<'run>,
    turn_state: AgentTurnState,
    output: AgentRunOutput,
    request_projection_cache: RequestTokenProjectionCache,
    request_sequence: Arc<AtomicU64>,
    hook_context: HookContextMetadata,
    herdr_reporter: Option<HerdrReporter>,
    title_guard: TitleGenerationGuard,
}

pub(crate) fn next_request_sequence(owner: &AtomicU64) -> u64 {
    owner
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            Some(current.saturating_add(1))
        })
        .expect("request sequence update always succeeds")
}

fn should_expand_prompt_context(invocation_mode: InvocationMode) -> bool {
    matches!(
        invocation_mode,
        InvocationMode::Print | InvocationMode::MissionControl | InvocationMode::Side
    )
}

fn prompt_cache_key_for_session_id(session_id: &str) -> String {
    crate::providers::conversation_id_for_session(session_id)
}

fn prompt_cache_key_for_subagent(provider_id: &str, model: &str, agent_id: &str) -> String {
    let material = format!("provider={provider_id}\nmodel={model}\nidentity={agent_id}");
    let digest = Sha256::digest(material.as_bytes());
    format!("magi-code-session-{}", lower_hex(digest))
        .chars()
        .take("magi-code-session-".len() + 32)
        .collect()
}

fn prompt_cache_key_for_run(
    run: &AgentRunRequest<'_, '_>,
    provider_id: &str,
    model: &str,
) -> Option<String> {
    match run.invocation_mode {
        InvocationMode::Subagent => run
            .agent_id
            .as_deref()
            .map(|agent_id| prompt_cache_key_for_subagent(provider_id, model, agent_id))
            .or_else(|| {
                run.session
                    .map(|session| prompt_cache_key_for_session_id(session.id()))
            }),
        InvocationMode::Print | InvocationMode::MissionControl | InvocationMode::Side => run
            .session
            .map(|session| prompt_cache_key_for_session_id(session.id())),
    }
}

fn join_title_if_finished(title_handle: &mut Option<std::thread::JoinHandle<()>>) -> bool {
    if title_handle
        .as_ref()
        .is_some_and(std::thread::JoinHandle::is_finished)
    {
        let _ = title_handle.take().expect("checked title handle").join();
        true
    } else {
        false
    }
}

fn finish_title_generation_for_mode(
    title_handle: &mut Option<std::thread::JoinHandle<()>>,
    invocation_mode: InvocationMode,
) {
    match invocation_mode {
        InvocationMode::Print => {
            if !join_title_if_finished(title_handle) {
                let _ = title_handle.take();
            }
        }
        InvocationMode::Side => {
            if let Some(handle) = title_handle.take() {
                let _ = handle.join();
            }
        }
        InvocationMode::MissionControl | InvocationMode::Subagent => {
            join_title_if_finished(title_handle);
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
    deterministic_projected_turn_items: usize,
    deterministic_projected_turn_tokens: usize,
    calibrated_turn_items: Option<usize>,
    calibrated_tokens: usize,
    #[cfg(test)]
    deterministic_projection_metrics: DeterministicProjectionMetrics,
}

#[cfg(test)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct DeterministicProjectionMetrics {
    delta_projections: usize,
    projected_items: usize,
}

impl RequestTokenProjectionCache {
    #[cfg(test)]
    fn new(provider_id: &str, model: &str, base_items: &[ProviderConversationItem]) -> Self {
        Self::new_with_base_projection(
            provider_id,
            model,
            project_provider_conversation_items_tokens(provider_id, model, base_items),
        )
    }

    fn new_for_request(provider_id: &str, request: &ProviderRequest) -> Self {
        Self::new_with_base_projection(
            provider_id,
            &request.model,
            project_provider_request_input_tokens(provider_id, request),
        )
    }

    fn new_with_base_projection(
        provider_id: &str,
        model: &str,
        base_projection: ContextTokenCount,
    ) -> Self {
        Self {
            provider_id: provider_id.to_string(),
            model: model.to_string(),
            base_projection,
            deterministic_projected_turn_items: 0,
            deterministic_projected_turn_tokens: 0,
            calibrated_turn_items: None,
            calibrated_tokens: 0,
            #[cfg(test)]
            deterministic_projection_metrics: DeterministicProjectionMetrics::default(),
        }
    }
}

impl RequestTokenProjectionCache {
    fn initial_projection(&self) -> ContextTokenCount {
        self.base_projection
    }

    fn project_turn_items(&mut self, turn_items: &[ProviderConversationItem]) -> ContextTokenCount {
        let deterministic_projection = self.project_deterministic_turn_items(turn_items, &[]);
        if let Some(calibrated_turn_items) = self.calibrated_turn_items
            && calibrated_turn_items <= turn_items.len()
        {
            let delta_projection = project_provider_conversation_items_tokens(
                &self.provider_id,
                &self.model,
                &turn_items[calibrated_turn_items..],
            );
            return ContextTokenCount {
                tokens: self
                    .calibrated_tokens
                    .saturating_add(delta_projection.tokens),
                source: ContextUsageSource::LastProviderUsage,
            };
        }
        deterministic_projection
    }

    fn project_deterministic_turn_items(
        &mut self,
        turn_items: &[ProviderConversationItem],
        temporary_suffix: &[ProviderConversationItem],
    ) -> ContextTokenCount {
        if turn_items.len() < self.deterministic_projected_turn_items {
            self.invalidate_deterministic_turn_items();
        }
        if self.deterministic_projected_turn_items < turn_items.len() {
            let new_items = &turn_items[self.deterministic_projected_turn_items..];
            let new_projection = project_provider_conversation_items_tokens(
                &self.provider_id,
                &self.model,
                new_items,
            );
            self.deterministic_projected_turn_tokens = self
                .deterministic_projected_turn_tokens
                .saturating_add(new_projection.tokens);
            self.deterministic_projected_turn_items = turn_items.len();
            #[cfg(test)]
            {
                self.deterministic_projection_metrics.delta_projections += 1;
                self.deterministic_projection_metrics.projected_items += new_items.len();
            }
        }
        let temporary_projection = project_provider_conversation_items_tokens(
            &self.provider_id,
            &self.model,
            temporary_suffix,
        );
        ContextTokenCount {
            tokens: self
                .base_projection
                .tokens
                .saturating_add(self.deterministic_projected_turn_tokens)
                .saturating_add(temporary_projection.tokens),
            source: self.base_projection.source,
        }
    }

    fn invalidate_deterministic_turn_items(&mut self) {
        self.deterministic_projected_turn_items = 0;
        self.deterministic_projected_turn_tokens = 0;
    }

    #[cfg(test)]
    fn deterministic_projection_metrics(&self) -> DeterministicProjectionMetrics {
        self.deterministic_projection_metrics
    }

    fn calibrate_anthropic_input_tokens(&mut self, turn_item_count: usize, input_tokens: usize) {
        if self.provider_id != crate::providers::ANTHROPIC_PROVIDER {
            return;
        }
        self.calibrated_turn_items = Some(turn_item_count);
        self.calibrated_tokens = input_tokens;
    }
}

#[derive(Debug, Clone)]
struct ToolRequestConfiguration {
    disabled_tool_names: HashSet<String>,
    subagents_tool_enabled: bool,
    dynamic_tool_definitions: Vec<serde_json::Value>,
    advertised_tool_names: HashSet<String>,
}

fn disabled_tool_names_for_request(tools: Option<&ToolRuntime>) -> HashSet<String> {
    let Some(tools) = tools else {
        return Default::default();
    };
    tools.disabled_tool_names().unwrap_or_else(|_| {
        crate::tools::MVP_TOOL_CAPABILITIES
            .iter()
            .map(|tool| tool.canonical_name().to_string())
            .chain(
                tools
                    .dynamic_provider_tool_definitions()
                    .into_iter()
                    .filter_map(|definition| {
                        definition
                            .get("name")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_string)
                    }),
            )
            .collect()
    })
}

fn tool_request_configuration(tools: Option<&ToolRuntime>) -> ToolRequestConfiguration {
    let (disabled_tool_names, subagents_tool_enabled, dynamic_tool_definitions) =
        if let Some(tools) = tools {
            let disabled_tool_names = disabled_tool_names_for_request(Some(tools));
            let dynamic_tool_definitions = tools
                .dynamic_provider_tool_definitions()
                .into_iter()
                .filter(|definition| {
                    definition
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|name| !disabled_tool_names.contains(name))
                })
                .collect();
            (
                disabled_tool_names,
                tools.subagents_schema_enabled(),
                dynamic_tool_definitions,
            )
        } else {
            (HashSet::new(), true, Vec::new())
        };

    let mut advertised_tool_names = crate::tools::MVP_TOOL_CAPABILITIES
        .iter()
        .filter(|tool| {
            (subagents_tool_enabled || **tool != crate::tools::ToolCapability::Subagents)
                && !disabled_tool_names.contains(tool.canonical_name())
        })
        .map(|tool| tool.canonical_name().to_string())
        .collect::<HashSet<_>>();
    for definition in &dynamic_tool_definitions {
        if let Some(name) = definition.get("name").and_then(serde_json::Value::as_str) {
            advertised_tool_names.insert(name.to_string());
        }
    }

    ToolRequestConfiguration {
        disabled_tool_names,
        subagents_tool_enabled,
        dynamic_tool_definitions,
        advertised_tool_names,
    }
}

#[cfg(test)]
fn advertised_tool_names_for_request(tools: Option<&ToolRuntime>) -> HashSet<String> {
    tool_request_configuration(tools).advertised_tool_names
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

    #[cfg(test)]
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
        let system_prompt = build_system_prompt_with_prompt_dir_and_subagents(
            prompt_dir,
            instructions,
            skills,
            subagents_section,
        )?;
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
            text_verbosity: config.text_verbosity,
            thinking_levels: config.thinking_levels,
            send_default_reasoning_summary: config.send_default_reasoning_summary,
            reasoning_updates_enabled: false,
            replay_cache: Arc::new(Mutex::new(ConversationReplayCache::default())),
            completion_verification: CompletionVerificationSettings::default(),
            context_ranking: ContextRankingSettings::default(),
        }
    }

    pub(crate) fn with_reasoning_updates(mut self, enabled: bool) -> Self {
        self.reasoning_updates_enabled = enabled;
        self
    }

    pub(crate) fn with_completion_verification(
        mut self,
        settings: CompletionVerificationSettings,
    ) -> Self {
        self.completion_verification = settings;
        self
    }

    pub(crate) fn with_context_ranking(mut self, settings: ContextRankingSettings) -> Self {
        self.context_ranking = settings;
        self
    }

    fn reasoning_selection_payload(&self) -> serde_json::Value {
        json!({"provider": self.provider_id, "model": self.model, "effort": self.thinking_level})
    }

    pub(crate) fn with_config(mut self, config: AgentSessionConfig) -> Self {
        self.model = config.model;
        self.with_provider_id(config.provider_id)
            .with_thinking_level(config.thinking_level)
            .with_text_verbosity(config.text_verbosity)
            .with_thinking_levels(config.thinking_levels)
            .with_default_reasoning_summary(config.send_default_reasoning_summary)
            .with_context_budget(config.context_budget)
    }

    #[cfg(test)]
    pub(crate) fn system_prompt(&self) -> &str {
        &self.system_prompt
    }
    pub(crate) fn provider_id(&self) -> &str {
        &self.provider_id
    }

    pub(crate) fn model(&self) -> &str {
        &self.model
    }

    pub(crate) fn thinking_level(&self) -> crate::thinking::ThinkingLevel {
        self.thinking_level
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
        self.reasoning_updates_enabled = false;
        self
    }

    pub fn with_context_budget(mut self, budget: ContextBudget) -> Self {
        self.context_budget = budget;
        self
    }

    pub(crate) fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = normalize_agent_identifier(model.into(), "model");
        self.reasoning_updates_enabled = false;
        self
    }

    pub(crate) fn with_thinking_level(
        mut self,
        thinking_level: crate::thinking::ThinkingLevel,
    ) -> Self {
        self.thinking_level = thinking_level;
        self
    }

    pub(crate) fn with_text_verbosity(mut self, text_verbosity: Option<TextVerbosity>) -> Self {
        self.text_verbosity = text_verbosity;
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

    #[allow(dead_code)]
    pub(crate) fn run_print_with_tools_streaming_output_cancellable<P: Provider + ?Sized>(
        &self,
        provider: &P,
        request: AgentRunRequest<'_, '_>,
    ) -> anyhow::Result<AgentRunOutput> {
        let invocation_mode = request.invocation_mode;
        let reporter = request.herdr_reporter.clone();
        let request_sequence = Arc::new(AtomicU64::new(0));
        run_with_herdr_turn(invocation_mode, reporter, |herdr_reporter| {
            let mut request = request;
            request.herdr_reporter = herdr_reporter;
            self.run_print_with_tools_streaming_output_inner(
                provider,
                request,
                None,
                false,
                request_sequence,
                None,
            )
        })
    }

    #[cfg(test)]
    pub(crate) fn run_print_with_tools_streaming_output_cancellable_with_steering<
        P: Provider + ?Sized,
    >(
        &self,
        provider: &P,
        request: AgentRunRequest<'_, '_>,
        steering: AgentSteering,
    ) -> anyhow::Result<AgentRunOutput> {
        let invocation_mode = request.invocation_mode;
        let reporter = request.herdr_reporter.clone();
        let request_sequence = Arc::new(AtomicU64::new(0));
        run_with_herdr_turn(invocation_mode, reporter, |herdr_reporter| {
            let mut request = request;
            request.herdr_reporter = herdr_reporter;
            self.run_print_with_tools_streaming_output_inner(
                provider,
                request,
                Some(steering),
                false,
                request_sequence,
                None,
            )
        })
    }

    #[cfg(test)]
    pub(crate) fn run_print_with_tools_streaming_output_cancellable_with_deferred_steering<
        P: Provider + ?Sized,
    >(
        &self,
        provider: &P,
        request: AgentRunRequest<'_, '_>,
        steering: AgentSteering,
    ) -> anyhow::Result<AgentRunOutput> {
        let invocation_mode = request.invocation_mode;
        let reporter = request.herdr_reporter.clone();
        let request_sequence = Arc::new(AtomicU64::new(0));
        run_with_herdr_turn(invocation_mode, reporter, |herdr_reporter| {
            let mut request = request;
            request.herdr_reporter = herdr_reporter;
            self.run_print_with_tools_streaming_output_inner(
                provider,
                request,
                Some(steering),
                true,
                request_sequence,
                None,
            )
        })
    }

    pub(crate) fn run_print_with_tools_streaming_output_cancellable_untracked<
        P: Provider + ?Sized,
    >(
        &self,
        provider: &P,
        request: AgentRunRequest<'_, '_>,
        steering: Option<AgentSteering>,
        defer_final_steering: bool,
        request_sequence: Arc<AtomicU64>,
    ) -> anyhow::Result<AgentRunOutput> {
        self.run_print_with_tools_streaming_output_inner(
            provider,
            request,
            steering,
            defer_final_steering,
            request_sequence,
            None,
        )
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
        let request_sequence = Arc::new(AtomicU64::new(0));
        self.run_print_with_tools_streaming_output_inner(
            provider,
            AgentRunRequest {
                prompt,
                prompt_origin: crate::output::UserPromptOrigin::User,
                effective_prompt: None,
                tools,
                hooks: None,
                session,
                cwd,
                output_sink,
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                invocation_mode: InvocationMode::Print,
                semantic_progress_timeout: None,
                agent_id: None,
                initial_instructions: &[],
                ttsr: crate::config::TtsrSettings::default(),
                herdr_reporter: None,
                continuation_auto_compaction_policy: None,
            },
            None,
            false,
            request_sequence,
            None,
        )
    }

    fn run_print_with_tools_streaming_output_inner<P: Provider + ?Sized>(
        &self,
        provider: &P,
        run: AgentRunRequest<'_, '_>,
        steering: Option<AgentSteering>,
        defer_final_steering: bool,
        request_sequence: Arc<AtomicU64>,
        preflight_projection: Option<PreflightRequestProjection>,
    ) -> anyhow::Result<AgentRunOutput> {
        let cancellation = run.cancellation.clone();
        cancellation.check()?;
        // Reuse validated durable replay before prompt expansion or any tool invocation.
        let scoped_tools = self.tools_for_task_scope(run.session, run.tools)?;
        let mut run = AgentRunRequest {
            tools: scoped_tools.as_ref().or(run.tools),
            ..run
        };

        let mut ttsr_rules = ttsr::TtsrRuleSet::new(&run.ttsr, run.initial_instructions)?;
        let request_tools = tool_request_configuration(run.tools);
        let mut prepared = self.prepare_initial_run(&run, request_tools, preflight_projection)?;
        self.record_initial_user_input(&mut prepared, &mut run)?;
        let mut tool_execution_expectation = ToolExecutionExpectation::from_request(
            run.prompt,
            run.tools.is_some(),
            &prepared.tool_request_configuration.advertised_tool_names,
        );
        if matches!(run.prompt_origin, crate::output::UserPromptOrigin::Steering) {
            tool_execution_expectation.invalidate();
            if let Some(steering) = steering.as_ref()
                && let Some(prompts) = steering.acknowledge_reserved_prompt(run.prompt)
                && let Some(sink) = run.output_sink.as_deref_mut()
            {
                sink.steering_prompts_acknowledged(&prompts);
            }
        }
        let title_guard = self.start_title_generation_guard(&mut run, cancellation.clone());
        let replay_diagnostics = std::mem::take(&mut prepared.session_read_diagnostics);
        let provider_prompt = std::mem::take(&mut prepared.provider_prompt);
        let mut state = self.start_print_turn_state(prepared, &run, title_guard, request_sequence);
        let mut ttsr_retry_count = 0_u8;
        let mut auto_continue_used = false;
        let mut staged_dangling_tool_recovery = false;
        let steering_tools = run.tools;
        let steering_cwd = run.cwd;
        let steering_mode = run.invocation_mode;
        let expand_steering_prompt = |text: &str| {
            Self::expand_effective_prompt(
                text,
                steering_tools,
                steering_mode,
                steering_cwd,
                &cancellation,
            )
            .unwrap_or_else(|| text.to_string())
        };
        macro_rules! terminal_try {
            ($expression:expr) => {
                match $expression {
                    Ok(value) => value,
                    Err(error) => {
                        let _ = self.record_terminal_failure(&mut state, &mut run, &error);
                        return Err(error);
                    }
                }
            };
        }
        terminal_try!(self.update_tool_checkpoint_context(&run));
        terminal_try!(self.emit_initial_user_prompt_and_replay_diagnostics(
            &mut run,
            provider_prompt,
            &replay_diagnostics,
        ));
        loop {
            terminal_try!(cancellation.check());
            if staged_dangling_tool_recovery {
                // Resolve staged recovery immediately before the continuation request is built;
                // steering queued after this observation is not promised to preempt that request.
                let boundary_steering =
                    steering.as_ref().and_then(AgentSteering::observe_collapsed);
                if let Some(batch) = boundary_steering {
                    staged_dangling_tool_recovery = false;
                    if defer_final_steering {
                        if let Err(error) = state.assistant_chunk_batch.flush() {
                            state
                                .session_persistence
                                .warn_once(&mut run.output_sink, &error)?;
                        }
                        break;
                    }
                    terminal_try!(self.complete_assistant_turn_without_tools(
                        &mut state,
                        &mut run,
                        &cancellation,
                    ));
                    terminal_try!(cancellation.check());
                    state.turn_state.finish_text_action_for_continuation();
                    terminal_try!(inject_steering_update_at_continuation_boundary(
                        steering.as_ref(),
                        Some(batch),
                        &mut state.turn_state,
                        &state.session_persistence,
                        &mut run.output_sink,
                        expand_steering_prompt,
                    ));
                    tool_execution_expectation.invalidate();
                    continue;
                }

                staged_dangling_tool_recovery = false;
                terminal_try!(self.auto_continue_after_dangling_tool_intent(&mut state, &mut run));
                state.output.auto_compaction_blocked_by_recovery = true;
                auto_continue_used = true;
                terminal_try!(cancellation.check());
            }
            let (request, request_sequence, request_input_tokens, request_turn_item_count) =
                match self.build_turn_request_and_emit_context_usage(&mut state, &mut run) {
                    Ok(request) => request,
                    Err(error) => {
                        state.output.persistence_degraded = state.session_persistence.is_degraded();
                        let is_recoverable_continuation_budget =
                            !state.output.persistence_degraded
                                && run.continuation_auto_compaction_policy.is_some()
                                && error.downcast_ref::<ContextBudgetError>().is_some_and(
                                    |budget| budget.phase() == ContextBudgetPhase::Continuation,
                                );
                        if is_recoverable_continuation_budget {
                            let _ = state.session_persistence.record_terminal_status(
                                TurnStatus::CompactionRequired,
                                &state.output.text,
                                &mut run.output_sink,
                            );
                        } else {
                            let _ = self.record_terminal_failure(&mut state, &mut run, &error);
                        }
                        state.output.persistence_degraded = state.session_persistence.is_degraded();
                        return match error.downcast::<ContextBudgetError>() {
                            Ok(budget) if budget.phase() == ContextBudgetPhase::Continuation => {
                                Err(budget
                                    .with_partial_output(std::mem::take(&mut state.output))
                                    .into())
                            }
                            Ok(budget) => Err(budget.into()),
                            Err(error) => Err(error),
                        };
                    }
                };

            let (request_cancellation, request_cancel_handle) = cancellation.child_token();
            let stream_result = match self.collect_provider_turn(
                provider,
                request,
                &mut state,
                &mut run,
                &request_cancellation,
                request_sequence,
                request_input_tokens,
                ttsr_rules.as_mut(),
                &request_cancel_handle,
            ) {
                Ok(stream_result) => {
                    ttsr_retry_count = 0;
                    stream_result
                }
                Err(failure) if failure.ttsr_match.is_some() && ttsr_retry_count < 3 => {
                    terminal_try!(cancellation.check());
                    ttsr_retry_count = ttsr_retry_count.saturating_add(1);
                    state.output.auto_compaction_blocked_by_recovery = true;
                    let _ = self.record_ttsr_injection_and_retry(
                        &failure,
                        &mut state,
                        &mut run,
                        request_sequence,
                    );
                    if let Some(ttsr_rules) = ttsr_rules.as_mut() {
                        ttsr_rules.reset_stream_buffer();
                    }
                    continue;
                }
                Err(failure) if failure.ttsr_match.is_some() => {
                    let _ = self.record_ttsr_retry_exhaustion(&failure, &mut state, &mut run);
                    self.record_provider_stream_failure(&failure, &mut state, &mut run);
                    return Err(failure.error);
                }
                Err(failure) if !auto_continue_used && failure.eligible_for_auto_continue() => {
                    terminal_try!(cancellation.check());
                    let _ = self.record_auto_continue_decision(
                        &failure,
                        "continuing",
                        None,
                        &mut state,
                        &mut run,
                    );
                    terminal_try!(self.auto_continue_after_incomplete_stream(&mut state, &mut run));
                    state.output.recovered_incomplete_stream = true;
                    state.output.auto_compaction_blocked_by_recovery = true;
                    auto_continue_used = true;
                    continue;
                }
                Err(failure) => {
                    let reason = if auto_continue_used {
                        Some("auto-continue already used for this turn")
                    } else {
                        failure.auto_continue_block_reason()
                    };
                    if failure.recovery_diagnostic_relevant() {
                        let _ = self.record_auto_continue_decision(
                            &failure, "blocked", reason, &mut state, &mut run,
                        );
                    }
                    self.record_provider_stream_failure(&failure, &mut state, &mut run);
                    return Err(failure.error);
                }
            };
            if let Err(error) = self.run_reasoning_message_hooks(
                &stream_result.reasoning_summaries,
                &mut state,
                &mut run,
                &cancellation,
            ) {
                let _ = self.record_terminal_failure(&mut state, &mut run, &error);
                return Err(error);
            }

            if let Some(input_tokens) = stream_result.provider_input_tokens {
                state
                    .request_projection_cache
                    .calibrate_anthropic_input_tokens(request_turn_item_count, input_tokens);
            }
            let steering_batch = steering.as_ref().and_then(AgentSteering::observe_collapsed);
            let reasoning_only = stream_result.tool_calls.is_empty()
                && state.turn_state.assistant_segment().trim().is_empty()
                && !stream_result.reasoning_summaries.is_empty();
            if reasoning_only {
                if let Some(batch) = steering_batch.clone()
                    && !defer_final_steering
                {
                    terminal_try!(cancellation.check());
                    state.turn_state.finish_text_action_for_continuation();
                    terminal_try!(inject_steering_update_at_continuation_boundary(
                        steering.as_ref(),
                        Some(batch),
                        &mut state.turn_state,
                        &state.session_persistence,
                        &mut run.output_sink,
                        expand_steering_prompt,
                    ));
                    tool_execution_expectation.invalidate();
                    continue;
                }
                if steering_batch.is_none() && !auto_continue_used {
                    terminal_try!(
                        self.auto_continue_after_reasoning_only_turn(&mut state, &mut run)
                    );
                    state.output.auto_compaction_blocked_by_recovery = true;
                    auto_continue_used = true;
                    continue;
                }
            }
            if stream_result.tool_calls.is_empty()
                && !auto_continue_used
                && !state.turn_state.has_tool_protocol_activity()
                && completion_needs_tool_recovery_for_expectation(
                    &tool_execution_expectation,
                    state.turn_state.assistant_segment(),
                    &state.tool_request_configuration.advertised_tool_names,
                )
            {
                terminal_try!(cancellation.check());
                staged_dangling_tool_recovery = true;
                continue;
            }

            if stream_result.tool_calls.is_empty() {
                if state.turn_state.assistant_segment().trim().is_empty()
                    && let Some(batch) = steering_batch
                {
                    if defer_final_steering {
                        break;
                    }
                    terminal_try!(cancellation.check());
                    state.turn_state.finish_text_action_for_continuation();
                    terminal_try!(inject_steering_update_at_continuation_boundary(
                        steering.as_ref(),
                        Some(batch),
                        &mut state.turn_state,
                        &state.session_persistence,
                        &mut run.output_sink,
                        expand_steering_prompt,
                    ));
                    tool_execution_expectation.invalidate();
                    continue;
                }

                if terminal_try!(self.verify_or_continue_terminal_completion(
                    &mut state,
                    &mut run,
                    &cancellation,
                )) {
                    continue;
                }
                terminal_try!(self.complete_assistant_turn_without_tools(
                    &mut state,
                    &mut run,
                    &cancellation,
                ));
                terminal_try!(cancellation.check());
                if !defer_final_steering {
                    let steering_batch =
                        steering.as_ref().and_then(AgentSteering::observe_collapsed);
                    if steering_batch.is_some() {
                        state.turn_state.finish_text_action_for_continuation();
                        let steering_was_injected =
                            terminal_try!(inject_steering_update_at_continuation_boundary(
                                steering.as_ref(),
                                steering_batch,
                                &mut state.turn_state,
                                &state.session_persistence,
                                &mut run.output_sink,
                                expand_steering_prompt,
                            ));
                        if steering_was_injected {
                            tool_execution_expectation.invalidate();
                            continue;
                        }
                    }
                }

                break;
            }

            terminal_try!(self.run_tool_turn_and_maybe_emit_assistant_complete(
                stream_result.tool_calls,
                &mut state,
                &mut run,
                &cancellation,
            ));
            if state.output.manual_compaction_requested {
                break;
            }
            if let Err(error) = cancellation.check() {
                let _ = self.record_cancelled_terminal_status(&mut state, &mut run);
                return Err(error);
            }
            let steering_batch = steering.as_ref().and_then(AgentSteering::observe_collapsed);
            let steering_provider_text = steering_batch
                .as_ref()
                .map(|batch| expand_steering_prompt(&batch.text));
            if !state.session_persistence.is_degraded()
                && !state.output.auto_compaction_blocked_by_recovery
                && let Some((soft_threshold, _display)) =
                    run.continuation_auto_compaction_policy.as_ref()
            {
                let temporary_steering = steering_provider_text
                    .as_ref()
                    .map(|text| ProviderConversationItem::Message(ChatMessage::user(text.clone())));
                let temporary_suffix = temporary_steering.as_slice();
                let turn_items = state.turn_state.request_items_slice();
                let has_skill_reads = state.base_conversation.iter().chain(turn_items).any(|item| {
                    matches!(item, ProviderConversationItem::ToolResult(result) if !result.skill_reads.is_empty())
                });
                let projection = if has_skill_reads {
                    // Skill references depend on the complete retained request, not an
                    // additive estimate of raw suffix items (or past provider usage).
                    let turn_with_steering = turn_items
                        .iter()
                        .chain(temporary_suffix)
                        .cloned()
                        .collect::<Vec<_>>();
                    let request = self.request_from_shared_conversation(
                        Arc::clone(&state.base_conversation),
                        &turn_with_steering,
                        run.semantic_progress_timeout,
                        state.prompt_cache_key.as_deref(),
                        &state.tool_request_configuration,
                    );
                    project_provider_request_input_tokens(&self.provider_id, &request)
                } else {
                    state
                        .request_projection_cache
                        .project_deterministic_turn_items(turn_items, temporary_suffix)
                };
                if projection.tokens >= *soft_threshold {
                    let _ = state.session_persistence.record_terminal_status(
                        TurnStatus::CompactionRequired,
                        &state.output.text,
                        &mut run.output_sink,
                    );
                    state.output.persistence_degraded = state.session_persistence.is_degraded();
                    return Err(ContextBudgetError::new(
                        ContextBudgetPhase::Continuation,
                        projection.tokens,
                        *soft_threshold,
                        self.context_budget.max_tokens,
                        self.context_budget.reserve_tokens,
                    )
                    .with_partial_output(std::mem::take(&mut state.output))
                    .into());
                }
            }
            if terminal_try!(inject_steering_update_at_continuation_boundary(
                steering.as_ref(),
                steering_batch,
                &mut state.turn_state,
                &state.session_persistence,
                &mut run.output_sink,
                |text| steering_provider_text.unwrap_or_else(|| text.to_string()),
            )) {
                tool_execution_expectation.invalidate();
            }
        }
        state.title_guard.finish();
        state.output.persistence_degraded = state.session_persistence.is_degraded();
        Ok(state.output)
    }

    fn prepare_initial_run<'run, 'sink>(
        &self,
        run: &AgentRunRequest<'run, 'sink>,
        tool_configuration: ToolRequestConfiguration,
        preflight_projection: Option<PreflightRequestProjection>,
    ) -> anyhow::Result<PreparedInitialRun<'run>> {
        let effective_prompt = run
            .effective_prompt
            .map(str::to_string)
            .or_else(|| self.effective_prompt_for_run(run));
        let provider_prompt = effective_prompt
            .as_deref()
            .unwrap_or(run.prompt)
            .to_string();
        // Always revalidate replay, even when preflight supplied a projection. External
        // edits, rotation, and fresh diagnostics must be observed before persisting input.
        let InitialConversation {
            conversation,
            session_read_diagnostics,
        } = self.build_initial_conversation(&provider_prompt, run.session, run.tools)?;
        let base_conversation = Arc::<[ProviderConversationItem]>::from(conversation);
        let prompt_cache_key = prompt_cache_key_for_run(run, &self.provider_id, &self.model);
        let conversation_id = run
            .session
            .map(|session| crate::providers::conversation_id_for_session(session.id()));
        // Transport identity/timeout are applied to the actual turn request, not token input.
        let initial_request = self.request_from_shared_conversation(
            Arc::clone(&base_conversation),
            &[],
            None,
            None,
            &tool_configuration,
        );
        let projection = preflight_projection.and_then(|preflight| {
            preflight.matching_projection(&self.provider_id, &initial_request, run.session)
        });
        let request_projection_cache = match projection {
            Some(projection) => RequestTokenProjectionCache::new_with_base_projection(
                &self.provider_id,
                &self.model,
                projection,
            ),
            None => {
                RequestTokenProjectionCache::new_for_request(&self.provider_id, &initial_request)
            }
        };
        if self.context_budget.enabled {
            self.ensure_request_context_fits(
                request_projection_cache.initial_projection(),
                ContextBudgetPhase::Initial,
            )?;
        }
        Ok(PreparedInitialRun {
            provider_prompt,
            session_read_diagnostics,
            base_conversation,
            prompt_cache_key,
            conversation_id,
            request_projection_cache,
            session_persistence: SessionPersistence::new(run.session, run.cwd)
                .with_task_scope(run.tools),
            tool_request_configuration: tool_configuration,
        })
    }

    fn effective_prompt_for_run(&self, run: &AgentRunRequest<'_, '_>) -> Option<String> {
        if run.prompt_origin == crate::output::UserPromptOrigin::AutomaticCompaction {
            return None;
        }
        Self::expand_effective_prompt(
            run.prompt,
            run.tools,
            run.invocation_mode,
            run.cwd,
            &run.cancellation,
        )
    }

    pub(crate) fn effective_prompt_for_projection(
        prompt: &str,
        tools: Option<&ToolRuntime>,
        invocation_mode: InvocationMode,
    ) -> String {
        tools
            .and_then(|tools| {
                Self::expand_effective_prompt(
                    prompt,
                    Some(tools),
                    invocation_mode,
                    tools.cwd_canonical(),
                    &AgentCancellation::default(),
                )
            })
            .unwrap_or_else(|| prompt.to_string())
    }

    fn expand_effective_prompt(
        prompt: &str,
        tools: Option<&ToolRuntime>,
        invocation_mode: InvocationMode,
        cwd: &Path,
        cancellation: &AgentCancellation,
    ) -> Option<String> {
        if !should_expand_prompt_context(invocation_mode) {
            return None;
        }
        prompt_injections::expand_user_prompt(prompt, cwd, cancellation, |definition| match tools {
            Some(tools) => tools.dispatch(
                "bash",
                json!({
                    "command": definition.command,
                    "intent": definition.description,
                    "timeout": 30,
                }),
            ),
            None => ToolResult {
                tool_name: "context_injection".to_string(),
                success: false,
                content: "Context command unavailable: tools are disabled".to_string(),
                metadata: serde_json::Value::Null,
                display: Default::default(),
            },
        })
    }

    fn record_initial_user_input(
        &self,
        prepared: &mut PreparedInitialRun<'_>,
        run: &mut AgentRunRequest<'_, '_>,
    ) -> anyhow::Result<()> {
        let mut payload =
            json!({"text": prepared.provider_prompt, "origin": run.prompt_origin.label()});
        // A real caller resuming a delegated session can clarify its task, not raise its ceiling.
        // Child launch/schema-recovery prompts are runtime-generated, not new authorization.
        if run.prompt_origin == crate::output::UserPromptOrigin::User
            && run.invocation_mode != InvocationMode::Subagent
            && run.tools.is_some_and(|tools| tools.task_scope.is_some())
        {
            payload["task_clarification"] = true.into();
        }
        if self.reasoning_updates_enabled {
            payload["reasoning_selection"] = self.reasoning_selection_payload();
        }
        prepared
            .session_persistence
            .record_required(SessionEventKind::UserInput, payload)
            .map_err(RequiredUserInputPersistenceError::new)?;
        Ok(())
    }

    fn update_tool_checkpoint_context(&self, run: &AgentRunRequest<'_, '_>) -> anyhow::Result<()> {
        let Some(tools) = run.tools else {
            return Ok(());
        };
        let Some(session) = run.session else {
            tools.set_checkpoint_context(None)?;
            return Ok(());
        };
        let Some(paths) = tools.checkpoint_paths() else {
            tools.set_checkpoint_context(None)?;
            return Ok(());
        };
        let user_turn = crate::sessions::session_user_input_count(session)? as u64;
        tools.set_checkpoint_context(Some(crate::checkpoints::SnapshotContext {
            store: crate::checkpoints::CheckpointStore::from_paths(&paths),
            paths,
            session_id: session.id().to_string(),
            user_turn,
        }))
    }

    fn start_title_generation_guard(
        &self,
        run: &mut AgentRunRequest<'_, '_>,
        cancellation: AgentCancellation,
    ) -> TitleGenerationGuard {
        let mut title_handle = None;
        if let (Some(session), Some(mut job)) = (run.session, run.session_title_job.take())
            && let Ok(metadata) =
                crate::session_titles::should_start_title_generation_metadata(session)
            && metadata.latest_title.is_none()
            && metadata.user_input_count == 1
        {
            if let Some(first_prompt) = metadata.first_user_input_text {
                job.first_prompt = first_prompt;
            }
            if let Some(reporter) =
                filtered_herdr_reporter(run.invocation_mode, run.herdr_reporter.clone())
            {
                let notifier = job.notifier.take();
                job.notifier = Some(Arc::new(move |update| {
                    reporter
                        .rename_workspace_from_generated_title(&update.session_id, &update.title);
                    if let Some(notifier) = &notifier {
                        notifier(update);
                    }
                }));
            }
            title_handle = Some(crate::session_titles::spawn_background(job));
        }
        TitleGenerationGuard::new(title_handle, run.invocation_mode, cancellation)
    }
    fn emit_initial_user_prompt_and_replay_diagnostics(
        &self,
        run: &mut AgentRunRequest<'_, '_>,
        provider_prompt: String,
        diagnostics: &[SessionReadDiagnostic],
    ) -> anyhow::Result<()> {
        if let Some(sink) = run.output_sink.as_deref_mut() {
            let event = match run.prompt_origin {
                crate::output::UserPromptOrigin::AutomaticCompaction => {
                    OutputEvent::AutomaticUserPrompt {
                        text: provider_prompt,
                    }
                }
                crate::output::UserPromptOrigin::Steering => OutputEvent::SteeringInjected {
                    text: provider_prompt,
                },
                crate::output::UserPromptOrigin::User => OutputEvent::UserPrompt {
                    text: provider_prompt,
                },
            };
            sink.output_event(event)?;
        }
        emit_replay_diagnostics(&mut run.output_sink, diagnostics)
    }
    fn build_hook_context(&self, run: &AgentRunRequest<'_, '_>) -> HookContextMetadata {
        HookContextMetadata {
            session_id: run.session.map(|session| session.id().to_string()),
            session_path: run.session.map(|session| session.path().to_path_buf()),
            provider_id: Some(self.provider_id.clone()),
            model_id: Some(self.model.clone()),
            agent_id: run.agent_id.clone(),
            invocation_mode: run.invocation_mode,
            turn_id: None,
            message_id: None,
            subagent: matches!(run.invocation_mode, InvocationMode::Subagent),
        }
    }

    fn start_print_turn_state<'run>(
        &self,
        prepared: PreparedInitialRun<'run>,
        run: &AgentRunRequest<'run, '_>,
        title_guard: TitleGenerationGuard,
        request_sequence: Arc<AtomicU64>,
    ) -> PrintTurnState<'run> {
        PrintTurnState {
            base_conversation: prepared.base_conversation,
            tool_request_configuration: prepared.tool_request_configuration,
            prompt_cache_key: prepared.prompt_cache_key,
            conversation_id: prepared.conversation_id,
            codex_turn_context: crate::providers::CodexTurnContext::default(),
            session_persistence: prepared.session_persistence,
            subdir_instruction_state: SubdirInstructionState::new(
                run.initial_instructions,
                run.session,
            ),
            assistant_chunk_batch: AssistantChunkBatch::new(run.session, run.cwd),
            turn_state: AgentTurnState::default(),
            output: AgentRunOutput::default(),
            request_projection_cache: prepared.request_projection_cache,
            request_sequence,
            hook_context: self.build_hook_context(run),
            herdr_reporter: filtered_herdr_reporter(
                run.invocation_mode,
                run.herdr_reporter.clone(),
            ),
            title_guard,
        }
    }

    fn build_turn_request_and_emit_context_usage(
        &self,
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
    ) -> anyhow::Result<(ProviderRequest, u64, usize, usize)> {
        let request_turn_item_count = state.turn_state.request_items_slice().len();
        let mut request = if self.context_ranking.is_enabled() {
            let ranked = crate::context_ranking::rank_historical_context(
                &self.context_ranking,
                &state.base_conversation,
                state.turn_state.request_items_slice(),
            );
            let ranking_mode = if self.context_ranking.is_observe_only() {
                "observe"
            } else {
                "enforce"
            };
            for assessment in &ranked.assessments {
                state.session_persistence.try_record(
                    SessionEventKind::Diagnostic,
                    json!({
                        "category": "jev_context_ranking",
                        "call_id": assessment.call_id,
                        "tool_name": assessment.tool_name,
                        "score": assessment.score,
                        "confidence": assessment.confidence,
                        "cached": assessment.cached,
                        "selected": assessment.selected,
                        "uncertain": assessment.uncertain,
                        "mode": ranking_mode,
                    }),
                    &mut run.output_sink,
                )?;
            }
            if let Some(reason) = ranked.fallback_reason.as_deref() {
                let uncertainty = reason == "uncertain Jev context-ranking answer";
                let level = if self.context_ranking.is_observe_only() && uncertainty {
                    "info"
                } else {
                    "warning"
                };
                let message = format!("Retained all context: {reason}");
                state.session_persistence.try_record(
                    SessionEventKind::Diagnostic,
                    json!({
                        "category": "jev_context_ranking",
                        "level": level,
                        "message": message,
                        "fallback_reason": reason,
                        "eligible_candidates": ranked.eligible_candidates,
                        "assessed_candidates": ranked.assessed_candidates,
                        "mode": ranking_mode,
                    }),
                    &mut run.output_sink,
                )?;
                if !(self.context_ranking.is_observe_only() && uncertainty)
                    && let Some(sink) = run.output_sink.as_deref_mut()
                {
                    sink.output_event(OutputEvent::Diagnostic {
                        level: "Context Ranking".to_string(),
                        message,
                    })?;
                }
            }
            if let Some(sink) = run.output_sink.as_deref_mut() {
                for assessment in &ranked.assessments {
                    let disposition = if assessment.uncertain {
                        "uncertain · retained"
                    } else if ranked.fallback_reason.is_some() {
                        "retained by fallback"
                    } else if self.context_ranking.is_observe_only() {
                        if assessment.selected {
                            "would retain"
                        } else {
                            "would omit"
                        }
                    } else if assessment.selected {
                        "retained"
                    } else {
                        "omitted"
                    };
                    let mut metadata = ActivityMetadata::new(format!(
                        "{} context relevance",
                        assessment.tool_name
                    ));
                    metadata.fields.push((
                        "jev".to_string(),
                        format!(
                            "relevance {:.2}/2 · confidence {:.0}% · {disposition}{}",
                            assessment.score,
                            assessment.confidence * 100.0,
                            if assessment.cached { " · cached" } else { "" }
                        ),
                    ));
                    sink.activity_event(ActivityEvent::Finished {
                        id: ActivityId::new(assessment.call_id.clone()),
                        status: ActivityStatus::Success,
                        metadata: Some(metadata),
                    })?;
                }
            }
            self.configure_request(
                ProviderRequest::from_conversation(self.model.clone(), ranked.items),
                run.semantic_progress_timeout,
                state.prompt_cache_key.as_deref(),
                &state.tool_request_configuration,
            )
        } else {
            self.request_from_shared_conversation(
                Arc::clone(&state.base_conversation),
                state.turn_state.request_items_slice(),
                run.semantic_progress_timeout,
                state.prompt_cache_key.as_deref(),
                &state.tool_request_configuration,
            )
        };
        if let Some(conversation_id) = state.conversation_id.as_deref() {
            request = request.with_conversation_id(conversation_id);
        }
        if self.provider_id == crate::providers::OPENAI_CODEX_PROVIDER {
            request.codex_turn_context = Some(state.codex_turn_context.clone());
        }
        let projection = if request.has_skill_read_provenance() {
            project_provider_request_input_tokens(&self.provider_id, &request)
        } else {
            state
                .request_projection_cache
                .project_turn_items(state.turn_state.request_items_slice())
        };
        let context_projection =
            self.ensure_request_context_fits(projection, ContextBudgetPhase::Continuation)?;
        let current_request_sequence = next_request_sequence(&state.request_sequence);
        if let Some(sink) = run.output_sink.as_deref_mut() {
            sink.output_event(OutputEvent::ContextUsage {
                current_tokens: context_projection.tokens,
                max_tokens: self.context_budget.max_tokens,
                reasoning_tokens: None,
                source: context_projection.source,
                request_sequence: current_request_sequence,
            })?;
        }
        Ok((
            request,
            current_request_sequence,
            context_projection.tokens,
            request_turn_item_count,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_provider_turn<P: Provider + ?Sized>(
        &self,
        provider: &P,
        request: ProviderRequest,
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
        cancellation: &AgentCancellation,
        request_sequence: u64,
        request_input_tokens: usize,
        ttsr: Option<&mut ttsr::TtsrRuleSet>,
        ttsr_cancel_handle: &crate::cancellation::AgentCancellationHandle,
    ) -> Result<ProviderStreamResult, ProviderStreamFailure> {
        collect_provider_events(
            provider,
            request,
            ProviderEventCollector {
                cancellation,
                output_sink: &mut run.output_sink,
                output: &mut state.output,
                turn_state: &mut state.turn_state,
                assistant_chunk_batch: &mut state.assistant_chunk_batch,
                session_persistence: &mut state.session_persistence,
                context_budget_max_tokens: self.context_budget.max_tokens,
                provider_id: &self.provider_id,
                model: &self.model,
                request_sequence,
                request_input_tokens,
                ttsr,
                ttsr_cancel_handle: Some(ttsr_cancel_handle),
            },
        )
    }

    fn record_auto_continue_decision(
        &self,
        failure: &ProviderStreamFailure,
        decision: &str,
        reason: Option<&str>,
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
    ) -> anyhow::Result<()> {
        let mut message = format!("provider stream recovery decision: {decision}");
        if let Some(reason) = reason {
            message.push_str("; reason: ");
            message.push_str(reason);
        }
        if failure.unsafe_tool_call_progress {
            message.push_str("; partial tool-call progress observed and raw arguments omitted");
        }
        state.session_persistence.try_record(
            SessionEventKind::Diagnostic,
            json!({"level":"warning", "message": message}),
            &mut run.output_sink,
        )?;
        if let Some(sink) = run.output_sink.as_deref_mut() {
            sink.output_event(OutputEvent::Diagnostic {
                level: if decision == "continuing" {
                    "info"
                } else {
                    "warning"
                }
                .to_string(),
                message,
            })?;
        }
        Ok(())
    }

    fn record_ttsr_injection_and_retry(
        &self,
        failure: &ProviderStreamFailure,
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
        request_sequence: u64,
    ) -> anyhow::Result<()> {
        let Some(ttsr_match) = failure.ttsr_match.as_ref() else {
            return Ok(());
        };
        state.session_persistence.try_record(
            SessionEventKind::TtsrInjection,
            json!({
                "schema_version": 1,
                "turn_index": state.turn_state.iteration(),
                "request_sequence": request_sequence,
                "rule_source": ttsr_match.source.as_str(),
                "rule_pattern": ttsr_match.pattern,
                "matched_text_redacted": ttsr_match.matched_text_redacted,
                "reminder": ttsr_match.reminder,
                "aborted_turn": state.turn_state.iteration(),
            }),
            &mut run.output_sink,
        )?;
        state
            .turn_state
            .append_ttsr_system_reminder(ttsr_match.reminder.clone());
        Ok(())
    }

    fn record_ttsr_retry_exhaustion(
        &self,
        failure: &ProviderStreamFailure,
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
    ) -> anyhow::Result<()> {
        let Some(ttsr_match) = failure.ttsr_match.as_ref() else {
            return Ok(());
        };
        state.session_persistence.try_record(
            SessionEventKind::Diagnostic,
            json!({
                "level": "warning",
                "message": format!("TTSR retry cap exhausted for rule_source={} matched_text={}", ttsr_match.source.as_str(), ttsr_match.matched_text_redacted)
            }),
            &mut run.output_sink,
        )
    }

    fn record_provider_stream_failure(
        &self,
        failure: &ProviderStreamFailure,
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
    ) {
        let status = if failure.cancelled {
            TurnStatus::Cancelled
        } else {
            TurnStatus::Failed
        };
        let error = (!failure.cancelled).then_some(&failure.error);
        let _ = state.session_persistence.record_terminal_status_with_error(
            status,
            &state.output.text,
            error,
            &mut run.output_sink,
        );
        if let Some(payload) = failure.provider_stream_trace_payload() {
            let _ = state
                .session_persistence
                .record_provider_stream_trace(payload, &mut run.output_sink);
        }
        if let Some(payload) = failure.recovery_payload() {
            let _ = state
                .session_persistence
                .record_abort_recovery(payload, &mut run.output_sink);
        }
    }

    fn record_terminal_failure(
        &self,
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
        error: &anyhow::Error,
    ) -> anyhow::Result<()> {
        let status = if is_run_canceled(error) {
            TurnStatus::Cancelled
        } else {
            TurnStatus::Failed
        };
        state.session_persistence.record_terminal_status_with_error(
            status,
            &state.output.text,
            (!is_run_canceled(error)).then_some(error),
            &mut run.output_sink,
        )
    }

    fn record_cancelled_terminal_status(
        &self,
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
    ) -> anyhow::Result<()> {
        state.session_persistence.record_terminal_status(
            TurnStatus::Cancelled,
            &state.output.text,
            &mut run.output_sink,
        )
    }

    fn auto_continue_after_incomplete_stream(
        &self,
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
    ) -> anyhow::Result<()> {
        self.auto_continue_turn(
            state,
            run,
            "Continue",
            "incomplete_provider_stream",
            "Provider stream ended before completion after partial response; auto-continuing once.",
            AutoContinuePersistence::Ephemeral,
        )
    }

    fn auto_continue_after_reasoning_only_turn(
        &self,
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
    ) -> anyhow::Result<()> {
        self.auto_continue_turn(
            state,
            run,
            "Continue",
            "reasoning_only_no_output",
            "Provider returned reasoning with no text or tool calls; auto-continuing once.",
            AutoContinuePersistence::Prompt,
        )
    }

    fn auto_continue_after_dangling_tool_intent(
        &self,
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
    ) -> anyhow::Result<()> {
        self.auto_continue_turn(
            state,
            run,
            DANGLING_TOOL_INTENT_PROMPT,
            DANGLING_TOOL_INTENT_REASON,
            DANGLING_TOOL_INTENT_DIAGNOSTIC,
            AutoContinuePersistence::PromptAndDiagnostic,
        )?;
        state.turn_state.finish_dangling_tool_intent_recovery();
        Ok(())
    }

    fn auto_continue_turn(
        &self,
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
        prompt: &str,
        reason: &str,
        diagnostic: &str,
        persistence: AutoContinuePersistence,
    ) -> anyhow::Result<()> {
        let persist_prompt = !matches!(persistence, AutoContinuePersistence::Ephemeral);
        let persist_diagnostic =
            matches!(persistence, AutoContinuePersistence::PromptAndDiagnostic);
        if let Err(error) = state.assistant_chunk_batch.flush() {
            state
                .session_persistence
                .warn_once(&mut run.output_sink, &error)?;
        }
        state.turn_state.append_auto_continue(prompt);
        if persist_prompt {
            state.session_persistence.record_required(
                SessionEventKind::UserInput,
                json!({
                    "text": prompt,
                    "auto_recovery": true,
                    "reason": reason
                }),
            )?;
        }
        if persist_diagnostic {
            state.session_persistence.try_record(
                SessionEventKind::Diagnostic,
                json!({
                    "level": "info",
                    "message": diagnostic,
                    "auto_recovery": true,
                    "reason": reason
                }),
                &mut run.output_sink,
            )?;
        }
        if let Some(sink) = run.output_sink.as_deref_mut() {
            let event = if persist_prompt {
                OutputEvent::UserPrompt {
                    text: prompt.to_string(),
                }
            } else {
                OutputEvent::AutomaticUserPrompt {
                    text: prompt.to_string(),
                }
            };
            sink.output_event(event)?;
            sink.output_event(OutputEvent::Diagnostic {
                level: "info".to_string(),
                message: diagnostic.to_string(),
            })?;
        }
        Ok(())
    }

    fn run_reasoning_message_hooks(
        &self,
        reasoning_summaries: &[String],
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<()> {
        for reasoning_text in reasoning_summaries {
            let message_id = format!("reasoning-turn-{}", state.turn_state.iteration());
            let hook_outcome = run_message_phase_hooks(
                run.hooks,
                HookPhase::AfterReasoning,
                &message_id,
                reasoning_text,
                &state.hook_context.for_tool_call(
                    format!("turn-{}", state.turn_state.iteration()),
                    &message_id,
                ),
                cancellation,
                &mut state.session_persistence,
                &mut run.output_sink,
            )?;
            for item in &hook_outcome.context_items {
                record_provider_context_item(
                    &mut state.session_persistence,
                    &mut run.output_sink,
                    item,
                )?;
            }
            state
                .turn_state
                .append_provider_context_items(hook_outcome.context_items);
            if let Some(diagnostic) = hook_outcome.failure {
                return Err(HookPolicyError::new(diagnostic).into());
            }
            cancellation.check()?;
        }
        Ok(())
    }

    fn verify_or_continue_terminal_completion(
        &self,
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<bool> {
        if !self.completion_verification.enabled {
            return Ok(false);
        }
        cancellation.check()?;
        let proposed_response = state.turn_state.assistant_segment().to_string();
        let attempt = state.turn_state.completion_verification_attempts();
        let decision = verify_completion(
            &self.completion_verification,
            run.prompt,
            &proposed_response,
            state.turn_state.request_items_slice(),
            attempt,
        );
        if let Err(error) = cancellation.check() {
            self.record_cancelled_terminal_status(state, run)?;
            return Err(error);
        }
        let (action, detail) = match &decision {
            CompletionVerificationDecision::Accept => ("accept", None),
            CompletionVerificationDecision::Continue { prompt } => {
                ("continue", Some(prompt.as_str()))
            }
            CompletionVerificationDecision::FinishWithLimitation { message } => {
                ("finish_with_limitation", Some(message.as_str()))
            }
        };
        state.session_persistence.try_record(
            SessionEventKind::Diagnostic,
            json!({"kind": "completion_verification", "attempt": attempt, "action": action, "detail": detail}),
            &mut run.output_sink,
        )?;
        if let Some(sink) = run.output_sink.as_deref_mut() {
            sink.output_event(OutputEvent::Diagnostic {
                level: if action == "accept" {
                    "info"
                } else {
                    "warning"
                }
                .into(),
                message: format!("Completion verifier: {action}"),
            })?;
        }
        match decision {
            CompletionVerificationDecision::Accept => Ok(false),
            CompletionVerificationDecision::Continue { prompt } => {
                state.turn_state.finish_text_action_for_continuation();
                state.turn_state.append_auto_continue(&prompt);
                state
                    .turn_state
                    .increment_completion_verification_attempts();
                Ok(true)
            }
            CompletionVerificationDecision::FinishWithLimitation { message } => {
                let suffix = format!("\n\n{message}");
                state.turn_state.push_assistant_delta(&suffix);
                state.output.text.push_str(&suffix);
                Ok(false)
            }
        }
    }

    fn complete_assistant_turn_without_tools(
        &self,
        state: &mut PrintTurnState<'_>,
        run: &mut AgentRunRequest<'_, '_>,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<()> {
        let assistant_text = state.turn_state.assistant_segment().to_string();
        if let Err(error) = cancellation.check() {
            self.record_cancelled_terminal_status(state, run)?;
            return Err(error);
        }
        let assistant_complete_error = if let Some(sink) = run.output_sink.as_deref_mut() {
            sink.output_event(OutputEvent::AssistantComplete {
                text: assistant_text.clone(),
            })
            .err()
        } else {
            None
        };
        if let Err(error) = state.assistant_chunk_batch.flush() {
            state
                .session_persistence
                .warn_once(&mut run.output_sink, &error)?;
        }
        if !assistant_text.is_empty() && assistant_text.trim().is_empty() {
            state.output.text.clear();
        } else {
            state.session_persistence.try_record(
                SessionEventKind::AssistantOutput,
                json!({"text": assistant_text, "usage": state.output.usage}),
                &mut run.output_sink,
            )?;
        }
        if let Some(error) = assistant_complete_error {
            return Err(error);
        }
        if !assistant_text.is_empty() {
            let assistant_message_id = format!("assistant-turn-{}", state.turn_state.iteration());
            let hook_outcome = run_message_phase_hooks(
                run.hooks,
                HookPhase::AfterAssistant,
                &assistant_message_id,
                &assistant_text,
                &state.hook_context.for_tool_call(
                    format!("turn-{}", state.turn_state.iteration()),
                    &assistant_message_id,
                ),
                cancellation,
                &mut state.session_persistence,
                &mut run.output_sink,
            )?;
            for item in &hook_outcome.context_items {
                record_provider_context_item(
                    &mut state.session_persistence,
                    &mut run.output_sink,
                    item,
                )?;
            }
            state
                .turn_state
                .append_provider_context_items(hook_outcome.context_items);
            if let Some(diagnostic) = hook_outcome.failure {
                return Err(HookPolicyError::new(diagnostic).into());
            }
            if let Err(error) = cancellation.check() {
                self.record_cancelled_terminal_status(state, run)?;
                return Err(error);
            }
        }
        Ok(())
    }

    fn prepare_tool_turn_assistant_complete(
        &self,
        state: &mut PrintTurnState<'_>,
    ) -> Option<String> {
        if state.turn_state.assistant_segment().trim().is_empty() {
            return None;
        }
        state.turn_state.prepare_tool_turn();
        Some(state.turn_state.assistant_segment().to_string())
    }

    fn run_tool_turn_and_maybe_emit_assistant_complete<'run, 'sink>(
        &self,
        tool_calls: Vec<ToolCall>,
        state: &mut PrintTurnState<'run>,
        run: &mut AgentRunRequest<'run, 'sink>,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<()> {
        let manual_compaction_requested = tool_calls.len() == 1
            && tool_calls[0].name == crate::tools::contract::tool_name::MAGI_CONTROL
            && tool_calls[0]
                .arguments
                .get("action")
                .and_then(serde_json::Value::as_str)
                == Some("compact");
        let tool_turn_assistant_complete = self.prepare_tool_turn_assistant_complete(state);
        let assistant_complete_error = if let Some(text) = tool_turn_assistant_complete
            && let Some(sink) = run.output_sink.as_deref_mut()
        {
            sink.output_event(OutputEvent::AssistantComplete { text })
                .err()
        } else {
            None
        };
        if let Err(error) = state.assistant_chunk_batch.flush() {
            state
                .session_persistence
                .warn_once(&mut run.output_sink, &error)?;
        }
        if let Some(error) = assistant_complete_error {
            return Err(error);
        }
        // Steering can persist a new user turn through several continuation paths.
        // Refresh only between tool batches: the previous batch has finished, and
        // queued but unpersisted steering must not claim this batch's edits.
        self.update_tool_checkpoint_context(run)?;
        run_tool_lifecycle(ToolLifecycleRun {
            tool_calls,
            tools: run.tools,
            hooks: run.hooks,
            herdr_reporter: state.herdr_reporter.as_ref(),
            output_sink: &mut run.output_sink,
            cancellation,
            turn_state: &mut state.turn_state,
            output: &mut state.output,
            session_persistence: &mut state.session_persistence,
            subdir_instruction_state: Some(&mut state.subdir_instruction_state),
            hook_context: state.hook_context.clone(),
        })?;
        if manual_compaction_requested
            && state
                .output
                .tool_results
                .last()
                .is_some_and(|result| result.success)
        {
            state.output.manual_compaction_requested = true;
        }
        state.turn_state.finish_tool_iteration();
        Ok(())
    }

    fn project_prompt_for_preflight(
        &self,
        prompt: &str,
        session: &Session,
        tools: Option<&ToolRuntime>,
    ) -> anyhow::Result<PreflightRequestProjection> {
        let scoped_tools = self.tools_for_task_scope(Some(session), tools)?;
        let tools = scoped_tools.as_ref().or(tools);
        let initial = self.build_initial_conversation(prompt, Some(session), tools)?;
        let request = self.request_from_shared_conversation(
            Arc::from(initial.conversation),
            &[],
            None,
            None,
            &tool_request_configuration(tools),
        );
        let projection = project_provider_request_input_tokens(&self.provider_id, &request);
        Ok(PreflightRequestProjection {
            provider_id: self.provider_id.clone(),
            session_id: session.id().to_string(),
            session_path: session.path().to_path_buf(),
            replay_generation: session.replay_generation(),
            request,
            projection,
        })
    }

    fn project_prompt_input_token_count(
        &self,
        prompt: &str,
        session: Option<&Session>,
        tools: Option<&ToolRuntime>,
    ) -> anyhow::Result<ContextTokenCount> {
        let scoped_tools = self.tools_for_task_scope(session, tools)?;
        let tools = scoped_tools.as_ref().or(tools);
        let conversation = self.build_initial_conversation(prompt, session, tools)?;
        let request = self.request_from_conversation(conversation.conversation, None, None, tools);
        Ok(project_provider_request_input_tokens(
            &self.provider_id,
            &request,
        ))
    }

    pub(crate) fn project_prompt_input_tokens(
        &self,
        prompt: &str,
        session: &Session,
        tools: Option<&ToolRuntime>,
    ) -> anyhow::Result<usize> {
        Ok(self
            .project_prompt_input_token_count(prompt, Some(session), tools)?
            .tokens)
    }

    pub(crate) fn project_prompt_input_tokens_without_session(
        &self,
        prompt: &str,
        tools: Option<&ToolRuntime>,
    ) -> anyhow::Result<usize> {
        Ok(self
            .project_prompt_input_token_count(prompt, None, tools)?
            .tokens)
    }

    pub(crate) fn ensure_prompt_context_fits(
        &self,
        prompt: &str,
        session: &Session,
        tools: Option<&ToolRuntime>,
    ) -> anyhow::Result<usize> {
        Ok(self
            .ensure_request_context_fits(
                self.project_prompt_input_token_count(prompt, Some(session), tools)?,
                ContextBudgetPhase::Initial,
            )?
            .tokens)
    }

    pub(crate) fn context_enabled(&self) -> bool {
        self.context_budget.enabled
    }

    pub(crate) fn context_threshold_tokens(&self) -> usize {
        self.context_budget.threshold_tokens()
    }

    pub(crate) fn context_max_tokens(&self) -> usize {
        self.context_budget.max_tokens
    }

    fn task_scope_for_run(
        &self,
        session: Option<&Session>,
        tools: Option<&ToolRuntime>,
    ) -> anyhow::Result<Option<crate::sessions::task_scope::TaskScope>> {
        let memory = tools.and_then(|tools| tools.task_scope.as_ref());
        if let Some(session) = session {
            let scope = self
                .replay_cache
                .lock()
                .map_err(|_| anyhow::anyhow!("session replay cache was poisoned"))?
                .task_scope(session)?;
            anyhow::ensure!(
                scope.is_some() || memory.is_none(),
                "missing required delegated task scope; execution blocked"
            );
            Ok(scope)
        } else {
            memory
                .map(|scope| {
                    scope
                        .lock()
                        .map(|scope| scope.clone())
                        .map_err(|_| anyhow::anyhow!("task scope lock poisoned"))
                })
                .transpose()
        }
    }

    fn tools_for_task_scope(
        &self,
        session: Option<&Session>,
        tools: Option<&ToolRuntime>,
    ) -> anyhow::Result<Option<ToolRuntime>> {
        let Some(scope) = self.task_scope_for_run(session, tools)? else {
            return Ok(None);
        };
        let tools = tools.ok_or_else(|| {
            anyhow::anyhow!("delegated task requires its capability-enforced tool runtime")
        })?;
        // Durable sessions rebuild the derived state; memory-only children share committed steering.
        if session.is_none() {
            return Ok(Some(tools.clone()));
        }
        Ok(Some(tools.clone().with_task_scope(scope)?))
    }

    fn build_initial_conversation(
        &self,
        prompt: &str,
        session: Option<&Session>,
        tools: Option<&ToolRuntime>,
    ) -> anyhow::Result<InitialConversation> {
        let replay = self
            .replay_cache
            .lock()
            .map_err(|_| anyhow::anyhow!("session replay cache was poisoned"))?
            .replay(session)?;
        let _legacy_lossy_events = replay.legacy_lossy_events;
        let mut conversation = Vec::with_capacity(replay.items.len() + 2);
        conversation.push(ProviderConversationItem::Message(ChatMessage::system(
            self.system_prompt.clone(),
        )));
        let scope = if session.is_some() {
            replay.task_scope.map_err(anyhow::Error::msg)?
        } else {
            self.task_scope_for_run(None, tools)?
        };
        if let Some(scope) = scope {
            conversation.push(ProviderConversationItem::Message(ChatMessage::system(
                crate::sessions::task_scope::SCOPE_RULES,
            )));
            conversation.push(ProviderConversationItem::Message(ChatMessage::user(
                scope.provider_note()?,
            )));
        } else if tools.is_some_and(ToolRuntime::is_subagent)
            || session.is_some_and(|session| {
                session
                    .path()
                    .parent()
                    .and_then(|path| path.file_name())
                    .is_some_and(|name| name == "subagents")
            })
        {
            conversation.push(ProviderConversationItem::Message(ChatMessage::system(
                crate::sessions::task_scope::LEGACY_SCOPE_NOTE,
            )));
        }
        conversation.extend(replay.items);
        if self.reasoning_updates_enabled && session.is_some() {
            conversation.push(ProviderConversationItem::ReasoningSelection {
                provider: self.provider_id.clone(),
                model: self.model.clone(),
                effort: self.thinking_level,
            });
        }
        conversation.push(ProviderConversationItem::Message(ChatMessage::user(
            prompt.to_string(),
        )));
        Ok(InitialConversation {
            conversation,
            session_read_diagnostics: replay.session_read_diagnostics,
        })
    }

    #[cfg(test)]
    pub(crate) fn replay_cache_metrics(&self) -> crate::context::ReplayCacheMetrics {
        self.replay_cache
            .lock()
            .map(|cache| cache.metrics())
            .unwrap_or_default()
    }

    fn request_from_conversation(
        &self,
        conversation: Vec<ProviderConversationItem>,
        semantic_progress_timeout: Option<Duration>,
        prompt_cache_key: Option<&str>,
        tools: Option<&ToolRuntime>,
    ) -> ProviderRequest {
        let tool_configuration = tool_request_configuration(tools);
        self.request_from_conversation_with_configuration(
            conversation,
            semantic_progress_timeout,
            prompt_cache_key,
            &tool_configuration,
        )
    }

    fn request_from_conversation_with_configuration(
        &self,
        conversation: Vec<ProviderConversationItem>,
        semantic_progress_timeout: Option<Duration>,
        prompt_cache_key: Option<&str>,
        tool_configuration: &ToolRequestConfiguration,
    ) -> ProviderRequest {
        let ranked = crate::context_ranking::rank_historical_context(
            &self.context_ranking,
            &conversation,
            &[],
        );
        self.configure_request(
            ProviderRequest::from_conversation(self.model.clone(), ranked.items),
            semantic_progress_timeout,
            prompt_cache_key,
            tool_configuration,
        )
    }

    fn request_from_shared_conversation(
        &self,
        base_conversation: Arc<[ProviderConversationItem]>,
        turn_items: &[ProviderConversationItem],
        semantic_progress_timeout: Option<Duration>,
        prompt_cache_key: Option<&str>,
        tool_configuration: &ToolRequestConfiguration,
    ) -> ProviderRequest {
        if !self.context_ranking.is_enabled() {
            return self.configure_request(
                ProviderRequest::from_shared_conversation(
                    self.model.clone(),
                    base_conversation,
                    turn_items,
                ),
                semantic_progress_timeout,
                prompt_cache_key,
                tool_configuration,
            );
        }
        let ranked = crate::context_ranking::rank_historical_context(
            &self.context_ranking,
            &base_conversation,
            turn_items,
        );
        self.configure_request(
            ProviderRequest::from_conversation(self.model.clone(), ranked.items),
            semantic_progress_timeout,
            prompt_cache_key,
            tool_configuration,
        )
    }

    fn configure_request(
        &self,
        request: ProviderRequest,
        semantic_progress_timeout: Option<Duration>,
        prompt_cache_key: Option<&str>,
        tool_configuration: &ToolRequestConfiguration,
    ) -> ProviderRequest {
        // Stable ordering also permits exact preflight/execution request comparison.
        let mut disabled_tool_names: Vec<_> = tool_configuration
            .disabled_tool_names
            .iter()
            .cloned()
            .collect();
        disabled_tool_names.sort_unstable();
        let mut request = request
            .with_thinking_level(self.thinking_level)
            .with_text_verbosity(self.text_verbosity)
            .with_default_reasoning_summary(self.send_default_reasoning_summary)
            .with_subagents_tool_enabled(tool_configuration.subagents_tool_enabled)
            .with_disabled_tool_names(disabled_tool_names)
            .with_dynamic_tool_definitions(tool_configuration.dynamic_tool_definitions.clone());
        if self.reasoning_updates_enabled {
            request = request.with_reasoning_updates(&self.provider_id);
        }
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
        phase: ContextBudgetPhase,
    ) -> anyhow::Result<ContextTokenCount> {
        if !self.context_budget.enabled {
            return Ok(projection);
        }
        let estimated_tokens = projection.tokens;
        let threshold = self.context_budget.threshold_tokens();
        if estimated_tokens <= threshold {
            return Ok(projection);
        }
        Err(ContextBudgetError::new(
            phase,
            estimated_tokens,
            threshold,
            self.context_budget.max_tokens,
            self.context_budget.reserve_tokens,
        )
        .into())
    }
}

#[cfg(test)]
mod web_request_tests {
    use super::*;

    #[test]
    fn advertised_web_tool_respects_disable_state() {
        let temp = tempfile::TempDir::new().unwrap();
        let runtime = ToolRuntime::new(temp.path()).unwrap();

        let advertised = advertised_tool_names_for_request(Some(&runtime));
        assert!(advertised.contains("web"), "{advertised:?}");
        for removed in ["browser", "web_extract", "web_search", "code_search"] {
            assert!(!advertised.contains(removed));
        }
        runtime.set_tool_enabled("web", false).unwrap();
        let advertised = advertised_tool_names_for_request(Some(&runtime));
        assert!(!advertised.contains("web"), "{advertised:?}");
    }
}
