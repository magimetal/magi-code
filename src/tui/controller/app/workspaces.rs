use super::super::*;
use super::{
    MissionControlApp,
    completion_worker::CompletionWorker,
    session_runtime::{ParkedSession, SessionRuntime},
};
use crate::{
    cancellation::{AgentCancellation, AgentCancellationHandle},
    tui::workspaces::{WorkspaceForm, WorkspaceOperation, WorkspaceRow, WorkspaceTarget},
    workspaces::{ActiveInstanceId, WorkspaceInventory, WorkspaceStore},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Default)]
pub(super) struct WorkspacesRuntime {
    inventory: WorkspaceInventory,
    worker: Option<CompletionWorker<WorkspaceLoad>>,
    cancel: Option<AgentCancellationHandle>,
    initialized: bool,
}

struct WorkspaceLoad {
    inventory: WorkspaceInventory,
    sessions: Vec<SessionSwitchLoad>,
    selected: Option<ActiveInstanceId>,
    notice: Option<String>,
}

impl WorkspacesRuntime {
    pub(super) fn cleanup(&mut self) -> Option<String> {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
        self.worker.take().and_then(|worker| worker.join().err())
    }
    pub(super) fn is_pending(&self) -> bool {
        self.worker.is_some()
    }
}

impl MissionControlApp {
    pub(super) fn invalidate_workspace_inventory(&mut self) {
        self.workspaces.initialized = false;
    }

    pub(super) fn poll_workspaces(&mut self, ui: &mut state::MissionControlState) -> bool {
        if !self.config.paths.workspace_required
            || self.startup_readiness != StartupReadiness::Ready
        {
            return false;
        }
        if !self.workspaces.initialized {
            self.workspaces.initialized = true;
            self.load_workspaces(None, Vec::new(), ui);
        }
        let mut changed = false;
        if self
            .workspaces
            .worker
            .as_ref()
            .is_some_and(|worker| worker.is_finished())
        {
            let worker = self
                .workspaces
                .worker
                .take()
                .expect("finished workspace worker");
            self.workspaces.cancel = None;
            ui.modals.workspaces.loading = false;
            match worker.join() {
                Ok(Some(load)) => {
                    self.workspaces.inventory = load.inventory;
                    ui.modals.workspaces.notice = load.notice.clone();
                    if let Some(notice) = load.notice {
                        ui.status = notice;
                    }
                    for loaded in load.sessions {
                        if self.state.active_session_id() == Some(loaded.session.id()) {
                            continue;
                        }
                        let shell = ShellState::new(
                            self.state.session_manager.clone(),
                            Some(loaded.session.clone()),
                            self.state.cwd.clone(),
                            self.state.model.clone(),
                            self.state.auth_state.clone(),
                        )
                        .with_config(self.default_config.clone())
                        .with_herdr_reporter(self.state.herdr_reporter.clone());
                        let Some(runtime_data) = loaded.runtime else {
                            continue;
                        };
                        match SessionRuntime::from_loaded(self, shell, runtime_data) {
                            Ok(mut runtime) => {
                                let id = runtime.instance_id().clone();
                                let mut destination = runtime.with_app(self, |app| {
                                    let mut destination =
                                        app.initial_ui_state(app.image_cell_pixels);
                                    destination.clear_prompt_input();
                                    destination.startup_prompt_queued = false;
                                    apply_session_hydration_snapshot(
                                        &mut destination,
                                        loaded.snapshot,
                                    );
                                    destination.modals.bash_approval = None;
                                    destination.set_primary_agents(ui.primary_agents.clone());
                                    destination.set_selected_primary_agent_id(
                                        app.settings.selected_primary_agent.as_deref(),
                                    );
                                    app.restore_session_preferences(
                                        &mut destination,
                                        loaded.preferences.clone(),
                                    );
                                    app.session_title = loaded.latest_title.clone();
                                    destination.status = loaded.status.clone();
                                    destination
                                });
                                apply_footer_context(
                                    &mut destination,
                                    Some(&loaded.session),
                                    loaded.latest_title.as_deref(),
                                    &runtime.state.cwd,
                                );
                                self.parked_sessions.insert(
                                    id,
                                    ParkedSession {
                                        runtime,
                                        ui: destination,
                                    },
                                );
                            }
                            Err(error) => self.workspaces.inventory.errors.push(format!(
                                "history {}: {error}; retry after owner exits",
                                loaded.session.id()
                            )),
                        }
                    }
                    let selected = load
                        .selected
                        .filter(|id| self.parked_sessions.contains_key(id))
                        .or_else(|| {
                            if self.state.current_session.is_some() {
                                return None;
                            }
                            self.workspaces
                                .inventory
                                .selected
                                .clone()
                                .filter(|id| self.parked_sessions.contains_key(id))
                                .or_else(|| self.parked_sessions.keys().next().cloned())
                        });
                    if let Some(id) = selected
                        && (self.state.current_session.is_none() || id != self.instance_id)
                        && let Some(history) = self
                            .parked_sessions
                            .get(&id)
                            .and_then(|parked| parked.runtime.state.active_session_id())
                            .map(str::to_owned)
                    {
                        self.activate_parked_session(&history, ui);
                    }
                    if self.state.current_session.is_none()
                        && self.workspaces.inventory.workspaces.is_empty()
                        && self.workspaces.inventory.errors.is_empty()
                    {
                        self.open_workspace_form(WorkspaceOperation::CreateWorkspace, ui);
                    }
                }
                Ok(None) => {
                    ui.status = "Workspace result missing; Ctrl-L to retry".into();
                }
                Err(error) => {
                    ui.status = format!(
                        "workspace operation failed: {error}; repair reported root/record, then Ctrl-L to retry"
                    );
                    ui.modals.workspaces.notice = Some(ui.status.clone());
                    if let Some(form) = &mut ui.modals.workspaces.form {
                        form.error = Some(ui.status.clone());
                    }
                }
            }
            changed = true;
        }
        changed | self.refresh_workspace_rows(ui)
    }

