use crate::{
    config::{McPaths, read_settings},
    instructions::discover_agents_with_additional_markdown,
    providers::{PromptDumpProviderTarget, provider_prompt_dump},
    skills::{SkillRoots, discover_skills, filter_enabled_skills},
};
use anyhow::Context;
use std::{io::Write, path::Path};

pub(super) fn run_dump_prompt<W: Write>(
    writer: &mut W,
    paths: McPaths,
    cwd: &Path,
    target: PromptDumpProviderTarget,
) -> anyhow::Result<()> {
    let settings = read_settings(&paths)?;
    let instructions = discover_agents_with_additional_markdown(
        &paths.user_agents,
        cwd,
        &settings.instructions.additional_markdown_paths,
    )?;
    let mut skill_roots = SkillRoots::from_paths(&paths.root, cwd);
    skill_roots.additional_paths = settings.skills.additional_paths.clone();
    let discovered_skills = discover_skills(&skill_roots);
    let disabled_skills = crate::config::disabled_skill_names_from_settings(&settings);
    let skills = filter_enabled_skills(&discovered_skills, &disabled_skills);
    let subagent_profile_discovery =
        crate::subagents::profiles::discover_subagent_profiles(&paths.subagents);
    let agent = crate::agent::runner::new_parent_agent_with_subagent_profiles(
        crate::providers::DEFAULT_CODEX_MODEL,
        Some(&paths.prompts),
        &instructions,
        &skills,
        &subagent_profile_discovery,
    )?;
    let dump = provider_prompt_dump(target, agent.system_prompt().to_string())?;
    serde_json::to_writer_pretty(&mut *writer, &dump).context("failed to serialize prompt dump")?;
    writer.write_all(b"\n")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use tempfile::TempDir;

    #[test]
    fn dump_prompt_outputs_only_system_prompt_and_tools_fields() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let mut output = Vec::new();

        run_dump_prompt(
            &mut output,
            paths,
            temp.path(),
            PromptDumpProviderTarget::Anthropic,
        )
        .unwrap();

        let value: Value = serde_json::from_slice(&output).unwrap();
        let object = value.as_object().unwrap();
        assert_eq!(object.len(), 2);
        assert!(
            object
                .get("system_prompt")
                .unwrap()
                .as_str()
                .unwrap()
                .contains("You are")
        );
        assert!(object.get("tools").unwrap().as_array().unwrap().len() > 1);
    }

    #[cfg(unix)]
    #[test]
    fn dump_prompt_succeeds_with_insecure_invalid_auth_file() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;

        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(&paths.auth_file, "not json").unwrap();
        let mut permissions = fs::metadata(&paths.auth_file).unwrap().permissions();
        permissions.set_mode(0o644);
        fs::set_permissions(&paths.auth_file, permissions).unwrap();
        let mut output = Vec::new();

        run_dump_prompt(
            &mut output,
            paths,
            temp.path(),
            PromptDumpProviderTarget::Anthropic,
        )
        .unwrap();

        let value: Value = serde_json::from_slice(&output).unwrap();
        assert!(value.get("system_prompt").unwrap().as_str().is_some());
        assert!(value.get("tools").unwrap().as_array().unwrap().len() > 1);
    }

    #[test]
    fn dump_prompt_does_not_create_runtime_dirs_or_session_files() {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        let mut output = Vec::new();

        run_dump_prompt(
            &mut output,
            paths.clone(),
            temp.path(),
            PromptDumpProviderTarget::OpenAi,
        )
        .unwrap();

        assert!(!paths.sessions.exists());
        assert!(!paths.settings_file.exists());
        assert!(!paths.auth_file.exists());
    }
}
