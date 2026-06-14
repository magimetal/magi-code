pub(crate) mod runtime;

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltInCommand {
    Help,
    Login,
    Logout,
    Compact,
    New,
    Model,
    SystemPrompt,
    Skills,
    Sessions,
    PruneSessions,
    Quit,
}

impl BuiltInCommand {
    pub const ALL: [Self; 11] = [
        Self::Help,
        Self::Login,
        Self::Logout,
        Self::Compact,
        Self::New,
        Self::Model,
        Self::SystemPrompt,
        Self::Skills,
        Self::Sessions,
        Self::PruneSessions,
        Self::Quit,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Help => "help",
            Self::Login => "login",
            Self::Logout => "logout",
            Self::Compact => "compact",
            Self::New => "new",
            Self::Model => "model",
            Self::SystemPrompt => "system-prompt",
            Self::Skills => "skills",
            Self::Sessions => "sessions",
            Self::PruneSessions => "prune-sessions",
            Self::Quit => "quit",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Help => "open Mission Control help",
            Self::Login => "connect OpenAI Codex or configure a custom provider",
            Self::Logout => "remove provider auth or custom provider metadata",
            Self::Compact => "summarize earlier session turns into a replay boundary",
            Self::New => "start a new session",
            Self::Model => "select a provider-qualified model",
            Self::SystemPrompt => "show the current computed system prompt",
            Self::Skills => "manage assistant skill availability",
            Self::Sessions => "switch active Mission Control session",
            Self::PruneSessions => "delete old local session JSONL files",
            Self::Quit => "exit magi-code",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandKind {
    BuiltIn(BuiltInCommand),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
    pub kind: CommandKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ParsedSlashCommand<'a> {
    Empty,
    Prompt(&'a str),
    BuiltIn {
        command: BuiltInCommand,
        arg: Option<&'a str>,
    },
    Unknown {
        token: &'a str,
    },
}

pub(crate) fn parse_slash_command<'a>(
    input: &'a str,
    commands: &CommandRegistry,
) -> ParsedSlashCommand<'a> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return ParsedSlashCommand::Empty;
    }
    if !trimmed.starts_with('/') {
        return ParsedSlashCommand::Prompt(trimmed);
    }
    let (token, arg) = split_slash_command(trimmed);
    match commands.get(token).map(|command| &command.kind) {
        Some(CommandKind::BuiltIn(command)) => ParsedSlashCommand::BuiltIn {
            command: *command,
            arg,
        },
        None => ParsedSlashCommand::Unknown { token },
    }
}

