//! Conversation-owned execution context; UI and terminal remain app-owned.
use super::super::*;
use super::{
    ExportWorker, MissionControlApp, ModelSelectionWorker, PendingExport,
    PendingModelCatalogConsumer, PendingModelSelection, PendingRewind, RewindWorker,
};

pub(super) fn admit_runtime(
    state: &mut ShellState,
) -> anyhow::Result<Option<Arc<crate::sessions::RuntimeAttachment>>> {
    let Some(session) = state.current_session.take() else {
        return Ok(None);
    };
    let admitted = (|| -> anyhow::Result<_> {
        let mut session = session.clone().admit_standalone_writer()?;
        if let Some(config) = &state.config
            && let Some(context) = &config.paths.instance
        {
            let store = crate::workspaces::WorkspaceStore::for_config_root(&config.paths.root);
            session = session.admit_instance_writer(
                &store.instance_writer_target(&context.workspace_id, &context.instance_id),
            )?;
        }
        let attachment = Arc::new(session.claim_runtime()?);
        Ok((session, attachment))
    })();
    match admitted {
        Ok((session, attachment)) => {
            state.current_session = Some(session);
            Ok(Some(attachment))
        }
        Err(error) => {
            state.current_session = Some(session);
            Err(error)
        }
    }
}

static SESSION_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
pub(super) type ConversationMcp = Option<Arc<std::sync::Mutex<crate::mcp::manager::McpManager>>>;

pub(super) struct SessionRuntime {
    instance_id: crate::workspaces::ActiveInstanceId,
    runtime_attachment: Option<Arc<crate::sessions::RuntimeAttachment>>,
    pub(super) state: ShellState,
    pub(super) events: Sender<TuiEvent>,
    pub(super) receiver: Receiver<TuiEvent>,
    pub(super) worker: Option<WorkerState>,
    pub(super) mcp: ConversationMcp,
    pub(super) active_run: bool,
    pub(super) steering: crate::agent::steering::AgentSteering,
    pub(super) last_steering_pending_count: usize,
    config: EffectiveConfig,
    default_config: EffectiveConfig,
    pub(super) settings: crate::config::Settings,
    instructions: Vec<InstructionFile>,
    discovered_skills: SkillDiscovery,
    skills: SkillDiscovery,
    commands: CommandRegistry,
    subagent_profile_discovery: crate::subagents::profiles::SubagentProfileDiscovery,
    disabled_tools: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    disabled_subagent_profiles: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    summarizer: crate::summarizer::SummarizerRuntime,
    session_generation: u64,
    session_preferences: Option<crate::sessions::preferences::SessionPreferences>,
    session_title: Option<String>,
    preference_save_worker: Option<super::completion_worker::CompletionWorker<()>>,
    model_catalog_loading: bool,
    model_catalog_worker: Option<JoinHandle<()>>,
    next_model_catalog_request_id: u64,
    model_catalog_cache: Option<crate::model_catalog::CatalogForUi>,
    pending_model_catalog_consumer: Option<PendingModelCatalogConsumer>,
    next_model_selection_request_id: u64,
    pending_model_selection: Option<PendingModelSelection>,
    model_selection_workers: Vec<ModelSelectionWorker>,
    next_rewind_request_id: u64,
    pending_rewind: Option<PendingRewind>,
    rewind_workers: Vec<RewindWorker>,
    next_export_request_id: u64,
    pending_export: Option<PendingExport>,
    export_workers: Vec<ExportWorker>,
    next_footer_git_branch_request_id: u64,
    pending_footer_git_branch_request_id: Option<u64>,
    footer_git_branch_worker: Option<super::completion_worker::CompletionWorker<TuiEvent>>,
    diff_worker: crate::tui::diff::worker::DiffWorker,
}

impl SessionRuntime {
    pub(super) fn instance_id(&self) -> &crate::workspaces::ActiveInstanceId {
        &self.instance_id
    }

