use super::*;
#[test]
fn mcp_server_name_validation_rejects_ambiguous_trailing_underscore() {
    for valid in ["_leading", "interior_name"] {
        validate_mcp_server_name(valid).unwrap();
    }

    let error = validate_mcp_server_name("bad_").unwrap_err().to_string();
    assert!(error.contains("bad_"), "{error}");
    assert!(error.contains("must not end with '_'"), "{error}");
    assert!(error.contains("mcp__<server>__<tool>"), "{error}");
    assert!(error.contains("ambiguous"), "{error}");
}

#[test]
fn compaction_settings_default_to_active_or_require_complete_override() {
    let absent: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(absent.compaction, CompactionSettings::default());
    assert_eq!(
        absent
            .compaction
            .resolve_config(" active-provider ", " active-model ")
            .unwrap(),
        CompactionConfig {
            provider: "active-provider".to_string(),
            model: "active-model".to_string(),
        }
    );

    let override_settings: Settings = serde_json::from_str(
        r#"{"agent":{"compaction":{"provider":" compact-provider ","model":" compact-model "}}}"#,
    )
    .unwrap();
    assert_eq!(
        override_settings
            .compaction
            .resolve_config("active-provider", "active-model")
            .unwrap(),
        CompactionConfig {
            provider: "compact-provider".to_string(),
            model: "compact-model".to_string(),
        }
    );

    for raw in [
        r#"{"agent":{"compaction":{"provider":"compact-provider"}}}"#,
        r#"{"agent":{"compaction":{"model":"compact-model"}}}"#,
        r#"{"agent":{"compaction":{"provider":" ","model":"compact-model"}}}"#,
        r#"{"agent":{"compaction":{"provider":"compact-provider","model":" "}}}"#,
    ] {
        let settings: Settings = serde_json::from_str(raw).unwrap();
        let error = settings
            .compaction
            .resolve_config("active-provider", "active-model")
            .unwrap_err();
        assert!(error.contains("compaction.provider"), "{error}");
    }
}

#[test]
fn compaction_settings_persistence_preserves_unknown_fields() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
            &paths.settings_file,
            r#"{"future_setting":{"keep":true},"agent":{"compaction":{"provider":"old","model":"old-model"}}}"#,
        )
        .unwrap();

    update_settings_preserving_unknown_top_level_fields(&paths, |settings| {
        settings.compaction = CompactionSettings {
            provider: Some("new".to_string()),
            model: Some("new-model".to_string()),
            ..CompactionSettings::default()
        };
    })
    .unwrap();

    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
    assert_eq!(value["future_setting"]["keep"], true);
    assert_eq!(value["agent"]["compaction"]["provider"], "new");
    assert_eq!(value["agent"]["compaction"]["model"], "new-model");
    assert!(!value.to_string().contains("api_key"));
}

