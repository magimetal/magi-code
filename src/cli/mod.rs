use crate::{
    agent::AgentSession,
    commands::CommandRegistry,
    config::{
        load_context_budget, CliConfigOverrides, EffectiveConfig, McPaths, ProviderCredential,
    },
    instructions::discover_agents,
    output::{output_mode, CliRenderer, OutputEvent, OutputMode, OutputRenderer},
    providers::{
        OpenAiCodexProvider, OpenAiResponsesProvider, ProviderSelection, ReqwestHttpTransport,
        OPENAI_CODEX_PROVIDER, OPENAI_PROVIDER,
    },
    sessions::{record_session_event, Session, SessionManager},
    shell::{run_repl, run_tty_repl, ShellState},
    skills::{discover_skills, SkillRoots},
    tui::TuiSessionConfig,
};
use anyhow::Result;
use clap::Parser;
use serde_json::json;
use std::{
    env,
    io::{self, IsTerminal, Write},
    path::Path,
    sync::Arc,
};

struct CliOutputSink<'a, W: Write> {
    renderer: CliRenderer<'a, W>,
    suppress_session_header: bool,
}

impl<'a, W: Write> CliOutputSink<'a, W> {
    fn new(writer: &'a mut W) -> Self {
        Self::with_mode(writer, OutputMode::Plain)
    }

    fn with_mode(writer: &'a mut W, mode: OutputMode) -> Self {
        Self {
            renderer: CliRenderer::new(writer, mode),
            suppress_session_header: false,
        }
    }

    fn suppress_session_header(mut self, suppress: bool) -> Self {
        self.suppress_session_header = suppress;
        self
    }

    fn finish_line(&mut self) -> Result<()> {
        self.renderer.finish()
    }
}

impl<W: Write> crate::agent::AgentOutputSink for CliOutputSink<'_, W> {
    fn assistant_delta(&mut self, text: &str) -> Result<()> {
        self.renderer.render(&OutputEvent::AssistantDelta {
            text: text.to_string(),
        })
    }

    fn output_event(&mut self, event: OutputEvent) -> Result<()> {
        if self.suppress_session_header && matches!(event, OutputEvent::SessionHeader { .. }) {
            return Ok(());
        }
        self.renderer.render(&event)
    }

    fn tool_block(&mut self, block: &str) -> Result<()> {
        self.renderer.render_tool_block(block)
    }
}

#[derive(Debug, Parser)]
#[command(name = "magi-code", about = "Local CLI coding agent MVP foundation")]
pub struct CliArgs {
    #[arg(long, help = "Run a single prompt and print the assistant response")]
    pub print: bool,

    #[arg(
        long,
        help = "Launch the opt-in Mission Control TUI for interactive terminal sessions"
    )]
    pub tui: bool,

    #[arg(long, help = "Override model name")]
    pub model: Option<String>,

    #[arg(long, help = "Override provider name")]
    pub provider: Option<String>,

    #[arg(long, help = "Override provider API key for this process")]
    pub api_key: Option<String>,

    #[arg(long, help = "Do not create or attach to a session")]
    pub no_session: bool,

    #[arg(long = "continue", help = "Continue the most recent session")]
    pub continue_session: bool,

    #[arg(long, value_name = "SESSION_ID", help = "Resume a specific session")]
    pub resume: Option<String>,

    #[arg(value_name = "PROMPT", trailing_var_arg = true)]
    pub prompt: Vec<String>,
}

