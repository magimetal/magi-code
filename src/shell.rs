use crate::{
    commands::{BuiltInCommand, CommandKind, CommandRegistry},
    config::{
        clear_provider_auth, load_context_budget, read_settings, write_provider_api_key,
        write_settings, AuthState, EffectiveConfig, ProviderCredential,
    },
    sessions::{record_session_event, validate_session_id, Session, SessionManager},
    skills::SkillDiscovery,
};
use rustyline::{error::ReadlineError, Config, DefaultEditor};
use serde_json::json;
use std::{
    io::{BufRead, Write},
    path::PathBuf,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellAction {
    Empty,
    Prompt(String),
    Quit,
    BuiltIn {
        command: BuiltInCommand,
        arg: Option<String>,
    },
    Skill(String),
    UnknownCommand(String),
}

#[derive(Debug, Clone)]
pub struct ShellState {
    pub session_manager: SessionManager,
    pub current_session: Option<Session>,
    pub cwd: PathBuf,
    pub model: String,
    pub auth_state: AuthState,
    pub pending_skill_context: Option<String>,
    pub config: Option<EffectiveConfig>,
}

impl ShellState {
    pub fn new(
        session_manager: SessionManager,
        current_session: Option<Session>,
        cwd: PathBuf,
        model: String,
        auth_state: AuthState,
    ) -> Self {
        Self {
            session_manager,
            current_session,
            cwd,
            model,
            auth_state,
            pending_skill_context: None,
            config: None,
        }
    }

    pub fn with_config(mut self, config: EffectiveConfig) -> Self {
        self.auth_state = config.auth_state();
        self.config = Some(config);
        self
    }

    pub fn active_session_id(&self) -> Option<&str> {
        self.current_session.as_ref().map(|session| session.id())
    }

    pub fn take_skill_context(&mut self) -> Option<String> {
        self.pending_skill_context.take()
    }
}

pub fn handle_line(line: &str, commands: &CommandRegistry) -> ShellAction {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return ShellAction::Empty;
    }
    if trimmed.starts_with('/') {
        let (command_token, arg) = trimmed
            .split_once(char::is_whitespace)
            .map(|(command, arg)| (command, Some(arg.trim().to_string())))
            .unwrap_or((trimmed, None));
        return match commands.get(command_token) {
            Some(command) => match &command.kind {
                CommandKind::BuiltIn(BuiltInCommand::Quit) => ShellAction::Quit,
                CommandKind::BuiltIn(command) => ShellAction::BuiltIn {
                    command: *command,
                    arg: arg.filter(|value| !value.is_empty()),
                },
                CommandKind::Skill { skill_name } => ShellAction::Skill(skill_name.clone()),
            },
            None => ShellAction::UnknownCommand(command_token.to_string()),
        };
    }
    ShellAction::Prompt(trimmed.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineRead {
    Line(String),
    Eof,
    Interrupted,
}

pub trait LineReader {
    fn read_line(&mut self, prompt: &str, writer: &mut dyn Write) -> anyhow::Result<LineRead>;
}

pub struct BufReadLineReader<'a, R: BufRead> {
    reader: &'a mut R,
}

impl<'a, R: BufRead> BufReadLineReader<'a, R> {
    pub fn new(reader: &'a mut R) -> Self {
        Self { reader }
    }
}

impl<R: BufRead> LineReader for BufReadLineReader<'_, R> {
    fn read_line(&mut self, prompt: &str, writer: &mut dyn Write) -> anyhow::Result<LineRead> {
        write!(writer, "{prompt}")?;
        writer.flush()?;
        let mut line = String::new();
        if self.reader.read_line(&mut line)? == 0 {
            return Ok(LineRead::Eof);
        }
        Ok(LineRead::Line(line))
    }
}

pub struct RustylineLineReader {
    editor: DefaultEditor,
}

impl RustylineLineReader {
    pub fn new() -> anyhow::Result<Self> {
        let config = Config::builder()
            .auto_add_history(false)
            .history_ignore_space(true)
            .build();
        Ok(Self {
            editor: DefaultEditor::with_config(config)?,
        })
    }
}