    pub(super) fn lifecycle_is_busy(&self) -> bool {
        self.worker.is_some()
            || self.active_run
            || self.preference_save_worker.is_some()
            || !self.model_selection_workers.is_empty()
            || !self.rewind_workers.is_empty()
            || !self.export_workers.is_empty()
            || self.diff_worker.is_pending()
    }
    pub(super) fn new(
        app: &MissionControlApp,
        mut state: ShellState,
        mcp: ConversationMcp,
    ) -> anyhow::Result<Self> {
        let runtime_attachment = admit_runtime(&mut state)?;
        let (events, receiver) = bounded(1024);
        let config = state.config.clone().unwrap_or_else(|| app.config.clone());
        let settings = app.settings.clone();
        Ok(Self {
            instance_id: config
                .paths
                .instance
                .as_ref()
                .filter(|instance| {
                    instance.history_id.as_ref().map(|id| id.as_str()) == state.active_session_id()
                })
                .map(|instance| instance.instance_id.clone())
                .unwrap_or_else(crate::workspaces::ActiveInstanceId::generate),
            summarizer: crate::summarizer::SummarizerRuntime::new(config.clone(), settings.clone()),
            default_config: config.clone(),
            config,
            disabled_tools: Arc::new(std::sync::Mutex::new(
                crate::config::disabled_tool_names_from_settings(&settings)
                    .into_iter()
                    .collect(),
            )),
            disabled_subagent_profiles: Arc::new(std::sync::Mutex::new(
                crate::config::disabled_subagent_profile_names_from_settings(&settings)
                    .into_iter()
                    .collect(),
            )),
            settings,
            instructions: app.instructions.clone(),
            discovered_skills: app.discovered_skills.clone(),
            skills: app.skills.clone(),
            commands: app.commands.clone(),
            subagent_profile_discovery: app.subagent_profile_discovery.clone(),
            state,
            runtime_attachment,
            mcp,
            events,
            receiver,
            worker: None,
            active_run: false,
            steering: crate::agent::steering::AgentSteering::new(),
            last_steering_pending_count: 0,
            session_generation: SESSION_GENERATION.fetch_add(1, Ordering::Relaxed),
            session_preferences: None,
            session_title: None,
            preference_save_worker: None,
            model_catalog_loading: false,
            model_catalog_worker: None,
            next_model_catalog_request_id: 0,
            model_catalog_cache: app.model_catalog_cache.clone(),
            pending_model_catalog_consumer: None,
            next_model_selection_request_id: 0,
            pending_model_selection: None,
            model_selection_workers: Vec::new(),
            next_rewind_request_id: 0,
            pending_rewind: None,
            rewind_workers: Vec::new(),
            next_export_request_id: 0,
            pending_export: None,
            export_workers: Vec::new(),
            next_footer_git_branch_request_id: 0,
            pending_footer_git_branch_request_id: None,
            footer_git_branch_worker: None,
            diff_worker: crate::tui::diff::worker::DiffWorker::default(),
        })
    }

    pub(super) fn with_app<T>(
        &mut self,
        app: &mut MissionControlApp,
        action: impl FnOnce(&mut MissionControlApp) -> T,
    ) -> T {
        self.exchange(app);
        let result = panic::catch_unwind(panic::AssertUnwindSafe(|| action(app)));
        self.exchange(app);
        match result {
            Ok(result) => result,
            Err(payload) => panic::resume_unwind(payload),
        }
    }

