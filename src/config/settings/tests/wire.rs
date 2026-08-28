use super::*;

#[test]
fn settings_deserialize_ignores_schema_metadata() {
    let settings: Settings = serde_json::from_str(
        r#"{"$schema":"./state/settings.schema.json","selected_model":{"provider":"openai-codex"}}"#,
    )
    .unwrap();

    assert_eq!(
        settings.selected_model.provider.as_deref(),
        Some("openai-codex")
    );
}

#[test]
fn normalized_settings_read_canonical_legacy_and_conflicts() {
    let canonical: Settings = serde_json::from_str(
        r#"{
            "selected_model":{"provider":"canonical-provider","model":"canonical-model","thinking_level":"high"},
            "skills":{"disabled":["review"]},
            "integrations":{"herdr":{"enabled":true}}
        }"#,
    )
    .unwrap();
    assert_eq!(
        canonical.selected_model.provider.as_deref(),
        Some("canonical-provider")
    );
    assert_eq!(
        canonical.selected_model.model.as_deref(),
        Some("canonical-model")
    );
    assert_eq!(
        canonical.selected_model.thinking_level,
        Some(ThinkingLevel::High)
    );
    assert_eq!(canonical.skills.disabled, vec!["review"]);
    assert!(canonical.integrations.herdr.enabled);

    let legacy: Settings = serde_json::from_str(
        r#"{
            "provider":"legacy-provider",
            "model":"legacy-model",
            "thinking_level":"medium",
            "disabled_skills":["plan"],
            "herdr":{"enabled":true}
        }"#,
    )
    .unwrap();
    assert_eq!(
        legacy.selected_model.provider.as_deref(),
        Some("legacy-provider")
    );
    assert_eq!(legacy.selected_model.model.as_deref(), Some("legacy-model"));
    assert_eq!(
        legacy.selected_model.thinking_level,
        Some(ThinkingLevel::Medium)
    );
    assert_eq!(legacy.skills.disabled, vec!["plan"]);
    assert!(legacy.integrations.herdr.enabled);

    let conflict: Settings = serde_json::from_str(
        r#"{
            "selected_model":{"provider":"canonical-provider","model":"canonical-model","thinking_level":"low"},
            "provider":"legacy-provider",
            "model":"legacy-model",
            "thinking_level":"high",
            "skills":{"disabled":[]},
            "disabled_skills":["legacy-skill"],
            "integrations":{"herdr":{"enabled":false}},
            "herdr":{"enabled":true}
        }"#,
    )
    .unwrap();
    assert_eq!(
        conflict.selected_model.provider.as_deref(),
        Some("canonical-provider")
    );
    assert_eq!(
        conflict.selected_model.model.as_deref(),
        Some("canonical-model")
    );
    assert_eq!(
        conflict.selected_model.thinking_level,
        Some(ThinkingLevel::Low)
    );
    assert!(conflict.skills.disabled.is_empty());
    assert!(!conflict.integrations.herdr.enabled);
}

#[test]
fn tool_settings_accept_canonical_and_legacy_tool_keys() {
    let canonical: Settings = serde_json::from_str(
        r#"{"tools":{"grep":{"absolute_paths":false},"find":{"absolute_paths":false},"list_files":{"absolute_paths":false},"repo_map":{"absolute_paths":false},"ast_grep":{"absolute_paths":false},"subagents":{"absolute_paths":false,"max_depth":2}}}"#,
    )
    .unwrap();
    assert!(!canonical.tools.grep.absolute_paths);
    assert!(!canonical.tools.find.absolute_paths);
    assert!(!canonical.tools.list_files.absolute_paths);
    assert!(!canonical.tools.repo_map.absolute_paths);
    assert!(!canonical.tools.ast_grep.absolute_paths);
    assert!(!canonical.tools.subagents.absolute_paths);
    assert_eq!(canonical.tools.subagents.max_depth, 2);

    let legacy: Settings = serde_json::from_str(
        r#"{"tools":{"ffgrep":{"absolute_paths":false},"fffind":{"absolute_paths":false},"list_files":{"absolute_paths":false},"parallel_subagents":{"absolute_paths":false,"max_depth":3}}}"#,
    )
    .unwrap();
    assert!(!legacy.tools.grep.absolute_paths);
    assert!(!legacy.tools.find.absolute_paths);
    assert!(!legacy.tools.list_files.absolute_paths);
    assert!(!legacy.tools.subagents.absolute_paths);
    assert_eq!(legacy.tools.subagents.max_depth, 3);
}

