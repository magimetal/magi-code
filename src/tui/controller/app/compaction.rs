use super::super::*;
use super::MissionControlApp;
use crate::output::{ActivityId, ActivityKind, ActivityMetadata, ActivityStatus};
use std::{
    sync::atomic::AtomicU64,
    time::{SystemTime, UNIX_EPOCH},
};

static COMPACTION_ACTIVITY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

impl MissionControlApp {
    pub(crate) fn compaction_settings_snapshot(&self) -> crate::config::Settings {
        self.settings.clone()
    }
    pub(in crate::tui) fn apply_compaction_runtime_refresh(
        &mut self,
        ui_state: &mut state::MissionControlState,
        refresh: CompactionRuntimeRefresh,
    ) -> bool {
        let Some(session) = self.state.current_session.as_ref() else {
            return false;
        };
        if session.id() != refresh.session_id
            || self.state.auth_state.provider() != refresh.provider
            || self.state.model != refresh.model
            || ui_state.provider != refresh.provider
            || ui_state.model != refresh.model
        {
            return false;
        }
        let config = refresh.config;
        self.state.auth_state = config.auth_state();
        self.state.config = Some(config.clone());
        self.config = config;
        self.summarizer.refresh_config(&self.config, &self.settings);
        ui_state.provider_ready = self.state.auth_state.is_ready();
        true
    }

