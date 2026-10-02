mod subagent_prompt;
use super::*;
use crate::tui::sessions::commands::HistoryReload;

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
        redraw_requested |= self.reap_session_loading(&mut drain_outcome.result, ui_state);
        redraw_requested |= self.reap_auth_worker(ui_state);
        redraw_requested |= self.reconcile_system_prompt_worker(ui_state);
        redraw_requested |= self.reap_panel_layout_persistence(ui_state);
        redraw_requested |= self.poll_workspaces(ui_state);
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
        if self.pending_session_switch.is_some() {
            return false;
        }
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
    workspaces: workspaces::WorkspacesRuntime,
    side: side::SideRuntime,
    parked_sessions: std::collections::BTreeMap<
        crate::workspaces::ActiveInstanceId,
        session_runtime::ParkedSession,
    >,
    instance_id: crate::workspaces::ActiveInstanceId,
    last_polled_session: Option<crate::workspaces::ActiveInstanceId>,
    image_cell_pixels: Option<(u16, u16)>,
    pub(in crate::tui) session_events: Sender<TuiEvent>,
    pub(in crate::tui) session_receiver: Receiver<TuiEvent>,
    diff_worker: crate::tui::diff::worker::DiffWorker,
    release_notes: crate::tui::release_notes::WelcomeReleaseNotes,
    release_notes_eligible: bool,
    update_restart_launch: bool,
    update_checks: crate::updates::UpdateChecks,
    pub(crate) update_restart: Option<crate::updates::RestartContext>,
    pub(crate) config: EffectiveConfig,
    default_config: EffectiveConfig,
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
    runtime_attachment: Option<Arc<crate::sessions::RuntimeAttachment>>,
    session_setup: session_setup::SessionSetupPersistence,
    pub(crate) events: Sender<TuiEvent>,
    pub(crate) active_run: bool,
    pub(crate) last_steering_pending_count: usize,
    pub(in crate::tui) worker: Option<WorkerState>,
    startup_cancel: Arc<AtomicBool>,
    #[cfg(test)]
    pub(crate) worker_start_gate: Option<Arc<std::sync::Barrier>>,
    startup_critical_event_sent: Arc<AtomicBool>,
    pub(crate) model_catalog_loading: bool,
    model_catalog_worker: Option<JoinHandle<()>>,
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
    session_preferences: Option<crate::sessions::preferences::SessionPreferences>,
    session_title: Option<String>,
    preference_save_worker: Option<completion_worker::CompletionWorker<()>>,
    next_session_preview_request_id: u64,
    active_session_preview: Option<PendingSessionPreview>,
    next_session_switch_request_id: u64,
    queued_session_preview: Option<String>,
    pending_session_switch: Option<PendingSessionSwitch>,
    session_load: session_loading::SessionLoading,
    fast_mode_persistence: fast_mode_persistence::FastModePersistenceRuntime,
    settings_persistence: settings_persistence::SettingsPersistenceRuntime,
    panel_layout_persistence: panel_layout_persistence::PanelLayoutPersistenceRuntime,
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
mod history_reload;
mod panel_layout_persistence;
mod session_loading;
mod session_maintenance;
mod session_setup;
mod settings_persistence;
mod system_prompt;
mod workspaces;
use fast_mode_persistence::FastModePersistenceRuntime;
mod display_reducer;
mod export;
mod modals;
mod preferences;
mod reducer;
mod rewind;
mod run_loop;
mod session_runtime;
mod side;
mod startup;
mod submit;
mod theme;
mod updates;
mod workers;
use startup::PendingStartupPrompt;

