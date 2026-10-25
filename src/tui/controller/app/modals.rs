use super::super::*;
use super::{MissionControlApp, PendingSessionPreview};
use crate::{
    config::{SettingsListKind, SettingsScope},
    tools::MVP_TOOL_CAPABILITIES,
};

fn mcp_server_kind(config: &crate::config::McpServerConfig) -> &'static str {
    match config {
        crate::config::McpServerConfig::Stdio(_) => "stdio",
        crate::config::McpServerConfig::Http(_) => "http",
    }
}

fn mcp_definition_display(snapshot: &crate::config::McpApprovalSnapshot) -> String {
    let mut text = format!(
        "Source: {}\nApproval: {}\n{:#?}",
        snapshot.source, snapshot.status, snapshot.definition
    );
    if let crate::config::McpServerConfig::Stdio(config) = &snapshot.definition {
        text.push_str(&format!(
            "\nEnvironment names: {:?}",
            config.env.keys().collect::<Vec<_>>()
        ));
    }
    crate::output::sanitize_display_text(&text)
}

impl MissionControlApp {
    fn scope_label(&self, scope: SettingsScope) -> String {
        match scope {
            SettingsScope::Global => {
                format!("Global ({})", self.config.paths.settings_file.display())
            }
            SettingsScope::Project => format!(
                "Project ({})",
                self.config.paths.project_settings_file.display()
            ),
        }
    }

    fn showing_scope_status(&self, modal: &str, scope: SettingsScope) -> String {
        format!(
            "showing {modal}: {} settings",
            scope.label().to_ascii_lowercase()
        )
    }

    fn skill_rows_for_scope(
        &self,
        scope: SettingsScope,
    ) -> anyhow::Result<Vec<state::SkillToggleRow>> {
        let disabled = crate::config::list_names_for_modal_scope(
            &self.config.paths,
            scope,
            SettingsListKind::Skills,
        )?;
        let mut skill_roots =
            crate::skills::SkillRoots::from_paths(&self.config.paths.root, &self.state.cwd);
        skill_roots.additional_paths = self.settings.skills.additional_paths.clone();
        let source_roots = std::iter::once(skill_roots.repo_skills)
            .chain(skill_roots.additional_paths)
            .chain([skill_roots.mc_skills, skill_roots.legacy_agents_skills])
            .collect::<Vec<_>>();
        let mut rows = self
            .discovered_skills
            .skills
            .values()
            .map(|skill| state::SkillToggleRow {
                name: skill.name.clone(),
                source: source_roots
                    .iter()
                    .map(std::path::PathBuf::as_path)
                    .find(|root| skill.path.starts_with(root))
                    .unwrap_or_else(|| skill.path.parent().unwrap_or(&skill.path))
                    .display()
                    .to_string(),
                enabled: !disabled.contains(&skill.name),
            })
            .collect::<Vec<_>>();
        rows.sort_by(|left, right| {
            left.source
                .cmp(&right.source)
                .then_with(|| left.name.cmp(&right.name))
        });
        Ok(rows)
    }

    fn tool_rows_for_scope(
        &self,
        scope: SettingsScope,
    ) -> anyhow::Result<Vec<state::ToolToggleRow>> {
        let disabled = crate::config::list_names_for_modal_scope(
            &self.config.paths,
            scope,
            SettingsListKind::Tools,
        )?;
        let settings = crate::config::load_settings_editor(&self.config.paths, scope)?;
        let mut rows = MVP_TOOL_CAPABILITIES
            .iter()
            .map(|tool| state::ToolToggleRow {
                name: tool.canonical_name().to_string(),
                kind: "built-in".to_string(),
                enabled: !disabled.contains(tool.canonical_name()),
            })
            .collect::<Vec<_>>();
        rows.push(state::ToolToggleRow {
            name: crate::code_mode::TOOL_NAME.to_string(),
            kind: "built-in".to_string(),
            enabled: settings.tools.code_mode.enabled,
        });
        if let Some(manager) = &self.mcp
            && let Ok(manager) = manager.lock()
        {
            rows.extend(
                manager
                    .list_tool_definitions()
                    .into_iter()
                    .map(|(name, _)| {
                        let server = name.server().to_string();
                        let name = name.to_string();
                        state::ToolToggleRow {
                            enabled: !disabled.contains(&name),
                            name,
                            kind: format!("mcp:{server}"),
                        }
                    }),
            );
        }
        rows.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(rows)
    }