impl LineReader for RustylineLineReader {
    fn read_line(&mut self, prompt: &str, writer: &mut dyn Write) -> anyhow::Result<LineRead> {
        writer.flush()?;
        match self.editor.readline(prompt) {
            Ok(line) => {
                if !line.trim().is_empty() {
                    self.editor.add_history_entry(line.as_str())?;
                }
                Ok(LineRead::Line(line))
            }
            Err(ReadlineError::Eof) => Ok(LineRead::Eof),
            Err(ReadlineError::Interrupted) => Ok(LineRead::Interrupted),
            Err(error) => Err(error.into()),
        }
    }
}

pub fn run_repl<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    commands: &CommandRegistry,
    state: &mut ShellState,
    skills: &SkillDiscovery,
    on_prompt: impl FnMut(&mut ShellState, &str, &mut W) -> anyhow::Result<String>,
) -> anyhow::Result<()> {
    let mut line_reader = BufReadLineReader::new(reader);
    run_repl_with_line_reader(&mut line_reader, writer, commands, state, skills, on_prompt)
}

pub fn run_tty_repl<W: Write>(
    writer: &mut W,
    commands: &CommandRegistry,
    state: &mut ShellState,
    skills: &SkillDiscovery,
    on_prompt: impl FnMut(&mut ShellState, &str, &mut W) -> anyhow::Result<String>,
) -> anyhow::Result<()> {
    let mut line_reader = RustylineLineReader::new()?;
    run_repl_with_line_reader(&mut line_reader, writer, commands, state, skills, on_prompt)
}

pub fn run_repl_with_line_reader<W: Write>(
    line_reader: &mut dyn LineReader,
    writer: &mut W,
    commands: &CommandRegistry,
    state: &mut ShellState,
    skills: &SkillDiscovery,
    mut on_prompt: impl FnMut(&mut ShellState, &str, &mut W) -> anyhow::Result<String>,
) -> anyhow::Result<()> {
    writeln!(writer, "magi-code interactive shell. Type /quit to exit.")?;
    loop {
        let line = match line_reader.read_line("> ", writer)? {
            LineRead::Line(line) => line,
            LineRead::Eof => {
                writeln!(writer, "bye")?;
                break;
            }
            LineRead::Interrupted => {
                writeln!(writer, "^C")?;
                continue;
            }
        };
        match handle_line(&line, commands) {
            ShellAction::Empty => {}
            ShellAction::Quit => {
                writeln!(writer, "bye")?;
                break;
            }
            ShellAction::BuiltIn { command, arg } => {
                match handle_builtin(command, arg.as_deref(), state) {
                    Ok(output) => writeln!(writer, "{output}")?,
                    Err(error) => {
                        let message = error.to_string();
                        append_shell_diagnostic(state, &message)?;
                        writeln!(writer, "{message}")?;
                    }
                }
            }
            ShellAction::Skill(name) => {
                let Some(skill) = skills.skills.get(&name) else {
                    let message = format!("skill not found: {name}");
                    append_shell_diagnostic(state, &message)?;
                    writeln!(writer, "{message}")?;
                    continue;
                };
                state.pending_skill_context = Some(format!(
                    "Skill `{}` instructions from {}:\n{}",
                    skill.name,
                    skill.path.display(),
                    skill.body
                ));
                writeln!(writer, "loaded skill for next prompt: {name}")?;
            }
            ShellAction::UnknownCommand(command) => {
                let message = format!("unknown command: {command}");
                append_shell_diagnostic(state, &message)?;
                writeln!(writer, "{message}")?;
            }
            ShellAction::Prompt(prompt) => {
                let response = on_prompt(state, &prompt, writer)?;
                if !response.is_empty() {
                    writeln!(writer, "{response}")?;
                }
            }
        }
    }
    Ok(())
}

fn append_shell_diagnostic(state: &ShellState, message: &str) -> anyhow::Result<()> {
    record_session_event(
        state.current_session.as_ref(),
        &state.cwd,
        "diagnostic",
        json!({"level":"error", "message": message}),
    )
}

