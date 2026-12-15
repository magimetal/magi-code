use super::super::*;
use super::MissionControlApp;
use crate::config::{Settings, SettingsListKind, SettingsScope};

#[derive(Debug, Clone)]
pub(super) enum SettingsChange {
    EditorLoad(SettingsScope),
    McpLoad,
    EditorSave {
        scope: SettingsScope,
        changes: Vec<(&'static str, serde_json::Value)>,
        removals: Vec<&'static str>,
    },
    Toggle {
        kind: SettingsListKind,
        scope: SettingsScope,
        name: String,
        enabled: bool,
    },
    ToggleCodeMode {
        scope: SettingsScope,
        enabled: bool,
    },
    ToggleCodeModeTool {
        scope: SettingsScope,
        name: String,
        enabled: bool,
    },
    Mcp {
        name: String,
        enabled: bool,
        snapshot: crate::config::McpApprovalIdentity,
    },
    PrimaryAgent(Option<String>),
    ResetJevCache,
}

impl SettingsChange {
    fn persist(&self, paths: &crate::config::McPaths) -> anyhow::Result<Settings> {
        match self {
            Self::EditorLoad(scope) => return crate::config::load_settings_editor(paths, *scope),
            Self::McpLoad => return crate::config::read_settings(paths),
            Self::EditorSave {
                scope,
                changes,
                removals,
            } => {
                return crate::config::save_settings_editor_draft(paths, *scope, changes, removals);
            }
            Self::Toggle {
                kind,
                scope,
                name,
                enabled,
            } => {
                match kind {
                    SettingsListKind::Skills => {
                        crate::config::set_skill_disabled_for_scope(paths, *scope, name, !enabled)?
                    }
                    SettingsListKind::Tools => {
                        crate::config::set_tool_disabled(paths, *scope, name, !enabled)?
                    }
                    SettingsListKind::Subagents => {
                        crate::config::set_subagent_profile_disabled(paths, *scope, name, !enabled)?
                    }
                    SettingsListKind::Models => {
                        crate::config::set_model_enabled_for_scope(paths, *scope, name, *enabled)?
                    }
                };
            }
            Self::ToggleCodeModeTool {
                scope,
                name,
                enabled,
            } => {
                return crate::config::set_code_mode_tool_enabled(paths, *scope, name, *enabled);
            }
            Self::ToggleCodeMode { scope, enabled } => {
                let mut changes = vec![(
                    "capabilities.tools.code_mode.enabled",
                    serde_json::json!(enabled),
                )];
                if !enabled {
                    changes.push((
                        "capabilities.tools.code_mode.code_mode_only",
                        serde_json::json!(false),
                    ));
                }
                return crate::config::save_settings_editor(paths, *scope, &changes);
            }
            Self::Mcp {
                name,
                enabled,
                snapshot,
            } => crate::config::set_mcp_server_enabled(paths, name, *enabled, snapshot)?,
            Self::PrimaryAgent(id) => {
                crate::config::set_selected_primary_agent(paths, id.as_deref())?;
            }
            Self::ResetJevCache => {
                anyhow::ensure!(
                    crate::config::read_settings(paths)?.beta,
                    "Save beta opt-in before resetting the Jev cache."
                );
                crate::typesafe::reset_cache(paths)?;
            }
        }
        crate::config::read_settings(paths)
    }

