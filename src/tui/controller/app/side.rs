use super::super::*;
use super::startup::join_provider_worker;
use super::{MissionControlApp, completion_worker::CompletionWorker, display_reducer};
use crate::output::InvocationMode;
use crate::tui::render::TranscriptModal;

type ConversationMcp = Option<Arc<std::sync::Mutex<crate::mcp::manager::McpManager>>>;

struct CreatedSide {
    state: ShellState,
    mcp: ConversationMcp,
    thinking_levels: Vec<crate::thinking::ThinkingLevel>,
}

/// Only conversation-owned fields are exchanged when calling the shared prompt
/// and worker lifecycle code. There is one app, input reader, and terminal loop.
struct ConversationExecution {
    state: ShellState,
    config: EffectiveConfig,
    session_generation: u64,
    session_preferences: Option<crate::sessions::preferences::SessionPreferences>,
    preference_save_worker: Option<CompletionWorker<()>>,
    next_model_selection_request_id: u64,
    pending_model_selection: Option<super::PendingModelSelection>,
    model_selection_workers: Vec<super::ModelSelectionWorker>,
    model_catalog_loading: bool,
    next_model_catalog_request_id: u64,
    pending_model_catalog_consumer: Option<super::PendingModelCatalogConsumer>,
    events: Sender<TuiEvent>,
    receiver: Receiver<TuiEvent>,
    worker: Option<WorkerState>,
    clipboard_paste: super::clipboard_paste::ClipboardPasteRuntime,
    mcp: ConversationMcp,
    active_run: bool,
    steering: crate::agent::steering::AgentSteering,
    last_steering_pending_count: usize,
}

impl ConversationExecution {
    fn with_app<T>(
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
    fn exchange(&mut self, app: &mut MissionControlApp) {
        std::mem::swap(&mut self.state, &mut app.state);
        std::mem::swap(&mut self.config, &mut app.config);
        std::mem::swap(&mut self.session_generation, &mut app.session_generation);
        std::mem::swap(&mut self.session_preferences, &mut app.session_preferences);
        std::mem::swap(
            &mut self.preference_save_worker,
            &mut app.preference_save_worker,
        );
        std::mem::swap(
            &mut self.next_model_selection_request_id,
            &mut app.next_model_selection_request_id,
        );
        std::mem::swap(
            &mut self.pending_model_selection,
            &mut app.pending_model_selection,
        );
        std::mem::swap(
            &mut self.model_selection_workers,
            &mut app.model_selection_workers,
        );
        std::mem::swap(
            &mut self.model_catalog_loading,
            &mut app.model_catalog_loading,
        );
        std::mem::swap(
            &mut self.next_model_catalog_request_id,
            &mut app.next_model_catalog_request_id,
        );
        std::mem::swap(
            &mut self.pending_model_catalog_consumer,
            &mut app.pending_model_catalog_consumer,
        );
        std::mem::swap(&mut self.events, &mut app.events);
        std::mem::swap(&mut self.worker, &mut app.worker);
        std::mem::swap(&mut self.clipboard_paste, &mut app.clipboard_paste);
        std::mem::swap(&mut self.mcp, &mut app.mcp);
        std::mem::swap(&mut self.active_run, &mut app.active_run);
        std::mem::swap(&mut self.steering, &mut app.steering);
        std::mem::swap(
            &mut self.last_steering_pending_count,
            &mut app.last_steering_pending_count,
        );
    }

    fn cancel(&self) {
        for worker in &self.model_selection_workers {
            worker.cancel.store(true, Ordering::SeqCst);
        }
        if let Some(worker) = &self.worker {
            worker.cancel.store(true, Ordering::SeqCst);
            worker.steering.clear();
        }
    }

    fn selection_pending(&self) -> bool {
        self.pending_model_selection.is_some()
            || !self.model_selection_workers.is_empty()
            || self.preference_save_worker.is_some()
            || self.model_catalog_loading
    }
}

#[derive(Default)]
pub(super) struct SideRuntime {
    conversation: Option<ConversationExecution>,
    creation: Option<CompletionWorker<CreatedSide>>,
    creation_cancel: Option<crate::cancellation::AgentCancellationHandle>,
    reset_requested: bool,
    selection: crate::config::SideAgentSettings,
    enabled: bool,
    last_cursor_blink: Option<Instant>,
}

impl SideRuntime {
    pub(super) fn new(selection: crate::config::SideAgentSettings, enabled: bool) -> Self {
        Self {
            selection,
            enabled,
            ..Default::default()
        }
    }
    pub(super) fn set_changes_enabled(&self, enabled: bool) {
        if let Some(side) = &self.conversation {
            side.steering.set_changes_enabled(enabled);
        }
    }
    pub(super) fn is_pending(&self) -> bool {
        self.creation.is_some()
            || self.reset_requested
            || self.conversation.as_ref().is_some_and(|side| {
                side.worker.is_some() || !side.receiver.is_empty() || side.selection_pending()
            })
    }
    pub(super) fn request_shutdown(&self) {
        if let Some(cancel) = &self.creation_cancel {
            cancel.cancel();
        }
        if let Some(side) = &self.conversation {
            side.cancel();
        }
    }

