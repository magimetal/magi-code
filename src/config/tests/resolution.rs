use super::*;

#[test]
fn config_precedence_cli_over_env_over_files() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"agent":{"model":{"provider":"file-provider","model":"file-model"}}}"#,
    )
    .unwrap();
    write_auth_fixture(&paths.auth_file, r#"{"api_key":"file-key"}"#);

    env.set_var("MC_PROVIDER", "env-provider");
    env.set_var("MC_MODEL", "env-model");
    env.set_var("MC_API_KEY", "env-key");

    let config = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some("cli-provider".to_string()),
            model: Some("cli-model".to_string()),
            api_key: Some("cli-key".to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();

    assert_eq!(config.provider.as_deref(), Some("cli-provider"));
    assert_eq!(config.model.as_deref(), Some("cli-model"));
    assert!(matches!(config.auth, Some(ProviderCredential::ApiKey { key }) if key == "cli-key"));

    env.remove_var("MC_PROVIDER");
    env.remove_var("MC_MODEL");
    env.remove_var("MC_API_KEY");
}

#[test]
fn config_precedence_env_over_files() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"agent":{"model":{"provider":"file-provider","model":"file-model"}}}"#,
    )
    .unwrap();
    write_auth_fixture(&paths.auth_file, r#"{"api_key":"file-key"}"#);

    env.set_var("MC_PROVIDER", "env-provider");
    env.set_var("MC_MODEL", "env-model");
    env.set_var("MC_API_KEY", "env-key");

    let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();
    assert_eq!(config.provider.as_deref(), Some("env-provider"));
    assert_eq!(config.model.as_deref(), Some("env-model"));
    assert!(matches!(config.auth, Some(ProviderCredential::ApiKey { key }) if key == "env-key"));

    env.remove_var("MC_PROVIDER");
    env.remove_var("MC_MODEL");
    env.remove_var("MC_API_KEY");
}

#[test]
fn file_autocomplete_respects_gitignore_defaults_true() {
    let settings: Settings = serde_json::from_str("{}").unwrap();

    assert!(settings.file_autocomplete_respects_gitignore);
}

#[test]
fn file_autocomplete_respects_gitignore_effective_config_preserves_setting() {
    let _env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"interface":{"tui":{"autocomplete":{"respects_gitignore":false}}}}"#,
    )
    .unwrap();

    let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();

    assert!(!config.file_autocomplete_respects_gitignore);
}

#[test]
fn file_autocomplete_respects_gitignore_provider_selection_preserves_setting() {
    let _env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"interface":{"tui":{"autocomplete":{"respects_gitignore":false}}}}"#,
    )
    .unwrap();

    let config = load_effective_provider_selection(&paths, "openai", "gpt-test").unwrap();

    assert!(!config.file_autocomplete_respects_gitignore);
}

#[test]
fn settings_no_color_applies_when_env_is_absent() {
    let _env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(&paths.settings_file, r#"{"interface":{"no_color":true}}"#).unwrap();

    let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();

    assert!(config.no_color);
}

#[test]
fn no_color_env_presence_overrides_settings_false() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(&paths.settings_file, r#"{"interface":{"no_color":false}}"#).unwrap();
    env.set_var("NO_COLOR", "");

    let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();

    assert!(config.no_color);
    env.remove_var("NO_COLOR");
}

#[test]
fn credential_like_settings_fields_are_ignored_for_auth() {
    let _env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
            &paths.settings_file,
            r#"{
            "agent":{"model":{"provider":"openai","model":"file-model"}},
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
}

#[test]
fn mc_home_selects_runtime_root_before_settings_are_read() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let env_root = temp.path().join("env-root");
    fs::create_dir_all(&env_root).unwrap();
    fs::write(env_root.join("settings.json"), r#"{"mc_home":"ignored"}"#).unwrap();
    env.set_var("MC_HOME", &env_root);

    let paths = McPaths::resolve().unwrap();

    assert_eq!(paths.root, env_root);
    assert_eq!(paths.prompts, env_root.join("prompts"));
    env.remove_var("MC_HOME");
}

#[test]
fn mc_home_rejects_empty_relative_and_existing_file_values() {
    let env = isolate_env();
    env.set_var("MC_HOME", "");
    let empty = McPaths::resolve().unwrap_err().to_string();
    assert!(empty.contains("MC_HOME"), "{empty}");
    assert!(empty.contains("empty"), "{empty}");

    env.set_var("MC_HOME", "relative-mc-home");
    let relative = McPaths::resolve().unwrap_err().to_string();
    assert!(relative.contains("MC_HOME"), "{relative}");
    assert!(relative.contains("absolute"), "{relative}");

    let temp = TempDir::new().unwrap();
    let file_path = temp.path().join("not-a-directory");
    fs::write(&file_path, "not dir").unwrap();
    env.set_var("MC_HOME", &file_path);
    let file = McPaths::resolve().unwrap_err().to_string();
    assert!(file.contains("MC_HOME"), "{file}");
    assert!(file.contains("directory"), "{file}");
}

#[test]
fn mc_home_allows_absolute_missing_directory_without_creating_it() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let missing = temp.path().join("missing-mc-home");
    env.set_var("MC_HOME", &missing);

    let paths = McPaths::resolve().unwrap();

    assert_eq!(paths.root, missing);
    assert!(!paths.root.exists());
}

#[test]
fn mc_paths_from_root_includes_prompt_override_directory() {
    let root = PathBuf::from("/tmp/mc-test-root");
    let paths = McPaths::from_root(root.clone());

    assert_eq!(paths.prompts, root.join("prompts"));
    assert_eq!(paths.subagents, root.join("subagents"));
}

#[test]
fn color_resolution_precedence_decouples_unicode_from_no_color() {
    let env = isolate_env();
    let mut settings = Settings {
        no_color: Some(true),
        ..Settings::default()
    };

    assert_eq!(
        resolve_output_style_for_stdout(&settings, Some(ColorChoice::Always), false),
        (true, false)
    );
    assert_eq!(
        resolve_output_style_for_stdout(&settings, Some(ColorChoice::Never), true),
        (false, true)
    );
    assert_eq!(
        resolve_output_style_for_stdout(&settings, Some(ColorChoice::Auto), true),
        (true, true)
    );
    settings.no_color = Some(false);
    env.set_var("NO_COLOR", "1");
    assert_eq!(
        resolve_output_style_for_stdout(&settings, None, true),
        (false, true)
    );
    assert_eq!(
        resolve_output_style_for_stdout(&settings, Some(ColorChoice::Auto), true),
        (true, true)
    );
    env.remove_var("NO_COLOR");
    assert_eq!(
        resolve_output_style_for_stdout(&settings, None, true),
        (true, true)
    );
}