#[test]
fn session_title_settings_require_enabled_and_explicit_provider_model() {
    let absent: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(absent.session_titles.eligible_config().unwrap(), None);

    let disabled: Settings = serde_json::from_str(
            r#"{"sessions":{"titles":{"enabled":false,"provider":"title-provider","model":"title-model"}}}"#,
        )
        .unwrap();
    assert_eq!(
        disabled.session_titles.provider.as_deref(),
        Some("title-provider")
    );
    assert_eq!(
        disabled.session_titles.model.as_deref(),
        Some("title-model")
    );
    assert_eq!(disabled.session_titles.eligible_config().unwrap(), None);

    let enabled: Settings = serde_json::from_str(
            r#"{"sessions":{"titles":{"enabled":true,"provider":" title-provider ","model":" title-model "}}}"#,
        )
        .unwrap();
    assert_eq!(
        enabled.session_titles.eligible_config().unwrap(),
        Some(SessionTitleConfig {
            provider: "title-provider".to_string(),
            model: "title-model".to_string(),
        })
    );

    let missing_provider: Settings =
        serde_json::from_str(r#"{"sessions":{"titles":{"enabled":true,"model":"title-model"}}}"#)
            .unwrap();
    assert!(
        missing_provider
            .session_titles
            .eligible_config()
            .unwrap_err()
            .contains("provider")
    );

    let blank_model: Settings = serde_json::from_str(
        r#"{"sessions":{"titles":{"enabled":true,"provider":"title-provider","model":"  "}}}"#,
    )
    .unwrap();
    assert!(
        blank_model
            .session_titles
            .eligible_config()
            .unwrap_err()
            .contains("model")
    );
}

#[test]
fn title_provider_selection_uses_explicit_settings_without_assistant_fallback() {
    let env = isolate_env();
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    upsert_custom_provider(
        &paths,
        "title-provider",
        make_custom_provider_config("Title Provider", "http://localhost:8080/v1", "").unwrap(),
    )
    .unwrap();
    update_settings_preserving_unknown_top_level_fields(&paths, |settings| {
        settings.selected_model.provider = Some("assistant-provider".to_string());
        settings.selected_model.model = Some("assistant-model".to_string());
        settings.session_titles = SessionTitleSettings {
            enabled: true,
            provider: Some("title-provider".to_string()),
            model: Some("title-model".to_string()),
        };
    })
    .unwrap();
    env.set_var("MC_PROVIDER", "env-provider");
    env.set_var("MC_MODEL", "env-model");

    let title = read_settings(&paths)
        .unwrap()
        .session_titles
        .eligible_config()
        .unwrap()
        .unwrap();
    let config = load_effective_provider_selection(&paths, &title.provider, &title.model).unwrap();

    assert_eq!(config.provider.as_deref(), Some("title-provider"));
    assert_eq!(config.model.as_deref(), Some("title-model"));
    assert!(matches!(config.auth, Some(ProviderCredential::NoAuth)));
}

#[test]
fn hook_settings_defaults_are_inert_redacted_and_warn() {
    let settings: Settings = serde_json::from_str("{}").unwrap();
    assert!(!settings.hooks.enabled);
    assert!(!settings.hooks.show_in_tui);
    assert_eq!(settings.hooks.payload, HookPayloadMode::Redacted);
    assert_eq!(settings.hooks.failure_policy, HookFailurePolicy::Warn);
    assert!(!settings.hooks.provider_context_injection);
    assert_eq!(settings.hooks.provider_context_max_bytes, 4096);
    assert!(settings.hooks.before_tool.is_empty());
    assert!(settings.hooks.after_tool.is_empty());
}

#[test]
fn hook_settings_parse_policies_payloads_filters_and_bounds() {
    let settings: Settings = serde_json::from_str(
            r#"{"automation": {
                "hooks": {
                    "enabled": true,
                    "show_in_tui": true,
                    "payload": "full",
                    "timeout_seconds": 10,
                    "stdout_max_bytes": 1024,
                    "stderr_max_bytes": 2048,
                    "failure_policy": "ignore",
                    "provider_context_injection": true,
                    "provider_context_max_bytes": 8192,
                    "before_tool": [
                        {"label":"gate","command":"printf ok","failure_policy":"block","include_tools":["write"],"exclude_tools":["read"],"provider_context_injection":true}
                    ],
                    "after_tool": [
                        {"label":"audit","command":"printf ok","payload":"redacted","failure_policy":"fail","provider_context_injection":false,"provider_context_max_bytes":16384}
                    ]
                }
            }}"#,
        )
        .unwrap();
    assert!(settings.hooks.enabled);
    assert!(settings.hooks.show_in_tui);
    assert_eq!(settings.hooks.payload, HookPayloadMode::Full);
    assert_eq!(settings.hooks.failure_policy, HookFailurePolicy::Ignore);
    assert!(settings.hooks.provider_context_injection);
    assert_eq!(settings.hooks.provider_context_max_bytes, 8192);
    assert_eq!(
        settings.hooks.before_tool[0].provider_context_injection,
        Some(true)
    );
    assert_eq!(
        settings.hooks.before_tool[0].failure_policy,
        Some(HookFailurePolicy::Block)
    );
    assert!(settings.hooks.before_tool[0].matches_tool("write"));
    assert!(!settings.hooks.before_tool[0].matches_tool("read"));
    assert_eq!(
        settings.hooks.after_tool[0].payload,
        Some(HookPayloadMode::Redacted)
    );
    assert_eq!(
        settings.hooks.after_tool[0].failure_policy,
        Some(HookFailurePolicy::Fail)
    );
    assert_eq!(
        settings.hooks.after_tool[0].provider_context_injection,
        Some(false)
    );
    assert_eq!(
        settings.hooks.after_tool[0].provider_context_max_bytes,
        Some(16384)
    );
}

