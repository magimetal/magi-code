use magi_code::{
    ChatMessage, MessageRole, ThinkingLevel,
    config::{McPaths, Settings, ToolSettings},
    context::ContextBudget,
    sessions::{SessionManager, latest_session_title, validate_session_id},
};

#[test]
fn public_api_exposes_runtime_entrypoint_and_kept_data_contracts() {
    let _entrypoint: fn() -> anyhow::Result<()> = magi_code::run_from_env;

    let messages = [ChatMessage::user("hello")];
    assert_eq!(messages[0].role, MessageRole::User);

    let settings = Settings {
        context: Some(ContextBudget::default()),
        ..Settings::default()
    };
    assert!(settings.context.unwrap().enabled);

    let _tools = ToolSettings {
        read: Default::default(),
        view_image: Default::default(),
        hash_edit: Default::default(),
        write: Default::default(),
        grep: Default::default(),
        find: Default::default(),
        list_files: Default::default(),
        ast_grep: Default::default(),
        bash: Default::default(),
        subagents: Default::default(),
        magi_control: Default::default(),
        code_mode: Default::default(),
        disabled: Vec::new(),
    };
    assert_eq!(ThinkingLevel::Low.to_string(), "low");

    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let paths = McPaths::from_root_and_project_dir(root.join("mc"), root.join("project"));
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