pub fn run(args: CliArgs) -> Result<()> {
    let cwd = env::current_dir()?;
    validate_tui_launch(&args)?;
    let paths = McPaths::resolve()?;
    paths.ensure_runtime_dirs()?;
    let config = EffectiveConfig::load(
        paths.clone(),
        CliConfigOverrides {
            provider: args.provider.clone(),
            model: args.model.clone(),
            api_key: args.api_key.clone(),
        },
    )?;
    let instructions = discover_agents(&paths.user_agents, &cwd)?;
    let skill_roots = SkillRoots::from_paths(&paths.root, &cwd);
    let skills = discover_skills(&skill_roots);
    let commands = CommandRegistry::mvp(&skills.skills);

    let manager = SessionManager::new(paths.sessions.clone());
    let active_session = if args.no_session {
        None
    } else if let Some(id) = args.resume {
        let session = manager.open(id)?;
        if !session.path.exists() {
            anyhow::bail!("session does not exist: {}", session.id);
        }
        Some(session)
    } else if args.continue_session {
        match manager.most_recent()? {
            Some(session) => Some(session),
            None => Some(manager.create()?),
        }
    } else {
        Some(manager.create()?)
    };

    if args.print || !args.prompt.is_empty() {
        run_print_mode(
            &config,
            &instructions,
            &skills,
            &args.prompt,
            active_session.as_ref(),
            &cwd,
        )?;
        return Ok(());
    }

    if args.tui {
        return crate::tui::run_tui(TuiSessionConfig {
            config,
            instructions,
            skills,
            commands,
            manager,
            active_session,
            cwd,
        });
    }

    print_summary(
        &cwd,
        &config,
        &instructions,
        &skills,
        &commands,
        active_session.as_ref().map(|session| session.id.as_str()),
        &args.prompt,
    );
    run_interactive(
        config,
        instructions,
        skills,
        commands,
        manager,
        active_session,
        cwd,
    )
}

fn validate_tui_launch(args: &CliArgs) -> Result<()> {
    if !args.tui {
        return Ok(());
    }
    if args.print {
        anyhow::bail!("--tui cannot be combined with --print; use one mode per invocation");
    }
    if !args.prompt.is_empty() {
        anyhow::bail!("--tui does not support trailing PROMPT arguments in the Phase 4 MVP; launch --tui and type the prompt in Mission Control");
    }
    let stdin_is_tty = io::stdin().is_terminal();
    let stdout_is_tty = io::stdout().is_terminal();
    if !stdin_is_tty || !stdout_is_tty {
        anyhow::bail!("--tui requires both stdin and stdout to be TTYs; use classic mode or --print for pipes/non-interactive use");
    }
    Ok(())
}

fn run_print_mode(
    config: &EffectiveConfig,
    instructions: &[crate::instructions::InstructionFile],
    skills: &crate::skills::SkillDiscovery,
    prompt: &[String],
    session: Option<&Session>,
    cwd: &Path,
) -> Result<()> {
    let prompt = prompt.join(" ");
    if prompt.trim().is_empty() {
        anyhow::bail!("print mode requires a prompt");
    }
    if !config.auth_state().is_ready() {
        let error = crate::config::ConfigError::MissingAuth {
            provider: config.provider_id().to_string(),
        };
        record_session_event(
            session,
            cwd,
            "diagnostic",
            json!({"level":"error", "message": error.to_string()}),
        )?;
        return Err(error.into());
    }
    let stdout = io::stdout();
    let mut writer = stdout.lock();
    run_print_mode_streaming_with_runner(&mut writer, session, cwd, |session, cwd, sink| {
        run_provider_once_streaming(
            config,
            instructions,
            skills,
            ProviderRunOptions {
                prompt: &prompt,
                skill_context: None,
                session,
                cwd,
                output_sink: Some(sink),
            },
        )
    })
    .map(|_| ())
}

fn run_print_mode_streaming_with_runner<W: Write>(
    writer: &mut W,
    session: Option<&Session>,
    cwd: &Path,
    runner: impl FnOnce(
        Option<&Session>,
        &Path,
        &mut dyn crate::agent::AgentOutputSink,
    ) -> Result<crate::agent::AgentRunOutput>,
) -> Result<crate::agent::AgentRunOutput> {
    let mut sink = CliOutputSink::new(writer);
    let result =
        run_print_mode_with_runner(session, cwd, |session, cwd| runner(session, cwd, &mut sink));
    sink.finish_line()?;
    result
}

fn run_print_mode_with_runner(
    session: Option<&Session>,
    cwd: &Path,
    runner: impl FnOnce(Option<&Session>, &Path) -> Result<crate::agent::AgentRunOutput>,
) -> Result<crate::agent::AgentRunOutput> {
    match runner(session, cwd) {
        Ok(output) => Ok(output),
        Err(error) => {
            record_session_event(
                session,
                cwd,
                "diagnostic",
                json!({"level":"error", "message": error.to_string()}),
            )?;
            Err(error)
        }
    }
}

