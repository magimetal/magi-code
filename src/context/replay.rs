use crate::{
    agent::{
        recovery::{DANGLING_TOOL_INTENT_PROMPT, DANGLING_TOOL_INTENT_REASON},
        steering::STEERING_HEADER,
    },
    output::redact_sensitive_text,
    providers::{ChatMessage, ProviderConversationItem, ProviderToolResult},
    sessions::{
        BoundedReadError, Session, SessionEvent, SessionEventKind, SessionReadDiagnostic,
        SessionReadStats, TurnStatus, latest_valid_compaction_checkpoint_for_replay,
    },
    tools::skill_provenance::validated_skill_reads,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use super::{canonical_json, event_line, is_local_only_session_event};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConversationReplay {
    pub items: Vec<ProviderConversationItem>,
    pub legacy_lossy_events: Vec<String>,
    pub session_read_diagnostics: Vec<SessionReadDiagnostic>,
    pub replay_diagnostics: Vec<String>,
    pub warnings: Vec<String>,
    pub(crate) task_scope: Result<Option<crate::sessions::task_scope::TaskScope>, String>,
}

pub(super) struct ConversationReplayLoad {
    pub replay: ConversationReplay,
    pub read: SessionReadStats,
    pub events_parsed: usize,
    pub events_before_cutoff: usize,
    pub events_after_cutoff: usize,
}

pub(crate) const REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT: usize = 24_000;
pub(crate) const REPLAY_JSONL_MAX_LINES: usize = 100_000;
pub(crate) const REPLAY_JSONL_MAX_BYTES: usize = 32 * 1024 * 1024;
const UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT: usize = 128_000;
const FAILED_TURN_RECOVERY_SUMMARY_CHAR_LIMIT: usize = 12_000;
const FAILED_TURN_RECOVERY_FIELD_CHAR_LIMIT: usize = 4_000;
const FAILED_TURN_RECOVERY_TOOL_OUTPUT_CHAR_LIMIT: usize = 3_000;
const CHILD_SESSION_RECOVERY_MAX_LINES: usize = 200;
const CHILD_SESSION_RECOVERY_MAX_BYTES: usize = 128 * 1024;

const MAX_SESSION_ID_MISMATCH_DIAGNOSTICS: usize = 64;

fn sanitize_provider_response_item(mut item: Value) -> Value {
    fn remove_encrypted_content(value: &mut Value) {
        match value {
            Value::Object(object) => {
                object.remove("encrypted_content");
                for child in object.values_mut() {
                    remove_encrypted_content(child);
                }
            }
            Value::Array(items) => {
                for item in items {
                    remove_encrypted_content(item);
                }
            }
            _ => {}
        }
    }

    remove_encrypted_content(&mut item);
    item
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ConversationReplayLimits {
    pub(crate) max_lines: usize,
    pub(crate) max_bytes: usize,
}

impl Default for ConversationReplayLimits {
    fn default() -> Self {
        Self {
            max_lines: REPLAY_JSONL_MAX_LINES,
            max_bytes: REPLAY_JSONL_MAX_BYTES,
        }
    }
}

pub(crate) fn build_conversation_replay(
    session: Option<&Session>,
) -> anyhow::Result<ConversationReplay> {
    build_conversation_replay_with_limits(session, ConversationReplayLimits::default())
}

pub(crate) fn build_conversation_replay_with_limits(
    session: Option<&Session>,
    limits: ConversationReplayLimits,
) -> anyhow::Result<ConversationReplay> {
    let Some(session) = session else {
        return Ok(empty_conversation_replay());
    };
    Ok(build_conversation_replay_with_limits_and_stats(session, limits)?.replay)
}

fn empty_conversation_replay() -> ConversationReplay {
    ConversationReplay {
        items: Vec::new(),
        legacy_lossy_events: Vec::new(),
        session_read_diagnostics: Vec::new(),
        replay_diagnostics: Vec::new(),
        warnings: Vec::new(),
        task_scope: Ok(None),
    }
}

pub(super) fn build_conversation_replay_with_read_stats(
    session: &Session,
) -> anyhow::Result<ConversationReplayLoad> {
    build_conversation_replay_with_limits_and_stats(session, ConversationReplayLimits::default())
}

fn build_conversation_replay_with_limits_and_stats(
    session: &Session,
    limits: ConversationReplayLimits,
) -> anyhow::Result<ConversationReplayLoad> {
    let (tolerant, read_stats) = session
        .read_events_tolerant_bounded_with_stats(limits.max_lines, limits.max_bytes)
        .map_err(map_replay_read_error)?;
    // Keep this metric tied to the parsed durable source; replay filtering is separate.
    let events_parsed = tolerant.events.len();
    let replay_diagnostics = session_id_mismatch_diagnostics(session.id(), &tolerant.events);
    let start_index = latest_valid_compaction_checkpoint_for_replay(session.id(), &tolerant.events)
        .0
        .map(|checkpoint| checkpoint.cutoff_event_count)
        .unwrap_or(0)
        .min(events_parsed);
    let sessions_root = session.path().parent().map(Path::to_path_buf);
    let mut replay = build_conversation_replay_from_events_with_diagnostics(
        session.id(),
        &tolerant.events,
        replay_diagnostics,
        sessions_root.as_deref(),
    );
    replay.session_read_diagnostics = tolerant.diagnostics;
    if !replay.session_read_diagnostics.is_empty()
        && replay.task_scope.as_ref().is_ok_and(Option::is_some)
    {
        replay.task_scope =
            Err("Unreadable delegated session control history; execution blocked".to_string());
    }
    Ok(ConversationReplayLoad {
        replay,
        read: read_stats,
        events_parsed,
        events_before_cutoff: start_index,
        events_after_cutoff: events_parsed.saturating_sub(start_index),
    })
}

pub(super) fn map_replay_read_error(error: anyhow::Error) -> anyhow::Error {
    if error.downcast_ref::<BoundedReadError>().is_some() {
        anyhow::anyhow!(
            "session replay exceeded bounded history budget; durable session history was preserved; start /new and inspect or back up session data"
        )
    } else {
        error
    }
}

pub(crate) fn build_conversation_replay_from_events(
    session_id: &str,
    events: &[SessionEvent],
) -> ConversationReplay {
    build_conversation_replay_from_events_with_sessions_root(session_id, events, None)
}

fn build_conversation_replay_from_events_with_sessions_root(
    session_id: &str,
    events: &[SessionEvent],
    sessions_root: Option<&Path>,
) -> ConversationReplay {
    let replay_diagnostics = session_id_mismatch_diagnostics(session_id, events);
    build_conversation_replay_from_events_with_diagnostics(
        session_id,
        events,
        replay_diagnostics,
        sessions_root,
    )
}

fn session_id_mismatch_diagnostics(session_id: &str, events: &[SessionEvent]) -> Vec<String> {
    let mut diagnostics = Vec::new();
    let mut omitted_diagnostics = 0usize;
    for (event_index, event) in events.iter().enumerate() {
        if event.session_id == session_id {
            continue;
        }
        if diagnostics.len() < MAX_SESSION_ID_MISMATCH_DIAGNOSTICS {
            diagnostics.push(format!(
                "skipped session replay event at event_index={event_index}: session_id_mismatch"
            ));
        } else {
            omitted_diagnostics = omitted_diagnostics.saturating_add(1);
        }
    }
    if omitted_diagnostics != 0 {
        if diagnostics.len() == MAX_SESSION_ID_MISMATCH_DIAGNOSTICS {
            diagnostics.pop();
            omitted_diagnostics = omitted_diagnostics.saturating_add(1);
        }
        diagnostics.push(format!(
            "omitted {omitted_diagnostics} additional session_id_mismatch diagnostics after cap of {MAX_SESSION_ID_MISMATCH_DIAGNOSTICS}"
        ));
    }
    diagnostics
}

fn build_conversation_replay_from_events_with_diagnostics(
    session_id: &str,
    events: &[SessionEvent],
    mut replay_diagnostics: Vec<String>,
    sessions_root: Option<&Path>,
) -> ConversationReplay {
    let mut builder = ConversationReplayBuilder {
        sessions_root: sessions_root.map(Path::to_path_buf),
        ..ConversationReplayBuilder::default()
    };
    // Compaction cutoffs use raw event positions, so filter foreign events only afterward.
    let (checkpoint, checkpoint_diagnostics) =
        latest_valid_compaction_checkpoint_for_replay(session_id, events);
    replay_diagnostics.extend(checkpoint_diagnostics);
    let start_index = checkpoint
        .as_ref()
        .map(|checkpoint| checkpoint.cutoff_event_count)
        .unwrap_or(0);
    if let Some(checkpoint) = checkpoint {
        builder.push_compaction_summary(&checkpoint.summary);
        if let Some(note) = crate::sessions::effects::ExecutionEffects::from_checkpoint(
            events[checkpoint.event_index]
                .payload
                .get("execution_effects"),
        )
        .provider_note()
        {
            builder
                .items
                .push(ProviderConversationItem::Message(ChatMessage::user(note)));
        }
    }
    let assessments = crate::prompt_injection_protection::RecordedAssessments::new(events);
    for (index, event) in events.iter().enumerate().skip(start_index) {
        if event.session_id == session_id {
            builder.push_event(event, assessments.for_result(index));
        }
    }
    builder.finish();
    replay_diagnostics.extend(builder.replay_diagnostics);
    ConversationReplay {
        items: builder.items,
        legacy_lossy_events: builder.legacy_lossy_events,
        session_read_diagnostics: Vec::new(),
        replay_diagnostics,
        warnings: builder.warnings,
        task_scope: crate::sessions::task_scope::from_events(session_id, events),
    }
}

#[derive(Default)]
struct ConversationReplayBuilder {
    items: Vec<ProviderConversationItem>,
    legacy_lossy_events: Vec<String>,
    replay_diagnostics: Vec<String>,
    warnings: Vec<String>,
    pending_assistant: String,
    assistant_segment_start: usize,
    exact_provider_call_ids: std::collections::HashSet<String>,
    pending_tool_call_ids: std::collections::HashSet<String>,
    active_turn: Option<ReplayTurn>,
    sessions_root: Option<PathBuf>,
}

#[derive(Default)]
struct ReplayTurn {
    items: Vec<ProviderConversationItem>,
    saw_completed_assistant: bool,
    saw_provider_success_completion: bool,
    saw_provider_failure_diagnostic: bool,
    saw_turn_incomplete_marker: bool,
    saw_turn_cancelled_marker: bool,
    saw_turn_failed_marker: bool,
    saw_turn_compaction_marker: bool,
    saw_turn_complete_marker: bool,
    provider_failure_categories: Vec<&'static str>,
    abort_recoveries: Vec<AbortRecovery>,
    provider_visible_chars: usize,
    original_provider_visible_chars: usize,
    provider_activity_after_user: bool,
    cwd: Option<PathBuf>,
    tool_call_ids: std::collections::HashSet<String>,
    code_mode: super::code_mode::CodeModeRecovery,
}

#[derive(Default)]
struct AbortRecovery {
    observed_reasoning_delta: bool,
    unsafe_tool_call_progress: bool,
    reasoning_preview: Option<String>,
    partial_tool_call_summary: Option<String>,
}

impl ConversationReplayBuilder {
    fn push_compaction_summary(&mut self, summary: &str) {
        self.items.push(ProviderConversationItem::Message(ChatMessage::user(
            format!("Session compaction summary. Earlier session events are represented only by this summary:\n\n{summary}"),
        )));
    }

    fn push_event(&mut self, event: &SessionEvent, assessment: &Value) {
        if let Some(turn) = self.active_turn.as_mut() {
            turn.code_mode.observe(event);
        }
        match event.kind() {
            Some(SessionEventKind::AssistantChunk) => {
                if let Some(text) = event.payload.get("text").and_then(Value::as_str) {
                    if !text.trim().is_empty() {
                        self.pending_assistant.push_str(text);
                    }
                } else {
                    self.push_legacy_note(event);
                }
            }
            Some(SessionEventKind::AssistantOutput) => {
                if let Some(text) = event.payload.get("text").and_then(Value::as_str) {
                    if let Some(turn) = self.active_turn.as_mut() {
                        turn.saw_completed_assistant = true;
                    }
                    self.reconcile_assistant_text(text, self.assistant_segment_start, false);
                    self.start_assistant_segment();
                } else {
                    self.push_legacy_note(event);
                }
            }
            Some(SessionEventKind::UserInput) => {
                self.flush_assistant_chunks();
                self.assistant_segment_start = 0;
                if self.user_input_continues_active_turn(event) {
                    self.start_assistant_segment();
                    if let Some(text) = event.payload.get("text").and_then(Value::as_str) {
                        self.push_message(ChatMessage::user(text));
                    } else {
                        self.push_legacy_note(event);
                    }
                    return;
                }
                self.finalize_active_turn(false);
                self.active_turn = Some(ReplayTurn {
                    cwd: Some(event.cwd.clone()),
                    ..ReplayTurn::default()
                });
                if let Some(selection) =
                    ProviderConversationItem::reasoning_selection_from_payload(&event.payload)
                {
                    self.push_replay_item(selection);
                }
                if let Some(text) = event.payload.get("text").and_then(Value::as_str) {
                    self.push_message(ChatMessage::user(text));
                } else {
                    self.push_legacy_note(event);
                }
            }
            Some(SessionEventKind::ProviderResponseItem) => {
                self.flush_assistant_chunks();
                if let Some(item) = event
                    .payload
                    .get("item")
                    .cloned()
                    .map(sanitize_provider_response_item)
                {
                    let item_type = item.get("type").and_then(Value::as_str);
                    if item_type == Some("function_call")
                        && let Some(call_id) = item.get("call_id").and_then(Value::as_str)
                    {
                        self.register_tool_call_id(call_id);
                    }
                    if item_type == Some("function_call_output") {
                        let Some(call_id) = item.get("call_id").and_then(Value::as_str) else {
                            self.push_legacy_note(event);
                            return;
                        };
                        if !self.pending_tool_call_ids.remove(call_id) {
                            self.replay_diagnostics.push(format!(
                                "downgraded_orphan_provider_tool_result call_id={}",
                                sanitize_recovery_text(call_id, 256)
                            ));
                            self.push_legacy_note(event);
                            return;
                        }
                        self.start_assistant_segment();
                    }
                    if provider_response_item_is_success_completion(&item)
                        && let Some(turn) = self.active_turn.as_mut()
                    {
                        turn.saw_provider_success_completion = true;
                    }
                    self.push_replay_item(ProviderConversationItem::ResponseItem(item));
                } else {
                    self.push_legacy_note(event);
                }
            }
            Some(SessionEventKind::ToolCall) => {
                self.flush_assistant_chunks();
                self.push_tool_call(event);
            }
            Some(SessionEventKind::ToolResult) => {
                self.flush_assistant_chunks();
                self.push_tool_result(event, assessment);
                self.start_assistant_segment();
            }
            Some(SessionEventKind::ProviderContextItem) => {
                self.flush_assistant_chunks();
                self.push_provider_context_item(event);
            }
            Some(SessionEventKind::Rewind) => {
                self.flush_assistant_chunks();
                if let Some(content) = crate::checkpoints::replay_rewind_context(&event.payload) {
                    self.push_message(ChatMessage::user(content));
                } else {
                    self.push_legacy_note(event);
                }
            }
            Some(SessionEventKind::Compaction | SessionEventKind::ReasoningSummary) => {}
            Some(SessionEventKind::AbortRecovery) => {
                if let Some(turn) = self.active_turn.as_mut() {
                    turn.abort_recoveries
                        .push(abort_recovery_from_payload(&event.payload));
                }
            }
            Some(SessionEventKind::SkillSuggestion) => {
                if self.active_turn.is_some()
                    && let Some(hint) = event.payload.get("hint").and_then(Value::as_str)
                    && !hint.trim().is_empty()
                {
                    self.push_message(ChatMessage::user(hint));
                }
            }
            Some(SessionEventKind::TurnStatus) => {
                if let Some(payload) = event.turn_status_payload()
                    && let Some(turn) = self.active_turn.as_mut()
                {
                    let restore_assistant_text = match payload.status {
                        TurnStatus::Incomplete => {
                            turn.saw_turn_incomplete_marker = true;
                            false
                        }
                        TurnStatus::Cancelled => {
                            turn.saw_turn_cancelled_marker = true;
                            true
                        }
                        TurnStatus::Failed => {
                            turn.saw_turn_failed_marker = true;
                            true
                        }
                        TurnStatus::CompactionRequired => {
                            turn.saw_turn_compaction_marker = true;
                            true
                        }
                        TurnStatus::Complete => {
                            turn.saw_turn_complete_marker = true;
                            true
                        }
                    };
                    if restore_assistant_text
                        && let Some(text) = payload.assistant_text.as_deref()
                        && !text.trim().is_empty()
                    {
                        self.reconcile_assistant_text(text, 0, true);
                    }
                }
            }
            _ if is_local_only_session_event(event) => {
                if let Some(category) = diagnostic_provider_failure_category(event)
                    && let Some(turn) = self.active_turn.as_mut()
                {
                    turn.saw_provider_failure_diagnostic = true;
                    if !turn.provider_failure_categories.contains(&category) {
                        turn.provider_failure_categories.push(category);
                    }
                }
            }
            _ => {
                self.flush_assistant_chunks();
                self.push_legacy_note(event);
            }
        }
    }

    fn finish(&mut self) {
        self.flush_assistant_chunks();
        self.finalize_active_turn(true);
    }

    fn user_input_continues_active_turn(&self, event: &SessionEvent) -> bool {
        let Some(text) = event.payload.get("text").and_then(Value::as_str) else {
            return false;
        };
        let is_steering = text.starts_with(STEERING_HEADER);
        if !(is_steering || auto_recovery_continue(event)) {
            return false;
        }
        self.active_turn.as_ref().is_some_and(|turn| {
            turn.provider_activity_after_user
                && (is_steering || !turn.saw_completed_assistant)
                && !turn.saw_provider_success_completion
                && !turn.saw_provider_failure_diagnostic
                && !turn.saw_turn_incomplete_marker
                && !turn.saw_turn_cancelled_marker
                && !turn.saw_turn_failed_marker
                && !turn.saw_turn_compaction_marker
                && !turn.saw_turn_complete_marker
        })
    }

    fn finalize_active_turn(&mut self, eof: bool) {
        let Some(turn) = self.active_turn.take() else {
            return;
        };
        for call_id in &turn.tool_call_ids {
            self.pending_tool_call_ids.remove(call_id);
            self.exact_provider_call_ids.remove(call_id);
        }
        let turn_incomplete = turn.saw_turn_incomplete_marker;
        let turn_partial_terminal = turn.saw_turn_cancelled_marker
            || turn.saw_turn_failed_marker
            || turn.saw_turn_compaction_marker;
        let committed = turn.saw_completed_assistant
            || turn.saw_provider_success_completion
            || turn.saw_turn_complete_marker;
        let oversized =
            turn.original_provider_visible_chars > UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT;
        let unsafe_tool_call_repair_failure = turn_has_unsafe_tool_call_progress(&turn);
        let nested_recovery = turn
            .code_mode
            .pending_items(committed || turn_partial_terminal);
        if committed {
            self.items.extend(turn.items);
        } else if turn.provider_activity_after_user {
            if turn_partial_terminal {
                self.items
                    .extend(safe_durable_pre_failure_items(&turn.items));
                if unsafe_tool_call_repair_failure {
                    self.replay_diagnostics.push(format!(
                        "replayed_partial_historical_turn_without_recovery_summary unsafe_tool_call_progress=true cancelled={} failed={} chars={}",
                        turn.saw_turn_cancelled_marker,
                        turn.saw_turn_failed_marker,
                        turn.original_provider_visible_chars
                    ));
                }
                if !unsafe_tool_call_repair_failure
                    && turn_needs_recovery_summary(&turn, self.sessions_root.as_deref())
                    && let Some(summary) = failed_turn_recovery_summary(
                        &turn,
                        oversized,
                        self.sessions_root.as_deref(),
                    )
                {
                    let summary_chars = summary.chars().count();
                    self.items
                        .push(ProviderConversationItem::Message(ChatMessage::user(
                            summary,
                        )));
                    self.replay_diagnostics.push(format!(
                        "recovered_partial_historical_turn cancelled={} failed={} chars={} summary_chars={}",
                        turn.saw_turn_cancelled_marker,
                        turn.saw_turn_failed_marker,
                        turn.original_provider_visible_chars,
                        summary_chars
                    ));
                }
                self.replay_diagnostics.push(format!(
                    "replayed_partial_historical_turn cancelled={} failed={} chars={}",
                    turn.saw_turn_cancelled_marker,
                    turn.saw_turn_failed_marker,
                    turn.original_provider_visible_chars
                ));
            } else if turn.saw_provider_failure_diagnostic {
                if let Some(summary) =
                    failed_turn_recovery_summary(&turn, oversized, self.sessions_root.as_deref())
                {
                    let summary_chars = summary.chars().count();
                    self.items
                        .push(ProviderConversationItem::Message(ChatMessage::user(
                            summary,
                        )));
                    self.replay_diagnostics.push(format!(
                        "recovered_failed_historical_turn provider_failure=true oversized={} chars={} limit={} summary_chars={}",
                        oversized,
                        turn.original_provider_visible_chars,
                        UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT,
                        summary_chars
                    ));
                } else {
                    self.replay_diagnostics.push(format!(
                        "skipped_failed_historical_turn provider_failure=true oversized={} chars={} limit={}",
                        oversized,
                        turn.original_provider_visible_chars,
                        UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT
                    ));
                }
            } else if oversized {
                self.replay_diagnostics.push(format!(
                    "skipped_failed_historical_turn provider_failure=false oversized=true chars={} limit={}",
                    turn.original_provider_visible_chars,
                    UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT
                ));
            } else if eof {
                self.replay_diagnostics.push(format!(
                    "dropped_uncommitted_eof_provider_activity chars={}",
                    turn.original_provider_visible_chars
                ));
            }
            if eof
                && !turn.saw_provider_failure_diagnostic
                && !oversized
                && !turn_incomplete
                && !turn_partial_terminal
            {
                self.items.extend(pending_user_only_items(&turn.items));
            } else if turn_incomplete {
                self.replay_diagnostics.push(format!(
                    "dropped_incomplete_historical_turn provider_activity_after_user=true chars={}",
                    turn.original_provider_visible_chars
                ));
            }
        } else if turn_incomplete {
            self.replay_diagnostics
                .push("dropped_incomplete_historical_user_only_turn".to_string());
        } else if turn_partial_terminal && !turn.abort_recoveries.is_empty() {
            if turn_has_unsafe_tool_call_progress(&turn) {
                self.items.extend(pending_user_only_items(&turn.items));
                self.replay_diagnostics.push(format!(
                    "replayed_partial_historical_user_only_turn_without_recovery_summary unsafe_tool_call_progress=true cancelled={} failed={}",
                    turn.saw_turn_cancelled_marker, turn.saw_turn_failed_marker
                ));
            } else if let Some(summary) =
                failed_turn_recovery_summary(&turn, oversized, self.sessions_root.as_deref())
            {
                self.items
                    .push(ProviderConversationItem::Message(ChatMessage::user(
                        summary,
                    )));
                self.replay_diagnostics.push(format!(
                    "recovered_partial_historical_user_only_turn cancelled={} failed={}",
                    turn.saw_turn_cancelled_marker, turn.saw_turn_failed_marker
                ));
            }
        } else if turn.saw_provider_failure_diagnostic || oversized {
            self.replay_diagnostics.push(format!(
                "skipped_failed_historical_user_only_turn provider_failure={} oversized={} chars={} limit={}",
                turn.saw_provider_failure_diagnostic,
                oversized,
                turn.original_provider_visible_chars,
                UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT
            ));
        } else {
            self.items.extend(turn.items);
        }
        self.items.extend(nested_recovery);
    }

    fn push_message(&mut self, message: ChatMessage) {
        self.push_replay_item(ProviderConversationItem::Message(message));
    }

    fn push_replay_item(&mut self, item: ProviderConversationItem) {
        if let Some(turn) = self.active_turn.as_mut() {
            if !matches!(
                item,
                ProviderConversationItem::Message(ChatMessage {
                    role: crate::providers::MessageRole::User,
                    ..
                }) | ProviderConversationItem::ReasoningSelection { .. }
            ) {
                turn.provider_activity_after_user = true;
            }
            let visible_chars = replay_item_visible_chars(&item);
            turn.provider_visible_chars = turn.provider_visible_chars.saturating_add(visible_chars);
            turn.original_provider_visible_chars = turn
                .original_provider_visible_chars
                .saturating_add(visible_chars);
            turn.items.push(item);
        } else {
            self.items.push(item);
        }
    }

    fn start_assistant_segment(&mut self) {
        self.assistant_segment_start = self
            .active_turn
            .as_ref()
            .map_or(self.items.len(), |turn| turn.items.len());
    }

    // Full output covers one provider segment; terminal text covers the entire turn.
    // Only cumulative terminal text includes the producer's inter-segment separator.
    fn reconcile_assistant_text(&mut self, text: &str, start: usize, cumulative: bool) {
        if text.trim().is_empty() {
            return;
        }
        // Pending chunks belong after the most recent tool boundary. Materialize them
        // before matching cumulative text so an earlier message cannot absorb them.
        self.flush_assistant_chunks();
        let items = self
            .active_turn
            .as_mut()
            .map_or(&mut self.items, |turn| &mut turn.items);
        let mut remaining = text;
        let item_count = items.len();
        for (index, item) in items.iter_mut().enumerate().skip(start) {
            if let ProviderConversationItem::Message(message) = item
                && message.role == crate::providers::MessageRole::Assistant
            {
                let Some(suffix) = remaining.strip_prefix(&message.content) else {
                    // Conflicting durable text cannot safely be assigned across tool boundaries.
                    return;
                };
                if index + 1 == item_count {
                    message.content = remaining.to_string();
                    remaining = "";
                } else {
                    remaining = if cumulative {
                        suffix.strip_prefix("\n\n").unwrap_or(suffix)
                    } else {
                        suffix
                    };
                }
            }
        }
        if let Some(turn) = self.active_turn.as_mut() {
            turn.provider_visible_chars = turn.items.iter().map(replay_item_visible_chars).sum();
            turn.original_provider_visible_chars = turn.provider_visible_chars;
        }
        self.pending_assistant = remaining.to_string();
        self.flush_assistant_chunks();
    }

    fn flush_assistant_chunks(&mut self) {
        if self.pending_assistant.trim().is_empty() {
            self.pending_assistant.clear();
            return;
        }
        let text = std::mem::take(&mut self.pending_assistant);
        self.push_message(ChatMessage::assistant(text));
    }

    fn register_tool_call_id(&mut self, call_id: &str) {
        self.exact_provider_call_ids.insert(call_id.to_string());
        self.pending_tool_call_ids.insert(call_id.to_string());
        if let Some(turn) = self.active_turn.as_mut() {
            turn.tool_call_ids.insert(call_id.to_string());
        }
    }

    fn push_tool_call(&mut self, event: &SessionEvent) {
        let Some(call_id) = event.payload.get("id").and_then(Value::as_str) else {
            self.push_legacy_note(event);
            return;
        };
        if call_id.trim().is_empty() || self.exact_provider_call_ids.contains(call_id) {
            return;
        }
        let Some(name) = event.payload.get("name").and_then(Value::as_str) else {
            self.push_legacy_note(event);
            return;
        };
        let arguments = event
            .payload
            .get("arguments")
            .cloned()
            .unwrap_or(Value::Null);
        self.register_tool_call_id(call_id);
        self.push_replay_item(ProviderConversationItem::ResponseItem(json!({
            "type": "function_call",
            "call_id": call_id,
            "name": name,
            "arguments": arguments_json_text(&arguments),
            "status": "completed",
        })));
    }

    fn push_tool_result(&mut self, event: &SessionEvent, assessment: &Value) {
        let Some(call_id) = event.payload.get("call_id").and_then(Value::as_str) else {
            self.push_legacy_note(event);
            return;
        };
        if call_id.trim().is_empty() {
            self.push_legacy_note(event);
            return;
        }
        if !self.pending_tool_call_ids.remove(call_id) {
            self.replay_diagnostics.push(format!(
                "downgraded_orphan_session_tool_result call_id={}",
                sanitize_recovery_text(call_id, 256)
            ));
            self.push_legacy_note(event);
            return;
        }
        let result = &event.payload["result"];
        let output = result
            .get("content")
            .and_then(Value::as_str)
            .or_else(|| result.get("output").and_then(Value::as_str));
        let Some(output) = output else {
            self.push_legacy_note(event);
            return;
        };
        let tool_name = result
            .get("tool_name")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let success = result
            .get("success")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if assessment.is_null() {
            const WARNING: &str = "History contains tool output without recorded prompt-injection policy; replay preserves it without claiming assessment. Start a new session if that history is untrusted.";
            if !self.warnings.iter().any(|message| message == WARNING) {
                self.warnings.push(WARNING.into());
            }
        }
        let protected_output =
            crate::prompt_injection_protection::replay_projection(output, assessment);
        let projection_changed_output = protected_output
            .as_deref()
            .is_some_and(|protected| protected != output);
        let output = protected_output.as_deref().unwrap_or(output);
        let original_chars = output.chars().count();
        let mut output = compact_historical_tool_output(output, &tool_name, success);
        if tool_name == "code_mode"
            && (projection_changed_output || original_chars > REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT)
            && let Some(summary) = result.pointer("/metadata/code_mode_execution")
        {
            output.push_str("\nHost-owned Code Mode execution evidence and warnings:\n");
            output.push_str(&summary.to_string());
        }
        let skill_reads = if original_chars <= REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT {
            validated_skill_reads(
                &tool_name,
                success,
                output.as_str(),
                result.get("metadata").unwrap_or(&Value::Null),
            )
        } else {
            Vec::new()
        };
        if original_chars > REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT {
            self.replay_diagnostics.push(format!(
                "compacted_historical_tool_result_output tool={tool_name} success={success} chars={original_chars} limit={REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT}"
            ));
        }
        self.push_tool_result_item(
            ProviderToolResult {
                call_id: call_id.to_string(),
                tool_name,
                success,
                output,
                skill_reads,
            },
            original_chars,
        );
    }

    fn push_provider_context_item(&mut self, event: &SessionEvent) {
        let role = event.payload.get("role").and_then(Value::as_str);
        let Some(content) = event.payload.get("content").and_then(Value::as_str) else {
            self.push_legacy_note(event);
            return;
        };
        match role {
            Some("user") => self.push_message(ChatMessage::user(content)),
            _ => self.push_legacy_note(event),
        }
    }

    fn push_tool_result_item(&mut self, result: ProviderToolResult, original_chars: usize) {
        let item = ProviderConversationItem::ToolResult(result);
        if let Some(turn) = self.active_turn.as_mut() {
            turn.provider_activity_after_user = true;
            turn.provider_visible_chars = turn
                .provider_visible_chars
                .saturating_add(replay_item_visible_chars(&item));
            turn.original_provider_visible_chars = turn
                .original_provider_visible_chars
                .saturating_add(original_chars);
            turn.items.push(item);
        } else {
            self.items.push(item);
        }
    }

    fn push_legacy_note(&mut self, event: &SessionEvent) {
        let content = if event.kind() == Some(SessionEventKind::ToolResult)
            && event.payload["result"]["metadata"]["prompt_injection_protection"]["enforced"]
                .as_bool()
                == Some(true)
        {
            "Unmatched protected tool result withheld; raw event remains in local session history."
                .into()
        } else {
            event_line(event)
        };
        self.legacy_lossy_events.push(event.event_type.clone());
        self.push_replay_item(ProviderConversationItem::LegacyReplayNote {
            event_type: event.event_type.clone(),
            content,
        });
    }
}

fn auto_recovery_continue(event: &SessionEvent) -> bool {
    if event.payload.get("auto_recovery").and_then(Value::as_bool) != Some(true) {
        return false;
    }
    match event.payload.get("reason").and_then(Value::as_str) {
        Some("incomplete_semantic_progress_timeout") => {
            event.payload.get("text").and_then(Value::as_str) == Some("Continue")
        }
        Some(DANGLING_TOOL_INTENT_REASON) => {
            event.payload.get("text").and_then(Value::as_str) == Some(DANGLING_TOOL_INTENT_PROMPT)
        }
        _ => false,
    }
}

fn safe_durable_pre_failure_items(
    items: &[ProviderConversationItem],
) -> Vec<ProviderConversationItem> {
    let completed_call_ids = items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::ToolResult(result) => Some(result.call_id.as_str()),
            ProviderConversationItem::ResponseItem(value)
                if value.get("type").and_then(Value::as_str) == Some("function_call_output") =>
            {
                value.get("call_id").and_then(Value::as_str)
            }
            _ => None,
        })
        .collect::<std::collections::HashSet<_>>();

    items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::ReasoningSelection { .. } => Some(item.clone()),
            ProviderConversationItem::Message(message)
                if matches!(
                    message.role,
                    crate::providers::MessageRole::User | crate::providers::MessageRole::Assistant
                ) =>
            {
                Some(ProviderConversationItem::Message(message.clone()))
            }
            ProviderConversationItem::ResponseItem(value)
                if matches!(
                    value.get("type").and_then(Value::as_str),
                    Some("function_call" | "function_call_output")
                ) =>
            {
                let call_id = value.get("call_id").and_then(Value::as_str)?;
                completed_call_ids
                    .contains(call_id)
                    .then(|| ProviderConversationItem::ResponseItem(value.clone()))
            }
            ProviderConversationItem::ToolResult(result)
                if completed_call_ids.contains(result.call_id.as_str()) =>
            {
                Some(item.clone())
            }
            _ => None,
        })
        .collect()
}

