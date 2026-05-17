use crate::{
    instructions::{InstructionFile, InstructionSourceKind},
    skills::SkillDiscovery,
};

pub(super) fn build_system_prompt(
    instructions: &[InstructionFile],
    skills: &SkillDiscovery,
) -> String {
    let mut prompt = String::from(concat!(
        "You are magi-code, a local CLI coding agent. ",
        "Follow repository instructions, keep changes scoped, ",
        "and use only the built-in cwd-scoped tools when needed.\n\n"
    ));
    if instructions.is_empty() {
        prompt.push_str("No AGENTS.md instruction files were discovered.\n");
    } else {
        prompt.push_str("Discovered instruction files, in precedence order:\n");
        for instruction in instructions {
            let label = match instruction.kind {
                InstructionSourceKind::User => "user",
                InstructionSourceKind::Repository => "repository",
            };
            prompt.push_str(&format!(
                "\n--- {label}: {} ---\n{}\n",
                instruction.path.display(),
                instruction.content
            ));
        }
    }

    prompt.push_str("\nAvailable skills for future slash-command loading:\n");
    if skills.skills.is_empty() {
        prompt.push_str("- none\n");
    } else {
        for name in skills.skills.keys() {
            prompt.push_str(&format!("- {name}\n"));
        }
    }
    prompt.push_str(
        "\nAvailable built-in tools: read, bash, edit, write, ffgrep, parallel_subagents.\n",
    );
    prompt
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::Skill;
    use serde_json::Value;
    use std::{collections::BTreeMap, path::PathBuf};

    #[test]
    fn system_prompt_includes_agents_and_skill_names() {
        let instructions = vec![InstructionFile {
            kind: InstructionSourceKind::Repository,
            path: PathBuf::from("/repo/AGENTS.md"),
            content: "repo rules".to_string(),
        }];
        let mut skills = SkillDiscovery::default();
        skills.skills.insert(
            "review".to_string(),
            Skill {
                name: "review".to_string(),
                path: PathBuf::from("/repo/.agents/skills/review/SKILL.md"),
                frontmatter: BTreeMap::<String, Value>::new(),
                body: "review skill".to_string(),
            },
        );

        let prompt = build_system_prompt(&instructions, &skills);
        assert!(prompt.contains("repo rules"));
        assert!(prompt.contains("/repo/AGENTS.md"));
        assert!(prompt.contains("- review"));
        assert!(prompt.contains("Available built-in tools"));
    }
}
