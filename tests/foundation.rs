use magi_code::{
    ChatMessage, MessageRole, ThinkingLevel, Usage,
    commands::{BuiltInCommand, CommandRegistry},
    config::{
        CliConfigOverrides, InstructionsSettings, McPaths, SelectedModelSettings, Settings,
        SkillsSettings, ToolSettings, TuiEffectMode, TuiSettings,
    },
    context::{ContextBudget, estimate_messages_tokens, usage_input_tokens},
    instructions::{
        InstructionSourceKind, discover_agents, discover_agents_with_additional_markdown,
    },
    sessions::{SessionManager, validate_session_id},
    skills::{SkillRoots, discover_skills},
};

#[test]
fn context_public_api_exposes_message_and_usage_types() {
    let messages = vec![ChatMessage::user("hello")];
    assert_eq!(estimate_messages_tokens(&messages), 6);
    assert_eq!(messages[0].role, MessageRole::User);
    assert_eq!(
        usage_input_tokens(&Usage {
            input: 7,
            ..Usage::default()
        }),
        7
    );
}

#[test]
fn documented_public_modules_remain_importable_for_compatibility() {
    let registry = CommandRegistry::mvp();
    assert_eq!(
        registry.get("/login").map(|command| &command.kind),
        Some(&magi_code::commands::CommandKind::BuiltIn(
            BuiltInCommand::Login
        ))
    );

    let mut tui = TuiSettings::default();
    tui.effects = TuiEffectMode::Reduced;
    let mut selected_model = SelectedModelSettings::default();
    selected_model.thinking_level = Some(ThinkingLevel::Low);
    let settings = Settings {
        context: Some(ContextBudget::default()),
        selected_model,
        tui,
        ..Settings::default()
    };
    assert!(settings.context.unwrap().enabled);
    assert_eq!(
        settings.selected_model.thinking_level,
        Some(ThinkingLevel::Low)
    );
    assert_eq!(settings.tui.effects, TuiEffectMode::Reduced);
    let tool_settings = ToolSettings::default();
    assert!(tool_settings.read.absolute_paths);
    assert_eq!(settings.tools, tool_settings);
    let _instructions_settings = InstructionsSettings::default();
    let _skills_settings = SkillsSettings::default();

    let paths = McPaths::from_root(std::path::PathBuf::from("/tmp/magi-code-foundation"));
    let _overrides = CliConfigOverrides::default();
    let _session_manager = SessionManager::new(paths.sessions.clone());
    assert_eq!(
        validate_session_id("safe-session_1".to_string()).unwrap(),
        "safe-session_1"
    );

    let instructions = discover_agents(&paths.user_agents, &paths.root).unwrap();
    assert!(instructions.is_empty());
    let configured =
        discover_agents_with_additional_markdown(&paths.user_agents, &paths.root, &[]).unwrap();
    assert!(configured.is_empty());
    let _kind = InstructionSourceKind::Configured;

    let discovery = discover_skills(&SkillRoots {
        mc_skills: paths.skills,
        repo_skills: paths.root.join(".agents/skills"),
        legacy_agents_skills: paths.root.join("legacy-skills"),
        additional_paths: Vec::new(),
    });
    assert!(discovery.skills.is_empty());
}
