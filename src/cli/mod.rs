use crate::{
    commands::CommandRegistry,
    config::{CliConfigOverrides, ColorChoice, EffectiveConfig, McPaths},
    herdr::{HerdrOwner, HerdrSessionStartSource},
    instructions::discover_agents_with_additional_markdown,
    providers::OPENAI_CODEX_PROVIDER,
    sessions::SessionManager,
    skills::{SkillRoots, discover_skills, filter_enabled_skills},
    tui::TuiSessionConfig,
};

use anyhow::{Error, Result};
use clap::{Parser, Subcommand};
use std::{env, io, io::IsTerminal, path::Path};

mod diagnostics;
mod dump_prompt;
mod interactive;
mod mcp;
mod output;
mod print;
mod sessions;
mod validation;

use output::CliOutputSink;
use validation::{
    validate_dump_prompt_launch, validate_initial_prompt_launch, validate_session_launch,
    validate_subcommand_launch, validate_tui_launch,
};
pub(crate) type AppResult<T> = std::result::Result<T, AppError>;

#[derive(Debug)]
pub(crate) enum AppError {
    Usage(Error),
    Runtime(Error),
}

impl AppError {
    pub(crate) fn usage(error: impl Into<Error>) -> Self {
        Self::Usage(error.into())
    }

    pub(crate) fn runtime(error: impl Into<Error>) -> Self {
        Self::Runtime(error.into())
    }

    pub(crate) fn exit_code(&self) -> std::process::ExitCode {
        match self {
            Self::Usage(_) => std::process::ExitCode::from(2),
            Self::Runtime(_) => std::process::ExitCode::from(1),
        }
    }

    pub(crate) fn into_error(self) -> Error {
        match self {
            Self::Usage(error) | Self::Runtime(error) => error,
        }
    }

    pub(crate) fn as_error(&self) -> &Error {
        match self {
            Self::Usage(error) | Self::Runtime(error) => error,
        }
    }
}
impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_error().fmt(f)
    }
}

impl std::error::Error for AppError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.as_error().source()
    }
}

impl From<Error> for AppError {
    fn from(error: Error) -> Self {
        Self::Runtime(error)
    }
}

fn runtime<T>(result: Result<T>) -> AppResult<T> {
    result.map_err(AppError::runtime)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HerdrStartupSnapshot {
    session_id: Option<String>,
    session_start_source: Option<HerdrSessionStartSource>,
    initial_title: Option<String>,
}

impl HerdrStartupSnapshot {
    fn from_session(
        session: Option<&crate::sessions::Session>,
        session_start_source: Option<HerdrSessionStartSource>,
    ) -> Self {
        let session_id = session.map(|session| session.id().to_string());
        let initial_title = session
            .and_then(|session| crate::sessions::latest_session_title(session).ok())
            .flatten();
        Self {
            session_start_source: session_id.as_ref().and(session_start_source),
            session_id,
            initial_title,
        }
    }
}

fn report_herdr_startup(owner: &HerdrOwner, snapshot: &HerdrStartupSnapshot) {
    let reporter = owner.reporter();
    reporter.report_ready();
    reporter.report_metadata(snapshot.initial_title.as_deref(), Some("ready"));
    if let (Some(session_id), Some(source)) = (
        snapshot.session_id.as_deref(),
        snapshot.session_start_source,
    ) {
        reporter.report_agent_session_with_source(session_id, source);
    }
}

fn run_with_herdr_lifecycle<T>(
    owner: Option<HerdrOwner>,
    startup: Option<HerdrStartupSnapshot>,
    mode: impl FnOnce() -> Result<T>,
) -> Result<T> {
    if let (Some(owner), Some(snapshot)) = (owner.as_ref(), startup.as_ref()) {
        report_herdr_startup(owner, snapshot);
    }
    let mode_result = mode();
    if let Some(owner) = owner {
        owner.release();
    }
    mode_result
}

fn prepare_session_for_launch(
    session: crate::sessions::Session,
) -> AppResult<crate::sessions::Session> {
    let replay = session
        .read_events_tolerant_bounded(
            crate::context::REPLAY_JSONL_MAX_LINES,
            crate::context::REPLAY_JSONL_MAX_BYTES,
        )
        .map_err(|_| {
            AppError::runtime(anyhow::anyhow!(
                "cannot attach session: history is unreadable or exceeds bounded replay limits; use --compact or start a new session"
            ))
        })?;
    if !replay.diagnostics.is_empty() {
        return Err(AppError::runtime(anyhow::anyhow!(
            "cannot attach session: history contains unreadable events; use --compact or start a new session"
        )));
    }
    Ok(session)
}

#[derive(Debug, Parser)]
#[command(
    name = "magi-code",
    about = "Local CLI coding agent MVP foundation",
    version,
    after_long_help = "Slash commands (interactive shell / Mission Control): /help, /login, /logout, /setmodel, /models, /new, /changes, /rewind [--to <turn>] [--dry-run], /compact, /fast [on|off|status], /prune-sessions, /sessions, /skills, /tools, /subagents, /mcp, /system-prompt, /quit"
)]
pub struct CliArgs {
    #[arg(long, help = "Run a single prompt and print the assistant response")]
    pub print: bool,

