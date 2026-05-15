use crate::skills::Skill;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltInCommand {
    Model,
    Login,
    Logout,
    Session,
    New,
    Compact,
    Resume,
    Quit,
}

impl BuiltInCommand {
    pub const ALL: [Self; 8] = [
        Self::Model,
        Self::Login,
        Self::Logout,
        Self::Session,
        Self::New,
        Self::Compact,
        Self::Resume,
        Self::Quit,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::Login => "login",
            Self::Logout => "logout",
            Self::Session => "session",
            Self::New => "new",
            Self::Compact => "compact",
            Self::Resume => "resume",
            Self::Quit => "quit",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Model => "show or change the active model",
            Self::Login => "configure provider authentication",
            Self::Logout => "clear provider authentication state",
            Self::Session => "show current session details",
            Self::New => "start a new session",
            Self::Compact => "compact active context",
            Self::Resume => "resume a saved session",
            Self::Quit => "exit magi-code",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandKind {
    BuiltIn(BuiltInCommand),
    Skill { skill_name: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
    pub kind: CommandKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandRegistry {
    commands: BTreeMap<String, SlashCommand>,
}

impl CommandRegistry {
    pub fn mvp(skills: &BTreeMap<String, Skill>) -> Self {
        let mut registry = Self::default();
        for command in BuiltInCommand::ALL {
            registry.insert_builtin(command);
        }
        for name in skills.keys() {
            let command_name = format!("skill:{name}");
            registry.commands.insert(
                command_name.clone(),
                SlashCommand {
                    name: command_name,
                    description: format!("invoke skill {name}"),
                    kind: CommandKind::Skill {
                        skill_name: name.clone(),
                    },
                },
            );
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
