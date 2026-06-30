use crate::{
    commands::CommandRegistry,
    config::{CliConfigOverrides, EffectiveConfig, McPaths},
    instructions::discover_agents_with_additional_markdown,
    output::{CliRenderer, OutputEvent, OutputMode, OutputRenderer},
    providers::OPENAI_CODEX_PROVIDER,
    sessions::SessionManager,
    skills::{SkillRoots, discover_skills, filter_enabled_skills},
    tui::TuiSessionConfig,
};
use anyhow::Result;
use clap::{Parser, Subcommand};
use std::{
    env,
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
};

mod diagnostics;
mod dna;
mod dump_prompt;
mod interactive;
mod mcp;
mod print;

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
#[command(
    name = "magi-code",
    about = "Local CLI coding agent MVP foundation",
    version
)]
pub struct CliArgs {
    #[arg(
        long,
        help = "Update magi-code from the authenticated SSH Git release source and exit"
    )]
    pub update: bool,

    #[arg(long, help = "Run a single prompt and print the assistant response")]
    pub print: bool,

    #[arg(
        long,
        help = "Launch the opt-in Mission Control TUI for interactive terminal sessions"
    )]
    pub tui: bool,

    #[arg(
        long = "tui-experimental",
        help = "Launch experimental Mission Control TUI (redesign in progress)"
    )]
    pub tui_experimental: bool,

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
    #[command(about = "Generate a DNA fingerprint visualization of the codebase")]
    Dna {
        #[arg(long, help = "Path to analyze (default: current directory)")]
        path: Option<String>,
    },
    #[command(about = "Diagnose configured MCP servers")]
    Mcp {
        #[command(subcommand)]
        command: McpCommand,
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

pub fn run(args: CliArgs) -> Result<()> {
    if let Some(command) = &args.command {
        validate_subcommand_launch(&args)?;
        return run_subcommand(command);
    }

    if args.update {
        validate_update_launch(&args)?;
        let mut stdout = io::stdout();
        return crate::self_update::run(&mut stdout);
    }

    let cwd = env::current_dir()?;
    if args.dump_prompt {
        validate_dump_prompt_launch(&args)?;
        let provider = args.provider.as_deref().expect("validated dump provider");
        let target = provider.parse()?;
        let paths = McPaths::resolve()?;
        let stdout = io::stdout();
        let mut writer = stdout.lock();
        return dump_prompt::run_dump_prompt(&mut writer, paths, &cwd, target);
    }
    validate_tui_launch(&args)?;
    if args.api_key.is_some() {
        eprintln!(
            "warning: --api-key is deprecated because command-line arguments can be exposed by process listings; prefer provider-specific environment variables or /login"
        );
    }
    let paths = McPaths::resolve()?;
    paths.ensure_runtime_dirs()?;
    crate::config::ensure_settings_schema_files(&paths)?;
    let (config, settings) = crate::config::load_config_with_settings(
        paths.clone(),
        CliConfigOverrides {
            provider: args.provider.clone(),
            model: args.model.clone(),
            api_key: args.api_key.clone(),
        },
    )?;
    let instructions = discover_agents_with_additional_markdown(
        &paths.user_agents,
        &cwd,
        &settings.instructions.additional_markdown_paths,
    )?;
    let mut skill_roots = SkillRoots::from_paths(&paths.root, &cwd);
    skill_roots.additional_paths = settings.skills.additional_paths.clone();
    let discovered_skills = discover_skills(&skill_roots);
    let disabled_skills = crate::config::disabled_skill_names_from_settings(&settings);
    let skills = filter_enabled_skills(&discovered_skills, &disabled_skills);
    let commands = CommandRegistry::mvp();

    let manager = SessionManager::new(paths.sessions.clone());
    let active_session = if args.no_session {
        None
    } else if let Some(id) = args.resume {
        let session = manager.open(id)?;
        if !session.path().exists() {
            anyhow::bail!("session does not exist: {}", session.id());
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
        print::run_print_mode(
            &config,
            &instructions,
            &skills,
            &settings,
            &args.prompt,
            active_session.as_ref(),
            &cwd,
        )?;
        return Ok(());
    }

    if args.tui || args.tui_experimental {
        let discovered_skills_for_tui = discovered_skills.metadata_only();
        let tui_config = TuiSessionConfig {
            config,
            instructions,
            discovered_skills: discovered_skills_for_tui,
            skills,
            commands,
            manager,
            active_session,
            cwd,
        };
        crate::rendering::highlight::prewarm();
        return if args.tui_experimental {
            crate::tui2::run_tui(tui_config)
        } else {
            crate::tui::run_tui(tui_config)
        };
    }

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
    )
}

fn run_subcommand(command: &CliCommand) -> Result<()> {
    match command {
        CliCommand::Dna { path } => {
            let stdout = io::stdout();
            let mut stdout = stdout.lock();
            let target = match path {
                Some(p) => PathBuf::from(p),
                None => env::current_dir()?,
            };
            dna::run_dna(&mut stdout, &target)
        }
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

fn validate_subcommand_launch(args: &CliArgs) -> Result<()> {
    if args.update {
        anyhow::bail!("subcommands cannot be combined with --update; use one mode per invocation");
    }
    if args.print {
        anyhow::bail!("subcommands cannot be combined with --print; use one mode per invocation");
    }
    if args.tui || args.tui_experimental {
        anyhow::bail!(
            "subcommands cannot be combined with --tui or --tui-experimental; use one mode per invocation"
        );
    }
    if args.dump_prompt {
        anyhow::bail!(
            "subcommands cannot be combined with --dump-prompt; use one mode per invocation"
        );
    }
    if args.continue_session {
        anyhow::bail!(
            "subcommands cannot be combined with --continue; diagnostics do not attach to sessions"
        );
    }
    if args.resume.is_some() {
        anyhow::bail!(
            "subcommands cannot be combined with --resume; diagnostics do not attach to sessions"
        );
    }
    if args.no_session {
        anyhow::bail!(
            "subcommands cannot be combined with --no-session; diagnostics never create sessions"
        );
    }
    if args.provider.is_some() {
        anyhow::bail!(
            "subcommands cannot be combined with --provider; diagnostics do not use provider auth"
        );
    }
    if args.model.is_some() {
        anyhow::bail!(
            "subcommands cannot be combined with --model; diagnostics do not use provider models"
        );
    }
    if args.api_key.is_some() {
        anyhow::bail!(
            "subcommands cannot be combined with --api-key; diagnostics do not authenticate"
        );
    }
    if !args.prompt.is_empty() {
        anyhow::bail!("subcommands do not accept trailing PROMPT arguments");
    }
    Ok(())
}

fn validate_update_launch(args: &CliArgs) -> Result<()> {
    if !args.update {
        return Ok(());
    }
    if args.dump_prompt {
        anyhow::bail!(
            "--update cannot be combined with --dump-prompt; use one mode per invocation"
        );
    }
    if args.print {
        anyhow::bail!("--update cannot be combined with --print; use one mode per invocation");
    }
    if args.tui || args.tui_experimental {
        anyhow::bail!(
            "--update cannot be combined with --tui or --tui-experimental; use one mode per invocation"
        );
    }
    if args.continue_session {
        anyhow::bail!(
            "--update cannot be combined with --continue; updater does not attach to sessions"
        );
    }
    if args.resume.is_some() {
        anyhow::bail!(
            "--update cannot be combined with --resume; updater does not attach to sessions"
        );
    }
    if args.no_session {
        anyhow::bail!(
            "--update cannot be combined with --no-session; updater never creates sessions"
        );
    }
    if args.provider.is_some() {
        anyhow::bail!(
            "--update cannot be combined with --provider; provider credentials are not install credentials"
        );
    }
    if args.model.is_some() {
        anyhow::bail!(
            "--update cannot be combined with --model; model selection is not used for updates"
        );
    }
    if args.api_key.is_some() {
        anyhow::bail!(
            "--update cannot be combined with --api-key; provider API keys are not install credentials"
        );
    }
    if !args.prompt.is_empty() {
        anyhow::bail!(
            "--update does not accept trailing PROMPT arguments; run only `magi-code --update`"
        );
    }
    Ok(())
}

fn validate_dump_prompt_launch(args: &CliArgs) -> Result<()> {
    if !args.dump_prompt {
        return Ok(());
    }
    if args.provider.is_none() {
        anyhow::bail!(
            "--dump-prompt requires --provider with one of: anthropic, openai, openai-compatible, openai-codex, claude-code"
        );
    }
    if args.print {
        anyhow::bail!("--dump-prompt cannot be combined with --print; use one mode per invocation");
    }
    if args.tui || args.tui_experimental {
        anyhow::bail!(
            "--dump-prompt cannot be combined with --tui or --tui-experimental; use one mode per invocation"
        );
    }
    if args.continue_session {
        anyhow::bail!(
            "--dump-prompt cannot be combined with --continue; dump mode never attaches to sessions"
        );
    }
    if args.resume.is_some() {
        anyhow::bail!(
            "--dump-prompt cannot be combined with --resume; dump mode never attaches to sessions"
        );
    }
    if args.no_session {
        anyhow::bail!(
            "--dump-prompt cannot be combined with --no-session; dump mode never creates sessions"
        );
    }
    if args.model.is_some() {
        anyhow::bail!(
            "--dump-prompt cannot be combined with --model; provider schema target is selected by --provider"
        );
    }
    if args.api_key.is_some() {
        anyhow::bail!(
            "--dump-prompt cannot be combined with --api-key; dump mode does not authenticate"
        );
    }
    if !args.prompt.is_empty() {
        anyhow::bail!("--dump-prompt does not accept trailing PROMPT arguments");
    }
    Ok(())
}

fn validate_tui_launch(args: &CliArgs) -> Result<()> {
    if !args.tui && !args.tui_experimental {
        return Ok(());
    }
    if args.tui && args.tui_experimental {
        anyhow::bail!(
            "--tui and --tui-experimental cannot be combined; use one TUI mode per invocation"
        );
    }
    let mode = if args.tui_experimental {
        "--tui-experimental"
    } else {
        "--tui"
    };
    if args.print {
        anyhow::bail!("{mode} cannot be combined with --print; use one mode per invocation");
    }
    if args.update {
        anyhow::bail!("{mode} cannot be combined with --update; use one mode per invocation");
    }
    if !args.prompt.is_empty() {
        anyhow::bail!(
            "{mode} does not support trailing PROMPT arguments in the Phase 4 MVP; launch {mode} and type the prompt in Mission Control"
        );
    }
    let stdin_is_tty = io::stdin().is_terminal();
    let stdout_is_tty = io::stdout().is_terminal();
    if !stdin_is_tty || !stdout_is_tty {
        anyhow::bail!(
            "{mode} requires both stdin and stdout to be TTYs; use classic mode or --print for pipes/non-interactive use"
        );
    }
    Ok(())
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
        agent::AgentSession,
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
        fn stream(
            &self,
            _request: ProviderRequest,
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
    fn clap_definition_is_valid() {
        <CliArgs as clap::CommandFactory>::command().debug_assert();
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
    fn update_launch_rejects_session_provider_and_prompt_conflicts() {
        for (argv, expected) in [
            (vec!["magi-code", "--update", "--print"], "--print"),
            (vec!["magi-code", "--update", "--tui"], "--tui"),
            (
                vec!["magi-code", "--update", "--tui-experimental"],
                "--tui-experimental",
            ),
            (vec!["magi-code", "--update", "--continue"], "--continue"),
            (vec!["magi-code", "--update", "--resume", "abc"], "--resume"),
            (
                vec!["magi-code", "--update", "--no-session"],
                "--no-session",
            ),
            (
                vec!["magi-code", "--update", "--provider", "local"],
                "--provider",
            ),
            (vec!["magi-code", "--update", "--model", "gpt"], "--model"),
            (
                vec!["magi-code", "--update", "--api-key", "placeholder"],
                "--api-key",
            ),
            (vec!["magi-code", "--update", "hello"], "PROMPT"),
        ] {
            let args = CliArgs::parse_from(argv);
            let err = validate_update_launch(&args).unwrap_err().to_string();
            assert!(err.contains(expected), "{err} should contain {expected}");
        }
    }

    #[test]
    fn update_flag_parses_without_other_startup_mode() {
        let args = CliArgs::parse_from(["magi-code", "--update"]);
        assert!(args.update);
        validate_update_launch(&args).unwrap();
    }

    #[test]
    fn tui_launch_rejects_print_update_and_trailing_prompt_before_tty_gate() {
        let args = CliArgs::parse_from(["magi-code", "--tui", "--print"]);
        let err = validate_tui_launch(&args).unwrap_err().to_string();
        assert!(err.contains("--tui cannot be combined with --print"));

        let args = CliArgs::parse_from(["magi-code", "--tui", "--update"]);
        let err = validate_tui_launch(&args).unwrap_err().to_string();
        assert!(err.contains("--tui cannot be combined with --update"));

        let args = CliArgs::parse_from(["magi-code", "--tui", "hello"]);
        let err = validate_tui_launch(&args).unwrap_err().to_string();
        assert!(err.contains("does not support trailing PROMPT"));
    }

    #[test]
    fn tui_experimental_launch_rejects_print_and_trailing_prompt_before_tty_gate() {
        let args = CliArgs::parse_from(["magi-code", "--tui-experimental", "--print"]);
        let err = validate_tui_launch(&args).unwrap_err().to_string();
        assert!(err.contains("--tui-experimental cannot be combined with --print"));

        let args = CliArgs::parse_from(["magi-code", "--tui-experimental", "hello"]);
        let err = validate_tui_launch(&args).unwrap_err().to_string();
        assert!(err.contains("--tui-experimental does not support trailing PROMPT"));
    }

    #[test]
    fn tui_experimental_launch_rejects_tui_conflict_before_tty_gate() {
        let args = CliArgs::parse_from(["magi-code", "--tui", "--tui-experimental"]);
        let err = validate_tui_launch(&args).unwrap_err().to_string();
        assert!(err.contains("--tui and --tui-experimental cannot be combined"));
    }

    #[test]
    fn tui_experimental_launch_rejects_update_before_tty_gate() {
        let args = CliArgs::parse_from(["magi-code", "--tui-experimental", "--update"]);
        let err = validate_tui_launch(&args).unwrap_err().to_string();
        assert!(err.contains("--tui-experimental cannot be combined with --update"));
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
                        arguments: json!({"path":"file.txt"}),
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
        let err = print::run_print_mode(
            &config,
            &[],
            &crate::skills::SkillDiscovery::default(),
            &crate::config::Settings::default(),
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
