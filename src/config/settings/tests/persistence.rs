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
fn settings_mutation_rejects_non_object_source_without_replacement() {
    for original in ["[]", "null", "\"text\""] {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = McPaths::from_root(temp.path().join("mc"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::write(&paths.settings_file, original).unwrap();

        let error = update_settings_json(&paths, SettingsScope::Global, |raw| {
            raw["changed"] = json!(true);
            Ok(())
        })
        .unwrap_err()
        .to_string();

        assert!(error.contains("settings must be a JSON object"), "{error}");
        assert_eq!(fs::read_to_string(&paths.settings_file).unwrap(), original);
        assert!(!pre_v2_backup_path(&paths.settings_file).exists());
    }
}

#[test]
fn settings_updates_report_write_decisions_for_global_and_project_files() {
    let temp = tempfile::TempDir::new().unwrap();
    let mut paths = McPaths::from_root(temp.path().join("mc"));
    paths.project_settings_file = temp.path().join("project/.magi-code/settings.json");
    fs::create_dir_all(paths.project_settings_file.parent().unwrap()).unwrap();

    assert!(
        update_settings_json(&paths, SettingsScope::Global, |raw| {
            raw["future"] = json!(true);
            Ok(())
        })
        .unwrap()
    );
    assert!(
        !update_settings_json(&paths, SettingsScope::Global, |raw| {
            raw["future"] = json!(true);
            Ok(())
        })
        .unwrap()
    );

    assert!(
        update_settings_json(&paths, SettingsScope::Project, |raw| {
            raw["future"] = json!(true);
            Ok(())
        })
        .unwrap()
    );
    assert!(
        !update_settings_json(&paths, SettingsScope::Project, |raw| {
            raw["future"] = json!(true);
            Ok(())
        })
        .unwrap()
    );
}

#[test]
fn settings_schema_generation_writes_state_schema_with_core_properties() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("project"));
    fs::create_dir_all(&paths.state).unwrap();

    ensure_settings_schema_files(&paths).unwrap();

    let schema_text = fs::read_to_string(paths.state.join("settings.schema.json")).unwrap();
    let schema: serde_json::Value = serde_json::from_str(&schema_text).unwrap();
    for key in [
        "agent",
        "providers",
        "capabilities",
        "knowledge",
        "automation",
        "sessions",
        "interface",
        "schema_version",
    ] {
        assert!(
            schema["properties"].get(key).is_some(),
            "schema missing {key}"
        );
    }
    assert_eq!(
        schema
            .pointer("/$defs/CompactionSettings/properties/auto/$ref")
            .and_then(serde_json::Value::as_str),
        Some("#/$defs/AutoCompactionSettings")
    );
    for field in [
        "enabled",
        "threshold_percent",
        "threshold_tokens",
        "max_compactions_per_run",
    ] {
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
fn panel_layout_is_global_and_preserves_concurrent_edits_and_unknown_fields() {
    let temp = tempfile::tempdir().unwrap();
    let (paths, local) = paths_with_local_settings(&temp);
    let project = r#"{"interface":{"tui":{"panel_layout":{"open":["summary"],"pinned":true},"subagent_card_rows":12}}}"#;
    fs::write(&local, project).unwrap();
    assert_eq!(
        read_settings(&paths).unwrap().tui.panel_layout,
        PanelLayoutSettings::default()
    );
    fs::write(&paths.settings_file, r#"{"future":{"keep":true},"interface":{"tui":{"panel_layout":{"future":{"keep":true}},"future":42}}}"#).unwrap();
    load_settings_editor(&paths, SettingsScope::Global).unwrap();
    let layout = PanelLayoutSettings {
        open: vec![HeaderPanel::SessionFiles, HeaderPanel::ActivityTree],
        pinned: true,
        opened_by_pin: true,
        ..Default::default()
    };
    set_panel_layout(&paths, &layout).unwrap();
    save_settings_editor(
        &paths,
        SettingsScope::Global,
        &[("agent.summarizer.auto_start", json!(true))],
    )
    .unwrap();
    let settings = read_settings(&paths).unwrap();
    assert_eq!(settings.tui.panel_layout.open, layout.open);
    assert!(settings.tui.panel_layout.pinned);
    assert!(settings.tui.panel_layout.opened_by_pin);
    assert_eq!(settings.tui.subagent_card_rows(), 12);
    assert_eq!(
        serde_json::from_value::<Settings>(serde_json::to_value(&settings).unwrap()).unwrap(),
        settings
    );
    let raw = read_settings_value(&paths);
    assert_eq!(raw["future"]["keep"], true);
    assert_eq!(raw["interface"]["tui"]["future"], 42);
    assert_eq!(
        raw["interface"]["tui"]["panel_layout"]["future"]["keep"],
        true
    );
    assert_eq!(fs::read_to_string(&local).unwrap(), project);
    set_panel_layout(&paths, &PanelLayoutSettings::default()).unwrap();
    let settings = read_settings(&paths).unwrap();
    assert!(settings.tui.panel_layout.open.is_empty());
    assert!(!settings.tui.panel_layout.pinned);
    assert!(!settings.tui.panel_layout.opened_by_pin);
    assert_eq!(settings.tui.panel_layout.extra["future"]["keep"], true);
    assert!(settings.summarizer.auto_start);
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
        r#"{"future_setting":{"keep":true},"agent":{"fast":{"future_field":{"keep":true},"enabled":false}},"providers":{"openai_codex":{"future_field":{"keep":true}}}}"#,
    )
    .unwrap();
    fs::write(
        &paths.project_settings_file,
        r#"{"agent":{"fast":{"enabled":true}}}"#,
    )
    .unwrap();

    assert!(!fast_mode_enabled(&paths).unwrap());
    assert!(!read_settings(&paths).unwrap().fast.enabled);
    assert!(set_fast_mode(&paths, true).unwrap());
    assert!(fast_mode_enabled(&paths).unwrap());

    let global: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
    assert_eq!(global["future_setting"]["keep"], true);
    assert_eq!(global["agent"]["fast"]["future_field"]["keep"], true);
    assert_eq!(global["agent"]["fast"]["enabled"], true);
    assert!(
        global["providers"]["openai_codex"]
            .get("fast_mode")
            .is_none()
    );
    assert_eq!(
        global["providers"]["openai_codex"]["future_field"]["keep"],
        true
    );

    fs::write(
        &paths.project_settings_file,
        r#"{"agent":{"fast":{"enabled":false}}}"#,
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
        r#"{"future_setting":{"keep":true},"agent":{"fast":{"enabled":true}}}"#,
    )
    .unwrap();

    set_tool_disabled(&paths, SettingsScope::Project, "bash", true).unwrap();

    let project: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&paths.project_settings_file).unwrap()).unwrap();
    assert!(project.pointer("/agent/fast").is_none());
    assert_eq!(project["future_setting"]["keep"], true);
    assert_eq!(
        project["capabilities"]["tools"]["disabled"],
        json!(["bash"])
    );
}