    fn refresh_workspace_rows(&self, ui: &mut state::MissionControlState) -> bool {
        let old_target = ui
            .modals
            .workspaces
            .rows
            .get(ui.modals.workspaces.selected)
            .map(|row| row.target.clone());
        let mut rows = Vec::new();
        for workspace in &self.workspaces.inventory.workspaces {
            rows.push(WorkspaceRow {
                target: WorkspaceTarget::Workspace(workspace.id.clone()),
                name: workspace.name.clone(),
                status: String::new(),
                current: false,
            });
            for instance in self
                .workspaces
                .inventory
                .instances
                .iter()
                .filter(|instance| instance.workspace_id == workspace.id)
            {
                let current = self
                    .config
                    .paths
                    .instance
                    .as_ref()
                    .is_some_and(|context| context.instance_id == instance.id);
                let display = if current {
                    Some(&*ui)
                } else {
                    self.parked_sessions
                        .get(&instance.id)
                        .map(|parked| &parked.ui)
                };
                let status = display
                    .map(|display| {
                        if display.modals.bash_approval.is_some() {
                            "[needs-input]"
                        } else if display.running_prompt_cancelable() {
                            "[running]"
                        } else if display.status.to_lowercase().contains("error")
                            || display.status.to_lowercase().contains("failed")
                        {
                            "[error]"
                        } else if display.running_prompt.as_ref().is_some_and(|prompt| {
                            prompt.status != state::prompt_state::RunningPromptStatus::Running
                        }) || display.status.to_lowercase().contains("cancel")
                            || display.status.to_lowercase().contains("interrupt")
                        {
                            "[interrupted]"
                        } else {
                            "[idle]"
                        }
                    })
                    .unwrap_or("[error: Ctrl-L retry]");
                rows.push(WorkspaceRow {
                    target: WorkspaceTarget::Instance(
                        workspace.id.clone(),
                        instance.id.clone(),
                        instance
                            .history_id
                            .as_ref()
                            .map(|id| id.as_str().to_owned()),
                    ),
                    name: instance.name.clone(),
                    status: status.to_owned(),
                    current,
                });
            }
            if ui.modals.workspaces.history_visible {
                // Retained history rows are collected off-thread, independently of active instances.
                for (id, name) in self
                    .workspaces
                    .inventory
                    .histories
                    .iter()
                    .filter(|(workspace_id, _, _)| workspace_id == &workspace.id)
                    .map(|(_, id, name)| (id, name))
                {
                    rows.push(WorkspaceRow {
                        target: WorkspaceTarget::History(workspace.id.clone(), id.clone()),
                        name: name.clone(),
                        status: "[history: Enter loads into selected session]".into(),
                        current: false,
                    });
                }
            }
        }
        for error in &self.workspaces.inventory.errors {
            rows.push(WorkspaceRow {
                target: WorkspaceTarget::Recovery,
                name: error.clone(),
                status: "[error]".into(),
                current: false,
            });
        }
        let changed = rows != ui.modals.workspaces.rows;
        ui.modals.workspaces.rows = rows;
        ui.modals.workspaces.selected = old_target
            .and_then(|target| {
                ui.modals
                    .workspaces
                    .rows
                    .iter()
                    .position(|row| row.target == target)
            })
            .unwrap_or(ui.modals.workspaces.selected)
            .min(ui.modals.workspaces.rows.len().saturating_sub(1));
        changed
    }

