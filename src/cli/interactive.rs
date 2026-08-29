use crate::{
    appearance::RuntimeAppearance,
    commands::CommandRegistry,
    config::{EffectiveConfig, Settings},
    output::{OutputMode, output_mode},
    sessions::{Session, SessionManager},
    shell::{ShellState, run_repl, run_tty_repl},
};
use anyhow::Result;
use std::{
    collections::HashSet,
    io::{self, IsTerminal, Write},
    sync::{Arc, Mutex},
};

#[allow(clippy::too_many_arguments)]
pub(super) fn run_interactive(
    config: EffectiveConfig,
    settings: Settings,
    instructions: Vec<crate::instructions::InstructionFile>,
    skills: crate::skills::SkillDiscovery,
    commands: CommandRegistry,
    manager: SessionManager,
    active_session: Option<Session>,
    cwd: std::path::PathBuf,
    herdr_reporter: Option<crate::herdr::HerdrReporter>,
    appearance: Option<&RuntimeAppearance>,
) -> Result<()> {
    let stdin = io::stdin();
    let stdin_is_tty = stdin.is_terminal();
    let stdout = io::stdout();
    let stdout_is_tty = stdout.is_terminal();
    let use_line_editor = stdin_is_tty && stdout_is_tty;
    let mode = appearance
        .map(RuntimeAppearance::output_mode)
        .unwrap_or_else(|| output_mode(stdout_is_tty, !config.no_color, stdout_is_tty));
    let model = config
        .model
        .clone()
        .unwrap_or_else(|| crate::providers::DEFAULT_CODEX_MODEL.to_string());
    let mut state = ShellState::new(
        manager,
        active_session,
        cwd.clone(),
        model,
        config.auth_state(),
    )
    .with_config(config.clone())
    .with_herdr_reporter(herdr_reporter);

    let profile_discovery =
        crate::subagents::profiles::discover_subagent_profiles(&config.paths.subagents);
    let mut prompt_context = InteractivePromptContext::new(
        &config,
        &instructions,
        &skills,
        settings,
        profile_discovery,
        state.runtime_config_revision(),
        mode,
        appearance,
    );
    if use_line_editor {
        let mut writer = stdout;
        run_tty_repl(
            &mut writer,
            &commands,
            &mut state,
            |state, prompt, writer| prompt_context.run(state, prompt, writer),
        )
    } else {
        let mut reader = stdin.lock();
        let mut writer = stdout.lock();
        run_repl(
            &mut reader,
            &mut writer,
            &commands,
            &mut state,
            |state, prompt, writer| prompt_context.run(state, prompt, writer),
        )
    }
}

struct InteractivePromptContext<'a> {
    fallback_config: &'a EffectiveConfig,
    instructions: &'a [crate::instructions::InstructionFile],
    skills: &'a crate::skills::SkillDiscovery,
    settings: Settings,
    disabled_tools: Arc<Mutex<HashSet<String>>>,
    disabled_subagent_profiles: Arc<Mutex<HashSet<String>>>,
    subagent_profile_discovery: crate::subagents::profiles::SubagentProfileDiscovery,
    observed_runtime_config_revision: u64,
    mode: OutputMode,
    appearance: Option<&'a RuntimeAppearance>,
    rich_header_rendered: bool,
}