    #[arg(
        long,
        help = "Launch the opt-in Mission Control TUI for interactive terminal sessions"
    )]
    pub tui: bool,

    #[arg(
        long = "prompt",
        value_name = "PROMPT",
        help = "Initial prompt for Mission Control TUI (TUI-only)"
    )]
    pub initial_prompt: Option<String>,

    #[arg(
        long,
        help = "Print provider-ready runtime system prompt and tool schemas as JSON, then exit"
    )]
    pub dump_prompt: bool,

    #[arg(long, help = "Override model name")]
    pub model: Option<String>,

    #[arg(long, help = "Override provider name")]
    pub provider: Option<String>,

    #[arg(
        long,
        help = "Deprecated: override provider API key for this process; prefer provider-specific environment variables or /login because argv can be exposed"
    )]
    pub api_key: Option<String>,

    #[arg(
        long,
        value_enum,
        value_name = "WHEN",
        help = "Control ANSI color: auto, always, or never"
    )]
    pub color: Option<ColorChoice>,
    #[arg(
        long,
        value_name = "THEME",
        help = "Select a built-in or custom appearance theme for this run"
    )]
    pub theme: Option<String>,

    #[arg(long, help = "Do not create or attach to a session")]
    pub no_session: bool,

    #[arg(long = "continue", help = "Continue the most recent session")]
    pub continue_session: bool,

    #[arg(long, value_name = "SESSION_ID", help = "Resume a specific session")]
    pub resume: Option<String>,

    #[command(subcommand)]
    pub command: Option<CliCommand>,

    #[arg(value_name = "PROMPT", trailing_var_arg = true)]
    pub prompt: Vec<String>,
}

#[derive(Debug, Subcommand)]
pub enum CliCommand {
    #[command(about = "Repair or inspect session storage")]
    Sessions {
        #[command(subcommand)]
        command: SessionsCommand,
    },
    #[command(about = "Diagnose configured MCP servers")]
    Mcp {
        #[command(subcommand)]
        command: McpCommand,
    },
}

#[derive(Debug, Subcommand)]
pub enum SessionsCommand {
    #[command(about = "Measure offline compression candidates for active sessions")]
    MeasureCompression {
        #[arg(
            long,
            value_name = "MODEL",
            help = "Supported openai-codex text model used for local BPE estimates"
        )]
        model: String,
        #[arg(
            long,
            value_name = "N",
            default_value_t = crate::tool_output_measurement::DEFAULT_MAX_FILES,
            help = "Maximum recent active session files to measure (1-10000)"
        )]
        max_files: usize,
        #[arg(
            long,
            value_name = "BYTES",
            default_value_t = crate::tool_output_measurement::DEFAULT_MAX_BYTES,
            help = "Maximum planned input bytes (1 MiB-1 GiB)"
        )]
        max_bytes: u64,
    },
    #[command(about = "Repair recognized legacy session permissions")]
    RepairPermissions {
        #[arg(long, conflicts_with = "dry_run", help = "Apply without confirmation")]
        yes: bool,
        #[arg(
            long,
            conflicts_with = "yes",
            help = "Preview without changing permissions"
        )]
        dry_run: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum McpCommand {
    #[command(about = "List configured MCP servers and connection status")]
    List,
    #[command(about = "Test one configured MCP server")]
    Test { server: String },
    #[command(about = "Authenticate one OAuth MCP server")]
    Login { server: String },
    #[command(about = "Delete local OAuth token for one MCP server")]
    Logout { server: String },
}