    fn load_workspaces(
        &mut self,
        operation: Option<(WorkspaceOperation, String, Vec<PathBuf>)>,
        retired: Vec<SessionRuntime>,
        ui: &mut state::MissionControlState,
    ) {
        if self.workspaces.worker.is_some() {
            ui.status = "workspace operation pending".into();
            return;
        }
        let config = self.default_config.clone();
        let manager = self.state.session_manager.clone();
        let mut attached = self
            .parked_sessions
            .keys()
            .cloned()
            .collect::<std::collections::HashSet<_>>();
        if self.state.current_session.is_some() {
            attached.insert(self.instance_id.clone());
        }
        let (cancellation, cancel) = AgentCancellation::default().child_token();
        ui.modals.workspaces.loading = true;
        match CompletionWorker::spawn("workspaces", self.events.clone(), move || {
            let task = || -> anyhow::Result<WorkspaceLoad> {
                for mut runtime in retired {
                    runtime.shutdown();
                    drop(runtime);
                }
                let store = WorkspaceStore::for_config_root(&config.paths.root);
                let mut selected = None;
                let mut notice = None;
                if let Some((operation, name, roots)) = operation {
                    let operation_result = (|| -> anyhow::Result<()> {
                        cancellation.check()?;
                        match operation {
                            WorkspaceOperation::LoadHistory(_) => anyhow::bail!(
                                "history loading requires a selected destination session"
                            ),
                            WorkspaceOperation::CreateWorkspace => {
                                let workspace = store.create_workspace(&name, &roots)?;
                                let instance = store
                                    .create_isolated_instance(
                                        &workspace.id,
                                        &crate::workspaces::random_session_name(),
                                        &cancellation,
                                    )
                                    .map_err(|error| {
                                        anyhow::anyhow!(
                                            "workspace {} created, first session failed: {error}; select workspace and Ctrl-N to retry",
                                            workspace.id
                                        )
                                    })?;
                                selected = Some(instance.id);
                            }
                            WorkspaceOperation::EditRoots(workspace) => {
                                store.replace_roots(&workspace, &roots)?;
                                notice = Some("Roots saved — new sessions only".into());
                            }
                            WorkspaceOperation::CreateSession(workspace) => {
                                selected = Some(
                                    store
                                        .create_isolated_instance(&workspace, &name, &cancellation)?
                                        .id,
                                );
                            }
                            WorkspaceOperation::RenameSession(workspace, id) => {
                                store.rename_instance(&workspace, &id, &name, &manager)?;
                                selected = Some(id);
                            }
                            WorkspaceOperation::DeleteSession(workspace, id) => {
                                store.remove_instance_copies(&workspace, &id, &manager, true)?;
                                notice = Some("Working directories deleted; history retained. Ctrl-H shows workspace history.".into());
                            }
                            WorkspaceOperation::DeleteWorkspace(workspace) => {
                                let (instances, damaged) = store.list_instances(&workspace)?;
                                anyhow::ensure!(
                                    damaged.is_empty(),
                                    "damaged session records: {}; repair before deleting workspace",
                                    damaged.join(", ")
                                );
                                for instance in instances {
                                    cancellation.check()?;
                                    store.remove_instance_copies(
                                        &workspace,
                                        &instance.id,
                                        &manager,
                                        true,
                                    )?;
                                }
                                store.delete_workspace(&workspace, &manager, true)?;
                                notice = Some("Workspace and retained histories deleted; source roots unchanged".into());
                            }
                        }
                        Ok(())
                    })();
                    if let Err(error) = operation_result {
                        notice = Some(format!(
                            "workspace operation failed: {error}; published records retained; repair and retry"
                        ));
                    }
                }
                let mut inventory = store.inventory()?;
                let mut sessions = Vec::new();
                for instance in &mut inventory.instances {
                    if cancellation.is_canceled() {
                        notice = Some("Workspace operation interrupted; published records retained. Ctrl-L to retry restoration".into());
                        break;
                    }
                    if attached.contains(&instance.id) {
                        continue;
                    }
                    let result = (|| -> anyhow::Result<_> {
                        *instance = store.ensure_instance_history(instance, &manager)?;
                        store.instance_context(instance)?;
                        let session = manager.open_existing(
                            instance
                                .history_id
                                .as_ref()
                                .expect("history admitted")
                                .as_str(),
                        )?;
                        crate::tui::sessions::commands::load_admitted_session_switch_cancellable(
                            session,
                            Some(&config),
                            None,
                            &cancellation,
                        )
                    })();
                    match result {
                        Ok(loaded) => sessions.push(loaded),
                        Err(error) => inventory.errors.push(format!("{} / {}: {error}; repair root/record or release history owner, then Ctrl-L", instance.workspace_id, instance.id)),
                    }
                }
                Ok(WorkspaceLoad {
                    inventory,
                    sessions,
                    selected,
                    notice,
                })
            };
            task().map_err(|error| error.to_string())
        }) {
            Ok(worker) => {
                self.workspaces.worker = Some(worker);
                self.workspaces.cancel = Some(cancel);
            }
            Err(error) => {
                ui.modals.workspaces.loading = false;
                ui.status = format!("start workspace operation: {error}");
            }
        }
    }