fn split_slash_command(input: &str) -> (&str, Option<&str>) {
    input
        .split_once(char::is_whitespace)
        .map(|(token, arg)| (token, Some(arg.trim()).filter(|arg| !arg.is_empty())))
        .unwrap_or((input, None))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandRegistry {
    commands: BTreeMap<String, SlashCommand>,
}

impl CommandRegistry {
    pub fn mvp() -> Self {
        let mut registry = Self::default();
        for command in BuiltInCommand::ALL {
            registry.insert_builtin(command);
        }
        registry
    }

    pub fn get(&self, input: &str) -> Option<&SlashCommand> {
        input
            .strip_prefix('/')
            .and_then(|name| self.commands.get(name))
    }

    pub fn list(&self) -> Vec<&SlashCommand> {
        self.commands.values().collect()
    }

    fn insert_builtin(&mut self, command: BuiltInCommand) {
        let name = command.name().to_string();
        self.commands.insert(
            name.clone(),
            SlashCommand {
                name,
                description: command.description().to_string(),
                kind: CommandKind::BuiltIn(command),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::{SkillRoots, discover_skills};
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn slash_command_parser_is_canonical_for_shell_and_tui() {
        let registry = CommandRegistry::mvp();
        assert_eq!(
            parse_slash_command("", &registry),
            ParsedSlashCommand::Empty
        );
        assert_eq!(
            parse_slash_command("  \n  ", &registry),
            ParsedSlashCommand::Empty
        );
        assert_eq!(
            parse_slash_command("  hello  ", &registry),
            ParsedSlashCommand::Prompt("hello")
        );
        assert_eq!(
            parse_slash_command(" /login openai-codex ", &registry),
            ParsedSlashCommand::BuiltIn {
                command: BuiltInCommand::Login,
                arg: Some("openai-codex")
            }
        );
        assert_eq!(
            parse_slash_command("/compact keep file paths", &registry),
            ParsedSlashCommand::BuiltIn {
                command: BuiltInCommand::Compact,
                arg: Some("keep file paths")
            }
        );
        assert_eq!(
            parse_slash_command("/new\ntext", &registry),
            ParsedSlashCommand::BuiltIn {
                command: BuiltInCommand::New,
                arg: Some("text")
            }
        );
        assert_eq!(
            parse_slash_command("/missing arg", &registry),
            ParsedSlashCommand::Unknown { token: "/missing" }
        );
    }

    #[test]
    fn command_registry_registers_mvp_builtins() {
        let temp = TempDir::new().unwrap();
        let mc_skills = temp.path().join("mc/skills");
        fs::create_dir_all(mc_skills.join("review")).unwrap();
        fs::write(mc_skills.join("review/SKILL.md"), "# Review\n").unwrap();
        let discovery = discover_skills(&SkillRoots {
            mc_skills,
            repo_skills: temp.path().join("missing-repo"),
            legacy_agents_skills: temp.path().join("missing-legacy"),
            additional_paths: Vec::new(),
        });
        assert!(discovery.skills.contains_key("review"));

        let registry = CommandRegistry::mvp();
        let names: Vec<_> = registry
            .list()
            .into_iter()
            .map(|command| command.name.as_str())
            .collect();
        assert_eq!(
            names,
            vec![
                "compact",
                "help",
                "login",
                "logout",
                "model",
                "new",
                "prune-sessions",
                "quit",
                "sessions",
                "skills",
                "system-prompt"
            ]
        );
        assert_eq!(
            registry.get("/help").map(|command| &command.kind),
            Some(&CommandKind::BuiltIn(BuiltInCommand::Help))
        );
        assert_eq!(
            registry.get("/login").map(|command| &command.kind),
            Some(&CommandKind::BuiltIn(BuiltInCommand::Login))
        );
        assert_eq!(
            registry.get("/logout").map(|command| &command.kind),
            Some(&CommandKind::BuiltIn(BuiltInCommand::Logout))
        );
        assert_eq!(
            registry.get("/compact").map(|command| &command.kind),
            Some(&CommandKind::BuiltIn(BuiltInCommand::Compact))
        );
        assert_eq!(
            registry.get("/new").map(|command| &command.kind),
            Some(&CommandKind::BuiltIn(BuiltInCommand::New))
        );
        assert_eq!(
            registry.get("/model").map(|command| &command.kind),
            Some(&CommandKind::BuiltIn(BuiltInCommand::Model))
        );
        assert_eq!(
            registry.get("/system-prompt").map(|command| &command.kind),
            Some(&CommandKind::BuiltIn(BuiltInCommand::SystemPrompt))
        );
        assert_eq!(
            registry.get("/skills").map(|command| &command.kind),
            Some(&CommandKind::BuiltIn(BuiltInCommand::Skills))
        );
        assert_eq!(
            registry.get("/sessions").map(|command| &command.kind),
            Some(&CommandKind::BuiltIn(BuiltInCommand::Sessions))
        );
        assert_eq!(
            registry.get("/prune-sessions").map(|command| &command.kind),
            Some(&CommandKind::BuiltIn(BuiltInCommand::PruneSessions))
        );
        assert_eq!(
            registry.get("/quit").map(|command| &command.kind),
            Some(&CommandKind::BuiltIn(BuiltInCommand::Quit))
        );
        for removed in ["/session", "/resume", "/skill:review"] {
            assert!(
                registry.get(removed).is_none(),
                "{removed} should be absent"
            );
        }
    }
}
