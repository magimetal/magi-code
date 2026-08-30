use super::*;

#[test]
fn settings_lock_timeout_does_not_invoke_operation() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let settings_lock = settings_file_lock(&paths.settings_file).unwrap();
    let _guard = settings_lock.lock().unwrap();
    let mut invoked = false;

    let error = with_settings_file_lock(&paths.settings_file, Instant::now(), || {
        invoked = true;
        fs::write(&paths.settings_file, b"unexpected")?;
        Ok(())
    })
    .expect_err("held settings lock should time out");

    assert!(
        error
            .to_string()
            .contains("timed out waiting for settings lock")
    );
    assert!(!invoked);
    assert!(!paths.settings_file.exists());
}

#[test]
fn write_file_if_changed_skips_identical_content() {
    let temp = tempfile::TempDir::new().unwrap();
    let path = temp.path().join("schema.json");

    assert!(write_file_if_changed(&path, b"one").unwrap());
    assert!(!write_file_if_changed(&path, b"one").unwrap());
    assert!(write_file_if_changed(&path, b"two").unwrap());
    assert_eq!(fs::read(&path).unwrap(), b"two");
}

#[test]
fn settings_schema_generation_writes_state_schema_with_core_properties() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.state).unwrap();

    ensure_settings_schema_files(&paths).unwrap();

    let schema_text = fs::read_to_string(paths.state.join("settings.schema.json")).unwrap();
    let schema: serde_json::Value = serde_json::from_str(&schema_text).unwrap();
    let schema_text = schema.to_string();
    for key in [
        "selected_model",
        "tools",
        "hooks",
        "custom_providers",
        "mcp_servers",
        "context",
        "tui",
        "skills",
        "subagents",
        "models",
        "instructions",
        "openai_codex",
        "anthropic_cache_ttl",
        "lsp",
        "ttsr",
    ] {
        assert!(schema_text.contains(key), "schema missing {key}");
    }
    assert_eq!(
        schema
            .pointer("/$defs/CompactionSettings/properties/auto/$ref")
            .and_then(serde_json::Value::as_str),
        Some("#/$defs/AutoCompactionSettings")
    );
    for field in ["enabled", "threshold_percent", "threshold_tokens"] {
        let pointer = format!("/$defs/AutoCompactionSettings/properties/{field}");
        assert!(
            schema.pointer(&pointer).is_some(),
            "schema missing {pointer}"
        );
    }
    assert_eq!(
        read_settings_value(&paths)["$schema"],
        SETTINGS_SCHEMA_RELATIVE_REF
    );
    assert_eq!(read_settings(&paths).unwrap(), Settings::default());
}

#[test]
fn checked_in_settings_schema_matches_generated_settings_schema() {
    let schema_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("state")
        .join("settings.schema.json");
    let checked_in: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(schema_path).unwrap()).unwrap();
    let generated = serde_json::to_value(schemars::schema_for!(Settings)).unwrap();

    assert_eq!(checked_in, generated);
}

#[test]
fn fast_mode_helpers_use_global_scope_and_preserve_unknown_fields() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("repo"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::create_dir_all(paths.project_settings_file.parent().unwrap()).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"future_setting":{"keep":true},"fast":{"future_field":{"keep":true},"enabled":false},"openai_codex":{"future_field":{"keep":true}}}"#,
    )
    .unwrap();
    fs::write(&paths.project_settings_file, r#"{"fast":{"enabled":true}}"#).unwrap();

    assert!(!fast_mode_enabled(&paths).unwrap());
    assert!(!read_settings(&paths).unwrap().fast.enabled);
    assert!(set_fast_mode(&paths, true).unwrap());
    assert!(fast_mode_enabled(&paths).unwrap());

    let global: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
    assert_eq!(global["future_setting"]["keep"], true);
    assert_eq!(global["fast"]["future_field"]["keep"], true);
    assert_eq!(global["fast"]["enabled"], true);
    assert!(global["openai_codex"].get("fast_mode").is_none());
    assert_eq!(global["openai_codex"]["future_field"]["keep"], true);

    fs::write(
        &paths.project_settings_file,
        r#"{"fast":{"enabled":false}}"#,
    )
    .unwrap();
    assert!(read_settings(&paths).unwrap().fast.enabled);
}