    fn set_row(&self, ui: &mut state::MissionControlState, saved: bool) {
        match self {
            Self::Toggle {
                kind,
                scope,
                name,
                enabled,
            } => {
                let value = if saved { *enabled } else { !enabled };
                match kind {
                    SettingsListKind::Tools
                        if ui.tools_modal_scope() == Some(*scope)
                            && ui
                                .modals
                                .tools_modal
                                .as_ref()
                                .is_some_and(|modal| !modal.code_mode_tools) =>
                    {
                        ui.set_tool_row_enabled(name, value)
                    }
                    SettingsListKind::Subagents if ui.subagents_modal_scope() == Some(*scope) => {
                        ui.set_subagent_profile_row_enabled(name, value)
                    }
                    _ => {}
                }
            }
            Self::ToggleCodeModeTool {
                scope,
                name,
                enabled,
            } if ui.tools_modal_scope() == Some(*scope)
                && ui
                    .modals
                    .tools_modal
                    .as_ref()
                    .is_some_and(|modal| modal.code_mode_tools) =>
            {
                ui.set_tool_row_enabled(name, if saved { *enabled } else { !enabled });
            }
            Self::ToggleCodeMode { scope, enabled } if ui.tools_modal_scope() == Some(*scope) => ui
                .set_tool_row_enabled(
                    crate::code_mode::TOOL_NAME,
                    if saved { *enabled } else { !enabled },
                ),
            Self::Mcp { name, enabled, .. } => {
                ui.set_mcp_server_row_enabled(name, if saved { *enabled } else { !enabled })
            }
            _ => {}
        }
    }
}

struct AppliedSettings {
    settings: Settings,
    warning: Option<String>,
    snapshot: Option<crate::config::SettingsEditorSnapshot>,
    skills: Option<crate::skills::SkillDiscovery>,
    default_config: Option<EffectiveConfig>,
}

enum SettingsWorkerOutcome {
    Applied(Box<AppliedSettings>),
    Rejected(String),
}

struct SettingsWorker {
    request_id: u64,
    change: SettingsChange,
    handle: super::completion_worker::CompletionWorker<SettingsWorkerOutcome>,
}

#[derive(Default)]
pub(super) struct SettingsPersistenceRuntime {
    next_request_id: u64,
    worker: Option<SettingsWorker>,
    retained_failure: Option<String>,
    catalog: Option<super::completion_worker::CompletionWorker<crate::model_catalog::CatalogForUi>>,
    skill_refresh:
        Option<super::completion_worker::CompletionWorker<crate::skills::SkillDiscovery>>,
    runtime_refresh_requested: bool,
}

impl SettingsPersistenceRuntime {
    pub(super) fn is_pending(&self) -> bool {
        self.worker.is_some() || self.skill_refresh.is_some()
    }
    pub(super) fn catalog_pending(&self) -> bool {
        self.catalog.is_some()
    }

    pub(super) fn take_runtime_refresh_requested(&mut self) -> bool {
        std::mem::take(&mut self.runtime_refresh_requested)
    }

    // The bounded mailbox retains the outcome independently of wake delivery.
    pub(super) fn cleanup(&mut self) -> Vec<String> {
        let mut errors = self
            .retained_failure
            .clone()
            .into_iter()
            .collect::<Vec<_>>();
        if let Some(worker) = self.skill_refresh.take() {
            match worker.join_with_timeout(WORKER_EXIT_JOIN_TIMEOUT) {
                Some(Ok(_)) => {}
                Some(Err(error)) => errors.push(error),
                None => errors.push("skill refresh did not finish before shutdown".into()),
            }
        }
        if let Some(worker) = self.catalog.take() {
            match worker.join_with_timeout(WORKER_EXIT_JOIN_TIMEOUT) {
                Some(Ok(_)) => {}
                Some(Err(error)) => errors.push(error),
                None => {
                    errors.push("settings catalog refresh did not finish before shutdown".into())
                }
            }
        }
        if let Some(worker) = self.worker.take() {
            let request_id = worker.request_id;
            match worker.handle.join_with_timeout(WORKER_EXIT_JOIN_TIMEOUT) {
                Some(Ok(_)) => {}
                Some(Err(error)) => errors.push(error),
                None => errors.push(format!(
                    "settings persistence request {request_id} did not finish before shutdown"
                )),
            }
        }
        errors
    }
}

impl MissionControlApp {
    pub(super) fn load_settings_editor(
        &mut self,
        scope: SettingsScope,
        ui: &mut state::MissionControlState,
    ) -> bool {
        if self.settings_persistence.is_pending()
            || self.pending_model_selection.is_some()
            || self.model_catalog_loading
        {
            ui.status = "Wait for the current settings operation to finish.".into();
            return false;
        }
        ui.hide_autocomplete();
        let editor = ui
            .modals
            .settings_editor
            .insert(crate::tui::settings_editor::SettingsEditor::loading(scope));
        if let Some(catalog) = &self.model_catalog_cache {
            editor.set_catalog(catalog);
        }
        self.start_settings_persistence(SettingsChange::EditorLoad(scope), ui);
        self.update_settings_editor_pending(ui);
        if self.model_catalog_cache.is_none() && !self.settings_persistence.catalog_pending() {
            self.start_settings_catalog(crate::model_catalog::CachePreference::CacheOnly, ui);
        }
        if let Some(editor) = ui.modals.settings_editor.as_mut() {
            editor.catalog_loading =
                self.settings_persistence.catalog.is_some() || self.model_catalog_loading;
        }
        true
    }

