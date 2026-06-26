use super::super::*;
use super::MissionControlApp;

fn mcp_server_kind(config: &crate::config::McpServerConfig) -> &'static str {
    match config {
        crate::config::McpServerConfig::Stdio(_) => "stdio",
        crate::config::McpServerConfig::Http(_) => "http",
    }
}

impl MissionControlApp {
    pub(crate) fn open_skills_modal(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        let disabled = match crate::config::disabled_skill_names(&self.config.paths) {
            Ok(disabled) => disabled,
            Err(error) => {
                ui_state.status = format!("failed to read skill settings: {error}");
                return;
            }
        };
        let rows = self
            .discovered_skills
            .skills
            .keys()
            .map(|name| state::SkillToggleRow {
                name: name.clone(),
                enabled: !disabled.contains(name),
            })
            .collect();
        ui_state.open_skills_modal(rows, skills_modal_visible_rows(terminal_area));
        ui_state.status = "showing skills".to_string();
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
        let rows = settings
            .mcp_servers
            .iter()
            .map(|(name, config)| state::McpServerToggleRow {
                name: name.clone(),
                kind: mcp_server_kind(config),
                enabled: config.enabled(),
            })
            .collect();
        ui_state.open_mcp_modal(rows, mcp_modal_visible_rows(terminal_area));
        ui_state.status = "showing MCP servers".to_string();
    }

    pub(crate) fn open_sessions_modal(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        match session_picker_rows(&self.state.session_manager, self.state.active_session_id()) {
            Ok(rows) => {
                ui_state.open_session_picker(rows, session_picker_visible_rows(terminal_area));
                self.refresh_selected_session_preview(ui_state);
                ui_state.status = "select session".to_string();
            }
            Err(error) => {
                ui_state.status = format!("failed to list sessions: {error}");
            }
        }
    }

    pub(crate) fn refresh_selected_session_preview(
        &mut self,
        ui_state: &mut state::MissionControlState,
    ) -> bool {
        let Some(session_id) = ui_state.selected_session_preview_needs_load() else {
            return false;
        };
        let preview = match self.state.session_manager.open(&session_id) {
            Ok(session) => load_session_preview(&session),
            Err(error) => state::SessionPreviewState::Error(error.to_string()),
        };
        ui_state.set_session_preview(&session_id, preview)
    }

    pub(crate) fn set_skill_enabled(
        &mut self,
        name: &str,
        enabled: bool,
        ui_state: &mut state::MissionControlState,
    ) {
        match crate::config::set_skill_disabled(&self.config.paths, name, !enabled) {
            Ok(disabled) => {
                self.skills = filter_enabled_skills(&self.discovered_skills, &disabled);
                ui_state.status = if enabled {
                    format!("skill enabled: {name}")
                } else {
                    format!("skill disabled: {name}")
                };
            }
            Err(error) => {
                ui_state.set_skill_row_enabled(name, !enabled);
                ui_state.status = format!("failed to save skill setting: {error}");
            }
        }
    }

    pub(crate) fn set_mcp_server_enabled(
        &mut self,
        name: &str,
        enabled: bool,
        ui_state: &mut state::MissionControlState,
    ) {
        match crate::config::set_mcp_server_enabled(&self.config.paths, name, enabled) {
            Ok(()) => {
                ui_state.status = if enabled {
                    format!("MCP server enabled: {name}; takes effect next run")
                } else {
                    format!("MCP server disabled: {name}; takes effect next run")
                };
            }
            Err(error) => {
                ui_state.set_mcp_server_row_enabled(name, !enabled);
                ui_state.status = format!("failed to save MCP server setting: {error}");
            }
        }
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
        match crate::config::set_thinking_level(&self.config.paths, level) {
            Ok(level) => {
                self.config.thinking_level = level;
                if let Some(config) = &mut self.state.config {
                    config.thinking_level = level;
                }
                ui_state.refresh_thinking_levels(level, ui_state.thinking_levels.clone());
                ui_state.status = format!("thinking level selected: {}", ui_state.thinking_label());
            }
            Err(error) => {
                ui_state.refresh_thinking_levels(
                    self.config.thinking_level,
                    ui_state.thinking_levels.clone(),
                );
                ui_state.status = format!("failed to save thinking level: {error}");
            }
        }
    }

    pub(crate) fn persist_primary_agent_selection(
        &mut self,
        selected_id: Option<&str>,
        ui_state: &mut state::MissionControlState,
    ) {
        match crate::config::set_selected_primary_agent(&self.config.paths, selected_id) {
            Ok(Some(id)) => ui_state.status = format!("primary agent selected: {id}"),
            Ok(None) => ui_state.status = "primary agent selection cleared".to_string(),
            Err(error) => {
                ui_state.status = format!("failed to save primary agent selection: {error}");
            }
        }
    }
}
