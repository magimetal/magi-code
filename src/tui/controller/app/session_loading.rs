use super::super::*;
use super::{MissionControlApp, PendingSessionSwitch, completion_worker::CompletionWorker};
use crate::cancellation::{AgentCancellation, AgentCancellationHandle};
use crate::tui::sessions::commands::SessionSwitchLoad;

#[derive(Default)]
pub(super) struct SessionLoading {
    worker: Option<CompletionWorker<SessionSwitchLoad>>,
    cancel: Option<AgentCancellationHandle>,
    request: Option<(u64, String)>,
}

impl SessionLoading {
    pub(super) fn is_pending(&self) -> bool {
        self.worker.is_some()
    }

    pub(super) fn cleanup(&mut self) -> Vec<String> {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
        self.worker
            .take()
            .and_then(|worker| worker.join().err())
            .into_iter()
            .collect()
    }
}

impl MissionControlApp {
    pub(super) fn spawn_session_loading(
        &mut self,
        request_id: u64,
        session_id: String,
        ui: &mut state::MissionControlState,
        task: impl FnOnce(&AgentCancellation) -> Result<SessionSwitchLoad, String> + Send + 'static,
    ) {
        let (cancellation, cancel) = AgentCancellation::default().child_token();
        match CompletionWorker::spawn("magi-session-load", self.events.clone(), move || {
            task(&cancellation)
        }) {
            Ok(worker) => {
                self.session_load = SessionLoading {
                    worker: Some(worker),
                    cancel: Some(cancel),
                    request: Some((request_id, session_id)),
                }
            }
            Err(error) => {
                self.pending_session_switch = None;
                ui.status = format!("failed to start session loading: {error}");
            }
        }
    }

    pub(super) fn reap_session_loading(
        &mut self,
        result: &mut DrainResult,
        ui: &mut state::MissionControlState,
    ) -> bool {
        let Some(worker) = &mut self.session_load.worker else {
            return false;
        };
        if !worker.is_finished() {
            return false;
        }
        let outcome = worker.take_result();
        let ready = worker.ready_to_reap();
        let changed = outcome.is_some();
        if let Some(outcome) = outcome {
            if let Some((request_id, session_id)) = self.session_load.request.take() {
                apply_tui_event_to_state(
                    ui,
                    TuiEvent::SessionSwitchLoaded {
                        request_id,
                        session_id,
                        result: Box::new(outcome),
                    },
                    result,
                );
            } else {
                ui.status = "session load lost its request identity".into();
            }
        }
        if ready && let Some(worker) = self.session_load.worker.take() {
            let _ = worker.join();
            self.session_load.cancel = None;
        }
        changed
    }

    pub(super) fn start_new_instance(&mut self, ui: &mut state::MissionControlState) {
        if self.config.paths.workspace_required {
            self.create_workspace_session_form(ui);
            return;
        }
        let Some(context) = self.config.paths.instance.clone() else {
            return;
        };
        let config = self.default_config.clone();
        let manager = self.state.session_manager.clone();
        // Allocate identity without reading or writing storage on the UI thread.
        let history = uuid::Uuid::new_v4().to_string();
        self.next_session_switch_request_id = self.next_session_switch_request_id.saturating_add(1);
        let request_id = self.next_session_switch_request_id;
        self.pending_session_switch = Some(PendingSessionSwitch {
            request_id,
            session_id: history.clone(),
            generation: self.session_generation,
        });
        ui.status = "creating isolated session…".into();
        self.spawn_session_loading(request_id, history.clone(), ui, move |cancellation| {
            let load = || -> anyhow::Result<SessionSwitchLoad> {
                let store = crate::workspaces::WorkspaceStore::for_config_root(&config.paths.root);
                let instance = store.create_isolated_instance(
                    &context.workspace_id,
                    "session",
                    cancellation,
                )?;
                cancellation.check()?;
                let session = manager.open(history.clone())?.admit_standalone_writer()?;
                let context = store.instance_context(&instance)?;
                record_session_event(
                    Some(&session),
                    &context.cwd,
                    SessionEventKind::Diagnostic,
                    serde_json::json!({"level":"info", "message":"workspace instance created"}),
                )?;
                store.attach_history(&instance.workspace_id, &instance.id, history.try_into()?)?;
                crate::tui::sessions::commands::load_admitted_session_switch_cancellable(
                    session,
                    Some(&config),
                    None,
                    cancellation,
                )
            };
            load().map_err(|error| error.to_string())
        });
    }
}

#[cfg(test)]
mod tests;