    fn update_settings_editor_pending(&self, ui: &mut state::MissionControlState) {
        if let Some(editor) = &mut ui.modals.settings_editor {
            editor.busy = self.settings_persistence.is_pending();
            editor.notice = ui.status.clone();
        }
    }

    pub(super) fn handle_settings_editor_key(
        &mut self,
        key: crossterm::event::KeyEvent,
        ui: &mut state::MissionControlState,
    ) {
        let Some(editor) = &mut ui.modals.settings_editor else {
            return;
        };
        let request = editor.key(key);
        self.handle_settings_editor_request(request, ui);
    }

    pub(super) fn handle_settings_editor_request(
        &mut self,
        request: crate::tui::settings_editor::EditorRequest,
        ui: &mut state::MissionControlState,
    ) {
        use crate::tui::settings_editor::EditorRequest;
        match request {
            EditorRequest::None => {}
            EditorRequest::Close => ui.modals.settings_editor = None,
            EditorRequest::Load(scope) => {
                self.load_settings_editor(scope, ui);
            }
            EditorRequest::RefreshCatalog => self.refresh_settings_catalog(ui),
            EditorRequest::RefreshSkills => self.refresh_settings_skills(ui),
            EditorRequest::OpenMcp => {
                self.start_settings_persistence(SettingsChange::McpLoad, ui);
                self.update_settings_editor_pending(ui);
            }
            EditorRequest::ResetJevCache => {
                self.start_settings_persistence(SettingsChange::ResetJevCache, ui);
                self.update_settings_editor_pending(ui);
            }
            EditorRequest::Save => {
                let Some(editor) = &ui.modals.settings_editor else {
                    return;
                };
                let change = SettingsChange::EditorSave {
                    scope: editor.scope,
                    changes: editor.changes(),
                    removals: editor.removed_paths(),
                };
                if !self.start_settings_persistence(change, ui)
                    && let Some(editor) = &mut ui.modals.settings_editor
                {
                    editor.save_failed();
                }
                self.update_settings_editor_pending(ui);
            }
        }
    }

    fn populate_settings_editor_availability(&self, ui: &mut state::MissionControlState) {
        let mut tools: Vec<_> = crate::tools::MVP_TOOL_CAPABILITIES
            .iter()
            .map(|tool| tool.canonical_name().to_string())
            .collect();
        if let Some(manager) = &self.mcp
            && let Ok(manager) = manager.try_lock()
        {
            tools.extend(
                manager
                    .list_tool_definitions()
                    .into_iter()
                    .map(|(name, _)| name.to_string()),
            );
        }
        let skills = self.discovered_skills.skills.keys().cloned().collect();
        let profiles = self
            .subagent_profile_discovery
            .profiles
            .keys()
            .cloned()
            .collect();
        if let Some(editor) = &mut ui.modals.settings_editor {
            editor.set_availability_names(tools, skills, profiles);
            editor.set_launch_tool_enables(self.launch_tool_enables.effective(&self.settings));
        }
    }

    fn refresh_settings_skills(&mut self, ui: &mut state::MissionControlState) {
        if self.settings_persistence.is_pending() {
            return;
        }
        if self.active_run || self.worker.is_some() {
            if let Some(editor) = &mut ui.modals.settings_editor {
                editor.notice =
                    "Wait for the active run to finish before refreshing skills.".into();
            }
            return;
        }
        let mut roots =
            crate::skills::SkillRoots::from_paths(&self.config.paths.root, &self.state.cwd);
        roots.additional_paths = self.settings.skills.additional_paths.clone();
        match super::completion_worker::CompletionWorker::spawn(
            "magi-skills-refresh",
            self.events.clone(),
            move || Ok(crate::skills::discover_skills(&roots)),
        ) {
            Ok(worker) => {
                self.settings_persistence.skill_refresh = Some(worker);
                ui.status = "Refreshing skills from saved directories…".into();
            }
            Err(error) => ui.status = format!("Failed to start skill refresh: {error}"),
        }
        self.update_settings_editor_pending(ui);
    }