    fn open_workspace_form(
        &mut self,
        operation: WorkspaceOperation,
        ui: &mut state::MissionControlState,
    ) {
        let name = match &operation {
            WorkspaceOperation::CreateSession(_) => crate::workspaces::random_session_name(),
            WorkspaceOperation::RenameSession(_, id) => self
                .workspaces
                .inventory
                .instances
                .iter()
                .find(|instance| &instance.id == id)
                .map(|instance| instance.name.clone())
                .unwrap_or_default(),
            WorkspaceOperation::EditRoots(id) => self
                .workspaces
                .inventory
                .workspaces
                .iter()
                .find(|workspace| &workspace.id == id)
                .map(|workspace| workspace.name.clone())
                .unwrap_or_default(),
            _ => String::new(),
        };
        let roots = match &operation {
            WorkspaceOperation::EditRoots(id) => self
                .workspaces
                .inventory
                .workspaces
                .iter()
                .find(|workspace| &workspace.id == id)
                .map(|workspace| {
                    workspace
                        .roots
                        .roots
                        .iter()
                        .map(|root| root.source_path.display().to_string())
                        .collect::<Vec<_>>()
                        .join("; ")
                })
                .unwrap_or_default(),
            _ => String::new(),
        };
        ui.modals.workspaces.form = Some(WorkspaceForm::new(operation, &name, &roots));
        ui.hide_autocomplete();
    }