#[test]
fn hook_settings_show_in_tui_survives_when_hooks_are_disabled() {
    let settings: Settings =
        serde_json::from_str(r#"{"automation":{"hooks":{"enabled":false,"show_in_tui":true}}}"#)
            .unwrap();

    assert!(!settings.hooks.enabled);
    assert!(settings.hooks.show_in_tui);
    assert!(settings.hooks.before_tool.is_empty());
    assert!(settings.hooks.after_tool.is_empty());

    let serialized = serde_json::to_value(&settings).unwrap();
    assert_eq!(serialized["automation"]["hooks"]["enabled"], false);
    assert_eq!(serialized["automation"]["hooks"]["show_in_tui"], true);
}

#[test]
fn hook_settings_reject_after_block_and_invalid_limits() {
    let after_block = serde_json::from_str::<Settings>(
            r#"{"automation":{"hooks":{"enabled":true,"after_tool":[{"command":"printf no","failure_policy":"block"}]}}}"#,
        )
        .unwrap_err()
        .to_string();
    assert!(after_block.contains("block"), "{after_block}");

    let timeout =
        serde_json::from_str::<Settings>(r#"{"automation":{"hooks":{"timeout_seconds":0}}}"#)
            .unwrap_err()
            .to_string();
    assert!(timeout.contains("timeout_seconds"), "{timeout}");

    let limit =
        serde_json::from_str::<Settings>(r#"{"automation":{"hooks":{"stdout_max_bytes":0}}}"#)
            .unwrap_err()
            .to_string();
    assert!(limit.contains("stdout_max_bytes"), "{limit}");

    let provider_limit = serde_json::from_str::<Settings>(
        r#"{"automation":{"hooks":{"provider_context_max_bytes":16385}}}"#,
    )
    .unwrap_err()
    .to_string();
    assert!(
        provider_limit.contains("provider_context_max_bytes"),
        "{provider_limit}"
    );
}

#[test]
fn hook_settings_preserve_unknown_fields_on_settings_update() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
            &paths.settings_file,
            r#"{"future_setting":true,"automation":{"hooks":{"enabled":false,"show_in_tui":true,"future":{"keep":true},"before_tool":[{"label":"audit","command":"printf ok"}]}}}"#,
        )
        .unwrap();

    set_selected_primary_agent(&paths, Some("tars_1")).unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
    assert_eq!(value["future_setting"], true);
    assert_eq!(value["automation"]["hooks"]["enabled"], false);
    assert_eq!(value["automation"]["hooks"]["show_in_tui"], true);
    assert_eq!(
        value["automation"]["hooks"]["before_tool"][0]["label"],
        "audit"
    );
    assert_eq!(value["automation"]["hooks"]["future"]["keep"], true);
    assert_eq!(value["agent"]["primary_agent"], "tars_1");
}

#[test]
fn herdr_settings_preserve_unknown_fields_on_settings_update() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
            &paths.settings_file,
            r#"{"future_setting":true,"automation":{"integrations":{"herdr":{"enabled":true,"future":"keep"}}}}"#,
        )
        .unwrap();

    set_selected_primary_agent(&paths, Some("tars_1")).unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
    assert_eq!(value["future_setting"], true);
    assert_eq!(
        value["automation"]["integrations"]["herdr"]["enabled"],
        true
    );
    assert_eq!(
        value["automation"]["integrations"]["herdr"]["future"],
        "keep"
    );
    assert_eq!(value["agent"]["primary_agent"], "tars_1");
}

#[test]
fn hook_settings_reject_after_block_after_global_override_resolution() {
    let inherited_block = serde_json::from_str::<Settings>(
            r#"{"automation":{"hooks":{"enabled":true,"failure_policy":"block","after_tool":[{"command":"printf no"}]}}}"#,
        )
        .unwrap_err()
        .to_string();
    assert!(inherited_block.contains("block"), "{inherited_block}");

    let explicit_override: Settings = serde_json::from_str(
            r#"{"automation":{"hooks":{"enabled":true,"failure_policy":"block","after_tool":[{"command":"printf ok","failure_policy":"warn"}]}}}"#,
        )
        .unwrap();
    assert_eq!(
        explicit_override.hooks.after_tool[0].failure_policy,
        Some(HookFailurePolicy::Warn)
    );
}

