use super::*;

struct TestClipboard {
    succeed: bool,
    copied: Vec<String>,
}

impl input::clipboard::ClipboardWriter for TestClipboard {
    fn copy(&mut self, text: &str) -> anyhow::Result<()> {
        self.copied.push(text.to_string());
        if self.succeed {
            Ok(())
        } else {
            Err(anyhow::anyhow!("clipboard unavailable"))
        }
    }
}

pub(super) use crate::tui::tests::support::{test_area, test_paths};

pub(super) fn test_app(temp: &tempfile::TempDir, sender: Sender<TuiEvent>) -> MissionControlApp {
    test_app_with_initial_prompt(temp, sender, None)
}

pub(super) fn test_app_with_initial_prompt(
    temp: &tempfile::TempDir,
    sender: Sender<TuiEvent>,
    initial_prompt: Option<String>,
) -> MissionControlApp {
    test_app_with_launch(temp, sender, initial_prompt, None, false)
}

fn test_app_with_launch(
    temp: &tempfile::TempDir,
    sender: Sender<TuiEvent>,
    initial_prompt: Option<String>,
    active_session: Option<crate::sessions::Session>,
    resumed_session: bool,
) -> MissionControlApp {
    let mut app = MissionControlApp::new(
        TuiSessionConfig {
            config: EffectiveConfig {
                provider: Some("openai".to_string()),
                model: Some("test-model".to_string()),
                no_color: false,
                file_autocomplete_respects_gitignore: true,
                custom_providers: std::collections::BTreeMap::new(),
                thinking_level: crate::thinking::ThinkingLevel::Default,
                auth: None,
                paths: test_paths(temp.path()),
            },
            settings: crate::config::Settings::default(),
            appearance: crate::appearance::RuntimeAppearance::default(),
            theme_cli_override: false,
            initial_prompt,
            instructions: Vec::new(),
            discovered_skills: SkillDiscovery::default(),
            skills: SkillDiscovery::default(),
            commands: CommandRegistry::mvp(),
            manager: SessionManager::new(temp.path().join("sessions")),
            active_session,
            resumed_session,
            update_restart: false,
            cwd: temp.path().to_path_buf(),
            herdr_reporter: None,
        },
        sender,
    );
    app.startup_readiness = StartupReadiness::Ready;
    app
}
pub(super) fn action_context<'a, C: input::clipboard::ClipboardWriter + 'a>(
    receiver: &'a Receiver<TuiEvent>,
    autocomplete_candidates: &'a mut Vec<state::AutocompleteCandidate>,
    clipboard: &'a mut C,
) -> actions::ActionContext<'a> {
    actions::ActionContext {
        receiver,
        autocomplete_candidates,
        clipboard,
        last_area: ratatui::layout::Rect::new(0, 0, 100, 30),
    }
}

pub(super) fn test_startup_critical() -> TuiStartupCritical {
    TuiStartupCritical {
        update_restart_history: None,
        disabled_tools: std::collections::HashSet::new(),
        disabled_subagent_profiles: std::collections::HashSet::new(),
        skills: SkillDiscovery::default(),
        subagent_profile_discovery: crate::subagents::profiles::SubagentProfileDiscovery::default(),
        primary_agent_discovery: crate::primary_agents::PrimaryAgentProfileDiscovery::default(),
        selected_primary_agent: None,
        subagent_card_rows: crate::config::DEFAULT_TUI_SUBAGENT_CARD_ROWS,
        mcp: None,
    }
}
fn process_test_post_drain(
    app: &mut MissionControlApp,
    ui_state: &mut state::MissionControlState,
    receiver: &Receiver<TuiEvent>,
    input_events: &TerminalInputBridge,
    drain_budget_state: &mut DrainLoopBudgetState,
    drain_outcome: &mut DrainOutcome,
) {
    let mut autocomplete_candidates = Vec::new();
    let mut pending_input_events = VecDeque::new();
    app.process_post_drain(
        ui_state,
        drain_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver,
            input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();
}

fn finish_settings_save(app: &mut MissionControlApp, ui: &mut state::MissionControlState) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.settings_persistence.is_pending() {
        app.reap_settings_persistence_worker(ui);
        assert!(Instant::now() < deadline, "settings worker did not finish");
        thread::sleep(Duration::from_millis(1));
    }
}

use std::sync::Mutex;
mod delivery;
mod prompt_input;
mod sessions;
mod settings;
mod startup;
mod workers;