    pub(super) fn exchange(&mut self, app: &mut MissionControlApp) {
        macro_rules! exchange_fields {
            ($($field:ident),+ $(,)?) => { $(std::mem::swap(&mut self.$field, &mut app.$field);)+ };
        }
        std::mem::swap(&mut self.events, &mut app.session_events);
        std::mem::swap(&mut self.receiver, &mut app.session_receiver);
        exchange_fields!(
            instance_id,
            state,
            runtime_attachment,
            worker,
            mcp,
            active_run,
            steering,
            last_steering_pending_count,
            config,
            default_config,
            settings,
            instructions,
            discovered_skills,
            skills,
            commands,
            subagent_profile_discovery,
            disabled_tools,
            disabled_subagent_profiles,
            summarizer,
            session_generation,
            session_preferences,
            session_title,
            model_catalog_loading,
            model_catalog_worker,
            next_model_catalog_request_id,
            model_catalog_cache,
            pending_model_catalog_consumer,
            next_model_selection_request_id,
            pending_model_selection,
            model_selection_workers,
            next_rewind_request_id,
            pending_rewind,
            rewind_workers,
            next_export_request_id,
            pending_export,
            export_workers,
            preference_save_worker,
            next_footer_git_branch_request_id,
            pending_footer_git_branch_request_id,
            footer_git_branch_worker,
            diff_worker,
        );
    }

    pub(super) fn cancel(&self) {
        if let Some(worker) = &self.worker {
            worker.cancel.store(true, Ordering::SeqCst);
            worker.steering.clear();
        }
    }

    pub(super) fn shutdown(&mut self) {
        self.cancel();
        self.summarizer.shutdown();
    }
}

pub(super) struct ParkedSession {
    pub(super) runtime: SessionRuntime,
    pub(super) ui: state::MissionControlState,
}

impl Drop for SessionRuntime {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl SessionRuntime {
    pub(super) fn from_loaded(
        app: &MissionControlApp,
        mut state: ShellState,
        loaded: crate::tui::sessions::runtime::LoadedRuntime,
    ) -> anyhow::Result<Self> {
        state.cwd = loaded.cwd;
        state.model = loaded.config.model.clone().unwrap_or_else(|| {
            crate::providers::default_model_for_provider(loaded.config.provider_id()).to_owned()
        });
        state.auth_state = loaded.config.auth_state();
        state.config = Some(loaded.config.clone());
        let mut runtime = Self::new(app, state, loaded.mcp)?;
        runtime.config = loaded.config.clone();
        runtime.default_config = loaded.config;
        runtime.disabled_tools = Arc::new(std::sync::Mutex::new(
            crate::config::disabled_tool_names_from_settings(&loaded.settings)
                .into_iter()
                .collect(),
        ));
        runtime.disabled_subagent_profiles = Arc::new(std::sync::Mutex::new(
            crate::config::disabled_subagent_profile_names_from_settings(&loaded.settings)
                .into_iter()
                .collect(),
        ));
        runtime
            .summarizer
            .refresh_config(&runtime.config, &loaded.settings);
        runtime.settings = loaded.settings;
        runtime.instructions = loaded.instructions;
        runtime.discovered_skills = loaded.discovered_skills;
        runtime.skills = loaded.skills;
        Ok(runtime)
    }
}

impl MissionControlApp {
    pub(super) fn activate_parked_session(
        &mut self,
        history_id: &str,
        ui: &mut state::MissionControlState,
    ) -> bool {
        let Some(instance_id) = self
            .parked_sessions
            .iter()
            .find_map(|(instance_id, parked)| {
                (parked.runtime.state.active_session_id() == Some(history_id))
                    .then(|| instance_id.clone())
            })
        else {
            return false;
        };
        let parked = self
            .parked_sessions
            .remove(&instance_id)
            .expect("located parked session");
        self.activate_session_runtime(parked.runtime, parked.ui, ui);
        ui.close_session_picker();
        if let Some(reporter) = &self.state.herdr_reporter {
            reporter.report_agent_session_with_source(
                history_id,
                crate::herdr::HerdrSessionStartSource::Select,
            );
            reporter.report_title(self.session_title.as_deref());
        }
        true
    }

