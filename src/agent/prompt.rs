use crate::{
    instructions::{InstructionFile, InstructionSourceKind},
    skills::SkillDiscovery,
    tools::MVP_TOOL_CAPABILITIES,
};
use anyhow::Context;
use std::{fs, path::Path};

const SYSTEM_FRAGMENT: &str = "system.md";
const TOOLS_FRAGMENT: &str = "tools.md";
const SKILLS_FRAGMENT: &str = "skills.md";
const COMPACT_FRAGMENT: &str = "compact.md";

const DEFAULT_SYSTEM_TEMPLATE: &str = include_str!("../../prompts/system.md");
const DEFAULT_TOOLS_TEMPLATE: &str = include_str!("../../prompts/tools.md");
const DEFAULT_SKILLS_TEMPLATE: &str = include_str!("../../prompts/skills.md");
const DEFAULT_COMPACT_TEMPLATE: &str = include_str!("../../prompts/compact.md");

pub(super) fn build_system_prompt(
    instructions: &[InstructionFile],
    skills: &SkillDiscovery,
) -> anyhow::Result<String> {
    build_system_prompt_with_prompt_dir(None, instructions, skills)
}

pub(super) fn build_system_prompt_with_prompt_dir(
    prompt_dir: Option<&Path>,
    instructions: &[InstructionFile],
    skills: &SkillDiscovery,
) -> anyhow::Result<String> {
    build_system_prompt_with_prompt_dir_and_subagents(prompt_dir, instructions, skills, None)
}

pub(super) fn build_system_prompt_with_prompt_dir_and_subagents(
    prompt_dir: Option<&Path>,
    instructions: &[InstructionFile],
    skills: &SkillDiscovery,
    subagents_section: Option<&str>,
) -> anyhow::Result<String> {
    let defaults = PromptTemplateDefaults::bundled();
    build_system_prompt_from_templates(
        prompt_dir,
        &defaults,
        instructions,
        skills,
        subagents_section,
    )
}

pub(crate) fn load_compact_prompt(prompt_dir: Option<&Path>) -> anyhow::Result<String> {
    let values = TemplateValues {
        tools_list: String::new(),
        skills_list: String::new(),
    };
    render_fragment(
        &load_fragment(prompt_dir, COMPACT_FRAGMENT, DEFAULT_COMPACT_TEMPLATE)?,
        &values,
    )
}

fn build_system_prompt_from_templates(
    prompt_dir: Option<&Path>,
    defaults: &PromptTemplateDefaults<'_>,
    instructions: &[InstructionFile],
    skills: &SkillDiscovery,
    subagents_section: Option<&str>,
) -> anyhow::Result<String> {
    let values = TemplateValues::from_skills(skills);
    let system = render_fragment(
        &load_fragment(prompt_dir, SYSTEM_FRAGMENT, defaults.system)?,
        &values,
    )?;
    let tools = render_fragment(
        &load_fragment(prompt_dir, TOOLS_FRAGMENT, defaults.tools)?,
        &values,
    )?;
    let skills = render_fragment(
        &load_fragment(prompt_dir, SKILLS_FRAGMENT, defaults.skills)?,
        &values,
    )?;

    Ok(join_prompt_sections([
        system,
        tools,
        subagents_section.unwrap_or_default().to_string(),
        skills,
        render_dynamic_instructions(instructions),
    ]))
}

fn load_fragment(
    prompt_dir: Option<&Path>,
    fragment_name: &'static str,
    default_template: &str,
) -> anyhow::Result<PromptFragment> {
    if let Some(prompt_dir) = prompt_dir {
        let path = prompt_dir.join(fragment_name);
        if path.exists() {
            let content = fs::read_to_string(&path).with_context(|| {
                format!(
                    "failed to read prompt template fragment '{fragment_name}' at {}",
                    path.display()
                )
            })?;
            return Ok(PromptFragment {
                name: fragment_name,
                content,
            });
        }
    }
    Ok(PromptFragment {
        name: fragment_name,
        content: default_template.to_string(),
    })
}