    fn subagent_rows_for_scope(
        &self,
        scope: SettingsScope,
    ) -> anyhow::Result<Vec<state::SubagentProfileToggleRow>> {
        let disabled = crate::config::list_names_for_modal_scope(
            &self.config.paths,
            scope,
            SettingsListKind::Subagents,
        )?;
        Ok(self
            .subagent_profile_discovery
            .profiles
            .values()
            .map(|profile| state::SubagentProfileToggleRow {
                id: profile.id.clone(),
                description: profile.description.clone(),
                enabled: !disabled.contains(&profile.id),
            })
            .collect())
    }

    pub(crate) fn toggle_skills_settings_scope(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        if self.settings_persistence.is_pending() {
            ui_state.status = "settings save pending; scope change blocked".into();
            return;
        }
        let scope = ui_state
            .skills_modal_scope()
            .unwrap_or(SettingsScope::Global)
            .toggle();
        match self.skill_rows_for_scope(scope) {
            Ok(rows) => {
                ui_state.set_skills_modal_scope_rows(
                    scope,
                    self.scope_label(scope),
                    rows,
                    skills_modal_visible_rows(terminal_area),
                );
                ui_state.status = self.showing_scope_status("skills", scope);
            }
            Err(error) => ui_state.status = format!("failed to switch skill scope: {error}"),
        }
    }

    pub(crate) fn toggle_tools_settings_scope(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        if self.settings_persistence.is_pending() {
            ui_state.status = "settings save pending; scope change blocked".into();
            return;
        }
        let scope = ui_state
            .tools_modal_scope()
            .unwrap_or(SettingsScope::Global)
            .toggle();
        let code_mode_tools = ui_state
            .modals
            .tools_modal
            .as_ref()
            .is_some_and(|modal| modal.code_mode_tools);
        match if code_mode_tools {
            self.code_mode_tool_rows_for_scope(scope)
        } else {
            self.tool_rows_for_scope(scope)
        } {
            Ok(rows) => {
                ui_state.set_tools_modal_scope_rows(
                    scope,
                    self.scope_label(scope),
                    rows,
                    tools_modal_visible_rows(terminal_area),
                );
                ui_state.status = self.showing_scope_status("tools", scope);
            }
            Err(error) => ui_state.status = format!("failed to switch tool scope: {error}"),
        }
    }

    pub(crate) fn toggle_subagents_settings_scope(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        if self.settings_persistence.is_pending() {
            ui_state.status = "settings save pending; scope change blocked".into();
            return;
        }
        let scope = ui_state
            .subagents_modal_scope()
            .unwrap_or(SettingsScope::Global)
            .toggle();
        match self.subagent_rows_for_scope(scope) {
            Ok(rows) => {
                ui_state.set_subagents_modal_scope_rows(
                    scope,
                    self.scope_label(scope),
                    rows,
                    subagents_modal_visible_rows(terminal_area),
                );
                ui_state.status = self.showing_scope_status("subagents", scope);
            }
            Err(error) => ui_state.status = format!("failed to switch subagent scope: {error}"),
        }
    }

    pub(crate) fn open_skills_modal(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        let scope = ui_state
            .modals
            .settings_editor
            .as_ref()
            .map_or(SettingsScope::Global, |editor| editor.scope);
        let rows = match self.skill_rows_for_scope(scope) {
            Ok(rows) => rows,
            Err(error) => {
                ui_state.status = format!("failed to read skill settings: {error}");
                return;
            }
        };
        ui_state.open_skills_modal_scoped(
            rows,
            skills_modal_visible_rows(terminal_area),
            scope,
            self.scope_label(scope),
        );
        ui_state.status = self.showing_scope_status("skills", scope);
    }

    pub(crate) fn open_mcp_modal(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        let settings = match crate::config::read_settings(&self.config.paths) {
            Ok(settings) => settings,
            Err(error) => {
                ui_state.status = format!("failed to read MCP settings: {error}");
                return;
            }
        };
        let mut rows = Self::mcp_rows(&settings);
        if let Some(manager) = &self.mcp
            && let Ok(manager) = manager.try_lock()
        {
            for row in &mut rows {
                let status = match manager.statuses().get(&row.name) {
                    Some(crate::mcp::manager::McpServerStatus::Connected { tool_count }) => {
                        format!("Connected: {tool_count} tools")
                    }
                    Some(crate::mcp::manager::McpServerStatus::RefreshFailed { tool_count }) => {
                        format!("Tool snapshot stale: refresh failed; keeping {tool_count} tools")
                    }
                    Some(crate::mcp::manager::McpServerStatus::Failed { phase, error }) => {
                        format!("Failed during {phase}: {error}")
                    }
                    None => continue,
                };
                row.definition_display.push_str(&format!(
                    "\n{}",
                    crate::output::sanitize_display_text(&status)
                ));
            }
        }
        ui_state.open_mcp_modal(rows, mcp_modal_visible_rows(terminal_area));
        ui_state.status = "showing MCP servers".to_string();
    }