pub(crate) struct ProviderRunOptions<'a, 'sink> {
    pub(crate) prompt: &'a str,
    pub(crate) skill_context: Option<String>,
    pub(crate) session: Option<&'a Session>,
    pub(crate) cwd: &'a Path,
    pub(crate) output_sink: Option<&'sink mut dyn crate::agent::AgentOutputSink>,
}

pub(crate) fn run_provider_once_streaming(
    config: &EffectiveConfig,
    instructions: &[crate::instructions::InstructionFile],
    skills: &crate::skills::SkillDiscovery,
    mut options: ProviderRunOptions<'_, '_>,
) -> Result<crate::agent::AgentRunOutput> {
    let selection = ProviderSelection::from_config(config)?;
    if !matches!(
        selection.provider.as_str(),
        OPENAI_PROVIDER | OPENAI_CODEX_PROVIDER
    ) {
        anyhow::bail!(
            "unsupported provider '{}'; supported providers: '{}', '{}'",
            selection.provider,
            OPENAI_PROVIDER,
            OPENAI_CODEX_PROVIDER
        );
    }
    let auth = config.require_auth()?;
    let context_budget = load_context_budget(config)?;
    let model = selection.model.clone();
    let agent = AgentSession::new(model.clone(), instructions, skills)
        .with_provider_id(selection.provider.clone())
        .with_extra_context(options.skill_context.unwrap_or_default())
        .with_context_budget(context_budget)
        .with_context_cache_dir(config.paths.cache.clone());
    if let Some(sink) = options.output_sink.as_deref_mut() {
        sink.output_event(OutputEvent::SessionHeader {
            session_id: options.session.map(|session| session.id.clone()),
            model,
            cwd: options.cwd.to_path_buf(),
        })?;
    }
    let provider: Arc<dyn crate::providers::Provider> = match (selection.provider.as_str(), auth) {
        (OPENAI_PROVIDER, ProviderCredential::ApiKey { key }) => {
            Arc::new(OpenAiResponsesProvider::new(
                selection.model,
                key,
                ReqwestHttpTransport,
            ))
        }
        (OPENAI_CODEX_PROVIDER, ProviderCredential::OAuth { access, account_id }) => Arc::new(
            OpenAiCodexProvider::new(selection.model, access, account_id, ReqwestHttpTransport),
        ),
        (OPENAI_CODEX_PROVIDER, ProviderCredential::ApiKey { .. }) => anyhow::bail!(
            "provider 'openai-codex' requires provider-keyed OAuth auth; refusing to send API-key/runtime token to Codex transport"
        ),
        (OPENAI_PROVIDER, ProviderCredential::OAuth { .. }) => anyhow::bail!(
            "provider 'openai' requires an API key; refusing to send Codex OAuth token to api.openai.com"
        ),
        _ => unreachable!("provider support checked above"),
    };
    let base_tools = crate::tools::ToolRuntime::new(options.cwd)?;
    let subagent_config = crate::subagents::SubagentRunConfig {
        parent_agent: agent.clone(),
        provider: Arc::clone(&provider),
        parent_tools: base_tools.clone(),
        parent_cwd: options.cwd.to_path_buf(),
        sessions_root: options
            .session
            .and_then(|active| active.path.parent().map(std::path::Path::to_path_buf)),
        depth: 0,
        parent_activity_id: None,
        activity_sender: None,
    };
    let tools = base_tools.with_parallel_subagents(move |arguments, context| {
        let mut config = subagent_config.clone();
        config.parent_activity_id = context.parent_activity_id;
        config.activity_sender = context.activity_sender;
        crate::subagents::dispatch_parallel_subagents(arguments, config)
    });
    agent.run_print_with_tools_streaming_output(
        provider.as_ref(),
        options.prompt,
        Some(&tools),
        options.session,
        options.cwd,
        options.output_sink,
    )
}