    pub(super) fn cleanup(&mut self) -> Vec<String> {
        self.request_shutdown();
        let mut errors = Vec::new();
        if let Some(side) = &mut self.conversation {
            side.state.bash_jobs.shutdown();
            errors.extend(side.clipboard_paste.cleanup());
        }
        // Drop the event receiver before joining: terminal teardown no longer
        // drains it, so a full preview queue must not hold a worker in delivery.
        let (worker, model_workers, preference_worker) = self
            .conversation
            .take()
            .map(|mut side| {
                (
                    side.worker.take(),
                    std::mem::take(&mut side.model_selection_workers),
                    side.preference_save_worker.take(),
                )
            })
            .unwrap_or_default();
        for worker in model_workers {
            if worker.handle.join().is_err() {
                errors.push("side model selection worker panicked".into());
            }
        }
        if let Some(worker) = preference_worker
            && let Err(error) = worker.join()
        {
            errors.push(format!("side: {error}"));
        }
        if let Some(worker) = worker
            && let Some(error) = join_provider_worker(worker)
        {
            errors.push(format!("side: {error}"));
        }
        if let Some(worker) = self.creation.take() {
            match worker.join_with_timeout(WORKER_EXIT_JOIN_TIMEOUT) {
                Some(Ok(_)) => {}
                Some(Err(error)) => errors.push(format!("side: {error}")),
                None => errors.push("side session creation did not finish before shutdown".into()),
            }
        }
        errors
    }
}

impl MissionControlApp {
    pub(super) fn open_side(&mut self, ui: &mut state::MissionControlState) {
        if !self.side.enabled {
            ui.status = "/side is unavailable with --no-session".into();
            return;
        }
        if self.startup_readiness != StartupReadiness::Ready {
            ui.status = "Wait for startup before opening /side".into();
            return;
        }
        if let Some(modal) = &mut ui.conversation_modal {
            if !modal.visible {
                std::mem::swap(&mut modal.state.images, &mut ui.images);
            }
            modal.visible = true;
            modal.unread = false;
            if self.side.conversation.is_none() && self.side.creation.is_none() {
                self.start_side_creation(ui);
            }
            return;
        }
        let mut side_ui = state::MissionControlState {
            theme: ui.theme,
            color_enabled: ui.color_enabled,
            prompt_visibility: ui.prompt_visibility.clone(),
            hide_allowed_code_mode_decisions: ui.hide_allowed_code_mode_decisions,
            thinking_level: ui.thinking_level,
            status: "Creating side session…".into(),
            ..Default::default()
        };
        side_ui.focus_prompt();
        std::mem::swap(&mut side_ui.images, &mut ui.images);
        ui.conversation_modal = Some(Box::new(TranscriptModal::new(side_ui)));
        self.start_side_creation(ui);
    }

    fn start_side_creation(&mut self, ui: &mut state::MissionControlState) {
        self.start_side_creation_with_cleanup(ui, None, None);
    }

