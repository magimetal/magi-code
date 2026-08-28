use super::super::*;
use super::{
    MissionControlApp, PendingRewind, RewindRequestKind, RewindWorker, RewindWorkerDelivery,
    RewindWorkerOutcome,
};

#[derive(Debug)]
enum RewindJob {
    Changes,
    Selection,
    Plan {
        target_turn: u64,
        dry_run: bool,
    },
    Execute {
        plan: crate::checkpoints::RestorePlan,
        session: Option<Session>,
    },
}

fn bounded_rewind_diagnostic(error: impl std::fmt::Display) -> String {
    const MAX_REWIND_DIAGNOSTIC_CHARS: usize = 500;
    crate::output::sanitize_display_text(&error.to_string())
        .chars()
        .take(MAX_REWIND_DIAGNOSTIC_CHARS)
        .collect()
}

fn rewind_worker_result_kind(result: &TuiRewindWorkerResult) -> RewindRequestKind {
    match result {
        TuiRewindWorkerResult::Changes { .. } => RewindRequestKind::Changes,
        TuiRewindWorkerResult::Plan { .. } => RewindRequestKind::Plan,
        TuiRewindWorkerResult::Execution { .. } => RewindRequestKind::Execute,
    }
}

fn run_rewind_job(
    paths: crate::config::McPaths,
    session_id: String,
    cwd: PathBuf,
    job: RewindJob,
    cancel: &AtomicBool,
) -> Option<Result<TuiRewindWorkerResult, String>> {
    if cancel.load(Ordering::SeqCst) {
        return None;
    }

    let store = crate::checkpoints::CheckpointStore::from_paths(&paths);
    match job {
        RewindJob::Changes => {
            let changes = store.changes(&session_id);
            if cancel.load(Ordering::SeqCst) {
                return None;
            }
            Some(Ok(TuiRewindWorkerResult::Changes {
                text: crate::shell::format_changes_for_tui(&changes),
                plans: Vec::new(),
            }))
        }
        RewindJob::Selection => {
            let read = store.read_records(&session_id);
            let changes = store.changes_from_read(&read);
            if cancel.load(Ordering::SeqCst) {
                return None;
            }
            let text = crate::shell::format_changes_for_tui(&changes);
            let mut plans = Vec::new();
            for turn in changes
                .turns
                .iter()
                .filter(|turn| turn.changes.iter().any(|change| change.rewindable))
            {
                if cancel.load(Ordering::SeqCst) {
                    return None;
                }
                let plan = store.plan_rewind_from_read(&session_id, &cwd, turn.user_turn, &read);
                let text = crate::shell::format_rewind_plan_for_tui(&plan);
                plans.push(TuiRewindPlanPreview { plan, text });
            }
            Some(Ok(TuiRewindWorkerResult::Changes { text, plans }))
        }
        RewindJob::Plan {
            target_turn,
            dry_run,
        } => {
            let plan = store.plan_rewind(&session_id, &cwd, target_turn);
            if cancel.load(Ordering::SeqCst) {
                return None;
            }
            Some(Ok(TuiRewindWorkerResult::Plan {
                text: crate::shell::format_rewind_plan_for_tui(&plan),
                plan,
                dry_run,
            }))
        }
        RewindJob::Execute { plan, session } => {
            let execution = store.execute_plan(&plan, &cwd);
            // Once execution starts, always attempt the durable session record. The
            // filesystem mutation and its audit event must not diverge merely because
            // shutdown was requested while a blocking operation was in progress.
            let session_record_error = record_session_event(
                session.as_ref(),
                &cwd,
                SessionEventKind::Rewind,
                crate::checkpoints::rewind_event_payload(&plan, &execution),
            )
            .err()
            .map(bounded_rewind_diagnostic);
            let mut text = crate::shell::format_rewind_execution_for_tui(&execution);
            if let Some(error) = &session_record_error {
                text.push_str("\nwarning: session recording failed: ");
                text.push_str(error);
            }
            Some(Ok(TuiRewindWorkerResult::Execution {
                execution,
                text,
                session_record_error,
            }))
        }
    }
}

impl MissionControlApp {
    pub(super) fn start_rewind_changes(&mut self, ui_state: &mut state::MissionControlState) {
        let Some(session_id) = self.state.active_session_id().map(ToOwned::to_owned) else {
            ui_state.status = "/changes requires an active persisted session".to_string();
            return;
        };
        self.start_rewind_worker(
            RewindRequestKind::Changes,
            session_id,
            RewindJob::Changes,
            ui_state,
            "loading rewindable changes…",
        );
    }

