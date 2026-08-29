use super::*;

#[test]
fn herdr_settings_default_enabled_and_unknown_fields() {
    let absent: Settings = serde_json::from_str("{}").unwrap();
    assert!(absent.integrations.herdr.is_default());
    assert!(!absent.integrations.herdr.enabled);

    let enabled: Settings =
        serde_json::from_str(r#"{"integrations":{"herdr":{"enabled":true,"future":"kept"}}}"#)
            .unwrap();
    assert!(enabled.integrations.herdr.enabled);
    let value = serde_json::to_value(&enabled).unwrap();
    assert_eq!(
        value["automation"]["integrations"]["herdr"]["enabled"],
        true
    );
    assert_eq!(
        value["automation"]["integrations"]["herdr"]["future"],
        "kept"
    );

    let default_value = serde_json::to_value(Settings::default()).unwrap();
    assert!(default_value.get("integrations").is_none());
}

#[test]
fn auto_compaction_defaults_and_round_trips_json_shape() {
    let settings: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(settings.compaction.auto, AutoCompactionSettings::default());
    let settings: Settings = serde_json::from_str(
        r#"{"compaction":{"auto":{"enabled":true,"threshold_percent":50,"threshold_tokens":10}}}"#,
    )
    .unwrap();
    assert!(settings.compaction.auto.is_enabled());
    assert_eq!(
        settings.compaction.auto.threshold_display().as_deref(),
        Some("50% or 10 tokens")
    );
    let json = serde_json::to_value(&settings).unwrap();
    assert_eq!(json["agent"]["compaction"]["auto"]["threshold_percent"], 50);
    assert_eq!(json["agent"]["compaction"]["auto"]["threshold_tokens"], 10);
    let round_trip: Settings = serde_json::from_value(json).unwrap();
    validate_settings(&round_trip).unwrap();
    assert_eq!(round_trip, settings);
}

#[test]
fn auto_compaction_validation_requires_at_least_one_valid_threshold() {
    for raw in [
        r#"{"compaction":{"auto":{"enabled":true}}}"#,
        r#"{"compaction":{"auto":{"threshold_percent":0}}}"#,
        r#"{"compaction":{"auto":{"threshold_percent":101}}}"#,
        r#"{"compaction":{"auto":{"threshold_tokens":0}}}"#,
        r#"{"compaction":{"auto":{"enabled":true,"threshold_percent":0,"threshold_tokens":10}}}"#,
        r#"{"compaction":{"auto":{"enabled":true,"threshold_percent":50,"threshold_tokens":0}}}"#,
    ] {
        assert!(parse_validated_settings(raw).is_err(), "accepted {raw}");
    }
    assert!(
        parse_validated_settings(
            r#"{"compaction":{"auto":{"enabled":true,"threshold_percent":50,"threshold_tokens":10}}}"#
        )
        .is_ok()
    );
    assert!(parse_validated_settings(r#"{"compaction":{"auto":{"enabled":false}}}"#).is_ok());
    assert!(
        parse_validated_settings(
            r#"{"compaction":{"auto":{"enabled":true,"threshold_percent":100}}}"#
        )
        .is_ok()
    );
    assert!(
        parse_validated_settings(
            r#"{"compaction":{"auto":{"enabled":true,"threshold_tokens":1}}}"#
        )
        .is_ok()
    );
}

#[test]
fn auto_compaction_trigger_uses_safe_percentage_math_and_boundaries() {
    let percent_first = AutoCompactionSettings {
        enabled: true,
        threshold_percent: Some(50),
        threshold_tokens: Some(900),
    };
    assert!(!percent_first.triggered(499, 1_000));
    assert!(percent_first.triggered(500, 1_000));

    let token_first = AutoCompactionSettings {
        enabled: true,
        threshold_percent: Some(80),
        threshold_tokens: Some(300),
    };
    assert!(!token_first.triggered(299, 1_000));
    assert!(token_first.triggered(300, 1_000));

    let tie = AutoCompactionSettings {
        enabled: true,
        threshold_percent: Some(50),
        threshold_tokens: Some(500),
    };
    assert!(!tie.triggered(499, 1_000));
    assert!(tie.triggered(500, 1_000));

    let disabled = AutoCompactionSettings {
        enabled: false,
        threshold_percent: Some(50),
        threshold_tokens: Some(300),
    };
    assert!(!disabled.triggered(u64::MAX, u64::MAX));

    let percent = AutoCompactionSettings {
        enabled: true,
        threshold_percent: Some(50),
        threshold_tokens: None,
    };
    assert!(!percent.triggered(49, 100));
    assert!(percent.triggered(50, 100));
    assert!(percent.triggered(u64::MAX, u64::MAX));

    let tokens = AutoCompactionSettings {
        enabled: true,
        threshold_percent: None,
        threshold_tokens: Some(u64::MAX),
    };
    assert!(!tokens.triggered(u64::MAX - 1, u64::MAX));
    assert!(tokens.triggered(u64::MAX, 1));
}