    pub(super) fn mcp_rows(settings: &crate::config::Settings) -> Vec<state::McpServerToggleRow> {
        settings
            .mcp_snapshots
            .iter()
            .map(|(name, snapshot)| state::McpServerToggleRow {
                name: name.clone(),
                kind: mcp_server_kind(&snapshot.definition),
                enabled: snapshot.status == "approved",
                snapshot: snapshot.clone(),
                definition_display: mcp_definition_display(snapshot),
            })
            .collect()
    }

    pub(crate) fn open_tools_modal(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        let scope = ui_state
            .modals
            .settings_editor
            .as_ref()
            .map_or(SettingsScope::Global, |editor| editor.scope);
        let rows = match self.tool_rows_for_scope(scope) {
            Ok(rows) => rows,
            Err(error) => {
                ui_state.status = format!("failed to read tool settings: {error}");
                return;
            }
        };
        ui_state.open_tools_modal_scoped(
            rows,
            tools_modal_visible_rows(terminal_area),
            scope,
            self.scope_label(scope),
        );
        ui_state.status = self.showing_scope_status("tools", scope);
    }

    fn code_mode_tool_rows_for_scope(
        &self,
        scope: SettingsScope,
    ) -> anyhow::Result<Vec<state::ToolToggleRow>> {
        let settings = crate::config::load_settings_editor(&self.config.paths, scope)?;
        let disabled = settings
            .tools
            .code_mode
            .disabled
            .iter()
            .map(|name| crate::tools::ToolRuntime::canonical_disabled_key(name))
            .collect::<anyhow::Result<std::collections::HashSet<_>>>()?;
        let mut rows = self.tool_rows_for_scope(scope)?;
        rows.retain(|row| !matches!(row.name.as_str(), "code_mode" | "magi_control"));
        for row in &mut rows {
            row.enabled = !disabled.contains(&row.name);
        }
        Ok(rows)
    }

    pub(crate) fn open_code_mode_tools_modal(
        &mut self,
        ui: &mut state::MissionControlState,
        area: ratatui::layout::Rect,
    ) {
        let scope = ui
            .modals
            .settings_editor
            .as_ref()
            .map_or(SettingsScope::Global, |editor| editor.scope);
        match self.code_mode_tool_rows_for_scope(scope) {
            Ok(rows) => {
                ui.open_tools_modal_scoped(
                    rows,
                    tools_modal_visible_rows(area),
                    scope,
                    self.scope_label(scope),
                )
                .code_mode_tools = true;
                ui.status = self.showing_scope_status("Code Mode tools", scope);
            }
            Err(error) => ui.status = format!("failed to read Code Mode tool settings: {error}"),
        }
    }

    pub(crate) fn open_subagents_modal(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        let scope = SettingsScope::Global;
        let rows = match self.subagent_rows_for_scope(scope) {
            Ok(rows) => rows,
            Err(error) => {
                ui_state.status = format!("failed to read subagent settings: {error}");
                return;
            }
        };
        ui_state.open_subagents_modal_scoped(
            rows,
            subagents_modal_visible_rows(terminal_area),
            scope,
            self.scope_label(scope),
        );
        ui_state.status = self.showing_scope_status("subagents", scope);
    }

    pub(crate) fn open_usage_modal(&mut self, ui_state: &mut state::MissionControlState) {
        self.next_usage_request_id = self.next_usage_request_id.saturating_add(1);
        let request_id = self.next_usage_request_id;
        ui_state.pending_usage_request_id = Some(request_id);
        ui_state.open_usage_modal_loading();
        ui_state.status = "loading provider usage…".to_string();
        self.codex_quota.request_modal_refresh();
        self.claude_quota.request_refresh();
    }

    pub(crate) fn open_sessions_modal(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        self.start_session_maintenance(
            None,
            Some(session_picker_visible_rows(terminal_area)),
            ui_state,
        );
    }