impl MissionControlApp {
    fn apply_ui_error(ui_state: &mut state::MissionControlState, error: impl std::fmt::Display) {
        let message = error.to_string();
        let _ = apply_worker_final_event(ui_state, WorkerFinalEvent::Error(message));
    }
    pub(crate) fn new(config: TuiSessionConfig, events: Sender<TuiEvent>) -> Self {
        let config = config;
        let (session_events, session_receiver) = bounded(1024);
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
        let mut state = ShellState::new(
            config.manager,
            config.active_session,
            config.cwd,
            model,
            config.config.auth_state(),
        )
        .with_config(config.config.clone())
        .with_herdr_reporter(herdr_reporter);
        let instance_id = config
            .config
            .paths
            .instance
            .as_ref()
            .map(|instance| instance.instance_id.clone())
            .unwrap_or_else(crate::workspaces::ActiveInstanceId::generate);
        let (runtime_attachment, attachment_error) =
            match session_runtime::admit_runtime(&mut state) {
                Ok(attachment) => (attachment, None),
                Err(error) => (None, Some(error.to_string())),
            };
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
            default_config: config.config.clone(),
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
            runtime_attachment,
            session_setup: Default::default(),
            events,
            side,
            workspaces: Default::default(),
            parked_sessions: Default::default(),
            instance_id,
            last_polled_session: None,
            image_cell_pixels: None,
            session_events,
            session_receiver,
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
            model_catalog_worker: None,
            steering: crate::agent::steering::AgentSteering::new(),
            disabled_tools: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::HashSet::new(),
            )),
            disabled_subagent_profiles: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::HashSet::new(),
            )),
            mcp: None,
            startup_readiness: if attachment_error.is_some() {
                StartupReadiness::Failed
            } else {
                StartupReadiness::Loading
            },
            startup_failure: attachment_error,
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
            session_preferences: None,
            session_title: None,
            preference_save_worker: None,
            diff_worker: crate::tui::diff::worker::DiffWorker::default(),
            next_session_preview_request_id: 0,
            active_session_preview: None,
            queued_session_preview: None,
            next_rewind_request_id: 0,
            pending_rewind: None,
            rewind_workers: Vec::new(),
            next_session_switch_request_id: 0,
            pending_session_switch: None,
            session_load: session_loading::SessionLoading::default(),
            fast_mode_persistence: FastModePersistenceRuntime::new(),
            settings_persistence: settings_persistence::SettingsPersistenceRuntime::default(),
            panel_layout_persistence:
                panel_layout_persistence::PanelLayoutPersistenceRuntime::default(),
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
        let paths = self.config.paths.clone();
        match completion_worker::CompletionWorker::spawn(
            "magi-footer-branch",
            self.session_events.clone(),
            move || {
                Ok(TuiEvent::FooterGitBranchLoaded {
                    request_id,
                    branch: crate::tui::sessions::commands::runtime_git_branches(&paths, &cwd),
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
            let committed_reload = matches!(result, Ok(loaded) if matches!(loaded.reload, Some(HistoryReload::Committed { .. })));
            if !committed_reload && self.pending_export.is_some() {
                ui_state.status =
                    "session export is in progress; session switch canceled".to_string();
                changed = true;
                continue;
            }
            match result {
                Ok(loaded) => {
                    if !committed_reload
                        && (self.session_generation != pending.generation
                            || self.state.active_session_id() == Some(session_id.as_str()))
                    {
                        ui_state.status =
                            "session switch result ignored; state changed".to_string();
                        changed = true;
                        continue;
                    }
                    if let Some(reload) = &loaded.reload {
                        match reload {
                            HistoryReload::Prepared => {
                                if let Err(error) =
                                    self.commit_history_reload(loaded.clone(), pending, ui_state)
                                {
                                    Self::apply_ui_error(ui_state, error);
                                }
                                changed = true;
                                continue;
                            }
                            HistoryReload::Committed {
                                attachment,
                                context,
                            } => {
                                self.apply_history_reload(
                                    loaded,
                                    attachment.clone(),
                                    context.clone(),
                                );
                            }
                        }
                        ui_state.reset_for_new_session();
                        ui_state.runtime_event_identity = Some(self.runtime_event_identity());
                    } else {
                        preserve_critical_tui_events(receiver, &mut self.pending_critical_events);
                        let shell = ShellState::new(
                            self.state.session_manager.clone(),
                            Some(loaded.session.clone()),
                            self.state.cwd.clone(),
                            self.default_config.model.clone().unwrap_or_default(),
                            self.default_config.auth_state(),
                        )
                        .with_config(self.default_config.clone())
                        .with_herdr_reporter(self.state.herdr_reporter.clone());
                        let runtime = if let Some(loaded) = loaded.runtime.clone() {
                            session_runtime::SessionRuntime::from_loaded(self, shell, loaded)
                        } else {
                            session_runtime::SessionRuntime::new(self, shell, None)
                        };
                        let runtime = match runtime {
                            Ok(runtime) => runtime,
                            Err(error) => {
                                Self::apply_ui_error(ui_state, error);
                                changed = true;
                                continue;
                            }
                        };
                        let mut destination_ui = self.initial_ui_state(self.image_cell_pixels);
                        destination_ui.clear_prompt_input();
                        self.activate_session_runtime(runtime, destination_ui, ui_state);
                    }
                    apply_session_hydration_snapshot(ui_state, loaded.snapshot.clone());
                    if loaded.reload.is_none() || loaded.preferences.is_some() {
                        self.restore_session_preferences(ui_state, loaded.preferences.clone());
                    }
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
                    self.session_title = loaded.latest_title.clone();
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

#[cfg(test)]
mod test_support;
#[cfg(test)]
pub(crate) use test_support::*;