#[test]
fn project_scope_mutation_removes_global_only_fast_and_preserves_project_settings() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("project"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::create_dir_all(paths.project_settings_file.parent().unwrap()).unwrap();
    fs::write(
        &paths.project_settings_file,
        r#"{"future_setting":{"keep":true},"fast":{"enabled":true}}"#,
    )
    .unwrap();

    set_tool_disabled(&paths, SettingsScope::Project, "bash", true).unwrap();

    let project: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&paths.project_settings_file).unwrap()).unwrap();
    assert!(project.get("fast").is_none());
    assert_eq!(project["future_setting"]["keep"], true);
    assert_eq!(project["tools"]["disabled"], json!(["bash"]));
}

#[test]
fn fast_mode_false_update_does_not_restore_stale_known_value() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"fast":{"enabled":true,"future":{"keep":true}}}"#,
    )
    .unwrap();

    assert!(fast_mode_enabled(&paths).unwrap());
    assert!(!set_fast_mode(&paths, false).unwrap());
    let persisted = read_settings_value(&paths);
    assert!(persisted["fast"].get("enabled").is_none());
    assert_eq!(persisted["fast"]["future"]["keep"], true);
    assert!(!read_settings(&paths).unwrap().fast.enabled);

    assert!(set_fast_mode(&paths, true).unwrap());
    assert!(!toggle_fast_mode(&paths).unwrap());
    let reloaded = read_settings(&paths).unwrap();
    assert!(!reloaded.fast.enabled);
    let persisted = read_settings_value(&paths);
    assert_eq!(persisted["fast"]["future"]["keep"], true);
}

#[test]
fn settings_schema_setup_inserts_schema_for_valid_settings_and_preserves_values() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::create_dir_all(&paths.state).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"selected_model":{"provider":"openai-codex","model":"gpt-5.5"},"future_setting":{"keep":true}}"#,
    )
    .unwrap();

    ensure_settings_schema_files(&paths).unwrap();

    let value = read_settings_value(&paths);
    assert_eq!(value["$schema"], SETTINGS_SCHEMA_RELATIVE_REF);
    assert_eq!(value["selected_model"]["provider"], "openai-codex");
    assert_eq!(value["selected_model"]["model"], "gpt-5.5");
    assert_eq!(value["future_setting"]["keep"], true);
}

#[test]
fn startup_schema_maintenance_creates_and_reuses_missing_settings() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::create_dir_all(&paths.state).unwrap();

    let (_, settings, appearance, sessions) =
        load_startup_config_with_settings(paths.clone(), CliConfigOverrides::default()).unwrap();

    assert_eq!(settings, Settings::default());
    assert_eq!(appearance, AppearanceSettings::default());
    assert_eq!(sessions, SessionSettings::default());
    assert_eq!(
        read_settings_value(&paths)["$schema"],
        SETTINGS_SCHEMA_RELATIVE_REF
    );
}

#[test]
fn startup_schema_maintenance_preserves_invalid_settings_error_and_contents() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::create_dir_all(&paths.state).unwrap();
    let original = r#"{"selected_model":{"thinking_level":"maximum"}}"#;
    fs::write(&paths.settings_file, original).unwrap();

    assert!(
        load_startup_config_with_settings(paths.clone(), CliConfigOverrides::default()).is_err()
    );
    assert_eq!(fs::read_to_string(&paths.settings_file).unwrap(), original);
}