pub fn run(args: CliArgs) -> AppResult<()> {
    validate_initial_prompt_launch(&args)?;
    if let Some(command) = &args.command {
        validate_subcommand_launch(&args)?;
        return runtime(run_subcommand(command));
    }

    let cwd = env::current_dir().map_err(AppError::runtime)?;
    if args.dump_prompt {
        validate_dump_prompt_launch(&args)?;
        let provider = args.provider.as_deref().expect("validated dump provider");
        let target = provider.parse().map_err(AppError::runtime)?;
        let paths = runtime(McPaths::resolve())?;
        let stdout = io::stdout();
        let mut writer = stdout.lock();
        return runtime(dump_prompt::run_dump_prompt(
            &mut writer,
            paths,
            &cwd,
            target,
        ));
    }
    validate_tui_launch(&args)?;
    validate_session_launch(&args)?;
    if args.api_key.is_some() {
        eprintln!(
            "warning: --api-key is deprecated because command-line arguments can be exposed by process listings; prefer provider-specific environment variables or /login"
        );
    }
    let paths = runtime(McPaths::resolve())?;
    runtime(paths.ensure_runtime_dirs())?;
    runtime(crate::config::ensure_settings_schema_files(&paths))?;
    let (config, settings, appearance_settings, session_settings) =
        runtime(crate::config::load_config_with_settings(
            paths.clone(),
            CliConfigOverrides {
                provider: args.provider.clone(),
                model: args.model.clone(),
                api_key: args.api_key.clone(),
                color: args.color,
            },
        ))?;
    let appearance_resolution = crate::appearance::resolve_startup(
        &paths,
        &settings,
        &appearance_settings,
        args.theme.as_deref(),
        args.color,
        io::stdout().is_terminal(),
    )
    .map_err(|error| {
        if error
            .downcast_ref::<crate::appearance::InvalidExplicitTheme>()
            .is_some()
        {
            AppError::usage(error)
        } else {
            AppError::runtime(error)
        }
    })?;
    for diagnostic in &appearance_resolution.diagnostics {
        eprintln!("warning: {diagnostic}");
    }
    let appearance = appearance_resolution.appearance;
    let instructions = runtime(discover_agents_with_additional_markdown(
        &paths.user_agents,
        &cwd,
        &settings.instructions.additional_markdown_paths,
    ))?;
    let mut skill_roots = SkillRoots::from_paths(&paths.root, &cwd);
    skill_roots.additional_paths = settings.skills.additional_paths.clone();
    let discovered_skills = discover_skills(&skill_roots);
    let disabled_skills = crate::config::disabled_skill_names_from_settings(&settings);
    let skills = filter_enabled_skills(&discovered_skills, &disabled_skills);
    let commands = CommandRegistry::mvp();

    let manager = SessionManager::new(paths.sessions.clone());
    let (active_session, session_start_source) = if args.no_session {
        (None, None)
    } else if let Some(id) = args.resume {
        let id = crate::sessions::validate_session_id(id).map_err(AppError::usage)?;
        let session = manager
            .open_existing(id)
            .and_then(crate::sessions::Session::activate)
            .map_err(|_| {
                AppError::runtime(anyhow::anyhow!(
                    "cannot resume session: session is missing, unreadable, unsafe, or active elsewhere; use --continue or start a new session"
                ))
            })?;
        (
            Some(prepare_session_for_launch(session)?),
            Some(HerdrSessionStartSource::Resume),
        )
    } else if args.continue_session {
        match manager.most_recent() {
            Ok(Some(session)) => (
                Some(prepare_session_for_launch(runtime(session.activate())?)?),
                Some(HerdrSessionStartSource::Resume),
            ),
            Ok(None) => (
                Some(runtime(runtime(manager.create())?.activate())?),
                Some(HerdrSessionStartSource::Startup),
            ),
            Err(_) => {
                return Err(AppError::runtime(anyhow::anyhow!(
                    "cannot continue session: history discovery failed; use --resume with a valid session or start a new session"
                )));
            }
        }
    } else {
        (
            Some(runtime(runtime(manager.create())?.activate())?),
            Some(HerdrSessionStartSource::Startup),
        )
    };
    manager.spawn_auto_prune(
        session_settings.retention_days,
        active_session.as_ref().map(|session| session.id()),
    );

    let herdr_owner = HerdrOwner::from_env(&settings.integrations.herdr);
    let herdr_reporter = herdr_owner.as_ref().map(HerdrOwner::reporter);
    let herdr_startup =
        HerdrStartupSnapshot::from_session(active_session.as_ref(), session_start_source);
    let mode_result = run_with_herdr_lifecycle(herdr_owner, Some(herdr_startup), || {
        if args.print || !args.prompt.is_empty() {
            print::run_print_mode(
                &config,
                &instructions,
                &skills,
                &settings,
                &args.prompt,
                active_session.as_ref(),
                &cwd,
                Some(&appearance),
                herdr_reporter.clone(),
            )
        } else if args.tui {
            let discovered_skills_for_tui = discovered_skills.metadata_only();
            let tui_config = TuiSessionConfig {
                config,
                settings,
                appearance,
                theme_cli_override: args.theme.is_some(),
                instructions,
                initial_prompt: args.initial_prompt.clone(),
                discovered_skills: discovered_skills_for_tui,
                skills,
                commands,
                manager,
                active_session,
                cwd,
                herdr_reporter: herdr_reporter.clone(),
            };
            crate::tui::run_tui(tui_config)
        } else {
            print_summary(
                &cwd,
                &config,
                &instructions,
                &skills,
                &commands,
                active_session.as_ref().map(|session| session.id()),
                &args.prompt,
            );
            interactive::run_interactive(
                config,
                instructions,
                skills,
                commands,
                manager,
                active_session,
                cwd,
                herdr_reporter,
                Some(&appearance),
            )
        }
    });
    mode_result.map_err(AppError::runtime)
}

