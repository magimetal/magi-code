#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ModelSelectionFinished {
    pub(crate) request_id: u64,
    pub(crate) session_id: Option<String>,
    pub(crate) generation: u64,
    pub(crate) result: Result<crate::tui::TuiModelSelectionResult, String>,
}

use super::*;

pub(crate) const UI_DRAIN_BUDGET: DrainBudget = DrainBudget {
    max_events: 128,
    max_elapsed: Duration::from_millis(2),
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DrainBudget {
    pub(crate) max_events: usize,
    pub(crate) max_elapsed: Duration,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct DrainOutcome {
    pub(crate) result: DrainResult,
    pub(crate) processed: usize,
    pub(crate) exhausted: bool,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct DrainResult {
    pub(crate) changed: bool,
    pub(crate) run_finished: bool,
    pub(crate) run_finished_worker_ids: Vec<u64>,
    pub(crate) model_catalog_finished: bool,
    pub(crate) model_catalog_loaded: Vec<(
        u64,
        Result<crate::model_catalog::CatalogForUi, String>,
        usize,
    )>,
    pub(crate) fast_mode_persisted: Vec<(u64, bool, Result<(), String>)>,
    pub(crate) theme_catalog_loaded: Vec<(u64, Result<crate::appearance::ThemeCatalog, String>)>,
    pub(crate) theme_persisted: Vec<(u64, String, u64, Result<(), String>)>,
    pub(crate) startup_critical_loaded: Vec<(u64, Result<TuiStartupCritical, String>)>,
    pub(crate) usage_loaded: Vec<(u64, crate::tui::usage::UsageLoadResult)>,
    pub(crate) startup_decorative_loaded: Vec<(u64, Result<TuiStartupDecorative, String>)>,
    pub(crate) custom_provider_finished: Vec<(String, Result<String, String>)>,
    pub(crate) session_preview_loaded: Vec<(u64, String, state::SessionPreviewState)>,
    pub(crate) session_switch_loaded: Vec<(u64, String, Result<SessionSwitchLoad, String>)>,
    pub(crate) session_title_updated: Vec<(String, String)>,
    pub(crate) rewind_finished: Vec<(
        u64,
        String,
        u64,
        Result<crate::tui::TuiRewindWorkerResult, String>,
    )>,
    pub(crate) export_finished: Vec<(
        u64,
        String,
        u64,
        Result<crate::tui::TuiExportWorkerResult, String>,
    )>,
    pub(crate) model_selection_finished: Vec<ModelSelectionFinished>,
    pub(crate) compaction_runtime_refresh: Vec<worker::CompactionRuntimeRefresh>,

    pub(crate) footer_git_branch_loaded: Vec<(u64, Option<String>)>,
}

fn theme_catalog_result_eq(
    left: &Result<crate::appearance::ThemeCatalog, String>,
    right: &Result<crate::appearance::ThemeCatalog, String>,
) -> bool {
    match (left, right) {
        (Ok(left), Ok(right)) => theme_catalog_eq(left, right),
        (Err(left), Err(right)) => left == right,
        _ => false,
    }
}

impl PartialEq for DrainResult {
    fn eq(&self, other: &Self) -> bool {
        let DrainResult {
            changed,
            run_finished,
            run_finished_worker_ids,
            model_catalog_finished,
            model_catalog_loaded,
            fast_mode_persisted,
            theme_catalog_loaded,
            theme_persisted,
            startup_critical_loaded,
            usage_loaded,
            startup_decorative_loaded,
            custom_provider_finished,
            session_preview_loaded,
            session_switch_loaded,
            session_title_updated,
            rewind_finished,
            export_finished,
            model_selection_finished,
            compaction_runtime_refresh,
            footer_git_branch_loaded,
        } = self;
        let DrainResult {
            changed: other_changed,
            run_finished: other_run_finished,
            run_finished_worker_ids: other_run_finished_worker_ids,
            model_catalog_finished: other_model_catalog_finished,
            model_catalog_loaded: other_model_catalog_loaded,
            fast_mode_persisted: other_fast_mode_persisted,
            theme_catalog_loaded: other_theme_catalog_loaded,
            theme_persisted: other_theme_persisted,
            startup_critical_loaded: other_startup_critical_loaded,
            usage_loaded: other_usage_loaded,
            startup_decorative_loaded: other_startup_decorative_loaded,
            custom_provider_finished: other_custom_provider_finished,
            session_preview_loaded: other_session_preview_loaded,
            session_switch_loaded: other_session_switch_loaded,
            session_title_updated: other_session_title_updated,
            rewind_finished: other_rewind_finished,
            export_finished: other_export_finished,
            model_selection_finished: other_model_selection_finished,
            compaction_runtime_refresh: other_compaction_runtime_refresh,
            footer_git_branch_loaded: other_footer_git_branch_loaded,
        } = other;

        changed == other_changed
            && run_finished == other_run_finished
            && run_finished_worker_ids == other_run_finished_worker_ids
            && model_catalog_finished == other_model_catalog_finished
            && model_catalog_loaded == other_model_catalog_loaded
            && fast_mode_persisted == other_fast_mode_persisted
            && theme_catalog_loaded.len() == other_theme_catalog_loaded.len()
            && theme_catalog_loaded
                .iter()
                .zip(other_theme_catalog_loaded)
                .all(|(left, right)| {
                    left.0 == right.0 && theme_catalog_result_eq(&left.1, &right.1)
                })
            && theme_persisted == other_theme_persisted
            && startup_critical_loaded.len() == other_startup_critical_loaded.len()
            && startup_critical_loaded
                .iter()
                .zip(other_startup_critical_loaded)
                .all(|(left, right)| {
                    left.0 == right.0 && result_eq(&left.1, &right.1, startup_critical_eq)
                })
            && usage_loaded == other_usage_loaded
            && startup_decorative_loaded == other_startup_decorative_loaded
            && custom_provider_finished == other_custom_provider_finished
            && session_preview_loaded == other_session_preview_loaded
            && session_switch_loaded.len() == other_session_switch_loaded.len()
            && session_switch_loaded
                .iter()
                .zip(other_session_switch_loaded)
                .all(|(left, right)| {
                    left.0 == right.0
                        && left.1 == right.1
                        && result_eq(&left.2, &right.2, session_switch_load_eq)
                })
            && session_title_updated == other_session_title_updated
            && rewind_finished.len() == other_rewind_finished.len()
            && export_finished.len() == other_export_finished.len()
            && export_finished == other_export_finished
            && rewind_finished == other_rewind_finished
            && model_selection_finished.len() == other_model_selection_finished.len()
            && model_selection_finished == other_model_selection_finished
            && compaction_runtime_refresh == other_compaction_runtime_refresh
            && footer_git_branch_loaded == other_footer_git_branch_loaded
    }
}

impl Eq for DrainResult {}

fn result_eq<T>(
    left: &Result<T, String>,
    right: &Result<T, String>,
    payload_eq: impl Fn(&T, &T) -> bool,
) -> bool {
    match (left, right) {
        (Ok(left), Ok(right)) => payload_eq(left, right),
        (Err(left), Err(right)) => left == right,
        _ => false,
    }
}

// ThemeCatalog does not expose value equality for its opaline themes. Compare its stable
// catalog data and every resolved theme rather than reducing a successful load to `is_ok()`.
fn theme_catalog_eq(
    left: &crate::appearance::ThemeCatalog,
    right: &crate::appearance::ThemeCatalog,
) -> bool {
    let left_entries = left.entries();
    let right_entries = right.entries();
    if left_entries != right_entries || left.diagnostics() != right.diagnostics() {
        return false;
    }

    left_entries.iter().all(
        |entry| match (left.resolve(&entry.id), right.resolve(&entry.id)) {
            (Some(left), Some(right)) => format!("{left:?}") == format!("{right:?}"),
            (None, None) => true,
            _ => false,
        },
    )
}

// MCP managers own live connections, so their Arc identity is the stable value at this boundary.
// Different managers must not be treated as the same startup result.
fn startup_critical_eq(left: &TuiStartupCritical, right: &TuiStartupCritical) -> bool {
    left.disabled_tools == right.disabled_tools
        && left.disabled_subagent_profiles == right.disabled_subagent_profiles
        && left.skills == right.skills
        && left.subagent_profile_discovery == right.subagent_profile_discovery
        && left.primary_agent_discovery == right.primary_agent_discovery
        && left.selected_primary_agent == right.selected_primary_agent
        && left.subagent_card_rows == right.subagent_card_rows
        && match (&left.mcp, &right.mcp) {
            (None, None) => true,
            (Some(left), Some(right)) => std::sync::Arc::ptr_eq(left, right),
            _ => false,
        }
}

fn session_switch_load_eq(left: &SessionSwitchLoad, right: &SessionSwitchLoad) -> bool {
    left.session == right.session
        && left.latest_title == right.latest_title
        && session_hydration_snapshot_eq(&left.snapshot, &right.snapshot)
        && left.diagnostics == right.diagnostics
        && left.status == right.status
}

fn session_hydration_snapshot_eq(
    left: &crate::tui::sessions::commands::SessionHydrationSnapshot,
    right: &crate::tui::sessions::commands::SessionHydrationSnapshot,
) -> bool {
    left.transcript == right.transcript
        && left.transcript_index_base == right.transcript_index_base
        && left.transcript_timestamps == right.transcript_timestamps
        && left.transcript_activity_links == right.transcript_activity_links
        && left.thinking_transcript_identities == right.thinking_transcript_identities
        && left.nodes.len() == right.nodes.len()
        && left.nodes.iter().all(|(id, left)| {
            right
                .nodes
                .get(id)
                .is_some_and(|right| activity_node_eq(left, right))
        })
        && left.roots == right.roots
        && left.children == right.children
        && left.expanded == right.expanded
        && left.active_tool_transcripts == right.active_tool_transcripts
        && left.selected == right.selected
}

fn activity_node_eq(
    left: &crate::tui::activity::ActivityNode,
    right: &crate::tui::activity::ActivityNode,
) -> bool {
    left.id == right.id
        && left.parent_id == right.parent_id
        && left.parent_provenance == right.parent_provenance
        && left.kind == right.kind
        && left.status == right.status
        && left.started_at == right.started_at
        && left.update_sequence == right.update_sequence
        && left.own_update_sequence == right.own_update_sequence
        && left.preview == right.preview
        && left.preview_truncated == right.preview_truncated
        && left.tool_detail == right.tool_detail
        && left.hash_edit_tree_summary == right.hash_edit_tree_summary
        && left.metadata == right.metadata
}

#[cfg(test)]
pub(crate) fn drain_tui_events(
    receiver: &Receiver<TuiEvent>,
    state: &mut state::MissionControlState,
) -> DrainResult {
    let mut result = DrainResult::default();
    while let Ok(event) = receiver.try_recv() {
        apply_tui_event_to_state(state, event, &mut result);
    }
    result
}

/// Retained session-switch events precede newly queued events and share the
/// same count/time budget. The snapshot never goes back through its sender.
pub(crate) fn drain_tui_events_with_pending(
    receiver: &Receiver<TuiEvent>,
    pending: &mut VecDeque<TuiEvent>,
    state: &mut state::MissionControlState,
    budget: DrainBudget,
) -> DrainOutcome {
    let started = Instant::now();
    let mut outcome = DrainOutcome::default();
    while !pending.is_empty() {
        if outcome.processed >= budget.max_events
            || (outcome.processed > 0 && started.elapsed() >= budget.max_elapsed)
        {
            outcome.exhausted = true;
            return outcome;
        }
        let event = pending.pop_front().unwrap();
        apply_tui_event_to_state(state, event, &mut outcome.result);
        outcome.processed += 1;
    }
    let tail = drain_tui_events_budgeted_from(
        receiver,
        state,
        budget,
        outcome.processed,
        started,
        Instant::now,
    );
    outcome.processed = tail.processed;
    outcome.exhausted = tail.exhausted;
    outcome.result.merge(tail.result);
    outcome
}

#[cfg(test)]
pub(crate) fn drain_tui_events_budgeted(
    receiver: &Receiver<TuiEvent>,
    state: &mut state::MissionControlState,
    budget: DrainBudget,
) -> DrainOutcome {
    drain_tui_events_budgeted_with_clock(receiver, state, budget, Instant::now)
}

#[cfg(test)]
pub(crate) fn drain_tui_events_budgeted_with_clock(
    receiver: &Receiver<TuiEvent>,
    state: &mut state::MissionControlState,
    budget: DrainBudget,
    mut now: impl FnMut() -> Instant,
) -> DrainOutcome {
    let started = now();
    drain_tui_events_budgeted_from(receiver, state, budget, 0, started, now)
}

pub(crate) fn drain_tui_events_budgeted_from(
    receiver: &Receiver<TuiEvent>,
    state: &mut state::MissionControlState,
    budget: DrainBudget,
    already_processed: usize,
    started: Instant,
    mut now: impl FnMut() -> Instant,
) -> DrainOutcome {
    let mut outcome = DrainOutcome {
        processed: already_processed,
        ..Default::default()
    };
    if outcome.processed >= budget.max_events {
        outcome.exhausted = true;
        return outcome;
    }
    while outcome.processed < budget.max_events {
        if outcome.processed > 0 && now().duration_since(started) >= budget.max_elapsed {
            outcome.exhausted = true;
            return outcome;
        }
        let Ok(event) = receiver.try_recv() else {
            return outcome;
        };
        apply_tui_event_to_state(state, event, &mut outcome.result);
        outcome.processed += 1;
    }
    outcome.exhausted = true;
    outcome
}

pub(crate) fn apply_tui_event_to_state(
    state: &mut state::MissionControlState,
    event: TuiEvent,
    result: &mut DrainResult,
) {
    match event {
        TuiEvent::Output(event) => apply_output_event_to_state(state, event, result),
        TuiEvent::Activity(event) => apply_activity_event_to_state(state, event, result),
        event => apply_control_event_to_state(state, event, result),
    }
}

fn apply_output_event_to_state(
    state: &mut state::MissionControlState,
    event: OutputEvent,
    result: &mut DrainResult,
) {
    state.apply_output_event(&event);
    result.changed = true;
}

pub(crate) fn apply_activity_event_to_state(
    state: &mut state::MissionControlState,
    event: ActivityEvent,
    result: &mut DrainResult,
) {
    state.apply_activity_event(event);
    result.changed = true;
}

fn apply_worker_final_event_to_state(
    state: &mut state::MissionControlState,
    event: TuiEvent,
    result: &mut DrainResult,
) {
    let Some(event) = WorkerFinalEvent::from_tui_event(event) else {
        return;
    };
    match apply_worker_final_event(state, event) {
        WorkerFinalEventEffect::CustomProviderFinished {
            provider_id,
            result: outcome,
        } => result.custom_provider_finished.push((provider_id, outcome)),
        WorkerFinalEventEffect::CompactionRuntimeRefresh(refresh) => {
            result.compaction_runtime_refresh.push(*refresh);
        }
        WorkerFinalEventEffect::None => {}
    }
}

pub(crate) fn apply_control_event_to_state(
    state: &mut state::MissionControlState,
    event: TuiEvent,
    result: &mut DrainResult,
) {
    match event {
        TuiEvent::WorkerOutcomeReady => {}
        TuiEvent::Error(error) => {
            apply_worker_final_event_to_state(state, TuiEvent::Error(error), result);
        }
        TuiEvent::WorkerCompletionDeliveryFailed { worker_id, error } => {
            if state.active_worker_id != Some(worker_id) {
                return;
            }
            state.status = format!("worker completion delivery failed: {error}");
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
            result
                .model_catalog_loaded
                .push((request_id, catalog_result, visible_rows));
        }
        TuiEvent::FastModePersisted {
            request_id,
            enabled,
            result: persistence_result,
        } => {
            result
                .fast_mode_persisted
                .push((request_id, enabled, persistence_result));
        }
        TuiEvent::ModelSelectionFinished {
            request_id,
            session_id,
            generation,
            result: selection_result,
        } => {
            result
                .model_selection_finished
                .push(ModelSelectionFinished {
                    request_id,
                    session_id,
                    generation,
                    result: *selection_result,
                });
        }
        TuiEvent::UsageLoaded {
            request_id,
            result: usage_result,
        } => {
            if state.pending_usage_request_id != Some(request_id) || !state.usage_modal_visible() {
                return;
            }
            state.pending_usage_request_id = None;
            let status = match &usage_result {
                crate::tui::usage::UsageLoadResult::Loaded(report)
                    if report.providers.is_empty() =>
                {
                    "no provider usage data available"
                }
                crate::tui::usage::UsageLoadResult::Loaded(_) => "provider usage loaded",
                crate::tui::usage::UsageLoadResult::MissingCli => "quota-axi is not installed",
                crate::tui::usage::UsageLoadResult::Error(_) => "failed to load provider usage",
            };
            state.set_usage_modal_result(usage_result.clone());
            state.status = status.to_string();
            result.usage_loaded.push((request_id, usage_result));
        }
        TuiEvent::OAuthInstructions {
            worker_id,
            instructions,
        } => {
            if state.set_connect_provider_instructions_for(
                worker_id,
                instructions.url,
                instructions.message,
            ) {
                state.status = "OpenAI Codex login waiting for browser callback or pasted redirect"
                    .to_string();
            }
        }
        TuiEvent::CompactionFinishedAuthoritative {
            result: outcome,
            activity,
            runtime_config,
        } => {
            apply_worker_final_event_to_state(
                state,
                TuiEvent::CompactionFinishedAuthoritative {
                    result: outcome,
                    activity,
                    runtime_config,
                },
                result,
            );
        }
        TuiEvent::OAuthFinished {
            worker_id,
            provider_id,
            result: outcome,
        } => {
            if state.active_worker_id != Some(worker_id) {
                return;
            }
            apply_worker_final_event_to_state(
                state,
                TuiEvent::OAuthFinished {
                    worker_id,
                    provider_id,
                    result: outcome,
                },
                result,
            );
        }
        TuiEvent::CustomProviderFinished {
            worker_id,
            provider_id,
            result: outcome,
        } => {
            if state.active_worker_id != Some(worker_id) {
                return;
            }
            apply_worker_final_event_to_state(
                state,
                TuiEvent::CustomProviderFinished {
                    worker_id,
                    provider_id,
                    result: outcome,
                },
                result,
            );
        }
        TuiEvent::Done => {
            apply_worker_final_event_to_state(state, TuiEvent::Done, result);
        }
        TuiEvent::RunCanceled { prompt } => {
            apply_worker_final_event_to_state(state, TuiEvent::RunCanceled { prompt }, result);
        }
        TuiEvent::RunFinished {
            worker_id,
            final_event,
        } => {
            // Completion markers are ordered through the worker identity so a
            // late or orphaned marker cannot reconcile a newer or idle state.
            if state.active_worker_id != Some(worker_id) {
                return;
            }
            if let Some(event) = final_event {
                apply_worker_final_event_to_state(state, *event, result);
            }
            state.finish_assistant_streaming();
            state.clear_running_prompt();
            state.active_worker_id = None;
            state.last_run_finished_worker_id = Some(worker_id);
            result.run_finished = true;
            result.run_finished_worker_ids.push(worker_id);
        }
        TuiEvent::SessionTitleUpdated { session_id, title } => {
            state.apply_session_title_update(&session_id, &title);
            result.session_title_updated.push((session_id, title));
        }
        TuiEvent::StartupCriticalLoaded {
            request_id,
            result: loaded,
        } => {
            if state.pending_startup_critical_request_id != Some(request_id) {
                return;
            }
            state.pending_startup_critical_request_id = None;
            match *loaded {
                Ok(loaded) => result
                    .startup_critical_loaded
                    .push((request_id, Ok(loaded))),
                Err(error) => result
                    .startup_critical_loaded
                    .push((request_id, Err(error))),
            }
        }
        TuiEvent::StartupDecorativeLoaded {
            request_id,
            result: loaded,
        } => {
            if state.pending_startup_decorative_request_id != Some(request_id) {
                return;
            }
            state.pending_startup_decorative_request_id = None;
            match *loaded {
                Ok(loaded) => result
                    .startup_decorative_loaded
                    .push((request_id, Ok(loaded))),
                Err(error) => result
                    .startup_decorative_loaded
                    .push((request_id, Err(error))),
            }
        }
        TuiEvent::SessionPreviewLoaded {
            request_id,
            session_id,
            preview,
        } => {
            result
                .session_preview_loaded
                .push((request_id, session_id, preview));
        }
        TuiEvent::SessionSwitchLoaded {
            request_id,
            session_id,
            result: switch_result,
        } => {
            result
                .session_switch_loaded
                .push((request_id, session_id, *switch_result));
        }
        TuiEvent::RewindFinished {
            request_id,
            session_id,
            generation,
            result: rewind_result,
        } => {
            result
                .rewind_finished
                .push((request_id, session_id, generation, *rewind_result));
        }
        TuiEvent::ExportFinished {
            request_id,
            session_id,
            generation,
            result: export_result,
        } => {
            result
                .export_finished
                .push((request_id, session_id, generation, *export_result));
        }
        TuiEvent::FooterGitBranchLoaded { request_id, branch } => {
            result.footer_git_branch_loaded.push((request_id, branch));
        }
        TuiEvent::ThemeCatalogLoaded {
            request_id,
            result: catalog_result,
        } => {
            result
                .theme_catalog_loaded
                .push((request_id, catalog_result));
        }
        TuiEvent::ThemePersisted {
            request_id,
            theme_id,
            revision,
            result: persistence_result,
        } => {
            result
                .theme_persisted
                .push((request_id, theme_id, revision, persistence_result));
        }
        TuiEvent::Output(_) | TuiEvent::Activity(_) => {}
    }
    result.changed = true;
}

#[cfg(test)]
pub(crate) fn drain_stale_tui_events(receiver: &Receiver<TuiEvent>) -> DrainResult {
    let mut result = DrainResult::default();
    while let Ok(event) = receiver.try_recv() {
        if let TuiEvent::RunFinished { worker_id, .. } = event {
            result.run_finished = true;
            result.run_finished_worker_ids.push(worker_id);
        }
        result.changed = true;
    }
    result
}
pub(crate) fn picker_visible_rows(list_area: Option<ratatui::layout::Rect>) -> usize {
    list_area
        .map(|area| area.height.max(1) as usize)
        .unwrap_or(input::DEFAULT_PICKER_VISIBLE_ROWS as usize)
}

#[cfg(test)]
mod equality_tests {
    use super::*;

    fn test_config(model: &str) -> crate::config::EffectiveConfig {
        crate::config::EffectiveConfig {
            provider: Some("test-provider".to_string()),
            model: Some(model.to_string()),
            no_color: false,
            file_autocomplete_respects_gitignore: true,
            custom_providers: std::collections::BTreeMap::new(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            auth: None,
            paths: crate::config::McPaths::from_root(std::path::PathBuf::from(
                "/tmp/drain-result-tests",
            )),
        }
    }

    fn model_selection(model: &str) -> crate::tui::TuiModelSelectionResult {
        crate::tui::TuiModelSelectionResult {
            provider: "test-provider".to_string(),
            model: model.to_string(),
            notice: Some("notice".to_string()),
            service_tier: Some("default".to_string()),
            config: test_config(model),
            thinking_levels: vec![
                crate::thinking::ThinkingLevel::Default,
                crate::thinking::ThinkingLevel::High,
            ],
        }
    }

    fn model_drain(result: Result<crate::tui::TuiModelSelectionResult, String>) -> DrainResult {
        let mut drain = DrainResult::default();
        drain.model_selection_finished.push(ModelSelectionFinished {
            request_id: 7,
            session_id: Some("session".to_string()),
            generation: 3,
            result,
        });
        drain
    }

    fn rewind_payload(
        include_execution_result: bool,
        text: &str,
    ) -> crate::tui::TuiRewindWorkerResult {
        let results = if include_execution_result {
            vec![crate::checkpoints::RestoreOperationResult {
                relative_path: std::path::PathBuf::from("file.txt"),
                status: crate::checkpoints::RestoreStatus::Restored,
                reason: None,
            }]
        } else {
            Vec::new()
        };
        crate::tui::TuiRewindWorkerResult::Execution {
            execution: crate::checkpoints::RewindExecution { results },
            text: text.to_string(),
            session_record_error: None,
        }
    }

    fn rewind_drain(result: Result<crate::tui::TuiRewindWorkerResult, String>) -> DrainResult {
        let mut drain = DrainResult::default();
        drain
            .rewind_finished
            .push((11, "session".to_string(), 4, result));
        drain
    }

    #[test]
    fn theme_fields_are_part_of_drain_result_equality() {
        let mut left = DrainResult::default();
        let mut right = DrainResult::default();
        left.theme_catalog_loaded
            .push((1, Err("catalog left".to_string())));
        right
            .theme_catalog_loaded
            .push((1, Err("catalog right".to_string())));
        assert_ne!(left, right);

        left.theme_catalog_loaded.clear();
        right.theme_catalog_loaded.clear();
        left.theme_persisted
            .push((1, "theme-a".to_string(), 2, Ok(())));
        right
            .theme_persisted
            .push((1, "theme-b".to_string(), 2, Ok(())));
        assert_ne!(left, right);
    }

    #[test]
    fn model_selection_payload_and_errors_are_part_of_equality() {
        assert_ne!(
            model_drain(Ok(model_selection("model-a"))),
            model_drain(Ok(model_selection("model-b"))),
        );
        assert_ne!(
            model_drain(Ok(model_selection("model-a"))),
            model_drain(Err("selection failed".to_string())),
        );
        assert_ne!(
            model_drain(Err("selection failed: left".to_string())),
            model_drain(Err("selection failed: right".to_string())),
        );
    }

    #[test]
    fn rewind_payload_and_errors_are_part_of_equality() {
        assert_ne!(
            rewind_drain(Ok(rewind_payload(false, "same"))),
            rewind_drain(Ok(rewind_payload(true, "same"))),
        );
        assert_ne!(
            rewind_drain(Ok(rewind_payload(false, "left"))),
            rewind_drain(Ok(rewind_payload(false, "right"))),
        );
        assert_ne!(
            rewind_drain(Err("rewind failed: left".to_string())),
            rewind_drain(Err("rewind failed: right".to_string())),
        );
    }

    fn fully_populated_result(theme_catalog: crate::appearance::ThemeCatalog) -> DrainResult {
        let mut result = DrainResult {
            changed: true,
            run_finished: true,
            run_finished_worker_ids: vec![9],
            model_catalog_finished: true,
            ..Default::default()
        };
        result
            .model_catalog_loaded
            .push((1, Err("model catalog error".to_string()), 8));
        result
            .fast_mode_persisted
            .push((2, true, Err("fast mode error".to_string())));
        result.theme_catalog_loaded.push((3, Ok(theme_catalog)));
        result
            .theme_persisted
            .push((4, "theme".to_string(), 5, Err("theme error".to_string())));
        result
            .startup_critical_loaded
            .push((6, Err("startup critical error".to_string())));
        result.usage_loaded.push((
            7,
            crate::tui::usage::UsageLoadResult::Error("usage error".to_string()),
        ));
        result
            .startup_decorative_loaded
            .push((8, Err("startup decorative error".to_string())));
        result
            .custom_provider_finished
            .push(("provider".to_string(), Err("provider error".to_string())));
        result.session_preview_loaded.push((
            10,
            "session".to_string(),
            state::SessionPreviewState::Error("preview error".to_string()),
        ));
        result.session_switch_loaded.push((
            11,
            "session".to_string(),
            Err("session switch error".to_string()),
        ));
        result
            .session_title_updated
            .push(("session".to_string(), "title".to_string()));
        result.rewind_finished.push((
            12,
            "session".to_string(),
            13,
            Err("rewind error".to_string()),
        ));
        result
            .model_selection_finished
            .push(ModelSelectionFinished {
                request_id: 14,
                session_id: Some("session".to_string()),
                generation: 15,
                result: Err("model selection error".to_string()),
            });
        result
            .compaction_runtime_refresh
            .push(worker::CompactionRuntimeRefresh {
                config: test_config("model"),
                session_id: "session".to_string(),
                provider: "provider".to_string(),
                model: "model".to_string(),
            });
        result
            .footer_git_branch_loaded
            .push((16, Some("main".to_string())));
        result
    }

    #[test]
    fn identical_fully_populated_results_are_equal() {
        let home = tempfile::tempdir().unwrap();
        let result = fully_populated_result(crate::appearance::ThemeCatalog::load(home.path()));
        assert_eq!(result, result.clone());
    }
}