    pub(super) fn workspace_key(
        &mut self,
        key: KeyEvent,
        rows: usize,
        ui: &mut state::MissionControlState,
    ) {
        if self.workspaces.is_pending() {
            if key.code == KeyCode::Esc
                && let Some(cancel) = &self.workspaces.cancel
            {
                cancel.cancel();
                ui.status = "Cancel requested; published records and histories retained".into();
            }
            return;
        }
        if ui.modals.workspaces.form.is_some() {
            if key.code == KeyCode::Esc {
                ui.modals.workspaces.form = None;
                return;
            }
            if key.code == KeyCode::Enter {
                self.submit_workspace_form(ui);
                return;
            }
            let form = ui.modals.workspaces.form.as_mut().expect("form open");
            if matches!(key.code, KeyCode::Tab | KeyCode::BackTab)
                && matches!(form.operation, WorkspaceOperation::CreateWorkspace)
            {
                form.edit_roots = !form.edit_roots;
                return;
            }
            let field = if form.edit_roots {
                &mut form.roots
            } else {
                &mut form.name
            };
            match key.code {
                KeyCode::Backspace => {
                    field.backspace();
                }
                KeyCode::Delete => {
                    field.delete_forward();
                }
                KeyCode::Left => field.move_left(),
                KeyCode::Right => field.move_right(),
                KeyCode::Home => field.move_home(),
                KeyCode::End => field.move_end(),
                KeyCode::Char(ch)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                        && field.value().len() < 16 * 1024 =>
                {
                    field.insert_char(ch);
                }
                _ => {}
            }
            return;
        }
        let target = ui
            .modals
            .workspaces
            .rows
            .get(ui.modals.workspaces.selected)
            .map(|row| row.target.clone());
        let workspace = match &target {
            Some(
                WorkspaceTarget::Workspace(id)
                | WorkspaceTarget::Instance(id, ..)
                | WorkspaceTarget::History(id, _),
            ) => Some(id.clone()),
            _ => None,
        };
        match (key.code, key.modifiers) {
            (KeyCode::Up | KeyCode::PageUp, KeyModifiers::NONE) => {
                let step = if key.code == KeyCode::PageUp {
                    rows.max(1)
                } else {
                    1
                };
                ui.modals.workspaces.selected = ui.modals.workspaces.selected.saturating_sub(step);
            }
            (KeyCode::Down | KeyCode::PageDown, KeyModifiers::NONE) => {
                let step = if key.code == KeyCode::PageDown {
                    rows.max(1)
                } else {
                    1
                };
                ui.modals.workspaces.selected = ui
                    .modals
                    .workspaces
                    .selected
                    .saturating_add(step)
                    .min(ui.modals.workspaces.rows.len().saturating_sub(1));
            }
            (KeyCode::Enter, KeyModifiers::NONE) => match target {
                Some(WorkspaceTarget::Instance(_, _, Some(history))) => {
                    self.start_session_switch_worker(history, ui);
                }
                Some(WorkspaceTarget::History(workspace, history))
                    if self
                        .config
                        .paths
                        .instance
                        .as_ref()
                        .is_some_and(|context| context.workspace_id == workspace) =>
                {
                    self.open_workspace_form(WorkspaceOperation::LoadHistory(history), ui);
                }
                Some(WorkspaceTarget::History(..)) => {
                    ui.status = "Select a destination session in this workspace first; history loading keeps its working directories".into();
                }
                _ => {}
            },
            (KeyCode::Char('w'), KeyModifiers::CONTROL) => {
                self.open_workspace_form(WorkspaceOperation::CreateWorkspace, ui);
            }
            (KeyCode::Char('n'), KeyModifiers::CONTROL) => {
                if let Some(workspace) = workspace {
                    self.open_workspace_form(WorkspaceOperation::CreateSession(workspace), ui);
                }
            }
            (KeyCode::Char('e'), KeyModifiers::CONTROL) => {
                if let Some(workspace) = workspace {
                    self.open_workspace_form(WorkspaceOperation::EditRoots(workspace), ui);
                }
            }
            (KeyCode::Char('r'), KeyModifiers::CONTROL) => {
                if let Some(WorkspaceTarget::Instance(workspace, id, _)) = target {
                    self.open_workspace_form(WorkspaceOperation::RenameSession(workspace, id), ui);
                }
            }
            (KeyCode::Char('d'), KeyModifiers::CONTROL) => match target {
                Some(WorkspaceTarget::Instance(workspace, id, _)) => {
                    self.open_workspace_form(WorkspaceOperation::DeleteSession(workspace, id), ui);
                }
                Some(WorkspaceTarget::Workspace(workspace)) => {
                    self.open_workspace_form(WorkspaceOperation::DeleteWorkspace(workspace), ui);
                }
                _ => {}
            },
            (KeyCode::Char('h'), KeyModifiers::CONTROL) => {
                ui.modals.workspaces.history_visible = !ui.modals.workspaces.history_visible;
                self.refresh_workspace_rows(ui);
            }
            (KeyCode::Char('l'), KeyModifiers::CONTROL) => {
                self.load_workspaces(None, Vec::new(), ui)
            }
            _ => {}
        }
    }