fn pending_user_only_items(items: &[ProviderConversationItem]) -> Vec<ProviderConversationItem> {
    items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::ReasoningSelection { .. } => Some(item.clone()),
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User =>
            {
                Some(ProviderConversationItem::Message(message.clone()))
            }
            _ => None,
        })
        .collect()
}

fn arguments_json_text(arguments: &Value) -> String {
    match arguments {
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}

fn provider_response_item_is_success_completion(item: &Value) -> bool {
    let item_type = item.get("type").and_then(Value::as_str);
    let status = item.get("status").and_then(Value::as_str);
    matches!(
        status,
        Some("completed" | "complete" | "succeeded" | "success")
    ) && matches!(
        item_type,
        Some("message" | "output_text" | "assistant_message")
    )
}

fn diagnostic_provider_failure_category(event: &SessionEvent) -> Option<&'static str> {
    if event.kind() != Some(SessionEventKind::Diagnostic) {
        return None;
    }
    let mut text = event.payload.to_string();
    text.make_ascii_lowercase();
    if [
        "request or response body error",
        "request body",
        "response body",
        "failed to read provider error body",
    ]
    .iter()
    .any(|needle| text.contains(needle))
    {
        return Some("provider_body_error");
    }
    if text.contains("response.failed") || text.contains("failed or incomplete response") {
        return Some("provider_response_failed");
    }
    if text.contains("response.incomplete") || text.contains("incomplete response") {
        return Some("provider_response_incomplete");
    }
    if text.contains("provider stream no semantic progress before timeout")
        || text.contains("provider stream idle timeout")
    {
        return Some("provider_stream_timeout");
    }
    if text.contains("provider stream ended") {
        return Some("provider_stream_ended");
    }
    None
}