#[test]
fn startup_schema_maintenance_reuses_loaded_global_settings() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::create_dir_all(&paths.state).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"selected_model":{"provider":"openai-codex","model":"gpt-5.5"},"sessions":{"retention_days":17}}"#,
    )
    .unwrap();

    let (config, settings, _, sessions) =
        load_startup_config_with_settings(paths.clone(), CliConfigOverrides::default()).unwrap();

    assert_eq!(config.provider.as_deref(), Some("openai-codex"));
    assert_eq!(settings.selected_model.model.as_deref(), Some("gpt-5.5"));
    assert_eq!(sessions.retention_days, 17);
    assert_eq!(
        read_settings_value(&paths)["$schema"],
        SETTINGS_SCHEMA_RELATIVE_REF
    );
}

#[test]
fn startup_loaded_global_settings_still_apply_project_merge_rules() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("repo"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::create_dir_all(&paths.state).unwrap();
    fs::create_dir_all(paths.project_settings_file.parent().unwrap()).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"fast":{"enabled":true},"tools":{"disabled":["bash"]}}"#,
    )
    .unwrap();
    fs::write(
        &paths.project_settings_file,
        r#"{"selected_model":{"provider":"anthropic","model":"claude-test"},"fast":{"enabled":false}}"#,
    )
    .unwrap();

    let (config, settings, _, _) =
        load_startup_config_with_settings(paths, CliConfigOverrides::default()).unwrap();

    assert_eq!(config.provider.as_deref(), Some("anthropic"));
    assert_eq!(config.model.as_deref(), Some("claude-test"));
    assert!(settings.fast.enabled);
    assert_eq!(settings.tools.disabled, vec!["bash"]);
}

#[test]
fn settings_schema_setup_preserves_existing_custom_schema() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::create_dir_all(&paths.state).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"$schema":"https://example.test/custom.schema.json","selected_model":{"provider":"openai-codex"}}"#,
    )
    .unwrap();

    ensure_settings_schema_files(&paths).unwrap();

    assert_eq!(
        read_settings_value(&paths)["$schema"],
        "https://example.test/custom.schema.json"
    );
}

#[test]
fn settings_schema_setup_leaves_invalid_settings_unchanged() {
    for original in [
        "not json",
        "[]",
        r#"{"selected_model":{"thinking_level":"maximum"}}"#,
        r#"{"custom_providers":{"bad":{"label":"Bad","base_url":"https://provider.test/v1/models"}}}"#,
    ] {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::create_dir_all(&paths.state).unwrap();
        fs::write(&paths.settings_file, original).unwrap();

        ensure_settings_schema_files(&paths).unwrap();

        assert_eq!(fs::read_to_string(&paths.settings_file).unwrap(), original);
    }
}

#[test]
fn settings_write_paths_emit_or_preserve_schema_metadata() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    write_settings(
        &paths,
        &Settings {
            selected_model: SelectedModelSettings {
                provider: Some("openai-codex".to_string()),
                ..SelectedModelSettings::default()
            },
            ..Settings::default()
        },
    )
    .unwrap();
    let value = read_settings_value(&paths);
    assert_eq!(value["$schema"], SETTINGS_SCHEMA_RELATIVE_REF);
    assert_eq!(value["selected_model"]["provider"], "openai-codex");

    fs::write(
        &paths.settings_file,
        json!({
            "$schema": "https://example.test/custom.schema.json",
            "future_setting": true,
            "selected_model": {"provider":"old-provider"}
        })
        .to_string(),
    )
    .unwrap();
    set_selected_model(&paths, "new-provider", "new-model").unwrap();
    let value = read_settings_value(&paths);
    assert_eq!(value["$schema"], "https://example.test/custom.schema.json");
    assert_eq!(value["future_setting"], true);
    assert_eq!(value["selected_model"]["provider"], "new-provider");
    assert_eq!(value["selected_model"]["model"], "new-model");
}