    fn reap_settings_skills(&mut self, ui: &mut state::MissionControlState) -> bool {
        let Some(worker) = &mut self.settings_persistence.skill_refresh else {
            return false;
        };
        let result = worker.take_result();
        let reaped = worker.ready_to_reap();
        if reaped && let Some(worker) = self.settings_persistence.skill_refresh.take() {
            let _ = worker.join();
        }
        let changed = result.is_some() || reaped;
        if let Some(result) = result {
            match result {
                Ok(discovery) => {
                    self.skills = filter_enabled_skills(
                        &discovery,
                        &crate::config::disabled_skill_names_from_settings(&self.settings),
                    );
                    ui.status = format!(
                        "Skills refreshed: {} discovered, {} enabled, {} diagnostics.",
                        discovery.skills.len(),
                        self.skills.skills.len(),
                        discovery.diagnostics.len(),
                    );
                    self.discovered_skills = discovery;
                    self.populate_settings_editor_availability(ui);
                }
                Err(error) => ui.status = format!("Skill refresh failed: {error}"),
            }
        }
        if changed {
            self.update_settings_editor_pending(ui);
        }
        changed
    }

    pub(super) fn refresh_settings_catalog(&mut self, ui: &mut state::MissionControlState) {
        let Some(editor) = &mut ui.modals.settings_editor else {
            return;
        };
        if self.settings_persistence.catalog.is_some()
            || self.model_catalog_loading
            || self.pending_model_selection.is_some()
        {
            editor.catalog_notice = "Catalog operation already in progress.".into();
            return;
        }
        if self.active_run || self.worker.is_some() {
            editor.catalog_notice = "Wait for the active run to finish before refreshing.".into();
            return;
        }
        self.start_settings_catalog(crate::model_catalog::CachePreference::RefreshAllowStale, ui);
    }

    pub(super) fn start_settings_catalog(
        &mut self,
        preference: crate::model_catalog::CachePreference,
        ui: &mut state::MissionControlState,
    ) {
        if self.settings_persistence.catalog_pending() || self.model_catalog_loading {
            return;
        }
        let paths = self.config.paths.clone();
        match super::completion_worker::CompletionWorker::spawn(
            "magi-settings-catalog",
            self.events.clone(),
            move || {
                let catalog = crate::model_catalog::load_aggregated_catalog(&paths, preference);
                Ok(crate::model_catalog::CatalogForUi {
                    entries: catalog.entries,
                    stale: catalog.stale,
                    notice: (!catalog.notices.is_empty()).then(|| catalog.notices.join("; ")),
                })
            },
        ) {
            Ok(worker) => {
                self.settings_persistence.catalog = Some(worker);
                if let Some(editor) = &mut ui.modals.settings_editor {
                    editor.catalog_loading = true;
                    editor.catalog_notice = match preference {
                        crate::model_catalog::CachePreference::CacheOnly => {
                            "Loading cached catalog…"
                        }
                        _ => "Refreshing catalog…",
                    }
                    .into();
                }
            }
            Err(error) => {
                let notice = format!("Catalog refresh failed: {error}");
                if let Some(editor) = &mut ui.modals.settings_editor {
                    editor.catalog_notice = notice;
                } else {
                    ui.status = notice;
                }
            }
        }
    }

    fn reap_settings_catalog(&mut self, ui: &mut state::MissionControlState) -> bool {
        let Some(worker) = &mut self.settings_persistence.catalog else {
            return false;
        };
        let result = worker.take_result();
        let reaped = worker.ready_to_reap();
        if reaped && let Some(worker) = self.settings_persistence.catalog.take() {
            let _ = worker.join();
        }
        if let Some(editor) = &mut ui.modals.settings_editor {
            editor.catalog_loading = !reaped;
        }
        let Some(result) = result else {
            return reaped;
        };
        match result {
            Ok(catalog) => {
                if let Some(editor) = &mut ui.modals.settings_editor {
                    editor.set_catalog(&catalog);
                }
                self.model_catalog_cache = Some(catalog);
            }
            Err(error) => {
                let notice = format!("Catalog refresh failed: {error}");
                if let Some(editor) = &mut ui.modals.settings_editor {
                    editor.catalog_notice = notice;
                } else {
                    ui.status = notice;
                }
            }
        }
        true
    }

