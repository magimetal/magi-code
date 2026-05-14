use crate::{
    commands::{CommandKind, CommandRegistry},
    config::{Auth, AuthProviderRecord, EffectiveConfig, ProviderCredential, Settings},
    sessions::{validate_session_id, Session, SessionManager},
    skills::SkillDiscovery,
};
use serde_json::json;
use std::{
    fs,
    io::{BufRead, Write},
    path::PathBuf,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellAction {
    Empty,
    Prompt(String),
    Quit,
    BuiltIn { name: String, arg: Option<String> },
    Skill(String),
    UnknownCommand(String),
}

#[derive(Debug, Clone)]
pub struct ShellState {
    pub session_manager: SessionManager,
    pub current_session: Option<Session>,
    pub cwd: PathBuf,
    pub model: String,
    pub api_key_configured: bool,
    pub pending_skill_context: Option<String>,
    pub config: Option<EffectiveConfig>,
}

impl ShellState {
    pub fn new(
        session_manager: SessionManager,
        current_session: Option<Session>,
        cwd: PathBuf,
        model: String,
        api_key_configured: bool,
    ) -> Self {
        Self {
            session_manager,
            current_session,
            cwd,
            model,
            api_key_configured,
            pending_skill_context: None,
            config: None,
        }
    }

    pub fn with_config(mut self, config: EffectiveConfig) -> Self {
        self.config = Some(config);
        self
    }

    pub fn active_session_id(&self) -> Option<&str> {
        self.current_session
            .as_ref()
            .map(|session| session.id.as_str())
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
                CommandKind::BuiltIn if command.name == "quit" => ShellAction::Quit,
                CommandKind::BuiltIn => ShellAction::BuiltIn {
                    name: command.name.clone(),
                    arg: arg.filter(|value| !value.is_empty()),
                },
                CommandKind::Skill { skill_name } => ShellAction::Skill(skill_name.clone()),
            },
            None => ShellAction::UnknownCommand(command_token.to_string()),
        };
    }
    ShellAction::Prompt(trimmed.to_string())
}

