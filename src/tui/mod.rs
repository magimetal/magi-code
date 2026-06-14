mod activity;
pub(crate) mod effects;
mod events;
mod git;
mod input;
mod layout;
mod prompt;
pub(crate) mod render;
mod screens;
mod sessions;
pub(crate) mod state;
mod terminal;
mod theme;
mod toast;
mod transcript;
mod transcript_cards;
mod viewports;
mod worker;

#[cfg(test)]
use self::input::submit_command::{
    is_new_session_command, is_quit_command, slash_command_token, unsupported_slash_command,
};
use self::{
    events::delivery::send_tui_event,
    input::{
        autocomplete_sources::{
            refresh_skill_autocomplete_candidates, tui_autocomplete_candidates,
            tui_file_autocomplete_candidates, tui_skill_autocomplete_candidates,
        },
        mouse::{
            apply_copy_request, handle_mouse_event, handle_mouse_event_with_scroll_rows,
            mouse_scroll_batch,
        },
        submit_command::{SubmitDecision, TuiSubmitCommand, submit_decision, tui_submit_command},
    },
    screens::primary_agent_startup::{
        record_primary_agent_startup_diagnostics, resolve_persisted_primary_agent_selection,
    },
    sessions::commands::{
        apply_footer_context, execute_new_session_command, execute_prune_sessions_command,
        execute_switch_session_command, load_session_preview, session_picker_rows,
    },
    worker::{
        WorkerFinalEvent, WorkerOutcomeState, WorkerState, apply_worker_final_event,
        send_completion,
    },
};
#[cfg(test)]
use crate::commands::BuiltInCommand;
use crate::{
    agent::runner::{
        ProviderRunOptions, append_primary_agent_to_main_prompt,
        new_parent_agent_with_subagent_profiles, run_bash_mode_once, run_provider_once_streaming,
    },
    commands::CommandRegistry,
    config::{EffectiveConfig, TuiEffectMode},
    instructions::InstructionFile,
    output::{ActivityEvent, ActivitySender, ActivityStatus, OutputEvent},
    sessions::{Session, SessionEventKind, SessionManager, record_session_event},
    shell::ShellState,
    skills::{SkillDiscovery, filter_enabled_skills},
    tools::ToolCapability,
    update_check::UpdateCheckResult,
};
use anyhow::Result;
use crossbeam_channel::{Receiver, Sender, bounded};
#[cfg(test)]
use std::fs;
use std::{
    collections::VecDeque,
    path::PathBuf,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub(crate) struct TuiSessionConfig {
    pub(crate) config: EffectiveConfig,
    pub(crate) instructions: Vec<InstructionFile>,
    pub(crate) discovered_skills: SkillDiscovery,
    pub(crate) skills: SkillDiscovery,
    pub(crate) commands: CommandRegistry,
    pub(crate) manager: SessionManager,
    pub(crate) active_session: Option<Session>,
    pub(crate) cwd: PathBuf,
}

#[derive(Debug, Clone)]
pub(crate) enum TuiEvent {
    Output(OutputEvent),
    Activity(ActivityEvent),
    Error(String),
    ModelCatalog {
        request_id: u64,
        result: Result<crate::model_catalog::CatalogForUi, String>,
        visible_rows: usize,
    },
    LoginInstructions(crate::login::LoginInstructions),
    CompactionFinished {
        result: Result<Option<crate::compaction::CompactionResult>, String>,
    },
    LoginFinished {
        provider_id: String,
        result: Result<String, String>,
    },
    Done,
    RunCanceled {
        prompt: String,
    },
    RunFinished,
    SessionTitleUpdated {
        session_id: String,
        title: String,
    },
    UpdateCheck(UpdateCheckResult),
    GitRefresh {
        request_id: u64,
        reason: git::GitRefreshReason,
        status: Option<git::GitStatusUpdate>,
        diff: Option<String>,
    },
}

const CRITICAL_EVENT_TIMEOUT: Duration = Duration::from_millis(250);
const LOW_LATENCY_EVENT_POLL_INTERVAL: Duration = Duration::from_millis(5);
const IDLE_EVENT_POLL_INTERVAL: Duration = Duration::from_millis(50);
const EFFECT_FRAME_INTERVAL: Duration = Duration::from_millis(16);
const PROMPT_CURSOR_BLINK_INTERVAL: Duration = Duration::from_millis(500);

pub(crate) const INLINE_SEPARATOR_CHAR: char = '•';
pub(crate) const PADDED_INLINE_SEPARATOR: &str = " • ";
const LEGACY_PADDED_INLINE_SEPARATOR: &str = " · ";

pub(crate) fn split_once_inline_separator(text: &str) -> Option<(&str, &str)> {
    text.split_once(PADDED_INLINE_SEPARATOR)
        .or_else(|| text.split_once(LEGACY_PADDED_INLINE_SEPARATOR))
}

pub(crate) fn rsplit_once_inline_separator(text: &str) -> Option<(&str, &str)> {
    text.rsplit_once(PADDED_INLINE_SEPARATOR)
        .or_else(|| text.rsplit_once(LEGACY_PADDED_INLINE_SEPARATOR))
}

pub(crate) fn normalize_inline_separators(text: &str) -> String {
    text.replace(LEGACY_PADDED_INLINE_SEPARATOR, PADDED_INLINE_SEPARATOR)
}
const CANCEL_JOIN_GRACE_PERIOD: Duration = Duration::from_millis(50);
const CANCEL_JOIN_POLL_INTERVAL: Duration = Duration::from_millis(1);
const ASSISTANT_VISUAL_PACE_CHARS: usize = 32;
static NEXT_TUI_RUN_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) fn send_critical(sender: &Sender<TuiEvent>, event: TuiEvent) -> anyhow::Result<()> {
    // PRD-0005: user prompts, final assistant reconciliation, tool lifecycle,
    // tool results, errors, and Done are critical display-state events. Use a
    // bounded wait so the provider worker reports saturation instead of silently
    // losing final state or deadlocking forever.
    sender
        .send_timeout(event, CRITICAL_EVENT_TIMEOUT)
        .map_err(|error| anyhow::anyhow!("tui event channel blocked or closed: {error}"))
}

pub(crate) fn send_best_effort(sender: &Sender<TuiEvent>, event: TuiEvent) {
    // PRD-0005: high-volume assistant/tool preview deltas and startup notices
    // are allowed to drop under pressure. Critical final events reconcile state.
    match sender.try_send(event) {
        Ok(()) | Err(crossbeam_channel::TrySendError::Full(_)) => {}
        Err(crossbeam_channel::TrySendError::Disconnected(_)) => {}
    }
}

