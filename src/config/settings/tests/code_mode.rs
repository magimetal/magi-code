use super::*;

#[test]
fn code_mode_settings_merge_edit_roundtrip_and_validate() {
    let temp = tempfile::tempdir().unwrap();
    let (paths, local) = paths_with_local_settings(&temp);
    let defaults = load_settings_editor(&paths, SettingsScope::Global).unwrap();
    assert!(defaults.tools.code_mode.enabled);
    assert!(!defaults.tools.code_mode.compact_direct_tools);
    assert!(defaults.tools.code_mode.nudges_enabled);
    set_tool_disabled(&paths, SettingsScope::Global, "read", true).unwrap();
    save_settings_editor(
        &paths,
        SettingsScope::Global,
        &[
            ("capabilities.tools.code_mode.enabled", json!(true)),
            ("capabilities.tools.code_mode.disabled", json!(["shell"])),
            (
                "capabilities.tools.code_mode.limits.max_inner_calls",
                json!(25),
            ),
        ],
    )
    .unwrap();
    let merged = save_settings_editor(
        &paths,
        SettingsScope::Project,
        &[
            (
                "capabilities.tools.code_mode.compact_direct_tools",
                json!(true),
            ),
            ("capabilities.tools.code_mode.nudges_enabled", json!(false)),
            ("capabilities.tools.code_mode.disabled", json!([])),
            (
                "capabilities.tools.code_mode.limits.max_return_bytes",
                json!(1024),
            ),
        ],
    )
    .unwrap();
    assert!(merged.tools.code_mode.enabled && merged.tools.code_mode.compact_direct_tools);
    assert!(!merged.tools.code_mode.nudges_enabled);
    assert_eq!(merged.tools.code_mode.limits.max_inner_calls, 25);
    assert_eq!(merged.tools.code_mode.limits.max_return_bytes, 1024);
    assert!(merged.tools.code_mode.disabled.is_empty());
    assert_eq!(merged.tools.disabled, vec!["read"]);
    let encoded = serde_json::to_value(&merged).unwrap();
    let roundtrip: Settings = serde_json::from_value(encoded).unwrap();
    assert_eq!(roundtrip.tools.code_mode, merged.tools.code_mode);
    let schema = serde_json::to_string(&schemars::schema_for!(Settings)).unwrap();
    for name in [
        "code_mode",
        "max_source_bytes",
        "max_memory_bytes",
        "max_total_result_bytes",
    ] {
        assert!(schema.contains(name));
    }
    let original = fs::read(&local).unwrap();
    for (path, value) in [
        ("enabled", json!(false)),
        ("limits.max_inner_calls", json!(0)),
        ("limits.max_source_bytes", json!(-1)),
        ("limits.max_runtime_ms", json!(0)),
        ("limits.max_memory_bytes", json!(512)),
        ("limits.max_inner_result_bytes", json!(0)),
        ("limits.max_total_result_bytes", json!(u64::MAX)),
        ("limits.max_return_bytes", json!(1.5)),
        ("disabled", json!(["nonexistent"])),
        ("disabled", json!(["magi_control"])),
        ("disabled", json!(["code_mode"])),
    ] {
        assert!(
            save_settings_editor(
                &paths,
                SettingsScope::Project,
                &[(&format!("capabilities.tools.code_mode.{path}"), value,)]
            )
            .is_err(),
            "{path}"
        );
        assert_eq!(fs::read(&local).unwrap(), original);
    }
    assert!(
        parse_validated_settings(r#"{"capabilities":{"tools":{"disabled":["code_mode"]}}}"#)
            .is_err()
    );
}

#[test]
fn unknown_code_mode_field_error_names_full_settings_path() {
    let error = parse_validated_settings(
        r#"{"capabilities":{"tools":{"code_mode":{"unknown_field":["subagents"]}}}}"#,
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("capabilities.tools.code_mode.unknown_field"),
        "{error}"
    );
}
