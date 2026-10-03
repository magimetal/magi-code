use super::*;

#[test]
fn custom_provider_base_url_normalizes_api_root_and_rejects_endpoint_urls() {
    assert_eq!(
        normalize_custom_provider_base_url("https://example.test/v1/").unwrap(),
        "https://example.test/v1"
    );
    assert_eq!(
        normalize_custom_provider_base_url("https://example.test/v4").unwrap(),
        "https://example.test/v4"
    );
    assert_eq!(
        normalize_custom_provider_base_url("https://example.test/v1").unwrap(),
        "https://example.test/v1"
    );
    assert_eq!(
        normalize_custom_provider_base_url("https://api.example.test/api/v2").unwrap(),
        "https://api.example.test/api/v2"
    );
    assert_eq!(
        normalize_custom_provider_base_url("https://example.test").unwrap(),
        "https://example.test"
    );
    assert_eq!(
        normalize_custom_provider_base_url("http://localhost:11434/v1").unwrap(),
        "http://localhost:11434/v1"
    );
    assert!(normalize_custom_provider_base_url("https://example.test/v1/responses").is_err());
    assert!(normalize_custom_provider_base_url("https://example.test/v4/models").is_err());
    assert!(normalize_custom_provider_base_url("https://example.test/api/completions").is_err());
    assert!(
        normalize_custom_provider_base_url("https://example.test/v2/chat/completions").is_err()
    );
    assert_eq!(
        normalize_custom_provider_base_url("http://example.test/v1").unwrap(),
        "http://example.test/v1"
    );
    let userinfo_error =
        normalize_custom_provider_base_url("https://user:password@example.test/v1")
            .unwrap_err()
            .to_string();
    assert!(userinfo_error.contains("userinfo"), "{userinfo_error}");
    assert!(!userinfo_error.contains("password"), "{userinfo_error}");
    assert!(normalize_custom_provider_base_url("https://example.test/v1?api_key=secret").is_err());
}

#[test]
fn persisted_custom_provider_base_url_rejects_userinfo_without_leaking_secret() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
            &paths.settings_file,
            r#"{"providers":{"custom":{"bad":{"label":"Bad","base_url":"https://user:password@example.test/v1","api_key_env_var":"CUSTOM_PROVIDER_API_KEY"}}}}"#,
        )
        .unwrap();
    write_auth_fixture(&paths.auth_file, "{}");

    let error = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some("bad".to_string()),
            model: Some("model".to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap_err()
    .to_string();

    assert!(error.contains("custom provider 'bad'"), "{error}");
    assert!(error.contains("userinfo"), "{error}");
    assert!(!error.contains("password"), "{error}");
}

#[test]
fn custom_provider_id_derives_from_label_and_rejects_reserved() {
    assert_eq!(
        derive_custom_provider_id("Local Llama").unwrap(),
        "local-llama"
    );
    assert_eq!(
        derive_custom_provider_id("  My__Provider!! 1 ").unwrap(),
        "my-provider-1"
    );
    assert!(derive_custom_provider_id("!!!").is_err());
    assert_eq!(derive_custom_provider_id("OpenAI").unwrap(), "openai");
    assert!(derive_custom_provider_id("openai codex").is_err());
    assert!(validate_custom_provider_id("anthropic").is_err());
    assert!(validate_custom_provider_id("claude-code").is_err());
}