    pub(crate) fn start_compaction(
        &mut self,
        custom_instructions: Option<String>,
        ui_state: &mut state::MissionControlState,
    ) {
        if self.settings_persistence.is_pending() {
            ui_state.status = "settings persistence pending; action blocked".to_string();
            return;
        }
        if self.fast_mode_persistence.is_pending() {
            ui_state.status = "fast mode persistence pending; action blocked".to_string();
            return;
        }
        let Some(session) = self.state.current_session.clone() else {
            Self::apply_ui_error(
                ui_state,
                "/compact requires an active persisted session; start without --no-session or run /new",
            );
            return;
        };
        let mut active_config = self
            .state
            .config
            .clone()
            .unwrap_or_else(|| self.config.clone());
        active_config.model = Some(self.state.model.clone());
        let settings = self.compaction_settings_snapshot();
        let current_auth_state = self.state.auth_state.clone();
        ui_state.provider_ready = self.state.auth_state.is_ready();
        ui_state.status = "compacting session…".to_string();
        ui_state.record_compaction_started_transcript();
        let activity_session_id = session.id().to_string();
        let activity_provider = active_config.provider_id().to_string();
        let activity_model = active_config
            .model
            .as_deref()
            .unwrap_or_else(|| {
                crate::providers::default_model_for_provider(active_config.provider_id())
            })
            .to_string();
        let activity_id = compaction_activity_id(&activity_session_id);
        ui_state.session_usage.fold_completed_run();
        self.active_run = true;
        let cwd = self.state.cwd.clone();
        let sender = self.events.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let outcome = Arc::new(WorkerOutcomeState::default());
        ui_state.active_worker_id = Some(outcome.worker_id());
        ui_state.last_run_finished_worker_id = None;
        let worker_cancel = Arc::clone(&cancel);
        let worker_outcome = Arc::clone(&outcome);
        let session_active_time = ui_state.session_active_time.clone();
        let handle = thread::spawn(move || {
            let timing_error_sender = sender.clone();
            let _active_time =
                session_active_time.start(Some(session.clone()), cwd.clone(), move |message| {
                    let _ = send_tui_event(&timing_error_sender, TuiEvent::Error(message));
                });
            let activity_metadata = compaction_activity_metadata(
                "compaction",
                &activity_session_id,
                &activity_provider,
                &activity_model,
                None,
            );
            let _ = send_critical(
                &sender,
                TuiEvent::Activity(ActivityEvent::Started {
                    id: activity_id.clone(),
                    parent_id: None,
                    kind: ActivityKind::Compaction,
                    status: ActivityStatus::Running,
                    metadata: activity_metadata,
                }),
            );
            if worker_cancel.load(Ordering::SeqCst) {
                let error = "compaction canceled; no checkpoint was written".to_string();
                let metadata = compaction_activity_metadata(
                    "compaction",
                    &activity_session_id,
                    &activity_provider,
                    &activity_model,
                    Some("canceled before compaction request"),
                );
                send_completion(
                    &sender,
                    &worker_outcome,
                    Some(WorkerFinalEvent::CompactionFinished {
                        result: Err(error),
                        activity: CompactionActivityFinal {
                            id: activity_id.clone(),
                            status: ActivityStatus::Canceled,
                            metadata,
                            preview: None,
                        },
                        runtime_config: None,
                    }),
                );
                return;
            }

            let refreshed_auth =
                match crate::compaction::refresh_active_auth_for_compaction_if_inherited(
                    &mut active_config,
                    &settings,
                    &current_auth_state,
                ) {
                    Ok(auth_state) => auth_state,
                    Err(error) => {
                        let error = error.to_string();
                        let _ = record_session_event(
                            Some(&session),
                            &cwd,
                            SessionEventKind::Diagnostic,
                            serde_json::json!({"level":"error", "message": error}),
                        );
                        let metadata = compaction_activity_metadata(
                            "compaction",
                            &activity_session_id,
                            &activity_provider,
                            &activity_model,
                            Some("active credential refresh failed; no checkpoint was written"),
                        );
                        send_completion(
                            &sender,
                            &worker_outcome,
                            Some(WorkerFinalEvent::CompactionFinished {
                                result: Err(error.clone()),
                                activity: CompactionActivityFinal {
                                    id: activity_id,
                                    status: ActivityStatus::Failed,
                                    metadata,
                                    preview: Some(crate::output::redact_sensitive_text(&error)),
                                },
                                runtime_config: None,
                            }),
                        );
                        return;
                    }
                };
            let runtime_config = refreshed_auth.map(|_| {
                Box::new(CompactionRuntimeRefresh {
                    config: active_config.clone(),
                    session_id: activity_session_id.clone(),
                    provider: activity_provider.clone(),
                    model: activity_model.clone(),
                })
            });
            if worker_cancel.load(Ordering::SeqCst) {
                let error = "compaction canceled; no checkpoint was written".to_string();
                let metadata = compaction_activity_metadata(
                    "compaction",
                    &activity_session_id,
                    &activity_provider,
                    &activity_model,
                    Some("canceled before compaction request"),
                );
                send_completion(
                    &sender,
                    &worker_outcome,
                    Some(WorkerFinalEvent::CompactionFinished {
                        result: Err(error),
                        activity: CompactionActivityFinal {
                            id: activity_id,
                            status: ActivityStatus::Canceled,
                            metadata,
                            preview: None,
                        },
                        runtime_config,
                    }),
                );
                return;
            }

            let mut usage_sink =
                events::TuiOutputSink::new(sender.clone(), Arc::new(|_| {}), String::new());
            usage_sink.usage_source = "compaction";
            usage_sink.usage_recorder = Some(Arc::new(
                crate::tui::session_usage::SessionUsageRecorder::new(
                    Some(session.clone()),
                    cwd.clone(),
                    Arc::clone(&worker_outcome.usage),
                ),
            ));
            let mut usage = crate::agent::provider_stream::CompactionUsage::default();
            let mut sequence = 0;
            let result = crate::compaction::compact_session_observed(
                crate::compaction::CompactSessionJob {
                    active_config,
                    settings,
                    session: session.clone(),
                    cwd: cwd.clone(),
                    cancellation: crate::cancellation::AgentCancellation::new(Arc::clone(
                        &worker_cancel,
                    )),
                    custom_instructions,
                    additional_instructions: None,
                },
                &mut |provider, event| {
                    if matches!(
                        event,
                        crate::compaction::CompactionObservation::RequestStarted
                    ) {
                        sequence += 1;
                    }
                    usage.observe(provider, event, sequence, &mut Some(&mut usage_sink))
                },
            )
            .map_err(|error| error.to_string());
            let (status, metadata, preview) = match &result {
                Ok(Some(value)) => (
                    ActivityStatus::Success,
                    compaction_activity_metadata(
                        "compaction",
                        &value.session_id,
                        &value.provider,
                        &value.model,
                        None,
                    ),
                    Some(crate::output::redact_sensitive_text(&value.summary)),
                ),
                Ok(None) => (
                    ActivityStatus::Failed,
                    compaction_activity_metadata(
                        "compaction",
                        &activity_session_id,
                        &activity_provider,
                        &activity_model,
                        Some("empty summary; no checkpoint was written"),
                    ),
                    None,
                ),
                Err(error) if worker_cancel.load(Ordering::SeqCst) => (
                    ActivityStatus::Canceled,
                    compaction_activity_metadata(
                        "compaction",
                        &activity_session_id,
                        &activity_provider,
                        &activity_model,
                        Some("canceled; no checkpoint was written"),
                    ),
                    Some(crate::output::redact_sensitive_text(error)),
                ),
                Err(error) => (
                    ActivityStatus::Failed,
                    compaction_activity_metadata(
                        "compaction",
                        &activity_session_id,
                        &activity_provider,
                        &activity_model,
                        Some("failed; no checkpoint was written"),
                    ),
                    Some(crate::output::redact_sensitive_text(error)),
                ),
            };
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
                Some(WorkerFinalEvent::CompactionFinished {
                    result,
                    activity: CompactionActivityFinal {
                        id: activity_id,
                        status,
                        metadata,
                        preview,
                    },
                    runtime_config,
                }),
            );
        });
        self.worker = Some(WorkerState {
            handle,
            cancel,
            login_manual: None,
            outcome,
            outcome_reconciled: false,
            shutdown_policy: WorkerShutdownPolicy::Cancel,
            steering: crate::agent::steering::AgentSteering::new(),
            accepts_steering: false,
        });
    }
}

fn compaction_activity_id(session_id: &str) -> ActivityId {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let sequence = COMPACTION_ACTIVITY_SEQUENCE.fetch_add(1, Ordering::SeqCst);
    ActivityId::new(format!("compaction:{session_id}:{millis}:{sequence}"))
}

fn compaction_activity_metadata(
    label: &str,
    session_id: &str,
    provider: &str,
    model: &str,
    note: Option<&str>,
) -> ActivityMetadata {
    let mut metadata = ActivityMetadata::new(label);
    metadata.fields = vec![
        ("session_id".to_string(), session_id.to_string()),
        ("provider".to_string(), provider.to_string()),
        ("model".to_string(), model.to_string()),
    ];
    if let Some(note) = note {
        metadata.detail = Some(note.to_string());
        metadata.fields.push(("note".to_string(), note.to_string()));
    }
    metadata
}