pub fn handle_builtin(
    command: BuiltInCommand,
    arg: Option<&str>,
    state: &mut ShellState,
) -> anyhow::Result<String> {
    match command {
        BuiltInCommand::Session => Ok(format!(
            "session: {}",
            state.active_session_id().unwrap_or("<disabled>")
        )),
        BuiltInCommand::New => {
            let session = state.session_manager.create()?;
            let id = session.id().to_string();
            state.current_session = Some(session);
            Ok(format!("new session: {id}"))
        }
        BuiltInCommand::Resume => {
            let Some(id) = arg else {
                anyhow::bail!("/resume requires a session id");
            };
            let id = validate_session_id(id.to_string())?;
            let session = state.session_manager.open(id)?;
            if !session.path().exists() {
                anyhow::bail!("session does not exist: {}", session.id());
            }
            let id = session.id().to_string();
            state.current_session = Some(session);
            Ok(format!("resumed session: {id}"))
        }
        BuiltInCommand::Model => {
            if let Some(model) = arg.filter(|value| !value.trim().is_empty()) {
                state.model = model.trim().to_string();
                if let Some(config) = &state.config {
                    write_model_setting(config, &state.model)?;
                }
                Ok(format!("model set: {}", state.model))
            } else {
                Ok(format!("model: {}", state.model))
            }
        }
        BuiltInCommand::Login => {
            if let Some(api_key) = arg.filter(|value| !value.trim().is_empty()) {
                if let Some(config) = &mut state.config {
                    write_provider_api_key(config, api_key.trim())?;
                    config.api_key = Some(api_key.trim().to_string());
                    config.auth = Some(ProviderCredential::ApiKey {
                        key: api_key.trim().to_string(),
                    });
                    state.auth_state = config.auth_state();
                } else {
                    state.auth_state = AuthState::Ready {
                        provider: crate::providers::OPENAI_PROVIDER.to_string(),
                        credential: ProviderCredential::ApiKey {
                            key: api_key.trim().to_string(),
                        },
                    };
                }
                Ok("auth: API key saved".to_string())
            } else {
                Ok(format!(
                    "auth: {}",
                    if state.auth_state.is_ready() {
                        "configured"
                    } else {
                        "not configured; pass /login <api-key>"
                    }
                ))
            }
        }
        BuiltInCommand::Logout => {
            if let Some(config) = &mut state.config {
                clear_provider_auth(config)?;
                config.api_key = None;
                config.auth = None;
                state.auth_state = config.auth_state();
            } else {
                state.auth_state = AuthState::Missing {
                    provider: state.auth_state.provider().to_string(),
                };
            }
            Ok("auth: logged out".to_string())
        }
        BuiltInCommand::Compact => {
            let Some(session) = &state.current_session else {
                anyhow::bail!("/compact requires an active session");
            };
            let budget = state
                .config
                .as_ref()
                .and_then(|config| load_context_budget(config).ok())
                .unwrap_or_default();
            let summary = crate::context::compact_session(session, &state.cwd, &budget)?;
            Ok(format!(
                "compacted session context: {} estimated tokens",
                crate::context::estimate_text_tokens(&summary)
            ))
        }
        BuiltInCommand::Quit => Ok("bye".to_string()),
    }
}