    pub(super) fn start_rewind_command(
        &mut self,
        arg: Option<&str>,
        ui_state: &mut state::MissionControlState,
    ) {
        let Some(session_id) = self.state.active_session_id().map(ToOwned::to_owned) else {
            ui_state.status = "/rewind requires an active persisted session".to_string();
            return;
        };
        match crate::checkpoints::parse_rewind_target(arg) {
            Ok(crate::checkpoints::ParsedRewindTarget::NeedsSelection) => {
                self.start_rewind_worker(
                    RewindRequestKind::Plan,
                    session_id,
                    RewindJob::Selection,
                    ui_state,
                    "loading rewind targets…",
                );
            }
            Ok(crate::checkpoints::ParsedRewindTarget::Target {
                target_turn,
                dry_run,
            }) => {
                self.start_rewind_worker(
                    RewindRequestKind::Plan,
                    session_id,
                    RewindJob::Plan {
                        target_turn,
                        dry_run,
                    },
                    ui_state,
                    "planning rewind…",
                );
            }
            Err(error) => {
                ui_state.status = format!(
                    "usage: /rewind [--dry-run] --to <turn>; {}",
                    bounded_rewind_diagnostic(error)
                );
            }
        }
    }

    pub(super) fn start_rewind_execution(
        &mut self,
        plan: crate::checkpoints::RestorePlan,
        ui_state: &mut state::MissionControlState,
    ) {
        let Some(session) = self.state.current_session.clone() else {
            ui_state.status = "rewind requires an active persisted session".to_string();
            return;
        };
        if session.id() != plan.session_id {
            ui_state.status = "rewind target is no longer the active session".to_string();
            return;
        }
        self.start_rewind_worker(
            RewindRequestKind::Execute,
            session.id().to_string(),
            RewindJob::Execute {
                plan,
                session: Some(session),
            },
            ui_state,
            "applying rewind…",
        );
    }

    fn start_rewind_worker(
        &mut self,
        kind: RewindRequestKind,
        session_id: String,
        job: RewindJob,
        ui_state: &mut state::MissionControlState,
        status: &str,
    ) {
        if self.pending_rewind.is_some() {
            ui_state.status = "rewind request already in progress".to_string();
            return;
        }

        self.next_rewind_request_id = self.next_rewind_request_id.saturating_add(1);
        let request_id = self.next_rewind_request_id;
        let generation = self.session_generation;
        self.pending_rewind = Some(PendingRewind {
            request_id,
            session_id: session_id.clone(),
            generation,
            kind,
        });
        ui_state.status = status.to_string();

        let paths = self.config.paths.clone();
        let cwd = self.state.cwd.clone();
        let sender = self.events.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let worker_session_id = session_id.clone();
        let handle = thread::Builder::new()
            .name("magi-rewind".to_string())
            .spawn(move || {
                let Some(result) =
                    run_rewind_job(paths, worker_session_id.clone(), cwd, job, &worker_cancel)
                else {
                    return RewindWorkerOutcome {
                        result: None,
                        delivery: RewindWorkerDelivery::Canceled,
                    };
                };
                let delivery = match send_tui_event(
                    &sender,
                    TuiEvent::RewindFinished {
                        request_id,
                        session_id: worker_session_id,
                        generation,
                        result: Box::new(result.clone()),
                    },
                ) {
                    Ok(()) => RewindWorkerDelivery::Delivered,
                    Err(_) => RewindWorkerDelivery::Failed,
                };
                RewindWorkerOutcome {
                    result: Some(result),
                    delivery,
                }
            });
        match handle {
            Ok(handle) => self.rewind_workers.push(RewindWorker {
                request_id,
                kind,
                cancel,
                handle,
            }),
            Err(error) => {
                self.pending_rewind = None;
                ui_state.status = format!(
                    "rewind failed: could not start worker: {}",
                    bounded_rewind_diagnostic(error)
                );
            }
        }
    }

