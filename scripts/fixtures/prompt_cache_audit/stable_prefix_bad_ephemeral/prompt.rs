fn build_system_prompt_from_templates(
    prompt_dir: Option<&Path>,
    defaults: &PromptTemplateDefaults<'_>,
    instructions: &[InstructionFile],
    skills: &SkillDiscovery,
    subagents_section: Option<&str>,
) -> anyhow::Result<String> {
    let _now = SystemTime::now();
    let system = render_fragment(&load_fragment(prompt_dir, SYSTEM_FRAGMENT, defaults.system)?, &TemplateValues::from_skills(skills))?;
    Ok(join_prompt_sections([system]))
}