fn render_fragment(fragment: &PromptFragment, values: &TemplateValues) -> anyhow::Result<String> {
    let mut rendered = String::with_capacity(fragment.content.len());
    let mut rest = fragment.content.as_str();
    loop {
        let Some(open) = rest.find("{{") else {
            if let Some(close) = rest.find("}}") {
                anyhow::bail!(
                    "malformed prompt template variable in '{}': unexpected '}}}}' at byte {}",
                    fragment.name,
                    close
                );
            }
            rendered.push_str(rest);
            return Ok(rendered);
        };
        if let Some(close) = rest[..open].find("}}") {
            anyhow::bail!(
                "malformed prompt template variable in '{}': unexpected '}}}}' at byte {}",
                fragment.name,
                close
            );
        }
        rendered.push_str(&rest[..open]);
        let after_open = &rest[open + 2..];
        let Some(close) = after_open.find("}}") else {
            anyhow::bail!(
                "malformed prompt template variable in '{}': missing closing '}}}}' for token starting at byte {}",
                fragment.name,
                open
            );
        };
        let token = &after_open[..close];
        let replacement = match token.trim() {
            "TOOLS_LIST" if token == "TOOLS_LIST" => values.tools_list.as_str(),
            "SKILLS_LIST" if token == "SKILLS_LIST" => values.skills_list.as_str(),
            supported @ ("TOOLS_LIST" | "SKILLS_LIST") => {
                anyhow::bail!(
                    "malformed prompt template variable in '{}': use '{{{{{supported}}}}}' without extra whitespace",
                    fragment.name
                );
            }
            other => anyhow::bail!(
                "unsupported prompt template variable in '{}': '{{{{{other}}}}}'; supported variables are '{{{{TOOLS_LIST}}}}' and '{{{{SKILLS_LIST}}}}'",
                fragment.name
            ),
        };
        rendered.push_str(replacement);
        rest = &after_open[close + 2..];
    }
}

fn render_dynamic_instructions(instructions: &[InstructionFile]) -> String {
    let mut prompt = String::new();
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
    prompt
}

fn join_prompt_sections(sections: impl IntoIterator<Item = String>) -> String {
    let mut prompt = String::new();
    for section in sections {
        let section = section.trim_end();
        if section.is_empty() {
            continue;
        }
        if !prompt.is_empty() {
            prompt.push_str("\n\n");
        }
        prompt.push_str(section);
    }
    prompt.push('\n');
    prompt
}

fn render_tools_list() -> String {
    MVP_TOOL_CAPABILITIES
        .iter()
        .map(|tool| format!("- `{}`: {}", tool.canonical_name(), tool.description()))
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_skills_list(skills: &SkillDiscovery) -> String {
    if skills.skills.is_empty() {
        return "- none".to_string();
    }
    skills
        .skills
        .keys()
        .map(|name| format!("- {name}"))
        .collect::<Vec<_>>()
        .join("\n")
}

struct PromptFragment {
    name: &'static str,
    content: String,
}

struct PromptTemplateDefaults<'a> {
    system: &'a str,
    tools: &'a str,
    skills: &'a str,
}

impl PromptTemplateDefaults<'static> {
    fn bundled() -> Self {
        Self {
            system: DEFAULT_SYSTEM_TEMPLATE,
            tools: DEFAULT_TOOLS_TEMPLATE,
            skills: DEFAULT_SKILLS_TEMPLATE,
        }
    }
}

struct TemplateValues {
    tools_list: String,
    skills_list: String,
}