#[test]
fn fast_mode_false_update_does_not_restore_stale_known_value() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"agent":{"fast":{"enabled":true,"future":{"keep":true}}}}"#,
    )
    .unwrap();

    assert!(fast_mode_enabled(&paths).unwrap());
    assert!(!set_fast_mode(&paths, false).unwrap());
    let persisted = read_settings_value(&paths);
    assert!(persisted["agent"]["fast"].get("enabled").is_none());
    assert_eq!(persisted["agent"]["fast"]["future"]["keep"], true);
    assert!(!read_settings(&paths).unwrap().fast.enabled);

    assert!(set_fast_mode(&paths, true).unwrap());
    assert!(!toggle_fast_mode(&paths).unwrap());
    let reloaded = read_settings(&paths).unwrap();
    assert!(!reloaded.fast.enabled);
    let persisted = read_settings_value(&paths);
    assert_eq!(persisted["agent"]["fast"]["future"]["keep"], true);
}

#[test]
fn unrelated_mutations_preserve_nested_unknowns_in_both_scopes() {
    let temp = tempfile::TempDir::new().unwrap();
    let (paths, project_settings) = paths_with_local_settings(&temp);
    let raw = r#"{
        "agent": {"compaction": {"auto": {"future": {"keep": "compaction"}}}},
        "providers": {
            "openai_codex": {"future": {"keep": "codex"}},
            "custom": {"local": {
                "label": "Local",
                "base_url": "http://127.0.0.1:8080/v1",
                "future": {"keep": "custom"}
            }}
        },
        "capabilities": {
            "tools": {"bash": {"future": {"keep": "tool"}}},
            "mcp": {"docs": {
                "type": "stdio",
                "command": "docs-mcp",
                "future": {"keep": "mcp"}
            }}
        },
        "automation": {"hooks": {"future": {"keep": "hook"}}}
    }"#;
    fs::write(&paths.settings_file, raw).unwrap();
    fs::write(&project_settings, raw).unwrap();

    set_fast_mode(&paths, true).unwrap();
    set_tool_disabled(&paths, SettingsScope::Project, "bash", true).unwrap();

    for (value, scope) in [
        (read_settings_value(&paths), "global"),
        (
            serde_json::from_str::<serde_json::Value>(
                &fs::read_to_string(&project_settings).unwrap(),
            )
            .unwrap(),
            "project",
        ),
    ] {
        assert_eq!(
            value["agent"]["compaction"]["auto"]["future"]["keep"], "compaction",
            "{scope}"
        );
        assert_eq!(
            value["providers"]["openai_codex"]["future"]["keep"], "codex",
            "{scope}"
        );
        assert_eq!(
            value["providers"]["custom"]["local"]["future"]["keep"], "custom",
            "{scope}"
        );
        assert_eq!(
            value["capabilities"]["tools"]["bash"]["future"]["keep"], "tool",
            "{scope}"
        );
        assert_eq!(
            value["capabilities"]["mcp"]["docs"]["future"]["keep"], "mcp",
            "{scope}"
        );
        assert_eq!(
            value["automation"]["hooks"]["future"]["keep"], "hook",
            "{scope}"
        );
    }
}

