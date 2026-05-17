use chrono::{TimeZone, Utc};
use magi_code::{
    commands::{BuiltInCommand, CommandKind, CommandRegistry},
    config::{CliConfigOverrides, EffectiveConfig, McPaths, ProviderCredential},
    context::{estimate_messages_tokens, usage_input_tokens},
    instructions::{discover_agents, InstructionSourceKind},
    sessions::{SessionEvent, SessionManager},
    skills::{discover_skills, SkillRoots},
    ChatMessage, Usage,
};
use serde_json::json;
use std::{env, fs, sync::Mutex};
use tempfile::TempDir;

static ENV_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn context_public_api_exposes_message_and_usage_types() {
    let messages = vec![ChatMessage::user("hello")];
    assert_eq!(estimate_messages_tokens(&messages), 6);
    assert_eq!(
        usage_input_tokens(&Usage {
            input: 7,
            ..Usage::default()
        }),
        7
    );
}

#[test]
fn config_precedence_cli_over_env_over_files() {
    let _lock = ENV_LOCK.lock().unwrap();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"provider":"file-provider","model":"file-model"}"#,
    )
    .unwrap();
    fs::write(&paths.auth_file, r#"{"api_key":"file-key"}"#).unwrap();

    env::set_var("MC_PROVIDER", "env-provider");
    env::set_var("MC_MODEL", "env-model");
    env::set_var("MC_API_KEY", "env-key");

    let config = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some("cli-provider".to_string()),
            model: Some("cli-model".to_string()),
            api_key: Some("cli-key".to_string()),
        },
    )
    .unwrap();

    assert_eq!(config.provider.as_deref(), Some("cli-provider"));
    assert_eq!(config.model.as_deref(), Some("cli-model"));
    assert_eq!(config.api_key.as_deref(), Some("cli-key"));

    env::remove_var("MC_PROVIDER");
    env::remove_var("MC_MODEL");
    env::remove_var("MC_API_KEY");
}

#[test]
fn config_precedence_env_over_files() {
    let _lock = ENV_LOCK.lock().unwrap();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"provider":"file-provider","model":"file-model"}"#,
    )
    .unwrap();
    fs::write(&paths.auth_file, r#"{"api_key":"file-key"}"#).unwrap();

    env::set_var("MC_PROVIDER", "env-provider");
    env::set_var("MC_MODEL", "env-model");
    env::set_var("MC_API_KEY", "env-key");

    let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();
    assert_eq!(config.provider.as_deref(), Some("env-provider"));
    assert_eq!(config.model.as_deref(), Some("env-model"));
    assert_eq!(config.api_key.as_deref(), Some("env-key"));

    env::remove_var("MC_PROVIDER");
    env::remove_var("MC_MODEL");
    env::remove_var("MC_API_KEY");
}