impl TemplateValues {
    fn from_skills(skills: &SkillDiscovery) -> Self {
        Self {
            tools_list: render_tools_list(),
            skills_list: render_skills_list(skills),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::{Skill, filter_enabled_skills};
    use serde_json::Value;
    use std::{
        collections::{BTreeMap, BTreeSet},
        path::PathBuf,
    };
    use tempfile::TempDir;

    fn skill(name: &str) -> Skill {
        Skill {
            name: name.to_string(),
            path: PathBuf::from(format!("/repo/.agents/skills/{name}/SKILL.md")),
            frontmatter: BTreeMap::<String, Value>::new(),
            body: format!("{name} skill"),
        }
    }

    fn defaults() -> PromptTemplateDefaults<'static> {
        PromptTemplateDefaults {
            system: "SYSTEM",
            tools: "TOOLS\n{{TOOLS_LIST}}",
            skills: "SKILLS\n{{SKILLS_LIST}}",
        }
    }

    #[test]
    fn compact_prompt_uses_user_override_or_bundled_default() {
        let bundled = load_compact_prompt(None).unwrap();
        assert!(bundled.contains("continuation-ready summary"));
        assert!(bundled.contains("Exclude credentials"));

        let temp = TempDir::new().unwrap();
        let prompt_dir = temp.path().join("prompts");
        fs::create_dir_all(&prompt_dir).unwrap();
        fs::write(prompt_dir.join("compact.md"), "USER COMPACT PROMPT").unwrap();

        let overridden = load_compact_prompt(Some(&prompt_dir)).unwrap();

        assert_eq!(overridden, "USER COMPACT PROMPT");
    }

    #[test]
    fn compact_prompt_unreadable_override_is_actionable() {
        let temp = TempDir::new().unwrap();
        let prompt_dir = temp.path().join("prompts");
        fs::create_dir_all(prompt_dir.join("compact.md")).unwrap();

        let error = load_compact_prompt(Some(&prompt_dir))
            .unwrap_err()
            .to_string();

        assert!(error.contains("compact.md"), "{error}");
        assert!(
            error.contains(&prompt_dir.join("compact.md").display().to_string()),
            "{error}"
        );
    }

    #[test]
    fn system_prompt_includes_agents_tools_subagents_and_skill_names_in_order() {
        let instructions = vec![InstructionFile {
            kind: InstructionSourceKind::Repository,
            path: PathBuf::from("/repo/AGENTS.md"),
            content: "repo rules".to_string(),
        }];
        let mut skills = SkillDiscovery::default();
        skills.skills.insert("review".to_string(), skill("review"));

        let prompt = build_system_prompt_from_templates(
            None,
            &defaults(),
            &instructions,
            &skills,
            Some("SUBAGENTS"),
        )
        .unwrap();

        let system_index = prompt.find("SYSTEM").unwrap();
        let tools_index = prompt.find("TOOLS").unwrap();
        let subagents_index = prompt.find("SUBAGENTS").unwrap();
        let skills_index = prompt.find("SKILLS").unwrap();
        let agents_index = prompt.find("Discovered instruction files").unwrap();
        assert!(system_index < tools_index);
        assert!(tools_index < subagents_index);
        assert!(subagents_index < skills_index);
        assert!(skills_index < agents_index);
        assert!(prompt.contains("repo rules"));
        assert!(prompt.contains("/repo/AGENTS.md"));
        assert!(prompt.contains("- review"));
        assert!(prompt.contains("- `bash`: Run a non-interactive shell command"));
        assert!(prompt.contains("- `skill`: Load the full SKILL.md"));
    }

    #[test]
    fn empty_subagents_section_is_omitted() {
        let prompt = build_system_prompt_from_templates(
            None,
            &defaults(),
            &[],
            &SkillDiscovery::default(),
            None,
        )
        .unwrap();

        assert!(!prompt.contains("SUBAGENTS"));
        assert!(prompt.find("TOOLS").unwrap() < prompt.find("SKILLS").unwrap());
    }

    #[test]
    fn user_overrides_take_precedence_independently() {
        let temp = TempDir::new().unwrap();
        let prompt_dir = temp.path().join("prompts");
        fs::create_dir_all(&prompt_dir).unwrap();
        fs::write(prompt_dir.join("system.md"), "USER SYSTEM").unwrap();
        fs::write(prompt_dir.join("skills.md"), "USER SKILLS\n{{SKILLS_LIST}}").unwrap();

        let prompt = build_system_prompt_from_templates(
            Some(&prompt_dir),
            &defaults(),
            &[],
            &SkillDiscovery::default(),
            None,
        )
        .unwrap();

        assert!(prompt.contains("USER SYSTEM"));
        assert!(prompt.contains(
            "TOOLS\n- `read`: Read one bounded UTF-8 text file with {path} or up to 8 known files"
        ));
        assert!(prompt.contains("USER SKILLS\n- none"));
        assert!(!prompt.contains("\nSYSTEM\n"));
    }

    #[test]
    fn missing_user_overrides_fall_back_to_bundled_defaults() {
        let temp = TempDir::new().unwrap();
        let prompt = build_system_prompt_from_templates(
            Some(temp.path()),
            &defaults(),
            &[],
            &SkillDiscovery::default(),
            None,
        )
        .unwrap();

        assert!(prompt.contains("SYSTEM"));
        assert!(prompt.contains(
            "TOOLS\n- `read`: Read one bounded UTF-8 text file with {path} or up to 8 known files"
        ));
        assert!(prompt.contains("SKILLS\n- none"));
    }

    #[test]
    fn bundled_tools_prompt_lists_canonical_bash_tool_with_description() {
        let prompt = build_system_prompt_from_templates(
            None,
            &PromptTemplateDefaults::bundled(),
            &[],
            &SkillDiscovery::default(),
            None,
        )
        .unwrap();

        assert!(
            prompt.contains(&format!(
                "- `bash`: {}",
                crate::tools::ToolCapability::Bash.description()
            )),
            "{prompt}"
        );
        assert!(!prompt.contains("bash/shell"), "{prompt}");
    }

    #[test]
    fn skills_list_is_deterministic_and_empty_is_none() {
        let mut skills = SkillDiscovery::default();
        skills.skills.insert("zeta".to_string(), skill("zeta"));
        skills.skills.insert("alpha".to_string(), skill("alpha"));

        assert_eq!(render_skills_list(&SkillDiscovery::default()), "- none");
        assert_eq!(render_skills_list(&skills), "- alpha\n- zeta");
    }

    #[test]
    fn skills_list_omits_disabled_skills_after_filtering() {
        let mut discovered = SkillDiscovery::default();
        discovered
            .skills
            .insert("enabled".to_string(), skill("enabled"));
        discovered
            .skills
            .insert("disabled".to_string(), skill("disabled"));
        let enabled = filter_enabled_skills(
            &discovered,
            &BTreeSet::from(["disabled".to_string(), "unknown".to_string()]),
        );

        let prompt =
            build_system_prompt_from_templates(None, &defaults(), &[], &enabled, None).unwrap();

        assert!(prompt.contains("- enabled"), "{prompt}");
        assert!(!prompt.contains("- disabled"), "{prompt}");
    }

    #[test]
    fn tools_list_contains_canonical_tool_names_and_descriptions() {
        let tools = render_tools_list();
        for capability in crate::tools::MVP_TOOL_CAPABILITIES {
            assert!(
                tools.contains(&format!(
                    "- `{}`: {}",
                    capability.canonical_name(),
                    capability.description()
                )),
                "{tools}"
            );
        }
        assert!(tools.contains("- `read`: Read one bounded UTF-8 text file with {path} or up to 8 known files with {paths:[...]}, up to 2000 lines each. Multi-file output is aggregate-capped at 1 MiB including headers/errors; use ffgrep for discovery/search. Relative paths are resolved under cwd; absolute paths are likely allowed."), "{tools}");
        assert!(tools.contains("- `bash`: Run a non-interactive shell command from cwd using the host shell (bash on Unix, PowerShell on Windows) with conservative cwd-scope preflight, timeout, and bounded stdout/stderr capture."), "{tools}");
        assert!(!tools.contains("bash/shell"), "{tools}");
    }

    #[test]
    fn unknown_variable_is_actionable_error() {
        let fragment = PromptFragment {
            name: "system.md",
            content: "hello {{UNKNOWN}}".to_string(),
        };
        let error = render_fragment(
            &fragment,
            &TemplateValues::from_skills(&SkillDiscovery::default()),
        )
        .unwrap_err()
        .to_string();

        assert!(error.contains("system.md"), "{error}");
        assert!(error.contains("UNKNOWN"), "{error}");
        assert!(error.contains("TOOLS_LIST"), "{error}");
    }

    #[test]
    fn malformed_variable_is_actionable_error() {
        let fragment = PromptFragment {
            name: "tools.md",
            content: "hello {{TOOLS_LIST".to_string(),
        };
        let error = render_fragment(
            &fragment,
            &TemplateValues::from_skills(&SkillDiscovery::default()),
        )
        .unwrap_err()
        .to_string();

        assert!(error.contains("tools.md"), "{error}");
        assert!(error.contains("missing closing"), "{error}");
    }

    #[test]
    fn unreadable_selected_file_is_error() {
        let temp = TempDir::new().unwrap();
        let prompt_dir = temp.path().join("prompts");
        fs::create_dir_all(prompt_dir.join("system.md")).unwrap();

        let error = build_system_prompt_from_templates(
            Some(&prompt_dir),
            &defaults(),
            &[],
            &SkillDiscovery::default(),
            None,
        )
        .unwrap_err()
        .to_string();

        assert!(error.contains("system.md"), "{error}");
        assert!(
            error.contains(&prompt_dir.join("system.md").display().to_string()),
            "{error}"
        );
    }

    #[test]
    fn missing_instructions_are_non_fatal_and_reported() {
        let prompt = build_system_prompt_from_templates(
            None,
            &defaults(),
            &[],
            &SkillDiscovery::default(),
            None,
        )
        .unwrap();

        assert!(prompt.contains("No AGENTS.md instruction files were discovered."));
    }
}
