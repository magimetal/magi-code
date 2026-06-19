use super::{TuiEvent, send_critical, state};
use crossbeam_channel::Sender;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
};

#[derive(Debug, Clone)]
pub(super) enum WorkerFinalEvent {
    Done,
    RunCanceled {
        prompt: String,
    },
    Error(String),
    CompactionFinished {
        result: Result<Option<crate::compaction::CompactionResult>, String>,
    },
    LoginFinished {
        provider_id: String,
        result: Result<String, String>,
    },
}

impl WorkerFinalEvent {
    fn into_tui_event(self) -> TuiEvent {
        match self {
            Self::Done => TuiEvent::Done,
            Self::RunCanceled { prompt } => TuiEvent::RunCanceled { prompt },
            Self::Error(error) => TuiEvent::Error(error),
            Self::CompactionFinished { result } => TuiEvent::CompactionFinished { result },
            Self::LoginFinished {
                provider_id,
                result,
            } => TuiEvent::LoginFinished {
                provider_id,
                result,
            },
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct WorkerOutcomeState {
    final_event: Mutex<Option<WorkerFinalEvent>>,
    final_event_sent: AtomicBool,
}

impl WorkerOutcomeState {
    fn store_final_event(&self, event: Option<WorkerFinalEvent>) {
        if let Ok(mut final_event) = self.final_event.lock() {
            *final_event = event;
        }
    }

    pub(super) fn final_event(&self) -> Option<WorkerFinalEvent> {
        self.final_event.lock().ok().and_then(|event| event.clone())
    }

    fn mark_final_event_sent(&self) {
        self.final_event_sent.store(true, Ordering::SeqCst);
    }

    pub(super) fn final_event_sent(&self) -> bool {
        self.final_event_sent.load(Ordering::SeqCst)
    }
}

pub(super) struct WorkerState {
    pub(super) handle: JoinHandle<()>,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) login_manual: Option<mpsc::Sender<String>>,
    pub(super) outcome: Arc<WorkerOutcomeState>,
    pub(super) outcome_reconciled: bool,
    pub(super) steering: crate::agent::steering::AgentSteering,
    pub(super) accepts_steering: bool,
}

pub(super) fn send_completion(
    sender: &Sender<TuiEvent>,
    outcome: &WorkerOutcomeState,
    final_event: Option<WorkerFinalEvent>,
) {
    outcome.store_final_event(final_event.clone());
    if let Some(event) = final_event {
        match send_critical(sender, event.into_tui_event()) {
            Err(error) => {
                let _ = sender.try_send(TuiEvent::Error(error.to_string()));
            }
            _ => {
                outcome.mark_final_event_sent();
            }
        }
    }
    if let Err(error) = send_critical(sender, TuiEvent::RunFinished) {
        let _ = sender.try_send(TuiEvent::Error(error.to_string()));
    }
}

pub(super) fn apply_worker_final_event(
    state: &mut state::MissionControlState,
    event: WorkerFinalEvent,
) {
    match event {
        WorkerFinalEvent::Done => {
            state.finish_assistant_streaming();
            state.status = "run complete".to_string();
        }
        WorkerFinalEvent::RunCanceled { prompt } => {
            state.finish_assistant_streaming();
            let preview = crate::tui::transcript::sanitize_preview(&prompt);
            state.mark_running_prompt_canceled();
            state.record_canceled_transcript(&preview);
            state.status = format!("canceled: {preview}");
        }
        WorkerFinalEvent::Error(error) => {
            state.finish_assistant_streaming();
            state.record_error_transcript(&error);
            state.status = error;
        }
        WorkerFinalEvent::CompactionFinished { result } => match result {
            Ok(Some(result)) => {
                state.status = crate::compaction::compaction_success_message(&result);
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
        WorkerFinalEvent::LoginFinished {
            provider_id,
            result,
        } => match result {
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
    }
}