    fn submit_workspace_form(&mut self, ui: &mut state::MissionControlState) {
        let form = ui
            .modals
            .workspaces
            .form
            .as_ref()
            .expect("form open")
            .clone();
        if let WorkspaceOperation::LoadHistory(history) = &form.operation {
            if form.name.value() != "LOAD" {
                ui.modals.workspaces.form.as_mut().expect("form open").error =
                    Some("Type LOAD to confirm conversation replacement".into());
                return;
            }
            ui.modals.workspaces.form = None;
            self.start_history_reload(history.clone(), ui);
            return;
        }
        let validation = (|| -> anyhow::Result<Vec<PathBuf>> {
            if form.confirmation().is_some() {
                anyhow::ensure!(
                    form.name.value() == "DELETE",
                    "Type DELETE to confirm irreversible loss"
                );
            } else if !matches!(form.operation, WorkspaceOperation::EditRoots(_)) {
                crate::workspaces::validate_display_name(form.name.value())?;
            }
            if !form.has_roots() {
                return Ok(Vec::new());
            }
            let roots = form
                .roots
                .value()
                .split(';')
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .map(PathBuf::from)
                .collect::<Vec<_>>();
            anyhow::ensure!(!roots.is_empty(), "At least one absolute root required");
            anyhow::ensure!(
                roots.iter().all(|path| path.is_absolute()),
                "Root paths must be absolute; launch cwd is not used"
            );
            Ok(roots)
        })();
        let roots = match validation {
            Ok(roots) => roots,
            Err(error) => {
                ui.modals.workspaces.form.as_mut().expect("form open").error =
                    Some(error.to_string());
                return;
            }
        };
        let affected = self
            .workspaces
            .inventory
            .instances
            .iter()
            .filter(|instance| match &form.operation {
                WorkspaceOperation::RenameSession(_, id)
                | WorkspaceOperation::DeleteSession(_, id) => &instance.id == id,
                WorkspaceOperation::DeleteWorkspace(id) => &instance.workspace_id == id,
                _ => false,
            })
            .map(|instance| instance.id.clone())
            .collect::<Vec<_>>();
        let busy = self.pending_session_switch.is_some()
            || self.session_load.is_pending()
            || self.settings_persistence.is_pending()
            || self.auth_worker.is_some()
            || self.startup_readiness != StartupReadiness::Ready
            || affected.iter().any(|id| {
                if id == &self.instance_id {
                    self.worker.is_some()
                        || self.active_run
                        || ui.modals.bash_approval.is_some()
                        || self.preference_save_worker.is_some()
                        || !self.model_selection_workers.is_empty()
                        || !self.rewind_workers.is_empty()
                        || !self.export_workers.is_empty()
                        || self.diff_worker.is_pending()
                } else {
                    self.parked_sessions.get(id).is_some_and(|parked| {
                        parked.runtime.lifecycle_is_busy()
                            || parked.ui.modals.bash_approval.is_some()
                    })
                }
            });
        if busy {
            ui.modals.workspaces.form.as_mut().expect("form open").error = Some("Wait for session workers/approvals to retire; stop running session before renaming or deleting".into());
            return;
        }
        if affected.contains(&self.instance_id) {
            let mut config = self.default_config.clone();
            config.paths = crate::config::McPaths::from_root_and_project_dir(
                config.paths.root.clone(),
                config.paths.state.join("workspace-startup"),
            );
            config.paths.workspace_required = true;
            let shell = ShellState::new(
                self.state.session_manager.clone(),
                None,
                config.paths.state.join("workspace-startup"),
                self.state.model.clone(),
                config.auth_state(),
            )
            .with_config(config);
            match SessionRuntime::new(self, shell, None) {
                Ok(runtime) => {
                    let mut destination = self.initial_ui_state(self.image_cell_pixels);
                    destination.reset_for_new_session();
                    self.activate_session_runtime(runtime, destination, ui);
                }
                Err(error) => {
                    ui.status = error.to_string();
                    return;
                }
            }
        }
        let retired = affected
            .iter()
            .filter_map(|id| self.parked_sessions.remove(id))
            .map(|parked| parked.runtime)
            .collect();
        ui.modals.workspaces.form = None;
        self.load_workspaces(
            Some((form.operation, form.name.value().to_owned(), roots)),
            retired,
            ui,
        );
    }
}

