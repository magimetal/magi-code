use super::super::*;
use super::MissionControlApp;

impl MissionControlApp {
    pub(crate) fn sync_steering_feedback(
        &mut self,
        ui_state: &mut state::MissionControlState,
        drain_result: &DrainResult,
    ) -> bool {
        let pending = self.steering.pending_count();
        let mut changed = ui_state.set_pending_steering_count(pending);
        if pending == 0
            && self.last_steering_pending_count > 0
            && !drain_result.steering_not_injected
        {
            ui_state.show_steering_injected_feedback(Instant::now());
            changed = true;
        }
        self.last_steering_pending_count = pending;
        changed
    }

    pub(crate) fn handle_git_refresh_drain(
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

    pub(crate) fn handle_drain_git_refresh(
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

    pub(crate) fn handle_git_refresh_completion(&mut self, request_id: u64) {
        if let Some(request) = self.git_refresh.complete(request_id) {
            self.spawn_git_refresh_worker(request);
        }
    }

    pub(crate) fn refresh_git_pane(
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

    pub(crate) fn spawn_git_refresh_worker(&self, request: GitRefreshRequest) {
        let cwd = self.state.cwd.clone();
        let sender = self.events.clone();
        // fire-and-forget: git refresh is ephemeral; result returns through TUI channel and stale request ids are ignored.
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
}
