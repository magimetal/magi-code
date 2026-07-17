use magi_code::{
    ChatMessage, MessageRole, ThinkingLevel, Usage,
    config::{McPaths, Settings},
    context::{ContextBudget, estimate_messages_tokens, usage_input_tokens},
    sessions::{SessionManager, latest_session_title, validate_session_id},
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

    let settings = Settings {
        context: Some(ContextBudget::default()),
        ..Settings::default()
    };
    assert!(settings.context.unwrap().enabled);
    assert_eq!(ThinkingLevel::Low.to_string(), "low");

    let paths = McPaths::from_root(std::path::PathBuf::from("/tmp/magi-code-foundation"));
    let session_manager = SessionManager::new(paths.sessions);
    assert_eq!(
        validate_session_id("safe-session_1".to_string()).unwrap(),
        "safe-session_1"
    );
    assert_eq!(
        latest_session_title(&session_manager.open("safe-session").unwrap()).unwrap(),
        None
    );
}

#[test]
fn supported_session_api_inventory_is_explicit() {
    let manager = SessionManager::new(std::path::PathBuf::from("/tmp/magi-code-foundation"));
    let session = manager.open("safe-session").unwrap();
    assert_eq!(session.id(), "safe-session");
}