#[test]
fn settings_no_color_applies_when_env_is_absent() {
    let _lock = ENV_LOCK.lock().unwrap();
    env::remove_var("NO_COLOR");
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(&paths.settings_file, r#"{"no_color":true}"#).unwrap();

    let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();

    assert!(config.no_color);
}

#[test]
fn no_color_env_presence_overrides_settings_false() {
    let _lock = ENV_LOCK.lock().unwrap();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(&paths.settings_file, r#"{"no_color":false}"#).unwrap();
    env::set_var("NO_COLOR", "");

    let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();

    assert!(config.no_color);
    env::remove_var("NO_COLOR");
}

#[test]
fn credential_like_settings_fields_are_ignored_for_auth() {
    let _lock = ENV_LOCK.lock().unwrap();
    for key in ["MC_API_KEY", "OPENAI_API_KEY"] {
        env::remove_var(key);
    }
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{
            "provider":"openai",
            "model":"file-model",
            "api_key":"settings-should-not-win",
            "openai_api_key":"settings-should-not-win",
            "access":"settings-should-not-win",
            "refresh":"settings-should-not-win",
            "accountId":"settings-should-not-win",
            "openai":{"type":"api_key","key":"settings-should-not-win"},
            "openai-codex":{"type":"oauth","access":"settings-should-not-win","accountId":"settings-should-not-win"}
        }"#,
    )
    .unwrap();

    let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();

    assert_eq!(config.provider.as_deref(), Some("openai"));
    assert!(config.auth.is_none());
    assert!(config.api_key.is_none());
}

#[test]
fn mc_home_selects_runtime_root_before_settings_are_read() {
    let _lock = ENV_LOCK.lock().unwrap();
    let temp = TempDir::new().unwrap();
    let env_root = temp.path().join("env-root");
    fs::create_dir_all(&env_root).unwrap();
    fs::write(env_root.join("settings.json"), r#"{"mc_home":"ignored"}"#).unwrap();
    env::set_var("MC_HOME", &env_root);

    let paths = McPaths::resolve().unwrap();

    assert_eq!(paths.root, env_root);
    env::remove_var("MC_HOME");
}

#[test]
fn openai_api_key_env_precedes_provider_keyed_and_legacy_auth() {
    let _lock = ENV_LOCK.lock().unwrap();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.auth_file,
        r#"{"api_key":"legacy-key","openai":{"type":"api_key","key":"provider-key"}}"#,
    )
    .unwrap();
    env::set_var("OPENAI_API_KEY", "env-openai-key");

    let config = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some("openai".to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();

    assert_eq!(config.api_key.as_deref(), Some("env-openai-key"));
    assert_eq!(
        config.auth,
        Some(ProviderCredential::ApiKey {
            key: "env-openai-key".to_string()
        })
    );
    env::remove_var("OPENAI_API_KEY");
}

#[test]
fn legacy_flat_api_key_is_openai_compatibility_only() {
    let _lock = ENV_LOCK.lock().unwrap();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(&paths.auth_file, r#"{"api_key":"legacy-key"}"#).unwrap();

    let openai = EffectiveConfig::load(
        paths.clone(),
        CliConfigOverrides {
            provider: Some("openai".to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();
    let codex = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some("openai-codex".to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();

    assert_eq!(openai.api_key.as_deref(), Some("legacy-key"));
    assert!(codex.auth.is_none());
}

#[test]
fn openai_codex_resolves_oauth_and_ignores_openai_api_key_env() {
    let _lock = ENV_LOCK.lock().unwrap();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.auth_file,
        r#"{"openai-codex":{"type":"oauth","access":"codex-access","refresh":"refresh","expires":123,"accountId":"acct"}}"#,
    )
    .unwrap();
    env::set_var("OPENAI_API_KEY", "must-not-use");

    let config = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some("openai-codex".to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();

    assert_eq!(
        config.auth,
        Some(ProviderCredential::OAuth {
            access: "codex-access".to_string(),
            account_id: Some("acct".to_string())
        })
    );
    assert!(config.api_key.is_none());
    env::remove_var("OPENAI_API_KEY");
}

#[test]
fn agents_discovery_loads_only_user_and_explicit_project_root() {
    let temp = TempDir::new().unwrap();
    let mc = temp.path().join("mc");
    let repo = temp.path().join("repo");
    let nested = repo.join("a/b");
    fs::create_dir_all(&mc).unwrap();
    fs::create_dir_all(&nested).unwrap();
    fs::write(mc.join("AGENTS.md"), "user").unwrap();
    fs::write(repo.join("AGENTS.md"), "repo agents").unwrap();
    fs::write(repo.join("CLAUDE.md"), "repo claude").unwrap();
    fs::write(repo.join("a").join("AGENTS.md"), "nested agents").unwrap();

    let files = discover_agents(&mc.join("AGENTS.md"), &repo).unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].kind, InstructionSourceKind::User);
    assert_eq!(files[0].content, "user");
    assert_eq!(files[1].kind, InstructionSourceKind::Repository);
    assert_eq!(files[1].content, "repo agents");
    assert!(!files.iter().any(|file| file.content == "repo claude"));
    assert!(!files.iter().any(|file| file.content == "nested agents"));
}

#[test]
fn skill_discovery_parses_frontmatter_and_skips_malformed() {
    let temp = TempDir::new().unwrap();
    let mc_skills = temp.path().join("mc/skills");
    let repo_skills = temp.path().join("repo/.agents/skills");
    let legacy_skills = temp.path().join("legacy/skills");
    fs::create_dir_all(mc_skills.join("review")).unwrap();
    fs::create_dir_all(repo_skills.join("plan")).unwrap();
    fs::create_dir_all(legacy_skills.join("bad")).unwrap();
    fs::write(
        mc_skills.join("review/SKILL.md"),
        "---\ndescription: Review code\n---\n# Review\n",
    )
    .unwrap();
    fs::write(repo_skills.join("plan/SKILL.md"), "# Plan\n").unwrap();
    fs::write(legacy_skills.join("bad/SKILL.md"), "---\nbad-line\n").unwrap();

    let discovery = discover_skills(&SkillRoots {
        mc_skills,
        repo_skills,
        legacy_agents_skills: legacy_skills,
    });

    assert!(discovery.skills.contains_key("review"));
    assert!(discovery.skills.contains_key("plan"));
    assert_eq!(
        discovery.skills["review"].frontmatter["description"],
        "Review code"
    );
    assert_eq!(discovery.diagnostics.len(), 1);
}

#[test]
fn skill_collision_prefers_repo_then_mc_then_legacy() {
    let temp = TempDir::new().unwrap();
    let mc_skills = temp.path().join("mc/skills");
    let repo_skills = temp.path().join("repo/.agents/skills");
    let legacy_skills = temp.path().join("legacy/skills");
    for root in [&mc_skills, &repo_skills, &legacy_skills] {
        fs::create_dir_all(root.join("same")).unwrap();
    }
    fs::write(legacy_skills.join("same/SKILL.md"), "legacy").unwrap();
    fs::write(mc_skills.join("same/SKILL.md"), "mc").unwrap();
    fs::write(repo_skills.join("same/SKILL.md"), "repo").unwrap();

    let discovery = discover_skills(&SkillRoots {
        mc_skills,
        repo_skills: repo_skills.clone(),
        legacy_agents_skills: legacy_skills,
    });

    assert_eq!(discovery.skills["same"].body, "repo");
    assert_eq!(
        discovery.skills["same"].path,
        repo_skills.join("same/SKILL.md")
    );
}

#[test]
fn session_jsonl_append_and_read_round_trip() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let event = SessionEvent::new(
        "user_input",
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"text":"hello"}),
    );
    session.append(&event).unwrap();

    let events = session.read_events().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_type, "user_input");
    assert_eq!(events[0].payload["text"], "hello");
}

#[test]
fn session_open_rejects_unsafe_ids_before_joining_paths() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    for id in [
        "",
        "..",
        "../escape",
        "nested/id",
        "nested\\id",
        "/absolute",
        "bad.jsonl",
    ] {
        assert!(manager.open(id).is_err(), "accepted unsafe id {id:?}");
    }
    assert!(manager.open("safe_ID-123").is_ok());
}

