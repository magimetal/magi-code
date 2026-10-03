use super::*;

#[test]
fn auto_compaction_policy_uses_ceil_minimum_and_safe_large_values() {
    let percent_first = crate::config::AutoCompactionSettings {
        enabled: true,
        threshold_percent: Some(50),
        threshold_tokens: Some(900),
        max_compactions_per_run: None,
    };
    assert_eq!(
        auto_compaction_policy(&percent_first, 1_001),
        Some((501, "50% or 900 tokens".to_string()))
    );

    let token_first = crate::config::AutoCompactionSettings {
        enabled: true,
        threshold_percent: Some(80),
        threshold_tokens: Some(300),
        max_compactions_per_run: None,
    };
    assert_eq!(
        auto_compaction_policy(&token_first, 1_000),
        Some((300, "80% or 300 tokens".to_string()))
    );

    let tie = crate::config::AutoCompactionSettings {
        enabled: true,
        threshold_percent: Some(50),
        threshold_tokens: Some(500),
        max_compactions_per_run: None,
    };
    assert_eq!(
        auto_compaction_policy(&tie, 1_000),
        Some((500, "50% or 500 tokens".to_string()))
    );

    let percent_only = crate::config::AutoCompactionSettings {
        enabled: true,
        threshold_percent: Some(1),
        threshold_tokens: None,
        max_compactions_per_run: None,
    };
    assert_eq!(
        auto_compaction_policy(&percent_only, 101),
        Some((2, "1%".to_string()))
    );
    let token_only = crate::config::AutoCompactionSettings {
        enabled: true,
        threshold_percent: None,
        threshold_tokens: Some(300),
        max_compactions_per_run: None,
    };
    assert_eq!(
        auto_compaction_policy(&token_only, 1_000),
        Some((300, "300 tokens".to_string()))
    );

    let disabled = crate::config::AutoCompactionSettings {
        enabled: false,
        threshold_percent: Some(50),
        threshold_tokens: Some(300),
        max_compactions_per_run: None,
    };
    assert_eq!(auto_compaction_policy(&disabled, 1_000), None);

    let enabled_without_thresholds = crate::config::AutoCompactionSettings {
        enabled: true,
        threshold_percent: None,
        threshold_tokens: None,
        max_compactions_per_run: None,
    };
    assert_eq!(
        auto_compaction_policy(&enabled_without_thresholds, 1_000),
        None
    );

    let large = crate::config::AutoCompactionSettings {
        enabled: true,
        threshold_percent: Some(100),
        threshold_tokens: Some(u64::MAX),
        max_compactions_per_run: None,
    };
    assert_eq!(
        auto_compaction_policy(&large, 1_000_001),
        Some((1_000_001, format!("100% or {} tokens", u64::MAX)))
    );
}

#[test]
fn auto_compaction_eligibility_requires_opt_in_context_session_and_primary_mode() {
    for mode in [
        InvocationMode::Print,
        InvocationMode::MissionControl,
        InvocationMode::Side,
    ] {
        assert!(auto_compaction_eligible(true, true, true, mode));
    }
    assert!(!auto_compaction_eligible(
        false,
        true,
        true,
        InvocationMode::Print
    ));
    assert!(!auto_compaction_eligible(
        true,
        false,
        true,
        InvocationMode::Print
    ));
    assert!(!auto_compaction_eligible(
        true,
        true,
        false,
        InvocationMode::Print
    ));
    assert!(!auto_compaction_eligible(
        true,
        true,
        true,
        InvocationMode::Subagent
    ));
}