pub fn run_repl<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    commands: &CommandRegistry,
    state: &mut ShellState,
    skills: &SkillDiscovery,
    mut on_prompt: impl FnMut(&mut ShellState, &str) -> anyhow::Result<String>,
) -> anyhow::Result<()> {
    writeln!(writer, "magi-code interactive shell. Type /quit to exit.")?;
    loop {
        write!(writer, "> ")?;
        writer.flush()?;
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        match handle_line(&line, commands) {
            ShellAction::Empty => {}
            ShellAction::Quit => {
                writeln!(writer, "bye")?;
                break;
            }
            ShellAction::BuiltIn { name, arg } => {
                match handle_builtin(&name, arg.as_deref(), state) {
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
                let response = on_prompt(state, &prompt)?;
                if !response.is_empty() {
                    writeln!(writer, "{response}")?;
                }
            }
        }
    }
    Ok(())
}

fn append_shell_diagnostic(state: &ShellState, message: &str) -> anyhow::Result<()> {
    if let Some(session) = &state.current_session {
        session.append(&crate::sessions::SessionEvent::new(
            "diagnostic",
            session.id.clone(),
            state.cwd.clone(),
            json!({"level":"error", "message": message}),
        ))?;
    }
    Ok(())
}

pub fn handle_builtin(
    name: &str,
    arg: Option<&str>,
    state: &mut ShellState,
) -> anyhow::Result<String> {
    match name {
        "session" => Ok(format!(
            "session: {}",
            state.active_session_id().unwrap_or("<disabled>")
        )),
        "new" => {
            let session = state.session_manager.create()?;
            let id = session.id.clone();
            state.current_session = Some(session);
            Ok(format!("new session: {id}"))
        }
        "resume" => {
            let Some(id) = arg else {
                anyhow::bail!("/resume requires a session id");
            };
            let id = validate_session_id(id.to_string())?;
            let session = state.session_manager.open(id)?;
            if !session.path.exists() {
                anyhow::bail!("session does not exist: {}", session.id);
            }
            let id = session.id.clone();
            state.current_session = Some(session);
            Ok(format!("resumed session: {id}"))
        }
        "model" => {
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
        "login" => {
            if let Some(api_key) = arg.filter(|value| !value.trim().is_empty()) {
                if let Some(config) = &mut state.config {
                    write_auth(config, api_key.trim())?;
                    config.api_key = Some(api_key.trim().to_string());
                    config.auth = Some(ProviderCredential::ApiKey {
                        key: api_key.trim().to_string(),
                    });
                }
                state.api_key_configured = true;
                Ok("auth: API key saved".to_string())
            } else {
                Ok(format!(
                    "auth: {}",
                    if state.api_key_configured {
                        "configured"
                    } else {
                        "not configured; pass /login <api-key>"
                    }
                ))
            }
        }
        "logout" => {
            state.api_key_configured = false;
            if let Some(config) = &mut state.config {
                clear_auth(config)?;
                config.api_key = None;
                config.auth = None;
            }
            Ok("auth: logged out".to_string())
        }
        "compact" => {
            let Some(session) = &state.current_session else {
                anyhow::bail!("/compact requires an active session");
            };
            let budget = state
                .config
                .as_ref()
                .and_then(|config| read_context_setting(config).ok())
                .unwrap_or_default();
            let summary = crate::context::compact_session(session, &state.cwd, &budget)?;
            Ok(format!(
                "compacted session context: {} estimated tokens",
                crate::context::estimate_text_tokens(&summary)
            ))
        }
        _ => Ok(format!("unknown built-in command: /{name}")),
    }
}

fn read_context_setting(config: &EffectiveConfig) -> anyhow::Result<crate::context::ContextBudget> {
    let settings: Settings = if config.paths.settings_file.exists() {
        serde_json::from_str(&fs::read_to_string(&config.paths.settings_file)?)?
    } else {
        Settings::default()
    };
    Ok(settings.context.unwrap_or_default())
}

pub fn write_model_setting(config: &EffectiveConfig, model: &str) -> anyhow::Result<()> {
    let mut settings: Settings = if config.paths.settings_file.exists() {
        serde_json::from_str(&fs::read_to_string(&config.paths.settings_file)?)?
    } else {
        Settings::default()
    };
    settings.model = Some(model.to_string());
    fs::create_dir_all(&config.paths.root)?;
    fs::write(
        &config.paths.settings_file,
        serde_json::to_string_pretty(&settings)?,
    )?;
    Ok(())
}

pub fn write_auth(config: &EffectiveConfig, api_key: &str) -> anyhow::Result<()> {
    let provider = config
        .provider
        .as_deref()
        .unwrap_or(crate::providers::OPENAI_CODEX_PROVIDER);
    if provider != crate::providers::OPENAI_PROVIDER {
        anyhow::bail!("/login <api-key> is supported only for provider 'openai'; import provider-keyed OAuth auth for 'openai-codex'");
    }
    let mut auth = read_auth_file(config)?;
    auth.providers.insert(
        provider.to_string(),
        AuthProviderRecord::ApiKey {
            key: api_key.to_string(),
        },
    );
    auth.api_key = None;
    write_auth_file(config, &auth)
}

pub fn clear_auth(config: &EffectiveConfig) -> anyhow::Result<()> {
    let provider = config
        .provider
        .as_deref()
        .unwrap_or(crate::providers::OPENAI_CODEX_PROVIDER);
    let mut auth = read_auth_file(config)?;
    auth.providers.remove(provider);
    if provider == crate::providers::OPENAI_PROVIDER {
        auth.api_key = None;
    }
    write_auth_file(config, &auth)
}

fn read_auth_file(config: &EffectiveConfig) -> anyhow::Result<Auth> {
    if config.paths.auth_file.exists() {
        Ok(serde_json::from_str(&fs::read_to_string(
            &config.paths.auth_file,
        )?)?)
    } else {
        Ok(Auth::default())
    }
}

fn write_auth_file(config: &EffectiveConfig, auth: &Auth) -> anyhow::Result<()> {
    fs::create_dir_all(&config.paths.root)?;
    fs::write(&config.paths.auth_file, serde_json::to_string_pretty(auth)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&config.paths.auth_file, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

pub fn session_event_payload_text(text: &str) -> serde_json::Value {
    json!({"text": text})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        commands::CommandRegistry,
        config::{EffectiveConfig, McPaths},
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
            false,
        )
    }

    #[test]
    fn line_handler_recognizes_mvp_slash_commands_with_args() {
        let commands = CommandRegistry::mvp(&BTreeMap::new());
        assert_eq!(handle_line("/quit", &commands), ShellAction::Quit);
        assert_eq!(
            handle_line("/model gpt-next", &commands),
            ShellAction::BuiltIn {
                name: "model".to_string(),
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
            handle_builtin("session", None, &mut state).unwrap(),
            "session: <disabled>"
        );
        let new_output = handle_builtin("new", None, &mut state).unwrap();
        assert!(new_output.starts_with("new session: "));
        assert!(state.active_session_id().is_some());
        assert!(!state.current_session.as_ref().unwrap().path.exists());
        assert_eq!(
            handle_builtin("model", Some("gpt-next"), &mut state).unwrap(),
            "model set: gpt-next"
        );
        assert!(handle_builtin("resume", Some("missing"), &mut state).is_err());
        state
            .current_session
            .as_ref()
            .unwrap()
            .append(&crate::sessions::SessionEvent::new(
                "user_input",
                state.current_session.as_ref().unwrap().id.clone(),
                temp.path().to_path_buf(),
                json!({"text":"x".repeat(200)}),
            ))
            .unwrap();
        assert!(handle_builtin("compact", None, &mut state)
            .unwrap()
            .contains("compacted session context"));
    }

    #[test]
    fn model_and_auth_builtins_persist_existing_config_files() {
        let temp = TempDir::new().unwrap();
        let config = EffectiveConfig {
            provider: Some(crate::providers::OPENAI_PROVIDER.to_string()),
            model: None,
            api_key: None,
            auth: None,
            paths: McPaths::from_root(temp.path().join("mc")),
        };
        let mut state = test_state(&temp).with_config(config.clone());
        handle_builtin("model", Some("gpt-next"), &mut state).unwrap();
        handle_builtin("login", Some("secret"), &mut state).unwrap();
        assert!(std::fs::read_to_string(&config.paths.settings_file)
            .unwrap()
            .contains("gpt-next"));
        assert!(std::fs::read_to_string(&config.paths.auth_file)
            .unwrap()
            .contains("secret"));
        handle_builtin("logout", None, &mut state).unwrap();
        assert!(!std::fs::read_to_string(&config.paths.auth_file)
            .unwrap()
            .contains("secret"));
    }

    #[test]
    fn logout_preserves_unrelated_provider_auth_and_codex_account_id() {
        let temp = TempDir::new().unwrap();
        let config = EffectiveConfig {
            provider: Some(crate::providers::OPENAI_PROVIDER.to_string()),
            model: None,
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

        handle_builtin("logout", None, &mut state).unwrap();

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
    fn repl_login_and_logout_update_config_seen_by_next_prompt() {
        let temp = TempDir::new().unwrap();
        let config = EffectiveConfig {
            provider: Some(crate::providers::OPENAI_PROVIDER.to_string()),
            model: None,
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
            |state, _prompt| {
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
            |state, prompt| {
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
