use super::*;

#[test]
fn context_usage_event_updates_state_without_transcript_line() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::ContextUsage {
        current_tokens: 12345,
        max_tokens: 128000,
        reasoning_tokens: None,
        source: ContextUsageSource::FallbackEstimate,
        request_sequence: 0,
    });

    assert_eq!(
        state.context_usage,
        Some(ContextUsageState {
            current_tokens: 12345,
            max_tokens: 128000,
            reasoning_tokens: None,
            source: ContextUsageSource::FallbackEstimate,
            request_sequence: 0,
        })
    );
    assert!(state.transcript.is_empty());
}

#[test]
fn error_transcript_rows_are_sanitized_compact_and_deduplicated() {
    let mut state = MissionControlState::default();
    state.record_error_transcript(
        "\u{1b}[31mprovider failed\u{1b}[0m\ntoken=tokensecret\napi_key='secret-value'\nignored detail",
    );
    state.record_error_transcript(
        "provider failed\ntoken=tokensecret\napi_key='secret-value'\nignored detail",
    );

    assert_eq!(state.transcript.len(), 1);
    assert_eq!(
        state.transcript[0],
        "error: provider failed • token=<redacted> • api_key=<redacted>"
    );
    assert!(!state.transcript[0].contains('\u{1b}'));
    assert!(!state.transcript[0].contains("tokensecret"));
    assert!(!state.transcript[0].contains("secret-value"));
    assert!(!state.transcript[0].contains("ignored detail"));
}

fn session_header(session_id: Option<&str>, model: &str, cwd: &str) -> OutputEvent {
    OutputEvent::SessionHeader {
        session_id: session_id.map(str::to_string),
        model: model.to_string(),
        cwd: std::path::PathBuf::from(cwd),
    }
}

#[test]
fn repeated_session_headers_with_same_session_and_model_are_suppressed() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&session_header(Some("session"), "model", "/one"));
    state.apply_output_event(&session_header(Some("session"), "model", "/two"));

    assert_eq!(state.transcript.len(), 1);
    assert!(state.transcript[0].contains("/one"));
}

#[test]
fn session_header_reappears_when_model_changes_and_changes_back() {
    let mut state = MissionControlState::default();
    for model in ["model-a", "model-b", "model-a"] {
        state.apply_output_event(&session_header(Some("session"), model, "/repo"));
    }

    assert_eq!(state.transcript.len(), 3);
    assert!(state.transcript[0].contains("model-a"));
    assert!(state.transcript[1].contains("model-b"));
    assert!(state.transcript[2].contains("model-a"));
}

#[test]
fn semantic_model_change_is_not_suppressed_by_display_sanitization() {
    let mut state = MissionControlState::default();
    let model_a = "custom api_key='model-secret-a'";
    let model_b = "custom api_key='model-secret-b'";
    assert_eq!(sanitize_preview(model_a), sanitize_preview(model_b));

    state.apply_output_event(&session_header(Some("session"), model_a, "/repo"));
    state.apply_output_event(&session_header(Some("session"), model_b, "/repo"));

    assert_eq!(state.transcript.len(), 2);
}

#[test]
fn session_header_reappears_for_new_session_identity() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&session_header(Some("session-a"), "model", "/repo"));
    state.apply_output_event(&session_header(Some("session-b"), "model", "/repo"));

    assert_eq!(state.transcript.len(), 2);
}

#[test]
fn reset_for_new_session_allows_same_session_header_again() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&session_header(Some("session"), "model", "/repo"));
    state.reset_for_new_session();
    state.apply_output_event(&session_header(Some("session"), "model", "/repo"));

    assert_eq!(state.transcript.len(), 1);
}

#[test]
fn prompt_bash_and_session_header_transcript_rows_are_sanitized_and_redacted() {
    let mut state = MissionControlState::default();

    state.apply_output_event(&OutputEvent::SessionHeader {
        session_id: Some("session".to_string()),
        model: "gpt\u{1b}[31m api_key='model-secret'".to_string(),
        cwd: std::path::PathBuf::from("/tmp/Bearer cwdBearerSecret"),
    });
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "inspect\u{1b}[0m api_key='prompt-secret' Bearer promptBearerSecret".to_string(),
    });
    state.apply_output_event(&OutputEvent::BashCommand {
        command: "curl -H 'Authorization: Bearer bashBearerSecret' api_key=bash-secret".to_string(),
    });

    let transcript = state.transcript.join("\n");
    assert!(transcript.contains("session: gpt"), "{transcript}");
    assert!(transcript.contains("you: inspect"), "{transcript}");
    assert!(transcript.contains("bash: curl"), "{transcript}");
    assert!(!transcript.contains('\u{1b}'), "{transcript}");
    assert!(!transcript.contains("model-secret"), "{transcript}");
    assert!(!transcript.contains("cwdBearerSecret"), "{transcript}");
    assert!(!transcript.contains("prompt-secret"), "{transcript}");
    assert!(!transcript.contains("promptBearerSecret"), "{transcript}");
    assert!(!transcript.contains("bashBearerSecret"), "{transcript}");
    assert!(!transcript.contains("bash-secret"), "{transcript}");
    assert!(
        transcript.contains("<redacted>") || transcript.contains("[REDACTED]"),
        "{transcript}"
    );
}