pub fn write_model_setting(config: &EffectiveConfig, model: &str) -> anyhow::Result<()> {
    let mut settings = read_settings(&config.paths)?;
    settings.model = Some(model.to_string());
    write_settings(&config.paths, &settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        commands::CommandRegistry,
        config::{Auth, AuthProviderRecord, EffectiveConfig, McPaths},
        sessions::SessionManager,
        skills::Skill,
    };
    use serde_json::Value;
    use std::collections::BTreeMap;
    use tempfile::TempDir;

    fn test_state(temp: &TempDir) -> ShellState {
        ShellState::new(
            SessionManager::new(temp.path().join("sessions")),
            None,
            temp.path().to_path_buf(),
            "gpt-test".to_string(),
            AuthState::Missing {
                provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            },
        )
    }

    #[test]
    fn line_handler_recognizes_mvp_slash_commands_with_args() {
        let commands = CommandRegistry::mvp(&BTreeMap::new());
        assert_eq!(handle_line("/quit", &commands), ShellAction::Quit);
        assert_eq!(
            handle_line("/model gpt-next", &commands),
            ShellAction::BuiltIn {
                command: BuiltInCommand::Model,
                arg: Some("gpt-next".to_string())
            }
        );
        assert_eq!(
            handle_line("/missing", &commands),
            ShellAction::UnknownCommand("/missing".to_string())
        );
        assert_eq!(
            handle_line("hello", &commands),
            ShellAction::Prompt("hello".to_string())
        );
    }

    #[test]
    fn builtins_update_state_and_reject_missing_resume() {
        let temp = TempDir::new().unwrap();
        let mut state = test_state(&temp);
        assert_eq!(
            handle_builtin(BuiltInCommand::Session, None, &mut state).unwrap(),
            "session: <disabled>"
        );
        let new_output = handle_builtin(BuiltInCommand::New, None, &mut state).unwrap();
        assert!(new_output.starts_with("new session: "));
        assert!(state.active_session_id().is_some());
        assert!(!state.current_session.as_ref().unwrap().path().exists());
        assert_eq!(
            handle_builtin(BuiltInCommand::Model, Some("gpt-next"), &mut state).unwrap(),
            "model set: gpt-next"
        );
        assert!(handle_builtin(BuiltInCommand::Resume, Some("missing"), &mut state).is_err());
        state
            .current_session
            .as_ref()
            .unwrap()
            .append(&crate::sessions::SessionEvent::new(
                "user_input",
                state.current_session.as_ref().unwrap().id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"x".repeat(200)}),
            ))
            .unwrap();
        assert!(handle_builtin(BuiltInCommand::Compact, None, &mut state)
            .unwrap()
            .contains("compacted session context"));
    }

    #[test]
    fn model_and_auth_builtins_persist_existing_config_files() {
        let temp = TempDir::new().unwrap();
        let config = EffectiveConfig {
            provider: Some(crate::providers::OPENAI_PROVIDER.to_string()),
            model: None,
            no_color: false,
            api_key: None,
            auth: None,
            paths: McPaths::from_root(temp.path().join("mc")),
        };
        let mut state = test_state(&temp).with_config(config.clone());
        handle_builtin(BuiltInCommand::Model, Some("gpt-next"), &mut state).unwrap();
        handle_builtin(BuiltInCommand::Login, Some("secret"), &mut state).unwrap();
        assert!(std::fs::read_to_string(&config.paths.settings_file)
            .unwrap()
            .contains("gpt-next"));
        assert!(std::fs::read_to_string(&config.paths.auth_file)
            .unwrap()
            .contains("secret"));
        handle_builtin(BuiltInCommand::Logout, None, &mut state).unwrap();
        assert!(!std::fs::read_to_string(&config.paths.auth_file)
            .unwrap()
            .contains("secret"));
    }

    #[test]
    fn login_status_reports_codex_oauth_as_configured() {
        let temp = TempDir::new().unwrap();
        let config = EffectiveConfig {
            provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
            model: None,
            no_color: false,
            api_key: None,
            auth: Some(ProviderCredential::OAuth {
                access: "codex-access".to_string(),
                account_id: Some("acct_123".to_string()),
            }),
            paths: McPaths::from_root(temp.path().join("mc")),
        };
        let mut state = test_state(&temp).with_config(config);

        assert!(matches!(state.auth_state, AuthState::Ready { .. }));
        assert_eq!(
            handle_builtin(BuiltInCommand::Login, None, &mut state).unwrap(),
            "auth: configured"
        );
    }

    #[test]
    fn logout_preserves_unrelated_provider_auth_and_codex_account_id() {
        let temp = TempDir::new().unwrap();
        let config = EffectiveConfig {
            provider: Some(crate::providers::OPENAI_PROVIDER.to_string()),
            model: None,
            no_color: false,
            api_key: Some("openai-secret".to_string()),
            auth: Some(ProviderCredential::ApiKey {
                key: "openai-secret".to_string(),
            }),
            paths: McPaths::from_root(temp.path().join("mc")),
        };
        std::fs::create_dir_all(&config.paths.root).unwrap();
        std::fs::write(
            &config.paths.auth_file,
            r#"{
              "api_key":"legacy-key",
              "openai":{"type":"api_key","key":"openai-secret"},
              "openai-codex":{"type":"oauth","access":"codex-access","accountId":"acct_123"}
            }"#,
        )
        .unwrap();
        let mut state = test_state(&temp).with_config(config.clone());

        handle_builtin(BuiltInCommand::Logout, None, &mut state).unwrap();

        let auth: Auth =
            serde_json::from_str(&std::fs::read_to_string(&config.paths.auth_file).unwrap())
                .unwrap();
        assert!(!auth
            .providers
            .contains_key(crate::providers::OPENAI_PROVIDER));
        assert_eq!(auth.api_key, None);
        assert_eq!(
            auth.providers.get(crate::providers::OPENAI_CODEX_PROVIDER),
            Some(&AuthProviderRecord::OAuth {
                access: "codex-access".to_string(),
                refresh: None,
                expires: None,
                account_id: Some("acct_123".to_string()),
            })
        );
    }

    #[test]
    fn repl_streams_prompt_output_without_duplicate_final_response() {
        let temp = TempDir::new().unwrap();
        let mut state = test_state(&temp);
        let discovery = SkillDiscovery::default();
        let commands = CommandRegistry::mvp(&discovery.skills);
        let input = b"hello\n/quit\n";
        let mut reader = &input[..];
        let mut output = Vec::new();

        run_repl(
            &mut reader,
            &mut output,
            &commands,
            &mut state,
            &discovery,
            |_state, _prompt, writer| {
                write!(writer, "hel")?;
                writer.flush()?;
                write!(writer, "lo")?;
                writer.flush()?;
                writeln!(writer)?;
                Ok(String::new())
            },
        )
        .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.matches("hello").count(), 1);
        assert!(text.contains("hello\n> bye\n"));
    }

    #[test]
    fn repl_streams_tool_block_once_and_keeps_next_prompt_readable() {
        let temp = TempDir::new().unwrap();
        let mut state = test_state(&temp);
        let discovery = SkillDiscovery::default();
        let commands = CommandRegistry::mvp(&discovery.skills);
        let input = b"hello\n/quit\n";
        let mut reader = &input[..];
        let mut output = Vec::new();

        run_repl(
            &mut reader,
            &mut output,
            &commands,
            &mut state,
            &discovery,
            |_state, _prompt, writer| {
                write!(writer, "before")?;
                writeln!(writer)?;
                writeln!(writer, "--- TOOL START: read ---")?;
                writeln!(writer, "STATUS: success")?;
                writeln!(writer, "PATH: file.txt")?;
                writeln!(writer, "OUTPUT:")?;
                writeln!(writer, "hello")?;
                writeln!(writer, "--- TOOL END: read ---")?;
                write!(writer, "after")?;
                writeln!(writer)?;
                Ok(String::new())
            },
        )
        .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.matches("--- TOOL START: read ---").count(), 1);
        assert_eq!(text.matches("before").count(), 1);
        assert_eq!(text.matches("after").count(), 1);
        assert!(text.contains("--- TOOL END: read ---\nafter\n> bye\n"));
    }

    #[test]
    fn repl_streaming_error_keeps_next_prompt_readable() {
        let temp = TempDir::new().unwrap();
        let mut state = test_state(&temp);
        let discovery = SkillDiscovery::default();
        let commands = CommandRegistry::mvp(&discovery.skills);
        let input = b"hello\n/quit\n";
        let mut reader = &input[..];
        let mut output = Vec::new();

        run_repl(
            &mut reader,
            &mut output,
            &commands,
            &mut state,
            &discovery,
            |_state, _prompt, writer| {
                write!(writer, "partial")?;
                writer.flush()?;
                writeln!(writer)?;
                Ok("stream failed".to_string())
            },
        )
        .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("partial\nstream failed\n> bye\n"));
        assert_eq!(text.matches("partial").count(), 1);
    }

    #[test]
    fn repl_eof_exits_cleanly() {
        let temp = TempDir::new().unwrap();
        let mut state = test_state(&temp);
        let discovery = SkillDiscovery::default();
        let commands = CommandRegistry::mvp(&discovery.skills);
        let input = b"";
        let mut reader = &input[..];
        let mut output = Vec::new();

        run_repl(
            &mut reader,
            &mut output,
            &commands,
            &mut state,
            &discovery,
            |_state, _prompt, _writer| Ok(String::new()),
        )
        .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert_eq!(
            text,
            "magi-code interactive shell. Type /quit to exit.\n> bye\n"
        );
    }

    struct ScriptedLineReader {
        lines: std::collections::VecDeque<LineRead>,
    }

    impl ScriptedLineReader {
        fn new(lines: Vec<LineRead>) -> Self {
            Self {
                lines: lines.into(),
            }
        }
    }

    impl LineReader for ScriptedLineReader {
        fn read_line(&mut self, prompt: &str, writer: &mut dyn Write) -> anyhow::Result<LineRead> {
            write!(writer, "{prompt}")?;
            Ok(self.lines.pop_front().unwrap_or(LineRead::Eof))
        }
    }

    #[test]
    fn repl_ctrl_c_clears_line_and_continues() {
        let temp = TempDir::new().unwrap();
        let mut state = test_state(&temp);
        let discovery = SkillDiscovery::default();
        let commands = CommandRegistry::mvp(&discovery.skills);
        let mut reader =
            ScriptedLineReader::new(vec![LineRead::Interrupted, LineRead::Line("/quit".into())]);
        let mut output = Vec::new();

        run_repl_with_line_reader(
            &mut reader,
            &mut output,
            &commands,
            &mut state,
            &discovery,
            |_state, _prompt, _writer| Ok(String::new()),
        )
        .unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("> ^C\n> bye\n"));
    }

    #[test]
    fn repl_login_and_logout_update_config_seen_by_next_prompt() {
        let temp = TempDir::new().unwrap();
        let config = EffectiveConfig {
            provider: Some(crate::providers::OPENAI_PROVIDER.to_string()),
            model: None,
            no_color: false,
            api_key: None,
            auth: None,
            paths: McPaths::from_root(temp.path().join("mc")),
        };
        let mut state = test_state(&temp).with_config(config);
        let discovery = SkillDiscovery::default();
        let commands = CommandRegistry::mvp(&discovery.skills);
        let input = b"/login repl-secret\nhello\n/logout\nhello\n/quit\n";
        let mut reader = &input[..];
        let mut output = Vec::new();
        run_repl(
            &mut reader,
            &mut output,
            &commands,
            &mut state,
            &discovery,
            |state, _prompt, _writer| {
                Ok(state
                    .config
                    .as_ref()
                    .unwrap()
                    .api_key
                    .clone()
                    .unwrap_or_default())
            },
        )
        .unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("auth: API key saved"));
        assert!(text.contains("repl-secret"));
        assert!(text.contains("auth: logged out"));
        assert!(state.config.as_ref().unwrap().api_key.is_none());
    }

    #[test]
    fn repl_loads_skill_context_for_next_prompt() {
        let temp = TempDir::new().unwrap();
        let mut state = test_state(&temp);
        let mut discovery = SkillDiscovery::default();
        discovery.skills.insert(
            "review".to_string(),
            Skill {
                name: "review".to_string(),
                path: temp.path().join("SKILL.md"),
                frontmatter: BTreeMap::<String, Value>::new(),
                body: "review hard".to_string(),
            },
        );
        let commands = CommandRegistry::mvp(&discovery.skills);
        let input = b"/skill:review\nhello\n/quit\n";
        let mut reader = &input[..];
        let mut output = Vec::new();
        run_repl(
            &mut reader,
            &mut output,
            &commands,
            &mut state,
            &discovery,
            |state, prompt, _writer| {
                let skill = state.take_skill_context().unwrap();
                Ok(format!("{prompt}: {skill}"))
            },
        )
        .unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("loaded skill for next prompt: review"));
        assert!(text.contains("hello: Skill `review` instructions"));
        assert!(text.contains("bye"));
    }
}
