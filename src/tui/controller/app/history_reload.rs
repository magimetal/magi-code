use super::super::*;
use super::{MissionControlApp, PendingSessionSwitch};
use crate::tui::sessions::commands::{HistoryReload, SessionSwitchLoad};

impl MissionControlApp {
    pub(super) fn start_history_reload(
        &mut self,
        history: String,
        ui: &mut state::MissionControlState,
    ) {
        if self.worker.is_some()
            || self.workspaces.is_pending()
            || self.active_run
            || ui.modals.bash_approval.is_some()
            || self.preference_save_worker.is_some()
            || !self.model_selection_workers.is_empty()
            || !self.rewind_workers.is_empty()
            || !self.export_workers.is_empty()
            || self.pending_session_switch.is_some()
            || self.session_load.is_pending()
            || self.settings_persistence.is_pending()
            || self.fast_mode_persistence.is_pending()
            || self.auth_worker.is_some()
            || self.system_prompt.is_pending()
            || self.session_maintenance.is_pruning()
            || self.diff_worker.is_pending()
        {
            ui.status = "history reload blocked: wait for workers and approvals to retire; old history retained".into();
            return;
        }
        let Some(context) = self.config.paths.instance.clone() else {
            ui.status = "history reload requires a workspace session".into();
            return;
        };
        let Some(old) = self.state.current_session.clone() else {
            return;
        };
        if old.id() == history {
            ui.status = "history unchanged".into();
            return;
        }
        let config = self.config.clone();
        let preferences = crate::sessions::preferences::SessionPreferences {
            provider: config.provider_id().to_owned(),
            model: self.state.model.clone(),
            requested_thinking: config.thinking_level,
        };
        let manager = self.state.session_manager.clone();
        let mut summarizer = std::mem::replace(
            &mut self.summarizer,
            crate::summarizer::SummarizerRuntime::new(config.clone(), self.settings.clone()),
        );
        self.next_session_switch_request_id = self.next_session_switch_request_id.saturating_add(1);
        let request_id = self.next_session_switch_request_id;
        self.pending_session_switch = Some(PendingSessionSwitch {
            request_id,
            session_id: history.clone(),
            generation: self.session_generation,
        });
        ui.status = "loading history into current working directories…".into();
        self.spawn_session_loading(request_id, history.clone(), ui, move |cancellation| {
            let load = || -> anyhow::Result<SessionSwitchLoad> {
                let store = crate::workspaces::WorkspaceStore::for_config_root(&config.paths.root);
                let instances = store.list_instances(&context.workspace_id)?.0;
                anyhow::ensure!(instances.iter().any(|instance| instance.history_id.iter().chain(&instance.previous_history_ids).any(|id| id.as_str() == history)),
                    "history does not belong to this workspace");
                let loaded = crate::tui::sessions::commands::load_history_into_destination(&manager, &config, &history, cancellation)?;
                summarizer.retire(Duration::from_secs(2))?;
                let deadline = Instant::now() + Duration::from_secs(2);
                while !old.writer_clones_retired(2) {
                    cancellation.check()?;
                    anyhow::ensure!(Instant::now() < deadline, "cleanup blocked: history writer/tool/title clones have not retired; old attachment and directories retained");
                    thread::sleep(Duration::from_millis(10));
                }
                record_session_event(Some(&old), &context.cwd, SessionEventKind::SessionPreferences, serde_json::to_value(preferences)?)?;
                cancellation.check()?;
                Ok(loaded)
            };
            load().map_err(|error| error.to_string())
        });
    }

    pub(super) fn commit_history_reload(
        &mut self,
        mut loaded: SessionSwitchLoad,
        pending: PendingSessionSwitch,
        ui: &mut state::MissionControlState,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.worker.is_none() && !self.active_run && ui.modals.bash_approval.is_none(),
            "history reload blocked: worker or approval still owned"
        );
        let old = self
            .state
            .current_session
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("destination history missing"))?;
        anyhow::ensure!(
            old.writer_clones_retired(1),
            "history reload blocked: writer clones still live"
        );
        let old = old.clone();
        let context = self
            .config
            .paths
            .instance
            .clone()
            .ok_or_else(|| anyhow::anyhow!("destination instance missing"))?;
        let history: crate::workspaces::HistoryId = loaded.session.id().to_owned().try_into()?;
        let config_root = self.config.paths.root.clone();
        self.pending_session_switch = Some(pending.clone());
        ui.status = "attaching history to current working directories…".into();
        self.spawn_session_loading(pending.request_id, pending.session_id, ui, move |cancellation| {
            let commit = || -> anyhow::Result<SessionSwitchLoad> {
                cancellation.check()?;
                anyhow::ensure!(old.writer_clones_retired(2), "history reload blocked: writer clones still live; old attachment retained");
                let attachment = Arc::new(loaded.session.claim_runtime()?);
                loaded.session.inherit_instance_writer(&old);
                record_session_event(Some(&loaded.session), &context.cwd, SessionEventKind::ProviderContextItem, serde_json::json!({
                    "role":"user", "content": format!("History selected for a different filesystem. Current working directory: {}. Working copies and local branches have NOT been restored from history. Historical cwd and tool paths are evidence, not current file state. Inspect current alias roots before using tools or relying on prior file contents.", context.cwd.display())
                }))?;
                let store = crate::workspaces::WorkspaceStore::for_config_root(&config_root);
                cancellation.check()?;
                if let Err(error) = store.replace_instance_history(&context, history.clone()) {
                    if error.downcast_ref::<crate::persistence::AtomicWriteCommittedButUndurable>().is_none() {
                        return Err(error);
                    }
                    loaded.diagnostics.push(format!("History attachment published, but durability is uncertain: {error}"));
                }
                // Publication is the commit point. No cancellation or fallible
                // attachment checks may reject this outcome afterward.
                let mut context = context.as_ref().clone();
                context.history_id = Some(history);
                loaded.reload = Some(HistoryReload::Committed {
                    attachment,
                    context: Arc::new(context),
                });
                loaded.status = "history loaded; current working directories and branches retained".into();
                loaded.diagnostics.push("Filesystem differs from recorded history; inspect current roots before continuing.".into());
                Ok(loaded)
            };
            commit().map_err(|error| error.to_string())
        });
        Ok(())
    }

    pub(super) fn apply_history_reload(
        &mut self,
        loaded: &SessionSwitchLoad,
        attachment: Arc<crate::sessions::RuntimeAttachment>,
        context: Arc<crate::workspaces::runtime::InstanceContext>,
    ) {
        self.state.current_session = Some(loaded.session.clone());
        self.runtime_attachment = Some(attachment);
        self.session_generation = self.session_generation.wrapping_add(1);
        let (events, receiver) = bounded(1024);
        self.session_events = events;
        self.session_receiver = receiver;
        self.state.clear_fast_observations();
        self.config.paths.instance = Some(context);
        self.default_config.paths = self.config.paths.clone();
        self.state.config = Some(self.config.clone());
        self.session_preferences = None;
        self.invalidate_workspace_inventory();
    }
}

#[cfg(test)]
mod tests;
