use super::*;

const PASTE_BURST_THRESHOLD_MS: u128 = 10;

fn should_record_key_event_at(key: &crossterm::event::KeyEvent) -> bool {
    key.kind != crossterm::event::KeyEventKind::Release
}

fn should_treat_enter_as_paste_newline(
    state: &state::MissionControlState,
    key: &crossterm::event::KeyEvent,
    now: Instant,
    threshold_ms: u128,
) -> bool {
    state
        .last_key_event_at
        .is_some_and(|last| now.duration_since(last).as_millis() < threshold_ms)
        && key.kind != crossterm::event::KeyEventKind::Release
        && key.code == crossterm::event::KeyCode::Enter
        && key.modifiers == crossterm::event::KeyModifiers::NONE
        && state.is_prompt_focused()
        && !state.modal_active()
}
pub(crate) struct MissionControlApp {
    pub(crate) config: EffectiveConfig,
    pub(crate) instructions: Vec<InstructionFile>,
    pub(crate) discovered_skills: SkillDiscovery,
    pub(crate) subagent_profile_discovery: crate::subagents::profiles::SubagentProfileDiscovery,
    pub(crate) skills: SkillDiscovery,
    pub(crate) commands: CommandRegistry,
    pub(crate) state: ShellState,
    pub(crate) events: Sender<TuiEvent>,
    pub(crate) active_run: bool,
    pub(crate) last_steering_pending_count: usize,
    pub(crate) worker: Option<WorkerState>,
    pub(crate) model_catalog_loading: bool,
    pub(crate) next_model_catalog_request_id: u64,
    pub(crate) git_refresh: GitRefreshCoordinator,
    pub(crate) steering: crate::agent::steering::AgentSteering,
    pub(crate) disabled_tools: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    pub(crate) disabled_subagent_profiles:
        std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    pub(crate) mcp: Option<std::sync::Arc<std::sync::Mutex<crate::mcp::manager::McpManager>>>,
}

mod auth;
mod catalog;
mod compaction;
mod git;
mod modals;
mod submit;
mod workers;

impl MissionControlApp {
    pub(crate) fn new(config: TuiSessionConfig, events: Sender<TuiEvent>) -> Self {
        let model = config
            .config
            .model
            .clone()
            .unwrap_or_else(|| crate::providers::DEFAULT_CODEX_MODEL.to_string());
        let state = ShellState::new(
            config.manager,
            config.active_session,
            config.cwd,
            model,
            config.config.auth_state(),
        )
        .with_config(config.config.clone());
        let effective_settings = crate::config::read_settings(&config.config.paths).ok();
        let mcp = effective_settings.as_ref().and_then(|settings| {
            (!settings.mcp_servers.is_empty()).then(|| {
                std::sync::Arc::new(std::sync::Mutex::new(
                    crate::mcp::manager::McpManager::from_settings_with_paths(
                        &settings.mcp_servers,
                        Some(&config.config.paths.root),
                    ),
                ))
            })
        });
        let subagent_profile_discovery =
            crate::subagents::profiles::discover_subagent_profiles(&config.config.paths.subagents);
        Self {
            config: config.config,
            instructions: config.instructions,
            discovered_skills: config.discovered_skills,
            subagent_profile_discovery,
            skills: config.skills,
            commands: config.commands,
            state,
            events,
            active_run: false,
            last_steering_pending_count: 0,
            worker: None,
            model_catalog_loading: false,
            next_model_catalog_request_id: 0,
            git_refresh: GitRefreshCoordinator::default(),
            steering: crate::agent::steering::AgentSteering::new(),
            disabled_tools: std::sync::Arc::new(std::sync::Mutex::new(
                effective_settings
                    .as_ref()
                    .map(crate::config::disabled_tool_names_from_settings)
                    .unwrap_or_default()
                    .into_iter()
                    .collect(),
            )),
            disabled_subagent_profiles: std::sync::Arc::new(std::sync::Mutex::new(
                effective_settings
                    .as_ref()
                    .map(crate::config::disabled_subagent_profile_names_from_settings)
                    .unwrap_or_default()
                    .into_iter()
                    .collect(),
            )),
            mcp,
        }
    }