    fn start_side_creation_with_cleanup(
        &mut self,
        ui: &mut state::MissionControlState,
        previous_mcp: ConversationMcp,
        previous_jobs: Option<crate::tools::bash_jobs::BashJobs>,
    ) {
        if self.side.creation.is_some() {
            return;
        }
        let mut config = self
            .state
            .config
            .clone()
            .unwrap_or_else(|| self.config.clone());
        config.model = Some(self.state.model.clone());
        let selection = self.side.selection.clone();
        let cwd = self.state.cwd.clone();
        let mcp_settings = self.settings.mcp_servers.clone();
        let mc_home = self.config.paths.root.clone();
        let (cancellation, cancel) =
            crate::cancellation::AgentCancellation::default().child_token();
        let task = move || -> Result<CreatedSide, String> {
            // Teardown may wait for transport threads. Keep it off the UI thread,
            // and finish before opening replacement connections.
            if let Some(jobs) = previous_jobs {
                jobs.shutdown();
            }
            drop(previous_mcp);
            cancellation.check().map_err(|error| error.to_string())?;
            if let (Some(provider), Some(model)) = (selection.provider, selection.model) {
                config = crate::auth::load_effective_provider_selection(
                    &config.paths,
                    &provider,
                    &model,
                )
                .map_err(|error| error.to_string())?;
            }
            let mcp = (!mcp_settings.is_empty())
                .then(|| {
                    crate::mcp::manager::McpManager::from_settings_strict_cancellable(
                        &mcp_settings,
                        Some(&mc_home),
                        &cancellation,
                    )
                    .map(|manager| Arc::new(std::sync::Mutex::new(manager)))
                })
                .transpose()
                .map_err(|error| error.to_string())?;
            cancellation.check().map_err(|error| error.to_string())?;
            let manager = crate::sessions::SessionManager::new(config.paths.sessions.join("side"));
            let session = manager
                .create()
                .and_then(|session| session.admit_standalone_writer())
                .map_err(|error| error.to_string())?;
            let model = config.model.clone().unwrap_or_default();
            let thinking_levels = cached_thinking_levels_for_model(
                &config.paths,
                config.provider_id(),
                &model,
                crate::thinking::capability_scope_for_provider(
                    &config.custom_providers,
                    config.provider_id(),
                ),
            );
            Ok(CreatedSide {
                state: ShellState::new(manager, Some(session), cwd, model, config.auth_state())
                    .with_config(config),
                mcp,
                thinking_levels,
            })
        };
        match CompletionWorker::spawn("magi-side-session", self.events.clone(), task) {
            Ok(worker) => {
                self.side.creation = Some(worker);
                self.side.creation_cancel = Some(cancel);
            }
            Err(error) => {
                if let Some(modal) = &mut ui.conversation_modal {
                    modal.state.status = error.to_string();
                }
            }
        }
    }

    fn poll_side_creation(&mut self, ui: &mut state::MissionControlState) -> bool {
        let Some(worker) = self.side.creation.as_mut() else {
            return false;
        };
        let result = worker.take_result();
        let changed = result.is_some();
        if let Some(result) = result {
            match result {
                Ok(CreatedSide {
                    state: shell,
                    mcp,
                    thinking_levels,
                }) => {
                    let (events, receiver) = bounded(1024);
                    if let Some(modal) = &mut ui.conversation_modal {
                        modal.state.reset_for_new_session();
                        modal.state.model = shell.model.clone();
                        modal.state.provider = shell.auth_state.provider().to_string();
                        modal.state.provider_ready = shell.auth_state.is_ready();
                        if let Some(config) = &shell.config {
                            modal
                                .state
                                .refresh_thinking_levels(config.thinking_level, thinking_levels);
                        }
                        crate::tui::sessions::commands::apply_footer_context(
                            &mut modal.state,
                            shell.current_session.as_ref(),
                            None,
                            &shell.cwd,
                        );
                        modal.state.refresh_compaction_settings(&self.settings);
                        modal.state.status = "Side ready".into();
                        modal.state.focus_prompt();
                        modal.active = false;
                    }
                    self.side.conversation = Some(ConversationExecution {
                        config: shell
                            .config
                            .clone()
                            .expect("created side has runtime config"),
                        session_generation: 0,
                        session_preferences: None,
                        preference_save_worker: None,
                        next_model_selection_request_id: 0,
                        pending_model_selection: None,
                        model_selection_workers: Vec::new(),
                        model_catalog_loading: false,
                        next_model_catalog_request_id: 0,
                        pending_model_catalog_consumer: None,
                        state: shell,
                        mcp,
                        events,
                        receiver,
                        worker: None,
                        clipboard_paste: Default::default(),
                        active_run: false,
                        steering: crate::agent::steering::AgentSteering::new(),
                        last_steering_pending_count: 0,
                    });
                }
                Err(error) => {
                    if let Some(modal) = &mut ui.conversation_modal {
                        modal.state.status = error;
                    }
                }
            }
        }
        if worker.ready_to_reap()
            && let Some(worker) = self.side.creation.take()
        {
            let _ = worker.join();
            self.side.creation_cancel = None;
        }
        changed
    }