#[test]
fn settings_schema_setup_preserves_existing_settings_without_adding_metadata() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::create_dir_all(&paths.state).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"future_setting":{"keep":true},"agent":{"model":{"provider":"openai-codex","model":"gpt-5.5"}}}"#,
    )
    .unwrap();

    ensure_settings_schema_files(&paths).unwrap();

    let value = read_settings_value(&paths);
    assert!(value.get("$schema").is_none());
    assert_eq!(value["agent"]["model"]["provider"], "openai-codex");
    assert_eq!(value["agent"]["model"]["model"], "gpt-5.5");
    assert_eq!(value["future_setting"]["keep"], true);
}

#[test]
fn startup_schema_maintenance_creates_and_reuses_missing_settings() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("project"));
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
    let original = r#"{"agent":{"model":{"thinking_level":"maximum"}}}"#;
    fs::write(&paths.settings_file, original).unwrap();

    assert!(
        load_startup_config_with_settings(paths.clone(), CliConfigOverrides::default()).is_err()
    );
    assert_eq!(fs::read_to_string(&paths.settings_file).unwrap(), original);
}

#[test]
fn startup_rejects_oversized_global_and_project_settings() {
    for scope in [SettingsScope::Global, SettingsScope::Project] {
        let temp = tempfile::TempDir::new().unwrap();
        let paths =
            McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("repo"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::create_dir_all(&paths.state).unwrap();
        fs::create_dir_all(paths.project_settings_file.parent().unwrap()).unwrap();
        fs::write(&paths.settings_file, "{}").unwrap();
        let target = match scope {
            SettingsScope::Global => &paths.settings_file,
            SettingsScope::Project => &paths.project_settings_file,
        };
        fs::write(target, vec![b' '; MAX_SETTINGS_FILE_BYTES + 1]).unwrap();

        let error = load_startup_config_with_settings(paths.clone(), CliConfigOverrides::default())
            .unwrap_err()
            .to_string();

        assert!(
            error.contains("settings file exceeded"),
            "{scope:?}: {error}"
        );
        assert!(error.contains(&target.display().to_string()), "{error}");
    }
}

#[test]
fn updates_reject_oversized_global_and_project_settings_without_mutation() {
    for scope in [SettingsScope::Global, SettingsScope::Project] {
        let temp = tempfile::TempDir::new().unwrap();
        let paths =
            McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("repo"));
        fs::create_dir_all(&paths.root).unwrap();
        fs::create_dir_all(paths.project_settings_file.parent().unwrap()).unwrap();
        let target = match scope {
            SettingsScope::Global => &paths.settings_file,
            SettingsScope::Project => &paths.project_settings_file,
        };
        let original = vec![b' '; MAX_SETTINGS_FILE_BYTES + 1];
        fs::write(target, &original).unwrap();
        let mut mutation_called = false;

        let error = update_settings_json(&paths, scope, |_| {
            mutation_called = true;
            Ok(())
        })
        .unwrap_err()
        .to_string();

        assert!(
            error.contains("settings file exceeded"),
            "{scope:?}: {error}"
        );
        assert!(!mutation_called);
        assert_eq!(fs::read(target).unwrap(), original);
    }
}