#[test]
fn thinking_level_settings_default_valid_invalid_and_persistence() {
    let absent: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(absent.selected_model.thinking_level, None);

    let valid: Settings =
        serde_json::from_str(r#"{"agent":{"model":{"thinking_level":"high"}}}"#).unwrap();
    assert_eq!(
        valid.selected_model.thinking_level,
        Some(ThinkingLevel::High)
    );
    assert!(
        serde_json::to_string(&valid)
            .unwrap()
            .contains("thinking_level")
    );

    let error =
        serde_json::from_str::<Settings>(r#"{"agent":{"model":{"thinking_level":"maximum"}}}"#)
            .unwrap_err()
            .to_string();
    assert!(error.contains("expected one of"), "{error}");

    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
            &paths.settings_file,
            r#"{"future_setting":{"keep":true},"auth":{"access":"do-not-copy"},"agent":{"model":{"provider":"openai-codex"}}}"#,
        )
        .unwrap();

    update_settings_preserving_unknown_top_level_fields(&paths, |settings| {
        settings.selected_model.thinking_level = Some(ThinkingLevel::Medium);
    })
    .unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
    assert_eq!(value["agent"]["model"]["thinking_level"], "medium");
    assert_eq!(value["future_setting"]["keep"], true);
    assert_eq!(value["auth"]["access"], "do-not-copy");
    assert!(!value.to_string().contains("sk-secret"));

    let config = EffectiveConfig::load(paths, CliConfigOverrides::default()).unwrap();
    assert_eq!(config.thinking_level, ThinkingLevel::Medium);
}

#[test]
fn selected_primary_agent_settings_default_null_and_valid_serde() {
    let absent: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(absent.selected_primary_agent, None);
    let null: Settings = serde_json::from_str(r#"{"agent":{"primary_agent":null}}"#).unwrap();
    assert_eq!(null.selected_primary_agent, None);
    let valid: Settings =
        serde_json::from_str(r#"{"agent":{"primary_agent":"orchestrator"}}"#).unwrap();
    assert_eq!(
        valid.selected_primary_agent.as_deref(),
        Some("orchestrator")
    );
    let serialized = serde_json::to_string(&valid).unwrap();
    assert!(serialized.contains("primary_agent"));
    assert!(serialized.contains("orchestrator"));
}

#[test]
fn selected_primary_agent_persistence_preserves_unknown_fields_and_stores_only_id_or_null() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
            &paths.settings_file,
            r#"{"future_setting":{"keep":true},"auth":{"accountId":"do-not-copy"},"agent":{"model":{"provider":"openai-codex"}}}"#,
        )
        .unwrap();

    set_selected_primary_agent(&paths, Some("tars_1")).unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
    assert_eq!(value["future_setting"]["keep"], true);
    assert_eq!(value["agent"]["model"]["provider"], "openai-codex");
    assert_eq!(value["agent"]["primary_agent"], "tars_1");
    assert!(!value.to_string().contains("profile body"));
    assert!(!value.to_string().contains("sk-secret"));

    set_selected_primary_agent(&paths, None).unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&paths.settings_file).unwrap()).unwrap();
    assert_eq!(
        value
            .get("agent")
            .and_then(|agent| agent.get("primary_agent")),
        Some(&serde_json::Value::Null)
    );
    assert_eq!(value["future_setting"]["keep"], true);
}

#[test]
fn selected_primary_agent_persistence_rejects_invalid_ids() {
    let temp = TempDir::new().unwrap();
    let paths = McPaths::from_root(temp.path().join("mc"));
    let error = set_selected_primary_agent(&paths, Some("bad/id")).unwrap_err();
    assert!(error.to_string().contains("primary agent id"), "{error}");
    assert!(!paths.settings_file.exists());
}