    pub(super) fn poll_side(
        &mut self,
        ui: &mut state::MissionControlState,
        primary_candidates: &[state::AutocompleteCandidate],
    ) -> bool {
        let mut changed = self.poll_side_creation(ui);
        let Some(mut side) = self.side.conversation.take() else {
            if self.side.reset_requested && self.side.creation.is_none() {
                self.side.reset_requested = false;
                self.start_side_creation(ui);
                return true;
            }
            return changed;
        };
        if let Some(modal) = &mut ui.conversation_modal {
            let outcome = drain_tui_events_budgeted_from(
                &side.receiver,
                &mut modal.state,
                UI_DRAIN_BUDGET,
                0,
                Instant::now(),
                Instant::now,
            );
            changed |= outcome.result.changed;
            changed |= side.with_app(self, |app| {
                let preferences = app.reap_preference_save(&mut modal.state);
                let model = app.reap_model_selection_workers(&mut modal.state)
                    | app.handle_model_selection_drain(&mut modal.state, &outcome.result)
                    | app.handle_model_catalog_drain(&mut modal.state, &outcome.result);
                let finished = app.finish_worker_if_ready(&mut modal.state);
                let pasted = app.poll_clipboard_paste(&mut modal.state);
                if pasted {
                    modal
                        .state
                        .recompute_autocomplete(&side_autocomplete_candidates(primary_candidates));
                }
                app.sync_steering_feedback(&mut modal.state)
                    || finished
                    || pasted
                    || preferences
                    || model
            });
            modal.active = side.worker.is_some();
            if modal.visible {
                let last_blink = self.side.last_cursor_blink.get_or_insert_with(Instant::now);
                if prompt_cursor_blink_due(&modal.state, *last_blink) {
                    modal.state.toggle_prompt_cursor();
                    *last_blink = Instant::now();
                    changed = true;
                }
                modal.state.images.borrow_mut().sync_policy(
                    &side.state.cwd,
                    self.settings.tools.view_image.absolute_paths,
                    self.settings.tools.view_image.max_image_bytes,
                    side.state.active_session_id(),
                );
                changed |= modal.state.images.borrow_mut().poll();
                changed |= modal.state.expire_toast(Instant::now());
                let elapsed = modal
                    .state
                    .session_active_time
                    .elapsed(Instant::now())
                    .as_secs();
                changed |= modal.state.displayed_session_active_seconds != elapsed;
                modal.state.displayed_session_active_seconds = elapsed;
            }
            if changed && !modal.visible {
                modal.unread = true;
            }
            changed |= modal.state.tick_activity_motion(Instant::now());
        }
        let reset_ready = self.side.reset_requested
            && self.side.creation.is_none()
            && side.worker.is_none()
            && !side.selection_pending()
            && !side.clipboard_paste.is_running()
            && side.receiver.is_empty();
        if reset_ready {
            // Drop admission and the old channel only after completion has been
            // reconciled and the owned thread joined. No new run can overlap.
            let previous_mcp = side.mcp.take();
            let previous_jobs = Some(side.state.bash_jobs.clone());
            drop(side);
            self.side.reset_requested = false;
            self.start_side_creation_with_cleanup(ui, previous_mcp, previous_jobs);
            true
        } else {
            self.side.conversation = Some(side);
            changed
        }
    }

    fn submit_side(
        &mut self,
        prompt: String,
        modal: &mut TranscriptModal,
        area: ratatui::layout::Rect,
    ) {
        if prompt.trim() == "/reset" {
            modal.state.commit_prompt_submission();
            modal.state.clear_prompt_input();
            self.side.reset_requested = true;
            self.side.request_shutdown();
            modal.state.status = "Resetting side; waiting for cleanup…".into();
            return;
        }
        if self.side.reset_requested || self.side.creation.is_some() {
            modal.state.restore_rejected_prompt(prompt);
            modal.state.status = "Side session is still being prepared".into();
            return;
        }
        let Some(mut side) = self.side.conversation.take() else {
            modal.state.restore_rejected_prompt(prompt);
            modal.state.status = "Side session unavailable; close and retry /side".into();
            return;
        };
        if side.pending_model_selection.is_some() || side.preference_save_worker.is_some() {
            modal.state.restore_rejected_prompt(prompt);
            modal.state.status =
                "Side model/thinking selection is still being saved; please wait".into();
        } else {
            side.with_app(self, |app| {
                match tui_submit_command(&prompt, &app.commands) {
                    TuiSubmitCommand::Model(model) => {
                        modal.state.commit_prompt_submission();
                        if let Some(model) = model {
                            app.select_model_from_text(model, &mut modal.state);
                        } else {
                            app.open_model_picker(&mut modal.state, area);
                        }
                    }
                    _ if prompt.trim_start().starts_with('/') => {
                        modal.state.restore_rejected_prompt(prompt);
                        modal.state.status =
                            "Only /model and /reset are available in the side conversation".into();
                    }
                    _ => {
                        app.submit_conversation_prompt(
                            prompt,
                            &mut modal.state,
                            InvocationMode::Side,
                        );
                    }
                }
            });
        }
        modal.active = side.worker.is_some();
        self.side.conversation = Some(side);
    }

