use super::*;
use crate::agent::{cancellation::is_run_canceled, steering::SteeringRejected};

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
}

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
        Self {
            config: config.config,
            instructions: config.instructions,
            discovered_skills: config.discovered_skills,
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
        self.refresh_git_pane(&mut state, git::GitRefreshReason::StatusOnly);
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
                last_prompt_cursor_blink = now;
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
                                        git::GitRefreshReason::StatusOnly,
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

    pub(crate) fn finish_worker_if_ready(
        &mut self,
        ui_state: &mut state::MissionControlState,
    ) -> bool {
        let Some(worker) = self.worker.take() else {
            self.active_run = false;
            return false;
        };
        if worker.handle.is_finished() {
            self.reconcile_worker_outcome(ui_state, &worker);
            let _ = worker.handle.join();
            self.active_run = false;
            true
        } else {
            self.worker = Some(worker);
            false
        }
    }

    pub(crate) fn join_completed_worker(
        &mut self,
        ui_state: &mut state::MissionControlState,
    ) -> bool {
        self.finish_worker_if_ready(ui_state)
    }

    pub(crate) fn join_worker_with_timeout(
        &mut self,
        ui_state: &mut state::MissionControlState,
        timeout: Duration,
    ) -> bool {
        if self.worker.is_none() {
            return true;
        }
        let deadline = Instant::now() + timeout;
        while self
            .worker
            .as_ref()
            .is_some_and(|worker| !worker.handle.is_finished())
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(10));
        }
        if self.finish_worker_if_ready(ui_state) || self.worker.is_none() {
            true
        } else {
            eprintln!("tui warning=worker_join_timeout action=detach");
            false
        }
    }

    pub(crate) fn reconcile_worker_outcome(
        &mut self,
        ui_state: &mut state::MissionControlState,
        worker: &WorkerState,
    ) {
        if !worker.outcome_reconciled
            && !worker.outcome.final_event_sent()
            && let Some(event) = worker.outcome.final_event()
        {
            apply_worker_final_event(ui_state, event);
        }
        let pending_steering = worker.steering.pending_count();
        if ui_state.set_pending_steering_count(pending_steering) {
            self.last_steering_pending_count = pending_steering;
        }
        ui_state.finish_assistant_streaming();
        ui_state.clear_running_prompt();
    }

    pub(crate) fn cancel_active_worker(
        &mut self,
        ui_state: &mut state::MissionControlState,
    ) -> Option<String> {
        let Some(worker) = self.worker.take() else {
            self.active_run = false;
            return None;
        };
        worker.cancel.store(true, Ordering::SeqCst);
        let cleared = worker.steering.clear();
        if cleared > 0 || ui_state.pending_steering_count > 0 {
            ui_state.set_pending_steering_count(0);
            self.last_steering_pending_count = 0;
        }
        if worker.handle.is_finished() {
            self.reconcile_worker_outcome(ui_state, &worker);
            let _ = worker.handle.join();
            self.active_run = false;
            None
        } else {
            self.worker = Some(worker);
            self.active_run = false;
            Some(
                "cancellation requested; provider worker is still shutting down its current blocking call"
                    .to_string(),
            )
        }
    }

    pub(crate) fn cancel_running_prompt(&mut self, ui_state: &mut state::MissionControlState) {
        let prompt = ui_state.request_running_prompt_cancel().unwrap_or_default();
        let preview = crate::tui::transcript::sanitize_preview(&prompt);
        if preview.trim().is_empty() {
            ui_state.status = "prompt cancellation requested".to_string();
        } else {
            ui_state.status = format!("canceling: {preview}");
        }
        let _ = self.cancel_active_worker(ui_state);
    }

    pub(crate) fn submit(
        &mut self,
        prompt: String,
        ui_state: &mut state::MissionControlState,
        receiver: &Receiver<TuiEvent>,
        terminal_area: ratatui::layout::Rect,
    ) -> bool {
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.handle.is_finished())
        {
            let drain_result = drain_tui_events(receiver, ui_state);
            self.handle_git_refresh_drain(ui_state, &drain_result);
            if drain_result.run_finished {
                self.join_completed_worker(ui_state);
            }
            if self
                .worker
                .as_ref()
                .is_some_and(|worker| worker.handle.is_finished())
            {
                self.finish_worker_if_ready(ui_state);
            }
        }

        let command = tui_submit_command(&prompt, &self.commands);
        if command.requires_idle() && (self.active_run || self.worker.is_some()) {
            if let Some(message) = command.active_run_error() {
                let _ = send_critical(&self.events, TuiEvent::Error(message.to_string()));
            }
            return false;
        }

        match command {
            TuiSubmitCommand::Help => {
                ui_state.show_help = true;
                ui_state.help_scroll = 0;
                ui_state.status = "showing help".to_string();
                return false;
            }
            TuiSubmitCommand::Login(Some(provider_id)) => {
                self.start_login(provider_id, ui_state);
                return false;
            }
            TuiSubmitCommand::Login(None) => {
                self.open_login_picker(ui_state, terminal_area);
                return false;
            }
            TuiSubmitCommand::Logout(Some(provider_id)) => {
                self.logout_provider(provider_id, ui_state);
                return false;
            }
            TuiSubmitCommand::Logout(None) => {
                self.open_logout_picker(ui_state, terminal_area);
                return false;
            }
            TuiSubmitCommand::Model(Some(model_id)) => {
                self.select_model(model_id, ui_state);
                return false;
            }
            TuiSubmitCommand::Model(None) => {
                self.open_model_picker(ui_state, terminal_area);
                return false;
            }
            TuiSubmitCommand::Skills => {
                self.open_skills_modal(ui_state, terminal_area);
                return false;
            }
            TuiSubmitCommand::Sessions(Some(_)) => {
                ui_state.status = "usage: /sessions".to_string();
                return false;
            }
            TuiSubmitCommand::Sessions(None) => {
                self.open_sessions_modal(ui_state, terminal_area);
                return false;
            }
            TuiSubmitCommand::SystemPrompt => {
                let mut run_config = self
                    .state
                    .config
                    .clone()
                    .unwrap_or_else(|| self.config.clone());
                run_config.model = Some(self.state.model.clone());
                let discovery = crate::subagents::profiles::discover_subagent_profiles(
                    &run_config.paths.subagents,
                );
                let agent = new_parent_agent_with_subagent_profiles(
                    run_config
                        .model
                        .clone()
                        .unwrap_or_else(|| crate::providers::DEFAULT_CODEX_MODEL.to_string()),
                    Some(&run_config.paths.prompts),
                    &self.instructions,
                    &self.skills,
                    &discovery,
                );
                match agent {
                    Ok(agent) => {
                        let agent = append_primary_agent_to_main_prompt(
                            agent,
                            ui_state.selected_primary_agent_profile().as_ref(),
                        );
                        ui_state.open_system_prompt_modal(agent.system_prompt().to_string());
                        ui_state.status = "showing current computed system prompt".to_string();
                    }
                    Err(error) => {
                        ui_state.open_system_prompt_modal(format!(
                            "Failed to compute system prompt: {error}"
                        ));
                        ui_state.status = "failed to compute system prompt".to_string();
                    }
                }
                return false;
            }
            TuiSubmitCommand::New => {
                let _ = drain_stale_tui_events(receiver);
                match execute_new_session_command(&mut self.state, ui_state) {
                    Ok(status) => {
                        ui_state.status = status;
                        self.refresh_git_pane(ui_state, git::GitRefreshReason::StatusOnly);
                    }
                    Err(error) => {
                        let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
                    }
                }
                return false;
            }
            TuiSubmitCommand::PruneSessions(arg) => {
                match execute_prune_sessions_command(&mut self.state, ui_state, arg) {
                    Ok(status) => ui_state.status = status,
                    Err(error) => ui_state.status = error.to_string(),
                }
                return false;
            }
            TuiSubmitCommand::Compact(arg) => {
                self.start_compaction(arg.map(str::to_string), ui_state);
                return false;
            }
            TuiSubmitCommand::Unsupported(command) => {
                let message = format!("unknown command: {command}");
                let _ = record_session_event(
                    self.state.current_session.as_ref(),
                    &self.state.cwd,
                    SessionEventKind::Diagnostic,
                    serde_json::json!({"level":"error", "message": message}),
                );
                let _ = send_critical(&self.events, TuiEvent::Error(message));
                return false;
            }
            TuiSubmitCommand::Quit => return false,
            TuiSubmitCommand::None => {}
        }

        match submit_decision(self.active_run, &prompt) {
            SubmitDecision::Accept => {}
            SubmitDecision::IgnoreEmpty => return false,
            SubmitDecision::QueueSteering => {
                let Some(worker) = self
                    .worker
                    .as_ref()
                    .filter(|worker| worker.accepts_steering)
                else {
                    ui_state.input = prompt;
                    ui_state.prompt_cursor = ui_state.input.len();
                    ui_state.prompt_scroll = 0;
                    ui_state.prompt_target_column = None;
                    ui_state.focus_prompt();
                    ui_state.status =
                        "active run cannot accept steering; wait for it to finish".to_string();
                    return false;
                };
                match worker.steering.try_enqueue(prompt.clone()) {
                    Ok(queued) => {
                        ui_state.clear_prompt_input();
                        ui_state.set_pending_steering_count(queued.pending_count);
                        self.last_steering_pending_count = queued.pending_count;
                        ui_state.status = "Steering queued".to_string();
                        return false;
                    }
                    Err(SteeringRejected::Full { capacity }) => {
                        let message = format!("Steering queue full ({capacity} max)");
                        ui_state.input = prompt;
                        ui_state.prompt_cursor = ui_state.input.len();
                        ui_state.prompt_scroll = 0;
                        ui_state.prompt_target_column = None;
                        ui_state.focus_prompt();
                        ui_state.status = message.clone();
                        let _ = send_critical(&self.events, TuiEvent::Error(message));
                        return false;
                    }
                    Err(SteeringRejected::Empty) => return false,
                }
            }
        }
        if self.worker.is_some() {
            let _ = send_critical(
                &self.events,
                TuiEvent::Error("previous prompt worker still shutting down".to_string()),
            );
            return false;
        }
        let sender = self.events.clone();
        let activity_namespace = next_activity_namespace();
        let activity_sender: ActivitySender = Arc::new({
            let sender = sender.clone();
            let activity_namespace = activity_namespace.clone();
            move |event| {
                let event = events::namespace_activity_event(event, &activity_namespace);
                if let Err(error) = send_tui_event(&sender, TuiEvent::Activity(event)) {
                    let _ = sender.try_send(TuiEvent::Error(error.to_string()));
                }
            }
        });
        let mut run_config = self
            .state
            .config
            .clone()
            .unwrap_or_else(|| self.config.clone());
        run_config.model = Some(self.state.model.clone());
        run_config.thinking_level = ui_state.thinking_level;
        let is_bash_mode = crate::bash_mode::parse_bash_mode_prompt(&prompt).is_some();
        let auth_state = if is_bash_mode {
            self.state.auth_state.clone()
        } else {
            match crate::login::refreshed_auth_state(&run_config.paths, &self.state.auth_state) {
                Ok(auth_state) => auth_state,
                Err(error) => {
                    ui_state.provider_ready = false;
                    let message = codex_refresh_error_message(error);
                    let _ = send_critical(&sender, TuiEvent::Error(message));
                    return false;
                }
            }
        };
        if !is_bash_mode {
            if auth_state.is_ready() {
                self.state.auth_state = auth_state.clone();
                ui_state.provider_ready = true;
                run_config.auth = auth_state.credential().cloned();
            } else {
                ui_state.provider_ready = false;
            }
        }
        let session = self.state.current_session.clone();
        let cwd = self.state.cwd.clone();
        let instructions = self.instructions.clone();
        let skills = self.skills.clone();
        let selected_primary_agent = ui_state.selected_primary_agent_profile();
        if !is_bash_mode && !auth_state.is_ready() {
            let message = format!("provider not configured for '{}'", auth_state.provider());
            let _ = record_session_event(
                session.as_ref(),
                &cwd,
                SessionEventKind::Diagnostic,
                serde_json::json!({"level":"error", "message": message}),
            );
            let _ = send_critical(&sender, TuiEvent::Error(message));
            return false;
        }
        ui_state.start_running_prompt(prompt.clone());
        ui_state.status = if is_bash_mode {
            "bash-mode: running command…".to_string()
        } else {
            "running prompt…".to_string()
        };
        self.active_run = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let outcome = Arc::new(WorkerOutcomeState::default());
        let worker_cancel = Arc::clone(&cancel);
        let worker_outcome = Arc::clone(&outcome);
        let steering = crate::agent::steering::AgentSteering::new();
        self.last_steering_pending_count = 0;
        let worker_steering = steering.clone();
        self.steering = steering.clone();
        let thread_steering = steering.clone();
        let handle = thread::spawn(move || {
            if worker_cancel.load(Ordering::SeqCst) {
                send_completion(
                    &sender,
                    &worker_outcome,
                    Some(WorkerFinalEvent::RunCanceled {
                        prompt: prompt.clone(),
                    }),
                );
                return;
            }
            let mut sink =
                events::TuiOutputSink::new(sender.clone(), activity_sender, activity_namespace);
            let title_sender = sender.clone();
            let title_notifier: crate::sessions::titles::SessionTitleNotifier =
                Arc::new(move |update| {
                    let _ = send_critical(
                        &title_sender,
                        TuiEvent::SessionTitleUpdated {
                            session_id: update.session_id,
                            title: update.title,
                        },
                    );
                });
            let result = if is_bash_mode {
                run_bash_mode_once(
                    &run_config,
                    &skills,
                    ProviderRunOptions {
                        settings: None,
                        prompt: &prompt,
                        session: session.as_ref(),
                        cwd: &cwd,
                        output_sink: Some(&mut sink),
                        selected_primary_agent: None,
                        cancellation: Some(Arc::clone(&worker_cancel)),
                        session_title_notifier: None,
                        invocation_mode: crate::output::InvocationMode::MissionControl,
                    },
                )
            } else {
                run_provider_once_streaming_with_steering(
                    &run_config,
                    &instructions,
                    &skills,
                    ProviderRunOptions {
                        settings: None,
                        prompt: &prompt,
                        session: session.as_ref(),
                        cwd: &cwd,
                        output_sink: Some(&mut sink),
                        selected_primary_agent,
                        cancellation: Some(Arc::clone(&worker_cancel)),
                        session_title_notifier: Some(title_notifier),
                        invocation_mode: crate::output::InvocationMode::MissionControl,
                    },
                    thread_steering,
                )
            };
            if worker_cancel.load(Ordering::SeqCst) {
                send_completion(
                    &sender,
                    &worker_outcome,
                    Some(WorkerFinalEvent::RunCanceled {
                        prompt: prompt.clone(),
                    }),
                );
                return;
            }
            match result {
                Ok(_) => {
                    send_completion(&sender, &worker_outcome, Some(WorkerFinalEvent::Done));
                }
                Err(error) if is_run_canceled(&error) => {
                    send_completion(
                        &sender,
                        &worker_outcome,
                        Some(WorkerFinalEvent::RunCanceled {
                            prompt: prompt.clone(),
                        }),
                    );
                }
                Err(error) => {
                    if !is_bash_mode {
                        let _ = record_session_event(
                            session.as_ref(),
                            &cwd,
                            SessionEventKind::Diagnostic,
                            serde_json::json!({"level":"error", "message": error.to_string()}),
                        );
                    }
                    send_completion(
                        &sender,
                        &worker_outcome,
                        Some(WorkerFinalEvent::Error(error.to_string())),
                    );
                }
            }
        });
        self.worker = Some(WorkerState {
            handle,
            cancel,
            login_manual: None,
            outcome,
            outcome_reconciled: false,
            steering: worker_steering,
            accepts_steering: !is_bash_mode,
        });
        true
    }

    pub(crate) fn start_compaction(
        &mut self,
        custom_instructions: Option<String>,
        ui_state: &mut state::MissionControlState,
    ) {
        let Some(session) = self.state.current_session.clone() else {
            let message =
                "/compact requires an active persisted session; start without --no-session or run /new"
                    .to_string();
            let _ = send_critical(&self.events, TuiEvent::Error(message));
            return;
        };
        let mut active_config = self
            .state
            .config
            .clone()
            .unwrap_or_else(|| self.config.clone());
        active_config.model = Some(self.state.model.clone());
        let settings = match crate::config::read_settings(&active_config.paths) {
            Ok(settings) => settings,
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
                return;
            }
        };
        let refreshed_auth =
            match crate::compaction::refresh_active_auth_for_compaction_if_inherited(
                &mut active_config,
                &settings,
                &self.state.auth_state,
            ) {
                Ok(auth_state) => auth_state,
                Err(error) => {
                    let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
                    return;
                }
            };
        if let Some(auth_state) = refreshed_auth {
            self.state.auth_state = auth_state;
        }
        if let Some(config) = &mut self.state.config {
            config.auth = active_config.auth.clone();
            config.model = active_config.model.clone();
        }
        self.config.auth = active_config.auth.clone();
        self.config.model = active_config.model.clone();
        ui_state.provider_ready = self.state.auth_state.is_ready();
        ui_state.status = "compacting session…".to_string();
        self.active_run = true;
        let cwd = self.state.cwd.clone();
        let sender = self.events.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let outcome = Arc::new(WorkerOutcomeState::default());
        let worker_cancel = Arc::clone(&cancel);
        let worker_outcome = Arc::clone(&outcome);
        let handle = thread::spawn(move || {
            if worker_cancel.load(Ordering::SeqCst) {
                send_completion(
                    &sender,
                    &worker_outcome,
                    Some(WorkerFinalEvent::CompactionFinished {
                        result: Err("compaction canceled; no checkpoint was written".to_string()),
                    }),
                );
                return;
            }
            let result = crate::compaction::compact_session(crate::compaction::CompactSessionJob {
                active_config,
                settings,
                session: session.clone(),
                cwd: cwd.clone(),
                cancellation: crate::agent::cancellation::AgentCancellation::new(worker_cancel),
                custom_instructions,
            })
            .map_err(|error| error.to_string());
            if let Err(error) = &result {
                let _ = record_session_event(
                    Some(&session),
                    &cwd,
                    SessionEventKind::Diagnostic,
                    serde_json::json!({"level":"error", "message": error}),
                );
            }
            send_completion(
                &sender,
                &worker_outcome,
                Some(WorkerFinalEvent::CompactionFinished { result }),
            );
        });
        self.worker = Some(WorkerState {
            handle,
            cancel,
            login_manual: None,
            outcome,
            outcome_reconciled: false,
            steering: crate::agent::steering::AgentSteering::new(),
            accepts_steering: false,
        });
    }

    pub(crate) fn open_login_picker(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        let mut auth_error = None;
        let entries = crate::login::providers()
            .into_iter()
            .map(|provider| {
                let status = if provider.id == crate::login::CUSTOM_PROVIDER_LOGIN_ID {
                    "configure with prompts".to_string()
                } else {
                    match crate::login::provider_status(&self.config.paths, provider.id) {
                        Ok(status) => status.label().to_string(),
                        Err(error) => {
                            auth_error.get_or_insert_with(|| error.to_string());
                            "auth store error".to_string()
                        }
                    }
                };
                state::LoginProviderEntry {
                    id: provider.id.to_string(),
                    label: provider.label.to_string(),
                    description: provider.description.to_string(),
                    status,
                }
            })
            .collect();
        ui_state.open_login_picker(
            entries,
            None,
            auth_picker_visible_rows(terminal_area, false),
        );
        ui_state.status = auth_error
            .map(|error| format!("login auth store error: {error}"))
            .unwrap_or_else(|| "select login provider".to_string());
    }

    pub(crate) fn open_logout_picker(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        let entries_result: anyhow::Result<Vec<_>> = crate::login::providers()
            .into_iter()
            .map(|provider| {
                Ok(state::LoginProviderEntry {
                    id: provider.id.to_string(),
                    label: provider.label.to_string(),
                    description: provider.description.to_string(),
                    status: crate::login::logout_provider_status(&self.config.paths, provider.id)?
                        .label()
                        .to_string(),
                })
            })
            .collect();
        match entries_result {
            Ok(mut entries) => {
                if let Ok(settings) = crate::config::read_settings(&self.config.paths) {
                    entries.extend(settings.custom_providers.into_iter().map(|(id, provider)| {
                        state::LoginProviderEntry {
                            id,
                            label: provider.label,
                            description: "custom provider metadata".to_string(),
                            status: "configured".to_string(),
                        }
                    }));
                }
                ui_state.open_logout_picker(
                    entries,
                    None,
                    auth_picker_visible_rows(terminal_area, false),
                );
                ui_state.status = "select logout provider".to_string();
            }
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
            }
        }
    }

    pub(crate) fn logout_provider(
        &mut self,
        provider_id: &str,
        ui_state: &mut state::MissionControlState,
    ) {
        if self.active_run || self.worker.is_some() {
            let _ = send_critical(
                &self.events,
                TuiEvent::Error("cannot logout while a prompt is running".to_string()),
            );
            return;
        }
        if let Ok(settings) = crate::config::read_settings(&self.config.paths)
            && let Some(provider) = settings.custom_providers.get(provider_id)
        {
            ui_state.open_logout_confirmation(provider_id.to_string(), provider.label.clone());
            ui_state.status = format!("confirm removal for custom provider {provider_id}");
            return;
        }
        let provider = match crate::login::validate_logout_provider(provider_id) {
            Ok(provider) => provider,
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
                return;
            }
        };
        match crate::login::logout_provider_status(&self.config.paths, provider.id) {
            Ok(crate::login::LogoutProviderStatus::Missing) => {
                ui_state.status = format!(
                    "{} ({}) is not configured; credentials unchanged",
                    provider.label, provider.id
                );
            }
            Ok(_) => {
                ui_state
                    .open_logout_confirmation(provider.id.to_string(), provider.label.to_string());
                ui_state.status =
                    format!("confirm logout for {} ({})", provider.label, provider.id);
            }
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
            }
        }
    }

    pub(crate) fn remove_logout_provider(
        &mut self,
        provider_id: &str,
        ui_state: &mut state::MissionControlState,
    ) {
        match crate::commands::runtime::remove_logout_target(&self.config.paths, provider_id) {
            Ok(removal) => {
                if removal.removed() {
                    crate::commands::runtime::clear_runtime_auth_for_provider(
                        &mut self.state,
                        removal.provider_id(),
                    );
                    if let Some(config) = &mut self.state.config {
                        crate::commands::runtime::sync_effective_config_after_logout(
                            config, &removal,
                        );
                    }
                    crate::commands::runtime::sync_effective_config_after_logout(
                        &mut self.config,
                        &removal,
                    );
                    ui_state.provider_ready = self.state.auth_state.is_ready();
                }
                ui_state.status = removal.message();
            }
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
            }
        }
    }

    pub(crate) fn start_login(
        &mut self,
        provider_id: &str,
        ui_state: &mut state::MissionControlState,
    ) {
        if provider_id == crate::login::CUSTOM_PROVIDER_LOGIN_ID || provider_id == "custom" {
            if self.active_run || self.worker.is_some() {
                let _ = send_critical(
                    &self.events,
                    TuiEvent::Error("cannot start login while a prompt is running".to_string()),
                );
                return;
            }
            ui_state.start_custom_provider_setup();
            ui_state.status = "custom provider setup: enter provider label".to_string();
            return;
        }
        if provider_id != crate::providers::OPENAI_CODEX_PROVIDER {
            let message = format!(
                "unsupported login provider '{provider_id}'; supported providers: openai-codex, custom-provider"
            );
            let _ = send_critical(&self.events, TuiEvent::Error(message));
            return;
        }
        if self.active_run || self.worker.is_some() {
            let _ = send_critical(
                &self.events,
                TuiEvent::Error("cannot start login while a prompt is running".to_string()),
            );
            return;
        }
        ui_state.status = "starting OpenAI Codex login…".to_string();
        ui_state.start_active_login(provider_id.to_string());
        let paths = self.config.paths.clone();
        let sender = self.events.clone();
        self.active_run = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let outcome = Arc::new(WorkerOutcomeState::default());
        let worker_cancel = Arc::clone(&cancel);
        let worker_outcome = Arc::clone(&outcome);
        let (manual_tx, manual_rx) = mpsc::channel();
        let progress_sender = sender.clone();
        let handle = thread::spawn(move || {
            if worker_cancel.load(Ordering::SeqCst) {
                send_completion(&sender, &worker_outcome, None);
                return;
            }
            let result = crate::login::login_openai_codex_with_controls(
                &paths,
                Arc::clone(&worker_cancel),
                Some(manual_rx),
                move |instructions| {
                    let _ =
                        send_critical(&progress_sender, TuiEvent::LoginInstructions(instructions));
                },
            )
            .map(|result| result.message);
            let event = WorkerFinalEvent::LoginFinished {
                provider_id: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
                result: result.map_err(|error| error.to_string()),
            };
            send_completion(&sender, &worker_outcome, Some(event));
        });
        self.worker = Some(WorkerState {
            handle,
            cancel,
            login_manual: Some(manual_tx),
            outcome,
            outcome_reconciled: false,
            steering: crate::agent::steering::AgentSteering::new(),
            accepts_steering: false,
        });
    }

    pub(crate) fn submit_custom_provider_setup_step(
        &mut self,
        ui_state: &mut state::MissionControlState,
    ) {
        let Some(setup) = ui_state.modals.custom_provider_setup.clone() else {
            ui_state.status = "no custom provider setup is active".to_string();
            return;
        };
        match setup.step {
            state::CustomProviderSetupStep::Label => {
                match crate::config::derive_custom_provider_id(&setup.label) {
                    Ok(provider_id) => {
                        if let Some(active) = &mut ui_state.modals.custom_provider_setup {
                            active.provider_id = Some(provider_id.clone());
                            active.step = state::CustomProviderSetupStep::BaseUrl;
                            active.error = None;
                        }
                        ui_state.status =
                            format!("custom provider id will be '{provider_id}'; enter base URL");
                    }
                    Err(error) => {
                        ui_state.set_custom_provider_setup_error(error.to_string());
                        ui_state.status = error.to_string();
                    }
                }
            }
            state::CustomProviderSetupStep::BaseUrl => {
                match crate::config::normalize_custom_provider_base_url(&setup.base_url) {
                    Ok(base_url) => {
                        if let Some(active) = &mut ui_state.modals.custom_provider_setup {
                            active.base_url = base_url;
                            active.step = state::CustomProviderSetupStep::ApiKeyEnvVar;
                            active.error = None;
                        }
                        ui_state.status =
                            "enter API key env var, or leave blank for no auth".to_string();
                    }
                    Err(error) => {
                        ui_state.set_custom_provider_setup_error(error.to_string());
                        ui_state.status = error.to_string();
                    }
                }
            }
            state::CustomProviderSetupStep::ApiKeyEnvVar => {
                let provider_id = match setup
                    .provider_id
                    .or_else(|| crate::config::derive_custom_provider_id(&setup.label).ok())
                {
                    Some(provider_id) => provider_id,
                    None => {
                        ui_state.set_custom_provider_setup_error(
                            "provider label does not derive a valid id".to_string(),
                        );
                        return;
                    }
                };
                let api_key_env_var =
                    match crate::config::validate_optional_env_var_name(&setup.api_key_env_var) {
                        Ok(value) => value,
                        Err(error) => {
                            ui_state.set_custom_provider_setup_error(error.to_string());
                            ui_state.status = error.to_string();
                            return;
                        }
                    };
                if let Ok(settings) = crate::config::read_settings(&self.config.paths)
                    && let Some(existing) = settings.custom_providers.get(&provider_id)
                {
                    ui_state.open_custom_provider_replacement_confirmation(
                        provider_id.clone(),
                        existing.label.clone(),
                        setup.label.trim().to_string(),
                        setup.base_url,
                        api_key_env_var,
                    );
                    ui_state.status = format!(
                        "custom provider '{provider_id}' already exists; press [Enter] to replace or [Esc] to cancel"
                    );
                    return;
                }
                self.configure_custom_provider_from_parts(
                    &provider_id,
                    &setup.label,
                    &setup.base_url,
                    setup.api_key_env_var.as_str(),
                    ui_state,
                );
            }
        }
    }

    pub(crate) fn submit_login_fallback(
        &mut self,
        input: String,
        ui_state: &mut state::MissionControlState,
    ) {
        let Some(worker) = &self.worker else {
            ui_state.clear_active_login();
            ui_state.status = "no active login to receive fallback input".to_string();
            return;
        };
        if let Some(sender) = &worker.login_manual {
            if sender.send(input).is_ok() {
                ui_state.status = "manual OAuth redirect submitted; exchanging token…".to_string();
            } else {
                ui_state.status = "login worker is no longer accepting fallback input".to_string();
            }
        } else {
            ui_state.status = "active worker is not a login flow".to_string();
        }
    }

    pub(crate) fn confirm_custom_provider_replacement(
        &mut self,
        ui_state: &mut state::MissionControlState,
    ) {
        let Some(confirmation) = ui_state
            .modals
            .custom_provider_replacement_confirmation
            .clone()
        else {
            ui_state.status = "no custom provider replacement pending".to_string();
            return;
        };
        self.configure_custom_provider_from_parts(
            &confirmation.provider_id,
            &confirmation.label,
            &confirmation.base_url,
            confirmation.api_key_env_var.as_deref().unwrap_or(""),
            ui_state,
        );
    }

    pub(crate) fn configure_custom_provider_from_parts(
        &mut self,
        provider_id: &str,
        label: &str,
        base_url: &str,
        api_key_env_var: &str,
        ui_state: &mut state::MissionControlState,
    ) {
        match crate::login::configure_custom_provider(
            &self.config.paths,
            provider_id,
            label,
            base_url,
            api_key_env_var,
        ) {
            Ok(result) => {
                if let Ok(settings) = crate::config::read_settings(&self.config.paths) {
                    self.config.custom_providers = settings.custom_providers.clone();
                    if let Some(config) = &mut self.state.config {
                        config.custom_providers = settings.custom_providers;
                    }
                }
                ui_state.clear_active_login();
                ui_state.clear_custom_provider_setup();
                ui_state.close_custom_provider_replacement_confirmation();
                ui_state.status = result.message;
            }
            Err(error) => {
                ui_state.status = error.to_string();
            }
        }
    }

    pub(crate) fn select_model(
        &mut self,
        model_id: &str,
        ui_state: &mut state::MissionControlState,
    ) {
        match crate::commands::runtime::switch_model_selection(
            &self.config.paths,
            &self.state.auth_state,
            model_id,
        ) {
            Ok(selection) => {
                let provider = selection.provider;
                let model = selection.model;
                let notice = selection.notice;
                self.state.model = model.clone();
                if let Ok(refreshed) = crate::config::load_effective_provider_selection(
                    &self.config.paths,
                    &provider,
                    &model,
                ) {
                    self.state.auth_state = refreshed.auth_state();
                    self.state.config = Some(refreshed.clone());
                    self.config.provider = refreshed.provider.clone();
                    self.config.model = refreshed.model.clone();
                    self.config.auth = refreshed.auth.clone();
                    self.config.api_key = refreshed.api_key.clone();
                    self.config.custom_providers = refreshed.custom_providers.clone();
                    self.config.thinking_level = refreshed.thinking_level;
                }
                ui_state.provider = provider.clone();
                ui_state.provider_ready = self.state.auth_state.is_ready();
                ui_state.model = model.clone();
                ui_state.thinking_levels =
                    cached_thinking_levels_for_model(&self.config.paths, &provider, &model);
                ui_state.refresh_thinking_levels(
                    self.config.thinking_level,
                    ui_state.thinking_levels.clone(),
                );
                let context_window = crate::config::load_context_budget(&self.config)
                    .map(|budget| budget.max_tokens)
                    .unwrap_or_else(|_| crate::context::ContextBudget::default().max_tokens);
                ui_state.update_context_window(context_window);
                ui_state.status = format!("model switched to {provider}/{model}");
                if let Some(notice) = notice {
                    ui_state.status.push_str(&format!(" ({notice})"));
                }
            }
            Err(error) => {
                let message = error.to_string();
                let _ = record_session_event(
                    self.state.current_session.as_ref(),
                    &self.state.cwd,
                    SessionEventKind::Diagnostic,
                    serde_json::json!({"level":"error", "message": message}),
                );
                let _ = send_critical(&self.events, TuiEvent::Error(message));
            }
        }
    }

    pub(crate) fn open_model_picker(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        ui_state.status = "loading model catalogs…".to_string();
        self.model_catalog_loading = true;
        self.next_model_catalog_request_id += 1;
        let request_id = self.next_model_catalog_request_id;
        ui_state.pending_model_catalog_request_id = Some(request_id);
        let paths = self.config.paths.clone();
        let sender = self.events.clone();
        // fire-and-forget: model catalog load is short-lived; completion returns through TUI channel with request id.
        thread::spawn(move || {
            let agg = crate::model_catalog::load_aggregated_catalog(
                &paths,
                crate::model_catalog::CachePreference::AllowStale,
            );
            let notice = if agg.notices.is_empty() {
                None
            } else {
                Some(agg.notices.join("; "))
            };
            let visible_rows = model_picker_visible_rows(terminal_area, notice.is_some());
            let result = Ok(crate::model_catalog::CatalogForUi {
                entries: agg.entries,
                stale: agg.stale,
                notice,
            });
            let _ = send_critical(
                &sender,
                TuiEvent::ModelCatalog {
                    request_id,
                    result,
                    visible_rows,
                },
            );
        });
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
    fn paste_burst_enter_release_is_not_newline() {
        let now = Instant::now();
        let state = state_with_last_key(now);
        let key = crossterm::event::KeyEvent::new_with_kind(
            crossterm::event::KeyCode::Enter,
            crossterm::event::KeyModifiers::NONE,
            crossterm::event::KeyEventKind::Release,
        );

        assert!(!should_treat_enter_as_paste_newline(
            &state,
            &key,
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
    fn paste_burst_enter_with_active_modal_is_not_newline() {
        let now = Instant::now();
        let mut state = state_with_last_key(now);
        state.open_system_prompt_modal("system prompt".to_string());

        assert!(!should_treat_enter_as_paste_newline(
            &state,
            &enter_key(),
            now,
            PASTE_BURST_THRESHOLD_MS
        ));
    }

    #[test]
    fn paste_burst_shift_enter_is_not_newline() {
        let now = Instant::now();
        let state = state_with_last_key(now);
        let key = crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Enter,
            crossterm::event::KeyModifiers::SHIFT,
        );

        assert!(!should_treat_enter_as_paste_newline(
            &state,
            &key,
            now,
            PASTE_BURST_THRESHOLD_MS
        ));
    }

    #[test]
    fn paste_burst_enter_outside_prompt_focus_is_not_newline() {
        let now = Instant::now();
        let state = state::MissionControlState {
            focus_pane: state::TuiFocusPane::Transcript,
            last_key_event_at: Some(now - Duration::from_millis(1)),
            ..Default::default()
        };

        assert!(!should_treat_enter_as_paste_newline(
            &state,
            &enter_key(),
            now,
            PASTE_BURST_THRESHOLD_MS
        ));
    }
}