impl<'a> InteractivePromptContext<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        fallback_config: &'a EffectiveConfig,
        instructions: &'a [crate::instructions::InstructionFile],
        skills: &'a crate::skills::SkillDiscovery,
        settings: Settings,
        subagent_profile_discovery: crate::subagents::profiles::SubagentProfileDiscovery,
        observed_runtime_config_revision: u64,
        mode: OutputMode,
        appearance: Option<&'a RuntimeAppearance>,
    ) -> Self {
        let disabled_tools = Arc::new(Mutex::new(
            crate::config::disabled_tool_names_from_settings(&settings)
                .into_iter()
                .collect(),
        ));
        let disabled_subagent_profiles = Arc::new(Mutex::new(
            crate::config::disabled_subagent_profile_names_from_settings(&settings)
                .into_iter()
                .collect(),
        ));
        Self {
            fallback_config,
            instructions,
            skills,
            settings,
            disabled_tools,
            disabled_subagent_profiles,
            subagent_profile_discovery,
            observed_runtime_config_revision,
            mode,
            appearance,
            rich_header_rendered: false,
        }
    }

    fn refresh_after_runtime_command(&mut self, state: &ShellState) -> Result<()> {
        let revision = state.runtime_config_revision();
        if revision == self.observed_runtime_config_revision {
            return Ok(());
        }
        let config = state.config.as_ref().unwrap_or(self.fallback_config);
        self.settings = crate::config::read_settings(&config.paths)?;
        self.disabled_tools = Arc::new(Mutex::new(
            crate::config::disabled_tool_names_from_settings(&self.settings)
                .into_iter()
                .collect(),
        ));
        self.disabled_subagent_profiles = Arc::new(Mutex::new(
            crate::config::disabled_subagent_profile_names_from_settings(&self.settings)
                .into_iter()
                .collect(),
        ));
        self.subagent_profile_discovery =
            crate::subagents::profiles::discover_subagent_profiles(&config.paths.subagents);
        self.observed_runtime_config_revision = revision;
        Ok(())
    }
    fn run<W: Write>(
        &mut self,
        state: &mut ShellState,
        prompt: &str,
        writer: &mut W,
    ) -> Result<String> {
        let prompt_order = state.next_prompt_order();

        self.refresh_after_runtime_command(state)?;
        let mut config = state
            .config
            .clone()
            .unwrap_or_else(|| self.fallback_config.clone());
        config.model = Some(state.model.clone());
        let mut sink = match self.appearance {
            Some(appearance) => super::CliOutputSink::with_appearance(writer, appearance),
            None => super::CliOutputSink::with_mode(writer, self.mode),
        }
        .suppress_session_header(self.rich_header_rendered);
        let title_notifier = state.session_title_notifier();
        let is_bash_mode = crate::bash_mode::parse_bash_mode_prompt(prompt).is_some();
        let result = if is_bash_mode {
            crate::agent::runner::run_bash_mode_once(
                &config,
                self.skills,
                crate::agent::runner::ProviderRunOptions {
                    settings: Some(self.settings.clone()),
                    prompt,
                    session: state.current_session.as_ref(),
                    cwd: &state.cwd,
                    output_sink: Some(&mut sink),
                    selected_primary_agent: None,
                    cancellation: None,
                    session_title_notifier: title_notifier.clone(),
                    herdr_reporter: state.herdr_reporter.clone(),

                    invocation_mode: crate::output::InvocationMode::Shell,
                    disabled_tools: Some(Arc::clone(&self.disabled_tools)),
                    disabled_subagent_profiles: Some(Arc::clone(&self.disabled_subagent_profiles)),
                    subagent_profile_discovery: Some(self.subagent_profile_discovery.clone()),
                    mcp: None,
                },
            )
        } else {
            if !config.can_prepare_provider_auth()? {
                crate::agent::report_preflight_blocked(
                    crate::output::InvocationMode::Shell,
                    state.herdr_reporter.clone(),
                );
                let message = format!(
                    "provider not configured for '{}'; run /login openai-codex or configure a custom provider with /login custom-provider",
                    state.auth_state.provider()
                );
                super::diagnostics::record_error(
                    state.current_session.as_ref(),
                    &state.cwd,
                    &message,
                )?;
                return Ok(message);
            }
            crate::agent::runner::run_provider_once_streaming(
                &config,
                self.instructions,
                self.skills,
                crate::agent::runner::ProviderRunOptions {
                    settings: Some(self.settings.clone()),
                    prompt,
                    session: state.current_session.as_ref(),
                    cwd: &state.cwd,
                    output_sink: Some(&mut sink),
                    selected_primary_agent: None,
                    cancellation: None,
                    session_title_notifier: title_notifier,
                    herdr_reporter: state.herdr_reporter.clone(),
                    invocation_mode: crate::output::InvocationMode::Shell,
                    disabled_tools: Some(Arc::clone(&self.disabled_tools)),
                    disabled_subagent_profiles: Some(Arc::clone(&self.disabled_subagent_profiles)),
                    subagent_profile_discovery: Some(self.subagent_profile_discovery.clone()),
                    mcp: None,
                },
            )
        };
        sink.finish_line()?;
        let observations = sink.drain_fast_observations();
        drop(sink);
        if matches!(self.mode, OutputMode::Rich(_)) {
            self.rich_header_rendered = true;
        }
        for (provider, model, observation) in observations {
            state.accept_fast_observation(
                &provider,
                &model,
                &observation.requested_service_tier,
                &observation.outcome,
                prompt_order,
                observation.request_sequence,
            );
        }
        match result {
            Ok(_) => Ok(String::new()),
            Err(error) => {
                if !is_bash_mode {
                    super::diagnostics::record_error(
                        state.current_session.as_ref(),
                        &state.cwd,
                        &error.to_string(),
                    )?;
                }
                Ok(error.to_string())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::{AuthState, McPaths},
        herdr::HerdrOwner,
        providers::OPENAI_CODEX_PROVIDER,
    };

    #[test]
    fn interactive_missing_auth_returns_actionable_message_and_persists_diagnostic() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let config = EffectiveConfig {
            provider: Some(OPENAI_CODEX_PROVIDER.to_string()),
            model: Some("model".to_string()),
            no_color: false,
            file_autocomplete_respects_gitignore: true,
            custom_providers: std::collections::BTreeMap::new(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            api_key: None,
            auth: None,
            paths: McPaths::from_root(temp.path().join("mc")),
        };
        let skills = crate::skills::SkillDiscovery::default();
        let (owner, lines) = HerdrOwner::new_for_test();
        let mut state = ShellState::new(
            manager,
            Some(session.clone()),
            temp.path().to_path_buf(),
            "model".to_string(),
            AuthState::Missing {
                provider: OPENAI_CODEX_PROVIDER.to_string(),
            },
        )
        .with_config(config.clone())
        .with_herdr_reporter(Some(owner.reporter()));
        let mut context = InteractivePromptContext::new(
            &config,
            &[],
            &skills,
            Settings::default(),
            Default::default(),
            state.runtime_config_revision(),
            OutputMode::Plain,
            None,
        );
        let mut output = Vec::new();

        let message = context.run(&mut state, "hello", &mut output).unwrap();

        assert!(message.contains("provider not configured for 'openai-codex'"));
        assert!(message.contains("run /login openai-codex"));
        assert!(output.is_empty());
        let events = session.read_events().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "diagnostic");
        assert_eq!(events[0].payload["level"], "error");
        assert_eq!(events[0].payload["message"], message);
        let statuses = lines
            .lock()
            .unwrap()
            .iter()
            .map(|line| {
                let value: serde_json::Value = serde_json::from_str(line).unwrap();
                (
                    value["params"]["state"].as_str().unwrap().to_string(),
                    value["params"]["message"].as_str().unwrap().to_string(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            statuses,
            vec![
                ("working".to_string(), "thinking".to_string()),
                ("blocked".to_string(), "needs attention".to_string()),
            ]
        );
    }

    #[test]
    fn interactive_bash_mode_bypasses_missing_auth_and_does_not_persist() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let config = EffectiveConfig {
            provider: Some(OPENAI_CODEX_PROVIDER.to_string()),
            model: Some("model".to_string()),
            no_color: false,
            file_autocomplete_respects_gitignore: true,
            custom_providers: std::collections::BTreeMap::new(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            api_key: None,
            auth: None,
            paths: McPaths::from_root(temp.path().join("mc")),
        };
        let skills = crate::skills::SkillDiscovery::default();
        let mut state = ShellState::new(
            manager,
            Some(session.clone()),
            temp.path().to_path_buf(),
            "model".to_string(),
            AuthState::Missing {
                provider: OPENAI_CODEX_PROVIDER.to_string(),
            },
        )
        .with_config(config.clone());
        let mut context = InteractivePromptContext::new(
            &config,
            &[],
            &skills,
            Settings::default(),
            Default::default(),
            state.runtime_config_revision(),
            OutputMode::Plain,
            None,
        );
        let mut output = Vec::new();

        let message = context.run(&mut state, "!printf hi", &mut output).unwrap();

        assert_eq!(message, "");
        let rendered = String::from_utf8(output).unwrap();
        assert!(rendered.contains("hi"), "{rendered}");
        let events = session.read_events().unwrap();
        assert!(events.is_empty(), "events: {events:?}");
    }

    #[test]
    fn interactive_settings_refresh_only_after_runtime_command_boundary() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let config = EffectiveConfig {
            provider: Some(OPENAI_CODEX_PROVIDER.to_string()),
            model: Some("model".to_string()),
            no_color: false,
            file_autocomplete_respects_gitignore: true,
            custom_providers: std::collections::BTreeMap::new(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            api_key: None,
            auth: None,
            paths: paths.clone(),
        };
        let manager = SessionManager::new(temp.path().join("sessions"));
        let mut state = ShellState::new(
            manager,
            None,
            temp.path().to_path_buf(),
            "model".to_string(),
            AuthState::Missing {
                provider: OPENAI_CODEX_PROVIDER.to_string(),
            },
        )
        .with_config(config.clone());
        let skills = crate::skills::SkillDiscovery::default();
        let mut context = InteractivePromptContext::new(
            &config,
            &[],
            &skills,
            Settings::default(),
            Default::default(),
            state.runtime_config_revision(),
            OutputMode::Plain,
            None,
        );
        let mut changed = Settings::default();
        changed.tools.disabled.push("bash".to_string());
        crate::config::write_settings(&paths, &changed).unwrap();

        context.refresh_after_runtime_command(&state).unwrap();
        assert!(context.disabled_tools.lock().unwrap().is_empty());

        state.bump_runtime_config_revision();
        context.refresh_after_runtime_command(&state).unwrap();
        assert!(context.disabled_tools.lock().unwrap().contains("bash"));
    }
}
