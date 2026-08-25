use super::super::*;
use super::MissionControlApp;
use crate::agent::{cancellation::is_run_canceled, steering::SteeringRejected};

fn send_fast_mode_persisted(
    sender: &Sender<TuiEvent>,
    shutdown: &AtomicBool,
    request_id: u64,
    enabled: bool,
    persistence_result: &Result<(), String>,
) -> super::FastModePersistenceDelivery {
    let mut event = Some(TuiEvent::FastModePersisted {
        request_id,
        enabled,
        result: persistence_result.clone(),
    });
    loop {
        if shutdown.load(Ordering::SeqCst) {
            return super::FastModePersistenceDelivery::Shutdown;
        }
        let Some(next) = event.take() else {
            return super::FastModePersistenceDelivery::Delivered;
        };
        match sender.send_timeout(next, CRITICAL_EVENT_TIMEOUT) {
            Ok(()) => return super::FastModePersistenceDelivery::Delivered,
            Err(crossbeam_channel::SendTimeoutError::Disconnected(_)) => {
                return super::FastModePersistenceDelivery::ReceiverDisconnected;
            }
            Err(crossbeam_channel::SendTimeoutError::Timeout(next)) => event = Some(next),
        }
    }
}

impl MissionControlApp {
    fn handle_fast_mode_command(
        &mut self,
        command: crate::commands::FastModeCommand,
        ui_state: &mut state::MissionControlState,
    ) {
        self.reap_fast_mode_persistence_workers(ui_state);
        let target = match command {
            crate::commands::FastModeCommand::Status => {
                ui_state.status = if self.retained_fast_mode_persistence_failure.is_some() {
                    super::FAST_MODE_PERSISTENCE_RETRY_BLOCKED_STATUS.to_string()
                } else {
                    crate::commands::runtime::fast_mode_status(
                        ui_state.fast_mode_enabled,
                        &ui_state.provider,
                        &ui_state.model,
                        ui_state.fast_mode_effective,
                    )
                };
                return;
            }
            crate::commands::FastModeCommand::Toggle => !self.settings.openai_codex.fast_mode,
            crate::commands::FastModeCommand::On => true,
            crate::commands::FastModeCommand::Off => false,
        };
        if self.pending_fast_mode.is_some() {
            ui_state.status = "fast mode persistence already in progress".to_string();
            return;
        }
        if self.retained_fast_mode_persistence_failure.is_some() {
            ui_state.status = super::FAST_MODE_PERSISTENCE_RETRY_BLOCKED_STATUS.to_string();
            return;
        }

        self.next_fast_mode_request_id = self.next_fast_mode_request_id.saturating_add(1);
        let request_id = self.next_fast_mode_request_id;
        self.pending_fast_mode = Some(super::PendingFastModePersistence {
            request_id,
            enabled: target,
        });
        ui_state.status = "saving fast mode setting…".to_string();

        let paths = self.config.paths.clone();
        let sender = self.events.clone();
        let shutdown = Arc::clone(&self.fast_mode_persistence_shutdown);
        #[cfg(test)]
        let test_injection = self.fast_mode_persistence_test_injection.take();
        let handle = thread::Builder::new()
            .name("magi-fast-mode-persistence".to_string())
            .spawn(move || {
                let persistence_result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
                    #[cfg(test)]
                    if let Some(injection) = test_injection {
                        return match injection {
                            super::FastModePersistenceTestInjection::PersistenceError(error) => {
                                Err(error)
                            }
                            super::FastModePersistenceTestInjection::Panic => {
                                panic!("injected fast mode persistence panic")
                            }
                        };
                    }
                    crate::config::set_fast_mode(&paths, target)
                        .map(|_| ())
                        .map_err(|error| error.to_string())
                }))
                .unwrap_or_else(|_| Err("fast mode persistence worker panicked".to_string()));
                let delivery = send_fast_mode_persisted(
                    &sender,
                    &shutdown,
                    request_id,
                    target,
                    &persistence_result,
                );
                super::FastModePersistenceWorkerResult {
                    persistence_result,
                    delivery,
                }
            });
        match handle {
            Ok(handle) => self
                .fast_mode_persistence_workers
                .push(super::FastModePersistenceWorker { request_id, handle }),
            Err(error) => {
                self.pending_fast_mode = None;
                ui_state.status = format!(
                    "failed to save fast mode: could not start persistence worker: {error}"
                );
            }
        }
    }

    fn restore_prompt_input(ui_state: &mut state::MissionControlState, prompt: String) {
        let cursor = ui_state
            .prompt_submit_cursor
            .take()
            .filter(|cursor| *cursor <= prompt.len() && prompt.is_char_boundary(*cursor))
            .unwrap_or(prompt.len());
        let scroll = ui_state.prompt_submit_scroll.take().unwrap_or(0);
        let target_column = ui_state.prompt_submit_target_column.take();
        ui_state.input = prompt;
        ui_state.prompt_cursor = cursor;
        ui_state.set_scroll_offset(&ui_state.scroll_views.prompt, scroll);
        ui_state.prompt_target_column = target_column;
        ui_state.focus_prompt();
    }
    fn queue_startup_prompt(
        &mut self,
        prompt: String,
        ui_state: &mut state::MissionControlState,
    ) -> bool {
        self.initialize_startup_prompt_queue(true);
        self.initial_prompt_flush_ack = None;
        if let Some(pending) = self.pending_startup_prompt.as_mut() {
            if pending.initial_candidate && pending.prompt == prompt {
                pending.initial_candidate = false;
                pending.painted = false;
                self.pending_initial_prompt = None;
                ui_state.clear_prompt_input();
                ui_state.focus_prompt();
                ui_state.startup_prompt_queued = true;
                ui_state.status = "Prompt queued — waiting for startup".to_string();
                return false;
            }
            if pending.initial_candidate {
                self.cancel_initial_startup_prompt();
            } else {
                Self::restore_prompt_input(ui_state, prompt);
                ui_state.startup_prompt_queued = true;
                ui_state.status = "startup prompt already queued".to_string();
                return false;
            }
        }

        self.pending_startup_prompt = Some(super::PendingStartupPrompt {
            prompt,
            painted: false,
            initial_candidate: false,
        });
        self.pending_initial_prompt = None;
        ui_state.clear_prompt_input();
        ui_state.focus_prompt();
        ui_state.startup_prompt_queued = true;
        ui_state.status = "Prompt queued — waiting for startup".to_string();
        false
    }

    pub(crate) fn submit(
        &mut self,
        prompt: String,
        ui_state: &mut state::MissionControlState,
        _receiver: &Receiver<TuiEvent>,
        terminal_area: ratatui::layout::Rect,
    ) -> bool {
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.handle.is_finished())
        {
            let _ = self.finish_worker_if_ready(ui_state);
            if self.worker.is_some() {
                Self::restore_prompt_input(ui_state, prompt);
                ui_state.status = "previous prompt worker still shutting down".to_string();
                return false;
            }
        }

        let command = tui_submit_command(&prompt, &self.commands);
        if self.pending_fast_mode.is_some()
            && !matches!(
                &command,
                TuiSubmitCommand::Fast(crate::commands::FastModeCommand::Status)
                    | TuiSubmitCommand::FastUsage
                    | TuiSubmitCommand::Help
                    | TuiSubmitCommand::Quit
            )
        {
            Self::restore_prompt_input(ui_state, prompt.clone());
            ui_state.status = if matches!(&command, TuiSubmitCommand::Fast(_)) {
                "fast mode persistence already in progress".to_string()
            } else {
                "fast mode persistence pending; action blocked".to_string()
            };
            return false;
        }
        if self.worker.is_some() && !self.active_run {
            Self::restore_prompt_input(ui_state, prompt);
            ui_state.status = "previous prompt worker still shutting down".to_string();
            return false;
        }
        self.initialize_startup_prompt_queue(true);
        // Once a normal prompt is queued, later Enter events must remain a
        // draft and cannot replace it. The readiness path sets the launch
        // marker only for its immutable queued-prompt submission.
        let normal_prompt = matches!(command, TuiSubmitCommand::None) && !prompt.trim().is_empty();
        if normal_prompt
            && !self.startup_prompt_launch_in_progress
            && self
                .pending_startup_prompt
                .as_ref()
                .is_some_and(|pending| !pending.initial_candidate)
        {
            Self::restore_prompt_input(ui_state, prompt);
            ui_state.startup_prompt_queued = true;
            ui_state.status = "startup prompt already queued".to_string();
            return false;
        }
        if self.pending_session_switch.is_some()
            && matches!(
                command,
                TuiSubmitCommand::None | TuiSubmitCommand::New | TuiSubmitCommand::PruneSessions(_)
            )
        {
            Self::restore_prompt_input(ui_state, prompt);
            ui_state.status = "session switch loading; action blocked".to_string();
            return false;
        }
        if self.startup_readiness != StartupReadiness::Ready {
            self.initial_prompt_flush_ack = None;
            if self.startup_readiness == StartupReadiness::Failed {
                self.clear_pending_startup_prompt();
                Self::restore_prompt_input(ui_state, prompt);
                ui_state.startup_prompt_queued = false;
                ui_state.status = self
                    .startup_failure
                    .clone()
                    .unwrap_or_else(|| "Mission Control startup failed".to_string());
                return false;
            }
            match &command {
                TuiSubmitCommand::Help => {
                    self.cancel_initial_startup_prompt();
                    self.sync_startup_prompt_signal(ui_state);
                }
                TuiSubmitCommand::Quit => {
                    self.clear_pending_startup_prompt();
                    ui_state.startup_prompt_queued = false;
                }
                TuiSubmitCommand::None if prompt.trim().is_empty() => {
                    if self.pending_startup_prompt.is_some() {
                        Self::restore_prompt_input(ui_state, prompt);
                        ui_state.status = "startup prompt already queued".to_string();
                    }
                    return false;
                }
                TuiSubmitCommand::None => return self.queue_startup_prompt(prompt, ui_state),
                _ => {
                    self.cancel_initial_startup_prompt();
                    Self::restore_prompt_input(ui_state, prompt);
                    self.sync_startup_prompt_signal(ui_state);
                    ui_state.status =
                        "startup policy still loading; prompt execution disabled".to_string();
                    return false;
                }
            }
        }

        if command.requires_idle() && (self.active_run || self.worker.is_some()) {
            if let Some(message) = command.active_run_error() {
                let _ = send_critical(&self.events, TuiEvent::Error(message.to_string()));
            }
            return false;
        }
        match command {
            TuiSubmitCommand::Fast(command) => {
                self.handle_fast_mode_command(command, ui_state);
                return false;
            }
            TuiSubmitCommand::FastUsage => {
                ui_state.status = crate::commands::FAST_MODE_USAGE.to_string();
                return false;
            }
            TuiSubmitCommand::Help => {
                ui_state.show_help = true;
                ui_state.set_scroll_offset(&ui_state.scroll_views.help, 0);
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
                self.select_model_from_text(model_id, ui_state);
                return false;
            }
            TuiSubmitCommand::Model(None) => {
                self.open_model_picker(ui_state, terminal_area);
                return false;
            }
            TuiSubmitCommand::Models(Some(_)) => {
                ui_state.status = "usage: /models".to_string();
                return false;
            }
            TuiSubmitCommand::Models(None) => {
                self.open_models_modal(ui_state, terminal_area);
                return false;
            }
            TuiSubmitCommand::Usage(Some(_)) => {
                ui_state.status = "usage: /usage".to_string();
                return false;
            }
            TuiSubmitCommand::Usage(None) => {
                self.open_usage_modal(ui_state);
                return false;
            }
            TuiSubmitCommand::Mcp(Some(_)) => {
                ui_state.status = "usage: /mcp".to_string();
                return false;
            }
            TuiSubmitCommand::Mcp(None) => {
                self.open_mcp_modal(ui_state, terminal_area);
                return false;
            }
            TuiSubmitCommand::Tools(Some(_)) => {
                ui_state.status = "usage: /tools".to_string();
                return false;
            }
            TuiSubmitCommand::Tools(None) => {
                self.open_tools_modal(ui_state, terminal_area);
                return false;
            }
            TuiSubmitCommand::Subagents(Some(_)) => {
                ui_state.status = "usage: /subagents".to_string();
                return false;
            }
            TuiSubmitCommand::Subagents(None) => {
                self.open_subagents_modal(ui_state, terminal_area);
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
                let disabled_tools = self
                    .disabled_tools
                    .lock()
                    .map(|disabled| disabled.clone())
                    .unwrap_or_else(|_| {
                        crate::tools::MVP_TOOL_CAPABILITIES
                            .iter()
                            .map(|tool| tool.canonical_name().to_string())
                            .collect()
                    });
                let disabled_subagent_profiles = self
                    .disabled_subagent_profiles
                    .lock()
                    .map(|disabled| disabled.clone());
                let subagents_section = match disabled_subagent_profiles {
                    Ok(disabled_subagent_profiles) => {
                        let discovery = crate::subagents::profiles::filter_enabled_profiles(
                            &self.subagent_profile_discovery,
                            &disabled_subagent_profiles,
                        );
                        if disabled_tools.contains(crate::tools::contract::tool_name::SUBAGENTS) {
                            Ok(None)
                        } else {
                            crate::subagents::profiles::render_subagent_profiles_prompt(
                                Some(&run_config.paths.prompts),
                                &discovery,
                            )
                        }
                    }
                    Err(_) => Err(anyhow::anyhow!("disabled subagent profiles lock poisoned")),
                };
                let agent = subagents_section.and_then(|subagents_section| {
                    crate::agent::AgentSession::new_with_prompt_dir_and_subagents_and_disabled(
                        run_config
                            .model
                            .clone()
                            .unwrap_or_else(|| crate::providers::DEFAULT_CODEX_MODEL.to_string()),
                        Some(&run_config.paths.prompts),
                        &self.instructions,
                        &self.skills,
                        subagents_section.as_deref(),
                        &disabled_tools,
                    )
                });
                match agent {
                    Ok(agent) => {
                        let agent = append_primary_agent_to_main_prompt(
                            agent,
                            ui_state.selected_primary_agent_profile().as_ref(),
                        );
                        let prompt = agent.system_prompt();
                        let provider_id = run_config.provider_id();
                        let model = run_config.model.as_deref().unwrap_or_else(|| {
                            crate::providers::default_model_for_provider(provider_id)
                        });
                        let count = crate::context::project_text_tokens(provider_id, model, prompt);
                        let max_tokens = crate::config::load_context_budget(&run_config)
                            .unwrap_or_default()
                            .max_tokens;
                        let percent = count.tokens * 100 / max_tokens.max(1);
                        ui_state.open_system_prompt_modal(format!(
                            "~{} tokens / {} max ({}%)\n\n{}",
                            count.tokens, max_tokens, percent, prompt
                        ));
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
                match execute_new_session_command(&mut self.state, ui_state) {
                    Ok(status) => {
                        self.session_generation = self.session_generation.saturating_add(1);
                        ui_state.status = status;
                    }
                    Err(error) => {
                        let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
                    }
                }
                return false;
            }
            TuiSubmitCommand::PruneSessions(arg) => {
                match execute_prune_sessions_command(&mut self.state, ui_state, arg) {
                    Ok(status) => {
                        ui_state.status = status;
                        self.request_selected_session_preview(ui_state);
                    }
                    Err(error) => ui_state.status = error.to_string(),
                }
                return false;
            }
            TuiSubmitCommand::Changes => {
                let store = crate::checkpoints::CheckpointStore::from_paths(&self.config.paths);
                if let Some(session_id) = self.state.active_session_id() {
                    let text = crate::shell::format_changes_for_tui(&store.changes(session_id));
                    ui_state.open_rewind_modal(text, None, true);
                    ui_state.status = "showing rewindable changes".to_string();
                } else {
                    ui_state.status = "/changes requires an active persisted session".to_string();
                }
                return false;
            }
            TuiSubmitCommand::Rewind(arg) => {
                let store = crate::checkpoints::CheckpointStore::from_paths(&self.config.paths);
                let Some(session_id) = self.state.active_session_id() else {
                    ui_state.status = "/rewind requires an active persisted session".to_string();
                    return false;
                };
                match crate::checkpoints::parse_rewind_target(arg) {
                    Ok(crate::checkpoints::ParsedRewindTarget::NeedsSelection) => {
                        let changes = store.changes(session_id);
                        let plans = changes
                            .turns
                            .iter()
                            .filter(|turn| turn.changes.iter().any(|change| change.rewindable))
                            .map(|turn| {
                                store.plan_rewind(session_id, &self.state.cwd, turn.user_turn)
                            })
                            .collect::<Vec<_>>();
                        if plans.is_empty() {
                            ui_state.open_rewind_modal(
                                crate::shell::format_changes_for_tui(&changes),
                                None,
                                true,
                            );
                            ui_state.status = "no rewindable file changes".to_string();
                        } else {
                            ui_state.open_rewind_picker(plans);
                            ui_state.status =
                                "select rewind target; press Enter to apply".to_string();
                        }
                    }
                    Ok(crate::checkpoints::ParsedRewindTarget::Target {
                        target_turn,
                        dry_run,
                    }) => {
                        let plan = store.plan_rewind(session_id, &self.state.cwd, target_turn);
                        ui_state.open_rewind_modal(
                            crate::shell::format_rewind_plan_for_tui(&plan),
                            (!dry_run).then_some(plan),
                            dry_run,
                        );
                        ui_state.status = if dry_run {
                            "showing rewind dry-run".to_string()
                        } else {
                            "previewing rewind; press Enter to apply".to_string()
                        };
                    }
                    Err(error) => {
                        ui_state.status = format!("usage: /rewind [--dry-run] --to <turn>; {error}")
                    }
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
            TuiSubmitCommand::Theme(_) => {
                self.open_theme_picker(ui_state);
                return false;
            }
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
                    ui_state.set_scroll_offset(&ui_state.scroll_views.prompt, 0);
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
                        ui_state.set_scroll_offset(&ui_state.scroll_views.prompt, 0);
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
            Self::restore_prompt_input(ui_state, prompt);
            ui_state.status = "previous prompt worker still shutting down".to_string();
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
        let auth_snapshot = self.state.auth_state.clone();
        let settings = self.settings.clone();
        let session = self.state.current_session.clone();
        let cwd = self.state.cwd.clone();
        let instructions = self.instructions.clone();
        let skills = self.skills.clone();
        let selected_primary_agent = ui_state.selected_primary_agent_profile();
        let disabled_tools = Arc::clone(&self.disabled_tools);
        let disabled_subagent_profiles = Arc::clone(&self.disabled_subagent_profiles);
        let subagent_profile_discovery = self.subagent_profile_discovery.clone();
        let mcp = self.mcp.clone();
        let herdr_reporter = self.state.herdr_reporter.clone();
        #[cfg(test)]
        let worker_start_gate = self.worker_start_gate.clone();

        self.clear_pending_startup_prompt();
        ui_state.startup_prompt_queued = false;
        ui_state.start_running_prompt(prompt.clone());
        ui_state.status = if is_bash_mode {
            "bash-mode: running command…".to_string()
        } else {
            "running prompt…".to_string()
        };
        self.active_run = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let outcome = Arc::new(WorkerOutcomeState::default());
        ui_state.active_worker_id = Some(outcome.worker_id());
        ui_state.last_run_finished_worker_id = None;
        let worker_cancel = Arc::clone(&cancel);
        let worker_outcome = Arc::clone(&outcome);
        let steering = crate::agent::steering::AgentSteering::new();
        self.last_steering_pending_count = 0;
        let worker_steering = steering.clone();
        self.steering = steering.clone();
        let thread_steering = steering.clone();
        let handle = thread::spawn(move || {
            #[cfg(test)]
            if let Some(gate) = worker_start_gate {
                gate.wait();
            }

            let auth_state = if is_bash_mode || worker_cancel.load(Ordering::SeqCst) {
                auth_snapshot
            } else {
                match crate::login::refreshed_auth_state(&run_config.paths, &auth_snapshot) {
                    Ok(auth_state) => auth_state,
                    Err(_) if worker_cancel.load(Ordering::SeqCst) => {
                        crate::agent::report_preflight_cancelled(
                            crate::output::InvocationMode::MissionControl,
                            herdr_reporter.clone(),
                        );
                        send_completion(
                            &sender,
                            &worker_outcome,
                            Some(WorkerFinalEvent::RunCanceled {
                                prompt: prompt.clone(),
                            }),
                        );
                        return;
                    }
                    Err(error) => {
                        let message = codex_refresh_error_message(error);
                        let _ = record_session_event(
                            session.as_ref(),
                            &cwd,
                            SessionEventKind::Diagnostic,
                            serde_json::json!({"level":"error", "message": message}),
                        );
                        crate::agent::report_preflight_blocked(
                            crate::output::InvocationMode::MissionControl,
                            herdr_reporter.clone(),
                        );
                        send_completion(
                            &sender,
                            &worker_outcome,
                            Some(WorkerFinalEvent::Error(message)),
                        );
                        return;
                    }
                }
            };
            if !is_bash_mode {
                if !auth_state.is_ready() && !worker_cancel.load(Ordering::SeqCst) {
                    let message =
                        format!("provider not configured for '{}'", auth_state.provider());
                    let _ = record_session_event(
                        session.as_ref(),
                        &cwd,
                        SessionEventKind::Diagnostic,
                        serde_json::json!({"level":"error", "message": message}),
                    );
                    crate::agent::report_preflight_blocked(
                        crate::output::InvocationMode::MissionControl,
                        herdr_reporter.clone(),
                    );
                    send_completion(
                        &sender,
                        &worker_outcome,
                        Some(WorkerFinalEvent::Error(message)),
                    );
                    return;
                }
                run_config.auth = auth_state.credential().cloned();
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
                        settings: Some(settings.clone()),
                        prompt: &prompt,
                        session: session.as_ref(),
                        cwd: &cwd,
                        output_sink: Some(&mut sink),
                        selected_primary_agent: None,
                        cancellation: Some(Arc::clone(&worker_cancel)),
                        session_title_notifier: None,
                        herdr_reporter: herdr_reporter.clone(),

                        invocation_mode: crate::output::InvocationMode::MissionControl,
                        disabled_tools: Some(Arc::clone(&disabled_tools)),
                        disabled_subagent_profiles: Some(Arc::clone(&disabled_subagent_profiles)),
                        subagent_profile_discovery: Some(subagent_profile_discovery.clone()),
                        mcp: mcp.clone(),
                    },
                )
            } else {
                run_provider_once_streaming_with_steering(
                    &run_config,
                    &instructions,
                    &skills,
                    ProviderRunOptions {
                        settings: Some(settings.clone()),
                        prompt: &prompt,
                        session: session.as_ref(),
                        cwd: &cwd,
                        output_sink: Some(&mut sink),
                        selected_primary_agent,
                        cancellation: Some(Arc::clone(&worker_cancel)),
                        session_title_notifier: Some(title_notifier),
                        herdr_reporter: herdr_reporter.clone(),
                        invocation_mode: crate::output::InvocationMode::MissionControl,
                        disabled_tools: Some(Arc::clone(&disabled_tools)),
                        disabled_subagent_profiles: Some(Arc::clone(&disabled_subagent_profiles)),
                        subagent_profile_discovery: Some(subagent_profile_discovery.clone()),
                        mcp: mcp.clone(),
                    },
                    thread_steering,
                )
            };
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
}