#[test]
fn normalized_settings_default_serialization_omits_empty_groups() {
    let value = serde_json::to_value(Settings::default()).unwrap();
    assert!(value.get("selected_model").is_none());
    assert!(value.get("integrations").is_none());
    assert!(value.get("instructions").is_none());
    assert!(value.get("skills").is_none());
}

#[test]
fn normalized_settings_update_preserves_nested_unknowns_and_removes_legacy_keys() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{
            "future_setting":true,
            "provider":"legacy-provider",
            "model":"legacy-model",
            "thinking_level":"high",
            "disabled_skills":["legacy-skill"],
            "herdr":{"enabled":true,"legacy_future":"keep"},
            "selected_model":{"provider":"canonical-provider","future":"keep"},
            "instructions":{"additional_markdown_paths":["/opt/team.md"],"future":"keep"},
            "skills":{"additional_paths":["/opt/skills"],"future":"keep"},
            "integrations":{"future":"keep","herdr":{"enabled":false,"future":"keep"}},
            "tui":{"future":"keep"}
        }"#,
    )
    .unwrap();

    set_selected_model(&paths, "new-provider", "new-model").unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
    assert_eq!(value["future_setting"], true);
    assert_eq!(value["selected_model"]["provider"], "new-provider");
    assert_eq!(value["selected_model"]["model"], "new-model");
    assert_eq!(value["selected_model"]["thinking_level"], "high");
    assert_eq!(value["selected_model"]["future"], "keep");
    assert_eq!(
        value["instructions"]["additional_markdown_paths"][0],
        "/opt/team.md"
    );
    assert_eq!(value["instructions"]["future"], "keep");
    assert_eq!(value["skills"]["disabled"][0], "legacy-skill");
    assert_eq!(value["skills"]["future"], "keep");
    assert_eq!(value["integrations"]["future"], "keep");
    assert_eq!(value["integrations"]["herdr"]["enabled"], false);
    assert_eq!(value["integrations"]["herdr"]["future"], "keep");
    assert_eq!(value["tui"]["future"], "keep");
    for legacy_key in [
        "provider",
        "model",
        "thinking_level",
        "disabled_skills",
        "herdr",
    ] {
        assert!(
            value.get(legacy_key).is_none(),
            "legacy key survived: {legacy_key}"
        );
    }
}

#[test]
fn settings_update_treats_repo_map_as_known_tool_key() {
    let mut raw = json!({
        "tools": {"repo_map": {"absolute_paths": true}},
        "selected_primary_agent": "old"
    });
    let mut settings: Settings = serde_json::from_value(raw.clone()).unwrap();
    settings.selected_primary_agent = Some("new".to_string());

    update_raw_from_settings(&mut raw, &settings, SettingsScope::Global).unwrap();

    assert!(raw.get("tools").is_none());
    assert_eq!(raw["selected_primary_agent"], "new");
    assert!(KNOWN_TOOL_KEYS.contains(&"repo_map"));
}

#[test]
fn hook_settings_preserve_unknown_fields_on_settings_update() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"hooks":{"future":{"keep":true}}}"#,
    )
    .unwrap();

    set_selected_model(&paths, "provider", "model").unwrap();

    let value = read_settings_value(&paths);
    assert_eq!(value["hooks"]["future"]["keep"], true);
    assert_eq!(value["selected_model"]["provider"], "provider");
    assert_eq!(value["selected_model"]["model"], "model");
}

#[test]
fn hook_settings_default_without_unknown_fields_is_omitted_on_settings_update() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(&paths.settings_file, r#"{}"#).unwrap();

    set_selected_model(&paths, "provider", "model").unwrap();

    let value = read_settings_value(&paths);
    assert!(value.get("hooks").is_none());
}

#[test]
fn hook_settings_known_fields_override_old_raw_values_on_settings_update() {
    let temp = tempfile::TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
        &paths.settings_file,
        r#"{"hooks":{"enabled":false,"future":{"keep":true}}}"#,
    )
    .unwrap();

    update_settings_preserving_unknown_top_level_fields(&paths, |settings| {
        settings.hooks.enabled = true;
    })
    .unwrap();

    let value = read_settings_value(&paths);
    assert_eq!(value["hooks"]["enabled"], true);
    assert_eq!(value["hooks"]["future"]["keep"], true);
}