fn abort_recovery_from_payload(payload: &Value) -> AbortRecovery {
    AbortRecovery {
        observed_reasoning_delta: payload
            .get("observed_reasoning_delta")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        unsafe_tool_call_progress: payload
            .get("unsafe_tool_call_progress")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        reasoning_preview: payload
            .get("reasoning_preview")
            .and_then(Value::as_str)
            .map(|text| sanitize_recovery_text(text, FAILED_TURN_RECOVERY_FIELD_CHAR_LIMIT)),
        partial_tool_call_summary: payload
            .get("partial_tool_call_summary")
            .and_then(Value::as_str)
            .map(|text| sanitize_recovery_text(text, 512)),
    }
}

fn turn_needs_recovery_summary(turn: &ReplayTurn, sessions_root: Option<&Path>) -> bool {
    !turn.abort_recoveries.is_empty()
        || failed_turn_tool_results(&turn.items)
            .iter()
            .any(|result| subagent_child_recovery_summary(&result.output, sessions_root).is_some())
        || !failed_turn_tool_calls_without_results(&turn.items).is_empty()
        || !failed_turn_legacy_notes(&turn.items).is_empty()
}

fn turn_has_unsafe_tool_call_progress(turn: &ReplayTurn) -> bool {
    turn.abort_recoveries
        .iter()
        .any(|recovery| recovery.unsafe_tool_call_progress)
}

