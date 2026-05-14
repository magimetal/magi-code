use crate::skills::Skill;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandKind {
    BuiltIn,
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
        for (name, description) in [
            ("model", "show or change the active model"),
            ("login", "configure provider authentication"),
            ("logout", "clear provider authentication state"),
            ("session", "show current session details"),
            ("new", "start a new session"),
            ("compact", "compact active context"),
            ("resume", "resume a saved session"),
            ("quit", "exit magi-code"),
        ] {
            registry.insert_builtin(name, description);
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

    fn insert_builtin(&mut self, name: &str, description: &str) {
        self.commands.insert(
            name.to_string(),
            SlashCommand {
                name: name.to_string(),
                description: description.to_string(),
                kind: CommandKind::BuiltIn,
            },
        );
    }
}
