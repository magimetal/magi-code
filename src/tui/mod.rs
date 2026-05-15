mod events;
mod input;
mod render;
pub(crate) mod state;
mod terminal;

use crate::{
    cli::{run_provider_once_streaming, ProviderRunOptions},
    commands::CommandRegistry,
    config::EffectiveConfig,
    instructions::InstructionFile,
    output::{ActivityEvent, ActivitySender, OutputEvent},
    sessions::{record_session_event, Session, SessionManager},
    shell::ShellState,
    skills::SkillDiscovery,
};
use anyhow::Result;
use crossbeam_channel::{bounded, Receiver, Sender, TrySendError};
use std::{path::PathBuf, sync::Arc, thread, time::Duration};

pub(crate) struct TuiSessionConfig {
    pub(crate) config: EffectiveConfig,
    pub(crate) instructions: Vec<InstructionFile>,
    pub(crate) skills: SkillDiscovery,
    pub(crate) commands: CommandRegistry,
    pub(crate) manager: SessionManager,
    pub(crate) active_session: Option<Session>,
    pub(crate) cwd: PathBuf,
}

#[derive(Debug, Clone)]
pub(crate) enum TuiEvent {
    Output(OutputEvent),
    Activity(ActivityEvent),
    Error(String),
    Done,
}

const CRITICAL_EVENT_TIMEOUT: Duration = Duration::from_millis(250);
const LOW_LATENCY_EVENT_POLL_INTERVAL: Duration = Duration::from_millis(5);

pub(crate) fn send_critical(sender: &Sender<TuiEvent>, event: TuiEvent) -> anyhow::Result<()> {
    sender
        .send_timeout(event, CRITICAL_EVENT_TIMEOUT)
        .map_err(|error| anyhow::anyhow!("tui event channel blocked or closed: {error}"))
}

pub(crate) fn send_best_effort(sender: &Sender<TuiEvent>, event: TuiEvent) {
    match sender.try_send(event) {
        Ok(()) | Err(TrySendError::Full(_)) => {}
        Err(TrySendError::Disconnected(_)) => {}
    }
}

pub(crate) fn run_tui(config: TuiSessionConfig) -> Result<()> {
    let _terminal = terminal::TerminalGuard::enter()?;
    let (sender, receiver) = bounded::<TuiEvent>(1024);
    let mut app = MissionControlApp::new(config, sender);
    app.run(receiver)
}

fn drain_tui_events(receiver: &Receiver<TuiEvent>, state: &mut state::MissionControlState) -> bool {
    let mut changed = false;
    while let Ok(event) = receiver.try_recv() {
        match event {
            TuiEvent::Output(event) => state.apply_output_event(&event),
            TuiEvent::Activity(event) => state.apply_activity_event(event),
            TuiEvent::Error(error) => state.status = error,
            TuiEvent::Done => state.status = "run complete".to_string(),
        }
        changed = true;
    }
    changed
}

struct MissionControlApp {
    config: EffectiveConfig,
    instructions: Vec<InstructionFile>,
    skills: SkillDiscovery,
    commands: CommandRegistry,
    state: ShellState,
    events: Sender<TuiEvent>,
}

