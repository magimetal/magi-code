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

mod actions;
mod auth;
mod catalog;
mod compaction;
mod git;
mod modals;
mod reducer;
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
            if self.sync_steering_feedback(&mut state) {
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
                                if self.sync_steering_feedback(&mut state) {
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
                    let action = input::handle_key_with_all_viewports(
                        key,
                        &mut state,
                        viewports,
                        &autocomplete_candidates,
                    );
                    let mut action_context = actions::ActionContext {
                        receiver: &receiver,
                        autocomplete_candidates: &mut autocomplete_candidates,
                        clipboard: &mut clipboard,
                        last_area,
                    };
                    if matches!(
                        self.apply_input_action(action.into(), &mut state, &mut action_context),
                        actions::AppControlFlow::Exit
                    ) {
                        break;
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

    fn test_paths(root: &std::path::Path) -> crate::config::McPaths {
        crate::config::McPaths {
            root: root.join("mc"),
            cache: root.join("mc/cache"),
            state: root.join("mc/state"),
            sessions: root.join("mc/sessions"),
            skills: root.join("mc/skills"),
            prompts: root.join("mc/prompts"),
            subagents: root.join("mc/subagents"),
            primary_agents: root.join("mc/primary-agents"),
            user_agents: root.join("mc/agents"),
            settings_file: root.join("mc/settings.json"),
            project_settings_file: root.join("project/.magi-code/settings.json"),
            local_settings_file: None,
            auth_file: root.join("mc/auth.json"),
        }
    }

    fn test_app(temp: &tempfile::TempDir, sender: Sender<TuiEvent>) -> MissionControlApp {
        MissionControlApp::new(
            TuiSessionConfig {
                config: EffectiveConfig {
                    provider: Some("openai".to_string()),
                    model: Some("test-model".to_string()),
                    no_color: false,
                    file_autocomplete_respects_gitignore: true,
                    custom_providers: std::collections::BTreeMap::new(),
                    thinking_level: crate::thinking::ThinkingLevel::Default,
                    api_key: None,
                    auth: None,
                    paths: test_paths(temp.path()),
                },
                instructions: Vec::new(),
                discovered_skills: SkillDiscovery::default(),
                skills: SkillDiscovery::default(),
                commands: CommandRegistry::mvp(),
                manager: SessionManager::new(temp.path().join("sessions")),
                active_session: None,
                cwd: temp.path().to_path_buf(),
            },
            sender,
        )
    }

    fn action_context<'a>(
        receiver: &'a Receiver<TuiEvent>,
        autocomplete_candidates: &'a mut Vec<state::AutocompleteCandidate>,
        clipboard: &'a mut input::clipboard::Osc52Clipboard,
    ) -> actions::ActionContext<'a> {
        actions::ActionContext {
            receiver,
            autocomplete_candidates,
            clipboard,
            last_area: ratatui::layout::Rect::new(0, 0, 100, 30),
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

    #[test]
    fn reducer_exit_returns_exit_and_joins_without_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(1);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();
        let mut autocomplete_candidates = Vec::new();
        let mut clipboard = input::clipboard::Osc52Clipboard;
        let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

        let result =
            app.apply_input_action(input::InputAction::Exit.into(), &mut ui_state, &mut context);

        assert!(matches!(result, actions::AppControlFlow::Exit));
        assert!(!app.active_run);
        assert!(app.worker.is_none());
    }

    #[test]
    fn reducer_open_set_model_opens_picker_when_idle() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(1);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();
        let mut autocomplete_candidates = Vec::new();
        let mut clipboard = input::clipboard::Osc52Clipboard;
        let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

        let result = app.apply_input_action(
            input::InputAction::OpenSetModel.into(),
            &mut ui_state,
            &mut context,
        );

        assert!(matches!(result, actions::AppControlFlow::Continue));
        assert!(app.model_catalog_loading);
        assert!(ui_state.pending_model_catalog_request_id.is_some());
        assert_eq!(ui_state.status, "loading model catalogs…");
    }

    #[test]
    fn reducer_open_set_model_rejects_while_active_run() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(1);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        let mut ui_state = state::MissionControlState::default();
        let mut autocomplete_candidates = Vec::new();
        let mut clipboard = input::clipboard::Osc52Clipboard;
        let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

        let result = app.apply_input_action(
            input::InputAction::OpenSetModel.into(),
            &mut ui_state,
            &mut context,
        );

        assert!(matches!(result, actions::AppControlFlow::Continue));
        assert!(!app.model_catalog_loading);
        assert!(ui_state.pending_model_catalog_request_id.is_none());
        assert_eq!(
            ui_state.status,
            "cannot change model while a prompt is running"
        );
    }

    #[test]
    fn reducer_cancel_login_clears_custom_provider_setup() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(1);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();
        ui_state.start_custom_provider_setup();
        let mut autocomplete_candidates = Vec::new();
        let mut clipboard = input::clipboard::Osc52Clipboard;
        let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

        let result = app.apply_input_action(
            input::InputAction::CancelLogin.into(),
            &mut ui_state,
            &mut context,
        );

        assert!(matches!(result, actions::AppControlFlow::Continue));
        assert!(ui_state.modals.custom_provider_setup.is_none());
        assert_eq!(
            ui_state.status,
            "custom provider setup cancelled; settings unchanged"
        );
    }

    #[test]
    fn reducer_cancel_custom_provider_replacement_preserves_status() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(1);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();
        ui_state.start_custom_provider_setup();
        let mut autocomplete_candidates = Vec::new();
        let mut clipboard = input::clipboard::Osc52Clipboard;
        let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

        let result = app.apply_input_action(
            input::InputAction::CancelCustomProviderReplacement.into(),
            &mut ui_state,
            &mut context,
        );

        assert!(matches!(result, actions::AppControlFlow::Continue));
        assert!(ui_state.modals.custom_provider_setup.is_none());
        assert_eq!(
            ui_state.status,
            "custom provider replacement cancelled; existing provider unchanged"
        );
    }

    #[test]
    fn reducer_set_skill_enabled_refreshes_skill_autocomplete_candidates() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(1);
        let mut app = test_app(&temp, sender);
        let skill = crate::skills::Skill {
            name: "demo".to_string(),
            path: temp.path().join("demo/SKILL.md"),
            frontmatter: std::collections::BTreeMap::new(),
            body: String::new(),
        };
        app.discovered_skills
            .skills
            .insert("demo".to_string(), skill.clone());
        app.skills.skills.insert("demo".to_string(), skill);
        let mut ui_state = state::MissionControlState::default();
        ui_state.open_skills_modal(
            vec![state::SkillToggleRow {
                name: "demo".to_string(),
                source: "test".to_string(),
                enabled: true,
            }],
            5,
        );
        let mut autocomplete_candidates = Vec::new();
        let mut clipboard = input::clipboard::Osc52Clipboard;
        let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

        let result = app.apply_input_action(
            input::InputAction::SetSkillEnabled {
                name: "demo".to_string(),
                enabled: true,
            }
            .into(),
            &mut ui_state,
            &mut context,
        );

        assert!(matches!(result, actions::AppControlFlow::Continue));
        assert!(autocomplete_candidates.iter().any(|candidate| {
            candidate.kind == state::AutocompleteKind::SkillTag && candidate.name == "demo"
        }));
    }
}
