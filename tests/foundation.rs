use magi_code::{
    ChatMessage, MessageRole, ThinkingLevel, Usage,
    config::{McPaths, Settings, ToolSettings},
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

    let tools = ToolSettings {
        read: Default::default(),
        view_image: Default::default(),
        hash_edit: Default::default(),
        write: Default::default(),
        grep: Default::default(),
        find: Default::default(),
        list_files: Default::default(),
        repo_map: Default::default(),
        ast_grep: Default::default(),
        bash: Default::default(),
        subagents: Default::default(),
        output_compression: Default::default(),
        disabled: Vec::new(),
    };
    assert!(tools.diagnostics().absolute_paths);
    assert!(tools.references().absolute_paths);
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
    assert_eq!(
        session_manager.open("safe-session").unwrap().id(),
        "safe-session"
    );
}