    pub(super) fn handle_side_input(
        &mut self,
        event: TerminalInputEvent,
        ui: &mut state::MissionControlState,
        area: ratatui::layout::Rect,
        clipboard: &mut impl input::clipboard::ClipboardWriter,
        primary_candidates: &[state::AutocompleteCandidate],
    ) {
        let Some(mut modal) = ui.conversation_modal.take() else {
            return;
        };
        let close_click = matches!(&event, TerminalInputEvent::Event(Event::Mouse(mouse))
            if modal.state.top_modal().is_none()
                && modal.state.diff.dialog.is_none()
                && !modal.state.show_help
                && crate::tui::modal_container::close_control_clicked(*mouse, TranscriptModal::close_control_area(area)));
        let area = TranscriptModal::content_area(area);
        use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
        let close = close_click
            || matches!(&event, TerminalInputEvent::Event(Event::Key(key))
            if key.code == KeyCode::Esc && key.kind != KeyEventKind::Release
                && modal.state.top_modal().is_none()
                && !modal.state.autocomplete_visible());
        let cancel = matches!(&event, TerminalInputEvent::Event(Event::Key(key))
            if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::ALT)
                && key.kind != KeyEventKind::Release
                && modal.state.modals.subagent_viewer.is_none());
        if close {
            modal.visible = false;
            modal.unread = false;
        } else if cancel {
            if let Some(mut side) = self.side.conversation.take() {
                side.with_app(self, |app| {
                    app.cancel_running_prompt(&mut modal.state);
                });
                self.side.conversation = Some(side);
            }
        } else {
            let candidates = side_autocomplete_candidates(primary_candidates);
            let command = match event {
                TerminalInputEvent::Event(Event::Key(key)) => {
                    input::classify_key_with_all_viewports(
                        key,
                        &modal.state,
                        viewports::key_viewports(area, &modal.state),
                        &candidates,
                    )
                }
                TerminalInputEvent::Event(Event::Paste(text)) => {
                    input::classify_paste_with_all_viewports(
                        &text,
                        &modal.state,
                        viewports::paste_viewports(area, &modal.state),
                        &candidates,
                    )
                }
                TerminalInputEvent::Event(Event::Mouse(mouse)) => {
                    input::mouse::classify_mouse_input(
                        mouse,
                        area,
                        &modal.state,
                        state::MOUSE_WHEEL_SCROLL_ROWS,
                    )
                }
                event
                @ (TerminalInputEvent::KeyBurst(_) | TerminalInputEvent::KeyBurstTooLarge) => {
                    super::classify_prompt_key_burst_event(event, &modal.state, area, &candidates)
                        .unwrap_or(input::InputCommand::None)
                }
                _ => input::InputCommand::None,
            };
            self.apply_side_input(command, &mut modal, area, &candidates, clipboard);
        }
        if !modal.visible {
            std::mem::swap(&mut modal.state.images, &mut ui.images);
        }
        ui.conversation_modal = Some(modal);
    }

