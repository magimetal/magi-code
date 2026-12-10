use super::{MissionControlApp, state};
use crate::auth::ProviderCredential;
use crate::updates::RestartKind;

impl MissionControlApp {
    /// Called after terminal restoration and worker cleanup, while still owning
    /// the writer. Materialize an empty session with a lifecycle diagnostic
    /// so --resume can reopen its exact ID.
    pub(crate) fn finish_restart_handoff(
        &mut self,
    ) -> anyhow::Result<Option<crate::updates::RestartContext>> {
        if self.pending_restart.is_some()
            && let Some(session) = &self.state.current_session
            && !session.path().try_exists()?
        {
            session.append_with_outcome(&crate::sessions::SessionEvent::new_kind(
                crate::sessions::SessionEventKind::Diagnostic,
                session.id().to_owned(),
                self.state.cwd.clone(),
                serde_json::json!({"lifecycle": "created"}),
            ))?;
        }
        Ok(self.pending_restart.take())
    }

    pub(super) fn request_restart(
        &mut self,
        kind: RestartKind,
        argument: Option<&str>,
        ui_state: &mut state::MissionControlState,
    ) -> bool {
        let command_name = kind.command_name();
        if argument.is_some() {
            ui_state.status = format!("usage: {command_name} (no arguments)");
            return false;
        }
        if self.has_work_blocking_restart() {
            ui_state.status = format!("Wait for the current work to finish before {command_name}.");
            return false;
        }
        let executable = match std::env::current_exe() {
            Ok(executable) => executable,
            Err(error) => {
                ui_state.status = format!("Cannot locate magi-code for restart: {error}");
                return false;
            }
        };
        let mut command = std::process::Command::new(executable);
        command
            .current_dir(&self.state.cwd)
            .env("MC_HOME", &self.config.paths.root);
        if let Some(session_id) = self.state.active_session_id() {
            command.arg("--resume").arg(session_id);
        } else {
            command.arg("--no-session");
        }
        if kind == RestartKind::Update {
            command.arg("--update-restart");
        }
        if let Some(provider) = &self.config.provider {
            command.arg("--provider").arg(provider);
        }
        if let Some(model) = &self.config.model {
            command.arg("--model").arg(model);
        }
        if self.theme_cli_override {
            command.arg("--theme").arg(&self.appearance.theme.id);
        }
        for value in self.launch_tool_enables.restart_values() {
            command.arg("--enable-tool").arg(value);
        }
        // Credentials are never placed in argv or a restart file. OAuth remains
        // provider-keyed in its normal store; API keys use the provider's own env.
        if let Some(ProviderCredential::ApiKey { key }) = &self.config.auth {
            let provider = self.config.provider.as_deref().unwrap_or_default();
            let variable = if provider == crate::provider_ids::ANTHROPIC_PROVIDER {
                Some(crate::auth::ANTHROPIC_API_KEY_ENV)
            } else {
                self.config
                    .custom_providers
                    .get(provider)
                    .and_then(|provider| provider.api_key_env_var.as_deref())
            };
            let Some(variable) = variable else {
                ui_state.status = "Cannot safely preserve this credential for restart.".into();
                return false;
            };
            command.env(variable, key);
        }
        let session = self
            .state
            .active_session_id()
            .map(|id| (self.config.paths.sessions.clone(), id.to_owned()));
        self.pending_restart = Some(crate::updates::RestartContext {
            kind,
            command,
            session,
        });
        true
    }

    /// Every run, pending request, or durable write that a restart would interrupt.
    /// Add new workers here so `/update` and `/restart` cannot race their completion.
    fn has_work_blocking_restart(&self) -> bool {
        self.active_run
            || self.worker.is_some()
            || self.side.is_pending()
            || self.pending_session_switch.is_some()
            || self.pending_rewind.is_some()
            || self.pending_export.is_some()
            || self.pending_model_selection.is_some()
            || self.pending_theme_save.is_some()
            || self.pending_startup_prompt.is_some()
            || self.preference_save_worker.is_some()
            || self.settings_persistence.is_pending()
            || self.fast_mode_persistence.is_pending()
            || self.panel_layout_persistence.is_pending()
            || self.session_maintenance.is_pruning()
            || self.clipboard_paste.is_running()
            || self.custom_provider_refresh_worker.is_some()
            || self
                .theme_workers
                .iter()
                .any(|worker| worker.kind == super::ThemeWorkerKind::Save)
            || self
                .rewind_workers
                .iter()
                .any(|worker| worker.kind == super::RewindRequestKind::Execute)
    }
}