fn run_subcommand(command: &CliCommand) -> Result<()> {
    match command {
        CliCommand::Sessions { command } => match command {
            SessionsCommand::MeasureCompression {
                model,
                max_files,
                max_bytes,
            } => {
                let paths = McPaths::resolve_read_only()?;
                let stdout = io::stdout();
                let mut stdout = stdout.lock();
                crate::tool_output_measurement::run(
                    &paths.sessions,
                    model,
                    crate::tool_output_measurement::MeasurementLimits::new(*max_files, *max_bytes),
                    &mut stdout,
                )
            }
            SessionsCommand::RepairPermissions { yes, dry_run } => {
                let paths = McPaths::resolve()?;
                sessions::run(&paths.sessions, *yes, *dry_run)
            }
        },
        CliCommand::Mcp { command } => {
            let stdout = io::stdout();
            let stderr = io::stderr();
            let mut stdout = stdout.lock();
            let mut stderr = stderr.lock();
            match command {
                McpCommand::List => mcp::run_list(&mut stdout, &mut stderr),
                McpCommand::Test { server } => mcp::run_test(server, &mut stdout, &mut stderr),
                McpCommand::Login { server } => mcp::run_login(server, &mut stdout, &mut stderr),
                McpCommand::Logout { server } => mcp::run_logout(server, &mut stdout, &mut stderr),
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
    use crate::{
        agent::{AgentSession, cancellation::AgentCancellation},
        providers::{Provider, ProviderEvent, ProviderRequest, ToolCall},
        shell::{ShellState, run_repl},
    };
    use serde_json::json;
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
        fn stream_cancellable(
            &self,
            _request: ProviderRequest,
            _cancellation: &AgentCancellation,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            let events = self.responses.lock().unwrap().pop().unwrap_or_default();

            for event in events {
                on_event(event)?;
            }
            Ok(())
        }
    }

    #[test]
    fn color_help_and_values_parse() {
        let help = <CliArgs as clap::CommandFactory>::command()
            .render_long_help()
            .to_string();
        assert!(help.contains("--color"));
        assert!(help.contains("auto"));
        assert!(help.contains("always"));
        assert!(help.contains("never"));
        let args = CliArgs::parse_from(["magi-code", "--color", "always"]);
        assert_eq!(args.color, Some(ColorChoice::Always));
    }

    #[test]
    fn clap_definition_is_valid() {
        <CliArgs as clap::CommandFactory>::command().debug_assert();
    }

    #[test]
    fn invalid_measurement_model_is_usage_error_before_storage_resolution() {
        let env_guard = crate::test_support::env::env_lock();
        let _mc_home = env_guard.save("MC_HOME");
        env_guard.set_var("MC_HOME", "relative-private-mc-home");
        for model in [
            "text-embedding-ada-002",
            "gpt-4evil",
            "o123",
            "gpt-5-embedding",
            "codex-",
        ] {
            let args = CliArgs::parse_from([
                "magi-code",
                "sessions",
                "measure-compression",
                "--model",
                model,
            ]);

            let error = run(args).unwrap_err();

            assert_eq!(error.exit_code(), std::process::ExitCode::from(2));
            assert!(
                error
                    .to_string()
                    .contains("supported openai-codex text model"),
                "{model}: {error}"
            );
        }
    }

    #[test]
    fn api_key_help_warns_but_still_parses_for_compatibility() {
        let help = <CliArgs as clap::CommandFactory>::command()
            .render_long_help()
            .to_string();
        assert!(help.contains("--api-key"));
        assert!(help.contains("Deprecated"));
        let args = CliArgs::parse_from(["magi-code", "--api-key", "placeholder"]);
        assert_eq!(args.api_key.as_deref(), Some("placeholder"));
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

        let output =
            print::run_print_mode_with_runner(Some(&session), temp.path(), |session, cwd| {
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

        let run_output = print::run_print_mode_streaming_with_runner(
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
                    arguments: json!({"path":"file.txt:raw"}),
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

        let run_output = print::run_print_mode_streaming_with_runner(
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
        assert!(!text.contains("TOOL START"));
        assert!(text.contains("STATUS: success"));
        assert!(text.contains("PATH: file.txt"));
        assert!(text.contains("OUTPUT:\nhello"));
        assert!(text.contains("OUTPUT:\nhello\ndone\n"));
        assert_eq!(text.matches("STATUS: success").count(), 1);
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
                    arguments: json!({"path":"file.txt:raw"}),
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

        print::run_print_mode_streaming_with_runner(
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
        assert!(text.contains("before\nSTATUS: success"));
        assert!(text.contains("OUTPUT:\nhello\n\n\nafter\n"));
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
                    arguments: json!({"path":"file.txt:raw"}),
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

        print::run_print_mode_streaming_with_runner(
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
        assert_eq!(text.matches("STATUS: success").count(), 2);
    }

    #[test]
    fn print_mode_streams_more_than_eight_tool_iterations_without_diagnostic() {
        let temp = TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
        let mut responses = (0..9)
            .map(|index| {
                vec![
                    ProviderEvent::ToolCall(ToolCall {
                        id: format!("call_{index}"),
                        name: "read".to_string(),
                        arguments: json!({"path":"file.txt:raw"}),
                    }),
                    ProviderEvent::Done,
                ]
            })
            .collect::<Vec<_>>();
        responses.push(vec![
            ProviderEvent::TextDelta("done".to_string()),
            ProviderEvent::Done,
        ]);
        let provider = ScriptedProvider::new(responses);
        let tools = crate::tools::ToolRuntime::new(temp.path()).unwrap();
        let agent = AgentSession::new("model", &[], &crate::skills::SkillDiscovery::default());
        let mut output = Vec::new();

        let run_output = print::run_print_mode_streaming_with_runner(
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
        assert_eq!(run_output.text, "done");
        assert!(text.contains("done"));
        assert!(!text.contains("magi-code diagnostic"));
    }

    #[test]
    fn print_mode_streaming_error_uses_newline_hygiene_without_replay() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let mut output = Vec::new();

        let error = print::run_print_mode_streaming_with_runner(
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
                    arguments: json!({"path":"file.txt:raw"}),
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
        let commands = CommandRegistry::mvp();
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
        assert!(!text.contains("TOOL START"));
        assert!(text.contains("STATUS: success"));
        assert!(text.contains("PATH: file.txt"));
        assert!(text.contains("OUTPUT:\nhello"));
        assert!(text.contains("OUTPUT:\nhello\ndone\n> bye\n"));
        assert_eq!(text.matches("STATUS: success").count(), 1);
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
        let commands = CommandRegistry::mvp();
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
            |state, prompt, writer| {
                let mut sink = CliOutputSink::with_mode(
                    writer,
                    crate::output::OutputMode::Rich(crate::output::RichStyle { unicode: false }),
                )
                .suppress_session_header(header_rendered);
                crate::agent::AgentOutputSink::output_event(
                    &mut sink,
                    crate::output::OutputEvent::SessionHeader {
                        session_id: state
                            .current_session
                            .as_ref()
                            .map(|session| session.id().to_string()),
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
            no_color: false,
            file_autocomplete_respects_gitignore: true,
            custom_providers: std::collections::BTreeMap::new(),
            thinking_level: crate::thinking::ThinkingLevel::Default,
            api_key: None,
            auth: None,
            paths: McPaths::from_root(temp.path().join("mc")),
        };
        let (owner, lines) = HerdrOwner::new_for_test();
        let err = print::run_print_mode(
            &config,
            &[],
            &crate::skills::SkillDiscovery::default(),
            &crate::config::Settings::default(),
            &["hello".to_string()],
            Some(&session),
            temp.path(),
            None,
            Some(owner.reporter()),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("missing auth"));
        let events = session.read_events().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "diagnostic");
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
    fn herdr_startup_reports_ready_metadata_then_session_and_release_cleanup() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        crate::sessions::record_session_title(
            &session,
            temp.path(),
            "Initial title",
            "provider",
            "model",
        )
        .unwrap();
        let snapshot = HerdrStartupSnapshot::from_session(
            Some(&session),
            Some(HerdrSessionStartSource::Startup),
        );
        let (owner, lines) = HerdrOwner::new_for_test();

        run_with_herdr_lifecycle(Some(owner), Some(snapshot), || Ok::<_, anyhow::Error>(()))
            .unwrap();

        let lines = lines.lock().unwrap();
        let reports = lines
            .iter()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            reports
                .iter()
                .map(|report| report["method"].as_str().unwrap())
                .collect::<Vec<_>>(),
            vec![
                "pane.report_agent",
                "pane.report_metadata",
                "pane.report_agent_session",
                "pane.report_metadata",
                "pane.release_agent",
            ]
        );
        assert_eq!(reports[1]["params"]["title"], "Initial title");
        assert_eq!(reports[1]["params"]["tokens"]["summary"], "ready");
        assert_eq!(reports[2]["params"]["agent_session_id"], session.id());
        assert_eq!(reports[2]["params"]["session_start_source"], "startup");
        assert_eq!(reports[3]["params"]["clear_title"], true);
    }

    #[test]
    fn herdr_startup_source_mapping_distinguishes_startup_resume_and_no_session() {
        let temp = TempDir::new().unwrap();
        let session = SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();

        for (source, expected) in [
            (HerdrSessionStartSource::Startup, "startup"),
            (HerdrSessionStartSource::Resume, "resume"),
        ] {
            let snapshot = HerdrStartupSnapshot::from_session(Some(&session), Some(source));
            assert_eq!(snapshot.session_id.as_deref(), Some(session.id()));
            assert_eq!(snapshot.session_start_source, Some(source));
            let serialized = serde_json::to_value(source).unwrap();
            assert_eq!(serialized, expected);
        }

        let no_session =
            HerdrStartupSnapshot::from_session(None, Some(HerdrSessionStartSource::Resume));
        assert_eq!(no_session.session_id, None);
        assert_eq!(no_session.session_start_source, None);
        assert_eq!(no_session.initial_title, None);
    }

    #[test]
    fn herdr_release_happens_after_mode_return_and_preserves_success_or_error() {
        let (owner, lines) = HerdrOwner::new_for_test();
        let reporter = owner.reporter();
        let success = run_with_herdr_lifecycle(Some(owner), None, || {
            reporter.report_thinking();
            Ok::<_, anyhow::Error>("mode success")
        })
        .unwrap();
        assert_eq!(success, "mode success");
        let lines = lines.lock().unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&lines[0]).unwrap()["method"],
            "pane.report_agent"
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&lines[1]).unwrap()["method"],
            "pane.report_metadata"
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&lines[2]).unwrap()["method"],
            "pane.release_agent"
        );
        drop(lines);

        let (owner, lines) = HerdrOwner::new_for_test();
        let reporter = owner.reporter();
        let error = run_with_herdr_lifecycle(Some(owner), None, || {
            reporter.report_done();
            Err::<(), _>(anyhow::anyhow!("mode failure"))
        })
        .unwrap_err();
        assert_eq!(error.to_string(), "mode failure");
        let lines = lines.lock().unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&lines[2]).unwrap()["method"],
            "pane.release_agent"
        );
    }
}