#[test]
fn startup_schema_maintenance_reuses_loaded_global_settings() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::create_dir_all(&paths.state).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"sessions":{"retention_days":17},"agent":{"model":{"provider":"openai-codex","model":"gpt-5.5"}}}"#,
    )
    .unwrap();

    let (config, settings, _, sessions) =
        load_startup_config_with_settings(paths.clone(), CliConfigOverrides::default()).unwrap();

    assert_eq!(config.provider.as_deref(), Some("openai-codex"));
    assert_eq!(settings.selected_model.model.as_deref(), Some("gpt-5.5"));
    assert_eq!(sessions.retention_days, 17);
    assert!(read_settings_value(&paths).get("$schema").is_none());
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
        r#"{"agent":{"fast":{"enabled":true}},"capabilities":{"tools":{"disabled":["bash"]}}}"#,
    )
    .unwrap();
    fs::write(
        &paths.project_settings_file,
        r#"{"agent":{"model":{"provider":"anthropic","model":"claude-test"},"fast":{"enabled":false}}}"#,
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
        r#"{"$schema":"https://example.test/custom.schema.json","agent":{"model":{"provider":"openai-codex"}}}"#,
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
        r#"{"agent":{"model":{"thinking_level":"maximum"}}}"#,
        r#"{"providers":{"custom":{"bad":{"label":"Bad","base_url":"https://provider.test/v1/models"}}}}"#,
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
    assert_eq!(value["agent"]["model"]["provider"], "openai-codex");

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
    assert_eq!(value["agent"]["model"]["provider"], "new-provider");
    assert_eq!(value["agent"]["model"]["model"], "new-model");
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
    assert_eq!(
        persisted["providers"]["openai_responses"]["text_verbosity"],
        "medium"
    );
    assert_eq!(
        read_settings(&paths)
            .unwrap()
            .openai_responses
            .text_verbosity,
        Some(TextVerbosity::Medium)
    );

    write_settings(&paths, &Settings::default()).unwrap();

    let persisted = read_settings_value(&paths);
    assert!(persisted["providers"].get("openai_responses").is_none());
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
        r#"{"providers":{"openai_responses":{"future_field":{"keep":true}}}}"#,
    )
    .unwrap();

    set_selected_model(&paths, "provider", "model").unwrap();

    let persisted = read_settings_value(&paths);
    assert_eq!(
        persisted["providers"]["openai_responses"]["future_field"]["keep"],
        true
    );
    assert!(
        persisted["providers"]["openai_responses"]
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
    assert_eq!(value["interface"]["no_color"], true);
    assert_eq!(
        value["interface"]["tui"]["autocomplete"]["respects_gitignore"],
        false
    );
    assert_eq!(value["agent"]["context"]["max_tokens"], 128000);

    update_settings_preserving_unknown_top_level_fields(&paths, |settings| {
        settings.no_color = None;
        settings.file_autocomplete_respects_gitignore = true;
        settings.context = None;
    })
    .unwrap();

    let value = read_settings_value(&paths);
    assert!(value.get("no_color").is_none());
    assert!(value.get("file_autocomplete_respects_gitignore").is_none());
    assert_eq!(value["agent"]["context"], serde_json::Value::Null);
}