    pub(crate) fn run(&mut self, receiver: Receiver<TuiEvent>) -> Result<()> {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(std::io::stdout()))?;
        let mut autocomplete_candidates = tui_autocomplete_candidates(&self.commands);
        autocomplete_candidates.extend(tui_file_autocomplete_candidates(
            &self.state.cwd,
            self.config.file_autocomplete_respects_gitignore,
        ));
        autocomplete_candidates.extend(tui_skill_autocomplete_candidates(&self.skills));
        let provider = self.state.auth_state.provider().to_string();
        let model = self.state.model.clone();
        let thinking_levels =
            cached_thinking_levels_for_model(&self.config.paths, &provider, &model);
        let mut state = state::MissionControlState {
            provider,
            model,
            provider_ready: self.state.auth_state.is_ready(),
            thinking_level: self.config.thinking_level,
            thinking_levels: thinking_levels.clone(),
            focus_pane: state::TuiFocusPane::Prompt,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        state.refresh_thinking_levels(self.config.thinking_level, thinking_levels);
        let primary_agent_discovery = crate::primary_agents::discover_primary_agent_profiles(
            &self.config.paths.primary_agents,
        );
        let persisted_primary_agent =
            match crate::config::selected_primary_agent(&self.config.paths) {
                Ok(selected) => selected,
                Err(error) => {
                    let diagnostic = crate::primary_agents::PrimaryAgentProfileDiagnostic {
                        id: None,
                        path: None,
                        message: format!(
                            "could not read stored primary agent selection; using None: {error}"
                        ),
                    };
                    record_primary_agent_startup_diagnostics(&mut state, &[diagnostic]);
                    None
                }
            };
        let persisted_resolution = resolve_persisted_primary_agent_selection(
            persisted_primary_agent.as_deref(),
            &primary_agent_discovery.profiles,
        );
        state.set_primary_agents(
            primary_agent_discovery
                .profiles
                .into_values()
                .map(Into::into)
                .collect(),
        );
        state.set_selected_primary_agent_id(persisted_resolution.selected_id.as_deref());
        record_primary_agent_startup_diagnostics(&mut state, &primary_agent_discovery.diagnostics);
        record_primary_agent_startup_diagnostics(&mut state, &persisted_resolution.diagnostics);
        let active_latest_title = self.state.active_session_id().and_then(|active_id| {
            self.state
                .session_manager
                .list_metadata_summaries()
                .ok()?
                .into_iter()
                .find(|summary| summary.session.id() == active_id)
                .and_then(|summary| summary.latest_title)
        });
        apply_footer_context(
            &mut state,
            self.state.current_session.as_ref(),
            active_latest_title.as_deref(),
            &self.state.cwd,
        );
        self.refresh_git_pane(&mut state, crate::tui::git::GitRefreshReason::StatusOnly);
        let _update_check_handle = spawn_startup_update_check(
            self.events.clone(),
            crate::update_check::check_github_for_update,
        );
        let mut redraw_intent = RedrawIntent::Immediate;
        let mut pending_input_events = VecDeque::new();
        let mut last_area = ratatui::layout::Rect::default();
        let mut last_prompt_cursor_blink = Instant::now();
        let mut last_footer_git_branch_refresh = Instant::now();
        let mut clipboard = input::clipboard::Osc52Clipboard;
        let input_events = TerminalInputBridge::spawn();
        loop {
            let drain_result = drain_tui_events(&receiver, &mut state);
            if self.sync_steering_feedback(&mut state, &drain_result) {
                redraw_intent.request_immediate();
            }
            if self.handle_git_refresh_drain(&mut state, &drain_result) {
                redraw_intent.request_immediate();
            }
            if drain_result.run_finished {
                self.join_completed_worker(&mut state);
                self.active_run = false;
            }
            if self
                .worker
                .as_ref()
                .is_some_and(|worker| worker.handle.is_finished())
            {
                self.finish_worker_if_ready(&mut state);
                redraw_intent.request_immediate();
            }
            if drain_result.changed {
                redraw_intent.request_immediate();
            }
            if drain_result.model_catalog_finished {
                self.model_catalog_loading = false;
            }
            let now = Instant::now();
            if now.duration_since(last_footer_git_branch_refresh)
                >= FOOTER_GIT_BRANCH_REFRESH_INTERVAL
            {
                if refresh_footer_git_branch(&mut state, &self.state.cwd) {
                    redraw_intent.request_immediate();
                }
                last_footer_git_branch_refresh = now;
            }
            if state.expire_toast(now) {
                redraw_intent.request_immediate();
            }
            if prompt_cursor_blink_due(&state, last_prompt_cursor_blink) {
                state.toggle_prompt_cursor();
                last_prompt_cursor_blink = Instant::now();
                redraw_intent.request_immediate();
            }
            if should_draw_frame(redraw_intent) {
                terminal.draw(|frame| {
                    last_area = frame.area();
                    render::draw(frame, &state);
                })?;
                redraw_intent.clear();
            }
            let input_event = if let Some(event) = pending_input_events.pop_front() {
                event
            } else {
                let now = Instant::now();
                let timeout = next_ui_timer_timeout(
                    &state,
                    last_prompt_cursor_blink,
                    last_footer_git_branch_refresh,
                    now,
                );
                crossbeam_channel::select! {
                    recv(receiver) -> event => {
                        match event {
                            Ok(event) => {
                                let mut drain_result = DrainResult::default();
                                apply_tui_event_to_state(&mut state, event, &mut drain_result);
                                drain_result.merge(drain_tui_events(&receiver, &mut state));
                                if self.sync_steering_feedback(&mut state, &drain_result) {
                                    redraw_intent.request_immediate();
                                }
                                if self.handle_git_refresh_drain(&mut state, &drain_result) {
                                    redraw_intent.request_immediate();
                                }
                                if drain_result.run_finished {
                                    self.join_completed_worker(&mut state);
                                    self.active_run = false;
                                }
                                if drain_result.changed {
                                    redraw_intent.request_immediate();
                                }
                                if drain_result.model_catalog_finished {
                                    self.model_catalog_loading = false;
                                }
                                continue;
                            }
                            Err(_) => break,
                        }
                    }
                    recv(input_events.receiver) -> event => {
                        match event {
                            Ok(event) => event,
                            Err(_) => break,
                        }
                    }
                    default(timeout.unwrap_or(Duration::MAX)) => {
                        continue;
                    }
                }
            };
            match input_event {
                crossterm::event::Event::Key(key) => {
                    let focus_before = state.focus_pane;
                    let now = Instant::now();
                    let treat_enter_as_paste_newline = should_treat_enter_as_paste_newline(
                        &state,
                        &key,
                        now,
                        PASTE_BURST_THRESHOLD_MS,
                    );
                    if should_record_key_event_at(&key) {
                        state.last_key_event_at = Some(now);
                    }
                    let viewports = viewports::key_viewports(last_area, &state);
                    if treat_enter_as_paste_newline {
                        let prompt_viewport = viewports.prompt.unwrap_or(input::PromptViewport {
                            visible_rows: 1,
                            wrap_width: 80,
                        });
                        state.insert_prompt_char(
                            '\n',
                            prompt_viewport.visible_rows.max(1),
                            prompt_viewport.wrap_width.max(1),
                        );
                        redraw_intent.request_immediate();
                        continue;
                    }
                    match input::handle_key_with_all_viewports(
                        key,
                        &mut state,
                        viewports,
                        &autocomplete_candidates,
                    ) {
                        input::InputAction::Submit(prompt) => {
                            self.submit(prompt, &mut state, &receiver, last_area);
                        }
                        input::InputAction::SelectModel(model_id) => {
                            self.select_model(&model_id, &mut state);
                        }
                        input::InputAction::SelectSession(session_id) => {
                            match execute_switch_session_command(
                                &mut self.state,
                                &mut state,
                                &session_id,
                                &receiver,
                                &self.events,
                            ) {
                                Ok(status) => {
                                    state.status = status;
                                    self.refresh_git_pane(
                                        &mut state,
                                        crate::tui::git::GitRefreshReason::StatusOnly,
                                    );
                                }
                                Err(error) => state.status = error.to_string(),
                            }
                        }
                        input::InputAction::SetSkillEnabled { name, enabled } => {
                            self.set_skill_enabled(&name, enabled, &mut state);
                            refresh_skill_autocomplete_candidates(
                                &mut autocomplete_candidates,
                                &self.skills,
                            );
                        }
                        input::InputAction::ToggleSkillsSettingsScope => {
                            self.toggle_skills_settings_scope(&mut state, last_area);
                        }
                        input::InputAction::SetMcpServerEnabled { name, enabled } => {
                            self.set_mcp_server_enabled(&name, enabled, &mut state);
                        }
                        input::InputAction::SetToolEnabled { name, enabled } => {
                            self.set_tool_enabled(&name, enabled, &mut state);
                        }
                        input::InputAction::ToggleToolsSettingsScope => {
                            self.toggle_tools_settings_scope(&mut state, last_area);
                        }
                        input::InputAction::SetSubagentProfileEnabled { id, enabled } => {
                            self.set_subagent_profile_enabled(&id, enabled, &mut state);
                        }
                        input::InputAction::ToggleSubagentsSettingsScope => {
                            self.toggle_subagents_settings_scope(&mut state, last_area);
                        }
                        input::InputAction::PrimaryAgentSelectionChanged(selected_id) => {
                            self.persist_primary_agent_selection(
                                selected_id.as_deref(),
                                &mut state,
                            );
                        }
                        input::InputAction::ThinkingLevelSelectionChanged(level) => {
                            self.persist_thinking_level(level, &mut state);
                        }
                        input::InputAction::SelectLoginProvider(provider_id) => {
                            self.start_login(&provider_id, &mut state);
                        }
                        input::InputAction::SelectLogoutProvider(provider_id) => {
                            self.logout_provider(&provider_id, &mut state);
                        }
                        input::InputAction::SubmitLoginFallback(input) => {
                            self.submit_login_fallback(input, &mut state);
                        }
                        input::InputAction::SubmitCustomProviderSetupStep => {
                            self.submit_custom_provider_setup_step(&mut state);
                        }
                        input::InputAction::CopyLoginUrl => {
                            if let Some(url) = state
                                .modals
                                .active_login
                                .as_ref()
                                .map(|login| login.url.clone())
                            {
                                apply_copy_request(
                                    &url,
                                    &mut state,
                                    &mut clipboard,
                                    Instant::now(),
                                );
                            }
                        }
                        input::InputAction::OpenLoginUrl => {
                            state.status = match state
                                .modals
                                .active_login
                                .as_ref()
                                .map(|login| login.url.as_str())
                            {
                                Some(url) if !url.is_empty() => match open_url_in_browser(url) {
                                    Ok(()) => "opened OAuth URL in browser".to_string(),
                                    Err(error) => format!(
                                        "could not open browser: {error}; press [Ctrl-Y] to copy URL"
                                    ),
                                },
                                _ => "OAuth URL is not ready yet".to_string(),
                            };
                        }
                        input::InputAction::CancelLogin => {
                            if state.modals.custom_provider_setup.is_some() {
                                state.clear_custom_provider_setup();
                                state.status =
                                    "custom provider setup cancelled; settings unchanged"
                                        .to_string();
                            } else if let Some(status) = self.cancel_active_worker(&mut state) {
                                state.status = status;
                                state.clear_active_login();
                            } else {
                                state.status =
                                    "OpenAI Codex login cancelled; credentials unchanged"
                                        .to_string();
                                state.clear_active_login();
                            }
                        }
                        input::InputAction::ConfirmLogout(provider_id) => {
                            self.remove_logout_provider(&provider_id, &mut state);
                        }
                        input::InputAction::CancelLogout => {
                            state.status = "logout cancelled; credentials unchanged".to_string();
                        }
                        input::InputAction::ConfirmCustomProviderReplacement => {
                            self.confirm_custom_provider_replacement(&mut state);
                        }
                        input::InputAction::CancelCustomProviderReplacement => {
                            state.clear_custom_provider_setup();
                            state.status = "custom provider replacement cancelled; existing provider unchanged".to_string();
                        }
                        input::InputAction::CancelRunningPrompt => {
                            self.cancel_running_prompt(&mut state);
                        }
                        input::InputAction::RefreshGitPane(reason) => {
                            self.refresh_git_pane(&mut state, reason);
                        }
                        input::InputAction::Exit => {
                            if let Some(status) = self.cancel_active_worker(&mut state) {
                                state.status = status;
                            }
                            self.join_worker_with_timeout(&mut state, WORKER_EXIT_JOIN_TIMEOUT);
                            break;
                        }
                        input::InputAction::None => {}
                    }
                    if state.session_picker_visible() {
                        self.refresh_selected_session_preview(&mut state);
                    }
                    let _ = focus_before;
                    redraw_intent.request_immediate();
                }
                crossterm::event::Event::Paste(text) => {
                    let paste_viewports = viewports::paste_viewports(last_area, &state);
                    let _ = input::handle_paste_with_all_viewports(
                        &text,
                        &mut state,
                        paste_viewports,
                        &autocomplete_candidates,
                    );
                    redraw_intent.request_immediate();
                }
                crossterm::event::Event::Mouse(mouse) => {
                    let focus_before = state.focus_pane;
                    let (mouse, scroll_rows) = coalesce_mouse_scroll_event(
                        mouse,
                        last_area,
                        &state,
                        &input_events.receiver,
                        &mut pending_input_events,
                    );
                    let scroll_only = mouse_scroll_batch(mouse, last_area, &state).is_some();
                    let result = if scroll_only {
                        handle_mouse_event_with_scroll_rows(
                            mouse,
                            last_area,
                            &mut state,
                            scroll_rows,
                        )
                    } else {
                        handle_mouse_event(mouse, last_area, &mut state)
                    };
                    if let Some(text) = result.copy {
                        if apply_copy_request(&text, &mut state, &mut clipboard, Instant::now()) {
                            redraw_intent.request_immediate();
                        }
                    } else if result.changed {
                        if scroll_only {
                            redraw_intent.request_scroll();
                        } else {
                            redraw_intent.request_immediate();
                        }
                    }
                    if state.session_picker_visible()
                        && self.refresh_selected_session_preview(&mut state)
                    {
                        redraw_intent.request_immediate();
                    }
                    if let Some(reason) = result.git_refresh {
                        self.refresh_git_pane(&mut state, reason);
                        redraw_intent.request_immediate();
                    }
                    let _ = focus_before;
                }
                crossterm::event::Event::Resize(_, _) => redraw_intent.request_immediate(),
                _ => {}
            }
        }
        self.cancel_active_worker(&mut state);
        self.join_worker_with_timeout(&mut state, WORKER_EXIT_JOIN_TIMEOUT);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enter_key() -> crossterm::event::KeyEvent {
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Enter,
            crossterm::event::KeyModifiers::NONE,
        )
    }