    pub(crate) fn request_selected_session_preview(
        &mut self,
        ui_state: &mut state::MissionControlState,
    ) -> bool {
        let Some(session_id) = ui_state.selected_session_preview_needs_load() else {
            return false;
        };
        self.request_session_preview(session_id)
    }

    fn request_session_preview(&mut self, session_id: String) -> bool {
        if self
            .active_session_preview
            .as_ref()
            .is_some_and(|pending| pending.session_id == session_id)
            || self.queued_session_preview.as_ref() == Some(&session_id)
        {
            return false;
        }
        if self.active_session_preview.is_some() {
            self.queued_session_preview = Some(session_id);
            return false;
        }
        self.spawn_session_preview_worker(session_id);
        true
    }

    fn spawn_session_preview_worker(&mut self, session_id: String) {
        self.next_session_preview_request_id =
            self.next_session_preview_request_id.saturating_add(1);
        let request_id = self.next_session_preview_request_id;
        self.active_session_preview = Some(PendingSessionPreview {
            request_id,
            session_id: session_id.clone(),
        });
        let manager = self.state.session_manager.clone();
        let sender = self.events.clone();
        thread::spawn(move || {
            let preview = match manager.open(&session_id) {
                Ok(session) => load_session_preview(&session),
                Err(error) => state::SessionPreviewState::Error(error.to_string()),
            };
            let _ = send_tui_event(
                &sender,
                TuiEvent::SessionPreviewLoaded {
                    request_id,
                    session_id,
                    preview,
                },
            );
        });
    }

    pub(crate) fn handle_session_preview_drain(
        &mut self,
        ui_state: &mut state::MissionControlState,
        drain_result: &DrainResult,
    ) -> bool {
        let mut changed = false;
        for (request_id, session_id, preview) in &drain_result.session_preview_loaded {
            if self
                .active_session_preview
                .as_ref()
                .is_none_or(|pending| pending.request_id != *request_id)
            {
                continue;
            }
            self.active_session_preview = None;
            changed |= ui_state.set_session_preview(session_id, preview.clone());
            if let Some(queued) = self.queued_session_preview.take()
                && ui_state
                    .modals
                    .session_picker
                    .as_ref()
                    .is_some_and(|picker| {
                        picker
                            .rows
                            .iter()
                            .any(|row| row.id == queued && row.preview.is_none())
                    })
            {
                self.spawn_session_preview_worker(queued);
            }
        }
        changed
    }

    pub(crate) fn refresh_selected_session_preview(
        &mut self,
        ui_state: &mut state::MissionControlState,
    ) -> bool {
        self.request_selected_session_preview(ui_state)
    }

    pub(crate) fn set_skill_enabled(
        &mut self,
        name: &str,
        enabled: bool,
        ui_state: &mut state::MissionControlState,
    ) {
        let scope = ui_state
            .skills_modal_scope()
            .unwrap_or(SettingsScope::Global);
        self.start_settings_persistence(
            super::settings_persistence::SettingsChange::Toggle {
                kind: SettingsListKind::Skills,
                scope,
                name: name.to_string(),
                enabled,
            },
            ui_state,
        );
    }

    pub(crate) fn set_mcp_server_enabled(
        &mut self,
        name: &str,
        enabled: bool,
        snapshot: crate::config::McpApprovalIdentity,
        ui_state: &mut state::MissionControlState,
    ) {
        self.start_settings_persistence(
            super::settings_persistence::SettingsChange::Mcp {
                name: name.to_string(),
                enabled,
                snapshot,
            },
            ui_state,
        );
    }

    pub(crate) fn set_tool_enabled(
        &mut self,
        name: &str,
        enabled: bool,
        ui_state: &mut state::MissionControlState,
    ) {
        let scope = ui_state
            .tools_modal_scope()
            .unwrap_or(SettingsScope::Global);
        let change = if ui_state
            .modals
            .tools_modal
            .as_ref()
            .is_some_and(|modal| modal.code_mode_tools)
        {
            super::settings_persistence::SettingsChange::ToggleCodeModeTool {
                scope,
                name: name.to_string(),
                enabled,
            }
        } else if name == crate::code_mode::TOOL_NAME {
            super::settings_persistence::SettingsChange::ToggleCodeMode { scope, enabled }
        } else {
            super::settings_persistence::SettingsChange::Toggle {
                kind: SettingsListKind::Tools,
                scope,
                name: name.to_string(),
                enabled,
            }
        };
        self.start_settings_persistence(change, ui_state);
    }

