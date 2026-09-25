mod subagent_prompt;
use super::*;

#[derive(Debug)]
struct PendingThemeSave {
    request_id: u64,
    theme_id: String,
    revision: u64,
}

#[derive(Debug)]
struct ThemePickerRuntime {
    opening_appearance: crate::appearance::RuntimeAppearance,
    opening_revision: u64,
    catalog: Option<crate::appearance::ThemeCatalog>,
    preview_appearance: crate::appearance::RuntimeAppearance,
    preview_revision: u64,
}

#[derive(Debug)]
struct ThemeWorker {
    request_id: u64,
    kind: ThemeWorkerKind,
    handle: JoinHandle<ThemeWorkerResult>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ThemeWorkerKind {
    Catalog,
    Save,
}

#[derive(Debug)]
enum ThemeWorkerResult {
    Catalog(Result<crate::appearance::ThemeCatalog, String>),
    CatalogDelivered,
    Saved {
        theme_id: String,
        revision: u64,
        result: Result<(), String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingModelSelection {
    request_id: u64,
    session_id: Option<String>,
    generation: u64,
    provider: String,
    model: String,
}

#[derive(Debug)]
struct ModelSelectionWorkerOutcome {
    result: Option<Result<TuiModelSelectionResult, String>>,
}

#[derive(Debug)]
struct ModelSelectionWorker {
    request_id: u64,
    cancel: Arc<AtomicBool>,
    handle: JoinHandle<ModelSelectionWorkerOutcome>,
    reconciled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RewindRequestKind {
    Changes,
    Plan,
    Execute,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingRewind {
    request_id: u64,
    session_id: String,
    generation: u64,
    kind: RewindRequestKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RewindWorkerDelivery {
    Delivered,
    Canceled,
    Failed,
}

#[derive(Debug)]
struct RewindWorker {
    request_id: u64,
    kind: RewindRequestKind,
    cancel: Arc<AtomicBool>,
    handle: JoinHandle<RewindWorkerOutcome>,
}

#[derive(Debug)]
struct RewindWorkerOutcome {
    result: Option<Result<TuiRewindWorkerResult, String>>,
    delivery: RewindWorkerDelivery,
}
#[derive(Debug)]
struct ExportWorker {
    request_id: u64,
    cancel: Arc<AtomicBool>,
    handle: JoinHandle<ExportWorkerOutcome>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportWorkerDelivery {
    Delivered,
    Canceled,
    Failed,
}

#[derive(Debug)]
struct ExportWorkerOutcome {
    result: Option<Result<TuiExportWorkerResult, String>>,
    delivery: ExportWorkerDelivery,
}

#[derive(Debug, Default)]
struct DrainLoopBudgetState {
    draw_before_next_drain: bool,
    continue_after_pending_draw: bool,
    input_paint_barrier: bool,
    #[cfg(any(test, debug_assertions))]
    input_paint_started: Option<Instant>,
}

impl DrainLoopBudgetState {
    fn should_drain_at_loop_top(&self) -> bool {
        !self.draw_before_next_drain
    }

    fn defer_animation_draw_for_queued_input(
        &mut self,
        animation_only: bool,
        input_queued: bool,
        startup_paint_pending: bool,
    ) -> bool {
        if !animation_only
            || !input_queued
            || startup_paint_pending
            || self.draw_before_next_drain
            || self.input_paint_barrier
        {
            return false;
        }
        // Reuse the next-loop paint barrier without recording input latency:
        // even an ignored event must paint before another drain or input turn.
        self.input_paint_barrier = true;
        true
    }

    fn request_input_paint(
        &mut self,
        redraw_intent: &mut RedrawIntent,
        perf_enabled: bool,
        input_received_at: Instant,
    ) {
        self.input_paint_barrier = true;
        #[cfg(any(test, debug_assertions))]
        if perf_enabled {
            let earliest = self
                .input_paint_started
                .map_or(input_received_at, |started| started.min(input_received_at));
            self.input_paint_started = Some(earliest);
        }
        #[cfg(not(any(test, debug_assertions)))]
        let _ = (perf_enabled, input_received_at);
        redraw_intent.request_immediate();
    }

    #[cfg(test)]
    fn request_input_paint_at(&mut self, redraw_intent: &mut RedrawIntent, started: Instant) {
        self.request_input_paint(redraw_intent, true, started);
    }

    fn input_paint_barrier_pending(&self) -> bool {
        self.input_paint_barrier
    }

    #[cfg(any(test, debug_assertions))]
    fn take_input_paint_started(&mut self) -> Option<Instant> {
        self.input_paint_started.take()
    }

    fn apply_outcome(&mut self, outcome: &DrainOutcome) -> bool {
        let changed = outcome.result.changed;
        if outcome.exhausted && changed {
            self.draw_before_next_drain = true;
            self.continue_after_pending_draw = true;
        }
        changed
    }

    fn after_draw(&mut self) -> bool {
        self.draw_before_next_drain = false;
        self.input_paint_barrier = false;
        #[cfg(any(test, debug_assertions))]
        {
            self.input_paint_started = None;
        }
        std::mem::take(&mut self.continue_after_pending_draw)
    }
}

fn replace_prompt_burst_insert(display: &mut input::DisplayCommand, text: &str) -> bool {
    match display {
        input::DisplayCommand::Batch(commands) => commands
            .iter_mut()
            .any(|command| replace_prompt_burst_insert(command, text)),
        input::DisplayCommand::Prompt(input::PromptCommand::Edit {
            operation: input::PromptEditCommand::InsertChar(_),
            viewport,
            refresh_autocomplete,
        }) => {
            *display = input::DisplayCommand::Prompt(input::PromptCommand::InsertText {
                text: text.to_string(),
                viewport: *viewport,
                refresh_autocomplete: *refresh_autocomplete,
            });
            true
        }
        _ => false,
    }
}

fn classify_prompt_key_burst_event(
    event: TerminalInputEvent,
    state: &state::MissionControlState,
    terminal_area: ratatui::layout::Rect,
    autocomplete_candidates: &[state::AutocompleteCandidate],
) -> Option<input::InputCommand> {
    match event {
        TerminalInputEvent::KeyBurst(text) => {
            if let Some(first) = text
                .chars()
                .next()
                .filter(|ch| input::char_autofocuses_prompt(*ch))
            {
                // Let ordinary typing decide focus and modal ownership, but insert the
                // entire burst together so no characters or undo grouping are lost.
                let command = input::classify_key_with_all_viewports(
                    crossterm::event::KeyEvent::new(
                        crossterm::event::KeyCode::Char(first),
                        crossterm::event::KeyModifiers::NONE,
                    ),
                    state,
                    viewports::key_viewports(terminal_area, state),
                    autocomplete_candidates,
                );
                let (action, display) = command.into_parts();
                if let Some(mut display) = display
                    && replace_prompt_burst_insert(&mut display, &text)
                {
                    return Some(input::InputCommand::action_with_display(action, display));
                }
            }
            if !input::input_accepts_paste(state) {
                return None;
            }
            Some(input::classify_paste_with_all_viewports(
                &text,
                state,
                viewports::paste_viewports(terminal_area, state),
                autocomplete_candidates,
            ))
        }
        TerminalInputEvent::KeyBurstTooLarge => {
            let command = input::classify_oversized_paste(state);
            (!matches!(command, input::InputCommand::None)).then_some(command)
        }
        TerminalInputEvent::Event(_) => None,
    }
}

#[cfg(test)]
#[inline]
fn apply_prompt_key_burst_event(
    event: TerminalInputEvent,
    state: &mut state::MissionControlState,
    terminal_area: ratatui::layout::Rect,
    autocomplete_candidates: &[state::AutocompleteCandidate],
) -> bool {
    let Some(command) =
        classify_prompt_key_burst_event(event, state, terminal_area, autocomplete_candidates)
    else {
        return false;
    };
    let (action, display) = command.into_parts();
    if let Some(display) = display {
        display_reducer::apply_display_command(display, state, autocomplete_candidates);
    }
    if let input::InputAction::InsertConnectProviderText(text) = action {
        state.insert_modal_field_text(&text.into_inner());
    }
    true
}
fn tui_perf_enabled(_state: &state::MissionControlState) -> bool {
    #[cfg(any(test, debug_assertions))]
    {
        _state.perf.enabled()
    }
    #[cfg(not(any(test, debug_assertions)))]
    {
        false
    }
}

fn draw_frame<B>(
    terminal: &mut ratatui::Terminal<B>,
    state: &mut state::MissionControlState,
    last_area: &mut ratatui::layout::Rect,
    _receiver: &Receiver<TuiEvent>,
    redraw_intent: &mut RedrawIntent,
    drain_budget_state: &mut DrainLoopBudgetState,
) -> Result<bool>
where
    B: ratatui::backend::Backend,
    B::Error: Send + Sync + 'static,
{
    #[cfg(any(test, debug_assertions))]
    let input_paint_started = drain_budget_state.take_input_paint_started();
    state
        .focused_conversation_mut()
        .begin_final_assistant_plain_first_paint();
    #[cfg(any(test, debug_assertions))]
    let draw_started = if state.perf.enabled() {
        state.perf.set_backlog_before_draw(_receiver.len());
        state.perf.reset_projected_cards();
        Some(Instant::now())
    } else {
        None
    };
    let focused = state.focused_conversation_mut();
    if focused.images.borrow().enabled() {
        focused.images.borrow_mut().cell_pixels =
            terminal::graphics::current_cell_pixels().unwrap_or_default();
    }
    let draw_result = terminal.draw(|frame| {
        *last_area = frame.area();
        render::draw(frame, state);
    });
    #[cfg(any(test, debug_assertions))]
    if draw_result.is_ok() {
        let completed_at = Instant::now();
        if let Some(started) = draw_started {
            state
                .perf
                .record_draw_us(completed_at.duration_since(started).as_micros() as u64);
        }
        if let Some(started) = input_paint_started {
            state.perf.record_prompt_edit_to_draw_us(
                completed_at.duration_since(started).as_micros() as u64,
            );
        }
    }
    draw_result?;
    crate::tui::release_notes::confirm_draw(state);
    let focused = state.focused_conversation_mut();
    if focused.images.borrow().enabled() {
        terminal::graphics::draw_images(&focused.images.borrow().placements)?;
    } else {
        terminal::graphics::draw_images(&[])?;
    }
    focused.images.borrow_mut().start_next_request();
    redraw_intent.clear();
    let continue_after_pending_draw = drain_budget_state.after_draw();
    let final_plain_refresh = state
        .focused_conversation_mut()
        .finish_final_assistant_plain_first_paint();
    if final_plain_refresh {
        redraw_intent.request_immediate();
    }
    Ok(continue_after_pending_draw || final_plain_refresh)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StartupInputBoundary {
    remaining: usize,
}

impl StartupInputBoundary {
    fn capture(pending_input_events: usize, queued_input_events: usize) -> Self {
        Self {
            remaining: pending_input_events.saturating_add(queued_input_events),
        }
    }

    fn is_complete(self) -> bool {
        self.remaining == 0
    }

    fn consume(&mut self) {
        self.remaining = self.remaining.saturating_sub(1);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PostDrainFlow {
    Continue,
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PostDrainProcessing {
    flow: PostDrainFlow,
    redraw_requested: bool,
    skip_loop: bool,
}

struct PostDrainContext<'a> {
    receiver: &'a Receiver<TuiEvent>,
    input_events: &'a TerminalInputBridge,
    terminal_area: ratatui::layout::Rect,
    pending_input_events: &'a mut VecDeque<TerminalInputEvent>,
    drain_budget_state: &'a mut DrainLoopBudgetState,
    finish_completed_worker: bool,
}

impl MissionControlApp {
    fn process_post_drain(
        &mut self,
        ui_state: &mut state::MissionControlState,
        drain_outcome: &mut DrainOutcome,
        autocomplete_candidates: &mut Vec<state::AutocompleteCandidate>,
        context: PostDrainContext<'_>,
    ) -> Result<PostDrainProcessing> {
        let mut redraw_requested = false;
        redraw_requested |= self.reap_session_maintenance(ui_state);
        redraw_requested |= self.reap_auth_worker(ui_state);
        redraw_requested |= self.reconcile_system_prompt_worker(ui_state);
        if self.reap_settings_persistence_worker(ui_state) {
            refresh_skill_autocomplete_candidates(autocomplete_candidates, &self.skills);
            if self.settings_persistence.take_runtime_refresh_requested() {
                refresh_file_autocomplete_candidates(
                    autocomplete_candidates,
                    &self.state.cwd,
                    self.config.file_autocomplete_respects_gitignore,
                );
                ui_state.recompute_autocomplete(autocomplete_candidates);
            }
            redraw_requested = true;
        }
        if self.reap_rewind_workers(ui_state) {
            redraw_requested = true;
        }
        if self.handle_rewind_drain(ui_state, &drain_outcome.result) {
            redraw_requested = true;
        }
        if self.reap_export_workers(ui_state) {
            redraw_requested = true;
        }
        if self.handle_export_drain(ui_state, &drain_outcome.result) {
            redraw_requested = true;
        }
        if self.reap_theme_workers(ui_state) {
            redraw_requested = true;
        }
        if self.reap_fast_mode_persistence_workers(ui_state) {
            redraw_requested = true;
        }
        if self.handle_fast_mode_persistence_drain(ui_state, &drain_outcome.result) {
            redraw_requested = true;
        }
        if self.reap_model_selection_workers(ui_state) {
            redraw_requested = true;
        }
        if self.handle_model_selection_drain(ui_state, &drain_outcome.result) {
            redraw_requested = true;
        }
        for refresh in std::mem::take(&mut drain_outcome.result.compaction_runtime_refresh) {
            if self.apply_compaction_runtime_refresh(ui_state, refresh) {
                redraw_requested = true;
            }
        }
        if self.handle_model_catalog_drain(ui_state, &drain_outcome.result) {
            redraw_requested = true;
        }
        for (request_id, result) in std::mem::take(&mut drain_outcome.result.theme_catalog_loaded) {
            if self.handle_theme_catalog(ui_state, request_id, result) {
                redraw_requested = true;
            }
        }
        for (request_id, id, revision, result) in
            std::mem::take(&mut drain_outcome.result.theme_persisted)
        {
            if self.handle_theme_persisted(ui_state, request_id, id, revision, result) {
                redraw_requested = true;
            }
        }

        for (provider_id, provider_result) in
            std::mem::take(&mut drain_outcome.result.custom_provider_finished)
        {
            self.reconcile_worker_final_event_effect(
                ui_state,
                WorkerFinalEventEffect::CustomProviderFinished {
                    provider_id,
                    result: provider_result,
                },
            );
            redraw_requested = true;
        }

        // The control receiver is intentionally handled before terminal input
        // in the biased select below. When critical readiness and input meet,
        // capture only the events accepted at this boundary and keep the
        // readiness result deferred until that finite prefix has gone through
        // Loading policy. Later input does not extend the boundary, so a
        // replenished input queue cannot starve readiness.
        let critical_result_available = self.startup_readiness == StartupReadiness::Loading
            && (!drain_outcome.result.startup_critical_loaded.is_empty()
                || !self.deferred_startup_critical_loaded.is_empty());
        if critical_result_available && self.startup_input_boundary.is_none() {
            self.startup_input_boundary = Some(StartupInputBoundary::capture(
                context.pending_input_events.len(),
                context.input_events.receiver.len(),
            ));
        }
        let startup_input_boundary_open = self
            .startup_input_boundary
            .is_some_and(|boundary| !boundary.is_complete());
        if startup_input_boundary_open {
            self.deferred_startup_critical_loaded
                .append(&mut drain_outcome.result.startup_critical_loaded);
        } else if !self.deferred_startup_critical_loaded.is_empty() {
            let deferred = std::mem::take(&mut self.deferred_startup_critical_loaded);
            drain_outcome
                .result
                .startup_critical_loaded
                .splice(0..0, deferred);
        }

        // Classify an untouched --prompt while the app is still Loading. This
        // deliberately happens before applying a readiness result, so a
        // normal prompt follows the same queue path as typed input and slash
        // commands cannot become deferred startup work.
        self.request_initial_prompt_flush(context.input_events)?;
        match self.submit_initial_prompt_if_ready(
            ui_state,
            context.receiver,
            context.terminal_area,
            &context.input_events.receiver,
            context.pending_input_events,
        )? {
            Some(actions::AppControlFlow::Exit) => {
                return Ok(PostDrainProcessing {
                    flow: PostDrainFlow::Exit,
                    redraw_requested,
                    skip_loop: false,
                });
            }
            Some(actions::AppControlFlow::Continue) => redraw_requested = true,
            None => {}
        }
        if let Some(error) = self.startup_failure.clone() {
            return Err(anyhow::anyhow!(error));
        }

        if self.handle_startup_drain(ui_state, &mut drain_outcome.result, autocomplete_candidates) {
            redraw_requested = true;
        }
        if self.startup_readiness != StartupReadiness::Loading {
            self.startup_input_boundary = None;
        }
        self.check_startup_worker_health(ui_state);
        if let Some(error) = self.startup_failure.clone() {
            return Err(anyhow::anyhow!(error));
        }
        if self.handle_background_session_drain(ui_state, &drain_outcome.result, context.receiver) {
            redraw_requested = true;
        }
        redraw_requested |= self.poll_summarizer(ui_state);

        // A queued normal prompt may become launchable after the critical
        // readiness result above. It still needs the painted frame and input
        // fence checks in submit_initial_prompt_if_ready.
        self.request_initial_prompt_flush(context.input_events)?;
        match self.submit_initial_prompt_if_ready(
            ui_state,
            context.receiver,
            context.terminal_area,
            &context.input_events.receiver,
            context.pending_input_events,
        )? {
            Some(actions::AppControlFlow::Exit) => {
                return Ok(PostDrainProcessing {
                    flow: PostDrainFlow::Exit,
                    redraw_requested,
                    skip_loop: false,
                });
            }
            Some(actions::AppControlFlow::Continue) => redraw_requested = true,
            None => {}
        }
        if let Some(error) = self.startup_failure.clone() {
            return Err(anyhow::anyhow!(error));
        }
        if self.sync_steering_feedback(ui_state) {
            redraw_requested = true;
        }
        let run_finished_worker_ids = drain_outcome.result.run_finished_worker_ids.clone();
        let model_catalog_finished = drain_outcome.result.model_catalog_finished;
        for worker_id in run_finished_worker_ids {
            if self
                .worker
                .as_ref()
                .is_some_and(|worker| worker.outcome.worker_id() == worker_id)
            {
                self.active_run = false;
                if self.join_completed_worker(ui_state) {
                    redraw_requested = true;
                }
            }
        }
        if context.finish_completed_worker
            && self
                .worker
                .as_ref()
                .is_some_and(|worker| worker.handle.is_finished())
            && self.finish_worker_if_ready(ui_state)
        {
            redraw_requested = true;
        }
        if context.drain_budget_state.apply_outcome(drain_outcome) {
            redraw_requested = true;
        }
        if model_catalog_finished {
            self.model_catalog_loading = false;
        }
        let skip_loop = drain_outcome.exhausted
            && !drain_outcome.result.changed
            && context.pending_input_events.is_empty();
        Ok(PostDrainProcessing {
            flow: PostDrainFlow::Continue,
            redraw_requested,
            skip_loop,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingSessionPreview {
    request_id: u64,
    session_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingSessionSwitch {
    request_id: u64,
    session_id: String,
    generation: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingExport {
    request_id: u64,
    session_id: String,
    generation: u64,
}

enum PendingModelCatalogConsumer {
    ModelPicker,
}

impl MissionControlApp {
    fn poll_summarizer(&mut self, ui_state: &mut state::MissionControlState) -> bool {
        self.summarizer.refresh_config(&self.config, &self.settings);
        self.summarizer
            .set_session(self.state.current_session.clone());
        let mut changed = false;
        if ui_state.summary.session_id.as_deref() != self.state.active_session_id() {
            ui_state.summary = Default::default();
            ui_state.summary.session_id = self.state.active_session_id().map(str::to_string);
            changed = true;
        }
        if let Some(enabled) = ui_state.summary.take_requested_enabled() {
            if self.state.current_session.is_some() {
                self.summarizer.set_enabled(enabled);
            } else {
                ui_state.summary.enabled = false;
                ui_state.summary.error =
                    Some("Start a session before using summary controls.".into());
            }
            changed = true;
        }
        if let Some(snapshot) = self.summarizer.poll()
            && Some(snapshot.session_id.as_str()) == self.state.active_session_id()
        {
            ui_state.summary.apply(snapshot);
            changed = true;
        }
        changed
    }
}
pub(crate) struct MissionControlApp {
    side: side::SideRuntime,
    release_notes: crate::tui::release_notes::WelcomeReleaseNotes,
    release_notes_eligible: bool,
    update_restart_launch: bool,
    update_checks: crate::updates::UpdateChecks,
    pub(crate) update_restart: Option<crate::updates::RestartContext>,
    pub(crate) config: EffectiveConfig,
    pub(crate) settings: crate::config::Settings,
    summarizer: crate::summarizer::SummarizerRuntime,
    pub(crate) appearance: crate::appearance::RuntimeAppearance,
    pub(crate) theme_cli_override: bool,
    pub(crate) instructions: Vec<InstructionFile>,
    pub(crate) discovered_skills: SkillDiscovery,
    pub(crate) subagent_profile_discovery: crate::subagents::profiles::SubagentProfileDiscovery,
    pub(crate) skills: SkillDiscovery,
    pub(crate) commands: CommandRegistry,
    pub(crate) state: ShellState,
    pub(crate) events: Sender<TuiEvent>,
    pub(crate) active_run: bool,
    pub(crate) last_steering_pending_count: usize,
    pub(in crate::tui) worker: Option<WorkerState>,
    startup_cancel: Arc<AtomicBool>,
    #[cfg(test)]
    pub(crate) worker_start_gate: Option<Arc<std::sync::Barrier>>,
    startup_critical_event_sent: Arc<AtomicBool>,
    pub(crate) model_catalog_loading: bool,
    pub(crate) next_model_catalog_request_id: u64,
    pub(crate) next_usage_request_id: u64,
    codex_quota: codex_quota::CodexQuotaRefresh,
    claude_quota: claude_quota::ClaudeQuotaRefresh,
    model_catalog_cache: Option<crate::model_catalog::CatalogForUi>,
    pending_model_catalog_consumer: Option<PendingModelCatalogConsumer>,
    next_model_selection_request_id: u64,
    pending_model_selection: Option<PendingModelSelection>,
    model_selection_workers: Vec<ModelSelectionWorker>,
    pub(crate) steering: crate::agent::steering::AgentSteering,
    pub(crate) disabled_tools: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    pub(crate) disabled_subagent_profiles:
        std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    pub(crate) mcp: Option<std::sync::Arc<std::sync::Mutex<crate::mcp::manager::McpManager>>>,
    pub(crate) startup_readiness: StartupReadiness,
    pub(crate) startup_failure: Option<String>,
    pub(crate) startup_warning: Option<String>,
    startup_critical_worker: Option<JoinHandle<()>>,
    startup_decorative_worker: Option<JoinHandle<()>>,
    pub(crate) next_startup_request_id: u64,
    pending_startup_prompt: Option<PendingStartupPrompt>,
    // This remains the initial-prompt source for the prefilled editor; the
    // startup queue below is the single launch path.
    pending_initial_prompt: Option<String>,
    initial_prompt_rejected: bool,
    initial_prompt_flush_ack: Option<Receiver<()>>,
    startup_input_boundary: Option<StartupInputBoundary>,
    deferred_startup_critical_loaded: Vec<(u64, Result<TuiStartupCritical, String>)>,
    session_generation: u64,
    next_session_preview_request_id: u64,
    active_session_preview: Option<PendingSessionPreview>,
    next_session_switch_request_id: u64,
    queued_session_preview: Option<String>,
    pending_session_switch: Option<PendingSessionSwitch>,
    fast_mode_persistence: fast_mode_persistence::FastModePersistenceRuntime,
    settings_persistence: settings_persistence::SettingsPersistenceRuntime,
    session_maintenance: session_maintenance::SessionMaintenanceRuntime,
    system_prompt: system_prompt::SystemPromptRuntime,
    theme_catalog: Option<crate::appearance::ThemeCatalog>,
    theme_catalog_request_id: u64,
    theme_picker_runtime: Option<ThemePickerRuntime>,
    theme_workers: Vec<ThemeWorker>,
    auth_worker: Option<auth::AuthWorker>,
    pending_theme_save: Option<PendingThemeSave>,
    next_theme_request_id: u64,
    theme_revision: u64,
    startup_prompt_launch_in_progress: bool,
    next_rewind_request_id: u64,
    pending_rewind: Option<PendingRewind>,
    rewind_workers: Vec<RewindWorker>,
    next_export_request_id: u64,
    pending_export: Option<PendingExport>,
    export_workers: Vec<ExportWorker>,

    next_footer_git_branch_request_id: u64,
    pending_footer_git_branch_request_id: Option<u64>,
    footer_git_branch_worker: Option<completion_worker::CompletionWorker<TuiEvent>>,
    pending_critical_events: VecDeque<TuiEvent>,
    #[cfg(any(test, debug_assertions))]
    tui_perf_enabled: bool,
}

mod actions;
mod auth;
mod catalog;
mod claude_quota;
mod codex_quota;
mod compaction;
mod completion_worker;
mod fast_mode_persistence;
mod session_maintenance;
mod settings_persistence;
mod system_prompt;
use fast_mode_persistence::FastModePersistenceRuntime;
mod display_reducer;
#[cfg(test)]
pub(super) fn apply_display_command_for_test(
    command: input::DisplayCommand,
    state: &mut state::MissionControlState,
    autocomplete_candidates: &[state::AutocompleteCandidate],
) -> (bool, Option<String>) {
    let result = display_reducer::apply_display_command(command, state, autocomplete_candidates);
    (result.changed, result.copy)
}
mod export;
mod modals;
mod reducer;
mod rewind;
mod side;
mod startup;
mod submit;
mod theme;
mod updates;
mod workers;
use startup::{PendingStartupPrompt, draw_initial_frame, initial_prompt_text_and_cursor};

impl MissionControlApp {
    fn apply_ui_error(ui_state: &mut state::MissionControlState, error: impl std::fmt::Display) {
        let message = error.to_string();
        let _ = apply_worker_final_event(ui_state, WorkerFinalEvent::Error(message));
    }
    pub(crate) fn new(config: TuiSessionConfig, events: Sender<TuiEvent>) -> Self {
        let config = config;
        let appearance = config.appearance;
        let theme_cli_override = config.theme_cli_override;
        let (initial_prompt, initial_prompt_rejected) = match config.initial_prompt.as_deref() {
            Some(prompt) => match state::normalize_prompt_text_bounded(prompt) {
                Ok(prompt) => (Some(prompt), false),
                Err(_) => (None, true),
            },
            None => (None, false),
        };
        let herdr_reporter = config.herdr_reporter;
        let side = side::SideRuntime::new(
            config.settings.side.clone(),
            config.active_session.is_some(),
        );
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
        .with_config(config.config.clone())
        .with_herdr_reporter(herdr_reporter);
        Self {
            release_notes: Default::default(),
            release_notes_eligible: crate::tui::release_notes::eligible_for_launch(
                config.resumed_session,
                config.update_restart,
                config.initial_prompt.as_deref(),
            ),
            update_restart_launch: config.update_restart && config.initial_prompt.is_none(),
            update_checks: crate::updates::UpdateChecks::default(),
            update_restart: None,
            summarizer: crate::summarizer::SummarizerRuntime::new(
                config.config.clone(),
                config.settings.clone(),
            ),
            config: config.config,
            settings: config.settings,
            appearance,
            theme_cli_override,
            discovered_skills: config.discovered_skills,
            instructions: config.instructions,
            subagent_profile_discovery:
                crate::subagents::profiles::SubagentProfileDiscovery::default(),
            skills: config.skills,
            commands: config.commands,
            state,
            events,
            side,
            active_run: false,
            last_steering_pending_count: 0,
            worker: None,
            #[cfg(test)]
            worker_start_gate: None,
            model_catalog_loading: false,
            next_model_catalog_request_id: 0,
            next_usage_request_id: 0,
            codex_quota: Default::default(),
            claude_quota: Default::default(),
            model_catalog_cache: None,
            pending_model_catalog_consumer: None,
            next_model_selection_request_id: 0,
            pending_model_selection: None,
            model_selection_workers: Vec::new(),
            steering: crate::agent::steering::AgentSteering::new(),
            disabled_tools: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::HashSet::new(),
            )),
            disabled_subagent_profiles: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::HashSet::new(),
            )),
            mcp: None,
            startup_readiness: StartupReadiness::Loading,
            startup_failure: None,
            startup_warning: None,
            startup_cancel: Arc::new(AtomicBool::new(false)),
            startup_critical_event_sent: Arc::new(AtomicBool::new(false)),
            startup_critical_worker: None,
            startup_decorative_worker: None,
            next_startup_request_id: 0,
            pending_startup_prompt: None,
            pending_initial_prompt: initial_prompt,
            initial_prompt_rejected,
            initial_prompt_flush_ack: None,
            deferred_startup_critical_loaded: Vec::new(),
            startup_input_boundary: None,
            session_generation: 0,
            next_session_preview_request_id: 0,
            active_session_preview: None,
            queued_session_preview: None,
            next_rewind_request_id: 0,
            pending_rewind: None,
            rewind_workers: Vec::new(),
            next_session_switch_request_id: 0,
            pending_session_switch: None,
            fast_mode_persistence: FastModePersistenceRuntime::new(),
            settings_persistence: settings_persistence::SettingsPersistenceRuntime::default(),
            session_maintenance: session_maintenance::SessionMaintenanceRuntime::default(),
            system_prompt: system_prompt::SystemPromptRuntime::default(),
            theme_catalog: None,
            theme_catalog_request_id: 0,
            theme_picker_runtime: None,
            theme_workers: Vec::new(),
            auth_worker: None,
            pending_theme_save: None,
            next_theme_request_id: 0,
            theme_revision: 0,
            startup_prompt_launch_in_progress: false,
            next_export_request_id: 0,
            pending_export: None,
            export_workers: Vec::new(),
            next_footer_git_branch_request_id: 0,
            pending_footer_git_branch_request_id: None,
            footer_git_branch_worker: None,
            pending_critical_events: VecDeque::new(),
            #[cfg(any(test, debug_assertions))]
            tui_perf_enabled: crate::tui::perf::TuiPerfCounters::from_env().enabled(),
        }
    }
    fn request_footer_git_branch_refresh(&mut self) {
        if self.pending_footer_git_branch_request_id.is_some()
            || self.footer_git_branch_worker.is_some()
        {
            return;
        }
        self.next_footer_git_branch_request_id =
            self.next_footer_git_branch_request_id.saturating_add(1);
        let request_id = self.next_footer_git_branch_request_id;
        self.pending_footer_git_branch_request_id = Some(request_id);
        let cwd = self.state.cwd.clone();
        match completion_worker::CompletionWorker::spawn(
            "magi-footer-branch",
            self.events.clone(),
            move || {
                Ok(TuiEvent::FooterGitBranchLoaded {
                    request_id,
                    branch: crate::tui::sessions::commands::current_git_branch(&cwd),
                })
            },
        ) {
            Ok(worker) => self.footer_git_branch_worker = Some(worker),
            Err(_) => self.pending_footer_git_branch_request_id = None,
        }
    }

    fn handle_footer_git_branch_drain(
        &mut self,
        ui_state: &mut state::MissionControlState,
        drain_result: &DrainResult,
    ) -> bool {
        let mut changed = false;
        let mut owned = DrainResult::default();
        if let Some(worker) = self.footer_git_branch_worker.as_mut() {
            if let Some(result) = worker.take_result() {
                match result {
                    Ok(event) => apply_control_event_to_state(ui_state, event, &mut owned),
                    Err(_) => self.pending_footer_git_branch_request_id = None,
                }
            }
            if worker.ready_to_reap() {
                let _ = self.footer_git_branch_worker.take().unwrap().join();
            }
        }
        for (request_id, branch) in owned
            .footer_git_branch_loaded
            .iter()
            .chain(&drain_result.footer_git_branch_loaded)
        {
            if self.pending_footer_git_branch_request_id != Some(*request_id) {
                continue;
            }
            self.pending_footer_git_branch_request_id = None;
            if ui_state.footer_git_branch != *branch {
                ui_state.footer_git_branch = branch.clone();
                changed = true;
            }
        }
        changed
    }

    fn handle_background_session_drain(
        &mut self,
        ui_state: &mut state::MissionControlState,
        drain_result: &DrainResult,
        receiver: &Receiver<TuiEvent>,
    ) -> bool {
        let mut changed = self.handle_session_preview_drain(ui_state, drain_result);
        let (switch_changed, selected_title) =
            self.handle_session_switch_drain_with_title(ui_state, drain_result, receiver);
        changed |= switch_changed;
        changed |= self.handle_session_title_drain_with_skip(
            ui_state,
            drain_result,
            selected_title.as_ref(),
        );
        changed |= self.handle_footer_git_branch_drain(ui_state, drain_result);
        changed
    }

    #[cfg(test)]
    fn handle_session_switch_drain(
        &mut self,
        ui_state: &mut state::MissionControlState,
        drain_result: &DrainResult,
        receiver: &Receiver<TuiEvent>,
    ) -> bool {
        self.handle_session_switch_drain_with_title(ui_state, drain_result, receiver)
            .0
    }

    fn handle_session_switch_drain_with_title(
        &mut self,
        ui_state: &mut state::MissionControlState,
        drain_result: &DrainResult,
        receiver: &Receiver<TuiEvent>,
    ) -> (bool, Option<(String, Option<String>)>) {
        let mut changed = false;
        let mut selected_title = None;
        for (request_id, session_id, result) in &drain_result.session_switch_loaded {
            let Some(pending) = self.pending_session_switch.clone() else {
                continue;
            };
            if pending.request_id != *request_id || pending.session_id != *session_id {
                continue;
            }
            self.pending_session_switch = None;
            if self.pending_export.is_some() {
                ui_state.status =
                    "session export is in progress; session switch canceled".to_string();
                changed = true;
                continue;
            }
            match result {
                Ok(loaded) => {
                    if self.active_run
                        || self.session_generation != pending.generation
                        || self.state.active_session_id() == Some(session_id.as_str())
                    {
                        ui_state.status =
                            "session switch result ignored; state changed".to_string();
                        changed = true;
                        continue;
                    }
                    preserve_critical_tui_events(receiver, &mut self.pending_critical_events);
                    self.state.current_session = Some(loaded.session.clone());
                    self.state.clear_fast_observations();
                    self.session_generation = self.session_generation.saturating_add(1);
                    ui_state.reset_for_new_session();
                    apply_session_hydration_snapshot(ui_state, loaded.snapshot.clone());
                    for diagnostic in &loaded.diagnostics {
                        ui_state.apply_output_event(&OutputEvent::Diagnostic {
                            level: "warning".to_string(),
                            message: diagnostic.clone(),
                        });
                    }
                    apply_footer_context(
                        ui_state,
                        self.state.current_session.as_ref(),
                        loaded.latest_title.as_deref(),
                        &self.state.cwd,
                    );
                    ui_state.close_session_picker();
                    ui_state.status = loaded.status.clone();
                    if let Some(reporter) = self.state.herdr_reporter.as_ref() {
                        reporter.report_agent_session_with_source(
                            loaded.session.id(),
                            crate::herdr::HerdrSessionStartSource::Select,
                        );
                        reporter.report_title(loaded.latest_title.as_deref());
                    }
                    selected_title =
                        Some((loaded.session.id().to_string(), loaded.latest_title.clone()));

                    changed = true;
                }
                Err(error) => {
                    ui_state.status = error.clone();
                    changed = true;
                }
            }
        }
        (changed, selected_title)
    }
    #[cfg(test)]
    fn handle_session_title_drain(
        &mut self,
        ui_state: &mut state::MissionControlState,
        drain_result: &DrainResult,
    ) -> bool {
        self.handle_session_title_drain_with_skip(ui_state, drain_result, None)
    }

    fn handle_session_title_drain_with_skip(
        &mut self,
        _ui_state: &mut state::MissionControlState,
        drain_result: &DrainResult,
        selected_title: Option<&(String, Option<String>)>,
    ) -> bool {
        let Some(reporter) = self.state.herdr_reporter.as_ref() else {
            return false;
        };
        let active_session_id = self.state.active_session_id();
        for (session_id, title) in &drain_result.session_title_updated {
            if selected_title.is_some_and(|(selected_id, selected)| {
                selected_id == session_id && selected.as_deref() == Some(title.as_str())
            }) {
                continue;
            }
            if active_session_id == Some(session_id.as_str()) {
                reporter.report_title(Some(title));
            }
        }
        false
    }

    fn input_reader_disconnected_error(&self) -> anyhow::Error {
        if self.pending_startup_prompt.is_some() {
            anyhow::anyhow!(
                "terminal input reader disconnected while waiting for startup prompt input fence"
            )
        } else {
            anyhow::anyhow!("terminal input reader disconnected unexpectedly")
        }
    }

    fn consume_startup_input_boundary_events(&mut self, count: usize) {
        if let Some(boundary) = self.startup_input_boundary.as_mut() {
            boundary.remaining = boundary.remaining.saturating_sub(count);
        }
    }
    fn consume_startup_input_boundary_event(&mut self) {
        if let Some(boundary) = self.startup_input_boundary.as_mut() {
            boundary.consume();
        }
    }
    pub(crate) fn run(&mut self, receiver: Receiver<TuiEvent>) -> Result<()> {
        let image_cell_pixels = terminal::graphics::detect_cell_pixels();
        // The reader is ready before terminal takeover. Declaring it first
        // makes TerminalGuard restore the terminal before the bridge joins its
        // reader thread on every return path.
        let input_events = TerminalInputBridge::spawn();
        let _terminal_guard = terminal::TerminalGuard::enter()?;
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(std::io::stdout()))?;

        let provider = self.state.auth_state.provider().to_string();
        let model = self.state.model.clone();
        let thinking_levels = vec![self.config.thinking_level];
        let (initial_prompt, initial_prompt_cursor) =
            initial_prompt_text_and_cursor(self.pending_initial_prompt.as_deref());
        let mut state = state::MissionControlState {
            provider,
            model,
            provider_ready: self.state.auth_state.is_ready(),
            color_enabled: self.appearance.policy.color_enabled,
            reduced_motion: self.appearance.reduced_motion,
            theme: crate::tui::theme::MissionControlTheme::from_runtime_appearance(
                &self.appearance,
                0,
            ),
            fast_mode_enabled: self.settings.fast.enabled,
            auto_compaction: self.settings.compaction.auto.clone(),
            activity_column_hidden: !self.settings.tui.show_panel_on_startup,
            fast_mode_capable: false,
            fast_mode_effective: false,
            thinking_level: self.config.thinking_level,
            thinking_levels: thinking_levels.clone(),
            prompt_editor: state::PromptEditor::from_canonical(
                &initial_prompt,
                initial_prompt_cursor,
            ),
            focus_pane: state::TuiFocusPane::Prompt,
            startup_prompt_queued: self.pending_initial_prompt.is_some(),
            status: self.startup_initial_status(),
            footer_session: self
                .state
                .current_session
                .as_ref()
                .map(|session| session.id().to_string())
                .unwrap_or_else(|| "<disabled>".to_string()),
            footer_session_id: self
                .state
                .current_session
                .as_ref()
                .map(|session| session.id().to_string()),
            footer_cwd: self.state.cwd.display().to_string(),
            images: std::cell::RefCell::new(
                image_cell_pixels
                    .map(crate::tui::images::TranscriptImages::start)
                    .unwrap_or_default(),
            ),
            ..Default::default()
        };
        state.images.borrow_mut().sync_policy(
            &self.state.cwd,
            self.settings.tools.view_image.absolute_paths,
            self.settings.tools.view_image.max_image_bytes,
            self.state.active_session_id(),
        );
        #[cfg(any(test, debug_assertions))]
        {
            state.perf = crate::tui::perf::TuiPerfCounters::with_enabled(self.tui_perf_enabled);
        }
        state.refresh_thinking_levels(self.config.thinking_level, thinking_levels);
        state.update_context_window(crate::context::ContextBudget::default().max_tokens);
        // The first frame must not touch the Fast catalog. The decorative
        // startup worker supplies capability evidence after this frame.
        let mut autocomplete_candidates = tui_autocomplete_candidates(&self.commands);
        state.update_restart_welcome = self.update_restart_launch;
        self.release_notes = crate::tui::release_notes::WelcomeReleaseNotes::start(
            self.config.paths.clone(),
            self.release_notes_eligible,
        );
        let mut last_area = draw_initial_frame(&mut terminal, &mut state)?;
        self.initialize_startup_prompt_queue(true);
        let startup_request_id = self.start_startup_loader();
        state.pending_startup_critical_request_id = Some(startup_request_id);
        state.pending_startup_decorative_request_id = Some(startup_request_id);
        let mut redraw_intent = RedrawIntent::None;
        let mut pending_input_events: VecDeque<TerminalInputEvent> = VecDeque::new();
        let mut last_prompt_cursor_blink = Instant::now();
        let mut last_footer_git_branch_refresh = Instant::now();
        let mut last_fast_mode_rainbow =
            if state.fast_mode_rainbow_active() || state.welcome_animation_active() {
                Some(Instant::now())
            } else {
                None
            };
        let mut clipboard = input::clipboard::Osc52Clipboard;
        let mut drain_budget_state = DrainLoopBudgetState::default();
        let mut input_priority_turn = false;
        let mut diff_worker = crate::tui::diff::worker::DiffWorker::default();
        loop {
            if self.release_notes.poll(&mut state) {
                redraw_intent.request_immediate();
            }
            if let Some(version) = self.update_checks.poll(Instant::now()) {
                state.available_update_version = Some(version.to_string());
                redraw_intent.request_immediate();
            }
            let image_policy_changed = state.images.borrow_mut().sync_policy(
                &self.state.cwd,
                self.settings.tools.view_image.absolute_paths,
                self.settings.tools.view_image.max_image_bytes,
                self.state.active_session_id(),
            );
            if image_policy_changed && state.images.borrow().enabled() {
                terminal::graphics::cleanup();
                redraw_intent.request_immediate();
            }
            if state.images.borrow_mut().poll() {
                redraw_intent.request_immediate();
            }
            self.sync_startup_prompt_signal(&mut state);
            if drain_budget_state.input_paint_barrier_pending() {
                terminal::synchronized_output::draw_synchronized(
                    &mut std::io::stdout().lock(),
                    |_| {
                        draw_frame(
                            &mut terminal,
                            &mut state,
                            &mut last_area,
                            &receiver,
                            &mut redraw_intent,
                            &mut drain_budget_state,
                        )
                    },
                )?;
                self.mark_pending_startup_prompt_painted();
                continue;
            }
            let input_queued_for_priority =
                !pending_input_events.is_empty() || !input_events.receiver.is_empty();
            // Give one input-priority turn after each control drain, but never
            // suppress control drains merely because Loading has input. The
            // finite boundary in process_post_drain is the startup ordering
            // rule; this alternating turn is only the fairness rule.
            let skip_tui_drain_for_input = input_queued_for_priority && input_priority_turn;
            // Keep the control receiver first. If readiness and terminal input
            // are both ready, process_post_drain snapshots the already-accepted
            // input prefix before applying readiness; later input cannot extend
            // that prefix or replace the immutable queued prompt.
            let mut drain_outcome =
                if drain_budget_state.should_drain_at_loop_top() && !skip_tui_drain_for_input {
                    #[cfg(any(test, debug_assertions))]
                    {
                        if state.perf.enabled() {
                            state.perf.set_backlog_before_drain(receiver.len());
                            let started = Instant::now();
                            let outcome = drain_tui_events_with_pending(
                                &receiver,
                                &mut self.pending_critical_events,
                                &mut state,
                                UI_DRAIN_BUDGET,
                            );
                            state.perf.record_drain_us(
                                Instant::now().duration_since(started).as_micros() as u64,
                            );
                            state.perf.set_backlog_after_drain(receiver.len());
                            outcome
                        } else {
                            drain_tui_events_with_pending(
                                &receiver,
                                &mut self.pending_critical_events,
                                &mut state,
                                UI_DRAIN_BUDGET,
                            )
                        }
                    }
                    #[cfg(not(any(test, debug_assertions)))]
                    {
                        drain_tui_events_with_pending(
                            &receiver,
                            &mut self.pending_critical_events,
                            &mut state,
                            UI_DRAIN_BUDGET,
                        )
                    }
                } else {
                    DrainOutcome::default()
                };
            if !skip_tui_drain_for_input {
                input_priority_turn = true;
            }
            let post_drain = self.process_post_drain(
                &mut state,
                &mut drain_outcome,
                &mut autocomplete_candidates,
                PostDrainContext {
                    receiver: &receiver,
                    input_events: &input_events,
                    terminal_area: last_area,
                    pending_input_events: &mut pending_input_events,
                    drain_budget_state: &mut drain_budget_state,
                    finish_completed_worker: true,
                },
            )?;
            if post_drain.redraw_requested {
                redraw_intent.request_immediate();
            }
            if post_drain.flow == PostDrainFlow::Exit {
                break;
            }
            if diff_worker.poll(
                &mut state.diff,
                &self.state.cwd,
                state.right_column_tab == state::RightColumnTab::Diff,
            ) {
                redraw_intent.request_immediate();
            }
            if self.poll_side(&mut state) {
                redraw_intent.request_immediate();
            }
            let now = Instant::now();
            if self.poll_codex_quota(&mut state, now) {
                redraw_intent.request_immediate();
            }
            if self.poll_claude_quota(&mut state, now) {
                redraw_intent.request_immediate();
            }
            let rainbow_advanced =
                tick_fast_mode_rainbow(&mut state, &mut last_fast_mode_rainbow, now);
            let activity_advanced = state.tick_activity_motion(now);
            let elapsed_seconds = state.session_active_time.elapsed(now).as_secs();
            let session_time_advanced = elapsed_seconds != state.displayed_session_active_seconds;
            if session_time_advanced {
                state.displayed_session_active_seconds = elapsed_seconds;
                redraw_intent.request_immediate();
            }
            if post_drain.skip_loop
                && !rainbow_advanced
                && !activity_advanced
                && !session_time_advanced
            {
                continue;
            }
            if now.duration_since(last_footer_git_branch_refresh)
                >= FOOTER_GIT_BRANCH_REFRESH_INTERVAL
            {
                self.request_footer_git_branch_refresh();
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
            let animation_advanced = rainbow_advanced || activity_advanced;
            let animation_only = animation_advanced && redraw_intent == RedrawIntent::None;
            if animation_advanced {
                redraw_intent.request_immediate();
            }
            // This loop is the only input consumer, so queued input remains
            // available for the nonblocking receive below. Do not wait for input.
            let defer_animation_draw = drain_budget_state.defer_animation_draw_for_queued_input(
                animation_only,
                !pending_input_events.is_empty() || !input_events.receiver.is_empty(),
                self.pending_startup_prompt
                    .as_ref()
                    .is_some_and(|pending| !pending.painted),
            );
            if should_draw_frame(redraw_intent) && !defer_animation_draw {
                let continue_after_pending_draw = terminal::synchronized_output::draw_synchronized(
                    &mut std::io::stdout().lock(),
                    |_| {
                        draw_frame(
                            &mut terminal,
                            &mut state,
                            &mut last_area,
                            &receiver,
                            &mut redraw_intent,
                            &mut drain_budget_state,
                        )
                    },
                )?;
                if self.release_notes.poll(&mut state) {
                    redraw_intent.request_immediate();
                }
                self.mark_pending_startup_prompt_painted();
                if continue_after_pending_draw {
                    continue;
                }
            }
            let (input_event, input_received_at) = if let Some(event) =
                pending_input_events.pop_front()
            {
                self.consume_startup_input_boundary_event();
                (event, Instant::now())
            } else if let Ok(event) = input_events.receiver.try_recv() {
                self.consume_startup_input_boundary_event();
                (event, Instant::now())
            } else {
                // A retained snapshot precedes the live receiver. Never wait
                // on or consume the receiver until that snapshot is drained.
                if !self.pending_critical_events.is_empty() {
                    continue;
                }
                let now = Instant::now();
                let timeout = next_ui_timer_timeout(
                    &state,
                    last_prompt_cursor_blink,
                    last_footer_git_branch_refresh,
                    last_fast_mode_rainbow,
                    now,
                );
                // Mailbox outcomes can arrive after their wake was coalesced.
                // Poll while ownership remains, including the thread-exit tail.
                let timeout = if self.settings_persistence.is_pending()
                    || self.session_maintenance.is_pending()
                    || self.system_prompt.is_pending()
                    || self.footer_git_branch_worker.is_some()
                    || self.side.is_pending()
                    || state.images.borrow().is_pending()
                {
                    Some(
                        timeout
                            .unwrap_or(Duration::MAX)
                            .min(Duration::from_millis(20)),
                    )
                } else {
                    timeout
                };
                // Summary snapshots have their own bounded mailbox, not a TUI wake event.
                let timeout = if self.state.current_session.is_some()
                    || state.right_column_tab == state::RightColumnTab::Diff
                    || state.diff.saving
                    || diff_worker.is_pending()
                {
                    Some(
                        timeout
                            .unwrap_or(Duration::MAX)
                            .min(Duration::from_millis(100)),
                    )
                } else {
                    timeout
                };
                crossbeam_channel::select_biased! {
                    recv(receiver) -> event => {
                        match event {
                            Ok(event) => {
                                #[cfg(any(test, debug_assertions))]
                                if state.perf.enabled() {
                                    state.perf.set_backlog_before_drain(receiver.len().saturating_add(1));
                                }
                                let budget_started = Instant::now();
                                let mut drain_outcome = DrainOutcome::default();
                                apply_tui_event_to_state(
                                    &mut state,
                                    event,
                                    &mut drain_outcome.result,
                                );
                                let tail_outcome = drain_tui_events_budgeted_from(
                                    &receiver,
                                    &mut state,
                                    UI_DRAIN_BUDGET,
                                    1,
                                    budget_started,
                                    Instant::now,
                                );
                                drain_outcome.processed = tail_outcome.processed;
                                drain_outcome.exhausted = tail_outcome.exhausted;
                                drain_outcome.result.merge(tail_outcome.result);
                                #[cfg(any(test, debug_assertions))]
                                if state.perf.enabled() {
                                    state.perf.record_drain_us(
                                        Instant::now().duration_since(budget_started).as_micros()
                                            as u64,
                                    );
                                    state.perf.set_backlog_after_drain(receiver.len());
                                }
                                let post_drain = self.process_post_drain(
                                    &mut state,
                                    &mut drain_outcome,
                                    &mut autocomplete_candidates,
                                    PostDrainContext {
                                        receiver: &receiver,
                                        input_events: &input_events,
                                        terminal_area: last_area,
                                        pending_input_events: &mut pending_input_events,
                                        drain_budget_state: &mut drain_budget_state,
                                        finish_completed_worker: false,
                                    },
                                )?;
                                if post_drain.redraw_requested {
                                    redraw_intent.request_immediate();
                                }
                                if post_drain.flow == PostDrainFlow::Exit {
                                    break;
                                }
                                continue;
                            }
                            Err(_) => break,
                        }
                    }
                    // Normal shutdown breaks from input handling before
                    // reaching this select arm; a disconnected reader here
                    // is therefore an unexpected runtime failure.
                    recv(input_events.receiver) -> event => {
                        match event {
                            Ok(event) => {
                                self.consume_startup_input_boundary_event();
                                (event, Instant::now())
                            }
                            Err(_) => return Err(self.input_reader_disconnected_error()),
                        }
                    }
                    default(timeout.unwrap_or(Duration::MAX)) => {
                        continue;
                    }
                }
            };
            input_priority_turn = false;
            if state
                .conversation_modal
                .as_ref()
                .is_some_and(|modal| modal.visible)
                && !matches!(
                    input_event,
                    TerminalInputEvent::Event(crossterm::event::Event::Resize(..))
                )
            {
                self.handle_side_input(
                    input_event,
                    &mut state,
                    last_area,
                    &mut clipboard,
                    &autocomplete_candidates,
                );
                drain_budget_state.request_input_paint(
                    &mut redraw_intent,
                    tui_perf_enabled(&state),
                    input_received_at,
                );
                continue;
            }
            let input_event = match input_event {
                TerminalInputEvent::KeyBurst(text) => {
                    let prompt_revision_before = state.prompt_content_revision();
                    let Some(command) = classify_prompt_key_burst_event(
                        TerminalInputEvent::KeyBurst(text),
                        &state,
                        last_area,
                        &autocomplete_candidates,
                    ) else {
                        continue;
                    };
                    let mut action_context = actions::ActionContext {
                        receiver: &receiver,
                        autocomplete_candidates: &mut autocomplete_candidates,
                        clipboard: &mut clipboard,
                        last_area,
                    };
                    let (flow, _) = self.reduce_input_command(
                        command,
                        &mut state,
                        &mut action_context,
                        prompt_revision_before,
                    );
                    if matches!(flow, actions::AppControlFlow::Exit) {
                        break;
                    }
                    let input_changed = state.prompt_content_revision() != prompt_revision_before;
                    redraw_intent.request_immediate();
                    if input_changed {
                        drain_budget_state.request_input_paint(
                            &mut redraw_intent,
                            tui_perf_enabled(&state),
                            input_received_at,
                        );
                    }
                    continue;
                }

                TerminalInputEvent::KeyBurstTooLarge => {
                    let prompt_revision_before = state.prompt_content_revision();
                    let Some(command) = classify_prompt_key_burst_event(
                        TerminalInputEvent::KeyBurstTooLarge,
                        &state,
                        last_area,
                        &autocomplete_candidates,
                    ) else {
                        continue;
                    };
                    let mut action_context = actions::ActionContext {
                        receiver: &receiver,
                        autocomplete_candidates: &mut autocomplete_candidates,
                        clipboard: &mut clipboard,
                        last_area,
                    };
                    let (flow, _) = self.reduce_input_command(
                        command,
                        &mut state,
                        &mut action_context,
                        prompt_revision_before,
                    );
                    if matches!(flow, actions::AppControlFlow::Exit) {
                        break;
                    }
                    redraw_intent.request_immediate();
                    continue;
                }

                TerminalInputEvent::Event(event) => event,
            };
            match input_event {
                crossterm::event::Event::Key(key) => {
                    if self.release_notes.dismiss_key(key, &mut state) {
                        redraw_intent.request_immediate();
                        continue;
                    }
                    if crate::tui::release_notes::scroll_key(key, &state) {
                        redraw_intent.request_immediate();
                        continue;
                    }
                    let prompt_revision_before = state.prompt_content_revision();
                    let command = input::classify_key_with_all_viewports(
                        key,
                        &state,
                        viewports::key_viewports(last_area, &state),
                        &autocomplete_candidates,
                    );
                    let mut action_context = actions::ActionContext {
                        receiver: &receiver,
                        autocomplete_candidates: &mut autocomplete_candidates,
                        clipboard: &mut clipboard,
                        last_area,
                    };
                    let (flow, _) = self.reduce_input_command(
                        command,
                        &mut state,
                        &mut action_context,
                        prompt_revision_before,
                    );
                    if matches!(flow, actions::AppControlFlow::Exit) {
                        break;
                    }
                    if state.session_picker_visible() {
                        self.refresh_selected_session_preview(&mut state);
                    }
                    let input_changed = state.prompt_content_revision() != prompt_revision_before;
                    redraw_intent.request_immediate();
                    if input_changed {
                        drain_budget_state.request_input_paint(
                            &mut redraw_intent,
                            tui_perf_enabled(&state),
                            input_received_at,
                        );
                    }
                }

                crossterm::event::Event::Paste(text) => {
                    let prompt_revision_before = state.prompt_content_revision();
                    let command = input::classify_paste_with_all_viewports(
                        &text,
                        &state,
                        viewports::paste_viewports(last_area, &state),
                        &autocomplete_candidates,
                    );
                    let mut action_context = actions::ActionContext {
                        receiver: &receiver,
                        autocomplete_candidates: &mut autocomplete_candidates,
                        clipboard: &mut clipboard,
                        last_area,
                    };
                    let (flow, _) = self.reduce_input_command(
                        command,
                        &mut state,
                        &mut action_context,
                        prompt_revision_before,
                    );
                    if matches!(flow, actions::AppControlFlow::Exit) {
                        break;
                    }
                    let input_changed = state.prompt_content_revision() != prompt_revision_before;
                    redraw_intent.request_immediate();
                    if input_changed {
                        drain_budget_state.request_input_paint(
                            &mut redraw_intent,
                            tui_perf_enabled(&state),
                            input_received_at,
                        );
                    }
                }
                crossterm::event::Event::Mouse(mouse) => {
                    let (mouse, scroll_rows, coalesced_events) = coalesce_mouse_scroll_event(
                        mouse,
                        last_area,
                        &state,
                        &input_events.receiver,
                        &mut pending_input_events,
                    );
                    // Mouse handling is strictly UI-local. Worker ownership is reaped by the
                    // bounded drain path or terminal cleanup, never from input handling.
                    // Coalesced scroll records were accepted at the same time
                    // as this event and are handled by this one Loading-policy
                    // turn, so retire them from the finite boundary too.
                    self.consume_startup_input_boundary_events(coalesced_events);
                    let scroll_only = mouse_scroll_batch(mouse, last_area, &state).is_some();
                    let command =
                        input::mouse::classify_mouse_input(mouse, last_area, &state, scroll_rows);
                    let prompt_revision_before = state.prompt_content_revision();
                    #[cfg(any(test, debug_assertions))]
                    let scroll_measurement = (scroll_only && state.perf.enabled()).then(|| {
                        (
                            Instant::now(),
                            input_events
                                .receiver
                                .len()
                                .saturating_add(pending_input_events.len()),
                        )
                    });
                    let mut action_context = actions::ActionContext {
                        receiver: &receiver,
                        autocomplete_candidates: &mut autocomplete_candidates,
                        clipboard: &mut clipboard,
                        last_area,
                    };
                    let (flow, result) = self.reduce_input_command(
                        command,
                        &mut state,
                        &mut action_context,
                        prompt_revision_before,
                    );
                    if matches!(flow, actions::AppControlFlow::Exit) {
                        break;
                    }
                    if result.changed {
                        #[cfg(any(test, debug_assertions))]
                        if let Some((started, backlog)) = scroll_measurement {
                            state.perf.record_scroll_applied(started, backlog);
                        }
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
                }
                crossterm::event::Event::Resize(width, height) => {
                    last_area = ratatui::layout::Rect::new(0, 0, width, height);
                    redraw_intent.request_immediate();
                }
                _ => {}
            }
        }
        self.startup_cancel.store(true, Ordering::SeqCst);
        self.side.request_shutdown();
        let _ = self.request_cancel_active_worker(&mut state);
        Ok(())
    }
    pub(crate) fn sync_steering_feedback(
        &mut self,
        ui_state: &mut state::MissionControlState,
    ) -> bool {
        let pending = self.steering.pending_count();
        let mut changed = ui_state.set_pending_steering_count(pending);
        if pending == 0 && self.last_steering_pending_count > 0 {
            ui_state.show_steering_injected_feedback(Instant::now());
            changed = true;
        }
        self.last_steering_pending_count = pending;
        changed
    }

    fn current_fast_request_state(
        &self,
        ui_state: &state::MissionControlState,
    ) -> crate::fast::FastRequestState {
        crate::fast::resolve_fast_capability(
            &self.settings,
            &ui_state.provider,
            &ui_state.model,
            &self.config.paths,
            self.config.custom_providers.get(&ui_state.provider),
            crate::fast::FastWorkload::Primary,
        )
    }

    pub(crate) fn fast_mode_status(&self, ui_state: &state::MissionControlState) -> String {
        let capability = self.current_fast_request_state(ui_state);
        let display_state = ui_state.fast_display_state(self.settings.fast.enabled, &capability);
        let observation = ui_state
            .selected_fast_observation()
            .map(state::StoredFastObservation::to_fast_observation);
        match display_state {
            state::FastDisplayState::Off => crate::commands::runtime::fast_mode_status(
                false,
                &ui_state.provider,
                &ui_state.model,
                false,
            ),
            state::FastDisplayState::Unavailable => crate::commands::runtime::fast_mode_status(
                true,
                &ui_state.provider,
                &ui_state.model,
                false,
            ),
            state::FastDisplayState::WillRequest => crate::commands::runtime::fast_mode_status(
                true,
                &ui_state.provider,
                &ui_state.model,
                true,
            ),
            state::FastDisplayState::Confirmed
            | state::FastDisplayState::Different(_)
            | state::FastDisplayState::Unconfirmed => crate::fast::fast_status_message(
                self.settings.fast.enabled,
                &ui_state.provider,
                &ui_state.model,
                &capability,
                observation.as_ref(),
            ),
        }
    }
    pub(crate) fn refresh_fast_mode_state(&self, ui_state: &mut state::MissionControlState) {
        let capability = self.current_fast_request_state(ui_state);
        ui_state.refresh_fast_mode_state(self.settings.fast.enabled, &capability);
    }
}

#[cfg(test)]
pub(super) mod tests;