    pub(super) fn start_settings_persistence(
        &mut self,
        change: SettingsChange,
        ui: &mut state::MissionControlState,
    ) -> bool {
        // Input toggles optimistically. Keep the old row until durable success.
        change.set_row(ui, false);
        if matches!(change, SettingsChange::PrimaryAgent(_)) {
            ui.set_selected_primary_agent_id(self.settings.selected_primary_agent.as_deref());
        }
        if self.pending_model_selection.is_some() {
            ui.status = "model selection pending; settings action blocked".into();
            return false;
        }
        if self.settings_persistence.is_pending() {
            ui.status = "settings persistence already in progress".into();
            return false;
        }
        if self.settings_persistence.retained_failure.is_some() {
            ui.status =
                "settings persistence failed; restart Mission Control before retrying".into();
            return false;
        }
        let paths = self.config.paths.clone();
        let task = change.clone();
        let disabled_tools = Arc::clone(&self.disabled_tools);
        let disabled_subagents = Arc::clone(&self.disabled_subagent_profiles);
        let launch_tool_enables = self.launch_tool_enables.clone();
        let cwd = self.state.cwd.clone();
        let previous_selection = self.settings.selected_model.clone();
        let default_config = self.default_config.clone();
        let handle = super::completion_worker::CompletionWorker::spawn(
            "magi-settings-persistence",
            self.events.clone(),
            move || {
                panic::catch_unwind(panic::AssertUnwindSafe(
                    || -> anyhow::Result<SettingsWorkerOutcome> {
                        if let SettingsChange::EditorLoad(scope) = task {
                            let snapshot = crate::config::load_settings_editor_snapshot(&paths, scope)?;
                            return Ok(SettingsWorkerOutcome::Applied(Box::new(AppliedSettings {
                                settings: snapshot.settings.clone(), warning: None,
                                snapshot: Some(snapshot), skills: None, default_config: None,
                            })));
                        }
                        let settings = match task.persist(&paths) {
                            Ok(settings) => settings,
                            Err(error) if matches!(task, SettingsChange::EditorSave { .. })
                                && error.is::<crate::config::SettingsDraftRejected>() => {
                                return Ok(SettingsWorkerOutcome::Rejected(error.to_string()));
                            }
                            Err(error) if matches!(task, SettingsChange::Mcp { .. }) => {
                                return Ok(SettingsWorkerOutcome::Applied(Box::new(AppliedSettings {
                                    settings: crate::config::read_settings(&paths)?,
                                    warning: Some(error.to_string()), snapshot: None, skills: None, default_config: None,
                                })));
                            }
                            Err(error) => return Err(error),
                        };
                        if matches!(
                            task,
                            SettingsChange::Toggle {
                                kind: SettingsListKind::Skills
                                    | SettingsListKind::Tools
                                    | SettingsListKind::Subagents,
                                ..
                            }
                        ) {
                            // Acquire both locks before changing either derived setting.
                            let mut tools = disabled_tools
                                .lock()
                                .map_err(|_| anyhow::anyhow!("disabled tools lock poisoned"))?;
                            let mut subagents = disabled_subagents.lock().map_err(|_| {
                                anyhow::anyhow!("disabled subagent profiles lock poisoned")
                            })?;
                            *tools = crate::config::disabled_tool_names_from_settings(&settings)
                                .into_iter()
                                .collect();
                            launch_tool_enables.apply_direct(&mut tools);
                            *subagents =
                                crate::config::disabled_subagent_profile_names_from_settings(
                                    &settings,
                                )
                                .into_iter()
                                .collect();
                        }
                        let (snapshot, mut warning, skills) = if let SettingsChange::EditorSave { scope, .. } = task {
                            let mut roots = crate::skills::SkillRoots::from_paths(&paths.root, &cwd);
                            roots.additional_paths = settings.skills.additional_paths.clone();
                            let skills = crate::skills::discover_skills(&roots);
                            match crate::config::load_settings_editor_snapshot(&paths, scope) {
                                Ok(snapshot) => (Some(snapshot), None, Some(skills)),
                                Err(error) => (None, Some(format!("Saved, but scoped reload failed: {error}; restart Mission Control")), Some(skills)),
                            }
                        } else {
                            (None, None, None)
                        };
                        let default_config = if matches!(task, SettingsChange::EditorSave { .. })
                            && settings.selected_model != previous_selection
                        {
                            let selection = &settings.selected_model;
                            let resolved = if selection.provider != previous_selection.provider
                                || selection.model != previous_selection.model
                            {
                                EffectiveConfig::from_loaded_settings(paths.clone(), Default::default(), settings.clone())
                            } else {
                                let mut config = default_config.clone();
                                config.thinking_level = selection.thinking_level.unwrap_or_default();
                                Ok(config)
                            };
                            match resolved {
                                Ok(config) => Some(config),
                                Err(error) => {
                                    let message = format!("Saved, but new session defaults could not reload: {error}; restart Mission Control");
                                    warning = Some(warning.map_or_else(|| message.clone(), |prior| format!("{prior}; {message}")));
                                    None
                                }
                            }
                        } else {
                            None
                        };
                        Ok(SettingsWorkerOutcome::Applied(Box::new(AppliedSettings { settings, warning, snapshot, skills, default_config })))
                    },
                ))
                .map_err(|_| "settings persistence worker panicked".to_string())
                .and_then(|r| r.map_err(|e| e.to_string()))
            },
        );
        match handle {
            Ok(handle) => {
                self.settings_persistence.next_request_id += 1;
                ui.status = if matches!(change, SettingsChange::EditorLoad(_)) {
                    "Loading settings…".into()
                } else {
                    "Saving settings…".into()
                };
                self.settings_persistence.worker = Some(SettingsWorker {
                    request_id: self.settings_persistence.next_request_id,
                    change,
                    handle,
                });
                true
            }
            Err(error) => {
                ui.status = format!("failed to start settings persistence: {error}");
                false
            }
        }
    }