#[test]
fn disabled_skill_settings_default_and_preserve_unknown_fields() {
    let temp = TempDir::new().unwrap();
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("project"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::write(
            &paths.settings_file,
            r#"{"future_setting":true,"knowledge":{"skills":{"disabled":[" review ","","plan","review"]}},"agent":{"model":{"provider":"openai"}}}"#,
        )
        .unwrap();

    let disabled = disabled_skill_names(&paths).unwrap();
    assert_eq!(
        disabled,
        BTreeSet::from(["plan".to_string(), "review".to_string()])
    );

    let disabled = set_skill_disabled(&paths, "lint", true).unwrap();
    assert!(disabled.contains("lint"));
    let disabled = set_skill_disabled(&paths, "plan", false).unwrap();
    assert!(!disabled.contains("plan"));
    assert!(disabled.contains("review"));

    let raw = fs::read_to_string(&paths.settings_file).unwrap();
    let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(value["future_setting"], true);
    assert_eq!(value["agent"]["model"]["provider"], "openai");
    assert_eq!(
        value["knowledge"]["skills"]["disabled"],
        serde_json::json!(["lint", "review"])
    );
    assert!(value.get("disabled_skills").is_none());
    assert!(raw.contains("review"));
    assert!(raw.contains("lint"));
    assert!(!raw.contains("api_key"));
    assert!(!raw.contains("accountId"));
    assert_eq!(paths.auth_file, paths.root.join("auth.json"));
    assert!(!paths.auth_file.exists());
}

#[test]
fn disabled_model_settings_scope_and_unknown_fields() {
    let temp = TempDir::new().unwrap();
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("repo"));
    fs::create_dir_all(&paths.root).unwrap();
    fs::create_dir_all(temp.path().join("repo")).unwrap();
    fs::write(
            &paths.settings_file,
            r#"{"future_setting":true,"providers":{"catalog":{"disabled":[" openai-codex/gpt-a ","","openai-codex/gpt-a"],"future":true}}}"#,
        )
        .unwrap();

    let settings = read_settings(&paths).unwrap();
    assert_eq!(
        disabled_model_ids_from_settings(&settings),
        BTreeSet::from(["openai-codex/gpt-a".to_string()])
    );
    set_model_disabled_for_scope(
        &paths,
        SettingsScope::Project,
        "anthropic/claude-test",
        true,
    )
    .unwrap();
    let project_disabled =
        disabled_names_for_modal_scope(&paths, SettingsScope::Project, SettingsListKind::Models)
            .unwrap();
    assert!(project_disabled.contains("anthropic/claude-test"));
    assert!(project_disabled.contains("openai-codex/gpt-a"));

    set_model_disabled_for_scope(
        &paths,
        SettingsScope::Project,
        "anthropic/claude-test",
        false,
    )
    .unwrap();
    let raw = fs::read_to_string(&paths.settings_file).unwrap();
    let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(value["future_setting"], true);
    assert_eq!(value["providers"]["catalog"]["future"], true);
}

#[test]
fn disabled_skill_settings_empty_list_omitted() {
    let temp = TempDir::new().unwrap();
    let paths =
        McPaths::from_root_and_project_dir(temp.path().join("mc"), temp.path().join("project"));
    assert!(disabled_skill_names(&paths).unwrap().is_empty());
    set_skill_disabled(&paths, "review", true).unwrap();
    set_skill_disabled(&paths, "review", false).unwrap();
    let raw = fs::read_to_string(&paths.settings_file).unwrap();
    assert!(!raw.contains("disabled_skills"));
    assert!(!raw.contains("disabled"));
}

#[test]
fn custom_reasoning_protocol_settings_default_round_trip_invalid_and_schema() {
    let absent: Settings = serde_json::from_str(
            r#"{"providers":{"custom":{"local":{"label":"Local","base_url":"https://provider.test/v1"}}}}"#,
        )
        .unwrap();
    assert_eq!(
        absent.custom_providers["local"].reasoning_protocol,
        CustomReasoningProtocol::GptLike
    );
    let serialized = serde_json::to_value(&absent).unwrap();
    assert!(
        serialized["providers"]["custom"]["local"]
            .get("reasoning_protocol")
            .is_none()
    );

    for (raw, expected) in [
        ("gpt-like", CustomReasoningProtocol::GptLike),
        ("anthropic-like", CustomReasoningProtocol::AnthropicLike),
    ] {
        let settings: Settings = serde_json::from_value(serde_json::json!({
            "providers": {"custom": {
                "local": {
                    "label": "Local",
                    "base_url": "https://provider.test/v1",
                    "reasoning_protocol": raw
                }
            }}
        }))
        .unwrap();
        assert_eq!(
            settings.custom_providers["local"].reasoning_protocol,
            expected
        );
        if expected == CustomReasoningProtocol::AnthropicLike {
            assert_eq!(
                serde_json::to_value(&settings).unwrap()["providers"]["custom"]["local"]["reasoning_protocol"],
                raw
            );
        } else {
            assert!(
                serde_json::to_value(&settings).unwrap()["providers"]["custom"]["local"]
                    .get("reasoning_protocol")
                    .is_none()
            );
        }
    }

    for value in [serde_json::json!("other"), serde_json::json!(true)] {
        let error = serde_json::from_value::<Settings>(serde_json::json!({
            "providers": {"custom": {
                "local": {
                    "label": "Local",
                    "base_url": "https://provider.test/v1",
                    "reasoning_protocol": value
                }
            }}
        }))
        .unwrap_err();
        assert!(!error.to_string().is_empty());
    }

    let schema = serde_json::to_value(schemars::schema_for!(Settings)).unwrap();
    assert_eq!(
        schema["$defs"]["CustomReasoningProtocol"]["enum"],
        serde_json::json!(["gpt-like", "anthropic-like"])
    );
}