#[test]
fn openai_responses_settings_round_trip_and_omit_default() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let configured = Settings {
        openai_responses: OpenAiResponsesSettings {
            text_verbosity: Some(TextVerbosity::Medium),
        },
        ..Settings::default()
    };

    write_settings(&paths, &configured).unwrap();

    let persisted = read_settings_value(&paths);
    assert_eq!(persisted["openai_responses"]["text_verbosity"], "medium");
    assert_eq!(
        read_settings(&paths)
            .unwrap()
            .openai_responses
            .text_verbosity,
        Some(TextVerbosity::Medium)
    );

    write_settings(&paths, &Settings::default()).unwrap();

    let persisted = read_settings_value(&paths);
    assert!(persisted.get("openai_responses").is_none());
    assert_eq!(
        read_settings(&paths).unwrap().openai_responses,
        OpenAiResponsesSettings::default()
    );
}

#[test]
fn settings_update_preserves_unknown_openai_responses_fields() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"openai_responses":{"future_field":{"keep":true}}}"#,
    )
    .unwrap();

    set_selected_model(&paths, "provider", "model").unwrap();

    let persisted = read_settings_value(&paths);
    assert_eq!(persisted["openai_responses"]["future_field"]["keep"], true);
    assert!(
        persisted["openai_responses"]
            .get("text_verbosity")
            .is_none()
    );
    assert_eq!(
        read_settings(&paths).unwrap().openai_responses,
        OpenAiResponsesSettings::default()
    );
}

#[test]
fn settings_update_round_trips_top_level_scalar_context_fields() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(&paths.settings_file, r#"{"future_setting":true}"#).unwrap();

    update_settings_preserving_unknown_top_level_fields(&paths, |settings| {
        settings.no_color = Some(true);
        settings.file_autocomplete_respects_gitignore = false;
        settings.context = serde_json::from_value(json!({"max_tokens": 128000})).unwrap();
    })
    .unwrap();

    let value = read_settings_value(&paths);
    assert_eq!(value["future_setting"], true);
    assert_eq!(value["no_color"], true);
    assert_eq!(value["file_autocomplete_respects_gitignore"], false);
    assert_eq!(value["context"]["max_tokens"], 128000);

    update_settings_preserving_unknown_top_level_fields(&paths, |settings| {
        settings.no_color = None;
        settings.file_autocomplete_respects_gitignore = true;
        settings.context = None;
    })
    .unwrap();

    let value = read_settings_value(&paths);
    assert!(value.get("no_color").is_none());
    assert!(value.get("file_autocomplete_respects_gitignore").is_none());
    assert_eq!(value["context"], serde_json::Value::Null);
}

#[test]
fn settings_update_rejects_invalid_custom_provider_mutation_without_write() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"future_setting":true,"custom_providers":{"local":{"label":"Local","base_url":"http://localhost:8080/v1"}}}"#,
    )
    .unwrap();
    let before = fs::read_to_string(&paths.settings_file).unwrap();

    let error = update_settings_preserving_unknown_top_level_fields(&paths, |settings| {
        settings.custom_providers.get_mut("local").unwrap().base_url =
            "https://user:password@example.test/v1".to_string();
    })
    .unwrap_err()
    .to_string();

    assert!(error.contains("custom provider 'local'"), "{error}");
    assert!(error.contains("userinfo"), "{error}");
    assert!(!error.contains("password"), "{error}");
    assert_eq!(fs::read_to_string(&paths.settings_file).unwrap(), before);
}

#[test]
fn write_settings_rejects_invalid_custom_provider_settings() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let settings = Settings {
        custom_providers: BTreeMap::from([(
            "local".to_string(),
            CustomProviderConfig {
                label: "Local".to_string(),
                base_url: "https://user:password@example.test/v1".to_string(),
                fast_mode: None,
                api_key_env_var: None,
                models_dev_provider: None,
                use_responses_endpoint: false,
                supports_text_verbosity: false,
                reasoning_protocol: crate::config::CustomReasoningProtocol::default(),
                extra_models: Vec::new(),
            },
        )]),
        ..Settings::default()
    };

    let error = write_settings(&paths, &settings).unwrap_err().to_string();

    assert!(error.contains("custom provider 'local'"), "{error}");
    assert!(error.contains("userinfo"), "{error}");
    assert!(!error.contains("password"), "{error}");
    assert!(!paths.settings_file.exists());
}