pub(crate) fn run_tui(config: TuiSessionConfig) -> Result<()> {
    let _terminal = terminal::TerminalGuard::enter()?;
    let (sender, receiver) = bounded::<TuiEvent>(1024);
    let mut app = MissionControlApp::new(config, sender);
    app.run(receiver)
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct DrainResult {
    changed: bool,
    run_finished: bool,
    activity_completions: Vec<state::ActivityCompletionTrigger>,
    activity_movements: Vec<state::ActivityMovementTrigger>,
    assistant_reveal: bool,
    transcript_card_arrival: bool,
    model_catalog_finished: bool,
    git_refresh: Option<git::GitRefreshReason>,
    git_refresh_finished: Vec<u64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct PollTimeoutContext {
    active_run: bool,
    worker_active: bool,
    model_catalog_loading: bool,
    pending_visual_pacer: bool,
    effects_active: bool,
    toast_active: bool,
    prompt_cursor_blink_due: bool,
    running_status_animation_active: bool,
    pending_throttled_redraw: bool,
}

impl PollTimeoutContext {
    fn requires_low_latency(self) -> bool {
        self.active_run
            || self.worker_active
            || self.model_catalog_loading
            || self.pending_visual_pacer
            || self.effects_active
            || self.toast_active
            || self.prompt_cursor_blink_due
            || self.running_status_animation_active
            || self.pending_throttled_redraw
    }
}

fn event_poll_interval(context: PollTimeoutContext) -> Duration {
    if context.requires_low_latency() {
        LOW_LATENCY_EVENT_POLL_INTERVAL
    } else {
        IDLE_EVENT_POLL_INTERVAL
    }
}

fn prompt_cursor_blink_due(state: &state::MissionControlState, last_blink: Instant) -> bool {
    state.is_prompt_focused()
        && state.input.is_empty()
        && last_blink.elapsed() >= PROMPT_CURSOR_BLINK_INTERVAL
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum RedrawIntent {
    #[default]
    None,
    ScrollOnly,
    Immediate,
}

impl RedrawIntent {
    fn request_immediate(&mut self) {
        *self = Self::Immediate;
    }

    fn request_scroll(&mut self) {
        if *self == Self::None {
            *self = Self::ScrollOnly;
        }
    }

    fn is_throttled(self) -> bool {
        matches!(self, Self::ScrollOnly)
    }

    fn clear(&mut self) {
        *self = Self::None;
    }
}

fn should_draw_frame(
    intent: RedrawIntent,
    effects_need_redraw: bool,
    last_effect_draw: Instant,
) -> bool {
    match intent {
        RedrawIntent::Immediate => true,
        RedrawIntent::ScrollOnly => last_effect_draw.elapsed() >= EFFECT_FRAME_INTERVAL,
        RedrawIntent::None => {
            effects_need_redraw && last_effect_draw.elapsed() >= EFFECT_FRAME_INTERVAL
        }
    }
}

fn coalesce_mouse_scroll_event(
    first: crossterm::event::MouseEvent,
    terminal_area: ratatui::layout::Rect,
    state: &state::MissionControlState,
    pending_events: &mut VecDeque<crossterm::event::Event>,
) -> anyhow::Result<(crossterm::event::MouseEvent, u16)> {
    let Some(first_batch) = mouse_scroll_batch(first, terminal_area, state) else {
        return Ok((first, state::MOUSE_WHEEL_SCROLL_ROWS));
    };
    let mut notches = 1u16;
    while crossterm::event::poll(Duration::ZERO)? {
        let event = crossterm::event::read()?;
        let crossterm::event::Event::Mouse(mouse) = event else {
            pending_events.push_back(event);
            break;
        };
        let Some(next_batch) = mouse_scroll_batch(mouse, terminal_area, state) else {
            pending_events.push_back(crossterm::event::Event::Mouse(mouse));
            break;
        };
        if !first_batch.coalesces_with(next_batch) {
            pending_events.push_back(crossterm::event::Event::Mouse(mouse));
            break;
        }
        notches = notches.saturating_add(1);
    }
    Ok((
        first,
        notches.saturating_mul(state::MOUSE_WHEEL_SCROLL_ROWS),
    ))
}

#[derive(Debug, Default)]
struct VisualPacer {
    pending_assistant: String,
    pending_assistant_offset: usize,
    pending_activity: VecDeque<ActivityEvent>,
}

impl VisualPacer {
    fn enqueue_assistant_delta(&mut self, text: String) {
        let text = crate::tui::transcript::sanitize_preview(&text);
        if !text.is_empty() {
            self.pending_assistant.push_str(&text);
        }
    }

    fn enqueue_activity(&mut self, event: ActivityEvent) {
        if let ActivityEvent::Delta { id, preview } = event {
            if let Some(ActivityEvent::Delta {
                id: pending_id,
                preview: pending_preview,
            }) = self.pending_activity.back_mut()
                && *pending_id == id
            {
                pending_preview.push_str(&preview);
                return;
            }
            self.pending_activity
                .push_back(ActivityEvent::Delta { id, preview });
            return;
        }
        self.pending_activity.push_back(event);
    }

    fn has_pending(&self) -> bool {
        self.has_pending_assistant() || !self.pending_activity.is_empty()
    }

    fn has_pending_assistant(&self) -> bool {
        self.pending_assistant_offset < self.pending_assistant.len()
    }

    fn clear(&mut self) {
        self.pending_assistant.clear();
        self.pending_assistant_offset = 0;
        self.pending_activity.clear();
    }

    fn flush_pending(&mut self, state: &mut state::MissionControlState) -> DrainResult {
        let mut result = DrainResult::default();
        if self.has_pending_assistant() {
            let text = self.pending_assistant[self.pending_assistant_offset..].to_string();
            self.pending_assistant.clear();
            self.pending_assistant_offset = 0;
            state.apply_output_event(&OutputEvent::AssistantDelta { text });
            result.changed = true;
        }
        while let Some(event) = self.pending_activity.pop_front() {
            apply_activity_event_to_state(state, event, &mut result);
        }
        result
    }

    fn apply_next_step(&mut self, state: &mut state::MissionControlState) -> DrainResult {
        let mut result = DrainResult::default();
        if self.has_pending_assistant() {
            let chunk = self.take_assistant_chunk();
            state.apply_output_event(&OutputEvent::AssistantDelta { text: chunk });
            result.changed = true;
        }
        self.apply_next_activity_step(state, &mut result);
        result
    }

    fn take_assistant_chunk(&mut self) -> String {
        let remaining = &self.pending_assistant[self.pending_assistant_offset..];
        let relative_end = remaining
            .char_indices()
            .nth(ASSISTANT_VISUAL_PACE_CHARS)
            .map(|(index, _)| index)
            .unwrap_or(remaining.len());
        let end = self.pending_assistant_offset + relative_end;
        let chunk = self.pending_assistant[self.pending_assistant_offset..end].to_string();
        self.pending_assistant_offset = end;
        if !self.has_pending_assistant() {
            self.pending_assistant.clear();
            self.pending_assistant_offset = 0;
        }
        chunk
    }

    fn apply_next_activity_step(
        &mut self,
        state: &mut state::MissionControlState,
        result: &mut DrainResult,
    ) {
        while let Some(event) = self.pending_activity.pop_front() {
            let visible_before = state.visible_node_count();
            apply_activity_event_to_state(state, event, result);
            if state.visible_node_count() > visible_before {
                break;
            }
        }
    }
}

impl DrainResult {
    fn merge(&mut self, other: DrainResult) {
        self.changed |= other.changed;
        self.run_finished |= other.run_finished;
        self.activity_completions.extend(other.activity_completions);
        self.activity_movements.extend(other.activity_movements);
        self.assistant_reveal |= other.assistant_reveal;
        self.transcript_card_arrival |= other.transcript_card_arrival;
        self.model_catalog_finished |= other.model_catalog_finished;
        self.git_refresh = strongest_git_refresh(self.git_refresh, other.git_refresh);
        self.git_refresh_finished.extend(other.git_refresh_finished);
    }
}

fn strongest_git_refresh(
    current: Option<git::GitRefreshReason>,
    next: Option<git::GitRefreshReason>,
) -> Option<git::GitRefreshReason> {
    use git::GitRefreshReason::{SelectedDiffOnly, StatusAndSelectedDiff, StatusOnly};
    match (current, next) {
        (None, reason) | (reason, None) => reason,
        (Some(StatusAndSelectedDiff), _) | (_, Some(StatusAndSelectedDiff)) => {
            Some(StatusAndSelectedDiff)
        }
        (Some(StatusOnly), Some(SelectedDiffOnly)) | (Some(SelectedDiffOnly), Some(StatusOnly)) => {
            Some(StatusAndSelectedDiff)
        }
        (Some(reason), Some(_)) => Some(reason),
    }
}

#[cfg(test)]
fn drain_tui_events(
    receiver: &Receiver<TuiEvent>,
    state: &mut state::MissionControlState,
) -> DrainResult {
    let mut pacer = VisualPacer::default();
    let mut result = drain_tui_events_with_pacer(receiver, state, &mut pacer);
    while pacer.has_pending() {
        result.merge(pacer.apply_next_step(state));
    }
    result
}

fn drain_tui_events_with_pacer(
    receiver: &Receiver<TuiEvent>,
    state: &mut state::MissionControlState,
    pacer: &mut VisualPacer,
) -> DrainResult {
    let mut result = DrainResult::default();
    while let Ok(event) = receiver.try_recv() {
        match event {
            TuiEvent::Output(OutputEvent::AssistantDelta { text }) => {
                pacer.enqueue_assistant_delta(text);
            }
            TuiEvent::Output(event) => {
                if output_event_flushes_pending(&event) {
                    result.merge(pacer.flush_pending(state));
                }
                apply_output_event_to_state(state, event, &mut result);
            }
            TuiEvent::Activity(event) => {
                if activity_event_flushes_pending(&event) {
                    result.merge(pacer.flush_pending(state));
                    apply_activity_event_to_state(state, event, &mut result);
                } else {
                    pacer.enqueue_activity(event);
                }
            }
            event => {
                if tui_event_flushes_pending(&event) {
                    result.merge(pacer.flush_pending(state));
                }
                apply_control_event_to_state(state, event, &mut result);
            }
        }
    }
    result.merge(pacer.apply_next_step(state));
    result
}

fn activity_event_flushes_pending(event: &ActivityEvent) -> bool {
    matches!(
        event,
        ActivityEvent::Started { .. }
            | ActivityEvent::FinalPreview { .. }
            | ActivityEvent::Finished { .. }
    )
}

fn output_event_flushes_pending(event: &OutputEvent) -> bool {
    matches!(
        event,
        OutputEvent::SessionHeader { .. }
            | OutputEvent::UserPrompt { .. }
            | OutputEvent::BashCommand { .. }
            | OutputEvent::ThinkingSummaryDelta { .. }
            | OutputEvent::ThinkingSummaryComplete { .. }
            | OutputEvent::AssistantComplete { .. }
            | OutputEvent::ToolStarted { .. }
            | OutputEvent::ToolResult { .. }
            | OutputEvent::Diagnostic { .. }
            | OutputEvent::HookDiagnostic { .. }
    )
}

fn tui_event_flushes_pending(event: &TuiEvent) -> bool {
    matches!(
        event,
        TuiEvent::Error(_)
            | TuiEvent::ModelCatalog { .. }
            | TuiEvent::LoginInstructions(_)
            | TuiEvent::CompactionFinished { .. }
            | TuiEvent::LoginFinished { .. }
            | TuiEvent::Done
            | TuiEvent::RunCanceled { .. }
            | TuiEvent::RunFinished
            | TuiEvent::GitRefresh { .. }
    )
}

fn apply_output_event_to_state(
    state: &mut state::MissionControlState,
    event: OutputEvent,
    result: &mut DrainResult,
) {
    let triggers_transcript_card = matches!(
        event,
        OutputEvent::UserPrompt { .. }
            | OutputEvent::BashCommand { .. }
            | OutputEvent::ThinkingSummaryComplete { .. }
            | OutputEvent::AssistantComplete { .. }
            | OutputEvent::ToolStarted { .. }
            | OutputEvent::ToolResult { .. }
            | OutputEvent::Diagnostic { .. }
            | OutputEvent::HookDiagnostic { .. }
    );
    state.apply_output_event(&event);
    result.changed = true;
    result.transcript_card_arrival |= triggers_transcript_card;
    result.git_refresh = strongest_git_refresh(
        result.git_refresh,
        git_refresh_for_output_event(state, &event),
    );
}

fn git_refresh_for_output_event(
    state: &state::MissionControlState,
    event: &OutputEvent,
) -> Option<git::GitRefreshReason> {
    let OutputEvent::ToolResult { call, result, .. } = event else {
        return None;
    };
    let capability = ToolCapability::from_dispatch_name(&call.name)?;
    let refresh = match capability {
        ToolCapability::Write | ToolCapability::Edit if result.success => true,
        ToolCapability::Bash | ToolCapability::ParallelSubagents => true,
        _ => false,
    };
    if !refresh {
        return None;
    }
    Some(git_refresh_for_current_tab(state))
}

fn git_refresh_for_current_tab(state: &state::MissionControlState) -> git::GitRefreshReason {
    if state.right_column_tab() == state::RightColumnTab::Git {
        git::GitRefreshReason::StatusAndSelectedDiff
    } else {
        git::GitRefreshReason::StatusOnly
    }
}

fn apply_activity_event_to_state(
    state: &mut state::MissionControlState,
    event: ActivityEvent,
    result: &mut DrainResult,
) {
    let movement_trigger = activity_movement_trigger_for_event(state, &event);
    if let Some(trigger) = state.apply_activity_event(event) {
        result.activity_completions.push(trigger);
    }
    if let Some(trigger) = movement_trigger {
        result.activity_movements.push(trigger);
    }
    result.changed = true;
}

fn apply_control_event_to_state(
    state: &mut state::MissionControlState,
    event: TuiEvent,
    result: &mut DrainResult,
) {
    match event {
        TuiEvent::Error(error) => {
            state.finish_assistant_streaming();
            state.record_error_transcript(&error);
            state.status = error;
        }
        TuiEvent::ModelCatalog {
            request_id,
            result: catalog_result,
            visible_rows,
        } => {
            if state.pending_model_catalog_request_id != Some(request_id) {
                return;
            }
            state.pending_model_catalog_request_id = None;
            result.model_catalog_finished = true;
            match catalog_result {
                Ok(catalog) => {
                    state.open_model_picker(catalog.entries, catalog.notice, visible_rows);
                    state.status = if catalog.stale {
                        "model catalog loaded from stale cache".to_string()
                    } else {
                        "model catalog loaded".to_string()
                    };
                }
                Err(error) => {
                    state.record_error_transcript(&error);
                    state.status = error;
                }
            }
        }
        TuiEvent::LoginInstructions(instructions) => {
            state.set_login_instructions(instructions.url, instructions.message);
            state.status =
                "OpenAI Codex login waiting for browser callback or pasted redirect".to_string();
        }
        TuiEvent::CompactionFinished { result: outcome } => match outcome {
            Ok(Some(result_value)) => {
                state.status = crate::compaction::compaction_success_message(&result_value);
            }
            Ok(None) => {
                state.status =
                    "compaction produced empty summary; no checkpoint was written".to_string();
            }
            Err(error) => {
                state.record_error_transcript(&error);
                state.status = error;
            }
        },
        TuiEvent::LoginFinished {
            provider_id,
            result: outcome,
        } => match outcome {
            Ok(message) => {
                state.clear_active_login();
                if state.provider == provider_id {
                    state.provider_ready = true;
                }
                state.status = message;
            }
            Err(error) => {
                state.clear_active_login();
                state.record_error_transcript(&error);
                state.status = error;
            }
        },
        TuiEvent::Done => {
            state.finish_assistant_streaming();
            state.status = "run complete".to_string();
            result.assistant_reveal = has_current_run_completed_assistant_entry(state);
        }
        TuiEvent::RunCanceled { prompt } => {
            state.finish_assistant_streaming();
            let preview = crate::tui::transcript::sanitize_preview(&prompt);
            state.mark_running_prompt_canceled();
            state.record_canceled_transcript(&preview);
            state.status = format!("canceled: {preview}");
        }
        TuiEvent::RunFinished => {
            state.finish_assistant_streaming();
            state.clear_running_prompt();
            result.run_finished = true;
            result.git_refresh =
                strongest_git_refresh(result.git_refresh, Some(git_refresh_for_current_tab(state)));
        }
        TuiEvent::SessionTitleUpdated { session_id, title } => {
            state.apply_session_title_update(&session_id, &title);
        }
        TuiEvent::UpdateCheck(result_value) => {
            state.apply_update_check_result(result_value, Instant::now());
        }
        TuiEvent::GitRefresh {
            request_id,
            reason,
            status,
            diff,
        } => {
            result.git_refresh_finished.push(request_id);
            if state.pending_git_refresh_request_id != Some(request_id) {
                return;
            }
            state.pending_git_refresh_request_id = None;
            apply_git_refresh_result(state, reason, status, diff);
        }
        TuiEvent::Output(_) | TuiEvent::Activity(_) => {}
    }
    result.changed = true;
}

fn apply_git_refresh_result(
    state: &mut state::MissionControlState,
    reason: git::GitRefreshReason,
    status: Option<git::GitStatusUpdate>,
    diff: Option<String>,
) {
    match reason {
        git::GitRefreshReason::StatusOnly => {
            if let Some(update) = status {
                state.replace_git_status(update.status, update.rows);
            }
        }
        git::GitRefreshReason::StatusAndSelectedDiff => {
            if let Some(update) = status {
                state.replace_git_status(update.status, update.rows);
            }
            if let Some(diff) = diff {
                state.replace_git_diff_text(diff);
            }
        }
        git::GitRefreshReason::SelectedDiffOnly => {
            if let Some(diff) = diff {
                state.replace_git_diff_text(diff);
            }
        }
    }
}

fn drain_stale_tui_events(receiver: &Receiver<TuiEvent>) -> DrainResult {
    let mut result = DrainResult::default();
    while let Ok(event) = receiver.try_recv() {
        if matches!(event, TuiEvent::RunFinished) {
            result.run_finished = true;
        }
        result.changed = true;
    }
    result
}

fn activity_movement_trigger_for_event(
    state: &state::MissionControlState,
    event: &ActivityEvent,
) -> Option<state::ActivityMovementTrigger> {
    match event {
        ActivityEvent::Started {
            id,
            status,
            metadata,
            ..
        } => {
            let existing = state.nodes.get(id);
            let newly_inserted = existing.is_none();
            let non_terminal_transition = existing.is_some_and(|node| {
                node.status != *status
                    && is_non_terminal_activity_status(node.status)
                    && is_non_terminal_activity_status(*status)
            });
            let selected_refresh = state.selected_activity_id().as_ref() == Some(id)
                && existing
                    .is_some_and(|node| node.status != *status || node.metadata != *metadata)
                && is_non_terminal_activity_status(*status);
            (newly_inserted || non_terminal_transition || selected_refresh)
                .then(|| state::ActivityMovementTrigger::new(id.clone()))
        }
        ActivityEvent::FinalPreview {
            id,
            metadata,
            status,
            ..
        } => {
            if metadata.is_none() && status.is_none() {
                return None;
            }
            let existing = state.nodes.get(id)?;
            let next_status = status.unwrap_or(existing.status);
            let metadata_changed = metadata
                .as_ref()
                .is_some_and(|metadata| metadata != &existing.metadata);
            let non_terminal_transition = status.is_some_and(|_| {
                existing.status != next_status
                    && is_non_terminal_activity_status(existing.status)
                    && is_non_terminal_activity_status(next_status)
            });
            let selected_refresh = state.selected_activity_id().as_ref() == Some(id)
                && (metadata_changed || existing.status != next_status)
                && is_non_terminal_activity_status(next_status);
            (non_terminal_transition || selected_refresh)
                .then(|| state::ActivityMovementTrigger::new(id.clone()))
        }
        ActivityEvent::Finished {
            id,
            status,
            metadata,
        } => {
            let existing = state.nodes.get(id)?;
            let metadata_changed = metadata
                .as_ref()
                .is_some_and(|metadata| metadata != &existing.metadata);
            let non_terminal_transition = existing.status != *status
                && is_non_terminal_activity_status(existing.status)
                && is_non_terminal_activity_status(*status);
            let selected_refresh = state.selected_activity_id().as_ref() == Some(id)
                && (metadata_changed || existing.status != *status)
                && is_non_terminal_activity_status(*status);
            (non_terminal_transition || selected_refresh)
                .then(|| state::ActivityMovementTrigger::new(id.clone()))
        }
        ActivityEvent::Delta { .. } | ActivityEvent::UsageUpdate { .. } => None,
    }
}

fn is_non_terminal_activity_status(status: ActivityStatus) -> bool {
    matches!(
        status,
        ActivityStatus::Queued | ActivityStatus::Running | ActivityStatus::Writing
    )
}

fn has_current_run_completed_assistant_entry(state: &state::MissionControlState) -> bool {
    if state.assistant_streaming {
        return false;
    }
    let Some(assistant_index) = latest_completed_assistant_entry_index(state) else {
        return false;
    };
    if let Some(run_baseline) = state.assistant_reveal_transcript_baseline {
        return state.assistant_reveal_final_answer_seen && assistant_index >= run_baseline;
    }
    if !state.assistant_reveal_final_answer_seen {
        return false;
    }
    match latest_user_prompt_entry_index(state) {
        Some(user_index) => assistant_index > user_index,
        None => true,
    }
}

fn latest_completed_assistant_entry_index(state: &state::MissionControlState) -> Option<usize> {
    state.transcript.iter().rposition(|entry| {
        state::transcript_entry_parts(entry)
            .is_some_and(|(_, kind, body)| kind == "assistant" && !body.trim().is_empty())
    })
}

fn latest_user_prompt_entry_index(state: &state::MissionControlState) -> Option<usize> {
    state.transcript.iter().rposition(|entry| {
        state::transcript_entry_parts(entry).is_some_and(|(_, kind, _)| kind == "you")
    })
}

fn picker_visible_rows(list_area: Option<ratatui::layout::Rect>) -> usize {
    list_area
        .map(|area| area.height.max(1) as usize)
        .unwrap_or(input::DEFAULT_PICKER_VISIBLE_ROWS as usize)
}

fn session_picker_visible_rows(terminal_area: ratatui::layout::Rect) -> usize {
    picker_visible_rows(render::sessions_modal_list_area(terminal_area))
}

fn skills_modal_visible_rows(terminal_area: ratatui::layout::Rect) -> usize {
    picker_visible_rows(render::skills_modal_list_area(terminal_area))
}

fn model_picker_visible_rows(terminal_area: ratatui::layout::Rect, has_notice: bool) -> usize {
    picker_visible_rows(render::model_picker_list_area(terminal_area, has_notice))
}

fn auth_picker_visible_rows(terminal_area: ratatui::layout::Rect, has_notice: bool) -> usize {
    picker_visible_rows(render::auth_picker_list_area(terminal_area, has_notice))
}

fn configured_tui_effect_mode(config: &EffectiveConfig) -> TuiEffectMode {
    crate::config::read_settings(&config.paths)
        .map(|settings| settings.tui.effects)
        .unwrap_or_default()
}

fn spawn_startup_update_check<F>(sender: Sender<TuiEvent>, check_fn: F) -> JoinHandle<()>
where
    F: FnOnce() -> UpdateCheckResult + Send + 'static,
{
    thread::spawn(move || {
        let result = check_fn();
        if matches!(result, UpdateCheckResult::Available(_))
            && let Err(error) = send_tui_event(&sender, TuiEvent::UpdateCheck(result))
        {
            let _ = sender.try_send(TuiEvent::Error(error.to_string()));
        }
    })
}

fn codex_refresh_error_message(error: impl std::fmt::Display) -> String {
    let error = error.to_string();
    if error.contains("run /login openai-codex") {
        format!("openai-codex credential refresh failed: {error}")
    } else {
        format!("openai-codex credential refresh failed: {error}; run /login openai-codex")
    }
}

fn next_activity_namespace() -> String {
    let run_id = NEXT_TUI_RUN_ID.fetch_add(1, Ordering::Relaxed);
    format!("run-{run_id}/")
}

fn cached_reasoning_support_for_model(
    paths: &crate::config::McPaths,
    provider: &str,
    model: &str,
) -> bool {
    crate::model_catalog::cached_model_supports_reasoning_effort(paths, provider, model)
        .unwrap_or_else(|| crate::thinking::supports_explicit_reasoning(provider, model))
}

fn open_url_in_browser(url: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(url);
        command
    };

    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("rundll32");
        command.args(["url.dll,FileProtocolHandler", url]);
        command
    };

    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    };

    #[cfg(not(any(unix, target_os = "windows")))]
    {
        let _ = url;
        anyhow::bail!("opening a browser is not supported on this platform");
    }

    #[cfg(any(unix, target_os = "windows"))]
    {
        let mut child = command.spawn()?;
        thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GitRefreshRequest {
    request_id: u64,
    reason: git::GitRefreshReason,
    selected: Option<state::GitChangedFile>,
}

#[derive(Debug, Default)]
struct GitRefreshCoordinator {
    next_request_id: u64,
    active: Option<GitRefreshRequest>,
    queued: Option<GitRefreshRequest>,
}

impl GitRefreshCoordinator {
    fn request(
        &mut self,
        reason: git::GitRefreshReason,
        selected: Option<state::GitChangedFile>,
    ) -> GitRefreshRequestAction {
        let mut request = GitRefreshRequest {
            request_id: 0,
            reason,
            selected,
        };
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.covers(&request))
        {
            return GitRefreshRequestAction::AlreadyCovered;
        }

        if let Some(active) = &self.active {
            request.reason = strongest_git_refresh(Some(active.reason), Some(request.reason))
                .unwrap_or(request.reason);
            if request.selected.is_none() {
                request.selected = active.selected.clone();
            }
        }

        let request = self.assign_request_id(request);
        if self.active.is_some() {
            self.queue_latest(request.clone());
            GitRefreshRequestAction::Queued(request)
        } else {
            self.active = Some(request.clone());
            GitRefreshRequestAction::Start(request)
        }
    }

    fn complete(&mut self, request_id: u64) -> Option<GitRefreshRequest> {
        if self
            .active
            .as_ref()
            .is_none_or(|active| active.request_id != request_id)
        {
            return None;
        }
        self.active = None;
        if let Some(request) = self.queued.take() {
            self.active = Some(request.clone());
            Some(request)
        } else {
            None
        }
    }

    fn assign_request_id(&mut self, mut request: GitRefreshRequest) -> GitRefreshRequest {
        self.next_request_id = self.next_request_id.saturating_add(1);
        request.request_id = self.next_request_id;
        request
    }

    fn queue_latest(&mut self, mut request: GitRefreshRequest) {
        if let Some(existing) = &self.queued {
            request.reason = strongest_git_refresh(Some(existing.reason), Some(request.reason))
                .unwrap_or(request.reason);
            if request.selected.is_none() {
                request.selected = existing.selected.clone();
            }
        }
        self.queued = Some(request);
    }
}

impl GitRefreshRequest {
    fn covers(&self, requested: &GitRefreshRequest) -> bool {
        use git::GitRefreshReason::{SelectedDiffOnly, StatusAndSelectedDiff, StatusOnly};
        match (self.reason, requested.reason) {
            (StatusAndSelectedDiff, StatusOnly) => true,
            (StatusAndSelectedDiff, SelectedDiffOnly) => self.selected == requested.selected,
            (active, requested_reason) if active == requested_reason => {
                self.selected == requested.selected
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GitRefreshRequestAction {
    Start(GitRefreshRequest),
    Queued(GitRefreshRequest),
    AlreadyCovered,
}

struct MissionControlApp {
    config: EffectiveConfig,
    instructions: Vec<InstructionFile>,
    discovered_skills: SkillDiscovery,
    skills: SkillDiscovery,
    commands: CommandRegistry,
    state: ShellState,
    events: Sender<TuiEvent>,
    active_run: bool,
    worker: Option<WorkerState>,
    model_catalog_loading: bool,
    next_model_catalog_request_id: u64,
    git_refresh: GitRefreshCoordinator,
}

impl MissionControlApp {
    fn new(config: TuiSessionConfig, events: Sender<TuiEvent>) -> Self {
        let model = config
            .config
            .model
            .clone()
            .unwrap_or_else(|| crate::providers::DEFAULT_CODEX_MODEL.to_string());
        let state = ShellState::new(
            config.manager,
            config.active_session,
            config.cwd,
            model,
            config.config.auth_state(),
        )
        .with_config(config.config.clone());
        Self {
            config: config.config,
            instructions: config.instructions,
            discovered_skills: config.discovered_skills,
            skills: config.skills,
            commands: config.commands,
            state,
            events,
            active_run: false,
            worker: None,
            model_catalog_loading: false,
            next_model_catalog_request_id: 0,
            git_refresh: GitRefreshCoordinator::default(),
        }
    }

    fn run(&mut self, receiver: Receiver<TuiEvent>) -> Result<()> {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(std::io::stdout()))?;
        let mut autocomplete_candidates = tui_autocomplete_candidates(&self.commands);
        autocomplete_candidates.extend(tui_file_autocomplete_candidates(
            &self.state.cwd,
            self.config.file_autocomplete_respects_gitignore,
        ));
        autocomplete_candidates.extend(tui_skill_autocomplete_candidates(&self.skills));
        let provider = self.state.auth_state.provider().to_string();
        let model = self.state.model.clone();
        let reasoning_supported =
            cached_reasoning_support_for_model(&self.config.paths, &provider, &model);
        let mut state = state::MissionControlState {
            provider,
            model,
            provider_ready: self.state.auth_state.is_ready(),
            thinking_level: self.config.thinking_level,
            supports_reasoning_effort: reasoning_supported,
            focus_pane: state::TuiFocusPane::Prompt,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        state.refresh_thinking_levels(self.config.thinking_level);
        let primary_agent_discovery = crate::primary_agents::discover_primary_agent_profiles(
            &self.config.paths.primary_agents,
        );
        let persisted_primary_agent =
            match crate::config::selected_primary_agent(&self.config.paths) {
                Ok(selected) => selected,
                Err(error) => {
                    let diagnostic = crate::primary_agents::PrimaryAgentProfileDiagnostic {
                        id: None,
                        path: None,
                        message: format!(
                            "could not read stored primary agent selection; using None: {error}"
                        ),
                    };
                    record_primary_agent_startup_diagnostics(&mut state, &[diagnostic]);
                    None
                }
            };
        let persisted_resolution = resolve_persisted_primary_agent_selection(
            persisted_primary_agent.as_deref(),
            &primary_agent_discovery.profiles,
        );
        state.set_primary_agents(
            primary_agent_discovery
                .profiles
                .into_values()
                .map(Into::into)
                .collect(),
        );
        state.set_selected_primary_agent_id(persisted_resolution.selected_id.as_deref());
        record_primary_agent_startup_diagnostics(&mut state, &primary_agent_discovery.diagnostics);
        record_primary_agent_startup_diagnostics(&mut state, &persisted_resolution.diagnostics);
        let active_latest_title = self.state.active_session_id().and_then(|active_id| {
            self.state
                .session_manager
                .list_metadata_summaries()
                .ok()?
                .into_iter()
                .find(|summary| summary.session.id() == active_id)
                .and_then(|summary| summary.latest_title)
        });
        apply_footer_context(
            &mut state,
            self.state.current_session.as_ref(),
            active_latest_title.as_deref(),
            &self.state.cwd,
        );
        self.refresh_git_pane(&mut state, git::GitRefreshReason::StatusOnly);
        let _update_check_handle = spawn_startup_update_check(
            self.events.clone(),
            crate::update_check::check_github_for_update,
        );
        let mut redraw_intent = RedrawIntent::Immediate;
        let mut pending_input_events = VecDeque::new();
        let mut last_area = ratatui::layout::Rect::default();
        let mut last_prompt_cursor_blink = Instant::now();
        let mut last_effect_draw = Instant::now() - EFFECT_FRAME_INTERVAL;
        let mut clipboard = input::clipboard::Osc52Clipboard;
        let mut effects = effects::TuiEffects::new(configured_tui_effect_mode(&self.config));
        let mut pacer = VisualPacer::default();
        loop {
            let drain_result = drain_tui_events_with_pacer(&receiver, &mut state, &mut pacer);
            if self.handle_git_refresh_drain(&mut state, &drain_result) {
                redraw_intent.request_immediate();
            }
            let mut assistant_reveal_from_worker_fallback = false;
            if drain_result.run_finished {
                let worker_finished = self.join_completed_worker(&mut state);
                assistant_reveal_from_worker_fallback |= worker_finished
                    && state.status == "run complete"
                    && has_current_run_completed_assistant_entry(&state);
                self.active_run = false;
            }
            if self
                .worker
                .as_ref()
                .is_some_and(|worker| worker.handle.is_finished())
            {
                let worker_finished = self.finish_worker_if_ready(&mut state);
                assistant_reveal_from_worker_fallback |= worker_finished
                    && state.status == "run complete"
                    && has_current_run_completed_assistant_entry(&state);
                redraw_intent.request_immediate();
            }
            if drain_result.changed {
                redraw_intent.request_immediate();
            }
            if drain_result.model_catalog_finished {
                self.model_catalog_loading = false;
            }
            effects.trigger_activity_completion_batch(
                last_area,
                &state,
                &drain_result.activity_completions,
            );
            effects.trigger_activity_movement_batch(
                last_area,
                &state,
                &drain_result.activity_movements,
            );
            if drain_result.transcript_card_arrival {
                effects.trigger_latest_transcript_card(last_area, &state);
            }
            if drain_result.assistant_reveal || assistant_reveal_from_worker_fallback {
                effects.trigger_assistant_reveal(last_area, &state);
            }
            if state.expire_toast(Instant::now()) {
                redraw_intent.request_immediate();
            }
            if prompt_cursor_blink_due(&state, last_prompt_cursor_blink) {
                state.toggle_prompt_cursor();
                last_prompt_cursor_blink = Instant::now();
                redraw_intent.request_immediate();
            }
            effects.sync_running_prompt(state.running_prompt.is_some(), last_area, &state);
            effects.update_timers();
            let effects_need_redraw = effects.needs_redraw();
            if should_draw_frame(redraw_intent, effects_need_redraw, last_effect_draw) {
                let effect_elapsed = effects.begin_frame();
                let effect_frame = effects.frame();
                terminal.draw(|frame| {
                    last_area = frame.area();
                    render::draw_with_effects(frame, &state, effect_frame);
                    effects.process_after_draw(effect_elapsed, frame, &state);
                })?;
                last_effect_draw = Instant::now();
                redraw_intent.clear();
            }
            let poll_interval = event_poll_interval(PollTimeoutContext {
                active_run: self.active_run,
                worker_active: self.worker.is_some(),
                model_catalog_loading: self.model_catalog_loading,
                pending_visual_pacer: pacer.has_pending(),
                effects_active: effects.needs_redraw(),
                toast_active: state.toast.is_some(),
                prompt_cursor_blink_due: prompt_cursor_blink_due(&state, last_prompt_cursor_blink),
                running_status_animation_active: effects.running_prompt_animating(),
                pending_throttled_redraw: redraw_intent.is_throttled(),
            });
            let input_event = if let Some(event) = pending_input_events.pop_front() {
                event
            } else {
                if !crossterm::event::poll(poll_interval)? {
                    continue;
                }
                crossterm::event::read()?
            };
            match input_event {
                crossterm::event::Event::Key(key) => {
                    let focus_before = state.focus_pane;
                    let viewports = viewports::key_viewports(last_area, &state);
                    match input::handle_key_with_all_viewports(
                        key,
                        &mut state,
                        viewports,
                        &autocomplete_candidates,
                    ) {
                        input::InputAction::Submit(prompt) => {
                            if self.submit_with_pacer(
                                prompt, &mut state, &receiver, last_area, &mut pacer,
                            ) {
                                effects.trigger_prompt_submit(last_area, &state);
                            }
                        }
                        input::InputAction::SelectModel(model_id) => {
                            self.select_model(&model_id, &mut state);
                        }
                        input::InputAction::SelectSession(session_id) => {
                            pacer.flush_pending(&mut state);
                            pacer.clear();
                            match execute_switch_session_command(
                                &mut self.state,
                                &mut state,
                                &session_id,
                                &receiver,
                            ) {
                                Ok(status) => {
                                    state.status = status;
                                    self.refresh_git_pane(
                                        &mut state,
                                        git::GitRefreshReason::StatusOnly,
                                    );
                                }
                                Err(error) => state.status = error.to_string(),
                            }
                        }
                        input::InputAction::SetSkillEnabled { name, enabled } => {
                            self.set_skill_enabled(&name, enabled, &mut state);
                            refresh_skill_autocomplete_candidates(
                                &mut autocomplete_candidates,
                                &self.skills,
                            );
                        }
                        input::InputAction::PrimaryAgentSelectionChanged(selected_id) => {
                            self.persist_primary_agent_selection(
                                selected_id.as_deref(),
                                &mut state,
                            );
                        }
                        input::InputAction::ThinkingLevelSelectionChanged(level) => {
                            self.persist_thinking_level(level, &mut state);
                        }
                        input::InputAction::SelectLoginProvider(provider_id) => {
                            self.start_login(&provider_id, &mut state);
                        }
                        input::InputAction::SelectLogoutProvider(provider_id) => {
                            self.logout_provider(&provider_id, &mut state);
                        }
                        input::InputAction::SubmitLoginFallback(input) => {
                            self.submit_login_fallback(input, &mut state);
                        }
                        input::InputAction::SubmitCustomProviderSetupStep => {
                            self.submit_custom_provider_setup_step(&mut state);
                        }
                        input::InputAction::CopyLoginUrl => {
                            if let Some(url) = state
                                .modals
                                .active_login
                                .as_ref()
                                .map(|login| login.url.clone())
                            {
                                apply_copy_request(
                                    &url,
                                    &mut state,
                                    &mut clipboard,
                                    Instant::now(),
                                );
                            }
                        }
                        input::InputAction::OpenLoginUrl => {
                            state.status = match state
                                .modals
                                .active_login
                                .as_ref()
                                .map(|login| login.url.as_str())
                            {
                                Some(url) if !url.is_empty() => match open_url_in_browser(url) {
                                    Ok(()) => "opened OAuth URL in browser".to_string(),
                                    Err(error) => format!(
                                        "could not open browser: {error}; press [Ctrl-Y] to copy URL"
                                    ),
                                },
                                _ => "OAuth URL is not ready yet".to_string(),
                            };
                        }
                        input::InputAction::CancelLogin => {
                            if state.modals.custom_provider_setup.is_some() {
                                state.clear_custom_provider_setup();
                                state.status =
                                    "custom provider setup cancelled; settings unchanged"
                                        .to_string();
                            } else if let Some(status) = self.cancel_active_worker(&mut state) {
                                state.status = status;
                                state.clear_active_login();
                            } else {
                                state.status =
                                    "OpenAI Codex login cancelled; credentials unchanged"
                                        .to_string();
                                state.clear_active_login();
                            }
                        }
                        input::InputAction::ConfirmLogout(provider_id) => {
                            self.remove_logout_provider(&provider_id, &mut state);
                        }
                        input::InputAction::CancelLogout => {
                            state.status = "logout cancelled; credentials unchanged".to_string();
                        }
                        input::InputAction::ConfirmCustomProviderReplacement => {
                            self.confirm_custom_provider_replacement(&mut state);
                        }
                        input::InputAction::CancelCustomProviderReplacement => {
                            state.clear_custom_provider_setup();
                            state.status = "custom provider replacement cancelled; existing provider unchanged".to_string();
                        }
                        input::InputAction::CancelRunningPrompt => {
                            self.cancel_running_prompt(&mut state);
                        }
                        input::InputAction::RefreshGitPane(reason) => {
                            self.refresh_git_pane(&mut state, reason);
                        }
                        input::InputAction::Exit => {
                            if let Some(status) = self.cancel_active_worker(&mut state) {
                                state.status = status;
                            }
                            break;
                        }
                        input::InputAction::None => {}
                    }
                    if state.session_picker_visible() {
                        self.refresh_selected_session_preview(&mut state);
                    }
                    if state.focus_pane != focus_before {
                        effects.trigger_focus_border(last_area, &state);
                    }
                    redraw_intent.request_immediate();
                }
                crossterm::event::Event::Paste(text) => {
                    let paste_viewports = viewports::paste_viewports(last_area, &state);
                    let _ = input::handle_paste_with_all_viewports(
                        &text,
                        &mut state,
                        paste_viewports,
                        &autocomplete_candidates,
                    );
                    redraw_intent.request_immediate();
                }
                crossterm::event::Event::Mouse(mouse) => {
                    let focus_before = state.focus_pane;
                    let (mouse, scroll_rows) = coalesce_mouse_scroll_event(
                        mouse,
                        last_area,
                        &state,
                        &mut pending_input_events,
                    )?;
                    let scroll_only = mouse_scroll_batch(mouse, last_area, &state).is_some();
                    let result = if scroll_only {
                        handle_mouse_event_with_scroll_rows(
                            mouse,
                            last_area,
                            &mut state,
                            scroll_rows,
                        )
                    } else {
                        handle_mouse_event(mouse, last_area, &mut state)
                    };
                    if let Some(text) = result.copy {
                        if apply_copy_request(&text, &mut state, &mut clipboard, Instant::now()) {
                            redraw_intent.request_immediate();
                        }
                    } else if result.changed {
                        if scroll_only {
                            redraw_intent.request_scroll();
                        } else {
                            redraw_intent.request_immediate();
                        }
                    }
                    if state.session_picker_visible()
                        && self.refresh_selected_session_preview(&mut state)
                    {
                        redraw_intent.request_immediate();
                    }
                    if let Some(reason) = result.git_refresh {
                        self.refresh_git_pane(&mut state, reason);
                        redraw_intent.request_immediate();
                    }
                    if state.focus_pane != focus_before {
                        effects.trigger_focus_border(last_area, &state);
                    }
                }
                crossterm::event::Event::Resize(_, _) => redraw_intent.request_immediate(),
                _ => {}
            }
        }
        self.cancel_active_worker(&mut state);
        Ok(())
    }

    fn handle_git_refresh_drain(
        &mut self,
        ui_state: &mut state::MissionControlState,
        drain_result: &DrainResult,
    ) -> bool {
        let mut changed = false;
        for request_id in drain_result.git_refresh_finished.iter().copied() {
            self.handle_git_refresh_completion(request_id);
            changed = true;
        }
        changed | self.handle_drain_git_refresh(ui_state, drain_result)
    }

    fn handle_drain_git_refresh(
        &mut self,
        ui_state: &mut state::MissionControlState,
        drain_result: &DrainResult,
    ) -> bool {
        let Some(reason) = drain_result.git_refresh else {
            return false;
        };
        self.refresh_git_pane(ui_state, reason);
        true
    }

    fn handle_git_refresh_completion(&mut self, request_id: u64) {
        if let Some(request) = self.git_refresh.complete(request_id) {
            self.spawn_git_refresh_worker(request);
        }
    }

    fn refresh_git_pane(
        &mut self,
        ui_state: &mut state::MissionControlState,
        reason: git::GitRefreshReason,
    ) {
        let selected = ui_state.selected_git_file().cloned();
        let action = self.git_refresh.request(reason, selected);
        let start_now = matches!(action, GitRefreshRequestAction::Start(_));
        let request = match action {
            GitRefreshRequestAction::Start(request) | GitRefreshRequestAction::Queued(request) => {
                request
            }
            GitRefreshRequestAction::AlreadyCovered => return,
        };
        ui_state.pending_git_refresh_request_id = Some(request.request_id);
        match request.reason {
            git::GitRefreshReason::StatusOnly | git::GitRefreshReason::StatusAndSelectedDiff => {
                ui_state.replace_git_status(
                    state::GitPaneStatus::Message("Loading Git status…".to_string()),
                    Vec::new(),
                );
            }
            git::GitRefreshReason::SelectedDiffOnly => {
                ui_state.replace_git_diff_text("Loading Git diff…".to_string());
            }
        }
        if start_now {
            self.spawn_git_refresh_worker(request);
        }
    }

    fn spawn_git_refresh_worker(&self, request: GitRefreshRequest) {
        let cwd = self.state.cwd.clone();
        let sender = self.events.clone();
        thread::spawn(move || {
            let mut status = None;
            let mut diff = None;
            match request.reason {
                git::GitRefreshReason::StatusOnly => {
                    status = Some(git::collect_status(&cwd));
                }
                git::GitRefreshReason::StatusAndSelectedDiff => {
                    let update = git::collect_status(&cwd);
                    let selected = request.selected.or_else(|| update.rows.first().cloned());
                    if let Some(row) = selected {
                        diff = Some(git::collect_diff(&cwd, &row));
                    }
                    status = Some(update);
                }
                git::GitRefreshReason::SelectedDiffOnly => {
                    if let Some(row) = request.selected {
                        diff = Some(git::collect_diff(&cwd, &row));
                    }
                }
            }
            let _ = send_tui_event(
                &sender,
                TuiEvent::GitRefresh {
                    request_id: request.request_id,
                    reason: request.reason,
                    status,
                    diff,
                },
            );
        });
    }

    fn open_skills_modal(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        let disabled = match crate::config::disabled_skill_names(&self.config.paths) {
            Ok(disabled) => disabled,
            Err(error) => {
                ui_state.status = format!("failed to read skill settings: {error}");
                return;
            }
        };
        let rows = self
            .discovered_skills
            .skills
            .keys()
            .map(|name| state::SkillToggleRow {
                name: name.clone(),
                enabled: !disabled.contains(name),
            })
            .collect();
        ui_state.open_skills_modal(rows, skills_modal_visible_rows(terminal_area));
        ui_state.status = "showing skills".to_string();
    }

    fn open_sessions_modal(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        match session_picker_rows(&self.state.session_manager, self.state.active_session_id()) {
            Ok(rows) => {
                ui_state.open_session_picker(rows, session_picker_visible_rows(terminal_area));
                self.refresh_selected_session_preview(ui_state);
                ui_state.status = "select session".to_string();
            }
            Err(error) => {
                ui_state.status = format!("failed to list sessions: {error}");
            }
        }
    }

    fn refresh_selected_session_preview(
        &mut self,
        ui_state: &mut state::MissionControlState,
    ) -> bool {
        let Some(session_id) = ui_state.selected_session_preview_needs_load() else {
            return false;
        };
        let preview = match self.state.session_manager.open(&session_id) {
            Ok(session) => load_session_preview(&session),
            Err(error) => state::SessionPreviewState::Error(error.to_string()),
        };
        ui_state.set_session_preview(&session_id, preview)
    }

    fn set_skill_enabled(
        &mut self,
        name: &str,
        enabled: bool,
        ui_state: &mut state::MissionControlState,
    ) {
        match crate::config::set_skill_disabled(&self.config.paths, name, !enabled) {
            Ok(disabled) => {
                self.skills = filter_enabled_skills(&self.discovered_skills, &disabled);
                ui_state.status = if enabled {
                    format!("skill enabled: {name}")
                } else {
                    format!("skill disabled: {name}")
                };
            }
            Err(error) => {
                ui_state.set_skill_row_enabled(name, !enabled);
                ui_state.status = format!("failed to save skill setting: {error}");
            }
        }
    }

    fn persist_thinking_level(
        &mut self,
        level: crate::thinking::ThinkingLevel,
        ui_state: &mut state::MissionControlState,
    ) {
        if self.active_run || self.worker.is_some() {
            ui_state.refresh_thinking_levels(self.config.thinking_level);
            ui_state.status = "cannot change thinking while a prompt is running".to_string();
            return;
        }
        match crate::config::set_thinking_level(&self.config.paths, level) {
            Ok(level) => {
                self.config.thinking_level = level;
                if let Some(config) = &mut self.state.config {
                    config.thinking_level = level;
                }
                ui_state.refresh_thinking_levels(level);
                ui_state.status = format!("thinking level selected: {}", ui_state.thinking_label());
            }
            Err(error) => {
                ui_state.refresh_thinking_levels(self.config.thinking_level);
                ui_state.status = format!("failed to save thinking level: {error}");
            }
        }
    }

    fn persist_primary_agent_selection(
        &mut self,
        selected_id: Option<&str>,
        ui_state: &mut state::MissionControlState,
    ) {
        match crate::config::set_selected_primary_agent(&self.config.paths, selected_id) {
            Ok(Some(id)) => ui_state.status = format!("primary agent selected: {id}"),
            Ok(None) => ui_state.status = "primary agent selection cleared".to_string(),
            Err(error) => {
                ui_state.status = format!("failed to save primary agent selection: {error}");
            }
        }
    }

    fn finish_worker_if_ready(&mut self, ui_state: &mut state::MissionControlState) -> bool {
        let Some(worker) = self.worker.take() else {
            self.active_run = false;
            return false;
        };
        if worker.handle.is_finished() {
            self.reconcile_worker_outcome(ui_state, &worker);
            let _ = worker.handle.join();
            self.active_run = false;
            true
        } else {
            self.worker = Some(worker);
            false
        }
    }

    fn join_completed_worker(&mut self, ui_state: &mut state::MissionControlState) -> bool {
        self.finish_worker_if_ready(ui_state)
    }

    fn reconcile_worker_outcome(
        &mut self,
        ui_state: &mut state::MissionControlState,
        worker: &WorkerState,
    ) {
        if !worker.outcome_reconciled
            && !worker.outcome.final_event_sent()
            && let Some(event) = worker.outcome.final_event()
        {
            apply_worker_final_event(ui_state, event);
        }
        ui_state.finish_assistant_streaming();
        ui_state.clear_running_prompt();
    }

    fn cancel_active_worker(
        &mut self,
        ui_state: &mut state::MissionControlState,
    ) -> Option<String> {
        let Some(worker) = self.worker.take() else {
            self.active_run = false;
            return None;
        };
        worker.cancel.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + CANCEL_JOIN_GRACE_PERIOD;
        while !worker.handle.is_finished() && Instant::now() < deadline {
            thread::sleep(CANCEL_JOIN_POLL_INTERVAL);
        }
        if worker.handle.is_finished() {
            self.reconcile_worker_outcome(ui_state, &worker);
            let _ = worker.handle.join();
            self.active_run = false;
            None
        } else {
            self.worker = Some(worker);
            self.active_run = false;
            Some(
                "cancellation requested; provider worker is still shutting down its current blocking call"
                    .to_string(),
            )
        }
    }

    fn cancel_running_prompt(&mut self, ui_state: &mut state::MissionControlState) {
        let prompt = ui_state.request_running_prompt_cancel().unwrap_or_default();
        let preview = crate::tui::transcript::sanitize_preview(&prompt);
        if let Some(status) = self.cancel_active_worker(ui_state) {
            ui_state.status = status;
        } else if preview.trim().is_empty() {
            ui_state.status = "prompt cancellation requested".to_string();
        } else {
            ui_state.status = format!("canceling: {preview}");
        }
    }

    #[cfg(test)]
    fn submit(
        &mut self,
        prompt: String,
        ui_state: &mut state::MissionControlState,
        receiver: &Receiver<TuiEvent>,
        terminal_area: ratatui::layout::Rect,
    ) -> bool {
        let mut pacer = VisualPacer::default();
        self.submit_with_pacer(prompt, ui_state, receiver, terminal_area, &mut pacer)
    }

    fn submit_with_pacer(
        &mut self,
        prompt: String,
        ui_state: &mut state::MissionControlState,
        receiver: &Receiver<TuiEvent>,
        terminal_area: ratatui::layout::Rect,
        pacer: &mut VisualPacer,
    ) -> bool {
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.handle.is_finished())
        {
            let drain_result = drain_tui_events_with_pacer(receiver, ui_state, pacer);
            self.handle_git_refresh_drain(ui_state, &drain_result);
            if drain_result.run_finished {
                self.join_completed_worker(ui_state);
            }
            if self
                .worker
                .as_ref()
                .is_some_and(|worker| worker.handle.is_finished())
            {
                self.finish_worker_if_ready(ui_state);
            }
        }

        let command = tui_submit_command(&prompt, &self.commands);
        if command.requires_idle() && (self.active_run || self.worker.is_some()) {
            if let Some(message) = command.active_run_error() {
                let _ = send_critical(&self.events, TuiEvent::Error(message.to_string()));
            }
            return false;
        }

        match command {
            TuiSubmitCommand::Help => {
                ui_state.show_help = true;
                ui_state.help_scroll = 0;
                ui_state.status = "showing help".to_string();
                return false;
            }
            TuiSubmitCommand::Login(Some(provider_id)) => {
                self.start_login(provider_id, ui_state);
                return false;
            }
            TuiSubmitCommand::Login(None) => {
                self.open_login_picker(ui_state, terminal_area);
                return false;
            }
            TuiSubmitCommand::Logout(Some(provider_id)) => {
                self.logout_provider(provider_id, ui_state);
                return false;
            }
            TuiSubmitCommand::Logout(None) => {
                self.open_logout_picker(ui_state, terminal_area);
                return false;
            }
            TuiSubmitCommand::Model(Some(model_id)) => {
                self.select_model(model_id, ui_state);
                return false;
            }
            TuiSubmitCommand::Model(None) => {
                self.open_model_picker(ui_state, terminal_area);
                return false;
            }
            TuiSubmitCommand::Skills => {
                self.open_skills_modal(ui_state, terminal_area);
                return false;
            }
            TuiSubmitCommand::Sessions(Some(_)) => {
                ui_state.status = "usage: /sessions".to_string();
                return false;
            }
            TuiSubmitCommand::Sessions(None) => {
                self.open_sessions_modal(ui_state, terminal_area);
                return false;
            }
            TuiSubmitCommand::SystemPrompt => {
                let mut run_config = self
                    .state
                    .config
                    .clone()
                    .unwrap_or_else(|| self.config.clone());
                run_config.model = Some(self.state.model.clone());
                let discovery = crate::subagents::profiles::discover_subagent_profiles(
                    &run_config.paths.subagents,
                );
                let agent = new_parent_agent_with_subagent_profiles(
                    run_config
                        .model
                        .clone()
                        .unwrap_or_else(|| crate::providers::DEFAULT_CODEX_MODEL.to_string()),
                    Some(&run_config.paths.prompts),
                    &self.instructions,
                    &self.skills,
                    &discovery,
                );
                match agent {
                    Ok(agent) => {
                        let agent = append_primary_agent_to_main_prompt(
                            agent,
                            ui_state.selected_primary_agent_profile().as_ref(),
                        );
                        ui_state.open_system_prompt_modal(agent.system_prompt().to_string());
                        ui_state.status = "showing current computed system prompt".to_string();
                    }
                    Err(error) => {
                        ui_state.open_system_prompt_modal(format!(
                            "Failed to compute system prompt: {error}"
                        ));
                        ui_state.status = "failed to compute system prompt".to_string();
                    }
                }
                return false;
            }
            TuiSubmitCommand::New => {
                pacer.flush_pending(ui_state);
                let _ = drain_stale_tui_events(receiver);
                pacer.clear();
                match execute_new_session_command(&mut self.state, ui_state) {
                    Ok(status) => {
                        ui_state.status = status;
                        self.refresh_git_pane(ui_state, git::GitRefreshReason::StatusOnly);
                    }
                    Err(error) => {
                        let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
                    }
                }
                return false;
            }
            TuiSubmitCommand::PruneSessions(arg) => {
                match execute_prune_sessions_command(&mut self.state, ui_state, arg) {
                    Ok(status) => ui_state.status = status,
                    Err(error) => ui_state.status = error.to_string(),
                }
                return false;
            }
            TuiSubmitCommand::Compact(arg) => {
                self.start_compaction(arg.map(str::to_string), ui_state);
                return false;
            }
            TuiSubmitCommand::Unsupported(command) => {
                let message = format!("unknown command: {command}");
                let _ = record_session_event(
                    self.state.current_session.as_ref(),
                    &self.state.cwd,
                    SessionEventKind::Diagnostic,
                    serde_json::json!({"level":"error", "message": message}),
                );
                let _ = send_critical(&self.events, TuiEvent::Error(message));
                return false;
            }
            TuiSubmitCommand::Quit => return false,
            TuiSubmitCommand::None => {}
        }

        match submit_decision(self.active_run, &prompt) {
            SubmitDecision::Accept => {}
            SubmitDecision::IgnoreEmpty => return false,
            SubmitDecision::RejectActive => {
                let _ = send_critical(
                    &self.events,
                    TuiEvent::Error("prompt already running; wait for completion".to_string()),
                );
                return false;
            }
        }
        if self.worker.is_some() {
            let _ = send_critical(
                &self.events,
                TuiEvent::Error("previous prompt worker still shutting down".to_string()),
            );
            return false;
        }
        let sender = self.events.clone();
        let activity_namespace = next_activity_namespace();
        let activity_sender: ActivitySender = Arc::new({
            let sender = sender.clone();
            let activity_namespace = activity_namespace.clone();
            move |event| {
                let event = events::namespace_activity_event(event, &activity_namespace);
                if let Err(error) = send_tui_event(&sender, TuiEvent::Activity(event)) {
                    let _ = sender.try_send(TuiEvent::Error(error.to_string()));
                }
            }
        });
        let mut run_config = self
            .state
            .config
            .clone()
            .unwrap_or_else(|| self.config.clone());
        run_config.model = Some(self.state.model.clone());
        run_config.thinking_level = ui_state.thinking_level;
        let is_bash_mode = crate::bash_mode::parse_bash_mode_prompt(&prompt).is_some();
        let auth_state = if is_bash_mode {
            self.state.auth_state.clone()
        } else {
            match crate::login::refreshed_auth_state(&run_config.paths, &self.state.auth_state) {
                Ok(auth_state) => auth_state,
                Err(error) => {
                    ui_state.provider_ready = false;
                    let message = codex_refresh_error_message(error);
                    let _ = send_critical(&sender, TuiEvent::Error(message));
                    return false;
                }
            }
        };
        if !is_bash_mode {
            if auth_state.is_ready() {
                self.state.auth_state = auth_state.clone();
                ui_state.provider_ready = true;
                run_config.auth = auth_state.credential().cloned();
            } else {
                ui_state.provider_ready = false;
            }
        }
        let session = self.state.current_session.clone();
        let cwd = self.state.cwd.clone();
        let instructions = self.instructions.clone();
        let skills = self.skills.clone();
        let selected_primary_agent = ui_state.selected_primary_agent_profile();
        if !is_bash_mode && !auth_state.is_ready() {
            let message = format!("provider not configured for '{}'", auth_state.provider());
            let _ = record_session_event(
                session.as_ref(),
                &cwd,
                SessionEventKind::Diagnostic,
                serde_json::json!({"level":"error", "message": message}),
            );
            let _ = send_critical(&sender, TuiEvent::Error(message));
            return false;
        }
        ui_state.start_running_prompt(prompt.clone());
        ui_state.status = if is_bash_mode {
            "bash-mode: running command…".to_string()
        } else {
            "running prompt…".to_string()
        };
        self.active_run = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let outcome = Arc::new(WorkerOutcomeState::default());
        let worker_cancel = Arc::clone(&cancel);
        let worker_outcome = Arc::clone(&outcome);
        let handle = thread::spawn(move || {
            if worker_cancel.load(Ordering::SeqCst) {
                send_completion(
                    &sender,
                    &worker_outcome,
                    Some(WorkerFinalEvent::RunCanceled {
                        prompt: prompt.clone(),
                    }),
                );
                return;
            }
            let mut sink =
                events::TuiOutputSink::new(sender.clone(), activity_sender, activity_namespace);
            let title_sender = sender.clone();
            let title_notifier: crate::sessions::titles::SessionTitleNotifier =
                Arc::new(move |update| {
                    let _ = send_critical(
                        &title_sender,
                        TuiEvent::SessionTitleUpdated {
                            session_id: update.session_id,
                            title: update.title,
                        },
                    );
                });
            let result = if is_bash_mode {
                run_bash_mode_once(
                    &run_config,
                    &skills,
                    ProviderRunOptions {
                        settings: None,
                        prompt: &prompt,
                        session: session.as_ref(),
                        cwd: &cwd,
                        output_sink: Some(&mut sink),
                        selected_primary_agent: None,
                        cancellation: Some(Arc::clone(&worker_cancel)),
                        session_title_notifier: None,
                        invocation_mode: crate::output::InvocationMode::MissionControl,
                    },
                )
            } else {
                run_provider_once_streaming(
                    &run_config,
                    &instructions,
                    &skills,
                    ProviderRunOptions {
                        settings: None,
                        prompt: &prompt,
                        session: session.as_ref(),
                        cwd: &cwd,
                        output_sink: Some(&mut sink),
                        selected_primary_agent,
                        cancellation: Some(Arc::clone(&worker_cancel)),
                        session_title_notifier: Some(title_notifier),
                        invocation_mode: crate::output::InvocationMode::MissionControl,
                    },
                )
            };
            if worker_cancel.load(Ordering::SeqCst) {
                send_completion(
                    &sender,
                    &worker_outcome,
                    Some(WorkerFinalEvent::RunCanceled {
                        prompt: prompt.clone(),
                    }),
                );
                return;
            }
            match result {
                Ok(_) => {
                    send_completion(&sender, &worker_outcome, Some(WorkerFinalEvent::Done));
                }
                Err(error) if crate::agent::is_run_canceled(&error) => {
                    send_completion(
                        &sender,
                        &worker_outcome,
                        Some(WorkerFinalEvent::RunCanceled {
                            prompt: prompt.clone(),
                        }),
                    );
                }
                Err(error) => {
                    if !is_bash_mode {
                        let _ = record_session_event(
                            session.as_ref(),
                            &cwd,
                            SessionEventKind::Diagnostic,
                            serde_json::json!({"level":"error", "message": error.to_string()}),
                        );
                    }
                    send_completion(
                        &sender,
                        &worker_outcome,
                        Some(WorkerFinalEvent::Error(error.to_string())),
                    );
                }
            }
        });
        self.worker = Some(WorkerState {
            handle,
            cancel,
            login_manual: None,
            outcome,
            outcome_reconciled: false,
        });
        true
    }

    fn start_compaction(
        &mut self,
        custom_instructions: Option<String>,
        ui_state: &mut state::MissionControlState,
    ) {
        let Some(session) = self.state.current_session.clone() else {
            let message =
                "/compact requires an active persisted session; start without --no-session or run /new"
                    .to_string();
            let _ = send_critical(&self.events, TuiEvent::Error(message));
            return;
        };
        let mut active_config = self
            .state
            .config
            .clone()
            .unwrap_or_else(|| self.config.clone());
        active_config.model = Some(self.state.model.clone());
        let settings = match crate::config::read_settings(&active_config.paths) {
            Ok(settings) => settings,
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
                return;
            }
        };
        let refreshed_auth =
            match crate::compaction::refresh_active_auth_for_compaction_if_inherited(
                &mut active_config,
                &settings,
                &self.state.auth_state,
            ) {
                Ok(auth_state) => auth_state,
                Err(error) => {
                    let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
                    return;
                }
            };
        if let Some(auth_state) = refreshed_auth {
            self.state.auth_state = auth_state;
        }
        if let Some(config) = &mut self.state.config {
            config.auth = active_config.auth.clone();
            config.model = active_config.model.clone();
        }
        self.config.auth = active_config.auth.clone();
        self.config.model = active_config.model.clone();
        ui_state.provider_ready = self.state.auth_state.is_ready();
        ui_state.status = "compacting session…".to_string();
        self.active_run = true;
        let cwd = self.state.cwd.clone();
        let sender = self.events.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let outcome = Arc::new(WorkerOutcomeState::default());
        let worker_cancel = Arc::clone(&cancel);
        let worker_outcome = Arc::clone(&outcome);
        let handle = thread::spawn(move || {
            if worker_cancel.load(Ordering::SeqCst) {
                send_completion(
                    &sender,
                    &worker_outcome,
                    Some(WorkerFinalEvent::CompactionFinished {
                        result: Err("compaction canceled; no checkpoint was written".to_string()),
                    }),
                );
                return;
            }
            let result = crate::compaction::compact_session(crate::compaction::CompactSessionJob {
                active_config,
                settings,
                session: session.clone(),
                cwd: cwd.clone(),
                cancellation: crate::agent::cancellation::AgentCancellation::new(worker_cancel),
                custom_instructions,
            })
            .map_err(|error| error.to_string());
            if let Err(error) = &result {
                let _ = record_session_event(
                    Some(&session),
                    &cwd,
                    SessionEventKind::Diagnostic,
                    serde_json::json!({"level":"error", "message": error}),
                );
            }
            send_completion(
                &sender,
                &worker_outcome,
                Some(WorkerFinalEvent::CompactionFinished { result }),
            );
        });
        self.worker = Some(WorkerState {
            handle,
            cancel,
            login_manual: None,
            outcome,
            outcome_reconciled: false,
        });
    }

    fn open_login_picker(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        let mut auth_error = None;
        let entries = crate::login::providers()
            .into_iter()
            .map(|provider| {
                let status = if provider.id == crate::login::CUSTOM_PROVIDER_LOGIN_ID {
                    "configure with prompts".to_string()
                } else {
                    match crate::login::provider_status(&self.config.paths, provider.id) {
                        Ok(status) => status.label().to_string(),
                        Err(error) => {
                            auth_error.get_or_insert_with(|| error.to_string());
                            "auth store error".to_string()
                        }
                    }
                };
                state::LoginProviderEntry {
                    id: provider.id.to_string(),
                    label: provider.label.to_string(),
                    description: provider.description.to_string(),
                    status,
                }
            })
            .collect();
        ui_state.open_login_picker(
            entries,
            None,
            auth_picker_visible_rows(terminal_area, false),
        );
        ui_state.status = auth_error
            .map(|error| format!("login auth store error: {error}"))
            .unwrap_or_else(|| "select login provider".to_string());
    }

    fn open_logout_picker(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        let entries_result: anyhow::Result<Vec<_>> = crate::login::providers()
            .into_iter()
            .map(|provider| {
                Ok(state::LoginProviderEntry {
                    id: provider.id.to_string(),
                    label: provider.label.to_string(),
                    description: provider.description.to_string(),
                    status: crate::login::logout_provider_status(&self.config.paths, provider.id)?
                        .label()
                        .to_string(),
                })
            })
            .collect();
        match entries_result {
            Ok(mut entries) => {
                if let Ok(settings) = crate::config::read_settings(&self.config.paths) {
                    entries.extend(settings.custom_providers.into_iter().map(|(id, provider)| {
                        state::LoginProviderEntry {
                            id,
                            label: provider.label,
                            description: "custom provider metadata".to_string(),
                            status: "configured".to_string(),
                        }
                    }));
                }
                ui_state.open_logout_picker(
                    entries,
                    None,
                    auth_picker_visible_rows(terminal_area, false),
                );
                ui_state.status = "select logout provider".to_string();
            }
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
            }
        }
    }

    fn logout_provider(&mut self, provider_id: &str, ui_state: &mut state::MissionControlState) {
        if self.active_run || self.worker.is_some() {
            let _ = send_critical(
                &self.events,
                TuiEvent::Error("cannot logout while a prompt is running".to_string()),
            );
            return;
        }
        if let Ok(settings) = crate::config::read_settings(&self.config.paths)
            && let Some(provider) = settings.custom_providers.get(provider_id)
        {
            ui_state.open_logout_confirmation(provider_id.to_string(), provider.label.clone());
            ui_state.status = format!("confirm removal for custom provider {provider_id}");
            return;
        }
        let provider = match crate::login::validate_logout_provider(provider_id) {
            Ok(provider) => provider,
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
                return;
            }
        };
        match crate::login::logout_provider_status(&self.config.paths, provider.id) {
            Ok(crate::login::LogoutProviderStatus::Missing) => {
                ui_state.status = format!(
                    "{} ({}) is not configured; credentials unchanged",
                    provider.label, provider.id
                );
            }
            Ok(_) => {
                ui_state
                    .open_logout_confirmation(provider.id.to_string(), provider.label.to_string());
                ui_state.status =
                    format!("confirm logout for {} ({})", provider.label, provider.id);
            }
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
            }
        }
    }

    fn remove_logout_provider(
        &mut self,
        provider_id: &str,
        ui_state: &mut state::MissionControlState,
    ) {
        match crate::commands::runtime::remove_logout_target_lenient_custom_lookup(
            &self.config.paths,
            provider_id,
        ) {
            Ok(removal) => {
                if removal.removed() {
                    crate::commands::runtime::clear_runtime_auth_for_provider(
                        &mut self.state,
                        removal.provider_id(),
                    );
                    if let Some(config) = &mut self.state.config {
                        crate::commands::runtime::sync_effective_config_after_logout(
                            config, &removal,
                        );
                    }
                    crate::commands::runtime::sync_effective_config_after_logout(
                        &mut self.config,
                        &removal,
                    );
                    ui_state.provider_ready = self.state.auth_state.is_ready();
                }
                ui_state.status = removal.message();
            }
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
            }
        }
    }

    fn start_login(&mut self, provider_id: &str, ui_state: &mut state::MissionControlState) {
        if provider_id == crate::login::CUSTOM_PROVIDER_LOGIN_ID || provider_id == "custom" {
            if self.active_run || self.worker.is_some() {
                let _ = send_critical(
                    &self.events,
                    TuiEvent::Error("cannot start login while a prompt is running".to_string()),
                );
                return;
            }
            ui_state.start_custom_provider_setup();
            ui_state.status = "custom provider setup: enter provider label".to_string();
            return;
        }
        if provider_id != crate::providers::OPENAI_CODEX_PROVIDER {
            let message = format!(
                "unsupported login provider '{provider_id}'; supported providers: openai-codex, custom-provider"
            );
            let _ = send_critical(&self.events, TuiEvent::Error(message));
            return;
        }
        if self.active_run || self.worker.is_some() {
            let _ = send_critical(
                &self.events,
                TuiEvent::Error("cannot start login while a prompt is running".to_string()),
            );
            return;
        }
        ui_state.status = "starting OpenAI Codex login…".to_string();
        ui_state.start_active_login(provider_id.to_string());
        let paths = self.config.paths.clone();
        let sender = self.events.clone();
        self.active_run = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let outcome = Arc::new(WorkerOutcomeState::default());
        let worker_cancel = Arc::clone(&cancel);
        let worker_outcome = Arc::clone(&outcome);
        let (manual_tx, manual_rx) = mpsc::channel();
        let progress_sender = sender.clone();
        let handle = thread::spawn(move || {
            if worker_cancel.load(Ordering::SeqCst) {
                send_completion(&sender, &worker_outcome, None);
                return;
            }
            let result = crate::login::login_openai_codex_with_controls(
                &paths,
                Arc::clone(&worker_cancel),
                Some(manual_rx),
                move |instructions| {
                    let _ =
                        send_critical(&progress_sender, TuiEvent::LoginInstructions(instructions));
                },
            )
            .map(|result| result.message);
            let event = WorkerFinalEvent::LoginFinished {
                provider_id: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
                result: result.map_err(|error| error.to_string()),
            };
            send_completion(&sender, &worker_outcome, Some(event));
        });
        self.worker = Some(WorkerState {
            handle,
            cancel,
            login_manual: Some(manual_tx),
            outcome,
            outcome_reconciled: false,
        });
    }

    fn submit_custom_provider_setup_step(&mut self, ui_state: &mut state::MissionControlState) {
        let Some(setup) = ui_state.modals.custom_provider_setup.clone() else {
            ui_state.status = "no custom provider setup is active".to_string();
            return;
        };
        match setup.step {
            state::CustomProviderSetupStep::Label => {
                match crate::config::derive_custom_provider_id(&setup.label) {
                    Ok(provider_id) => {
                        if let Some(active) = &mut ui_state.modals.custom_provider_setup {
                            active.provider_id = Some(provider_id.clone());
                            active.step = state::CustomProviderSetupStep::BaseUrl;
                            active.error = None;
                        }
                        ui_state.status =
                            format!("custom provider id will be '{provider_id}'; enter base URL");
                    }
                    Err(error) => {
                        ui_state.set_custom_provider_setup_error(error.to_string());
                        ui_state.status = error.to_string();
                    }
                }
            }
            state::CustomProviderSetupStep::BaseUrl => {
                match crate::config::normalize_custom_provider_base_url(&setup.base_url) {
                    Ok(base_url) => {
                        if let Some(active) = &mut ui_state.modals.custom_provider_setup {
                            active.base_url = base_url;
                            active.step = state::CustomProviderSetupStep::ApiKeyEnvVar;
                            active.error = None;
                        }
                        ui_state.status =
                            "enter API key env var, or leave blank for no auth".to_string();
                    }
                    Err(error) => {
                        ui_state.set_custom_provider_setup_error(error.to_string());
                        ui_state.status = error.to_string();
                    }
                }
            }
            state::CustomProviderSetupStep::ApiKeyEnvVar => {
                let provider_id = match setup
                    .provider_id
                    .or_else(|| crate::config::derive_custom_provider_id(&setup.label).ok())
                {
                    Some(provider_id) => provider_id,
                    None => {
                        ui_state.set_custom_provider_setup_error(
                            "provider label does not derive a valid id".to_string(),
                        );
                        return;
                    }
                };
                let api_key_env_var =
                    match crate::config::validate_optional_env_var_name(&setup.api_key_env_var) {
                        Ok(value) => value,
                        Err(error) => {
                            ui_state.set_custom_provider_setup_error(error.to_string());
                            ui_state.status = error.to_string();
                            return;
                        }
                    };
                if let Ok(settings) = crate::config::read_settings(&self.config.paths)
                    && let Some(existing) = settings.custom_providers.get(&provider_id)
                {
                    ui_state.open_custom_provider_replacement_confirmation(
                        provider_id.clone(),
                        existing.label.clone(),
                        setup.label.trim().to_string(),
                        setup.base_url,
                        api_key_env_var,
                    );
                    ui_state.status = format!(
                        "custom provider '{provider_id}' already exists; press [Enter] to replace or [Esc] to cancel"
                    );
                    return;
                }
                self.configure_custom_provider_from_parts(
                    &provider_id,
                    &setup.label,
                    &setup.base_url,
                    setup.api_key_env_var.as_str(),
                    ui_state,
                );
            }
        }
    }

    fn submit_login_fallback(&mut self, input: String, ui_state: &mut state::MissionControlState) {
        let Some(worker) = &self.worker else {
            ui_state.clear_active_login();
            ui_state.status = "no active login to receive fallback input".to_string();
            return;
        };
        if let Some(sender) = &worker.login_manual {
            if sender.send(input).is_ok() {
                ui_state.status = "manual OAuth redirect submitted; exchanging token…".to_string();
            } else {
                ui_state.status = "login worker is no longer accepting fallback input".to_string();
            }
        } else {
            ui_state.status = "active worker is not a login flow".to_string();
        }
    }

    fn confirm_custom_provider_replacement(&mut self, ui_state: &mut state::MissionControlState) {
        let Some(confirmation) = ui_state
            .modals
            .custom_provider_replacement_confirmation
            .clone()
        else {
            ui_state.status = "no custom provider replacement pending".to_string();
            return;
        };
        self.configure_custom_provider_from_parts(
            &confirmation.provider_id,
            &confirmation.label,
            &confirmation.base_url,
            confirmation.api_key_env_var.as_deref().unwrap_or(""),
            ui_state,
        );
    }

    fn configure_custom_provider_from_parts(
        &mut self,
        provider_id: &str,
        label: &str,
        base_url: &str,
        api_key_env_var: &str,
        ui_state: &mut state::MissionControlState,
    ) {
        match crate::login::configure_custom_provider(
            &self.config.paths,
            provider_id,
            label,
            base_url,
            api_key_env_var,
        ) {
            Ok(result) => {
                if let Ok(settings) = crate::config::read_settings(&self.config.paths) {
                    self.config.custom_providers = settings.custom_providers.clone();
                    if let Some(config) = &mut self.state.config {
                        config.custom_providers = settings.custom_providers;
                    }
                }
                ui_state.clear_active_login();
                ui_state.clear_custom_provider_setup();
                ui_state.close_custom_provider_replacement_confirmation();
                ui_state.status = result.message;
            }
            Err(error) => {
                ui_state.status = error.to_string();
            }
        }
    }

    fn select_model(&mut self, model_id: &str, ui_state: &mut state::MissionControlState) {
        match crate::commands::runtime::switch_model_selection(
            &self.config.paths,
            &self.state.auth_state,
            model_id,
        ) {
            Ok(selection) => {
                let provider = selection.provider;
                let model = selection.model;
                let notice = selection.notice;
                self.state.model = model.clone();
                if let Ok(refreshed) = crate::config::load_effective_provider_selection(
                    self.config.paths.clone(),
                    &provider,
                    &model,
                ) {
                    self.state.auth_state = refreshed.auth_state();
                    self.state.config = Some(refreshed.clone());
                    self.config.provider = refreshed.provider.clone();
                    self.config.model = refreshed.model.clone();
                    self.config.auth = refreshed.auth.clone();
                    self.config.api_key = refreshed.api_key.clone();
                    self.config.custom_providers = refreshed.custom_providers.clone();
                    self.config.thinking_level = refreshed.thinking_level;
                }
                ui_state.provider = provider.clone();
                ui_state.provider_ready = self.state.auth_state.is_ready();
                ui_state.model = model.clone();
                ui_state.supports_reasoning_effort =
                    cached_reasoning_support_for_model(&self.config.paths, &provider, &model);
                ui_state.refresh_thinking_levels(self.config.thinking_level);
                let context_window = crate::model_catalog::cached_model_context_window(
                    &self.config.paths,
                    &provider,
                    &model,
                )
                .unwrap_or_else(|| {
                    crate::config::load_context_budget(&self.config)
                        .map(|budget| budget.max_tokens)
                        .unwrap_or_else(|_| crate::context::ContextBudget::default().max_tokens)
                });
                ui_state.update_context_window(context_window);
                ui_state.status = format!("model switched to {provider}/{model}");
                if let Some(notice) = notice {
                    ui_state.status.push_str(&format!(" ({notice})"));
                }
            }
            Err(error) => {
                let message = error.to_string();
                let _ = record_session_event(
                    self.state.current_session.as_ref(),
                    &self.state.cwd,
                    SessionEventKind::Diagnostic,
                    serde_json::json!({"level":"error", "message": message}),
                );
                let _ = send_critical(&self.events, TuiEvent::Error(message));
            }
        }
    }

    fn open_model_picker(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        ui_state.status = "loading model catalogs…".to_string();
        self.model_catalog_loading = true;
        self.next_model_catalog_request_id += 1;
        let request_id = self.next_model_catalog_request_id;
        ui_state.pending_model_catalog_request_id = Some(request_id);
        let paths = self.config.paths.clone();
        let sender = self.events.clone();
        thread::spawn(move || {
            let agg = crate::model_catalog::load_aggregated_catalog(
                &paths,
                crate::model_catalog::CachePreference::AllowStale,
            );
            let notice = if agg.notices.is_empty() {
                None
            } else {
                Some(agg.notices.join("; "))
            };
            let visible_rows = model_picker_visible_rows(terminal_area, notice.is_some());
            let result = Ok(crate::model_catalog::CatalogForUi {
                entries: agg.entries,
                stale: agg.stale,
                notice,
            });
            let _ = send_critical(
                &sender,
                TuiEvent::ModelCatalog {
                    request_id,
                    result,
                    visible_rows,
                },
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_area() -> ratatui::layout::Rect {
        ratatui::layout::Rect::new(0, 0, 100, 30)
    }

    fn tool_call(name: &str) -> crate::providers::ToolCall {
        crate::providers::ToolCall {
            id: format!("call-{name}"),
            name: name.to_string(),
            arguments: serde_json::json!({}),
        }
    }

    fn tool_result(name: &str, success: bool) -> crate::tools::ToolResult {
        crate::tools::ToolResult {
            tool_name: name.to_string(),
            success,
            content: String::new(),
            metadata: serde_json::json!({}),
            display: crate::tools::ToolResultDisplay::default(),
        }
    }

    fn tool_summary(name: &str, success: bool) -> crate::output::ToolDisplaySummary {
        crate::output::ToolDisplaySummary {
            tool_name: name.to_string(),
            status: if success {
                crate::output::ToolStatus::Success
            } else {
                crate::output::ToolStatus::Failure
            },
            unicode_mark: if success { "✓" } else { "✗" },
            ascii_mark: if success { "ok" } else { "err" },
            label: name.to_string(),
            metadata: Vec::new(),
        }
    }

    fn changed_file(path: &str) -> state::GitChangedFile {
        state::GitChangedFile {
            status: "M".to_string(),
            path: path.to_string(),
            staged: false,
            unstaged: true,
            untracked: false,
        }
    }

    #[test]
    fn git_refresh_result_updates_pane() {
        let mut state = state::MissionControlState {
            pending_git_refresh_request_id: Some(7),
            ..Default::default()
        };
        apply_control_event_to_state(
            &mut state,
            TuiEvent::GitRefresh {
                request_id: 7,
                reason: git::GitRefreshReason::StatusAndSelectedDiff,
                status: Some(git::GitStatusUpdate {
                    status: state::GitPaneStatus::Ready,
                    rows: vec![changed_file("src/lib.rs")],
                }),
                diff: Some("diff --git a/src/lib.rs b/src/lib.rs".to_string()),
            },
            &mut DrainResult::default(),
        );

        assert_eq!(state.pending_git_refresh_request_id, None);
        assert_eq!(state.git_changed_count(), 1);
        assert!(state.git_pane.diff_text.contains("diff --git"));
    }

    #[test]
    fn stale_git_refresh_result_is_ignored() {
        let mut state = state::MissionControlState {
            pending_git_refresh_request_id: Some(8),
            ..Default::default()
        };
        apply_control_event_to_state(
            &mut state,
            TuiEvent::GitRefresh {
                request_id: 7,
                reason: git::GitRefreshReason::StatusOnly,
                status: Some(git::GitStatusUpdate {
                    status: state::GitPaneStatus::Ready,
                    rows: vec![changed_file("stale.rs")],
                }),
                diff: None,
            },
            &mut DrainResult::default(),
        );

        assert_eq!(state.pending_git_refresh_request_id, Some(8));
        assert_eq!(state.git_changed_count(), 0);
    }

    #[test]
    fn git_refresh_requests_are_coalesced() {
        let mut coordinator = GitRefreshCoordinator::default();
        let selected = changed_file("src/lib.rs");

        let first = coordinator.request(git::GitRefreshReason::StatusOnly, None);
        let second = coordinator.request(
            git::GitRefreshReason::SelectedDiffOnly,
            Some(selected.clone()),
        );
        let third = coordinator.request(git::GitRefreshReason::StatusAndSelectedDiff, None);

        assert!(matches!(first, GitRefreshRequestAction::Start(_)));
        assert!(matches!(second, GitRefreshRequestAction::Queued(_)));
        assert!(matches!(third, GitRefreshRequestAction::Queued(_)));
        assert!(coordinator.active.is_some());
        let queued = coordinator.queued.as_ref().unwrap();
        assert_eq!(queued.request_id, 3);
        assert_eq!(queued.reason, git::GitRefreshReason::StatusAndSelectedDiff);
        assert_eq!(queued.selected, Some(selected));

        let next = coordinator.complete(1).unwrap();
        assert_eq!(next.request_id, 3);
        assert_eq!(next.reason, git::GitRefreshReason::StatusAndSelectedDiff);
        assert_eq!(
            coordinator
                .active
                .as_ref()
                .map(|request| request.request_id),
            Some(3)
        );
        assert!(coordinator.queued.is_none());
    }

    #[test]
    fn git_refresh_duplicate_covered_by_active_request_is_dropped() {
        let mut coordinator = GitRefreshCoordinator::default();
        let selected = changed_file("src/lib.rs");

        let first = coordinator.request(
            git::GitRefreshReason::StatusAndSelectedDiff,
            Some(selected.clone()),
        );
        let duplicate_status = coordinator.request(git::GitRefreshReason::StatusOnly, None);
        let duplicate_diff = coordinator.request(
            git::GitRefreshReason::SelectedDiffOnly,
            Some(selected.clone()),
        );

        assert!(matches!(first, GitRefreshRequestAction::Start(_)));
        assert_eq!(duplicate_status, GitRefreshRequestAction::AlreadyCovered);
        assert_eq!(duplicate_diff, GitRefreshRequestAction::AlreadyCovered);
        assert_eq!(coordinator.next_request_id, 1);
        assert!(coordinator.queued.is_none());
    }

    #[test]
    fn git_refresh_stronger_request_queues_one_follow_up() {
        let mut coordinator = GitRefreshCoordinator::default();
        let selected = changed_file("src/lib.rs");

        coordinator.request(git::GitRefreshReason::StatusOnly, None);
        let action = coordinator.request(
            git::GitRefreshReason::SelectedDiffOnly,
            Some(selected.clone()),
        );

        assert!(matches!(action, GitRefreshRequestAction::Queued(_)));
        let queued = coordinator.queued.as_ref().unwrap();
        assert_eq!(queued.reason, git::GitRefreshReason::StatusAndSelectedDiff);
        assert_eq!(queued.selected, Some(selected));
    }

    #[test]
    fn git_refresh_status_request_after_active_selected_diff_queues_combined_follow_up() {
        let mut coordinator = GitRefreshCoordinator::default();
        let selected = changed_file("src/lib.rs");

        coordinator.request(
            git::GitRefreshReason::SelectedDiffOnly,
            Some(selected.clone()),
        );
        let action = coordinator.request(git::GitRefreshReason::StatusOnly, None);

        assert!(matches!(action, GitRefreshRequestAction::Queued(_)));
        let queued = coordinator.queued.as_ref().unwrap();
        assert_eq!(queued.reason, git::GitRefreshReason::StatusAndSelectedDiff);
        assert_eq!(queued.selected, Some(selected));
    }

    #[test]
    fn git_refresh_multiple_queued_requests_merge_to_strongest_reason() {
        let mut coordinator = GitRefreshCoordinator::default();
        let selected = changed_file("src/lib.rs");

        coordinator.request(
            git::GitRefreshReason::SelectedDiffOnly,
            Some(changed_file("src/active.rs")),
        );
        coordinator.request(git::GitRefreshReason::StatusOnly, None);
        coordinator.request(
            git::GitRefreshReason::SelectedDiffOnly,
            Some(selected.clone()),
        );

        let queued = coordinator.queued.as_ref().unwrap();
        assert_eq!(queued.reason, git::GitRefreshReason::StatusAndSelectedDiff);
        assert_eq!(queued.selected, Some(selected));
        assert_eq!(coordinator.next_request_id, 3);
    }

    #[test]
    fn git_refresh_selected_file_mismatch_is_not_covered() {
        let mut coordinator = GitRefreshCoordinator::default();

        coordinator.request(
            git::GitRefreshReason::StatusAndSelectedDiff,
            Some(changed_file("src/lib.rs")),
        );
        let action = coordinator.request(
            git::GitRefreshReason::SelectedDiffOnly,
            Some(changed_file("src/main.rs")),
        );

        assert!(matches!(action, GitRefreshRequestAction::Queued(_)));
        assert_eq!(coordinator.next_request_id, 2);
        assert_eq!(
            coordinator
                .queued
                .as_ref()
                .map(|request| request.selected.clone()),
            Some(Some(changed_file("src/main.rs")))
        );
    }

    #[test]
    fn git_refresh_completion_starts_queued_request_by_active_id() {
        let mut coordinator = GitRefreshCoordinator::default();

        coordinator.request(git::GitRefreshReason::StatusOnly, None);
        coordinator.request(git::GitRefreshReason::StatusAndSelectedDiff, None);

        assert!(coordinator.complete(99).is_none());
        assert_eq!(
            coordinator
                .active
                .as_ref()
                .map(|request| request.request_id),
            Some(1)
        );
        assert!(coordinator.queued.is_some());

        let next = coordinator.complete(1).unwrap();
        assert_eq!(next.request_id, 2);
        assert_eq!(
            coordinator
                .active
                .as_ref()
                .map(|request| request.request_id),
            Some(2)
        );
        assert!(coordinator.queued.is_none());
    }

    #[test]
    fn same_drain_git_completion_is_applied_before_new_refresh_trigger() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();

        let active = app
            .git_refresh
            .request(git::GitRefreshReason::StatusOnly, None);
        assert!(matches!(active, GitRefreshRequestAction::Start(_)));

        let changed = app.handle_git_refresh_drain(
            &mut ui_state,
            &DrainResult {
                git_refresh_finished: vec![1],
                git_refresh: Some(git::GitRefreshReason::StatusOnly),
                ..Default::default()
            },
        );

        assert!(changed);
        assert_eq!(ui_state.pending_git_refresh_request_id, Some(2));
        assert_eq!(
            app.git_refresh
                .active
                .as_ref()
                .map(|request| request.request_id),
            Some(2)
        );
        assert!(app.git_refresh.queued.is_none());
    }

    #[test]
    fn git_refresh_completion_is_reported_for_stale_results() {
        let mut state = state::MissionControlState {
            pending_git_refresh_request_id: Some(8),
            ..Default::default()
        };
        let mut result = DrainResult::default();
        apply_control_event_to_state(
            &mut state,
            TuiEvent::GitRefresh {
                request_id: 7,
                reason: git::GitRefreshReason::StatusOnly,
                status: None,
                diff: None,
            },
            &mut result,
        );

        assert_eq!(result.git_refresh_finished, vec![7]);
        assert_eq!(state.pending_git_refresh_request_id, Some(8));
    }

    #[test]
    fn multiple_git_refresh_completions_are_reported_in_drain_order() {
        let (sender, receiver) = bounded::<TuiEvent>(2);
        sender
            .send(TuiEvent::GitRefresh {
                request_id: 3,
                reason: git::GitRefreshReason::StatusOnly,
                status: None,
                diff: None,
            })
            .unwrap();
        sender
            .send(TuiEvent::GitRefresh {
                request_id: 4,
                reason: git::GitRefreshReason::StatusOnly,
                status: None,
                diff: None,
            })
            .unwrap();
        let mut state = state::MissionControlState::default();

        let result = drain_tui_events(&receiver, &mut state);

        assert_eq!(result.git_refresh_finished, vec![3, 4]);
    }

    fn send_tool_result(sender: &Sender<TuiEvent>, name: &str, success: bool) {
        sender
            .send(TuiEvent::Output(OutputEvent::ToolResult {
                call: Box::new(tool_call(name)),
                result: Box::new(tool_result(name, success)),
                summary: Box::new(tool_summary(name, success)),
            }))
            .unwrap();
    }

    #[test]
    fn successful_write_tool_result_requests_git_refresh() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        send_tool_result(&sender, "write", true);
        let mut state = state::MissionControlState::default();

        let result = drain_tui_events(&receiver, &mut state);

        assert_eq!(result.git_refresh, Some(git::GitRefreshReason::StatusOnly));
    }

    #[test]
    fn failed_bash_tool_result_requests_git_refresh() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        send_tool_result(&sender, "bash", false);
        let mut state = state::MissionControlState::default();

        let result = drain_tui_events(&receiver, &mut state);

        assert_eq!(result.git_refresh, Some(git::GitRefreshReason::StatusOnly));
    }

    #[test]
    fn active_git_tab_tool_result_requests_status_and_selected_diff() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        send_tool_result(&sender, "edit", true);
        let mut state = state::MissionControlState::default();
        state.set_right_column_tab(state::RightColumnTab::Git);

        let result = drain_tui_events(&receiver, &mut state);

        assert_eq!(
            result.git_refresh,
            Some(git::GitRefreshReason::StatusAndSelectedDiff)
        );
    }

    #[test]
    fn parallel_subagents_tool_result_requests_git_refresh_while_off_git_tab() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        send_tool_result(&sender, "parallel_subagents", true);
        let mut state = state::MissionControlState::default();

        let result = drain_tui_events(&receiver, &mut state);

        assert_eq!(result.git_refresh, Some(git::GitRefreshReason::StatusOnly));
    }

    #[test]
    fn parallel_subagents_tool_result_requests_status_and_diff_while_git_tab_active() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        send_tool_result(&sender, "parallel_subagents", true);
        let mut state = state::MissionControlState::default();
        state.set_right_column_tab(state::RightColumnTab::Git);

        let result = drain_tui_events(&receiver, &mut state);

        assert_eq!(
            result.git_refresh,
            Some(git::GitRefreshReason::StatusAndSelectedDiff)
        );
    }

    #[test]
    fn run_finished_requests_git_refresh_while_off_git_tab() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        sender.send(TuiEvent::RunFinished).unwrap();
        let mut state = state::MissionControlState::default();

        let result = drain_tui_events(&receiver, &mut state);

        assert!(result.run_finished);
        assert_eq!(result.git_refresh, Some(git::GitRefreshReason::StatusOnly));
    }

    #[test]
    fn run_finished_requests_status_and_diff_while_git_tab_active() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        sender.send(TuiEvent::RunFinished).unwrap();
        let mut state = state::MissionControlState::default();
        state.set_right_column_tab(state::RightColumnTab::Git);

        let result = drain_tui_events(&receiver, &mut state);

        assert!(result.run_finished);
        assert_eq!(
            result.git_refresh,
            Some(git::GitRefreshReason::StatusAndSelectedDiff)
        );
    }

    #[test]
    fn git_refresh_ignores_read_only_and_failed_file_tool_results() {
        for (name, success) in [("read", true), ("write", false), ("edit", false)] {
            let (sender, receiver) = bounded::<TuiEvent>(1);
            send_tool_result(&sender, name, success);
            let mut state = state::MissionControlState::default();

            let result = drain_tui_events(&receiver, &mut state);

            assert_eq!(result.git_refresh, None, "{name} success={success}");
        }
    }

    #[test]
    fn shell_tool_result_requests_git_refresh_even_when_failed() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        send_tool_result(&sender, "shell", false);
        let mut state = state::MissionControlState::default();

        let result = drain_tui_events(&receiver, &mut state);

        assert_eq!(result.git_refresh, Some(git::GitRefreshReason::StatusOnly));
    }

    #[test]
    fn git_refresh_strongest_request_wins() {
        let mut result = DrainResult {
            git_refresh: Some(git::GitRefreshReason::StatusOnly),
            ..Default::default()
        };
        result.merge(DrainResult {
            git_refresh: Some(git::GitRefreshReason::StatusAndSelectedDiff),
            ..Default::default()
        });

        assert_eq!(
            result.git_refresh,
            Some(git::GitRefreshReason::StatusAndSelectedDiff)
        );
    }

    #[test]
    fn git_refresh_signal_is_consumed_by_secondary_submit_drain() {
        let temp = tempfile::TempDir::new().unwrap();
        let init = std::process::Command::new("git")
            .arg("init")
            .current_dir(temp.path())
            .output()
            .unwrap();
        assert!(
            init.status.success(),
            "{}",
            String::from_utf8_lossy(&init.stderr)
        );
        std::fs::write(temp.path().join("changed.txt"), "changed").unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        send_tool_result(&sender, "write", true);
        let mut app = test_app(&temp, sender);
        let handle = std::thread::spawn(|| {});
        while !handle.is_finished() {
            std::thread::sleep(Duration::from_millis(1));
        }
        app.worker = Some(WorkerState {
            handle,
            cancel: Arc::new(AtomicBool::new(false)),
            login_manual: None,
            outcome: Arc::new(WorkerOutcomeState::default()),
            outcome_reconciled: false,
        });
        let mut ui_state = state::MissionControlState::default();
        let mut pacer = VisualPacer::default();

        app.submit_with_pacer(
            "/help".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
            &mut pacer,
        );

        assert!(matches!(
            ui_state.git_pane.status,
            state::GitPaneStatus::Message(ref message) if message.contains("Loading Git status")
        ));
        let deadline = Instant::now() + Duration::from_secs(2);
        while ui_state.pending_git_refresh_request_id.is_some() && Instant::now() < deadline {
            let result = drain_tui_events(&receiver, &mut ui_state);
            if result.changed {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        assert!(
            ui_state
                .git_pane
                .rows
                .iter()
                .any(|row| row.path == "changed.txt"),
            "rows: {:?}",
            ui_state.git_pane.rows
        );
    }

    #[test]
    fn thinking_summary_flushes_pending_assistant_delta_before_transcript_insert() {
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut ui_state = state::MissionControlState::default();
        sender
            .send(TuiEvent::Output(OutputEvent::AssistantDelta {
                text: "partial".to_string(),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Output(OutputEvent::ThinkingSummaryComplete {
                text: "provider summary".to_string(),
            }))
            .unwrap();

        drain_tui_events(&receiver, &mut ui_state);

        assert_eq!(
            ui_state.transcript,
            vec![
                "assistant: partial".to_string(),
                "thinking: provider summary".to_string(),
            ]
        );
    }

    #[test]
    fn model_catalog_event_opens_picker_with_captured_viewport_rows() {
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut ui_state = state::MissionControlState {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            model: "gpt-5".to_string(),
            pending_model_catalog_request_id: Some(7),
            ..Default::default()
        };
        sender
            .send(TuiEvent::ModelCatalog {
                request_id: 7,
                result: Ok(crate::model_catalog::CatalogForUi {
                    entries: (0..6)
                        .map(|index| {
                            crate::model_catalog::ModelCatalogEntry::new_codex(format!(
                                "gpt-{index}"
                            ))
                        })
                        .collect(),
                    stale: false,
                    notice: None,
                }),
                visible_rows: 2,
            })
            .unwrap();

        let result = drain_tui_events(&receiver, &mut ui_state);

        assert!(result.changed);
        assert_eq!(ui_state.pending_model_catalog_request_id, None);
        let picker = ui_state.modals.model_picker.as_ref().unwrap();
        assert_eq!(picker.selected, 5);
        assert_eq!(picker.scroll, 4);
    }

    #[test]
    fn model_catalog_stale_cache_sets_stale_status() {
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut ui_state = state::MissionControlState {
            pending_model_catalog_request_id: Some(11),
            ..Default::default()
        };
        sender
            .send(TuiEvent::ModelCatalog {
                request_id: 11,
                result: Ok(crate::model_catalog::CatalogForUi {
                    entries: vec![crate::model_catalog::ModelCatalogEntry::new_codex(
                        "gpt-stale",
                    )],
                    stale: true,
                    notice: Some("using stale openai-codex model catalog".to_string()),
                }),
                visible_rows: 4,
            })
            .unwrap();

        let result = drain_tui_events(&receiver, &mut ui_state);

        assert!(result.changed);
        assert_eq!(ui_state.pending_model_catalog_request_id, None);
        assert_eq!(ui_state.status, "model catalog loaded from stale cache");
        assert_eq!(
            ui_state
                .modals
                .model_picker
                .as_ref()
                .unwrap()
                .notice
                .as_deref(),
            Some("using stale openai-codex model catalog")
        );
    }

    #[test]
    fn stale_model_catalog_event_does_not_mutate_picker() {
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut ui_state = state::MissionControlState {
            pending_model_catalog_request_id: Some(2),
            ..Default::default()
        };
        ui_state.open_model_picker(
            vec![crate::model_catalog::ModelCatalogEntry::new_codex(
                "gpt-current",
            )],
            Some("current notice".to_string()),
            4,
        );
        sender
            .send(TuiEvent::ModelCatalog {
                request_id: 1,
                result: Ok(crate::model_catalog::CatalogForUi {
                    entries: vec![crate::model_catalog::ModelCatalogEntry::new_codex(
                        "gpt-stale",
                    )],
                    stale: false,
                    notice: Some("stale notice".to_string()),
                }),
                visible_rows: 4,
            })
            .unwrap();

        let result = drain_tui_events(&receiver, &mut ui_state);

        assert!(!result.model_catalog_finished);
        assert_eq!(ui_state.pending_model_catalog_request_id, Some(2));
        assert_eq!(ui_state.status, "");
        let picker = ui_state.modals.model_picker.as_ref().unwrap();
        assert_eq!(picker.entries[0].model, "gpt-current");
        assert_eq!(picker.notice.as_deref(), Some("current notice"));
    }

    fn test_paths(root: &std::path::Path) -> crate::config::McPaths {
        crate::config::McPaths {
            root: root.join("mc"),
            cache: root.join("mc/cache"),
            state: root.join("mc/state"),
            sessions: root.join("mc/sessions"),
            skills: root.join("mc/skills"),
            prompts: root.join("mc/prompts"),
            subagents: root.join("mc/subagents"),
            primary_agents: root.join("mc/primary-agents"),
            user_agents: root.join("mc/agents"),
            settings_file: root.join("mc/settings.json"),
            auth_file: root.join("mc/auth.json"),
        }
    }

    fn start_sse_server(summary: &'static str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            loop {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                        let mut buffer = [0_u8; 4096];
                        let _ = std::io::Read::read(&mut stream, &mut buffer);
                        let payload =
                            format!("data: {{\"delta\":\"{summary}\"}}\n\ndata: [DONE]\n\n");
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            payload.len(),
                            payload
                        );
                        let _ = std::io::Write::write_all(&mut stream, response.as_bytes());
                        break;
                    }
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    _ => break,
                }
            }
        });
        format!("http://{addr}/v1")
    }

    fn write_compaction_override_settings(
        paths: &crate::config::McPaths,
        provider: &str,
        model: &str,
        base_url: &str,
    ) {
        let settings = crate::config::Settings {
            compaction: crate::config::CompactionSettings {
                provider: Some(provider.to_string()),
                model: Some(model.to_string()),
            },
            custom_providers: std::collections::BTreeMap::from([(
                provider.to_string(),
                crate::config::make_custom_provider_config("Local", base_url, "").unwrap(),
            )]),
            ..crate::config::Settings::default()
        };
        crate::config::write_settings(paths, &settings).unwrap();
    }

    fn test_app(temp: &tempfile::TempDir, sender: Sender<TuiEvent>) -> MissionControlApp {
        test_app_with_active_session(temp, sender, None)
    }

    fn test_app_with_active_session(
        temp: &tempfile::TempDir,
        sender: Sender<TuiEvent>,
        active_session: Option<Session>,
    ) -> MissionControlApp {
        MissionControlApp::new(
            TuiSessionConfig {
                config: EffectiveConfig {
                    provider: Some("openai".to_string()),
                    model: Some("test-model".to_string()),
                    no_color: false,
                    file_autocomplete_respects_gitignore: true,
                    custom_providers: std::collections::BTreeMap::new(),
                    thinking_level: crate::thinking::ThinkingLevel::Default,
                    api_key: None,
                    auth: None,
                    paths: test_paths(temp.path()),
                },
                instructions: Vec::new(),
                discovered_skills: SkillDiscovery::default(),
                skills: SkillDiscovery::default(),
                commands: CommandRegistry::mvp(),
                manager: SessionManager::new(temp.path().join("sessions")),
                active_session,
                cwd: temp.path().to_path_buf(),
            },
            sender,
        )
    }

    fn write_codex_auth(paths: &crate::config::McPaths) {
        let mut auth = crate::config::Auth::default();
        auth.providers.insert(
            crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            crate::config::AuthProviderRecord::OAuth {
                access: "access".into(),
                refresh: Some("refresh".into()),
                expires: None,
                account_id: Some("acct".into()),
            },
        );
        crate::config::write_auth(paths, &auth).unwrap();
    }

    fn ready_codex_app(temp: &tempfile::TempDir, sender: Sender<TuiEvent>) -> MissionControlApp {
        let mut app = test_app(temp, sender);
        app.config.provider = Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string());
        app.config.auth = Some(crate::config::ProviderCredential::OAuth {
            access: "access".into(),
            account_id: Some("acct".into()),
        });
        app.state.config = Some(app.config.clone());
        app.state.auth_state = crate::config::AuthState::Ready {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            credential: crate::config::ProviderCredential::OAuth {
                access: "access".into(),
                account_id: Some("acct".into()),
            },
        };
        write_codex_auth(&app.config.paths);
        app
    }

    #[test]
    fn cached_reasoning_support_for_model_uses_cache_before_name_fallback() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = test_paths(temp.path());
        crate::config::write_settings(
            &paths,
            &crate::config::Settings {
                custom_providers: std::collections::BTreeMap::from([(
                    "local-ai".to_string(),
                    crate::config::CustomProviderConfig {
                        label: "Local AI".to_string(),
                        base_url: "http://localhost:11434/v1".to_string(),
                        api_key_env_var: None,
                        models_dev_provider: None,
                        use_responses_endpoint: false,
                    },
                )]),
                ..Default::default()
            },
        )
        .unwrap();
        let mut custom_supported =
            crate::model_catalog::ModelCatalogEntry::new("local-ai", "plain-model");
        custom_supported.supports_reasoning_effort = Some(true);
        let mut codex_disabled = crate::model_catalog::ModelCatalogEntry::new_codex("gpt-5");
        codex_disabled.supports_reasoning_effort = Some(false);
        crate::model_catalog::write_catalog_cache_for_configured_provider(
            &paths,
            "local-ai",
            &[custom_supported],
        )
        .unwrap();
        crate::model_catalog::write_catalog_cache(
            &paths,
            crate::providers::OPENAI_CODEX_PROVIDER,
            &[codex_disabled],
        )
        .unwrap();

        assert!(cached_reasoning_support_for_model(
            &paths,
            "local-ai",
            "plain-model"
        ));
        assert!(!cached_reasoning_support_for_model(
            &paths,
            crate::providers::OPENAI_CODEX_PROVIDER,
            "gpt-5"
        ));
        assert!(cached_reasoning_support_for_model(
            &paths,
            crate::providers::OPENAI_CODEX_PROVIDER,
            "o3"
        ));
        assert!(!cached_reasoning_support_for_model(
            &paths, "local-ai", "gpt-5"
        ));
    }

    #[test]
    fn primary_agent_selection_persistence_writes_id_and_none() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(1);
        let mut app = test_app(&temp, sender);
        let mut state = state::MissionControlState::default();

        app.persist_primary_agent_selection(Some("tars"), &mut state);
        assert_eq!(state.status, "primary agent selected: tars");
        assert_eq!(
            crate::config::selected_primary_agent(&app.config.paths)
                .unwrap()
                .as_deref(),
            Some("tars")
        );

        app.persist_primary_agent_selection(None, &mut state);
        assert_eq!(state.status, "primary agent selection cleared");
        assert_eq!(
            crate::config::selected_primary_agent(&app.config.paths).unwrap(),
            None
        );
        let raw: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(&app.config.paths.settings_file).unwrap(),
        )
        .unwrap();
        assert_eq!(raw["selected_primary_agent"], serde_json::Value::Null);
    }

    #[test]
    fn primary_agent_selection_persistence_reports_invalid_id_without_write() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(1);
        let mut app = test_app(&temp, sender);
        let mut state = state::MissionControlState::default();

        app.persist_primary_agent_selection(Some("bad/id"), &mut state);
        assert!(
            state
                .status
                .contains("failed to save primary agent selection"),
            "{}",
            state.status
        );
        assert!(!app.config.paths.settings_file.exists());
    }

    #[test]
    fn startup_update_check_sends_available_event_without_network() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        let handle = spawn_startup_update_check(sender, || {
            UpdateCheckResult::Available(crate::update_check::UpdateNotice {
                tag: "v0.9.1".to_string(),
                version: "0.9.1".to_string(),
                command: crate::update_check::install_command_for_tag("v0.9.1"),
            })
        });
        handle.join().unwrap();
        let event = receiver.try_recv().unwrap();
        assert!(matches!(
            event,
            TuiEvent::UpdateCheck(UpdateCheckResult::Available(crate::update_check::UpdateNotice { ref tag, .. })) if tag == "v0.9.1"
        ));
    }

    #[test]
    fn startup_update_check_does_not_send_up_to_date_or_failure_events() {
        let (sender, receiver) = bounded::<TuiEvent>(2);
        spawn_startup_update_check(sender.clone(), || UpdateCheckResult::UpToDate)
            .join()
            .unwrap();
        spawn_startup_update_check(sender, || {
            UpdateCheckResult::Failed("sanitized".to_string())
        })
        .join()
        .unwrap();
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn update_check_event_sets_display_only_notice() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        sender
            .send(TuiEvent::UpdateCheck(UpdateCheckResult::Available(
                crate::update_check::UpdateNotice {
                    tag: "v0.9.1".to_string(),
                    version: "0.9.1".to_string(),
                    command: crate::update_check::install_command_for_tag("v0.9.1"),
                },
            )))
            .unwrap();
        let mut state = state::MissionControlState::default();

        let result = drain_tui_events(&receiver, &mut state);

        assert!(result.changed);
        let notice = state.update_notice.as_deref().unwrap();
        assert!(notice.contains("Update available: v0.9.1"), "{notice}");
        assert!(
            !notice.contains("--tag v0.9.1 --locked --force"),
            "{notice}"
        );
        assert!(state.status.is_empty());
        let toast = state.toast.as_ref().expect("toast");
        assert!(
            toast
                .message
                .contains("--tag v0.9.1 --locked --force magi-code")
        );
        assert!(state.transcript.is_empty());
    }

    #[test]
    fn best_effort_drops_when_channel_is_full() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        sender.send(TuiEvent::Done).unwrap();
        send_best_effort(&sender, TuiEvent::Error("drop".to_string()));
        assert!(matches!(receiver.recv().unwrap(), TuiEvent::Done));
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn critical_reports_saturation_without_deadlock() {
        let (sender, _receiver) = bounded::<TuiEvent>(1);
        sender.send(TuiEvent::Done).unwrap();
        let error = send_critical(&sender, TuiEvent::Done)
            .unwrap_err()
            .to_string();
        assert!(error.contains("tui event channel blocked or closed"));
    }

    #[test]
    fn input_poll_interval_keeps_output_latency_bounded() {
        assert!(LOW_LATENCY_EVENT_POLL_INTERVAL <= Duration::from_millis(10));
    }

    #[test]
    fn adaptive_input_poll_interval_uses_idle_timeout_only_for_static_ui() {
        assert_eq!(
            event_poll_interval(PollTimeoutContext::default()),
            IDLE_EVENT_POLL_INTERVAL
        );
        assert_eq!(
            event_poll_interval(PollTimeoutContext {
                active_run: true,
                ..Default::default()
            }),
            LOW_LATENCY_EVENT_POLL_INTERVAL
        );
        assert_eq!(
            event_poll_interval(PollTimeoutContext {
                effects_active: true,
                ..Default::default()
            }),
            LOW_LATENCY_EVENT_POLL_INTERVAL
        );
        assert_eq!(
            event_poll_interval(PollTimeoutContext {
                pending_visual_pacer: true,
                ..Default::default()
            }),
            LOW_LATENCY_EVENT_POLL_INTERVAL
        );
        assert_eq!(
            event_poll_interval(PollTimeoutContext {
                pending_throttled_redraw: true,
                ..Default::default()
            }),
            LOW_LATENCY_EVENT_POLL_INTERVAL
        );
    }

    #[test]
    fn prompt_cursor_blink_due_only_when_prompt_cursor_can_change() {
        let mut state = state::MissionControlState {
            focus_pane: state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        let old_blink = Instant::now() - PROMPT_CURSOR_BLINK_INTERVAL;
        assert!(prompt_cursor_blink_due(&state, old_blink));

        state.focus_pane = state::TuiFocusPane::Transcript;
        assert!(!prompt_cursor_blink_due(&state, old_blink));

        state.focus_prompt();
        state.input = "typed".to_string();
        assert!(!prompt_cursor_blink_due(&state, old_blink));
    }

    #[test]
    fn redraw_intent_paces_scroll_only_and_effect_only_frames() {
        let recent = Instant::now();
        assert!(should_draw_frame(RedrawIntent::Immediate, true, recent));
        assert!(!should_draw_frame(RedrawIntent::ScrollOnly, true, recent));
        assert!(should_draw_frame(
            RedrawIntent::ScrollOnly,
            true,
            Instant::now() - EFFECT_FRAME_INTERVAL
        ));
        assert!(!should_draw_frame(RedrawIntent::None, true, recent));
        assert!(should_draw_frame(
            RedrawIntent::None,
            true,
            Instant::now() - EFFECT_FRAME_INTERVAL
        ));
    }

    #[test]
    fn visual_pacer_coalesces_adjacent_same_id_activity_deltas_before_finished() {
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let id = crate::output::ActivityId::new("tool-1");
        sender
            .send(TuiEvent::Activity(ActivityEvent::Started {
                id: id.clone(),
                parent_id: None,
                kind: crate::output::ActivityKind::Tool,
                status: ActivityStatus::Running,
                metadata: crate::output::ActivityMetadata::new("running"),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Activity(ActivityEvent::Delta {
                id: id.clone(),
                preview: "a".to_string(),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Activity(ActivityEvent::Delta {
                id: id.clone(),
                preview: "b".to_string(),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Activity(ActivityEvent::Finished {
                id: id.clone(),
                status: ActivityStatus::Success,
                metadata: None,
            }))
            .unwrap();

        let mut state = state::MissionControlState::default();
        let mut pacer = VisualPacer::default();
        let result = drain_tui_events_with_pacer(&receiver, &mut state, &mut pacer);

        let node = state.nodes.get(&id).unwrap();
        assert_eq!(node.preview, "ab");
        assert_eq!(node.status, ActivityStatus::Success);
        assert_eq!(result.activity_completions.len(), 1);
        assert!(!pacer.has_pending());
    }

    #[test]
    fn visual_pacer_applies_structural_activity_events_without_pacing() {
        let (sender, receiver) = bounded::<TuiEvent>(3);
        for index in 0..3 {
            sender
                .send(TuiEvent::Activity(ActivityEvent::Started {
                    id: crate::output::ActivityId::new(format!("tool-{index}")),
                    parent_id: None,
                    kind: crate::output::ActivityKind::Tool,
                    status: ActivityStatus::Running,
                    metadata: crate::output::ActivityMetadata::new(format!("tool {index}")),
                }))
                .unwrap();
        }

        let mut state = state::MissionControlState::default();
        let mut pacer = VisualPacer::default();

        let result = drain_tui_events_with_pacer(&receiver, &mut state, &mut pacer);
        assert!(result.changed);
        assert_eq!(state.visible_nodes().len(), 3);
        assert_eq!(result.activity_movements.len(), 3);
        assert!(!pacer.has_pending());
    }

    #[test]
    fn visual_pacer_preserves_activity_started_then_terminal_order() {
        let (sender, receiver) = bounded::<TuiEvent>(2);
        let id = crate::output::ActivityId::new("tool-1");
        sender
            .send(TuiEvent::Activity(ActivityEvent::Started {
                id: id.clone(),
                parent_id: None,
                kind: crate::output::ActivityKind::Tool,
                status: ActivityStatus::Running,
                metadata: crate::output::ActivityMetadata::new("running"),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Activity(ActivityEvent::Finished {
                id: id.clone(),
                status: ActivityStatus::Success,
                metadata: Some(crate::output::ActivityMetadata::new("done")),
            }))
            .unwrap();

        let mut state = state::MissionControlState::default();
        let mut pacer = VisualPacer::default();

        let result = drain_tui_events_with_pacer(&receiver, &mut state, &mut pacer);
        assert_eq!(
            state.nodes.get(&id).unwrap().status,
            ActivityStatus::Success
        );
        assert_eq!(
            result.activity_movements,
            vec![state::ActivityMovementTrigger::new(id.clone())]
        );
        assert_eq!(result.activity_completions.len(), 1);
        assert!(!pacer.has_pending());
    }

    #[test]
    fn visual_pacer_paces_assistant_delta_on_char_boundaries() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        let text = "😀".repeat(ASSISTANT_VISUAL_PACE_CHARS + 2);
        sender
            .send(TuiEvent::Output(OutputEvent::AssistantDelta { text }))
            .unwrap();

        let mut state = state::MissionControlState::default();
        let mut pacer = VisualPacer::default();
        drain_tui_events_with_pacer(&receiver, &mut state, &mut pacer);

        let streamed = state.transcript[0].trim_start_matches("assistant: ");
        assert_eq!(streamed.chars().count(), ASSISTANT_VISUAL_PACE_CHARS);
        assert!(pacer.has_pending());

        drain_tui_events_with_pacer(&receiver, &mut state, &mut pacer);
        let streamed = state.transcript[0].trim_start_matches("assistant: ");
        assert_eq!(streamed.chars().count(), ASSISTANT_VISUAL_PACE_CHARS + 2);
    }

    #[test]
    fn visual_pacer_flushes_assistant_before_tool_started() {
        let (sender, receiver) = bounded::<TuiEvent>(2);
        let text = "x".repeat(ASSISTANT_VISUAL_PACE_CHARS + 8);
        sender
            .send(TuiEvent::Output(OutputEvent::AssistantDelta {
                text: text.clone(),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Output(OutputEvent::ToolStarted {
                call: Box::new(crate::providers::ToolCall {
                    id: "call-1".to_string(),
                    name: "bash".to_string(),
                    arguments: serde_json::json!({"command":"echo hi"}),
                }),
                label: "bash".to_string(),
            }))
            .unwrap();

        let mut state = state::MissionControlState::default();
        let mut pacer = VisualPacer::default();
        let result = drain_tui_events_with_pacer(&receiver, &mut state, &mut pacer);

        assert!(result.changed);
        assert_eq!(state.transcript[0], format!("assistant: {text}"));
        assert!(state.transcript[1].starts_with("tool: ⟳ bash"));
        assert!(!pacer.has_pending());
    }

    #[test]
    fn drain_tui_events_reports_activity_movement_for_limited_trigger_set() {
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let id = crate::output::ActivityId::new("tool-1");
        sender
            .send(TuiEvent::Activity(ActivityEvent::Started {
                id: id.clone(),
                parent_id: None,
                kind: crate::output::ActivityKind::Tool,
                status: ActivityStatus::Queued,
                metadata: crate::output::ActivityMetadata::new("queued"),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Activity(ActivityEvent::Started {
                id: id.clone(),
                parent_id: None,
                kind: crate::output::ActivityKind::Tool,
                status: ActivityStatus::Running,
                metadata: crate::output::ActivityMetadata::new("running"),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Activity(ActivityEvent::Delta {
                id: id.clone(),
                preview: "ignored for movement".to_string(),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Activity(ActivityEvent::FinalPreview {
                id: id.clone(),
                preview: "preview only".to_string(),
                metadata: None,
                status: None,
            }))
            .unwrap();

        let mut state = state::MissionControlState::default();
        let result = drain_tui_events(&receiver, &mut state);

        assert_eq!(
            result.activity_movements,
            vec![
                state::ActivityMovementTrigger::new(id.clone()),
                state::ActivityMovementTrigger::new(id),
            ]
        );
    }

    #[test]
    fn drain_tui_events_reports_selected_metadata_refresh_movement() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        let id = crate::output::ActivityId::new("tool-1");
        let mut state = state::MissionControlState::default();
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("before"),
        });
        state.selected = 0;
        sender
            .send(TuiEvent::Activity(ActivityEvent::FinalPreview {
                id: id.clone(),
                preview: "metadata refresh".to_string(),
                metadata: Some(crate::output::ActivityMetadata::new("after")),
                status: Some(ActivityStatus::Running),
            }))
            .unwrap();

        let result = drain_tui_events(&receiver, &mut state);

        assert_eq!(
            result.activity_movements,
            vec![state::ActivityMovementTrigger::new(id)]
        );
        assert!(result.activity_completions.is_empty());
    }

    #[test]
    fn drain_tui_events_applies_all_pending_events() {
        let (sender, receiver) = bounded::<TuiEvent>(8);
        sender
            .send(TuiEvent::Output(
                crate::output::OutputEvent::AssistantDelta {
                    text: "fast".to_string(),
                },
            ))
            .unwrap();
        sender
            .send(TuiEvent::Output(
                crate::output::OutputEvent::AssistantComplete {
                    text: "fast enough".to_string(),
                },
            ))
            .unwrap();
        sender
            .send(TuiEvent::Error("running prompt…".to_string()))
            .unwrap();
        sender.send(TuiEvent::Done).unwrap();

        let mut state = state::MissionControlState::default();
        let result = drain_tui_events(&receiver, &mut state);
        assert!(result.changed);
        assert!(!result.run_finished);
        assert_eq!(state.transcript, vec!["assistant: fast enough".to_string()]);
        assert_eq!(state.status, "run complete");
        assert!(receiver.try_recv().is_err());
        assert_eq!(
            drain_tui_events(&receiver, &mut state),
            DrainResult::default()
        );
    }

    #[test]
    fn drain_tui_events_reports_assistant_reveal_only_after_done() {
        let (sender, receiver) = bounded::<TuiEvent>(4);
        sender
            .send(TuiEvent::Output(
                crate::output::OutputEvent::AssistantDelta {
                    text: "partial".to_string(),
                },
            ))
            .unwrap();
        sender
            .send(TuiEvent::Output(
                crate::output::OutputEvent::AssistantComplete {
                    text: "final".to_string(),
                },
            ))
            .unwrap();

        let mut state = state::MissionControlState::default();
        let result = drain_tui_events(&receiver, &mut state);
        assert!(!result.assistant_reveal);
        assert_eq!(state.transcript, vec!["assistant: final".to_string()]);

        sender.send(TuiEvent::Done).unwrap();
        let result = drain_tui_events(&receiver, &mut state);
        assert!(result.assistant_reveal);
    }

    #[test]
    fn drain_tui_events_reveals_current_run_assistant_complete_after_user_prompt() {
        let (sender, receiver) = bounded::<TuiEvent>(3);
        sender
            .send(TuiEvent::Output(crate::output::OutputEvent::UserPrompt {
                text: "next prompt".to_string(),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Output(
                crate::output::OutputEvent::AssistantComplete {
                    text: "current answer".to_string(),
                },
            ))
            .unwrap();
        sender.send(TuiEvent::Done).unwrap();

        let mut state = state::MissionControlState::default();
        let result = drain_tui_events(&receiver, &mut state);

        assert!(result.assistant_reveal);
        assert_eq!(state.status, "run complete");
    }

    #[test]
    fn drain_tui_events_does_not_reveal_stale_assistant_after_new_user_prompt_done() {
        let (sender, receiver) = bounded::<TuiEvent>(2);
        sender
            .send(TuiEvent::Output(crate::output::OutputEvent::UserPrompt {
                text: "next prompt".to_string(),
            }))
            .unwrap();
        sender.send(TuiEvent::Done).unwrap();

        let mut state = state::MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::AssistantComplete {
            text: "old answer".to_string(),
        });
        let result = drain_tui_events(&receiver, &mut state);

        assert!(result.changed);
        assert!(!result.assistant_reveal);
        assert_eq!(
            state.transcript,
            vec![
                "assistant: old answer".to_string(),
                "you: next prompt".to_string(),
            ]
        );
    }

    #[test]
    fn drain_tui_events_skips_assistant_reveal_for_delta_only_done() {
        let (sender, receiver) = bounded::<TuiEvent>(3);
        sender
            .send(TuiEvent::Output(crate::output::OutputEvent::UserPrompt {
                text: "next prompt".to_string(),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Output(
                crate::output::OutputEvent::AssistantDelta {
                    text: "partial".to_string(),
                },
            ))
            .unwrap();
        sender.send(TuiEvent::Done).unwrap();

        let mut state = state::MissionControlState::default();
        let result = drain_tui_events(&receiver, &mut state);

        assert!(result.changed);
        assert!(!result.assistant_reveal);
        assert_eq!(state.status, "run complete");
    }

    #[test]
    fn drain_tui_events_skips_assistant_reveal_for_delta_only_cancel_and_error() {
        let (sender, receiver) = bounded::<TuiEvent>(4);
        sender
            .send(TuiEvent::Output(
                crate::output::OutputEvent::AssistantDelta {
                    text: "partial".to_string(),
                },
            ))
            .unwrap();
        sender
            .send(TuiEvent::RunCanceled {
                prompt: "inspect".to_string(),
            })
            .unwrap();
        sender.send(TuiEvent::Error("failed".to_string())).unwrap();

        let mut state = state::MissionControlState::default();
        let result = drain_tui_events(&receiver, &mut state);

        assert!(!result.assistant_reveal);
        assert_eq!(state.status, "failed");
    }
    #[test]
    fn drain_tui_events_reports_run_finished_without_overwriting_status() {
        let (sender, receiver) = bounded::<TuiEvent>(2);
        sender.send(TuiEvent::Error("failed".to_string())).unwrap();
        sender.send(TuiEvent::RunFinished).unwrap();

        let mut state = state::MissionControlState::default();
        let result = drain_tui_events(&receiver, &mut state);

        assert!(result.changed);
        assert!(result.run_finished);
        assert_eq!(state.status, "failed");
    }

    #[test]
    fn drain_tui_events_records_canceled_prompt_without_error_event() {
        let (sender, receiver) = bounded::<TuiEvent>(2);
        sender
            .send(TuiEvent::RunCanceled {
                prompt: "inspect repo".to_string(),
            })
            .unwrap();
        sender.send(TuiEvent::RunFinished).unwrap();

        let mut state = state::MissionControlState::default();
        state.start_running_prompt("inspect repo".to_string());
        let result = drain_tui_events(&receiver, &mut state);

        assert!(result.changed);
        assert!(result.run_finished);
        assert_eq!(state.status, "canceled: inspect repo");
        assert_eq!(state.transcript, vec!["canceled: inspect repo".to_string()]);
        assert!(state.running_prompt.is_none());
    }

    #[test]
    fn provider_ready_stays_false_when_login_finishes_for_non_active_provider() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        sender
            .send(TuiEvent::LoginFinished {
                provider_id: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
                result: Ok("OpenAI Codex configured".to_string()),
            })
            .unwrap();

        let mut state = state::MissionControlState {
            provider: "openai".to_string(),
            provider_ready: false,
            ..Default::default()
        };
        state.start_active_login(crate::providers::OPENAI_CODEX_PROVIDER.to_string());

        let result = drain_tui_events(&receiver, &mut state);

        assert!(result.changed);
        assert!(!state.provider_ready);
        assert!(state.modals.active_login.is_none());
        assert_eq!(state.status, "OpenAI Codex configured");
    }

    #[test]
    fn provider_ready_becomes_false_when_refresh_fails_before_prompt_run() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.state.auth_state = crate::config::AuthState::Ready {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            credential: crate::config::ProviderCredential::OAuth {
                access: "expired-token".to_string(),
                account_id: Some("acct".to_string()),
            },
        };
        let mut ui_state = state::MissionControlState {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            model: "test-model".to_string(),
            provider_ready: true,
            ..Default::default()
        };

        app.submit("hello".to_string(), &mut ui_state, &receiver, test_area());

        assert!(!ui_state.provider_ready);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message)
                if message.starts_with("openai-codex credential refresh failed:")
                    && message.ends_with("; run /login openai-codex")
        ));
        assert!(receiver.try_recv().is_err());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
    }

    #[test]
    fn slash_command_recognizers_use_command_token_after_trim() {
        assert_eq!(slash_command_token("/new"), Some("/new"));
        assert_eq!(slash_command_token("  /new please  "), Some("/new"));
        assert_eq!(slash_command_token("/new\ntext"), Some("/new"));
        assert_eq!(slash_command_token("not /new"), None);
        assert!(is_new_session_command("/new"));
        assert!(is_new_session_command("  /new  "));
        assert!(is_new_session_command("/new please"));
        assert!(is_new_session_command("/new\ntext"));
        assert!(!is_new_session_command("/new-session"));
        assert!(!is_new_session_command("/model"));
        assert!(is_quit_command(" /quit "));
        assert!(is_quit_command(" /quit now "));
    }

    #[test]
    fn prune_sessions_tui_command_captures_args_and_requires_idle() {
        assert_eq!(
            tui_submit_command(" /prune-sessions 7 ", &CommandRegistry::mvp()),
            TuiSubmitCommand::PruneSessions(Some("7"))
        );
        assert_eq!(
            tui_submit_command("/prune-sessions", &CommandRegistry::mvp()),
            TuiSubmitCommand::PruneSessions(None)
        );
        let command = tui_submit_command("/prune-sessions 7", &CommandRegistry::mvp());
        assert!(command.requires_idle());
        assert_eq!(
            command.active_run_error(),
            Some("cannot prune sessions while a prompt is running")
        );
    }

    #[test]
    fn unsupported_slash_command_recognizer_treats_all_builtins_as_supported() {
        for command in BuiltInCommand::ALL {
            let prompt = format!(" /{} ignored ", command.name());
            assert_eq!(unsupported_slash_command(&prompt), None, "{prompt}");
            assert!(
                !matches!(
                    tui_submit_command(&prompt, &CommandRegistry::mvp()),
                    TuiSubmitCommand::Unsupported(_)
                ),
                "{prompt}"
            );
        }
    }

    #[test]
    fn unsupported_slash_command_recognizer_keeps_new_model_skills_system_prompt_and_quit_tokens() {
        assert_eq!(unsupported_slash_command("/compact keep file paths"), None);
        assert_eq!(unsupported_slash_command("/model gpt-next"), None);
        assert_eq!(unsupported_slash_command("/skills"), None);
        assert_eq!(unsupported_slash_command("/system-prompt"), None);
        assert_eq!(unsupported_slash_command("/system-prompt ignored"), None);
        assert_eq!(
            unsupported_slash_command("/skill:review"),
            Some("/skill:review")
        );
        assert_eq!(
            unsupported_slash_command("  /missing arg  "),
            Some("/missing")
        );
        assert_eq!(unsupported_slash_command("/new"), None);
        assert_eq!(unsupported_slash_command("/new extra"), None);
        assert_eq!(unsupported_slash_command("/quit"), None);
        assert_eq!(unsupported_slash_command("/quit extra"), None);
        assert_eq!(unsupported_slash_command("hello"), None);
    }

    #[test]
    fn compact_command_uses_override_without_refreshing_missing_active_codex_auth() {
        let temp = tempfile::TempDir::new().unwrap();
        let session = SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app_with_active_session(&temp, sender, Some(session.clone()));
        app.config.provider = Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string());
        app.config.model = Some("active-model".to_string());
        app.config.auth = None;
        app.state.config = Some(app.config.clone());
        app.state.model = "active-model".to_string();
        app.state.auth_state = crate::config::AuthState::Missing {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
        };
        let base_url = start_sse_server("tui override summary");
        write_compaction_override_settings(
            &app.config.paths,
            "local-provider",
            "summary-model",
            &base_url,
        );
        let mut ui_state = state::MissionControlState {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            model: "active-model".to_string(),
            provider_ready: false,
            ..Default::default()
        };

        app.start_compaction(None, &mut ui_state);

        assert!(app.worker.is_some());
        assert!(app.active_run);
        assert!(!ui_state.provider_ready);
        assert_eq!(ui_state.status, "compacting session…");
        let worker = app.worker.take().unwrap();
        worker.handle.join().unwrap();
        let result = drain_tui_events(&receiver, &mut ui_state);
        assert!(result.run_finished);
        assert!(ui_state.status.contains("compaction complete: session"));
        let events = session.read_events().unwrap();
        assert_eq!(
            events.last().unwrap().payload["summary"],
            "tui override summary"
        );
        assert_eq!(events.last().unwrap().payload["provider"], "local-provider");
        assert_eq!(events.last().unwrap().payload["model"], "summary-model");
    }

    #[test]
    fn submit_idle_only_commands_reject_while_provider_run_active() {
        let cases = [
            ("/compact", "cannot compact while a prompt is running"),
            ("/login", "cannot start login while a prompt is running"),
            ("/logout", "cannot logout while a prompt is running"),
            ("/model", "cannot change model while a prompt is running"),
            ("/skills", "cannot manage skills while a prompt is running"),
            (
                "/sessions",
                "cannot switch sessions while a prompt is running",
            ),
            (
                "/new",
                "cannot start a new session while a prompt is running",
            ),
        ];

        for (prompt, expected) in cases {
            let temp = tempfile::TempDir::new().unwrap();
            let (sender, receiver) = bounded::<TuiEvent>(4);
            let mut app = test_app(&temp, sender);
            app.active_run = true;
            let mut ui_state = state::MissionControlState::default();

            app.submit(prompt.to_string(), &mut ui_state, &receiver, test_area());

            assert!(matches!(
                receiver.try_recv().unwrap(),
                TuiEvent::Error(message) if message == expected
            ));
            assert!(receiver.try_recv().is_err());
            assert!(app.worker.is_none());
            assert!(app.active_run, "{prompt}");
        }
    }

    #[test]
    fn submit_help_opens_help_without_worker_or_provider_run() {
        assert_eq!(
            tui_submit_command(" /help ignored ", &CommandRegistry::mvp()),
            TuiSubmitCommand::Help
        );
        assert!(!tui_submit_command("/help", &CommandRegistry::mvp()).requires_idle());

        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        let mut ui_state = state::MissionControlState {
            help_scroll: 9,
            ..Default::default()
        };

        let submitted = app.submit("/help".to_string(), &mut ui_state, &receiver, test_area());

        assert!(!submitted);
        assert!(ui_state.show_help);
        assert_eq!(ui_state.help_scroll, 0);
        assert_eq!(ui_state.status, "showing help");
        assert!(app.active_run);
        assert!(app.worker.is_none());
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn submit_system_prompt_and_quit_preserve_active_run_bypass_behavior() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        let mut ui_state = state::MissionControlState::default();

        app.submit(
            "/system-prompt".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );

        assert!(ui_state.system_prompt_modal_visible());
        assert!(app.active_run);
        assert!(app.worker.is_none());
        assert!(receiver.try_recv().is_err());

        app.submit("/quit".to_string(), &mut ui_state, &receiver, test_area());

        assert!(app.active_run);
        assert!(app.worker.is_none());
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn submit_system_prompt_opens_modal_without_worker_or_session_event() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let session = SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        let mut app = test_app_with_active_session(&temp, sender, Some(session.clone()));
        fs::create_dir_all(&app.config.paths.subagents).unwrap();
        fs::write(
            app.config.paths.subagents.join("reviewer.md"),
            "---\nname: Reviewer\ndescription: Code review\n---\nSECRET REVIEW PROMPT\n",
        )
        .unwrap();
        let mut ui_state = state::MissionControlState {
            input: "preserved draft".to_string(),
            prompt_cursor: "preserved draft".len(),
            transcript: vec!["existing transcript".to_string()],
            detail_scroll: 3,
            model: "test-model".to_string(),
            provider_ready: false,
            ..Default::default()
        };

        app.submit(
            "/system-prompt".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );

        let modal = ui_state.modals.system_prompt_modal.as_ref().unwrap();
        assert!(!modal.content.trim().is_empty());
        assert!(modal.content.contains("<Available-Tools>"));
        assert!(modal.content.contains("<Subagent-Identities>"));
        assert!(modal.content.contains("- `reviewer` — Code review"));
        let tools_index = modal.content.find("<Available-Tools>").unwrap();
        let subagents_index = modal.content.find("<Subagent-Identities>").unwrap();
        let skills_index = modal.content.find("<Available-Skills>").unwrap();
        let instructions_index = modal
            .content
            .find("No AGENTS.md instruction files")
            .unwrap();
        assert!(tools_index < subagents_index);
        assert!(subagents_index < skills_index);
        assert!(skills_index < instructions_index);
        assert!(!modal.content.contains("SECRET REVIEW PROMPT"));
        assert_eq!(modal.scroll, 0);
        assert_eq!(ui_state.input, "preserved draft");
        assert_eq!(ui_state.transcript, vec!["existing transcript"]);
        assert_eq!(ui_state.detail_scroll, 3);
        assert!(!app.active_run);
        assert!(app.worker.is_none());
        assert!(receiver.try_recv().is_err());
        assert!(session.read_events().unwrap().is_empty());
    }

    #[test]
    fn submit_compact_requires_active_session_and_creates_no_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();

        app.submit(
            "/compact".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );

        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message) if message.contains("/compact requires an active persisted session")
        ));
        assert!(app.worker.is_none());
        assert!(!app.active_run);
    }

    #[test]
    fn compaction_finished_event_sets_success_status_without_transcript() {
        let (sender, receiver) = bounded::<TuiEvent>(2);
        sender
            .send(TuiEvent::CompactionFinished {
                result: Ok(Some(crate::compaction::CompactionResult {
                    session_id: "session-1".to_string(),
                    summary: "summary".to_string(),
                    provider: "local".to_string(),
                    model: "compact-model".to_string(),
                })),
            })
            .unwrap();
        sender.send(TuiEvent::RunFinished).unwrap();
        let mut ui_state = state::MissionControlState::default();

        let result = drain_tui_events(&receiver, &mut ui_state);

        assert!(result.run_finished);
        assert!(
            ui_state
                .status
                .contains("compaction complete: session session-1")
        );
        assert!(ui_state.transcript.is_empty());
    }

    #[test]
    fn drain_stale_tui_events_discards_queued_previous_run_events() {
        let (sender, receiver) = bounded::<TuiEvent>(8);
        sender
            .send(TuiEvent::Output(OutputEvent::UserPrompt {
                text: "old".to_string(),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Activity(ActivityEvent::Started {
                id: crate::output::ActivityId::new("old-tool"),
                parent_id: None,
                kind: crate::output::ActivityKind::Tool,
                status: crate::output::ActivityStatus::Running,
                metadata: crate::output::ActivityMetadata::new("old tool"),
            }))
            .unwrap();
        sender.send(TuiEvent::Done).unwrap();
        sender.send(TuiEvent::RunFinished).unwrap();

        let result = drain_stale_tui_events(&receiver);

        assert!(result.changed);
        assert!(result.run_finished);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn submit_new_rejects_while_provider_run_active() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        let mut ui_state = state::MissionControlState::default();

        app.submit("/new".to_string(), &mut ui_state, &receiver, test_area());

        assert!(app.state.current_session.is_none());
        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message)
                if message == "cannot start a new session while a prompt is running"
        ));
    }

    #[test]
    fn submit_new_drains_stale_events_resets_ui_and_creates_no_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(8);
        let mut app = test_app(&temp, sender.clone());
        let mut ui_state = state::MissionControlState {
            help_scroll: 7,
            ..Default::default()
        };
        ui_state.apply_output_event(&OutputEvent::UserPrompt {
            text: "visible old".to_string(),
        });
        ui_state.apply_activity_event(ActivityEvent::Started {
            id: crate::output::ActivityId::new("visible-old-tool"),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("visible old tool"),
        });
        sender
            .send(TuiEvent::Output(OutputEvent::UserPrompt {
                text: "queued old".to_string(),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Activity(ActivityEvent::Started {
                id: crate::output::ActivityId::new("queued-old-tool"),
                parent_id: None,
                kind: crate::output::ActivityKind::Tool,
                status: crate::output::ActivityStatus::Running,
                metadata: crate::output::ActivityMetadata::new("queued old tool"),
            }))
            .unwrap();
        sender.send(TuiEvent::Done).unwrap();
        sender.send(TuiEvent::RunFinished).unwrap();

        app.submit(
            "  /new  ".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );
        let status = ui_state.status.clone();
        let drain_after_submit = drain_tui_events(&receiver, &mut ui_state);

        assert!(status.starts_with("new session: "));
        assert_eq!(ui_state.status, status);
        assert!(ui_state.transcript.is_empty());
        assert_eq!(ui_state.selected_activity_text(), "No activity selected.");
        assert!(ui_state.nodes.is_empty());
        assert_eq!(ui_state.help_scroll, 0);
        assert!(app.state.current_session.is_some());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert_eq!(drain_after_submit, DrainResult::default());
    }

    #[test]
    fn submit_new_with_args_resets_ui_and_creates_no_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();
        ui_state.apply_output_event(&OutputEvent::UserPrompt {
            text: "old".to_string(),
        });

        app.submit(
            "/new extra".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );

        assert!(ui_state.status.starts_with("new session: "));
        assert!(ui_state.transcript.is_empty());
        assert!(app.state.current_session.is_some());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert_eq!(
            drain_tui_events(&receiver, &mut ui_state),
            DrainResult::default()
        );
    }

    #[test]
    fn submit_quit_with_args_creates_no_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();

        app.submit(
            "/quit extra".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );

        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn submit_invalid_model_command_reports_error_and_creates_no_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app_with_active_session(&temp, sender, Some(session.clone()));
        let mut ui_state = state::MissionControlState::default();

        app.submit(
            "/model gpt-next".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );

        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message) if message == "model id must use provider/model-name format"
        ));
        assert!(receiver.try_recv().is_err());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        let events = session.read_events().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "diagnostic");
        assert_eq!(
            events[0].payload["message"],
            "model id must use provider/model-name format"
        );
    }

    #[test]
    fn submit_model_picker_rejects_fresh_codex_cache_when_active_provider_is_openai() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        crate::model_catalog::write_catalog_cache(
            &app.config.paths,
            crate::providers::OPENAI_CODEX_PROVIDER,
            &[crate::model_catalog::ModelCatalogEntry::new_codex(
                "gpt-next",
            )],
        )
        .unwrap();
        let mut ui_state = state::MissionControlState {
            provider: "openai".to_string(),
            model: "test-model".to_string(),
            ..Default::default()
        };

        app.submit("/model".to_string(), &mut ui_state, &receiver, test_area());

        assert!(ui_state.status.contains("loading model catalogs"));
        assert!(ui_state.modals.model_picker.is_none());
        assert_eq!(ui_state.model, "test-model");
        assert!(receiver.try_recv().is_err());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
    }

    #[test]
    fn tui_custom_provider_login_setup_persists_metadata_without_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();

        app.start_login(crate::login::CUSTOM_PROVIDER_LOGIN_ID, &mut ui_state);

        assert!(ui_state.modals.custom_provider_setup.is_some());
        assert!(ui_state.status.contains("custom provider setup"));
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        ui_state
            .modals
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .label = "Local AI".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        ui_state
            .modals
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .base_url = "http://localhost:8080/v1".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        ui_state
            .modals
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .api_key_env_var = "LOCAL_AI_KEY".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);

        assert!(ui_state.modals.custom_provider_setup.is_none());
        assert!(
            ui_state
                .status
                .contains("Custom provider 'Local AI' (local-ai) configured")
        );
        let settings = crate::config::read_settings(&app.config.paths).unwrap();
        let provider = settings.custom_providers.get("local-ai").unwrap();
        assert_eq!(provider.label, "Local AI");
        assert_eq!(provider.base_url, "http://localhost:8080/v1");
        assert_eq!(provider.api_key_env_var.as_deref(), Some("LOCAL_AI_KEY"));
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn tui_custom_provider_login_blank_env_var_persists_no_auth_without_export_instruction() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();

        app.start_login(crate::login::CUSTOM_PROVIDER_LOGIN_ID, &mut ui_state);
        ui_state
            .modals
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .label = "Local Llama".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        ui_state
            .modals
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .base_url = "http://localhost:11434/v1".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        app.submit_custom_provider_setup_step(&mut ui_state);

        assert!(ui_state.modals.custom_provider_setup.is_none());
        assert!(ui_state.status.contains("API key not required"));
        assert!(!ui_state.status.contains("Set/export"));
        let settings = crate::config::read_settings(&app.config.paths).unwrap();
        let provider = settings.custom_providers.get("local-llama").unwrap();
        assert_eq!(provider.api_key_env_var, None);
    }

    #[test]
    fn tui_duplicate_custom_provider_setup_requires_confirmation_and_cancel_preserves_record() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();
        crate::login::configure_custom_provider(
            &app.config.paths,
            "local-ai",
            "Old Local AI",
            "http://localhost:8080/v1",
            "OLD_LOCAL_AI_KEY",
        )
        .unwrap();

        app.start_login(crate::login::CUSTOM_PROVIDER_LOGIN_ID, &mut ui_state);
        ui_state
            .modals
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .label = "Local AI".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        ui_state
            .modals
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .label = "New Local AI".to_string();
        ui_state
            .modals
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .base_url = "http://localhost:9090/v1".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        ui_state
            .modals
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .api_key_env_var = "NEW_LOCAL_AI_KEY".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);

        let confirmation = ui_state
            .modals
            .custom_provider_replacement_confirmation
            .as_ref()
            .expect("duplicate custom provider should require replacement confirmation");
        assert_eq!(confirmation.provider_id, "local-ai");
        assert_eq!(confirmation.existing_label, "Old Local AI");
        assert_eq!(confirmation.label, "New Local AI");
        assert!(ui_state.modals.custom_provider_setup.is_some());
        assert!(ui_state.status.contains("already exists"));
        let settings = crate::config::read_settings(&app.config.paths).unwrap();
        let provider = settings.custom_providers.get("local-ai").unwrap();
        assert_eq!(provider.label, "Old Local AI");
        assert_eq!(provider.base_url, "http://localhost:8080/v1");
        assert_eq!(
            provider.api_key_env_var.as_deref(),
            Some("OLD_LOCAL_AI_KEY")
        );

        ui_state.close_custom_provider_replacement_confirmation();
        ui_state.clear_custom_provider_setup();
        ui_state.status =
            "custom provider replacement cancelled; existing provider unchanged".to_string();

        let settings = crate::config::read_settings(&app.config.paths).unwrap();
        let provider = settings.custom_providers.get("local-ai").unwrap();
        assert_eq!(provider.label, "Old Local AI");
        assert_eq!(provider.base_url, "http://localhost:8080/v1");
        assert_eq!(
            provider.api_key_env_var.as_deref(),
            Some("OLD_LOCAL_AI_KEY")
        );
        assert!(
            ui_state
                .modals
                .custom_provider_replacement_confirmation
                .is_none()
        );
        assert!(ui_state.modals.custom_provider_setup.is_none());
    }

    #[test]
    fn tui_duplicate_custom_provider_setup_confirm_replaces_record() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();
        crate::login::configure_custom_provider(
            &app.config.paths,
            "local-ai",
            "Old Local AI",
            "http://localhost:8080/v1",
            "OLD_LOCAL_AI_KEY",
        )
        .unwrap();

        app.start_login(crate::login::CUSTOM_PROVIDER_LOGIN_ID, &mut ui_state);
        ui_state
            .modals
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .label = "Local AI".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        ui_state
            .modals
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .label = "New Local AI".to_string();
        ui_state
            .modals
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .base_url = "http://localhost:9090/v1".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        ui_state
            .modals
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .api_key_env_var = "NEW_LOCAL_AI_KEY".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        app.confirm_custom_provider_replacement(&mut ui_state);

        assert!(
            ui_state
                .modals
                .custom_provider_replacement_confirmation
                .is_none()
        );
        assert!(ui_state.modals.custom_provider_setup.is_none());
        let settings = crate::config::read_settings(&app.config.paths).unwrap();
        let provider = settings.custom_providers.get("local-ai").unwrap();
        assert_eq!(provider.label, "New Local AI");
        assert_eq!(provider.base_url, "http://localhost:9090/v1");
        assert_eq!(
            provider.api_key_env_var.as_deref(),
            Some("NEW_LOCAL_AI_KEY")
        );
    }

    #[test]
    fn tui_direct_model_switch_preserves_provider_when_active_provider_is_codex() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.state.auth_state = crate::config::AuthState::Missing {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
        };
        crate::config::write_settings(
            &app.config.paths,
            &crate::config::Settings {
                selected_model: crate::config::SelectedModelSettings {
                    provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
                    model: Some("gpt-old".to_string()),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        let mut entry = crate::model_catalog::ModelCatalogEntry::new_codex("gpt-next");
        entry.context_window = Some(196_000);
        crate::model_catalog::write_catalog_cache(
            &app.config.paths,
            crate::providers::OPENAI_CODEX_PROVIDER,
            &[entry],
        )
        .unwrap();
        let mut ui_state = state::MissionControlState {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            model: "gpt-old".to_string(),
            context_usage: Some(state::ContextUsageState {
                current_tokens: 12_345,
                max_tokens: 128_000,
                reasoning_tokens: None,
                ..state::ContextUsageState::default()
            }),
            ..Default::default()
        };

        app.select_model("openai-codex/gpt-next", &mut ui_state);

        assert_eq!(app.state.model, "gpt-next");
        assert_eq!(ui_state.provider, crate::providers::OPENAI_CODEX_PROVIDER);
        assert_eq!(ui_state.model, "gpt-next");
        assert_eq!(
            ui_state.context_usage,
            Some(state::ContextUsageState {
                current_tokens: 12_345,
                max_tokens: 196_000,
                reasoning_tokens: None,
                ..state::ContextUsageState::default()
            })
        );
        let saved = crate::config::read_settings(&app.config.paths).unwrap();
        assert_eq!(
            saved.selected_model.provider.as_deref(),
            Some(crate::providers::OPENAI_CODEX_PROVIDER)
        );
        assert_eq!(saved.selected_model.model.as_deref(), Some("gpt-next"));
    }

    #[test]
    fn tui_direct_model_switch_uses_cached_custom_reasoning_metadata() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut custom_providers = std::collections::BTreeMap::new();
        custom_providers.insert(
            "local-ai".to_string(),
            crate::config::CustomProviderConfig {
                label: "Local AI".to_string(),
                base_url: "http://localhost:11434/v1".to_string(),
                api_key_env_var: None,
                models_dev_provider: None,
                use_responses_endpoint: false,
            },
        );
        crate::config::write_settings(
            &app.config.paths,
            &crate::config::Settings {
                selected_model: crate::config::SelectedModelSettings {
                    provider: Some("local-ai".to_string()),
                    model: Some("old-model".to_string()),
                    thinking_level: Some(crate::thinking::ThinkingLevel::High),
                    ..Default::default()
                },
                custom_providers: custom_providers.clone(),
                ..Default::default()
            },
        )
        .unwrap();
        app.config.custom_providers = custom_providers;
        app.config.thinking_level = crate::thinking::ThinkingLevel::High;
        let mut supported = crate::model_catalog::ModelCatalogEntry::new("local-ai", "gpt-next");
        supported.supports_reasoning_effort = Some(true);
        let mut unsupported =
            crate::model_catalog::ModelCatalogEntry::new("local-ai", "plain-next");
        unsupported.supports_reasoning_effort = Some(false);
        crate::model_catalog::write_catalog_cache_for_configured_provider(
            &app.config.paths,
            "local-ai",
            &[supported, unsupported],
        )
        .unwrap();
        let mut ui_state = state::MissionControlState {
            provider: "local-ai".to_string(),
            model: "old-model".to_string(),
            supports_reasoning_effort: false,
            ..Default::default()
        };

        app.select_model("local-ai/gpt-next", &mut ui_state);

        assert_eq!(ui_state.provider, "local-ai");
        assert_eq!(ui_state.model, "gpt-next");
        assert!(ui_state.supports_reasoning_effort);
        assert_eq!(
            ui_state.thinking_levels,
            crate::thinking::ThinkingLevel::ALL
        );
        assert_eq!(
            ui_state.effective_thinking_level,
            crate::thinking::ThinkingLevel::High
        );

        app.select_model("local-ai/plain-next", &mut ui_state);

        assert!(!ui_state.supports_reasoning_effort);
        assert_eq!(
            ui_state.thinking_levels,
            vec![crate::thinking::ThinkingLevel::Default]
        );
        assert_eq!(
            ui_state.effective_thinking_level,
            crate::thinking::ThinkingLevel::Default
        );
    }

    #[test]
    fn tui_direct_model_switch_uses_configured_context_fallback_when_catalog_lacks_metadata() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.state.auth_state = crate::config::AuthState::Missing {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
        };
        crate::config::write_settings(
            &app.config.paths,
            &crate::config::Settings {
                selected_model: crate::config::SelectedModelSettings {
                    provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
                    model: Some("gpt-old".to_string()),
                    ..Default::default()
                },
                context: Some(crate::context::ContextBudget {
                    max_tokens: 64_000,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .unwrap();
        crate::model_catalog::write_catalog_cache(
            &app.config.paths,
            crate::providers::OPENAI_CODEX_PROVIDER,
            &[crate::model_catalog::ModelCatalogEntry::new_codex(
                "gpt-next",
            )],
        )
        .unwrap();
        let mut ui_state = state::MissionControlState {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            model: "gpt-old".to_string(),
            context_usage: Some(state::ContextUsageState {
                current_tokens: 12_345,
                max_tokens: 128_000,
                reasoning_tokens: None,
                ..state::ContextUsageState::default()
            }),
            ..Default::default()
        };

        app.select_model("openai-codex/gpt-next", &mut ui_state);

        assert_eq!(
            ui_state.context_usage,
            Some(state::ContextUsageState {
                current_tokens: 12_345,
                max_tokens: 64_000,
                reasoning_tokens: None,
                ..state::ContextUsageState::default()
            })
        );
    }

    #[test]
    fn submit_unknown_skill_slash_command_reports_error_and_creates_no_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();

        app.submit(
            "/skill:review".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );

        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message) if message == "unknown command: /skill:review"
        ));
        assert!(receiver.try_recv().is_err());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
    }

    #[test]
    fn submit_decision_characterizes_empty_active_and_normal_prompts() {
        assert_eq!(submit_decision(false, "   \t"), SubmitDecision::IgnoreEmpty);
        assert_eq!(
            submit_decision(true, "next prompt"),
            SubmitDecision::RejectActive
        );
        assert_eq!(
            submit_decision(false, "next prompt"),
            SubmitDecision::Accept
        );
    }

    #[test]
    fn submit_decision_rejects_while_run_active() {
        assert_eq!(submit_decision(true, "next"), SubmitDecision::RejectActive);
    }

    #[test]
    fn submit_decision_accepts_after_run_finished() {
        let (sender, receiver) = bounded::<TuiEvent>(2);
        sender.send(TuiEvent::RunFinished).unwrap();
        let mut state = state::MissionControlState::default();
        assert!(drain_tui_events(&receiver, &mut state).run_finished);
        assert_eq!(submit_decision(false, "next"), SubmitDecision::Accept);
    }

    #[test]
    fn worker_handle_is_joined_after_run_finished() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = crate::config::McPaths {
            root: temp.path().join("mc"),
            cache: temp.path().join("mc/cache"),
            state: temp.path().join("mc/state"),
            sessions: temp.path().join("mc/sessions"),
            skills: temp.path().join("mc/skills"),
            prompts: temp.path().join("mc/prompts"),
            subagents: temp.path().join("mc/subagents"),
            primary_agents: temp.path().join("mc/primary-agents"),
            user_agents: temp.path().join("mc/agents"),
            settings_file: temp.path().join("mc/settings.json"),
            auth_file: temp.path().join("mc/auth.json"),
        };
        let (sender, _receiver) = bounded::<TuiEvent>(2);
        let mut app = MissionControlApp::new(
            TuiSessionConfig {
                config: EffectiveConfig {
                    provider: Some("openai".to_string()),
                    model: Some("test-model".to_string()),
                    no_color: false,
                    file_autocomplete_respects_gitignore: true,
                    custom_providers: std::collections::BTreeMap::new(),
                    thinking_level: crate::thinking::ThinkingLevel::Default,
                    api_key: None,
                    auth: None,
                    paths,
                },
                instructions: Vec::new(),
                discovered_skills: SkillDiscovery::default(),
                skills: SkillDiscovery::default(),
                commands: CommandRegistry::default(),
                manager: SessionManager::new(temp.path().join("sessions")),
                active_session: None,
                cwd: temp.path().to_path_buf(),
            },
            sender,
        );
        app.active_run = true;
        app.worker = Some(WorkerState {
            handle: thread::spawn(|| {}),
            cancel: Arc::new(AtomicBool::new(false)),
            login_manual: None,
            outcome: Arc::new(WorkerOutcomeState::default()),
            outcome_reconciled: false,
        });
        while !app.worker.as_ref().unwrap().handle.is_finished() {
            thread::yield_now();
        }

        let mut ui_state = state::MissionControlState::default();
        app.join_completed_worker(&mut ui_state);

        assert!(!app.active_run);
        assert!(app.worker.is_none());
    }

    #[test]
    fn submit_decision_rejects_concurrent_prompt_but_keeps_input_available() {
        assert_eq!(submit_decision(false, "hello"), SubmitDecision::Accept);
        assert_eq!(submit_decision(false, "   "), SubmitDecision::IgnoreEmpty);
        assert_eq!(submit_decision(true, "next"), SubmitDecision::RejectActive);
    }

    #[test]
    fn logout_custom_provider_opens_confirmation_and_removes_metadata() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        crate::login::configure_custom_provider(
            &app.config.paths,
            "local-ai",
            "Local AI",
            "http://localhost:8080/v1",
            "LOCAL_AI_KEY",
        )
        .unwrap();
        let mut ui_state = state::MissionControlState::default();

        app.logout_provider("local-ai", &mut ui_state);

        assert!(matches!(
            ui_state.modals.logout_confirmation.as_ref(),
            Some(confirmation) if confirmation.provider_id == "local-ai"
        ));
        ui_state.close_logout_confirmation();
        app.remove_logout_provider("local-ai", &mut ui_state);

        assert!(ui_state.status.contains("removed custom provider local-ai"));
        assert!(
            !crate::config::read_settings(&app.config.paths)
                .unwrap()
                .custom_providers
                .contains_key("local-ai")
        );
        assert!(app.worker.is_none());
        assert!(!app.active_run);
    }

    #[test]
    fn logout_direct_provider_opens_confirmation_without_worker_or_prompt() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.config.provider = Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string());
        app.state.config = Some(app.config.clone());
        let mut auth = crate::config::Auth::default();
        auth.providers.insert(
            crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            crate::config::AuthProviderRecord::OAuth {
                access: "access".into(),
                refresh: Some("refresh".into()),
                expires: None,
                account_id: Some("acct".into()),
            },
        );
        crate::config::write_auth(&app.config.paths, &auth).unwrap();
        let mut ui_state = state::MissionControlState::default();

        app.submit(
            "/logout openai-codex".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );

        assert!(ui_state.modals.logout_confirmation.is_some());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(receiver.try_recv().is_err());
        assert!(
            crate::config::read_auth(&app.config.paths)
                .unwrap()
                .providers
                .contains_key(crate::providers::OPENAI_CODEX_PROVIDER)
        );
    }

    #[test]
    fn logout_confirmation_removes_auth_and_clears_runtime_state() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = ready_codex_app(&temp, sender);
        let mut ui_state = state::MissionControlState {
            provider_ready: true,
            ..Default::default()
        };

        app.remove_logout_provider(crate::providers::OPENAI_CODEX_PROVIDER, &mut ui_state);

        assert!(
            !crate::config::read_auth(&app.config.paths)
                .unwrap()
                .providers
                .contains_key(crate::providers::OPENAI_CODEX_PROVIDER)
        );
        assert!(!app.state.auth_state.is_ready());
        assert!(!ui_state.provider_ready);
        assert!(app.config.auth.is_none());
        assert!(app.state.config.as_ref().unwrap().auth.is_none());
    }

    #[test]
    fn logout_picker_escape_preserves_auth_runtime_state_and_workers() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let app = ready_codex_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();
        ui_state.open_logout_picker(
            vec![state::LoginProviderEntry {
                id: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
                label: "OpenAI Codex".to_string(),
                description: "codex".to_string(),
                status: "configured".to_string(),
            }],
            None,
            input::DEFAULT_PICKER_VISIBLE_ROWS as usize,
        );

        let action = input::handle_key(
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Esc,
                crossterm::event::KeyModifiers::NONE,
            ),
            &mut ui_state,
        );

        assert!(matches!(action, input::InputAction::None));
        assert!(ui_state.modals.login_picker.is_none());
        assert!(
            crate::config::read_auth(&app.config.paths)
                .unwrap()
                .providers
                .contains_key(crate::providers::OPENAI_CODEX_PROVIDER)
        );
        assert!(app.state.auth_state.is_ready());
        assert!(app.config.auth.is_some());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn logout_bad_provider_and_auth_read_failures_do_not_start_workers_or_submit_prompts() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = ready_codex_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();

        app.submit(
            "/logout bad-provider".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );

        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message) if message.contains("unsupported logout provider 'bad-provider'")
        ));
        assert!(
            crate::config::read_auth(&app.config.paths)
                .unwrap()
                .providers
                .contains_key(crate::providers::OPENAI_CODEX_PROVIDER)
        );

        std::fs::write(&app.config.paths.auth_file, b"not json").unwrap();
        app.submit(
            "/logout openai-codex".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );

        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message) if message.contains("expected ident") || message.contains("key must be a string")
        ));
        assert!(ui_state.modals.logout_confirmation.is_none());
    }

    #[cfg(unix)]
    #[test]
    fn logout_unsafe_auth_file_failure_does_not_start_worker_or_submit_prompt() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = ready_codex_app(&temp, sender);
        let mut permissions = std::fs::metadata(&app.config.paths.auth_file)
            .unwrap()
            .permissions();
        permissions.set_mode(0o644);
        std::fs::set_permissions(&app.config.paths.auth_file, permissions).unwrap();
        let mut ui_state = state::MissionControlState::default();

        app.submit(
            "/logout openai-codex".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );

        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message) if message.contains("auth.json permissions must be private")
        ));
        assert!(ui_state.modals.logout_confirmation.is_none());
    }

    #[test]
    fn post_logout_prompt_requires_relogin_without_starting_provider_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(8);
        let mut app = ready_codex_app(&temp, sender);
        let mut ui_state = state::MissionControlState {
            provider_ready: true,
            ..Default::default()
        };

        app.remove_logout_provider(crate::providers::OPENAI_CODEX_PROVIDER, &mut ui_state);
        app.submit("hello".to_string(), &mut ui_state, &receiver, test_area());

        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(!ui_state.provider_ready);
        let message = match receiver.try_recv().unwrap() {
            TuiEvent::Error(message) => message,
            other => panic!("expected provider configuration error, got {other:?}"),
        };
        assert!(
            message.contains("openai-codex credential refresh failed")
                && message.contains("run /login openai-codex"),
            "unexpected message: {message}"
        );
    }

    #[test]
    fn post_logout_model_discovery_requires_relogin() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = ready_codex_app(&temp, sender);
        let mut ui_state = state::MissionControlState {
            provider_ready: true,
            ..Default::default()
        };

        app.remove_logout_provider(crate::providers::OPENAI_CODEX_PROVIDER, &mut ui_state);
        app.open_model_picker(&mut ui_state, test_area());

        assert!(ui_state.modals.model_picker.is_none());
        assert!(ui_state.status.contains("loading model catalogs"));
    }

    #[test]
    fn finished_worker_is_joined_without_run_finished_event() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(2);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        app.worker = Some(WorkerState {
            handle: thread::spawn(|| {}),
            cancel: Arc::new(AtomicBool::new(false)),
            login_manual: None,
            outcome: Arc::new(WorkerOutcomeState::default()),
            outcome_reconciled: false,
        });
        while !app.worker.as_ref().unwrap().handle.is_finished() {
            thread::yield_now();
        }

        let mut ui_state = state::MissionControlState::default();
        assert!(app.finish_worker_if_ready(&mut ui_state));

        assert!(!app.active_run);
        assert!(app.worker.is_none());
    }

    #[test]
    fn cancel_finished_worker_joins_and_clears_state() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(2);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        let cancel = Arc::new(AtomicBool::new(false));
        app.worker = Some(WorkerState {
            handle: thread::spawn(|| {}),
            cancel: cancel.clone(),
            login_manual: None,
            outcome: Arc::new(WorkerOutcomeState::default()),
            outcome_reconciled: false,
        });
        while !app.worker.as_ref().unwrap().handle.is_finished() {
            thread::yield_now();
        }

        let mut ui_state = state::MissionControlState::default();
        let status = app.cancel_active_worker(&mut ui_state);

        assert!(status.is_none());
        assert!(cancel.load(Ordering::SeqCst));
        assert!(!app.active_run);
        assert!(app.worker.is_none());
    }

    #[test]
    fn cancel_running_worker_joins_if_it_finishes_within_grace_period() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(2);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        app.worker = Some(WorkerState {
            handle: thread::spawn(move || {
                while !worker_cancel.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(1));
                }
            }),
            cancel: cancel.clone(),
            login_manual: None,
            outcome: Arc::new(WorkerOutcomeState::default()),
            outcome_reconciled: false,
        });

        let mut ui_state = state::MissionControlState::default();
        let status = app.cancel_active_worker(&mut ui_state);

        assert!(status.is_none());
        assert!(cancel.load(Ordering::SeqCst));
        assert!(!app.active_run);
        assert!(app.worker.is_none());
    }

    #[test]
    fn cancel_blocked_worker_reports_blocking_call_limitation_without_joining() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(2);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        app.worker = Some(WorkerState {
            handle: thread::spawn(move || {
                while !worker_cancel.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(1));
                }
                thread::sleep(CANCEL_JOIN_GRACE_PERIOD + Duration::from_millis(25));
            }),
            cancel: cancel.clone(),
            login_manual: None,
            outcome: Arc::new(WorkerOutcomeState::default()),
            outcome_reconciled: false,
        });

        let mut ui_state = state::MissionControlState::default();
        let status = app.cancel_active_worker(&mut ui_state);

        assert_eq!(
            status.as_deref(),
            Some(
                "cancellation requested; provider worker is still shutting down its current blocking call"
            )
        );
        assert!(cancel.load(Ordering::SeqCst));
        assert!(!app.active_run);
        assert!(app.worker.is_some());
        while !app.worker.as_ref().unwrap().handle.is_finished() {
            thread::yield_now();
        }
        assert!(app.finish_worker_if_ready(&mut ui_state));
    }

    #[test]
    fn worker_outcome_reconciles_after_saturated_completion_channel() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(1);
        sender.send(TuiEvent::Error("fill".to_string())).unwrap();
        let outcome = Arc::new(WorkerOutcomeState::default());
        let worker_outcome = Arc::clone(&outcome);
        let worker_sender = sender.clone();
        let handle = thread::spawn(move || {
            send_completion(
                &worker_sender,
                &worker_outcome,
                Some(WorkerFinalEvent::Done),
            );
        });
        while !handle.is_finished() {
            thread::yield_now();
        }
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        app.worker = Some(WorkerState {
            handle,
            cancel: Arc::new(AtomicBool::new(false)),
            login_manual: None,
            outcome,
            outcome_reconciled: false,
        });
        let mut ui_state = state::MissionControlState::default();
        ui_state.start_running_prompt("inspect".to_string());
        ui_state.assistant_streaming = true;

        assert!(app.finish_worker_if_ready(&mut ui_state));

        assert_eq!(ui_state.status, "run complete");
        assert!(ui_state.running_prompt.is_none());
        assert!(!ui_state.assistant_streaming);
        assert!(app.worker.is_none());
        assert!(matches!(receiver.recv().unwrap(), TuiEvent::Error(message) if message == "fill"));
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn completion_send_attempts_run_finished_after_saturated_final_status() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        sender.send(TuiEvent::Error("fill".to_string())).unwrap();

        let outcome = WorkerOutcomeState::default();
        send_completion(&sender, &outcome, Some(WorkerFinalEvent::Done));

        assert!(matches!(receiver.recv().unwrap(), TuiEvent::Error(message) if message == "fill"));
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn submit_skills_opens_modal_and_toggle_persists_for_fresh_load() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(8);
        let mut app = test_app(&temp, sender);
        let skill_path = temp.path().join("skills/review/SKILL.md");
        std::fs::create_dir_all(skill_path.parent().unwrap()).unwrap();
        std::fs::write(&skill_path, "# Review\n").unwrap();
        let skill = crate::skills::load_skill(&skill_path).unwrap();
        app.discovered_skills
            .skills
            .insert("review".to_string(), skill.clone());
        app.skills.skills.insert("review".to_string(), skill);
        let mut ui_state = state::MissionControlState::default();

        app.submit("/skills".to_string(), &mut ui_state, &receiver, test_area());
        assert!(ui_state.skills_modal_visible());
        assert!(ui_state.modals.skills_modal.as_ref().unwrap().rows[0].enabled);

        app.set_skill_enabled("review", false, &mut ui_state);
        assert!(!app.skills.skills.contains_key("review"));
        assert_eq!(
            crate::config::disabled_skill_names(&app.config.paths).unwrap(),
            std::collections::BTreeSet::from(["review".to_string()])
        );

        let mut fresh_state = state::MissionControlState::default();
        app.open_skills_modal(&mut fresh_state, test_area());
        assert!(!fresh_state.modals.skills_modal.as_ref().unwrap().rows[0].enabled);
    }

    #[test]
    fn sessions_command_opens_modal_without_provider_submission() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("saved-session").unwrap();
        session
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                session.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({}),
            ))
            .unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();

        app.submit(
            "/sessions".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );

        assert!(ui_state.session_picker_visible());
        assert_eq!(
            ui_state.modals.session_picker.as_ref().unwrap().rows.len(),
            1
        );
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn sessions_command_rejects_arguments_without_provider_submission() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();
        app.submit(
            "/sessions extra".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );
        assert_eq!(ui_state.status, "usage: /sessions");
        assert!(!ui_state.session_picker_visible());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn sessions_command_rejects_while_run_active() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        let mut ui_state = state::MissionControlState::default();
        app.submit(
            "/sessions".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );
        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message) if message == "cannot switch sessions while a prompt is running"
        ));
    }

    #[test]
    fn cancelling_session_picker_preserves_active_session() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let active = manager.open("active-session").unwrap();
        let target = manager.open("target-session").unwrap();
        active
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                active.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({}),
            ))
            .unwrap();
        target
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                target.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({}),
            ))
            .unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let app = test_app_with_active_session(&temp, sender, Some(active.clone()));
        let mut ui_state = state::MissionControlState::default();
        ui_state.open_session_picker(
            vec![state::SessionPickerRow {
                id: target.id().to_string(),
                label: target.id().to_string(),
                is_current: false,
                preview: None,
            }],
            1,
        );

        let action = input::handle_key(
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Esc,
                crossterm::event::KeyModifiers::NONE,
            ),
            &mut ui_state,
        );

        assert_eq!(action, input::InputAction::None);
        assert!(!ui_state.session_picker_visible());
        assert_eq!(app.state.active_session_id(), Some(active.id()));
    }

    #[test]
    fn selected_session_is_used_for_next_provider_run() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let active = manager.open("active-session").unwrap();
        let target = manager.open("target-session").unwrap();
        active
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                active.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"seed":"active"}),
            ))
            .unwrap();
        target
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                target.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"seed":"target"}),
            ))
            .unwrap();
        let active_before = active.read_events().unwrap().len();
        let target_before = target.read_events().unwrap().len();
        let (sender, receiver) = bounded::<TuiEvent>(8);
        let mut app = test_app_with_active_session(&temp, sender, Some(active.clone()));
        let mut ui_state = state::MissionControlState::default();

        execute_switch_session_command(&mut app.state, &mut ui_state, target.id(), &receiver)
            .unwrap();
        app.submit(
            "next prompt".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
        );

        assert_eq!(app.state.active_session_id(), Some(target.id()));
        assert_eq!(active.read_events().unwrap().len(), active_before);
        let target_events = target.read_events().unwrap();
        assert_eq!(target_events.len(), target_before + 1);
        assert_eq!(target_events.last().unwrap().session_id, target.id());
        assert_eq!(target_events.last().unwrap().event_type, "diagnostic");
    }

    #[test]
    fn bang_prompt_submit_starts_bash_worker_without_provider_auth() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(32);
        let mut app = test_app_with_active_session(&temp, sender, Some(session.clone()));
        app.state.auth_state = crate::config::AuthState::Missing {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
        };
        let mut ui_state = state::MissionControlState::default();
        let mut pacer = VisualPacer::default();

        let accepted = app.submit_with_pacer(
            "!printf hi".to_string(),
            &mut ui_state,
            &receiver,
            test_area(),
            &mut pacer,
        );

        assert!(accepted);
        assert_eq!(ui_state.status, "bash-mode: running command…");
        assert!(app.active_run);

        if let Some(worker) = app.worker.take() {
            worker.handle.join().unwrap();
        }
        let result = drain_tui_events(&receiver, &mut ui_state);

        assert!(result.run_finished);
        assert!(
            !ui_state
                .transcript
                .iter()
                .any(|line| line.starts_with("you: ")),
            "transcript: {:?}",
            ui_state.transcript
        );
        assert!(
            ui_state
                .transcript
                .iter()
                .any(|line| line == "bash: printf hi"),
            "transcript: {:?}",
            ui_state.transcript
        );
        assert!(
            ui_state
                .transcript
                .iter()
                .any(|line| line.starts_with("tool: ✓ bash")),
            "transcript: {:?}",
            ui_state.transcript
        );
        assert!(
            ui_state
                .transcript
                .iter()
                .all(|line| !line.contains("provider not configured"))
        );
        let events = session.read_events().unwrap();
        assert!(events.is_empty(), "events: {events:?}");
    }
}