    fn apply_editor_settings(
        &mut self,
        settings: Settings,
        ui: &mut state::MissionControlState,
        discovered_skills: crate::skills::SkillDiscovery,
    ) -> anyhow::Result<()> {
        let skills = filter_enabled_skills(
            &discovered_skills,
            &crate::config::disabled_skill_names_from_settings(&settings),
        );
        let mut disabled_tools = crate::config::disabled_tool_names_from_settings(&settings)
            .into_iter()
            .collect();
        self.launch_tool_enables.apply_direct(&mut disabled_tools);
        let disabled_subagents =
            crate::config::disabled_subagent_profile_names_from_settings(&settings)
                .into_iter()
                .collect();
        // Existing runs retain their captured exclusions; future runs get new snapshots.
        self.disabled_tools = Arc::new(std::sync::Mutex::new(disabled_tools));
        self.disabled_subagent_profiles = Arc::new(std::sync::Mutex::new(disabled_subagents));

        self.config.file_autocomplete_respects_gitignore =
            settings.file_autocomplete_respects_gitignore;
        self.discovered_skills = discovered_skills;
        self.skills = skills;
        self.settings = settings;
        self.summarizer.refresh_config(&self.config, &self.settings);
        ui.refresh_compaction_settings(&self.settings);
        if let Some(modal) = &mut ui.conversation_modal {
            modal.state.refresh_compaction_settings(&self.settings);
            modal.state.prompt_visibility = self.settings.tui.prompt_visibility.clone();
            modal.state.hide_allowed_code_mode_decisions =
                self.settings.jev.hide_allowed_code_mode_decisions;
        }
        ui.changes_disabled = !self.settings.tui.changes_enabled;
        ui.primary_agents_disabled = !self.settings.primary_agents_enabled;
        ui.hide_allowed_code_mode_decisions = self.settings.jev.hide_allowed_code_mode_decisions;
        ui.prompt_visibility = self.settings.tui.prompt_visibility.clone();
        self.steering
            .set_changes_enabled(self.settings.tui.changes_enabled);
        self.side
            .set_changes_enabled(self.settings.tui.changes_enabled);
        if ui.changes_disabled {
            ui.right_column_tab = state::RightColumnTab::Activity;
            if !ui.diff.saving {
                ui.diff = Default::default();
            }
        }
        *ui.welcome_render_cache.borrow_mut() = None;
        ui.subagent_card_rows = self.settings.tui.subagent_card_rows();
        ui.invalidate_transcript_cache();
        self.settings_persistence.runtime_refresh_requested = true;
        Ok(())
    }