#[test]
fn retired_claude_code_selection_fails_before_auth_resolution() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();

    fs::write(
        &paths.settings_file,
        r#"{"agent":{"model":{"provider":"claude-code","model":"claude-persisted"}}}"#,
    )
    .unwrap();
    write_auth_fixture(&paths.auth_file, "{}");
    let persisted_error = EffectiveConfig::load(paths.clone(), CliConfigOverrides::default())
        .unwrap_err()
        .to_string();

    fs::write(&paths.settings_file, "{}").unwrap();
    write_auth_fixture(
        &paths.auth_file,
        r#"{"claude-code":{"type":"oauth","access":"stale-oauth-access"}}"#,
    );
    let cli_error = EffectiveConfig::load(
        paths.clone(),
        CliConfigOverrides {
            provider: Some("claude-code".to_string()),
            model: Some("claude-cli".to_string()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap_err()
    .to_string();

    env.set_var("MC_PROVIDER", "claude-code");
    env.set_var("MC_MODEL", "claude-env");
    let env_error = EffectiveConfig::load(paths.clone(), CliConfigOverrides::default())
        .unwrap_err()
        .to_string();

    let direct_error = load_effective_provider_selection(&paths, "claude-code", "claude-direct")
        .unwrap_err()
        .to_string();

    for (error, model) in [
        (persisted_error, "claude-persisted"),
        (cli_error, "claude-cli"),
        (env_error, "claude-env"),
        (direct_error, "claude-direct"),
    ] {
        assert!(
            error.contains(&format!("stale provider selection 'claude-code/{model}'")),
            "{error}"
        );
        assert!(error.contains(&format!("anthropic/{model}")), "{error}");
        assert!(error.contains("ANTHROPIC_API_KEY"), "{error}");
        assert!(
            error.contains("provider-keyed 'anthropic' API key"),
            "{error}"
        );
        assert!(error.contains("Claude Code OAuth/subscription"), "{error}");
        assert!(!error.contains("stale-oauth-access"), "{error}");
    }
}

#[test]
fn custom_provider_label_rejects_secret_like_values() {
    assert!(
        make_custom_provider_config("sk-secret-looking", "http://localhost:8080/v1", "").is_err()
    );
    assert!(make_custom_provider_config("Local Llama", "http://localhost:8080/v1", "").is_ok());

    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
            &paths.settings_file,
            r#"{"providers":{"custom":{"local":{"label":"sk-secret-looking","base_url":"http://localhost:8080/v1"}}}}"#,
        )
        .unwrap();
    write_auth_fixture(&paths.auth_file, "{}");

    let error = EffectiveConfig::load(paths, CliConfigOverrides::default())
        .unwrap_err()
        .to_string();

    assert!(error.contains("label"), "{error}");
    assert!(!error.contains("sk-secret-looking"), "{error}");
}

#[test]
fn optional_env_var_validation_allows_blank_and_rejects_secret_like_values() {
    assert_eq!(validate_optional_env_var_name("   ").unwrap(), None);
    assert_eq!(
        validate_optional_env_var_name(" LOCAL_PROVIDER_API_KEY ")
            .unwrap()
            .as_deref(),
        Some("LOCAL_PROVIDER_API_KEY")
    );
    assert!(validate_optional_env_var_name("sk-secret-looking").is_err());
    assert!(validate_optional_env_var_name("lowercase").is_err());
}

#[test]
fn custom_provider_settings_reject_invalid_fields_without_leaking_values() {
    let cases = [
        (
            r#""Bad_ID":{"label":"Bad","base_url":"https://provider.test/v1"}"#,
            "custom provider 'Bad_ID'",
            "provider id",
            None,
        ),
        (
            r#""OpenAI":{"label":"Bad","base_url":"https://provider.test/v1"}"#,
            "custom provider 'OpenAI'",
            "provider id",
            None,
        ),
        (
            r#""local":{"label":"Local","base_url":"https://provider.test/v1","api_key_env_var":"sk-secret-looking"}"#,
            "custom provider 'local'",
            "api_key_env_var",
            Some("sk-secret-looking"),
        ),
        (
            r#""local":{"label":"Local","base_url":"https://provider.test/v1","models_dev_provider":"sk-secret-looking"}"#,
            "custom provider 'local'",
            "models_dev_provider",
            Some("sk-secret-looking"),
        ),
        (
            r#""local":{"label":"Local","base_url":"https://provider.test/v1","models_dev_provider":"OpenAI"}"#,
            "custom provider 'local'",
            "models_dev_provider",
            None,
        ),
        (
            r#""local":{"label":"Local","base_url":"https://provider.test/v1/responses"}"#,
            "custom provider 'local'",
            "endpoint URL",
            Some("provider.test"),
        ),
        (
            r#""local":{"label":"Local","base_url":"https://provider.test/v1","extra_models":["sk-secret-looking"]}"#,
            "custom provider 'local'",
            "extra_models",
            Some("sk-secret-looking"),
        ),
    ];
    for (provider, provider_text, field_text, leaked_value) in cases {
        let temp = TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(
            &paths.settings_file,
            format!(r#"{{"providers":{{"custom":{{{provider}}}}}}}"#),
        )
        .unwrap();
        write_auth_fixture(&paths.auth_file, "{}");

        let error = EffectiveConfig::load(paths, CliConfigOverrides::default())
            .unwrap_err()
            .to_string();

        assert!(error.contains(provider_text), "{provider}: {error}");
        assert!(error.contains(field_text), "{provider}: {error}");
        if let Some(leaked_value) = leaked_value {
            assert!(!error.contains(leaked_value), "{provider}: {error}");
        }
    }
}

#[test]
fn custom_provider_optional_auth_serde_compatibility() {
    let env_backed: Settings = serde_json::from_str(
            r#"{"providers":{"custom":{"local":{"label":"Local","base_url":"http://localhost:8080/v1","api_key_env_var":"LOCAL_API_KEY"}}}}"#,
        )
        .unwrap();
    assert_eq!(
        env_backed.custom_providers["local"]
            .api_key_env_var
            .as_deref(),
        Some("LOCAL_API_KEY")
    );
    let no_auth: Settings = serde_json::from_str(
            r#"{"providers":{"custom":{"local":{"label":"Local","base_url":"http://localhost:8080/v1","models_dev_provider":" openrouter ","extra_models":[" glm-5.2 ","glm-5.2"]}}}}"#,
        )
        .unwrap();
    assert_eq!(no_auth.custom_providers["local"].api_key_env_var, None);
    assert_eq!(
        no_auth.custom_providers["local"]
            .models_dev_provider
            .as_deref(),
        Some("openrouter")
    );
    assert_eq!(
        no_auth.custom_providers["local"].extra_models,
        vec!["glm-5.2".to_string(), "glm-5.2".to_string()]
    );
    assert_eq!(
        normalized_extra_models(&no_auth.custom_providers["local"].extra_models).unwrap(),
        vec!["glm-5.2".to_string()]
    );
    assert!(no_auth.custom_providers["local"].use_responses_endpoint);
    let explicit_false: Settings = serde_json::from_str(
            r#"{"providers":{"custom":{"local":{"label":"Local","base_url":"http://localhost:8080/v1","use_responses_endpoint":false}}}}"#,
        )
        .unwrap();
    assert!(!explicit_false.custom_providers["local"].use_responses_endpoint);
    let serialized_false = serde_json::to_string(&explicit_false).unwrap();
    let reloaded: Settings = serde_json::from_str(&serialized_false).unwrap();
    assert!(!reloaded.custom_providers["local"].use_responses_endpoint);
    let explicit_true: Settings = serde_json::from_str(
            r#"{"providers":{"custom":{"local":{"label":"Local","base_url":"http://localhost:8080/v1","use_responses_endpoint":true}}}}"#,
        )
        .unwrap();
    assert!(explicit_true.custom_providers["local"].use_responses_endpoint);
    let serialized_true = serde_json::to_string(&explicit_true).unwrap();
    assert!(serialized_true.contains("use_responses_endpoint"));
    let invalid_endpoint_mode = serde_json::from_str::<Settings>(
            r#"{"providers":{"custom":{"local":{"label":"Local","base_url":"http://localhost:8080/v1","use_responses_endpoint":"true"}}}}"#,
        )
        .unwrap_err()
        .to_string();
    assert!(
        invalid_endpoint_mode.contains("invalid type"),
        "{invalid_endpoint_mode}"
    );
    assert!(
        invalid_endpoint_mode.contains("boolean"),
        "{invalid_endpoint_mode}"
    );
    let whitespace: Settings = serde_json::from_str(
            r#"{"providers":{"custom":{"local":{"label":"Local","base_url":"http://localhost:8080/v1","api_key_env_var":"   "}}}}"#,
        )
        .unwrap();
    assert_eq!(whitespace.custom_providers["local"].api_key_env_var, None);
    let serialized = serde_json::to_string(&no_auth).unwrap();
    assert!(!serialized.contains("api_key_env_var"));
    assert!(serialized.contains("models_dev_provider"));
    assert!(serialized.contains("extra_models"));
    let reloaded: Settings = serde_json::from_str(&serialized).unwrap();
    assert!(reloaded.custom_providers["local"].use_responses_endpoint);
}

#[test]
fn custom_provider_settings_reject_invalid_extra_models() {
    for raw in [
        r#"{"providers":{"custom":{"local":{"label":"Local","base_url":"https://provider.test/v1","extra_models":[" "]}}}}"#,
        r#"{"providers":{"custom":{"local":{"label":"Local","base_url":"https://provider.test/v1","extra_models":["bad model"]}}}}"#,
    ] {
        let error = parse_validated_settings(raw).unwrap_err().to_string();
        assert!(error.contains("extra_models"), "{error}");
        assert!(!error.contains("bad model"), "{error}");
    }
}

#[test]
fn no_auth_custom_provider_resolves_ready_without_global_fallback() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    upsert_custom_provider(
        &paths,
        "local-provider",
        make_custom_provider_config("Local", "http://localhost:8080/v1", "").unwrap(),
    )
    .unwrap();
    env.set_var("OPENAI_API_KEY", "ignored-openai");
    env.set_var("MC_API_KEY", "ignored-mc");
    let config = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some("local-provider".into()),
            model: Some("model-a".into()),
            api_key: Some("ignored-cli".into()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();
    assert!(matches!(config.auth, Some(ProviderCredential::NoAuth)));
    assert!(config.auth_state().is_ready());
}

#[test]
fn custom_provider_serialized_schema_has_no_dead_catalog_path() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let cfg = make_custom_provider_config(
        "Local",
        "https://provider.test/v1/",
        "CUSTOM_PROVIDER_API_KEY",
    )
    .unwrap();
    upsert_custom_provider(&paths, "local-provider", cfg).unwrap();
    let text = fs::read_to_string(&paths.settings_file).unwrap();
    assert!(text.contains("custom"));
    assert!(text.contains("base_url"));
    assert!(text.contains("api_key_env_var"));
    let reloaded: Settings = serde_json::from_str(&text).unwrap();
    assert!(reloaded.custom_providers["local-provider"].use_responses_endpoint);
    assert!(!text.contains("catalog_path"));
}

#[test]
fn custom_provider_update_preserves_unknown_top_level_settings_fields() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"future_setting":{"keep":true},"agent":{"model":{"provider":"openai-codex"}}}"#,
    )
    .unwrap();
    let cfg = make_custom_provider_config(
        "Local",
        "https://provider.test/v1",
        "CUSTOM_PROVIDER_API_KEY",
    )
    .unwrap();
    upsert_custom_provider(&paths, "local-provider", cfg).unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
    assert_eq!(value["future_setting"]["keep"], true);
    assert_eq!(value["agent"]["model"]["provider"], "openai-codex");
    assert_eq!(
        value["providers"]["custom"]["local-provider"]["label"],
        "Local"
    );
}

#[test]
fn custom_provider_auth_reads_named_env_only() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let cfg = make_custom_provider_config(
        "Local",
        "https://provider.test/v1",
        "CUSTOM_PROVIDER_API_KEY",
    )
    .unwrap();
    upsert_custom_provider(&paths, "local-provider", cfg).unwrap();
    env.set_var("OPENAI_API_KEY", "ignored-openai");
    env.set_var("MC_API_KEY", "ignored-mc");
    let config = EffectiveConfig::load(
        paths.clone(),
        CliConfigOverrides {
            provider: Some("local-provider".into()),
            model: Some("model-a".into()),
            api_key: Some("ignored-cli".into()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();
    assert!(config.auth.is_none());
    env.set_var("CUSTOM_PROVIDER_API_KEY", "custom-key");
    let config = EffectiveConfig::load(
        paths,
        CliConfigOverrides {
            provider: Some("local-provider".into()),
            model: Some("model-a".into()),
            api_key: Some("ignored-cli".into()),
            ..CliConfigOverrides::default()
        },
    )
    .unwrap();
    assert!(matches!(config.auth, Some(ProviderCredential::ApiKey { key }) if key == "custom-key"));
}
