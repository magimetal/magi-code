use magi_code::{
    ChatMessage, MessageRole, ThinkingLevel, Usage,
    config::{McPaths, Settings, TuiEffectMode, TuiSettings},
    context::{ContextBudget, estimate_messages_tokens, usage_input_tokens},
    sessions::{SessionManager, validate_session_id},
};

#[test]
fn public_api_exposes_runtime_entrypoint_and_kept_data_contracts() {
    let _entrypoint: fn() -> anyhow::Result<()> = magi_code::run_from_env;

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

    let mut tui = TuiSettings::default();
    tui.effects = TuiEffectMode::Reduced;
    let settings = Settings {
        context: Some(ContextBudget::default()),
        tui,
        ..Settings::default()
    };
    assert!(settings.context.unwrap().enabled);
    assert_eq!(settings.tui.effects, TuiEffectMode::Reduced);
    assert_eq!(ThinkingLevel::Low.to_string(), "low");

    let paths = McPaths::from_root(std::path::PathBuf::from("/tmp/magi-code-foundation"));
    let _session_manager = SessionManager::new(paths.sessions);
    assert_eq!(
        validate_session_id("safe-session_1".to_string()).unwrap(),
        "safe-session_1"
    );
}