    pub(super) fn activate_session_runtime(
        &mut self,
        mut destination: SessionRuntime,
        mut destination_ui: state::MissionControlState,
        ui: &mut state::MissionControlState,
    ) {
        destination_ui.theme = ui.theme;
        destination_ui.runtime_event_identity =
            Some(crate::tui::runtime_events::RuntimeEventIdentity {
                instance_id: destination.instance_id.clone(),
                generation: destination.session_generation,
            });
        destination_ui.color_enabled = ui.color_enabled;
        destination_ui.reduced_motion = ui.reduced_motion;
        destination_ui.modals.workspaces = ui.modals.workspaces.clone();
        destination_ui.modals.header_modals = ui.modals.header_modals.clone();
        destination_ui.modals.focused_header_modal = ui.modals.focused_header_modal;
        destination_ui.modals.header_modals_pinned = ui.modals.header_modals_pinned;
        destination_ui.modals.header_modals_opened_by_pin = ui.modals.header_modals_opened_by_pin;
        destination_ui.focus_pane = ui.focus_pane;
        destination_ui.right_column_tab = ui.right_column_tab;
        // The side conversation belongs to the app, not a primary history.
        destination_ui.conversation_modal = ui.conversation_modal.take();
        let previous_ui = std::mem::replace(ui, destination_ui);
        destination.exchange(self);
        if destination.state.current_session.is_some() {
            self.parked_sessions.insert(
                destination.instance_id.clone(),
                ParkedSession {
                    runtime: destination,
                    ui: previous_ui,
                },
            );
        }
        if let Some(context) = &self.config.paths.instance {
            self.session_setup
                .queue(self.config.paths.root.clone(), context.clone());
            self.session_setup.poll(self.events.clone(), ui);
        }
    }

    pub(super) fn poll_session_events(
        &mut self,
        ui: &mut state::MissionControlState,
        report_title: bool,
    ) -> bool {
        ui.runtime_event_identity = Some(self.runtime_event_identity());
        self.reap_model_catalog_worker();
        let mut outcome = drain_tui_events_budgeted_from(
            &self.session_receiver,
            ui,
            UI_DRAIN_BUDGET,
            0,
            Instant::now(),
            Instant::now,
        );
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.cancel.load(Ordering::SeqCst))
        {
            ui.deny_pending_bash_approvals();
        }
        let mut changed = outcome.result.changed;
        for (history_id, title) in &outcome.result.session_title_updated {
            if self.state.active_session_id() == Some(history_id.as_str()) {
                self.session_title = Some(title.clone());
            }
        }
        if report_title {
            self.handle_session_title_drain_with_skip(ui, &outcome.result, None);
        }
        changed |= self.handle_footer_git_branch_drain(ui, &outcome.result);
        changed |= self.handle_model_selection_drain(ui, &outcome.result);
        changed |= self.reap_model_selection_workers(ui);
        changed |= self.handle_model_catalog_drain(ui, &outcome.result);
        changed |= self.handle_rewind_drain(ui, &outcome.result);
        changed |= self.reap_rewind_workers(ui);
        changed |= self.handle_export_drain(ui, &outcome.result);
        changed |= self.reap_export_workers(ui);
        for refresh in std::mem::take(&mut outcome.result.compaction_runtime_refresh) {
            changed |= self.apply_compaction_runtime_refresh(ui, refresh);
        }
        changed |= self.finish_worker_if_ready(ui);
        changed |= self.sync_steering_feedback(ui);
        changed |= self.poll_summarizer(ui);
        changed |= self.reap_preference_save(ui);
        changed
    }