    pub(in crate::tui) fn reap_settings_persistence_worker(
        &mut self,
        ui: &mut state::MissionControlState,
    ) -> bool {
        let skills_changed = self.reap_settings_skills(ui);
        let catalog_changed = self.reap_settings_catalog(ui) || skills_changed;
        let Some(worker) = self.settings_persistence.worker.as_mut() else {
            return catalog_changed;
        };
        // Follow-up navigation must run after the completed worker releases admission.
        if !worker.handle.is_finished() {
            return catalog_changed;
        }
        let result = worker.handle.take_result();
        let change = worker.change.clone();
        let mut editor_unblocked = false;
        if worker.handle.ready_to_reap()
            && let Some(worker) = self.settings_persistence.worker.take()
        {
            // The outcome was taken above; only reap a finished thread.
            let _ = worker.handle.join();
            if let Some(editor) = &mut ui.modals.settings_editor {
                editor.busy = false;
                editor_unblocked = true;
            }
        }
        let Some(result) = result else {
            return editor_unblocked || catalog_changed;
        };
        let mut snapshot = None;
        let mut refreshed_skills = None;
        let mut reload_warning = None;
        let result = match result {
            Ok(SettingsWorkerOutcome::Rejected(error)) => {
                if let Some(editor) = &mut ui.modals.settings_editor {
                    editor.save_failed();
                    editor.notice = format!("Not saved: {error}. Edit the draft and save again.");
                    editor.busy = self.settings_persistence.is_pending();
                    ui.status = editor.notice.clone();
                }
                return true;
            }
            Ok(SettingsWorkerOutcome::Applied(applied)) => {
                let AppliedSettings {
                    settings,
                    warning,
                    snapshot: loaded,
                    skills,
                    default_config,
                } = *applied;
                if matches!(change, SettingsChange::Mcp { .. })
                    && let Some(error) = &warning
                {
                    if let Some(modal) = &mut ui.modals.mcp_modal {
                        modal.rows = Self::mcp_rows(&settings);
                        modal.selected = modal.selected.min(modal.rows.len().saturating_sub(1));
                        modal.definition_scroll = 0;
                    }
                    ui.status = format!("MCP approval not saved: {error}; view refreshed");
                    return true;
                }
                snapshot = loaded;
                refreshed_skills = skills;
                if let Some(config) = default_config {
                    self.default_config = config;
                }
                reload_warning = warning;
                Ok(settings)
            }
            Err(error) => Err(error),
        };
        if matches!(
            change,
            SettingsChange::EditorLoad(_) | SettingsChange::EditorSave { .. }
        ) {
            match result {
                Ok(_) if matches!(change, SettingsChange::EditorLoad(_)) => {
                    if let Some(editor) = &mut ui.modals.settings_editor {
                        if let Some(snapshot) = &snapshot {
                            editor.loaded(snapshot);
                        }
                        editor.busy = self.settings_persistence.is_pending();
                        ui.status = "Settings: preferences wait for Save.".into();
                    }
                    self.populate_settings_editor_availability(ui);
                }
                Ok(settings) => {
                    if let Some(editor) = &mut ui.modals.settings_editor {
                        editor.mark_saved();
                        if let Some(snapshot) = &snapshot {
                            editor.loaded(snapshot);
                        }
                    }
                    let applied = refreshed_skills
                        .ok_or_else(|| anyhow::anyhow!("missing refreshed skills"))
                        .and_then(|skills| self.apply_editor_settings(settings, ui, skills));
                    if let Err(error) = applied {
                        reload_warning = Some(format!(
                            "Settings saved, but reload failed: {error}; restart Mission Control"
                        ));
                    }
                    let success = reload_warning.is_none();
                    ui.status = reload_warning
                        .unwrap_or_else(|| "Settings saved. Restart to apply all changes.".into());
                    self.populate_settings_editor_availability(ui);
                    if let Some(editor) = &mut ui.modals.settings_editor {
                        editor.busy = self.settings_persistence.is_pending();
                        editor.notice = ui.status.clone();
                    }
                    let request = ui.modals.settings_editor.as_mut().map(|editor| {
                        if success {
                            editor.after_saved()
                        } else {
                            editor.save_failed();
                            crate::tui::settings_editor::EditorRequest::None
                        }
                    });
                    if let Some(request) = request {
                        self.handle_settings_editor_request(request, ui);
                    }
                }
                Err(error) => {
                    if matches!(change, SettingsChange::EditorSave { .. }) {
                        self.settings_persistence.retained_failure = Some(error.clone());
                    }
                    if let Some(editor) = &mut ui.modals.settings_editor {
                        editor.save_failed();
                        editor.notice = if matches!(change, SettingsChange::EditorSave { .. }) {
                            format!("Settings operation failed: {error}; restart before retrying.")
                        } else {
                            format!("Failed to load settings: {error}. Close and reopen to retry.")
                        };
                        editor.busy = self.settings_persistence.is_pending();
                        ui.status = editor.notice.clone();
                    }
                }
            }
            return true;
        }
        match result {
            Ok(settings) => {
                change.set_row(ui, true);
                // Availability edits inside Settings never use these immediate-save paths.
                match &change {
                    SettingsChange::McpLoad => {
                        ui.open_mcp_modal(Self::mcp_rows(&settings), 1);
                    }
                    SettingsChange::Mcp { .. } => {
                        if let Some(modal) = &mut ui.modals.mcp_modal {
                            modal.rows = Self::mcp_rows(&settings);
                            modal.selected = modal.selected.min(modal.rows.len().saturating_sub(1));
                            modal.definition_scroll = 0;
                        }
                    }
                    SettingsChange::Toggle { kind, .. } => match kind {
                        SettingsListKind::Models => self.settings.models = settings.models,
                        _ => {
                            self.skills = filter_enabled_skills(
                                &self.discovered_skills,
                                &crate::config::disabled_skill_names_from_settings(&settings),
                            );
                            self.settings.skills = settings.skills;
                        }
                    },
                    SettingsChange::ToggleCodeMode { .. }
                    | SettingsChange::ToggleCodeModeTool { .. } => {
                        self.settings.tools.code_mode = settings.tools.code_mode;
                        self.settings_persistence.runtime_refresh_requested = true;
                    }
                    SettingsChange::PrimaryAgent(_) => {
                        self.settings.selected_primary_agent = settings.selected_primary_agent;
                        ui.set_selected_primary_agent_id(
                            self.settings.selected_primary_agent.as_deref(),
                        );
                    }
                    _ => {}
                }
                ui.status = match change {
                    SettingsChange::EditorLoad(_) | SettingsChange::EditorSave { .. } => {
                        unreachable!("editor outcomes handled above")
                    }
                    SettingsChange::McpLoad => {
                        "Review MCP approvals; changes save immediately in Global settings.".into()
                    }
                    SettingsChange::ResetJevCache => "Jev cache reset".into(),
                    SettingsChange::Mcp { .. } => {
                        "MCP server setting saved; takes effect next magi-code launch".into()
                    }
                    SettingsChange::PrimaryAgent(Some(id)) => {
                        format!("primary agent selected: {id}")
                    }
                    SettingsChange::PrimaryAgent(None) => "primary agent selection cleared".into(),
                    SettingsChange::ToggleCodeMode { scope, enabled } => format!(
                        "tool {} in {} settings: {}",
                        if enabled { "enabled" } else { "disabled" },
                        scope.label().to_ascii_lowercase(),
                        crate::code_mode::TOOL_NAME,
                    ),
                    SettingsChange::ToggleCodeModeTool {
                        scope,
                        name,
                        enabled,
                    } => format!(
                        "Code Mode tool {} in {} settings: {name}",
                        if enabled { "enabled" } else { "disabled" },
                        scope.label().to_ascii_lowercase()
                    ),
                    SettingsChange::Toggle {
                        kind,
                        scope,
                        name,
                        enabled,
                    } => format!(
                        "{} {} in {} settings: {name}",
                        match kind {
                            SettingsListKind::Skills => "skill",
                            SettingsListKind::Tools => "tool",
                            SettingsListKind::Subagents => "subagent",
                            SettingsListKind::Models => "model",
                        },
                        if enabled { "enabled" } else { "disabled" },
                        scope.label().to_ascii_lowercase(),
                    ),
                };
            }
            Err(error) if matches!(change, SettingsChange::McpLoad) => {
                ui.status = format!("Failed to load MCP approvals: {error}");
            }
            Err(error) => {
                // A refresh failure can follow a durable write; do not retry an
                // uncertain outcome until restart has restored disk truth.
                ui.status = format!(
                    "failed to save setting: {error}; restart Mission Control before retrying"
                );
                self.settings_persistence.retained_failure = Some(error);
            }
        }
        self.update_settings_editor_pending(ui);
        true
    }
}