#[test]
fn upsert_custom_provider_rejects_invalid_config_without_write() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    write_settings(&paths, &Settings::default()).unwrap();
    let before = fs::read_to_string(&paths.settings_file).unwrap();

    let error = upsert_custom_provider(
        &paths,
        "local",
        CustomProviderConfig {
            label: "Local".to_string(),
            base_url: "https://user:password@example.test/v1".to_string(),
            fast_mode: None,
            api_key_env_var: None,
            models_dev_provider: None,
            use_responses_endpoint: false,
            supports_text_verbosity: false,
            reasoning_protocol: crate::config::CustomReasoningProtocol::default(),
            extra_models: Vec::new(),
        },
    )
    .unwrap_err()
    .to_string();

    assert!(error.contains("custom provider 'local'"), "{error}");
    assert!(error.contains("userinfo"), "{error}");
    assert!(!error.contains("password"), "{error}");
    assert_eq!(fs::read_to_string(&paths.settings_file).unwrap(), before);
}

#[test]
fn settings_read_defaults_only_when_file_is_missing() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    assert_eq!(read_settings(&paths).unwrap(), Settings::default());
    fs::create_dir_all(&paths.root).unwrap();
    fs::create_dir(&paths.settings_file).unwrap();

    let error = read_settings(&paths).unwrap_err().to_string();

    assert!(error.contains("failed to read"), "{error}");
}

fn paths_with_local_settings(temp: &tempfile::TempDir) -> (McPaths, PathBuf) {
    let local_settings = temp.path().join("project/.magi-code/settings.json");
    fs::create_dir_all(local_settings.parent().unwrap()).unwrap();
    fs::write(&local_settings, "{}").unwrap();
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("project"));
    fs::create_dir_all(&paths.root).unwrap();
    (paths, local_settings)
}

#[test]
fn write_settings_writes_global_only_when_local_settings_exists() {
    let temp = tempfile::TempDir::new().unwrap();
    let (paths, local_settings) = paths_with_local_settings(&temp);
    fs::write(&local_settings, r#"{"no_color":false}"#).unwrap();
    let local_before = fs::read_to_string(&local_settings).unwrap();

    write_settings(
        &paths,
        &Settings {
            no_color: Some(true),
            ..Settings::default()
        },
    )
    .unwrap();

    assert_eq!(fs::read_to_string(&local_settings).unwrap(), local_before);
    assert_eq!(read_settings_value(&paths)["no_color"], true);
}

#[test]
fn concurrent_settings_updates_preserve_independent_fields() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let left = paths.clone();
    let right = paths.clone();
    let left = std::thread::spawn(move || {
        update_settings_preserving_unknown_top_level_fields(&left, |settings| {
            settings.selected_model.provider = Some("provider-a".to_string());
        })
        .unwrap();
    });
    let right = std::thread::spawn(move || {
        update_settings_preserving_unknown_top_level_fields(&right, |settings| {
            settings.session_titles = SessionTitleSettings {
                enabled: true,
                provider: Some("title-provider".to_string()),
                model: Some("title-model".to_string()),
            };
        })
        .unwrap();
    });
    left.join().unwrap();
    right.join().unwrap();

    let settings = read_settings(&paths).unwrap();
    assert_eq!(
        settings.selected_model.provider.as_deref(),
        Some("provider-a")
    );
    assert!(settings.session_titles.enabled);
    assert_eq!(
        settings.session_titles.provider.as_deref(),
        Some("title-provider")
    );
    assert_eq!(
        settings.session_titles.model.as_deref(),
        Some("title-model")
    );
}
