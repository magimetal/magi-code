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

    pub(crate) footer_git_branch_loaded: Vec<(u64, Option<String>)>,
}

fn theme_catalog_result_eq(
    left: &Result<crate::appearance::ThemeCatalog, String>,
    right: &Result<crate::appearance::ThemeCatalog, String>,
) -> bool {
    match (left, right) {
        (Ok(left), Ok(right)) => {
            left.entries() == right.entries() && left.diagnostics() == right.diagnostics()
        }
        (Err(left), Err(right)) => left == right,
        _ => false,
    }
}

impl PartialEq for DrainResult {
    fn eq(&self, other: &Self) -> bool {
        self.changed == other.changed
            && self.run_finished == other.run_finished
            && self.run_finished_worker_ids == other.run_finished_worker_ids
            && self.model_catalog_finished == other.model_catalog_finished
            && self.model_catalog_loaded.len() == other.model_catalog_loaded.len()
            && self.fast_mode_persisted == other.fast_mode_persisted
            && self.theme_catalog_loaded.len() == other.theme_catalog_loaded.len()
            && self
                .theme_catalog_loaded
                .iter()
                .zip(&other.theme_catalog_loaded)
                .all(|(left, right)| {
                    left.0 == right.0 && theme_catalog_result_eq(&left.1, &right.1)
                })
            && self.theme_persisted == other.theme_persisted
            && self.usage_loaded == other.usage_loaded
            && self.startup_critical_loaded.len() == other.startup_critical_loaded.len()
            && self
                .startup_critical_loaded
                .iter()
                .zip(&other.startup_critical_loaded)
                .all(|(left, right)| left.0 == right.0 && left.1.is_ok() == right.1.is_ok())
            && self.startup_decorative_loaded == other.startup_decorative_loaded
            && self.custom_provider_finished == other.custom_provider_finished
            && self.session_preview_loaded == other.session_preview_loaded
            && self.session_switch_loaded.len() == other.session_switch_loaded.len()
            && self
                .session_switch_loaded
                .iter()
                .zip(&other.session_switch_loaded)
                .all(|(left, right)| {
                    left.0 == right.0 && left.1 == right.1 && left.2.is_ok() == right.2.is_ok()
                })
            && self.session_title_updated == other.session_title_updated
            && self.footer_git_branch_loaded == other.footer_git_branch_loaded
    }
}

impl Eq for DrainResult {}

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

pub(crate) fn drain_tui_events_budgeted(
    receiver: &Receiver<TuiEvent>,
    state: &mut state::MissionControlState,
    budget: DrainBudget,
) -> DrainOutcome {
    drain_tui_events_budgeted_with_clock(receiver, state, budget, Instant::now)
}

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
    if let WorkerFinalEventEffect::CustomProviderFinished {
        provider_id,
        result: outcome,
    } = apply_worker_final_event(state, event)
    {
        result.custom_provider_finished.push((provider_id, outcome));
    }
}

pub(crate) fn apply_control_event_to_state(
    state: &mut state::MissionControlState,
    event: TuiEvent,
    result: &mut DrainResult,
) {
    match event {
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
        } => {
            apply_worker_final_event_to_state(
                state,
                TuiEvent::CompactionFinishedAuthoritative {
                    result: outcome,
                    activity,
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