impl MissionControlApp {
    pub(super) fn workspace_mouse(
        &mut self,
        mouse: crossterm::event::MouseEvent,
        area: ratatui::layout::Rect,
        ui: &mut state::MissionControlState,
    ) {
        use crossterm::event::{MouseButton, MouseEventKind};
        if ui.modals.workspaces.form.is_some() {
            return;
        }
        let Some(pane) =
            render::layout_for(area, ui).header_modal_area(state::ModalKind::Workspaces)
        else {
            return;
        };
        let text = render::content_text_area_for_pane(render::TuiPane::Workspaces, pane);
        if !text.contains((mouse.column, mouse.row).into()) {
            return;
        }
        ui.focus_header_modal(state::ModalKind::Workspaces);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                ui.modals.workspaces.selected = ui
                    .modals
                    .workspaces
                    .offset(text.height)
                    .saturating_add(usize::from(mouse.row.saturating_sub(text.y)))
                    .min(ui.modals.workspaces.rows.len().saturating_sub(1));
                if matches!(
                    ui.modals
                        .workspaces
                        .rows
                        .get(ui.modals.workspaces.selected)
                        .map(|row| &row.target),
                    Some(WorkspaceTarget::Instance(..))
                ) {
                    self.workspace_key(
                        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                        usize::from(text.height),
                        ui,
                    );
                }
            }
            MouseEventKind::ScrollUp => self.workspace_key(
                KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
                usize::from(text.height),
                ui,
            ),
            MouseEventKind::ScrollDown => self.workspace_key(
                KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
                usize::from(text.height),
                ui,
            ),
            _ => {}
        }
    }
}

impl MissionControlApp {
    pub(super) fn create_workspace_session_form(&mut self, ui: &mut state::MissionControlState) {
        let Some(context) = self.config.paths.instance.as_ref() else {
            return;
        };
        self.open_workspace_form(
            WorkspaceOperation::CreateSession(context.workspace_id.clone()),
            ui,
        );
    }
}

#[cfg(test)]
mod tests;
