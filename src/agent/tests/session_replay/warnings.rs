use super::*;

#[test]
fn legacy_tool_history_warns_once_locally_without_changing_provider_context() {
    for legacy in [true, false] {
        let temp = tempfile::tempdir().unwrap();
        let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        let metadata = if legacy {
            json!({})
        } else {
            json!({"prompt_injection_protection": {"action": "not_assessed", "enforced": false}})
        };
        for (kind, payload) in [
            ("user_input", json!({"text": "Read files"})),
            (
                "tool_call",
                json!({"id": "read_1", "name": "read", "arguments": {}}),
            ),
            (
                "tool_result",
                json!({"call_id": "read_1", "result": {"tool_name": "read", "success": true, "content": "First historical receipt", "metadata": metadata}}),
            ),
            (
                "tool_call",
                json!({"id": "read_2", "name": "read", "arguments": {}}),
            ),
            (
                "tool_result",
                json!({"call_id": "read_2", "result": {"tool_name": "read", "success": true, "content": "Second historical receipt", "metadata": metadata}}),
            ),
            ("assistant_output", json!({"text": "Files read"})),
            ("turn_status", json!({"status": "complete"})),
        ] {
            session
                .append(&SessionEvent::new(
                    kind,
                    session.id().into(),
                    temp.path().into(),
                    payload,
                ))
                .unwrap();
        }
        let provider = ScriptedProvider::new(vec![text_done("Done")]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let preflight = agent
            .project_prompt_for_preflight("Continue", &session, None)
            .unwrap();
        let mut sink = CapturingOutputSink::default();
        agent
            .run_turn(
                &provider,
                AgentRunRequest {
                    session: Some(&session),
                    output_sink: Some(&mut sink),
                    ..run_request("Continue", temp.path())
                },
                None,
                false,
                Arc::new(AtomicU64::new(0)),
                Some(preflight),
            )
            .unwrap();
        assert_eq!(sink.outputs.iter().filter(|event| matches!(event,
            OutputEvent::Diagnostic { level, message }
                if level == "warning" && message.contains("without recorded prompt-injection policy")
        )).count(), usize::from(legacy));
        let requests = provider.requests();
        assert_eq!(requests[0].tool_results().len(), 2);
        assert_eq!(
            requests[0].tool_results()[0].output,
            "First historical receipt"
        );
        assert_eq!(
            requests[0].tool_results()[1].output,
            "Second historical receipt"
        );
        assert!(!format!("{:?}", requests[0]).contains("without recorded prompt-injection policy"));
    }
}
#[test]
fn provider_response_identity_warning_is_emitted_once_and_persisted() {
    use crate::providers::error::ResponseAttemptIdentity;

    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let identity = |attempt, reported_model: Option<&str>, outcome: &str| {
        ProviderEvent::ResponseIdentity(ResponseAttemptIdentity {
            schema_version: 1,
            provider: "openai-compatible".to_string(),
            attempt,
            requested_model: "requested-model".to_string(),
            provider_response_model: reported_model.map(str::to_string),
            request_id: None,
            outcome: outcome.to_string(),
            cache: None,
        })
    };
    let provider = ScriptedProvider::new(vec![vec![
        identity(1, None, "error"),
        identity(2, Some("reported\nmodel"), "success"),
        text("answer"),
        ProviderEvent::Done,
    ]]);
    let agent = AgentSession::new("requested-model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "prompt",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.text, "answer");
    let diagnostics = sink
        .outputs
        .iter()
        .filter_map(|event| match event {
            OutputEvent::Diagnostic { level, message } => Some((level, message)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].0, "warning");
    assert_eq!(
        diagnostics[0].1,
        "provider request recovered after 2 attempts; provider-reported model metadata differed from request metadata; requested model 'requested-model', reported model 'reported model'; observability signal only, not proof of model substitution"
    );

    let persisted = session
        .read_events()
        .unwrap()
        .into_iter()
        .filter(|event| {
            event.event_type == "diagnostic"
                && event.payload["category"] == "provider_response_identity"
        })
        .collect::<Vec<_>>();
    assert_eq!(persisted.len(), 1);
    assert_eq!(persisted[0].payload["level"], "warning");
    assert_eq!(persisted[0].payload["message"], diagnostics[0].1.as_str());
}

#[test]
fn session_persistence_warning_is_emitted_once_per_run() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = SessionBreakingProvider {
        session_path: session.path().to_path_buf(),
        response: "still runs".to_string(),
        requests: RecordedRequests::default(),
    };
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "prompt",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.text, "still runs");
    let warnings = sink
        .outputs
        .iter()
        .filter(|event| {
            matches!(
                event,
                OutputEvent::Diagnostic { level, message }
                    if level == "warning"
                        && message.contains("session persistence failed")
                        && message.contains("future resume may be incomplete")
            )
        })
        .count();
    assert_eq!(warnings, 1);
}

#[test]
fn session_metadata_failure_is_emitted_as_error_card_content() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    std::fs::create_dir_all(session.path().with_extension("metadata.json")).unwrap();
    crate::sessions::secure_test_session_root(session.path().parent().unwrap());
    let provider = ScriptedProvider::new(vec![text_done("still runs")]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "prompt",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.text, "still runs");
    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::Diagnostic { level, message }
            if level == "error"
                && message.contains("Session metadata update failed")
                && message.contains("Session events remain saved")
                && message.contains("Start a new session")
    )));
}

#[test]
fn session_replay_read_diagnostics_emit_local_warning_without_provider_leak() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("safe").unwrap();
    let previous_user = SessionEvent::new(
        "user_input",
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"text":"previous user text"}),
    );
    let previous_assistant = SessionEvent::new(
        "assistant_output",
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"text":"previous assistant text"}),
    );
    std::fs::create_dir_all(session.path().parent().unwrap()).unwrap();
    std::fs::write(
        session.path(),
        format!(
            "{}\n{{\"access_token\":\"MALFORMED_LEAK_MARKER\",\n{}\n{{\"event_type\":\"truncated\"\n",
            serde_json::to_string(&previous_user).unwrap(),
            serde_json::to_string(&previous_assistant).unwrap()
        ),
    )
    .unwrap();
    crate::sessions::secure_test_session_root(session.path().parent().unwrap());
    let provider = ScriptedProvider::new(vec![text_done("done")]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "current prompt",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    let request_debug = format!("{:?}", requests[0]);
    assert!(request_debug.contains("previous user text"));
    assert!(request_debug.contains("previous assistant text"));
    assert!(request_debug.contains("current prompt"));
    let diagnostic_messages = sink
        .outputs
        .iter()
        .filter_map(|event| match event {
            OutputEvent::Diagnostic { level, message } if level == "warning" => {
                Some(message.as_str())
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(
        diagnostic_messages
            .iter()
            .any(|message| message.contains("session replay") && message.contains("2"))
    );
    for forbidden in [
        "MALFORMED_LEAK_MARKER",
        "failed to parse",
        "line 2",
        "line 4",
        "session replay",
    ] {
        assert!(
            !request_debug.contains(forbidden),
            "request leaked {forbidden}"
        );
    }
}