fn run_interactive(
    config: EffectiveConfig,
    instructions: Vec<crate::instructions::InstructionFile>,
    skills: crate::skills::SkillDiscovery,
    commands: CommandRegistry,
    manager: SessionManager,
    active_session: Option<Session>,
    cwd: std::path::PathBuf,
) -> Result<()> {
    let stdin = io::stdin();
    let stdin_is_tty = stdin.is_terminal();
    let stdout = io::stdout();
    let stdout_is_tty = stdout.is_terminal();
    let no_color = env::var_os("NO_COLOR").is_some();
    let use_line_editor = stdin_is_tty && stdout_is_tty && !no_color;
    let mode = output_mode(stdout_is_tty, no_color);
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
    .with_config(config.clone());
    let mut prompt_context = InteractivePromptContext {
        fallback_config: &config,
        instructions: &instructions,
        skills: &skills,
        mode,
        rich_header_rendered: false,
    };
    if use_line_editor {
        let mut writer = stdout;
        run_tty_repl(
            &mut writer,
            &commands,
            &mut state,
            &skills,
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
            &skills,
            |state, prompt, writer| prompt_context.run(state, prompt, writer),
        )
    }
}

struct InteractivePromptContext<'a> {
    fallback_config: &'a EffectiveConfig,
    instructions: &'a [crate::instructions::InstructionFile],
    skills: &'a crate::skills::SkillDiscovery,
    mode: OutputMode,
    rich_header_rendered: bool,
}

impl InteractivePromptContext<'_> {
    fn run<W: Write>(
        &mut self,
        state: &mut ShellState,
        prompt: &str,
        writer: &mut W,
    ) -> Result<String> {
        let mut config = state
            .config
            .clone()
            .unwrap_or_else(|| self.fallback_config.clone());
        config.model = Some(state.model.clone());
        if !state.auth_state.is_ready() {
            let message = format!(
                "provider not configured for '{}'; set --api-key/MC_API_KEY runtime override, provider-keyed ~/.mc/auth.json, or OPENAI_API_KEY for provider 'openai'",
                state.auth_state.provider()
            );
            record_session_event(
                state.current_session.as_ref(),
                &state.cwd,
                "diagnostic",
                json!({"level":"error", "message": message}),
            )?;
            return Ok(message);
        }
        let skill_context = state.take_skill_context();
        let mut sink = CliOutputSink::with_mode(writer, self.mode)
            .suppress_session_header(self.rich_header_rendered);
        let result = run_provider_once_streaming(
            &config,
            self.instructions,
            self.skills,
            ProviderRunOptions {
                prompt,
                skill_context,
                session: state.current_session.as_ref(),
                cwd: &state.cwd,
                output_sink: Some(&mut sink),
            },
        );
        sink.finish_line()?;
        if matches!(self.mode, OutputMode::Rich(_)) {
            self.rich_header_rendered = true;
        }
        match result {
            Ok(_) => Ok(String::new()),
            Err(error) => {
                record_session_event(
                    state.current_session.as_ref(),
                    &state.cwd,
                    "diagnostic",
                    json!({"level":"error", "message": error.to_string()}),
                )?;
                Ok(error.to_string())
            }
        }
    }
}