    fn apply_side_input(
        &mut self,
        command: input::InputCommand,
        modal: &mut TranscriptModal,
        area: ratatui::layout::Rect,
        candidates: &[state::AutocompleteCandidate],
        clipboard: &mut impl input::clipboard::ClipboardWriter,
    ) {
        let (action, display) = command.into_parts();
        if matches!(action, input::InputAction::Submit(_))
            && self
                .side
                .conversation
                .as_ref()
                .is_some_and(|side| side.clipboard_paste.is_pending())
        {
            modal.state.status = "clipboard paste is in progress; please wait".into();
            return;
        }
        if matches!(
            action,
            input::InputAction::SubagentPromptKey(..)
                | input::InputAction::SubagentPromptPaste(..)
                | input::InputAction::CancelSelectedSubagent
        ) {
            if let Some(mut side) = self.side.conversation.take() {
                let receiver = side.receiver.clone();
                let mut candidates = candidates.to_vec();
                let mut context = super::actions::ActionContext {
                    receiver: &receiver,
                    autocomplete_candidates: &mut candidates,
                    clipboard,
                    // Child actions carry their own prompt viewport.
                    last_area: ratatui::layout::Rect::default(),
                };
                side.with_app(self, |app| {
                    app.apply_input_action(action, &mut modal.state, &mut context);
                });
                self.side.conversation = Some(side);
            }
            return;
        }
        let action = if action == input::InputAction::Exit
            && modal
                .state
                .prompt_plain_text()
                .trim_start()
                .starts_with('/')
        {
            input::InputAction::Submit(modal.state.prompt_plain_text())
        } else {
            action
        };
        if matches!(
            action,
            input::InputAction::OpenModel
                | input::InputAction::SelectModel(_)
                | input::InputAction::ThinkingLevelSelectionChanged(_)
        ) {
            if self.side.reset_requested || self.side.creation.is_some() {
                modal.state.status = "Side session is still being prepared".into();
            } else if let Some(mut side) = self.side.conversation.take() {
                if side.pending_model_selection.is_some() || side.preference_save_worker.is_some() {
                    modal.state.status =
                        "Side model/thinking selection is still being saved; please wait".into();
                } else {
                    side.with_app(self, |app| match action {
                        input::InputAction::OpenModel => {
                            app.open_model_picker(&mut modal.state, area)
                        }
                        input::InputAction::SelectModel(model) => {
                            app.select_model(&model, &mut modal.state)
                        }
                        input::InputAction::ThinkingLevelSelectionChanged(level) => {
                            app.persist_thinking_level(level, &mut modal.state);
                        }
                        _ => unreachable!(),
                    });
                }
                self.side.conversation = Some(side);
            } else {
                modal.state.status = "Side session unavailable; close and retry /side".into();
            }
            return;
        }
        // Runtime-changing primary shortcuts are blocked before their display
        // half can consume the side draft. Pure display commands remain shared.
        if !matches!(
            action,
            input::InputAction::None
                | input::InputAction::Submit(_)
                | input::InputAction::PasteClipboard(_)
                | input::InputAction::CopySelectedPrompt(_)
                | input::InputAction::CancelRunningPrompt
                | input::InputAction::Exit
        ) {
            modal.state.status =
                "Only /model and /reset are available in the side conversation".into();
            return;
        }
        if let Some(display) = display {
            let result =
                display_reducer::apply_display_command(display, &mut modal.state, candidates);
            if let Some(text) = result.copy {
                Self::apply_copy_request(&text, &mut modal.state, clipboard, Instant::now());
            }
        }
        match action {
            input::InputAction::Submit(prompt) => self.submit_side(prompt, modal, area),
            input::InputAction::PasteClipboard(viewport) => {
                if let Some(mut side) = self.side.conversation.take() {
                    side.with_app(self, |app| {
                        app.start_clipboard_paste(&mut modal.state, viewport)
                    });
                    self.side.conversation = Some(side);
                }
            }
            input::InputAction::CancelRunningPrompt => self.side.request_shutdown(),
            input::InputAction::Exit => modal.visible = false,
            input::InputAction::CopySelectedPrompt(text) => {
                Self::apply_copy_request(&text, &mut modal.state, clipboard, Instant::now());
            }
            _ => {}
        }
    }
}

fn side_autocomplete_candidates(
    primary: &[state::AutocompleteCandidate],
) -> Vec<state::AutocompleteCandidate> {
    let mut candidates = primary
        .iter()
        .filter(|candidate| {
            candidate.kind != state::AutocompleteKind::SlashCommand || candidate.name == "model"
        })
        .cloned()
        .collect::<Vec<_>>();
    candidates.push(state::AutocompleteCandidate::slash_command(
        "reset",
        "Start a fresh side conversation",
    ));
    candidates
}

impl Drop for ConversationExecution {
    fn drop(&mut self) {
        self.cancel();
    }
}