    pub(in crate::tui) fn handle_rewind_drain(
        &mut self,
        ui_state: &mut state::MissionControlState,
        drain_result: &DrainResult,
    ) -> bool {
        let mut changed = false;
        for (request_id, session_id, generation, result) in &drain_result.rewind_finished {
            let Some(pending) = self.pending_rewind.clone() else {
                continue;
            };
            if pending.request_id != *request_id
                || pending.session_id != *session_id
                || pending.generation != *generation
            {
                continue;
            }
            self.pending_rewind = None;

            if self.session_generation != *generation
                || self.state.active_session_id() != Some(session_id.as_str())
            {
                ui_state.status = "rewind result ignored; session changed".to_string();
                changed = true;
                continue;
            }
            if let Ok(worker_result) = result
                && rewind_worker_result_kind(worker_result) != pending.kind
                && !(pending.kind == RewindRequestKind::Plan
                    && matches!(worker_result, TuiRewindWorkerResult::Changes { .. }))
            {
                ui_state.status = "rewind result ignored; request changed".to_string();
                changed = true;
                continue;
            }

            match result {
                Ok(TuiRewindWorkerResult::Changes { text, plans }) => {
                    if plans.is_empty() {
                        ui_state.open_rewind_modal(text.clone(), None, true);
                        ui_state.status = if pending.kind == RewindRequestKind::Changes {
                            "showing rewindable changes"
                        } else {
                            "no rewindable file changes"
                        }
                        .to_string();
                    } else {
                        let preview_texts =
                            plans.iter().map(|preview| preview.text.clone()).collect();
                        let plans = plans.iter().map(|preview| preview.plan.clone()).collect();
                        ui_state.open_rewind_picker_with_previews(plans, preview_texts);
                        ui_state.status = "select rewind target; press Enter to apply".to_string();
                    }
                }
                Ok(TuiRewindWorkerResult::Plan {
                    plan,
                    text,
                    dry_run,
                }) => {
                    ui_state.open_rewind_modal(
                        text.clone(),
                        (!*dry_run).then_some(plan.clone()),
                        *dry_run,
                    );
                    ui_state.status = if *dry_run {
                        "showing rewind dry-run".to_string()
                    } else {
                        "previewing rewind; press Enter to apply".to_string()
                    };
                }
                Ok(TuiRewindWorkerResult::Execution {
                    execution,
                    text,
                    session_record_error,
                }) => {
                    let mut status =
                        format!("rewind complete: {} operation(s)", execution.results.len());
                    if let Some(error) = session_record_error {
                        status.push_str("; session recording failed: ");
                        status.push_str(error);
                    }
                    ui_state.status = status;
                    ui_state.open_rewind_modal(text.clone(), None, true);
                }
                Err(error) => {
                    ui_state.status =
                        format!("rewind failed: {}", bounded_rewind_diagnostic(error));
                }
            }
            changed = true;
        }
        changed
    }

    pub(in crate::tui) fn reap_rewind_workers(
        &mut self,
        ui_state: &mut state::MissionControlState,
    ) -> bool {
        let mut changed = false;
        let mut active = Vec::with_capacity(self.rewind_workers.len());
        for worker in std::mem::take(&mut self.rewind_workers) {
            if !worker.handle.is_finished() {
                active.push(worker);
                continue;
            }
            match worker.handle.join() {
                Ok(outcome) => match outcome.delivery {
                    RewindWorkerDelivery::Delivered => {}
                    RewindWorkerDelivery::Canceled => {
                        if self
                            .pending_rewind
                            .as_ref()
                            .is_some_and(|p| p.request_id == worker.request_id)
                        {
                            self.pending_rewind = None;
                            ui_state.status = "rewind request cancelled".to_string();
                            changed = true;
                        }
                    }
                    RewindWorkerDelivery::Failed => {
                        if let Some(result) = outcome.result {
                            let (session_id, generation) = self
                                .pending_rewind
                                .as_ref()
                                .filter(|p| p.request_id == worker.request_id)
                                .map(|p| (p.session_id.clone(), p.generation))
                                .unwrap_or_default();
                            let mut drain = DrainResult::default();
                            drain.rewind_finished.push((
                                worker.request_id,
                                session_id,
                                generation,
                                result,
                            ));
                            changed |= self.handle_rewind_drain(ui_state, &drain);
                        }
                    }
                },
                Err(_) => {
                    if self
                        .pending_rewind
                        .as_ref()
                        .is_some_and(|p| p.request_id == worker.request_id)
                    {
                        self.pending_rewind = None;
                        ui_state.status = "rewind worker panicked".to_string();
                        changed = true;
                    }
                }
            }
        }
        self.rewind_workers = active;
        changed
    }

    pub(super) fn cancel_rewind_workers(&self) {
        for worker in &self.rewind_workers {
            worker.cancel.store(true, Ordering::SeqCst);
        }
    }