    pub(crate) fn set_subagent_profile_enabled(
        &mut self,
        id: &str,
        enabled: bool,
        ui_state: &mut state::MissionControlState,
    ) {
        if !self.subagent_profile_discovery.profiles.contains_key(id) {
            ui_state.set_subagent_profile_row_enabled(id, !enabled);
            ui_state.status = format!("failed to update subagent profile: unknown profile {id}");
            return;
        }
        let scope = ui_state
            .subagents_modal_scope()
            .unwrap_or(SettingsScope::Global);
        self.start_settings_persistence(
            super::settings_persistence::SettingsChange::Toggle {
                kind: SettingsListKind::Subagents,
                scope,
                name: id.to_string(),
                enabled,
            },
            ui_state,
        );
    }

    pub(crate) fn handle_model_catalog_drain(
        &mut self,
        ui_state: &mut state::MissionControlState,
        drain_result: &DrainResult,
    ) -> bool {
        let mut changed = false;
        for (_request_id, result, visible_rows) in &drain_result.model_catalog_loaded {
            self.model_catalog_loading = false;
            match result {
                Ok(catalog) => {
                    if let Some(entry) = catalog.entries.iter().find(|entry| {
                        entry.provider == ui_state.provider && entry.model == ui_state.model
                    }) {
                        let metadata = crate::thinking::CatalogThinkingMetadata {
                            reasoning_efforts: entry.reasoning_efforts.clone(),
                            supports_reasoning: entry
                                .supports_reasoning
                                .or(entry.legacy_supports_reasoning_effort),
                        };
                        let levels = crate::thinking::available_thinking_levels(
                            &entry.provider,
                            &entry.model,
                            Some(&metadata),
                            crate::thinking::capability_scope_for_provider(
                                &self.config.custom_providers,
                                &entry.provider,
                            ),
                        );
                        ui_state.refresh_thinking_levels(self.config.thinking_level, levels);
                    }
                    self.refresh_fast_mode_state(ui_state);
                    self.model_catalog_cache = Some(catalog.clone());
                    if let Some(super::PendingModelCatalogConsumer::ModelPicker) =
                        self.pending_model_catalog_consumer.take()
                    {
                        let enabled =
                            crate::config::enabled_model_ids_from_settings(&self.settings);
                        ui_state.open_model_picker(
                            catalog.entries.clone(),
                            enabled,
                            catalog.notice.clone(),
                            *visible_rows,
                        );
                        ui_state.status = if catalog.stale {
                            "model catalog loaded from stale cache".to_string()
                        } else {
                            "model catalog loaded".to_string()
                        };
                    }
                }
                Err(error) => {
                    self.pending_model_catalog_consumer = None;
                    ui_state.record_error_transcript(error);
                    ui_state.status = error.clone();
                }
            }
            changed = true;
        }
        changed
    }

    pub(crate) fn persist_thinking_level(
        &mut self,
        level: crate::thinking::ThinkingLevel,
        ui_state: &mut state::MissionControlState,
    ) {
        if self.active_run || self.worker.is_some() {
            ui_state.refresh_thinking_levels(
                self.config.thinking_level,
                ui_state.thinking_levels.clone(),
            );
            ui_state.status = "cannot change thinking while a prompt is running".to_string();
            return;
        }
        let mut preferences = self.session_preferences.clone().unwrap_or_else(|| {
            crate::sessions::preferences::SessionPreferences {
                provider: self.state.auth_state.provider().to_string(),
                model: self.state.model.clone(),
                requested_thinking: level,
            }
        });
        preferences.requested_thinking = level;
        if let Err(error) = self.save_session_preferences(&preferences) {
            ui_state.refresh_thinking_levels(
                self.config.thinking_level,
                ui_state.thinking_levels.clone(),
            );
            Self::apply_ui_error(ui_state, error);
            return;
        }
        self.session_preferences = Some(preferences);
        self.config.thinking_level = level;
        if let Some(config) = &mut self.state.config {
            config.thinking_level = level;
        }
        self.summarizer.refresh_config(&self.config, &self.settings);
        ui_state.refresh_thinking_levels(level, ui_state.thinking_levels.clone());
        ui_state.status = format!("session thinking set to {level}");
    }

    pub(crate) fn persist_primary_agent_selection(
        &mut self,
        selected_id: Option<&str>,
        ui_state: &mut state::MissionControlState,
    ) {
        self.start_settings_persistence(
            super::settings_persistence::SettingsChange::PrimaryAgent(
                selected_id.map(str::to_string),
            ),
            ui_state,
        );
    }
}