fn failed_turn_recovery_summary(
    turn: &ReplayTurn,
    oversized: bool,
    sessions_root: Option<&Path>,
) -> Option<String> {
    if turn.items.is_empty() {
        return None;
    }
    let mut summary = String::new();
    summary.push_str(
        "Session recovery summary for failed historical turn; not exact structured replay.\n",
    );
    summary.push_str(
        "Completed paired tool calls/results are replayed; unpaired or unsafe structured progress is summarized as best-effort context only.\n",
    );
    if !turn.abort_recoveries.is_empty() {
        summary.push_str("Abort recovery facts:\n");
        for recovery in &turn.abort_recoveries {
            summary.push_str("- reasoning_delta_seen=");
            summary.push_str(&recovery.observed_reasoning_delta.to_string());
            summary.push_str(" unsafe_tool_call_progress=");
            summary.push_str(&recovery.unsafe_tool_call_progress.to_string());
            summary.push('\n');
            if let Some(preview) = &recovery.reasoning_preview {
                summary.push_str("  reasoning preview:\n");
                summary.push_str(&indent_recovery_block(&sanitize_recovery_text(
                    preview,
                    FAILED_TURN_RECOVERY_FIELD_CHAR_LIMIT,
                )));
            }
            if let Some(tool_summary) = &recovery.partial_tool_call_summary {
                summary.push_str("  tool progress: ");
                summary.push_str(&sanitize_recovery_text(tool_summary, 512));
                summary.push('\n');
            }
        }
    }
    if let Some(last_category) = turn.provider_failure_categories.last() {
        summary.push_str("Last diagnostic/error category: ");
        summary.push_str(last_category);
        summary.push('\n');
    }
    if !turn.provider_failure_categories.is_empty() {
        summary.push_str("Diagnostic categories: ");
        summary.push_str(&turn.provider_failure_categories.join(", "));
        summary.push('\n');
    }
    if let Some(cwd) = &turn.cwd {
        summary.push_str("CWD: ");
        summary.push_str(&sanitize_recovery_text(
            &cwd.display().to_string(),
            FAILED_TURN_RECOVERY_FIELD_CHAR_LIMIT,
        ));
        summary.push('\n');
    }

    let objectives = failed_turn_user_objectives(&turn.items);
    if !objectives.is_empty() {
        summary.push_str("User objective(s):\n");
        for objective in objectives {
            summary.push_str("- ");
            summary.push_str(&sanitize_recovery_text(
                &objective,
                FAILED_TURN_RECOVERY_FIELD_CHAR_LIMIT,
            ));
            summary.push('\n');
        }
    }

    let tool_results = failed_turn_tool_results(&turn.items);
    if !tool_results.is_empty() {
        summary.push_str("Tool/subagent results:\n");
        for result in tool_results {
            summary.push_str("- tool=");
            summary.push_str(&sanitize_recovery_text(&result.tool_name, 256));
            summary.push_str(" success=");
            summary.push_str(&result.success.to_string());
            summary.push('\n');
            let child_summary = subagent_child_recovery_summary(&result.output, sessions_root);
            if oversized {
                summary.push_str(
                    "  output: [omitted because failed turn exceeded recovery safety limit]\n",
                );
            } else if child_summary.is_some() {
                summary.push_str(
                    "  output: [omitted because child session recovery snapshot is available]\n",
                );
            } else {
                summary.push_str("  output:\n");
                summary.push_str(&indent_recovery_block(&sanitize_recovery_text(
                    &result.output,
                    FAILED_TURN_RECOVERY_TOOL_OUTPUT_CHAR_LIMIT,
                )));
            }
            if let Some(child_summary) = child_summary {
                summary.push_str(&child_summary);
            }
        }
    }
    let tool_calls_without_results = failed_turn_tool_calls_without_results(&turn.items);
    if !tool_calls_without_results.is_empty() {
        summary.push_str("Tool calls without recovered result:\n");
        for name in tool_calls_without_results {
            summary.push_str("- tool=");
            summary.push_str(&sanitize_recovery_text(&name, 256));
            summary.push('\n');
        }
    }

    let legacy_notes = failed_turn_legacy_notes(&turn.items);
    if !legacy_notes.is_empty() {
        summary.push_str("Downgraded/orphan session events:\n");
        for note in legacy_notes {
            summary.push_str("- ");
            summary.push_str(&sanitize_recovery_text(
                &note,
                FAILED_TURN_RECOVERY_FIELD_CHAR_LIMIT,
            ));
            summary.push('\n');
        }
    }

    summary.push_str(
        "Pending next action: Continue from this recovered context and the later user prompt.\n",
    );
    let summary = sanitize_recovery_text(&summary, FAILED_TURN_RECOVERY_SUMMARY_CHAR_LIMIT);
    if summary.trim().is_empty() {
        None
    } else {
        Some(summary)
    }
}

