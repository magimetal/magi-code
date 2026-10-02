use super::*;
use crate::providers::ANTHROPIC_PROVIDER;
use crate::providers::error::ProviderError;
#[test]
fn compaction_usage_merges_presence_and_preserves_reported_totals() {
    let mut accounting = CompactionUsage::default();
    let mut sink = None;
    accounting
        .observe(
            ANTHROPIC_PROVIDER,
            crate::compaction::CompactionObservation::ProviderEvent(&ProviderEvent::Done),
            0,
            &mut sink,
        )
        .unwrap();
    assert_eq!(accounting.total, None);
    for (usage, presence, expected) in [
        (
            Usage {
                input: 10,
                cache_read: 20,
                cache_write: 30,
                ..Usage::default()
            },
            crate::providers::UsagePresence {
                input: true,
                cache_read: true,
                cache_write: true,
                ..Default::default()
            },
            None,
        ),
        (
            Usage {
                output: 4,
                ..Usage::default()
            },
            crate::providers::UsagePresence {
                output: true,
                ..Default::default()
            },
            Some(64),
        ),
        (
            Usage::default(),
            crate::providers::UsagePresence {
                total: true,
                ..Default::default()
            },
            Some(0),
        ),
    ] {
        accounting
            .observe(
                ANTHROPIC_PROVIDER,
                crate::compaction::CompactionObservation::ProviderEvent(
                    &ProviderEvent::UsageObserved(UsageObservation { usage, presence }),
                ),
                0,
                &mut sink,
            )
            .unwrap();
        assert_eq!(accounting.total, expected);
    }
    let mut totals = RequestTokenTotals::default();
    assert_eq!(totals.total(), None);
    totals.observe(0, 64);
    totals.observe(0, 0);
    assert_eq!(totals.total(), Some(0));
    totals.observe(1, 29);
    totals.observe(1, 31);
    totals.observe(0, 1000);
    assert_eq!(totals.total(), Some(31));
}
#[test]
fn anthropic_family_usage_accounting_includes_cached_tokens() {
    let usage = Usage {
        input: 10,
        cache_read: 20,
        cache_write: 30,
        ..Usage::default()
    };
    assert_eq!(provider_usage_input_tokens(ANTHROPIC_PROVIDER, &usage), 60);
    assert_eq!(provider_usage_input_tokens("custom", &usage), 10);
}

#[test]
fn normalized_usage_reports_provider_specific_cache_percentages() {
    let openai = normalized_usage(
        crate::providers::OPENAI_CODEX_PROVIDER,
        &Usage {
            input: 100,
            cache_read: 80,
            ..Usage::default()
        },
        true,
    );
    assert_eq!(openai.effective_input, 100);
    assert_eq!(openai.cache_read * 100 / openai.effective_input, 80);

    let anthropic = normalized_usage(
        ANTHROPIC_PROVIDER,
        &Usage {
            input: 20,
            cache_read: 70,
            cache_write: 10,
            ..Usage::default()
        },
        true,
    );
    assert_eq!(anthropic.effective_input, 100);
    assert_eq!(anthropic.cache_read * 100 / anthropic.effective_input, 70);
}

#[test]
fn cache_coverage_requires_explicit_provider_components() {
    let compatible = crate::providers::UsagePresence {
        input: true,
        cache_read: true,
        ..Default::default()
    };
    assert!(coverage_known("custom", compatible));
    assert!(!coverage_known(
        "custom",
        crate::providers::UsagePresence {
            input: false,
            ..compatible
        }
    ));
    assert!(!coverage_known(
        "custom",
        crate::providers::UsagePresence {
            cache_read: false,
            ..compatible
        }
    ));
    assert!(!coverage_known(ANTHROPIC_PROVIDER, compatible));
    assert!(coverage_known(
        ANTHROPIC_PROVIDER,
        crate::providers::UsagePresence {
            cache_write: true,
            ..compatible
        }
    ));
}

#[test]
fn auto_continue_allows_hidden_partial_tool_call_progress() {
    let failure = ProviderStreamFailure {
        error: ProviderError::stream_failed_incomplete(
            "provider stream ended prematurely after partial response; response is incomplete: request or response body error; unsafe tool-call progress observed",
        )
        .into(),
        partial_assistant_text: false,
        observed_tool_call: false,
        observed_function_response_item: false,
        observed_reasoning_delta: false,
        unsafe_tool_call_progress: true,
        reasoning_preview: None,
        partial_tool_call_summary: Some("partial provider tool-call progress observed; raw arguments omitted".to_string()),
        provider_stream_trace: None,
        cancelled: false,
    };

    assert!(failure.eligible_for_auto_continue());
}