    fn state_with_last_key(now: Instant) -> state::MissionControlState {
        state::MissionControlState {
            focus_pane: state::TuiFocusPane::Prompt,
            last_key_event_at: Some(now - Duration::from_millis(1)),
            ..Default::default()
        }
    }

    #[test]
    fn paste_burst_bare_enter_while_prompt_focused_is_newline() {
        let now = Instant::now();
        let state = state_with_last_key(now);

        assert!(should_treat_enter_as_paste_newline(
            &state,
            &enter_key(),
            now,
            PASTE_BURST_THRESHOLD_MS
        ));
    }

    #[test]
    fn paste_burst_enter_at_threshold_is_not_newline() {
        let now = Instant::now();
        let state = state::MissionControlState {
            focus_pane: state::TuiFocusPane::Prompt,
            last_key_event_at: Some(now - Duration::from_millis(PASTE_BURST_THRESHOLD_MS as u64)),
            ..Default::default()
        };

        assert!(!should_treat_enter_as_paste_newline(
            &state,
            &enter_key(),
            now,
            PASTE_BURST_THRESHOLD_MS
        ));
    }

    #[test]
    fn release_event_does_not_prime_next_enter_as_paste_burst() {
        let now = Instant::now();
        let release_key = crossterm::event::KeyEvent::new_with_kind(
            crossterm::event::KeyCode::Char('x'),
            crossterm::event::KeyModifiers::NONE,
            crossterm::event::KeyEventKind::Release,
        );
        let state = state::MissionControlState {
            focus_pane: state::TuiFocusPane::Prompt,
            last_key_event_at: should_record_key_event_at(&release_key).then_some(now),
            ..Default::default()
        };

        assert!(!should_treat_enter_as_paste_newline(
            &state,
            &enter_key(),
            now + Duration::from_millis(1),
            PASTE_BURST_THRESHOLD_MS
        ));
    }
}