    pub(super) fn poll_sessions(&mut self, ui: &mut state::MissionControlState) -> bool {
        let changed =
            self.session_setup.poll(self.events.clone(), ui) | self.poll_session_events(ui, true);
        let mut parked_sessions = std::mem::take(&mut self.parked_sessions);
        let started = Instant::now();
        for visited in 0..parked_sessions.len() {
            if visited > 0 && started.elapsed() >= UI_DRAIN_BUDGET.max_elapsed {
                break;
            }
            let next = self
                .last_polled_session
                .as_ref()
                .and_then(|last| {
                    parked_sessions
                        .range((std::ops::Bound::Excluded(last), std::ops::Bound::Unbounded))
                        .next()
                        .map(|(id, _)| id.clone())
                })
                .or_else(|| parked_sessions.keys().next().cloned());
            let Some(instance_id) = next else {
                break;
            };
            self.last_polled_session = Some(instance_id.clone());
            if let Some(parked) = parked_sessions.get_mut(&instance_id) {
                parked.runtime.with_app(self, |app| {
                    app.poll_session_events(&mut parked.ui, false);
                    if app.diff_worker.is_pending() || parked.ui.diff.saving {
                        app.diff_worker.bind_paths(&app.config.paths);
                        app.diff_worker
                            .poll(&mut parked.ui.diff, &app.state.cwd, false);
                    }
                });
            }
        }
        self.parked_sessions = parked_sessions;
        changed
    }

    pub(super) fn sessions_pending(&self) -> bool {
        self.worker.is_some()
            || self.session_setup.is_pending()
            || self.session_load.is_pending()
            || self.workspaces.is_pending()
            || !self.session_receiver.is_empty()
            || !self.model_selection_workers.is_empty()
            || !self.rewind_workers.is_empty()
            || !self.export_workers.is_empty()
            || self.model_catalog_loading
            || self.preference_save_worker.is_some()
            || self.footer_git_branch_worker.is_some()
            || self.diff_worker.is_pending()
            || self.parked_sessions.values().any(|parked| {
                parked.runtime.worker.is_some()
                    || !parked.runtime.receiver.is_empty()
                    || !parked.runtime.model_selection_workers.is_empty()
                    || !parked.runtime.rewind_workers.is_empty()
                    || !parked.runtime.export_workers.is_empty()
                    || parked.runtime.preference_save_worker.is_some()
                    || parked.runtime.footer_git_branch_worker.is_some()
                    || parked.runtime.diff_worker.is_pending()
            })
    }

    pub(super) fn shutdown_parked_sessions(&mut self) -> Vec<String> {
        // Signal every cancellation before waiting for any worker.
        for parked in self.parked_sessions.values_mut() {
            parked.ui.deny_pending_bash_approvals();
            parked.runtime.shutdown();
        }
        let mut errors = Vec::new();
        for (_, mut parked) in std::mem::take(&mut self.parked_sessions) {
            parked.runtime.with_app(self, |app| {
                app.cancel_model_selection_workers();
                app.cancel_rewind_workers();
                app.cancel_export_workers();
                let (events, receiver) = bounded(1);
                app.session_events = events;
                app.session_receiver = receiver;
                errors.extend(app.join_preference_save_for_cleanup());
                errors.extend(app.join_model_selection_workers_for_cleanup());
                errors.extend(app.join_rewind_workers_for_cleanup());
                errors.extend(app.join_export_workers_for_cleanup());
                app.join_model_catalog_worker();
                if let Some(worker) = app.footer_git_branch_worker.take() {
                    errors.extend(worker.join().err());
                }
            });
            let worker = parked.runtime.worker.take();
            // Disconnect delivery before joining a producer blocked on a full queue.
            drop(parked);
            if let Some(worker) = worker
                && let Some(error) = super::startup::join_provider_worker(worker)
            {
                errors.push(error);
            }
        }
        errors
    }
}

#[cfg(test)]
mod tests;

impl MissionControlApp {
    pub(super) fn runtime_event_identity(
        &self,
    ) -> crate::tui::runtime_events::RuntimeEventIdentity {
        crate::tui::runtime_events::RuntimeEventIdentity {
            instance_id: self.instance_id.clone(),
            generation: self.session_generation,
        }
    }

    pub(super) fn runtime_event_sender(
        &self,
        worker_id: Option<u64>,
    ) -> crate::tui::runtime_events::RuntimeEventSender {
        crate::tui::runtime_events::RuntimeEventSender::new(
            self.session_events.clone(),
            self.runtime_event_identity(),
            worker_id,
        )
    }
}

#[cfg(test)]
mod workspace_tests;