impl MissionControlApp {
    fn new(config: TuiSessionConfig, events: Sender<TuiEvent>) -> Self {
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
            skills: config.skills,
            commands: config.commands,
            state,
            events,
        }
    }

    fn run(&mut self, receiver: Receiver<TuiEvent>) -> Result<()> {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(std::io::stdout()))?;
        let mut state = state::MissionControlState {
            status: format!(
                "Mission Control · {} commands · live bash stdout/stderr: follow-up",
                self.commands.list().len()
            ),
            focus_input: true,
            ..Default::default()
        };
        let mut needs_redraw = true;
        loop {
            if drain_tui_events(&receiver, &mut state) {
                needs_redraw = true;
            }
            if needs_redraw {
                terminal.draw(|frame| render::draw(frame, &state))?;
                needs_redraw = false;
            }
            if !crossterm::event::poll(LOW_LATENCY_EVENT_POLL_INTERVAL)? {
                continue;
            }
            if let crossterm::event::Event::Key(key) = crossterm::event::read()? {
                match input::handle_key(key, &mut state) {
                    input::InputAction::Submit(prompt) => self.submit(prompt),
                    input::InputAction::Exit => break,
                    input::InputAction::None => {}
                }
                needs_redraw = true;
            }
        }
        Ok(())
    }

    fn submit(&mut self, prompt: String) {
        if prompt.trim().is_empty() {
            return;
        }
        let sender = self.events.clone();
        let activity_sender: ActivitySender = Arc::new({
            let sender = sender.clone();
            move |event| match event {
                ActivityEvent::Delta { .. } => send_best_effort(&sender, TuiEvent::Activity(event)),
                ActivityEvent::Started { .. } | ActivityEvent::Finished { .. } => {
                    let _ = send_critical(&sender, TuiEvent::Activity(event));
                }
            }
        });
        let mut run_config = self
            .state
            .config
            .clone()
            .unwrap_or_else(|| self.config.clone());
        run_config.model = Some(self.state.model.clone());
        let auth_state = self.state.auth_state.clone();
        let session = self.state.current_session.clone();
        let cwd = self.state.cwd.clone();
        let instructions = self.instructions.clone();
        let skills = self.skills.clone();
        let skill_context = self.state.take_skill_context();
        if !auth_state.is_ready() {
            let message = format!("provider not configured for '{}'", auth_state.provider());
            let _ = record_session_event(
                session.as_ref(),
                &cwd,
                "diagnostic",
                serde_json::json!({"level":"error", "message": message}),
            );
            let _ = send_critical(&sender, TuiEvent::Error(message));
            return;
        }
        let _ = send_critical(&sender, TuiEvent::Error("running prompt…".to_string()));
        thread::spawn(move || {
            let mut sink = events::TuiOutputSink::new(sender.clone(), activity_sender);
            let result = run_provider_once_streaming(
                &run_config,
                &instructions,
                &skills,
                ProviderRunOptions {
                    prompt: &prompt,
                    skill_context,
                    session: session.as_ref(),
                    cwd: &cwd,
                    output_sink: Some(&mut sink),
                },
            );
            match result {
                Ok(_) => {
                    let _ = send_critical(&sender, TuiEvent::Done);
                }
                Err(error) => {
                    let _ = record_session_event(
                        session.as_ref(),
                        &cwd,
                        "diagnostic",
                        serde_json::json!({"level":"error", "message": error.to_string()}),
                    );
                    let _ = send_critical(&sender, TuiEvent::Error(error.to_string()));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn best_effort_drops_when_channel_is_full() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        sender.send(TuiEvent::Done).unwrap();
        send_best_effort(&sender, TuiEvent::Error("drop".to_string()));
        assert!(matches!(receiver.recv().unwrap(), TuiEvent::Done));
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn critical_reports_saturation_without_deadlock() {
        let (sender, _receiver) = bounded::<TuiEvent>(1);
        sender.send(TuiEvent::Done).unwrap();
        let error = send_critical(&sender, TuiEvent::Done)
            .unwrap_err()
            .to_string();
        assert!(error.contains("tui event channel blocked or closed"));
    }

    #[test]
    fn input_poll_interval_keeps_output_latency_bounded() {
        assert!(LOW_LATENCY_EVENT_POLL_INTERVAL <= Duration::from_millis(10));
    }

    #[test]
    fn drain_tui_events_applies_all_pending_events() {
        let (sender, receiver) = bounded::<TuiEvent>(8);
        sender
            .send(TuiEvent::Output(
                crate::output::OutputEvent::AssistantDelta {
                    text: "fast".to_string(),
                },
            ))
            .unwrap();
        sender.send(TuiEvent::Error("running".to_string())).unwrap();
        sender.send(TuiEvent::Done).unwrap();

        let mut state = state::MissionControlState::default();
        assert!(drain_tui_events(&receiver, &mut state));
        assert_eq!(state.transcript, vec!["assistant: fast".to_string()]);
        assert_eq!(state.status, "run complete");
        assert!(receiver.try_recv().is_err());
        assert!(!drain_tui_events(&receiver, &mut state));
    }
}