#[test]
fn settings_update_rejects_invalid_custom_provider_mutation_without_write() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"future_setting":true,"providers":{"custom":{"local":{"label":"Local","base_url":"http://localhost:8080/v1"}}}}"#,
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
                request_headers: BTreeMap::new(),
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
            request_headers: BTreeMap::new(),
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
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("project"));
    assert_eq!(read_settings(&paths).unwrap(), Settings::default());
    fs::create_dir_all(&paths.root).unwrap();
    fs::create_dir(&paths.settings_file).unwrap();

    let error = read_settings(&paths).unwrap_err().to_string();

    assert!(error.contains("failed to read"), "{error}");
}

#[test]
fn startup_does_not_create_an_absent_exact_cwd_project_settings_file() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("project"));
    let project_settings = paths.project_settings_file.clone();
    assert!(!project_settings.exists());

    load_startup_config_with_settings(paths, CliConfigOverrides::default()).unwrap();

    assert!(!project_settings.exists());
}

#[test]
fn startup_leaves_invalid_or_unsupported_project_settings_unchanged() {
    for original in [
        "not json",
        "[]",
        r#"{"agent":{"model":{"thinking_level":"maximum"}}}"#,
        r#"{"schema_version":99,"provider":"legacy-provider"}"#,
    ] {
        let temp = tempfile::TempDir::new().unwrap();
        let (paths, project_settings) = paths_with_local_settings(&temp);
        fs::write(&project_settings, original).unwrap();

        assert!(
            load_startup_config_with_settings(paths, CliConfigOverrides::default()).is_err(),
            "invalid project settings unexpectedly loaded: {original}"
        );
        assert_eq!(fs::read_to_string(&project_settings).unwrap(), original);
    }
}

#[test]
fn startup_rejects_bad_global_settings_without_rewriting_global_or_project() {
    for (global, project) in [
        (
            r#"{"schema_version":99,"provider":"global-provider"}"#,
            r#"{"agent":{"model":{"provider":"project-provider"}}}"#,
        ),
        (
            r#"{"agent":null}"#,
            r#"{"agent":{"model":{"model":"project-model"}}}"#,
        ),
    ] {
        let temp = tempfile::TempDir::new().unwrap();
        let (paths, project_settings) = paths_with_local_settings(&temp);
        fs::write(&paths.settings_file, global).unwrap();
        fs::write(&project_settings, project).unwrap();

        assert!(
            load_startup_config_with_settings(paths.clone(), CliConfigOverrides::default())
                .is_err()
        );
        assert_eq!(fs::read_to_string(&paths.settings_file).unwrap(), global);
        assert_eq!(fs::read_to_string(&project_settings).unwrap(), project);
    }
}

#[test]
fn startup_ignores_project_fast_and_appearance_without_rewriting_them() {
    let temp = tempfile::TempDir::new().unwrap();
    let (paths, project_settings) = paths_with_local_settings(&temp);
    fs::write(
        &paths.settings_file,
        r#"{"agent":{"fast":{"enabled":true}},"interface":{"appearance":{"theme":"global-theme","reduced_motion":true}}}"#,
    )
    .unwrap();
    fs::write(
        &project_settings,
        r#"{"agent":{"fast":{"enabled":false}},"interface":{"appearance":{"theme":"project-theme","reduced_motion":false},"no_color":true}}"#,
    )
    .unwrap();

    let (_, settings, appearance, _) =
        load_startup_config_with_settings(paths.clone(), CliConfigOverrides::default()).unwrap();

    assert!(settings.fast.enabled);
    assert_eq!(appearance.theme, "global-theme");
    assert!(appearance.reduced_motion);
    assert_eq!(settings.no_color, Some(true));

    let global = read_settings_value(&paths);
    assert_eq!(global["agent"]["fast"]["enabled"], true);
    assert_eq!(global["interface"]["appearance"]["theme"], "global-theme");
    let project: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&project_settings).unwrap()).unwrap();
    assert_eq!(project["agent"]["fast"]["enabled"], false);
    assert_eq!(project["interface"]["appearance"]["theme"], "project-theme");
    assert_eq!(project["interface"]["no_color"], true);
}

