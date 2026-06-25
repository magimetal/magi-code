use super::super::*;
use super::MissionControlApp;

impl MissionControlApp {
    pub(crate) fn start_compaction(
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
        ui_state.record_compaction_started_transcript();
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
            steering: crate::agent::steering::AgentSteering::new(),
            accepts_steering: false,
        });
    }
}