#[test]
fn session_append_rejects_mismatched_or_unsafe_event_ids() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("safe").unwrap();
    let mismatched = SessionEvent::new(
        "user_input",
        "other".to_string(),
        temp.path().to_path_buf(),
        json!({"text":"hello"}),
    );
    assert!(session.append(&mismatched).is_err());

    let unsafe_event = SessionEvent::new(
        "user_input",
        "../escape".to_string(),
        temp.path().to_path_buf(),
        json!({"text":"hello"}),
    );
    assert!(session.append(&unsafe_event).is_err());
}

#[test]
fn continue_uses_most_recent_session_by_latest_event_timestamp() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    fs::create_dir_all(temp.path().join("sessions")).unwrap();

    let z_old = manager.open("zzzz").unwrap();
    let a_new = manager.open("aaaa").unwrap();

    let mut old_event = SessionEvent::new(
        "diagnostic",
        z_old.id().to_string(),
        temp.path().to_path_buf(),
        json!({}),
    );
    old_event.timestamp = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap();
    z_old.append(&old_event).unwrap();

    let mut new_event = SessionEvent::new(
        "diagnostic",
        a_new.id().to_string(),
        temp.path().to_path_buf(),
        json!({}),
    );
    new_event.timestamp = Utc.with_ymd_and_hms(2024, 1, 2, 0, 0, 0).unwrap();
    a_new.append(&new_event).unwrap();

    let sessions = manager.list().unwrap();
    assert_eq!(sessions.last().unwrap().id(), "aaaa");
    assert_eq!(manager.most_recent().unwrap().unwrap().id(), "aaaa");
}

#[test]
fn slash_command_registry_contains_mvp_and_skill_commands() {
    let temp = TempDir::new().unwrap();
    let mc_skills = temp.path().join("mc/skills");
    fs::create_dir_all(mc_skills.join("review")).unwrap();
    fs::write(mc_skills.join("review/SKILL.md"), "# Review\n").unwrap();
    let discovery = discover_skills(&SkillRoots {
        mc_skills,
        repo_skills: temp.path().join("missing-repo"),
        legacy_agents_skills: temp.path().join("missing-legacy"),
    });
    let registry = CommandRegistry::mvp(&discovery.skills);

    for (command, kind) in [
        ("/model", BuiltInCommand::Model),
        ("/login", BuiltInCommand::Login),
        ("/logout", BuiltInCommand::Logout),
        ("/session", BuiltInCommand::Session),
        ("/new", BuiltInCommand::New),
        ("/compact", BuiltInCommand::Compact),
        ("/resume", BuiltInCommand::Resume),
        ("/quit", BuiltInCommand::Quit),
    ] {
        assert_eq!(
            registry.get(command).map(|command| &command.kind),
            Some(&CommandKind::BuiltIn(kind)),
            "missing or mistyped {command}"
        );
    }
    let skill_command = registry.get("/skill:review").unwrap();
    assert_eq!(
        skill_command.kind,
        CommandKind::Skill {
            skill_name: "review".to_string()
        }
    );
}