#[test]
fn write_settings_writes_global_only_when_local_settings_exists() {
    let temp = tempfile::TempDir::new().unwrap();
    let (paths, local_settings) = paths_with_local_settings(&temp);
    fs::write(&local_settings, r#"{"interface":{"no_color":false}}"#).unwrap();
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
    assert_eq!(read_settings_value(&paths)["interface"]["no_color"], true);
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

fn pre_v2_backup_path(path: &Path) -> PathBuf {
    let file_name = path.file_name().unwrap().to_string_lossy();
    path.with_file_name(format!("{file_name}.pre-v2.bak"))
}

#[test]
fn concurrent_disabled_list_mutations_preserve_every_change() {
    for scope in [SettingsScope::Global, SettingsScope::Project] {
        for kind in [
            SettingsListKind::Skills,
            SettingsListKind::Tools,
            SettingsListKind::Subagents,
            SettingsListKind::Models,
        ] {
            let temp = tempfile::TempDir::new().unwrap();
            let (paths, _) = paths_with_local_settings(&temp);
            let barrier = std::sync::Barrier::new(8);
            std::thread::scope(|threads| {
                let handles: Vec<_> = (0..8)
                    .map(|index| {
                        let paths = &paths;
                        let barrier = &barrier;
                        threads.spawn(move || {
                            barrier.wait();
                            let name = format!("entry-{index}");
                            match kind {
                                SettingsListKind::Skills => {
                                    set_skill_disabled_for_scope(paths, scope, &name, true)
                                }
                                SettingsListKind::Tools => {
                                    set_tool_disabled(paths, scope, &name, true)
                                }
                                SettingsListKind::Subagents => {
                                    set_subagent_profile_disabled(paths, scope, &name, true)
                                }
                                SettingsListKind::Models => {
                                    set_model_disabled_for_scope(paths, scope, &name, true)
                                }
                            }
                            .unwrap();
                        })
                    })
                    .collect();
                for handle in handles {
                    handle.join().unwrap();
                }
            });
            let names = disabled_names_for_modal_scope(&paths, scope, kind).unwrap();
            assert_eq!(
                names,
                (0..8).map(|index| format!("entry-{index}")).collect(),
                "{scope:?} {kind:?}"
            );
        }
    }
}

#[test]
fn empty_project_disabled_lists_override_inheritance_and_preserve_unknown_fields() {
    for (kind, pointer) in [
        (SettingsListKind::Skills, "/knowledge/skills"),
        (SettingsListKind::Tools, "/capabilities/tools"),
        (SettingsListKind::Subagents, "/agent/subagents"),
        (SettingsListKind::Models, "/providers/catalog"),
    ] {
        let temp = tempfile::TempDir::new().unwrap();
        let (paths, local) = paths_with_local_settings(&temp);
        let set_disabled = |scope, name: &str, disabled| match kind {
            SettingsListKind::Skills => set_skill_disabled_for_scope(&paths, scope, name, disabled),
            SettingsListKind::Tools => set_tool_disabled(&paths, scope, name, disabled),
            SettingsListKind::Subagents => {
                set_subagent_profile_disabled(&paths, scope, name, disabled)
            }
            SettingsListKind::Models => set_model_disabled_for_scope(&paths, scope, name, disabled),
        };
        set_disabled(SettingsScope::Global, "inherited", true).unwrap();
        let mut raw = json!({});
        let segments: Vec<_> = pointer.trim_start_matches('/').split('/').collect();
        super::super::json::set_path(&mut raw, &segments, json!({"future": {"keep": true}}))
            .unwrap();
        fs::write(&local, serde_json::to_vec(&raw).unwrap()).unwrap();
        assert!(
            set_disabled(SettingsScope::Project, "inherited", false)
                .unwrap()
                .is_empty()
        );
        // A no-op enable must also retain the explicit empty override.
        set_disabled(SettingsScope::Project, "absent", false).unwrap();
        set_disabled(SettingsScope::Global, "later-global", true).unwrap();
        let local_raw: serde_json::Value =
            serde_json::from_slice(&fs::read(&local).unwrap()).unwrap();
        assert_eq!(
            local_raw.pointer(&format!("{pointer}/disabled")),
            Some(&json!([]))
        );
        assert_eq!(
            local_raw.pointer(&format!("{pointer}/future")),
            Some(&json!({"keep": true}))
        );
        assert!(
            disabled_names_for_modal_scope(&paths, SettingsScope::Project, kind)
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn startup_preserves_global_and_project_bytes_and_creates_no_backups() {
    let temp = tempfile::TempDir::new().unwrap();
    let (paths, project_path) = paths_with_local_settings(&temp);
    let global = b"{\n  \"schema_version\": 2, \"agent\": {\"model\": {\"provider\": \"openai-codex\"}}, \"future\": null\n}\n";
    let project = b"{\"schema_version\":2, \"agent\": {\"model\": {\"model\": \"gpt-5.5\"}}, \"future\": true}\n";
    fs::write(&paths.settings_file, global).unwrap();
    fs::write(&project_path, project).unwrap();
    for _ in 0..2 {
        let (_, settings, _, _) =
            load_startup_config_with_settings(paths.clone(), CliConfigOverrides::default())
                .unwrap();
        assert_eq!(
            settings.selected_model.provider.as_deref(),
            Some("openai-codex")
        );
        assert_eq!(settings.selected_model.model.as_deref(), Some("gpt-5.5"));
        assert_eq!(fs::read(&paths.settings_file).unwrap(), global);
        assert_eq!(fs::read(&project_path).unwrap(), project);
    }
    for path in [&paths.settings_file, &project_path] {
        assert!(!pre_v2_backup_path(path).exists());
        assert!(!path.with_extension("json.bak").exists());
    }
}

#[test]
fn settings_mutations_do_not_create_or_touch_backups() {
    let temp = tempfile::TempDir::new().unwrap();
    let (paths, project_path) = paths_with_local_settings(&temp);
    fs::write(
        &paths.settings_file,
        r#"{"schema_version":2,"future":true}"#,
    )
    .unwrap();
    for scope in [SettingsScope::Global, SettingsScope::Project] {
        let path = if scope == SettingsScope::Global {
            &paths.settings_file
        } else {
            &project_path
        };
        set_tool_disabled(&paths, scope, "bash", true).unwrap();
        assert!(!pre_v2_backup_path(path).exists());
        fs::write(pre_v2_backup_path(path), b"existing backup").unwrap();
        set_tool_disabled(&paths, scope, "bash", false).unwrap();
        assert_eq!(
            fs::read(pre_v2_backup_path(path)).unwrap(),
            b"existing backup"
        );
        assert!(!path.with_extension("json.bak").exists());
    }
    assert_eq!(read_settings_value(&paths)["future"], true);
}

#[test]
fn unsupported_schema_startup_and_mutations_leave_files_unchanged() {
    for scope in [SettingsScope::Global, SettingsScope::Project] {
        let temp = tempfile::TempDir::new().unwrap();
        let (paths, project_path) = paths_with_local_settings(&temp);
        fs::write(&paths.settings_file, r#"{"schema_version":2}"#).unwrap();
        let path = if scope == SettingsScope::Global {
            &paths.settings_file
        } else {
            &project_path
        };
        let original = b"{\"schema_version\":1,\"provider\":\"old-provider\"}\n";
        fs::write(path, original).unwrap();
        assert!(
            load_startup_config_with_settings(paths.clone(), CliConfigOverrides::default())
                .is_err()
        );
        assert!(set_tool_disabled(&paths, scope, "bash", true).is_err());
        assert_eq!(fs::read(path).unwrap(), original);
        assert!(!pre_v2_backup_path(path).exists());
    }
}

#[cfg(unix)]
#[test]
fn startup_rejects_project_directory_symlink_escape_without_touching_settings() {
    let temp = tempfile::TempDir::new().unwrap();
    let project = temp.path().join("project");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&project).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let original = b"{\"schema_version\":2}";
    fs::write(outside.join("settings.json"), original).unwrap();
    std::os::unix::fs::symlink(&outside, project.join(".magi-code")).unwrap();
    let paths = McPaths::from_root_and_project_dir(temp.path().join("mc"), project);
    let error =
        load_startup_config_with_settings(paths, CliConfigOverrides::default()).unwrap_err();
    assert!(error.to_string().contains("escapes cwd"), "{error}");
    assert_eq!(fs::read(outside.join("settings.json")).unwrap(), original);
}
