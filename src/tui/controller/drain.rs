use super::*;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct DrainResult {
    pub(crate) changed: bool,
    pub(crate) run_finished: bool,
    pub(crate) activity_completions: Vec<state::ActivityCompletionTrigger>,
    pub(crate) activity_movements: Vec<state::ActivityMovementTrigger>,
    pub(crate) assistant_reveal: bool,
    pub(crate) transcript_card_arrival: bool,
    pub(crate) model_catalog_finished: bool,
    pub(crate) git_refresh: Option<git::GitRefreshReason>,
    pub(crate) git_refresh_finished: Vec<u64>,
}

pub(crate) fn strongest_git_refresh(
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
pub(crate) fn drain_tui_events(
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

pub(crate) fn drain_tui_events_with_pacer(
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

pub(crate) fn apply_activity_event_to_state(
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

pub(crate) fn apply_control_event_to_state(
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

pub(crate) fn drain_stale_tui_events(receiver: &Receiver<TuiEvent>) -> DrainResult {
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

pub(crate) fn has_current_run_completed_assistant_entry(
    state: &state::MissionControlState,
) -> bool {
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

pub(crate) fn picker_visible_rows(list_area: Option<ratatui::layout::Rect>) -> usize {
    list_area
        .map(|area| area.height.max(1) as usize)
        .unwrap_or(input::DEFAULT_PICKER_VISIBLE_ROWS as usize)
}
