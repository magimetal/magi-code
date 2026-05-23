use magi_code::{
    commands::{BuiltInCommand, CommandRegistry},
    config::{CliConfigOverrides, McPaths, Settings},
    context::{estimate_messages_tokens, usage_input_tokens, ContextBudget},
    instructions::{discover_agents, InstructionSourceKind},
    sessions::{validate_session_id, SessionManager},
    skills::{discover_skills, SkillRoots},
    ChatMessage, MessageRole, ThinkingLevel, Usage,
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

    let settings = Settings {
        context: Some(ContextBudget::default()),
        thinking_level: Some(ThinkingLevel::Low),
        ..Settings::default()
    };
    assert!(settings.context.unwrap().enabled);
    assert_eq!(settings.thinking_level, Some(ThinkingLevel::Low));

    let paths = McPaths::from_root(std::path::PathBuf::from("/tmp/magi-code-foundation"));
    let _overrides = CliConfigOverrides::default();
    let _session_manager = SessionManager::new(paths.sessions.clone());
    assert_eq!(
        validate_session_id("safe-session_1".to_string()).unwrap(),
        "safe-session_1"
    );

    let instructions = discover_agents(&paths.user_agents, &paths.root).unwrap();
    assert!(instructions.is_empty());
    let _kind = InstructionSourceKind::Repository;

    let discovery = discover_skills(&SkillRoots {
        mc_skills: paths.skills,
        repo_skills: paths.root.join(".agents/skills"),
        legacy_agents_skills: paths.root.join("legacy-skills"),
    });
    assert!(discovery.skills.is_empty());
}