    pub(in crate::tui) fn join_rewind_workers_for_cleanup(&mut self) -> Vec<String> {
        let mut errors = Vec::new();
        for worker in std::mem::take(&mut self.rewind_workers) {
            // Execution includes filesystem mutation followed by its audit append;
            // it is never detached during terminal teardown.
            if matches!(worker.kind, RewindRequestKind::Execute) {
                if worker.handle.join().is_err() {
                    errors.push(format!("rewind worker {} panicked", worker.request_id));
                }
                continue;
            }
            let deadline = Instant::now() + WORKER_EXIT_JOIN_TIMEOUT;
            let mut handle = Some(worker.handle);
            while !handle.as_ref().is_some_and(JoinHandle::is_finished) {
                let now = Instant::now();
                if now >= deadline {
                    errors.push(format!(
                        "rewind worker {} did not stop within {}ms; detached",
                        worker.request_id,
                        WORKER_EXIT_JOIN_TIMEOUT.as_millis()
                    ));
                    drop(handle.take());
                    break;
                }
                thread::sleep((deadline - now).min(Duration::from_millis(1)));
            }
            if let Some(handle) = handle
                && handle.join().is_err()
            {
                errors.push(format!("rewind worker {} panicked", worker.request_id));
            }
        }
        self.pending_rewind = None;
        errors
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::checkpoints::{SnapshotContext, SnapshotTool, capture_file_snapshot};
    use crate::config::McPaths;
    use crate::sessions::{SessionEventKind, SessionManager};
    use std::{fs, sync::atomic::AtomicBool};
    use tempfile::TempDir;
    #[test]
    fn selection_job_builds_cached_plan_previews() {
        let temp = TempDir::new().expect("tempdir");
        let paths = McPaths::from_root(temp.path().join("mc"));
        let store = crate::checkpoints::CheckpointStore::from_paths(&paths);
        let file = temp.path().join("notes.txt");

        fs::write(&file, "after one").unwrap();
        capture_file_snapshot(
            &SnapshotContext {
                store: store.clone(),
                paths: paths.clone(),
                session_id: "session".to_string(),
                user_turn: 1,
            },
            temp.path(),
            SnapshotTool::Edit,
            &file,
            Some(b"before"),
            Some(b"after one"),
        )
        .unwrap();
        fs::write(&file, "after two").unwrap();
        capture_file_snapshot(
            &SnapshotContext {
                store,
                paths: paths.clone(),
                session_id: "session".to_string(),
                user_turn: 2,
            },
            temp.path(),
            SnapshotTool::Edit,
            &file,
            Some(b"after one"),
            Some(b"after two"),
        )
        .unwrap();

        let result = run_rewind_job(
            paths,
            "session".to_string(),
            temp.path().to_path_buf(),
            RewindJob::Selection,
            &AtomicBool::new(false),
        )
        .expect("job result")
        .expect("successful job");
        let TuiRewindWorkerResult::Changes { text, plans } = result else {
            panic!("expected changes result");
        };

        assert!(text.contains("notes.txt"));
        assert_eq!(
            plans
                .iter()
                .map(|preview| preview.plan.target_turn)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert!(
            plans
                .iter()
                .all(|preview| preview.text.contains("notes.txt"))
        );
    }

    #[test]
    fn rewind_job_stops_before_work_when_canceled() {
        let temp = TempDir::new().expect("tempdir");
        let cancel = AtomicBool::new(true);

        assert!(
            run_rewind_job(
                McPaths::from_root(temp.path().join("mc")),
                "session".to_string(),
                temp.path().to_path_buf(),
                RewindJob::Changes,
                &cancel,
            )
            .is_none()
        );
    }

    #[test]
    fn execute_rewind_job_records_durable_result() {
        let temp = TempDir::new().expect("tempdir");
        let paths = McPaths::from_root(temp.path().join("mc"));
        let store = crate::checkpoints::CheckpointStore::from_paths(&paths);
        let file = temp.path().join("notes.txt");
        let session = SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        let session_id = session.id().to_string();

        fs::write(&file, "after").unwrap();
        capture_file_snapshot(
            &SnapshotContext {
                store: store.clone(),
                paths: paths.clone(),
                session_id: session_id.clone(),
                user_turn: 1,
            },
            temp.path(),
            SnapshotTool::Edit,
            &file,
            Some(b"before"),
            Some(b"after"),
        )
        .unwrap();
        let plan = store.plan_rewind(&session_id, temp.path(), 1);
        let result = run_rewind_job(
            paths,
            session_id,
            temp.path().to_path_buf(),
            RewindJob::Execute {
                plan,
                session: Some(session.clone()),
            },
            &AtomicBool::new(false),
        )
        .expect("job result")
        .expect("successful job");
        let TuiRewindWorkerResult::Execution {
            execution,
            session_record_error,
            ..
        } = result
        else {
            panic!("expected execution result");
        };

        assert_eq!(execution.results.len(), 1);
        assert_eq!(
            execution.results[0].status,
            crate::checkpoints::RestoreStatus::Restored
        );
        assert_eq!(fs::read_to_string(file).unwrap(), "before");
        assert!(session_record_error.is_none());
        let events = session.read_events().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind(), Some(SessionEventKind::Rewind));
        assert_eq!(events[0].payload["target_turn"], 1);
        assert!(!events[0].payload.to_string().contains("before"));
    }
}