fn subagent_child_recovery_summary(output: &str, sessions_root: Option<&Path>) -> Option<String> {
    let sessions_root = sessions_root?;
    let value: Value = serde_json::from_str(output).ok()?;
    let results = value.get("results")?.as_array()?;
    let mut summary = String::new();
    for result in results {
        if result.get("status").and_then(Value::as_str) != Some("failed") {
            continue;
        }
        let Some(child) = child_session_file_recovery_snapshot(result, sessions_root) else {
            continue;
        };
        summary.push_str("  child session recovery snapshot:\n");
        summary.push_str(&indent_recovery_block(&child));
    }
    (!summary.trim().is_empty()).then_some(summary)
}

fn child_session_file_recovery_snapshot(result: &Value, sessions_root: &Path) -> Option<String> {
    let id = result
        .get("session_id")
        .and_then(Value::as_str)
        .or_else(|| {
            result
                .get("session_path")
                .and_then(Value::as_str)
                .and_then(|path| Path::new(path).file_stem())
                .and_then(std::ffi::OsStr::to_str)
        })?;
    crate::sessions::validate_session_id(id.to_string()).ok()?;
    let path = sessions_root.join("subagents").join(format!("{id}.jsonl"));
    let trusted_root = fs::canonicalize(sessions_root.join("subagents")).ok()?;
    let trusted_path = fs::canonicalize(&path).ok()?;
    if !trusted_path.starts_with(&trusted_root) {
        return None;
    }
    let persisted_path = result.get("session_path").and_then(Value::as_str)?;
    let persisted_path = fs::canonicalize(persisted_path).ok()?;
    if persisted_path != trusted_path {
        return None;
    }
    let lines = child_session_tail_lines(
        &trusted_path,
        CHILD_SESSION_RECOVERY_MAX_LINES,
        CHILD_SESSION_RECOVERY_MAX_BYTES,
    )?;

    let mut assistant_chunks = String::new();
    let mut authoritative_output = None;
    let mut abort_recoveries = Vec::new();
    for line in lines {
        let Ok(event) = serde_json::from_slice::<SessionEvent>(&line) else {
            continue;
        };
        if event.session_id != id {
            continue;
        }
        match event.kind() {
            Some(SessionEventKind::AssistantChunk) => {
                if let Some(text) = event.payload.get("text").and_then(Value::as_str)
                    && !text.trim().is_empty()
                {
                    assistant_chunks.push_str(text);
                }
            }
            Some(SessionEventKind::AssistantOutput) => {
                if let Some(text) = event.payload.get("text").and_then(Value::as_str)
                    && !text.trim().is_empty()
                {
                    authoritative_output = Some(text.to_string());
                }
            }
            Some(SessionEventKind::AbortRecovery) => {
                abort_recoveries.push(event.payload.to_string());
            }
            _ => {}
        }
    }
    let mut snapshot = authoritative_output.unwrap_or(assistant_chunks);
    for recovery in abort_recoveries {
        if !snapshot.is_empty() {
            snapshot.push('\n');
        }
        snapshot.push_str("abort recovery: ");
        snapshot.push_str(&recovery);
    }
    let snapshot = sanitize_recovery_text(&snapshot, FAILED_TURN_RECOVERY_FIELD_CHAR_LIMIT);
    (!snapshot.trim().is_empty()).then_some(snapshot)
}

fn child_session_tail_lines(
    path: &Path,
    max_lines: usize,
    max_bytes: usize,
) -> Option<Vec<Vec<u8>>> {
    if max_lines == 0 || max_bytes == 0 {
        return Some(Vec::new());
    }
    let mut file = fs::File::open(path).ok()?;
    // Incompatible child histories stay untouched and contribute no recovery lines.
    crate::sessions::ensure_supported_session_format(&file, "child").ok()?;
    let file_len = file.metadata().ok()?.len();
    let max_bytes_u64 = u64::try_from(max_bytes).ok()?;
    let start = file_len.saturating_sub(max_bytes_u64);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::with_capacity(usize::try_from(file_len - start).ok()?);
    file.take(max_bytes_u64).read_to_end(&mut bytes).ok()?;
    let lines = if start > 0 {
        bytes
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(&[][..], |index| &bytes[index + 1..])
    } else {
        bytes.as_slice()
    };
    Some(
        lines
            .split_inclusive(|byte| *byte == b'\n')
            .map(|line| line.strip_suffix(b"\n").unwrap_or(line).to_vec())
            .rev()
            .take(max_lines)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect(),
    )
}

fn failed_turn_user_objectives(items: &[ProviderConversationItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User =>
            {
                Some(message.content.clone())
            }
            _ => None,
        })
        .collect()
}

fn failed_turn_tool_results(items: &[ProviderConversationItem]) -> Vec<&ProviderToolResult> {
    items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::ToolResult(result) => Some(result),
            _ => None,
        })
        .collect()
}