fn print_summary(
    cwd: &Path,
    config: &EffectiveConfig,
    instructions: &[crate::instructions::InstructionFile],
    skills: &crate::skills::SkillDiscovery,
    commands: &CommandRegistry,
    session_id: Option<&str>,
    prompt: &[String],
) {
    println!("magi-code MVP foundation");
    println!("cwd: {}", cwd.display());
    println!("mc_home: {}", config.paths.root.display());
    println!(
        "provider: {}",
        config.provider.as_deref().unwrap_or(OPENAI_CODEX_PROVIDER)
    );
    println!(
        "model: {}",
        config
            .model
            .as_deref()
            .unwrap_or(crate::providers::DEFAULT_CODEX_MODEL)
    );
    println!(
        "auth: {}",
        if config.auth_state().is_ready() {
            "<set>"
        } else {
            "<unset>"
        }
    );
    println!("session: {}", session_id.unwrap_or("<disabled>"));
    println!("instructions_loaded: {}", instructions.len());
    println!("skills_loaded: {}", skills.skills.len());
    println!("skill_diagnostics: {}", skills.diagnostics.len());
    println!("commands_registered: {}", commands.list().len());
    if !prompt.is_empty() {
        println!("prompt: {}", prompt.join(" "));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{Provider, ProviderEvent, ProviderRequest, ToolCall};
    use std::sync::Mutex;
    use tempfile::TempDir;

    struct ScriptedProvider {
        responses: Mutex<Vec<Vec<ProviderEvent>>>,
    }

    impl ScriptedProvider {
        fn new(responses: Vec<Vec<ProviderEvent>>) -> Self {
            Self {
                responses: Mutex::new(responses.into_iter().rev().collect()),
            }
        }
    }

    impl Provider for ScriptedProvider {
        fn stream(
            &self,
            _request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent),
        ) -> anyhow::Result<()> {
            let events = self.responses.lock().unwrap().pop().unwrap_or_default();
            for event in events {
                on_event(event);
            }
            Ok(())
        }
    }

    #[test]
    fn tui_launch_rejects_print_and_trailing_prompt_before_tty_gate() {
        let args = CliArgs::parse_from(["magi-code", "--tui", "--print"]);
        let err = validate_tui_launch(&args).unwrap_err().to_string();
        assert!(err.contains("--tui cannot be combined with --print"));

        let args = CliArgs::parse_from(["magi-code", "--tui", "hello"]);
        let err = validate_tui_launch(&args).unwrap_err().to_string();
        assert!(err.contains("does not support trailing PROMPT"));
    }

    #[test]
    fn print_mode_successful_provider_prompt_does_not_duplicate_session_events() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("hello".to_string()),
            ProviderEvent::Done,
        ]]);
        let agent = AgentSession::new("model", &[], &crate::skills::SkillDiscovery::default());

        let output = run_print_mode_with_runner(Some(&session), temp.path(), |session, cwd| {
            agent.run_print_with_tools(&provider, "say hi", None, session, cwd)
        })
        .unwrap();

        assert_eq!(output.text, "hello");
        let events = session.read_events().unwrap();
        let user_inputs = events
            .iter()
            .filter(|event| event.event_type == "user_input")
            .count();
        let assistant_outputs = events
            .iter()
            .filter(|event| event.event_type == "assistant_output")
            .count();
        assert_eq!(user_inputs, 1);
        assert_eq!(assistant_outputs, 1);
        assert_eq!(events[0].event_type, "user_input");
        assert_eq!(events.last().unwrap().event_type, "assistant_output");
    }

    #[test]
    fn print_mode_streams_without_duplicate_final_output() {
        let temp = TempDir::new().unwrap();
        let provider = ScriptedProvider::new(vec![vec![
            ProviderEvent::TextDelta("hel".to_string()),
            ProviderEvent::TextDelta("lo".to_string()),
            ProviderEvent::Done,
        ]]);
        let agent = AgentSession::new("model", &[], &crate::skills::SkillDiscovery::default());
        let mut output = Vec::new();

        let run_output = run_print_mode_streaming_with_runner(
            &mut output,
            None,
            temp.path(),
            |session, cwd, sink| {
                agent.run_print_with_tools_streaming_output(
                    &provider,
                    "say hi",
                    None,
                    session,
                    cwd,
                    Some(sink),
                )
            },
        )
        .unwrap();

        assert_eq!(run_output.text, "hello");
        assert_eq!(String::from_utf8(output).unwrap(), "hello\n");
    }

    #[test]
    fn print_mode_streams_visible_read_tool_block() {
        let temp = TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_1".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"file.txt"}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = crate::tools::ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &crate::skills::SkillDiscovery::default());
        let mut output = Vec::new();

        let run_output = run_print_mode_streaming_with_runner(
            &mut output,
            None,
            temp.path(),
            |session, cwd, sink| {
                agent.run_print_with_tools_streaming_output(
                    &provider,
                    "read file",
                    Some(&tools),
                    session,
                    cwd,
                    Some(sink),
                )
            },
        )
        .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert_eq!(run_output.text, "done");
        assert!(text.contains("--- TOOL START: read ---"));
        assert!(text.contains("STATUS: success"));
        assert!(text.contains("PATH: file.txt"));
        assert!(text.contains("OUTPUT:\nhello"));
        assert!(text.contains("--- TOOL END: read ---\ndone\n"));
        assert_eq!(text.matches("--- TOOL START: read ---").count(), 1);
    }

    #[test]
    fn print_mode_keeps_newlines_around_tool_blocks_without_duplicate_final_answer() {
        let temp = TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::TextDelta("before".to_string()),
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_1".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"file.txt"}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("after".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = crate::tools::ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &crate::skills::SkillDiscovery::default());
        let mut output = Vec::new();

        run_print_mode_streaming_with_runner(
            &mut output,
            None,
            temp.path(),
            |session, cwd, sink| {
                agent.run_print_with_tools_streaming_output(
                    &provider,
                    "read file",
                    Some(&tools),
                    session,
                    cwd,
                    Some(sink),
                )
            },
        )
        .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("before\n--- TOOL START: read ---"));
        assert!(text.contains("--- TOOL END: read ---\nafter\n"));
        assert_eq!(text.matches("after").count(), 1);
    }

    #[test]
    fn print_mode_streams_multiple_tool_blocks_in_order() {
        let temp = TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        std::fs::write(temp.path().join("other.txt"), "world").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_1".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"file.txt"}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_2".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"other.txt"}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = crate::tools::ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &crate::skills::SkillDiscovery::default());
        let mut output = Vec::new();

        run_print_mode_streaming_with_runner(
            &mut output,
            None,
            temp.path(),
            |session, cwd, sink| {
                agent.run_print_with_tools_streaming_output(
                    &provider,
                    "read twice",
                    Some(&tools),
                    session,
                    cwd,
                    Some(sink),
                )
            },
        )
        .unwrap();

        let text = String::from_utf8(output).unwrap();
        let first = text.find("PATH: file.txt").unwrap();
        let second = text.find("PATH: other.txt").unwrap();
        assert!(first < second);
        assert_eq!(text.matches("--- TOOL START: read ---").count(), 2);
    }

    #[test]
    fn print_mode_streams_max_tool_iteration_diagnostic_without_replay() {
        let temp = TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let responses = (0..crate::agent::MAX_TOOL_ITERATIONS)
            .map(|index| {
                vec![
                    ProviderEvent::ToolCall(ToolCall {
                        id: format!("call_{index}"),
                        name: "read".to_string(),
                        arguments: json!({"path":"file.txt"}),
                    }),
                    ProviderEvent::Done,
                ]
            })
            .collect::<Vec<_>>();
        let provider = ScriptedProvider::new(responses);
        let tools = crate::tools::ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &crate::skills::SkillDiscovery::default());
        let mut output = Vec::new();

        let run_output = run_print_mode_streaming_with_runner(
            &mut output,
            None,
            temp.path(),
            |session, cwd, sink| {
                agent.run_print_with_tools_streaming_output(
                    &provider,
                    "loop",
                    Some(&tools),
                    session,
                    cwd,
                    Some(sink),
                )
            },
        )
        .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(run_output.max_tool_iterations_reached);
        assert!(text.contains("[magi-code diagnostic: stopped after 8 provider tool iterations"));
        assert_eq!(text.matches("magi-code diagnostic").count(), 1);
    }

    #[test]
    fn print_mode_streaming_error_uses_newline_hygiene_without_replay() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let mut output = Vec::new();

        let error = run_print_mode_streaming_with_runner(
            &mut output,
            Some(&session),
            temp.path(),
            |_session, _cwd, sink| {
                sink.assistant_delta("partial")?;
                anyhow::bail!("provider failed")
            },
        )
        .unwrap_err()
        .to_string();

        assert_eq!(error, "provider failed");
        assert_eq!(String::from_utf8(output).unwrap(), "partial\n");
        let events = session.read_events().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "diagnostic");
    }

    #[test]
    fn interactive_repl_wires_agent_tool_blocks_to_shell_writer() {
        let temp = TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::ToolCall(ToolCall {
                    id: "call_1".to_string(),
                    name: "read".to_string(),
                    arguments: json!({"path":"file.txt"}),
                }),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("done".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let tools = crate::tools::ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &crate::skills::SkillDiscovery::default());
        let discovery = crate::skills::SkillDiscovery::default();
        let commands = CommandRegistry::mvp(&discovery.skills);
        let mut state = ShellState::new(
            SessionManager::new(temp.path().join("sessions")),
            None,
            temp.path().to_path_buf(),
            "model".to_string(),
            crate::config::AuthState::Missing {
                provider: OPENAI_CODEX_PROVIDER.to_string(),
            },
        );
        let input = b"read file\n/quit\n";
        let mut reader = &input[..];
        let mut output = Vec::new();

        run_repl(
            &mut reader,
            &mut output,
            &commands,
            &mut state,
            &discovery,
            |_state, prompt, writer| {
                let mut sink = CliOutputSink::new(writer);
                let result = agent.run_print_with_tools_streaming_output(
                    &provider,
                    prompt,
                    Some(&tools),
                    None,
                    temp.path(),
                    Some(&mut sink),
                );
                sink.finish_line()?;
                result.map(|_| String::new())
            },
        )
        .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("--- TOOL START: read ---"));
        assert!(text.contains("STATUS: success"));
        assert!(text.contains("PATH: file.txt"));
        assert!(text.contains("OUTPUT:\nhello"));
        assert!(text.contains("--- TOOL END: read ---\ndone\n> bye\n"));
        assert_eq!(text.matches("--- TOOL START: read ---").count(), 1);
        assert_eq!(text.matches("done").count(), 1);
    }

    #[test]
    fn interactive_rich_repl_renders_transcript_header_once_and_prompts_once() {
        let temp = TempDir::new().unwrap();
        let provider = ScriptedProvider::new(vec![
            vec![
                ProviderEvent::TextDelta("second".to_string()),
                ProviderEvent::Done,
            ],
            vec![
                ProviderEvent::TextDelta("first".to_string()),
                ProviderEvent::Done,
            ],
        ]);
        let agent = AgentSession::new("model", &[], &crate::skills::SkillDiscovery::default());
        let discovery = crate::skills::SkillDiscovery::default();
        let commands = CommandRegistry::mvp(&discovery.skills);
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let mut state = ShellState::new(
            manager,
            Some(session),
            temp.path().to_path_buf(),
            "model".to_string(),
            crate::config::AuthState::Missing {
                provider: OPENAI_CODEX_PROVIDER.to_string(),
            },
        );
        let input = b"one\ntwo\n/quit\n";
        let mut reader = &input[..];
        let mut output = Vec::new();
        let mut header_rendered = false;

        run_repl(
            &mut reader,
            &mut output,
            &commands,
            &mut state,
            &discovery,
            |state, prompt, writer| {
                let mut sink = CliOutputSink::with_mode(
                    writer,
                    OutputMode::Rich(crate::output::RichStyle {
                        color: false,
                        unicode: false,
                    }),
                )
                .suppress_session_header(header_rendered);
                crate::agent::AgentOutputSink::output_event(
                    &mut sink,
                    OutputEvent::SessionHeader {
                        session_id: state
                            .current_session
                            .as_ref()
                            .map(|session| session.id.clone()),
                        model: "model".to_string(),
                        cwd: temp.path().to_path_buf(),
                    },
                )?;
                let result = agent.run_print_with_tools_streaming_output(
                    &provider,
                    prompt,
                    None,
                    state.current_session.as_ref(),
                    temp.path(),
                    Some(&mut sink),
                );
                sink.finish_line()?;
                header_rendered = true;
                result.map(|_| String::new())
            },
        )
        .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.matches("magi-code · session").count(), 1);
        assert_eq!(text.matches("You\n  one").count(), 1);
        assert_eq!(text.matches("You\n  two").count(), 1);
        assert_eq!(text.matches("Assistant").count(), 2);
        assert_eq!(text.matches("first").count(), 1);
        assert_eq!(text.matches("second").count(), 1);
        assert!(!text.contains("\x1b["));
    }

    #[test]
    fn print_mode_missing_key_returns_actionable_diagnostic_and_persists_events() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let config = EffectiveConfig {
            provider: Some(OPENAI_CODEX_PROVIDER.to_string()),
            model: None,
            api_key: None,
            auth: None,
            paths: McPaths::from_root(temp.path().join("mc")),
        };
        let err = run_print_mode(
            &config,
            &[],
            &crate::skills::SkillDiscovery::default(),
            &["hello".to_string()],
            Some(&session),
            temp.path(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("missing auth"));
        let events = session.read_events().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "diagnostic");
    }
}