fn failed_turn_tool_calls_without_results(items: &[ProviderConversationItem]) -> Vec<String> {
    let result_call_ids = items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::ToolResult(result) => Some(result.call_id.as_str()),
            _ => None,
        })
        .collect::<std::collections::HashSet<_>>();
    items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::ResponseItem(value)
                if value.get("type").and_then(Value::as_str) == Some("function_call") =>
            {
                let call_id = value
                    .get("call_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if result_call_ids.contains(call_id) {
                    None
                } else {
                    value
                        .get("name")
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                }
            }
            _ => None,
        })
        .collect()
}

fn failed_turn_legacy_notes(items: &[ProviderConversationItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::LegacyReplayNote {
                event_type,
                content,
            } => Some(format!("{event_type}: {content}")),
            _ => None,
        })
        .collect()
}

fn indent_recovery_block(text: &str) -> String {
    let mut indented = text
        .lines()
        .map(|line| format!("    {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    indented.push('\n');
    indented
}

fn sanitize_recovery_text(text: &str, char_limit: usize) -> String {
    let normalized = text
        .chars()
        .map(|ch| {
            if ch.is_control() && !matches!(ch, '\n' | '\t') {
                ' '
            } else {
                ch
            }
        })
        .collect::<String>();
    let redacted = redact_sensitive_text(normalized.trim());
    limit_recovery_chars(&redacted, char_limit)
}

fn limit_recovery_chars(text: &str, char_limit: usize) -> String {
    let char_count = text.chars().count();
    if char_count <= char_limit {
        return text.to_string();
    }
    let head = char_limit.saturating_sub(160);
    let prefix: String = text.chars().take(head).collect();
    format!(
        "{prefix}\n[recovery summary truncated: original_chars={char_count} limit={char_limit}]"
    )
}

fn replay_item_visible_chars(item: &ProviderConversationItem) -> usize {
    match item {
        ProviderConversationItem::ReasoningSelection { .. } => 0,
        ProviderConversationItem::Message(message) => message.content.chars().count(),
        ProviderConversationItem::ResponseItem(value) => canonical_json(value).chars().count(),
        ProviderConversationItem::ToolResult(result) => result.output.chars().count(),
        ProviderConversationItem::LegacyReplayNote { content, .. } => content.chars().count(),
    }
}

pub(crate) fn compact_historical_tool_output(
    output: &str,
    tool_name: &str,
    success: bool,
) -> String {
    let original_chars = output.chars().count();
    if original_chars <= REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT {
        return output.to_string();
    }

    let edge_chars = REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT / 4;
    let prefix: String = output.chars().take(edge_chars).collect();
    let suffix_start = output
        .char_indices()
        .nth_back(edge_chars.saturating_sub(1))
        .map(|(index, _)| index)
        .unwrap_or(output.len());
    let suffix = &output[suffix_start..];
    format!(
        "[historical replay compacted tool result: tool={tool_name} success={success} original_chars={original_chars} limit={REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT}]\n{prefix}\n[... historical replay output omitted ...]\n{suffix}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use serde_json::json;

    fn event(kind: SessionEventKind, payload: Value) -> SessionEvent {
        SessionEvent {
            event_type: kind.as_str().to_string(),
            timestamp: Utc::now(),
            session_id: "session".to_string(),
            cwd: PathBuf::from("/tmp/replay-test"),
            session_path: Some(PathBuf::from("/tmp/replay-test")),
            payload,
        }
    }

    fn event_for_session(session_id: &str, kind: SessionEventKind, payload: Value) -> SessionEvent {
        let mut event = event(kind, payload);
        event.session_id = session_id.to_string();
        event
    }

    #[test]
    fn legacy_ttsr_injection_event_stays_hidden_on_replay() {
        let line = r#"{"event_type":"ttsr_injection","timestamp":"2026-01-01T00:00:00Z","session_id":"session","cwd":"/tmp/replay-test","payload":{"schema_version":1,"turn_index":0,"request_sequence":0,"rule_source":"builtin","rule_pattern":"danger","matched_text_redacted":"[REDACTED]","reminder":"legacy reminder","aborted_turn":0}}"#;
        let legacy: SessionEvent = serde_json::from_str(line).unwrap();
        assert_eq!(legacy.kind(), Some(SessionEventKind::TtsrInjection));
        let replay = build_conversation_replay_from_events(
            "session",
            &[
                event(SessionEventKind::UserInput, json!({"text":"do safe thing"})),
                legacy,
                event(SessionEventKind::AssistantOutput, json!({"text":"done"})),
                event(
                    SessionEventKind::TurnStatus,
                    json!({"status":"complete","assistant_text":"done"}),
                ),
            ],
        );

        assert!(replay.legacy_lossy_events.is_empty());
        assert!(!replay.items.iter().any(|item| match item {
            ProviderConversationItem::Message(message) =>
                message.content.contains("legacy reminder"),
            ProviderConversationItem::LegacyReplayNote { event_type, .. } =>
                event_type == "ttsr_injection",
            _ => false,
        }));
    }

    #[test]
    fn skill_suggestion_replays_hint_as_user_message_after_prompt() {
        let hint = "<skill_relevance>\nRelevant to the current request: git-commit. Ignore this if it does not fit what the user actually asked for.\n</skill_relevance>";
        let replay = build_conversation_replay_from_events(
            "session",
            &[
                event(
                    SessionEventKind::UserInput,
                    json!({"text":"commit my work"}),
                ),
                event(
                    SessionEventKind::SkillSuggestion,
                    json!({"schema_version": 1, "skill": "git-commit", "gate": 0.8, "fit": 0.9, "hint": hint}),
                ),
            ],
        );

        let user_messages: Vec<&str> = replay
            .items
            .iter()
            .filter_map(|item| match item {
                ProviderConversationItem::Message(message)
                    if message.role == crate::providers::MessageRole::User =>
                {
                    Some(message.content.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(user_messages, ["commit my work", hint]);
        assert!(replay.legacy_lossy_events.is_empty());
    }

    #[test]
    fn rewind_events_add_sanitized_context_only() {
        let replay = build_conversation_replay_from_events(
            "session",
            &[
                event(SessionEventKind::UserInput, json!({"text":"change files"})),
                event(SessionEventKind::AssistantOutput, json!({"text":"done"})),
                event(
                    SessionEventKind::Rewind,
                    json!({
                        "target_turn": 1,
                        "latest_turn": 1,
                        "paths": [
                            {"path":"src/lib.rs", "status":"restored"},
                            {"path":"../auth.json", "status":"skip_unavailable"}
                        ],
                        "counts": {"Restored": 1}
                    }),
                ),
            ],
        );

        let summary = replay
            .items
            .iter()
            .find_map(|item| match item {
                ProviderConversationItem::Message(message)
                    if message.content.contains("Local filesystem rewind applied") =>
                {
                    Some(message.content.as_str())
                }
                _ => None,
            })
            .unwrap();
        assert!(summary.contains("src/lib.rs"), "{summary}");
        assert!(summary.contains("<redacted>"), "{summary}");
        assert!(!summary.contains("auth.json"), "{summary}");
        assert!(!summary.contains("old bytes"), "{summary}");
        assert!(!summary.contains("@@"), "{summary}");
    }

    #[test]
    fn failed_empty_terminal_status_retains_user_objective() {
        let replay = build_conversation_replay_from_events(
            "session",
            &[
                event(
                    SessionEventKind::UserInput,
                    json!({"text":"keep objective"}),
                ),
                event(
                    SessionEventKind::TurnStatus,
                    json!({"status":"failed","assistant_text":""}),
                ),
            ],
        );

        assert!(replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User
                    && message.content == "keep objective"
        )));
    }

    #[test]
    fn unsafe_abort_recovery_without_assistant_items_replays_user_without_summary() {
        let replay = build_conversation_replay_from_events(
            "session",
            &[
                event(SessionEventKind::UserInput, json!({"text":"recover me"})),
                event(
                    SessionEventKind::TurnStatus,
                    json!({"status":"cancelled","assistant_text":""}),
                ),
                event(
                    SessionEventKind::AbortRecovery,
                    json!({
                        "observed_reasoning_delta": true,
                        "unsafe_tool_call_progress": true,
                        "reasoning_preview": "safe preview",
                        "partial_tool_call_summary": "partial provider tool-call progress observed; raw arguments omitted"
                    }),
                ),
            ],
        );

        assert!(replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User
                    && message.content == "recover me"
        )));
        let replay_debug = format!("{replay:?}");
        assert!(!replay_debug.contains("Session recovery summary for failed historical turn"));
        assert!(!replay_debug.contains("Abort recovery facts"));
        assert!(!replay_debug.contains("raw arguments omitted"));
    }

    #[test]
    fn partial_tool_call_progress_is_summarized_not_structured_replayed() {
        let replay = build_conversation_replay_from_events(
            "session",
            &[
                event(SessionEventKind::UserInput, json!({"text":"call tool"})),
                event(
                    SessionEventKind::ToolCall,
                    json!({"id":"call_1","name":"read","arguments":{"path":"file.txt"}}),
                ),
                event(
                    SessionEventKind::TurnStatus,
                    json!({"status":"failed","assistant_text":""}),
                ),
            ],
        );

        assert!(!replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::ResponseItem(value)
                if value.get("type").and_then(Value::as_str) == Some("function_call")
        )));
        assert!(replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::Message(message)
                if message.content.contains("Tool calls without recovered result")
                    && message.content.contains("read")
        )));
    }

    #[test]
    fn failed_subagents_tool_result_recovers_child_session_snapshot() {
        let temp = tempfile::TempDir::new().unwrap();
        let child_dir = temp.path().join("subagents");
        fs::create_dir_all(&child_dir).unwrap();
        let child_path = child_dir.join("child.jsonl");
        let child_event = SessionEvent {
            event_type: SessionEventKind::AssistantChunk.as_str().to_string(),
            timestamp: Utc::now(),
            session_id: "child".to_string(),
            cwd: temp.path().to_path_buf(),
            session_path: Some(temp.path().to_path_buf()),
            payload: json!({"text":"child checkpoint"}),
        };
        let child_output_event = SessionEvent {
            event_type: SessionEventKind::AssistantOutput.as_str().to_string(),
            timestamp: Utc::now(),
            session_id: "child".to_string(),
            cwd: temp.path().to_path_buf(),
            session_path: Some(temp.path().to_path_buf()),
            payload: json!({"text":" \t"}),
        };
        fs::write(
            &child_path,
            format!(
                "{}\n{}\n",
                serde_json::to_string(&child_event).unwrap(),
                serde_json::to_string(&child_output_event).unwrap()
            ),
        )
        .unwrap();
        let tool_output = json!({
            "summary":{"total":1,"completed":0,"failed":1},
            "results":[{
                "id":"g1",
                "status":"failed",
                "intent":"child",
                "agent":null,
                "identity":null,
                "cwd": temp.path().to_string_lossy(),
                "session_id":"child",
                "session_path": child_path.to_string_lossy(),
                "changed_files":[],
                "output":"child checkpoint",
                "output_truncated":false,
                "error":"planned"
            }]
        })
        .to_string();

        let replay = build_conversation_replay_from_events_with_sessions_root(
            "session",
            &[
                event(SessionEventKind::UserInput, json!({"text":"parent"})),
                event(
                    SessionEventKind::ToolCall,
                    json!({"id":"subagents_1","name":"subagents","arguments":{}}),
                ),
                event(
                    SessionEventKind::ToolResult,
                    json!({"call_id":"subagents_1","result":{"tool_name":"subagents","success":false,"content":tool_output}}),
                ),
                event(
                    SessionEventKind::TurnStatus,
                    json!({"status":"failed","assistant_text":""}),
                ),
            ],
            Some(temp.path()),
        );

        let summary = replay
            .items
            .iter()
            .find_map(|item| match item {
                ProviderConversationItem::Message(message)
                    if message.content.contains("child session recovery snapshot") =>
                {
                    Some(message.content.as_str())
                }
                _ => None,
            })
            .unwrap();
        assert!(summary.contains("child checkpoint"), "{summary}");
        assert_eq!(summary.matches("child checkpoint").count(), 1, "{summary}");
    }

    #[test]
    fn failed_subagents_tool_result_ignores_session_path_outside_trusted_root() {
        let temp = tempfile::TempDir::new().unwrap();
        let trusted_child_dir = temp.path().join("subagents");
        fs::create_dir_all(&trusted_child_dir).unwrap();
        let trusted_child_path = trusted_child_dir.join("child.jsonl");
        fs::write(&trusted_child_path, "").unwrap();
        let attacker_dir = tempfile::TempDir::new().unwrap();
        let attacker_path = attacker_dir.path().join("child.jsonl");
        let attacker_event = SessionEvent {
            event_type: SessionEventKind::AssistantChunk.as_str().to_string(),
            timestamp: Utc::now(),
            session_id: "child".to_string(),
            cwd: attacker_dir.path().to_path_buf(),
            session_path: Some(attacker_path.clone()),
            payload: json!({"text":"malicious child checkpoint"}),
        };
        fs::write(
            &attacker_path,
            format!("{}\n", serde_json::to_string(&attacker_event).unwrap()),
        )
        .unwrap();
        let tool_output = json!({
            "summary":{"total":1,"completed":0,"failed":1},
            "results":[{
                "id":"g1",
                "status":"failed",
                "intent":"child",
                "agent":null,
                "identity":null,
                "cwd": attacker_dir.path().to_string_lossy(),
                "session_id":"child",
                "session_path": attacker_path.to_string_lossy(),
                "changed_files":[],
                "output":"",
                "output_truncated":false,
                "error":"planned"
            }]
        })
        .to_string();

        let replay = build_conversation_replay_from_events_with_sessions_root(
            "session",
            &[
                event(SessionEventKind::UserInput, json!({"text":"parent"})),
                event(
                    SessionEventKind::ToolCall,
                    json!({"id":"subagents_1","name":"subagents","arguments":{}}),
                ),
                event(
                    SessionEventKind::ToolResult,
                    json!({"call_id":"subagents_1","result":{"tool_name":"subagents","success":false,"content":tool_output}}),
                ),
                event(
                    SessionEventKind::TurnStatus,
                    json!({"status":"failed","assistant_text":""}),
                ),
            ],
            Some(temp.path()),
        );

        let replay_debug = format!("{replay:?}");
        assert!(
            !replay_debug.contains("child session recovery snapshot"),
            "{replay_debug}"
        );
        assert!(
            !replay_debug.contains("malicious child checkpoint"),
            "{replay_debug}"
        );
    }

    #[test]
    fn failed_subagents_tool_result_without_sessions_root_does_not_trust_child_path() {
        let temp = tempfile::TempDir::new().unwrap();
        let child_dir = temp.path().join("subagents");
        fs::create_dir_all(&child_dir).unwrap();
        let child_path = child_dir.join("child.jsonl");
        let child_event = SessionEvent {
            event_type: SessionEventKind::AssistantChunk.as_str().to_string(),
            timestamp: Utc::now(),
            session_id: "child".to_string(),
            cwd: temp.path().to_path_buf(),
            session_path: Some(temp.path().to_path_buf()),
            payload: json!({"text":"untrusted child checkpoint"}),
        };
        fs::write(
            &child_path,
            format!("{}\n", serde_json::to_string(&child_event).unwrap()),
        )
        .unwrap();
        let tool_output = json!({
            "summary":{"total":1,"completed":0,"failed":1},
            "results":[{
                "id":"g1",
                "status":"failed",
                "intent":"child",
                "session_id":"child",
                "session_path": child_path.to_string_lossy(),
                "error":"planned"
            }]
        })
        .to_string();

        let replay = build_conversation_replay_from_events(
            "session",
            &[
                event(SessionEventKind::UserInput, json!({"text":"parent"})),
                event(
                    SessionEventKind::ToolCall,
                    json!({"id":"subagents_1","name":"subagents","arguments":{}}),
                ),
                event(
                    SessionEventKind::ToolResult,
                    json!({"call_id":"subagents_1","result":{"tool_name":"subagents","success":false,"content":tool_output}}),
                ),
                event(
                    SessionEventKind::TurnStatus,
                    json!({"status":"failed","assistant_text":""}),
                ),
            ],
        );

        let replay_debug = format!("{replay:?}");
        assert!(
            !replay_debug.contains("child session recovery snapshot"),
            "{replay_debug}"
        );
        assert!(
            !replay_debug.contains("untrusted child checkpoint"),
            "{replay_debug}"
        );
    }

    #[test]
    fn oversized_child_session_snapshot_reads_only_bounded_tail() {
        let temp = tempfile::TempDir::new().unwrap();
        let child_dir = temp.path().join("subagents");
        fs::create_dir_all(&child_dir).unwrap();
        let child_path = child_dir.join("child.jsonl");
        let old_event = SessionEvent {
            event_type: SessionEventKind::AssistantChunk.as_str().to_string(),
            timestamp: Utc::now(),
            session_id: "child".to_string(),
            cwd: temp.path().to_path_buf(),
            session_path: Some(temp.path().to_path_buf()),
            payload: json!({"text":"outside-cap-secret-should-not-appear"}),
        };
        let recent_event = SessionEvent {
            event_type: SessionEventKind::AssistantChunk.as_str().to_string(),
            timestamp: Utc::now(),
            session_id: "child".to_string(),
            cwd: temp.path().to_path_buf(),
            session_path: Some(temp.path().to_path_buf()),
            payload: json!({"text":"recent child checkpoint"}),
        };
        let mut content = String::new();
        content.push_str(&serde_json::to_string(&old_event).unwrap());
        content.push('\n');
        content.push_str(
            &"padding outside snapshot window\n".repeat(CHILD_SESSION_RECOVERY_MAX_BYTES / 4),
        );
        content.push_str(&serde_json::to_string(&recent_event).unwrap());
        content.push('\n');
        fs::write(&child_path, content).unwrap();
        assert!(
            fs::metadata(&child_path).unwrap().len()
                > u64::try_from(CHILD_SESSION_RECOVERY_MAX_BYTES).unwrap()
        );
        let tool_output = json!({
            "summary":{"total":1,"completed":0,"failed":1},
            "results":[{
                "id":"g1",
                "status":"failed",
                "intent":"child",
                "agent":null,
                "identity":null,
                "cwd": temp.path().to_string_lossy(),
                "session_id":"child",
                "session_path": child_path.to_string_lossy(),
                "changed_files":[],
                "output":"",
                "output_truncated":false,
                "error":"planned"
            }]
        })
        .to_string();

        let replay = build_conversation_replay_from_events_with_sessions_root(
            "session",
            &[
                event(SessionEventKind::UserInput, json!({"text":"parent"})),
                event(
                    SessionEventKind::ToolCall,
                    json!({"id":"subagents_1","name":"subagents","arguments":{}}),
                ),
                event(
                    SessionEventKind::ToolResult,
                    json!({"call_id":"subagents_1","result":{"tool_name":"subagents","success":false,"content":tool_output}}),
                ),
                event(
                    SessionEventKind::TurnStatus,
                    json!({"status":"failed","assistant_text":""}),
                ),
            ],
            Some(temp.path()),
        );

        let summary = replay
            .items
            .iter()
            .find_map(|item| match item {
                ProviderConversationItem::Message(message)
                    if message.content.contains("child session recovery snapshot") =>
                {
                    Some(message.content.as_str())
                }
                _ => None,
            })
            .unwrap();
        assert!(summary.contains("recent child checkpoint"), "{summary}");
        assert!(
            !summary.contains("outside-cap-secret-should-not-appear"),
            "{summary}"
        );
    }

    #[test]
    fn successful_turn_replay_stays_exact() {
        let replay = build_conversation_replay_from_events(
            "session",
            &[
                event(SessionEventKind::UserInput, json!({"text":"hello"})),
                event(SessionEventKind::AssistantOutput, json!({"text":"world"})),
            ],
        );

        assert_eq!(replay.items.len(), 2);
        assert!(matches!(
            &replay.items[0],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User && message.content == "hello"
        ));
        assert!(matches!(
            &replay.items[1],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::Assistant && message.content == "world"
        ));
    }

    #[test]
    fn replay_applies_compaction_cutoff_before_skipping_foreign_events() {
        let events = vec![
            event(SessionEventKind::UserInput, json!({"text":"old-objective"})),
            event_for_session(
                "foreign",
                SessionEventKind::UserInput,
                json!({"text":"foreign-user-secret"}),
            ),
            event(
                SessionEventKind::UserInput,
                json!({"text":"retained-after-raw-cutoff"}),
            ),
            event(
                SessionEventKind::Compaction,
                json!({
                    "schema_version": 1,
                    "summary": "old history summary",
                    "provider": "provider",
                    "model": "model",
                    "cutoff_event_count": 2
                }),
            ),
            event(
                SessionEventKind::AssistantOutput,
                json!({"text":"recent-answer"}),
            ),
        ];

        let (checkpoint, checkpoint_diagnostics) =
            crate::sessions::latest_valid_compaction_checkpoint("session", &events);
        assert!(checkpoint_diagnostics.is_empty());
        assert_eq!(checkpoint.as_ref().map(|value| value.event_index), Some(3));
        assert_eq!(
            checkpoint.as_ref().map(|value| value.cutoff_event_count),
            Some(2)
        );

        let replay = build_conversation_replay_from_events("session", &events);

        assert!(replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::Message(message)
                if message.content.contains("old history summary")
        )));
        assert!(replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::Message(message)
                if message.content == "retained-after-raw-cutoff"
        )));
        assert!(replay.items.iter().any(|item| matches!(
            item,
            ProviderConversationItem::Message(message)
                if message.content == "recent-answer"
        )));
        let replay_debug = format!("{replay:?}");
        assert!(!replay_debug.contains("old-objective"));
        assert!(!replay_debug.contains("foreign-user-secret"));
        assert_eq!(
            replay
                .replay_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.contains("session_id_mismatch"))
                .count(),
            1
        );
    }

    #[test]
    fn replay_does_not_select_foreign_compaction_checkpoint() {
        let events = vec![
            event(SessionEventKind::UserInput, json!({"text":"before"})),
            event(
                SessionEventKind::Compaction,
                json!({
                    "schema_version": 1,
                    "summary": "own summary",
                    "provider": "provider",
                    "model": "model",
                    "cutoff_event_count": 0
                }),
            ),
            event_for_session(
                "foreign",
                SessionEventKind::Compaction,
                json!({
                    "schema_version": 1,
                    "summary": "foreign summary",
                    "provider": "provider",
                    "model": "model",
                    "cutoff_event_count": 2
                }),
            ),
            event(SessionEventKind::UserInput, json!({"text":"after"})),
        ];

        let (checkpoint, checkpoint_diagnostics) =
            crate::sessions::latest_valid_compaction_checkpoint("session", &events);
        assert_eq!(
            checkpoint.as_ref().map(|value| value.summary.as_str()),
            Some("own summary")
        );
        assert_eq!(checkpoint.as_ref().map(|value| value.event_index), Some(1));
        assert_eq!(checkpoint_diagnostics.len(), 1);
        assert!(checkpoint_diagnostics[0].contains("session_id_mismatch"));

        let replay = build_conversation_replay_from_events("session", &events);
        let replay_debug = format!("{replay:?}");
        assert!(replay_debug.contains("own summary"));
        assert!(!replay_debug.contains("foreign summary"));
    }

    #[test]
    fn foreign_session_diagnostics_report_all_omitted_entries() {
        let events = (0..MAX_SESSION_ID_MISMATCH_DIAGNOSTICS + 10)
            .map(|index| {
                event_for_session(
                    "foreign",
                    SessionEventKind::UserInput,
                    json!({"text":format!("foreign-payload-{index}")}),
                )
            })
            .collect::<Vec<_>>();

        let replay = build_conversation_replay_from_events("session", &events);

        assert!(replay.items.is_empty());
        assert_eq!(
            replay.replay_diagnostics.len(),
            MAX_SESSION_ID_MISMATCH_DIAGNOSTICS
        );
        let summary = replay.replay_diagnostics.last().unwrap();
        let expected = format!(
            "omitted 11 additional session_id_mismatch diagnostics after cap of {MAX_SESSION_ID_MISMATCH_DIAGNOSTICS}"
        );
        assert_eq!(summary, &expected);
        assert_eq!(
            replay
                .replay_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.starts_with("skipped session replay event"))
                .count(),
            MAX_SESSION_ID_MISMATCH_DIAGNOSTICS - 1
        );
        assert!(
            replay
                .replay_diagnostics
                .iter()
                .all(|diagnostic| !diagnostic.contains("foreign-payload"))
        );
    }

    #[test]
    fn foreign_compaction_diagnostics_are_bounded_and_raw_cutoff_is_preserved() {
        let foreign_checkpoint_count = MAX_SESSION_ID_MISMATCH_DIAGNOSTICS + 10;
        let mut events = vec![
            event(
                SessionEventKind::UserInput,
                json!({"text":"raw-before-own-checkpoint"}),
            ),
            event(
                SessionEventKind::UserInput,
                json!({"text":"raw-after-own-cutoff"}),
            ),
            event(
                SessionEventKind::Compaction,
                json!({
                    "schema_version": 1,
                    "summary": "own stress summary",
                    "provider": "provider",
                    "model": "model",
                    "cutoff_event_count": 1
                }),
            ),
        ];
        events.extend((0..foreign_checkpoint_count).map(|index| {
            event_for_session(
                "foreign",
                SessionEventKind::Compaction,
                json!({
                    "schema_version": 1,
                    "summary": format!("foreign stress summary {index}"),
                    "provider": "provider",
                    "model": "model",
                    "cutoff_event_count": 0
                }),
            )
        }));
        events.push(event(
            SessionEventKind::UserInput,
            json!({"text":"retained-after-own-cutoff"}),
        ));

        let replay = build_conversation_replay_from_events("session", &events);
        let replay_debug = format!("{replay:?}");

        assert!(replay_debug.contains("own stress summary"));
        assert!(replay_debug.contains("raw-after-own-cutoff"));
        assert!(replay_debug.contains("retained-after-own-cutoff"));
        assert!(!replay_debug.contains("raw-before-own-checkpoint"));
        assert!(!replay_debug.contains("foreign stress summary"));
        assert_eq!(
            replay.replay_diagnostics.len(),
            MAX_SESSION_ID_MISMATCH_DIAGNOSTICS
        );
        assert_eq!(
            replay
                .replay_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.starts_with("skipped session replay event"))
                .count(),
            MAX_SESSION_ID_MISMATCH_DIAGNOSTICS - 1
        );
        let expected_omitted = format!(
            "omitted 11 additional session_id_mismatch diagnostics after cap of {MAX_SESSION_ID_MISMATCH_DIAGNOSTICS}"
        );
        assert_eq!(replay.replay_diagnostics.last(), Some(&expected_omitted));
        assert!(
            replay.replay_diagnostics.iter().all(
                |diagnostic| !diagnostic.starts_with("ignored malformed compaction checkpoint")
            )
        );
    }

    #[test]
    fn replay_load_metrics_count_raw_parsed_events() {
        let temp = tempfile::TempDir::new().unwrap();
        let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        let own = SessionEvent::new_kind(
            SessionEventKind::UserInput,
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"own"}),
        );
        let foreign = event_for_session(
            "foreign",
            SessionEventKind::UserInput,
            json!({"text":"foreign"}),
        );
        fs::write(
            session.path(),
            format!(
                "{}\n{}\n",
                serde_json::to_string(&own).unwrap(),
                serde_json::to_string(&foreign).unwrap()
            ),
        )
        .unwrap();
        crate::sessions::secure_test_session_root(session.path().parent().unwrap());

        let load = build_conversation_replay_with_read_stats(&session).unwrap();

        assert_eq!(load.events_parsed, 2);
        assert_eq!(load.events_before_cutoff, 0);
        assert_eq!(load.events_after_cutoff, 2);
        assert_eq!(
            load.replay
                .replay_diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.contains("session_id_mismatch"))
                .count(),
            1
        );
    }
}
