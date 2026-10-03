use super::*;

#[test]
fn cancellation_after_text_delta_flushes_pending_assistant_chunk_to_session() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let provider = ActiveCancelingProvider::new(Arc::clone(&cancel), 100);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                initial_instructions: &[],
                prompt: "stream forever",
                prompt_origin: crate::output::UserPromptOrigin::User,
                effective_prompt: None,
                tools: None,
                hooks: None,
                session: Some(&session),
                cwd: temp.path(),
                output_sink: None,
                cancellation: AgentCancellation::new(cancel),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
                continuation_auto_compaction_policy: None,
            },
        )
        .unwrap_err();

    assert!(is_run_canceled(&error));
    let events = session.read_events().unwrap();
    assert_eq!(assistant_chunk_text(&events), "chunk-0");
    assert!(
        events
            .iter()
            .all(|event| event.event_type != "assistant_output")
    );
    let turn_statuses = events
        .iter()
        .filter(|event| event.event_type == "turn_status")
        .collect::<Vec<_>>();
    assert_eq!(turn_statuses.len(), 1);
    let turn_status = turn_statuses[0];
    assert_eq!(turn_status.payload["status"], "cancelled");
    assert_eq!(turn_status.payload["assistant_text"], "chunk-0");
    assert!(turn_status.payload.get("error_summary").is_none());
}

#[test]
fn provider_stream_auto_continue_totals_include_failed_request_usage() {
    struct ReportedUsageProvider(AutoContinueProvider);
    impl Provider for ReportedUsageProvider {
        fn stream_cancellable(
            &self,
            request: ProviderRequest,
            cancellation: &AgentCancellation,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            on_event(ProviderEvent::Usage(Usage {
                input: 40,
                output: 2,
                total: 123,
                ..Usage::default()
            }))?;
            self.0.stream_cancellable(request, cancellation, on_event)
        }
    }
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = ReportedUsageProvider(AutoContinueProvider::new(vec![
        AutoContinueStep::TextThenEligibleTimeout("partial "),
        AutoContinueStep::TextThenDone("done"),
    ]));
    let output = AgentSession::new("model", &[], &SkillDiscovery::default())
        .run_print_with_tools_streaming_output(
            &provider,
            "recover",
            None,
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap();
    assert_eq!(output.text, "partial done");
    assert!(output.recovered_incomplete_stream);
    assert_eq!(output.total_tokens, Some(246));
    assert_eq!(provider.0.requests().len(), 2);
}

#[test]
fn provider_stream_auto_continue_recovers_once_without_failed_status() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = AutoContinueProvider::new(vec![
        AutoContinueStep::TextThenEligibleTimeout("partial "),
        AutoContinueStep::TextThenDone("done"),
    ]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "will recover",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.text, "partial done");
    assert!(output.recovered_incomplete_stream);
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    let continuation_items = requests[1].conversation_items();
    assert!(continuation_items.windows(2).any(|pair| matches!(
        (&pair[0], &pair[1]),
        (
            ProviderConversationItem::Message(assistant),
            ProviderConversationItem::Message(user),
        ) if assistant.role == crate::providers::MessageRole::Assistant
            && assistant.content == "partial "
            && user.role == crate::providers::MessageRole::User
            && user.content == "Continue"
    )));
    let events = session.read_events().unwrap();
    assert_eq!(assistant_chunk_text(&events), "partial done");
    assert!(!events.iter().any(|event| event.event_type == "turn_status"));
    assert!(
        !events.iter().any(|event| {
            event.event_type == "user_input" && event.payload["text"] == "Continue"
        })
    );
    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::AutomaticUserPrompt { text } if text == "Continue"
    )));
    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::Diagnostic { level, message }
            if level == "info" && message.contains("ended before completion")
    )));
    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::Diagnostic { level, message }
            if level == "info" && message.contains("auto-continuing once")
    )));
}

#[test]
fn incomplete_stream_cancellation_wins_before_ephemeral_continue() {
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let provider = CancelingIncompleteProvider {
        cancel: Arc::clone(&cancel),
        requests: RecordedRequests::default(),
    };
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                session: Some(&session),
                output_sink: Some(&mut sink),
                cancellation: AgentCancellation::new(cancel),
                ..run_request("cancel recovery", temp.path())
            },
        )
        .unwrap_err();

    assert!(is_run_canceled(&error));
    assert_eq!(provider.requests.snapshot().len(), 1);
    assert!(
        !sink
            .outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::AutomaticUserPrompt { .. }))
    );
    let events = session.read_events().unwrap();
    assert!(events.iter().any(|event| {
        event.event_type == "turn_status" && event.payload["status"] == "cancelled"
    }));
    assert!(
        !events.iter().any(|event| {
            event.event_type == "user_input" && event.payload["text"] == "Continue"
        })
    );
}

#[test]
fn provider_stream_auto_continue_completed_tool_progress_blocks_recovery() {
    for step in [
        AutoContinueStep::TextThenToolThenEligibleTimeout,
        AutoContinueStep::TextThenFunctionItemThenEligibleTimeout,
    ] {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let provider = AutoContinueProvider::new(vec![step]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let error = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "will not recover",
                None,
                Some(&session),
                temp.path(),
                None,
            )
            .unwrap_err();

        assert!(
            error
                .to_string()
                .contains("provider stream no semantic progress before timeout")
        );
        assert_eq!(provider.requests().len(), 1);
        let events = session.read_events().unwrap();
        let failed = events
            .iter()
            .filter(|event| {
                event.event_type == "turn_status" && event.payload["status"] == "failed"
            })
            .count();
        assert_eq!(failed, 1);
    }
}

#[test]
fn provider_stream_auto_continue_hidden_tool_progress_recovers_without_execution() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = AutoContinueProvider::new(vec![
        AutoContinueStep::TextThenHiddenToolProgressTimeout,
        AutoContinueStep::TextThenDone("done"),
    ]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "will recover hidden progress",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.text, "done");
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert!(matches!(
        requests[1].conversation_items().last(),
        Some(ProviderConversationItem::Message(user))
            if user.role == crate::providers::MessageRole::User
                && user.content == "Continue"
    ));
    assert!(
        !output
            .tool_results
            .iter()
            .any(|result| result.tool_name == "read")
    );
    assert!(
        !session.read_events().unwrap().iter().any(|event| {
            event.event_type == "user_input" && event.payload["text"] == "Continue"
        })
    );
    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::AutomaticUserPrompt { text } if text == "Continue"
    )));
}

#[test]
fn openai_body_error_after_partial_tool_arguments_recovers_ephemerally() {
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let transport = OpenAiPartialToolBodyErrorTransport::new();
    let requests = transport.requests_handle();
    let provider = OpenAiCompatibleProvider::custom(
        "custom",
        "model",
        None,
        "https://example.invalid/v1",
        false,
        transport,
    );
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "recover body error",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.text, "done");
    assert!(output.recovered_incomplete_stream);
    assert!(output.tool_results.is_empty());
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let continuation = requests[1].body.to_string();
    assert!(continuation.contains("Continue"));
    assert!(!continuation.contains("UNSAFE_PARTIAL_MARKER"));
    drop(requests);

    let events = session.read_events().unwrap();
    assert!(!events.iter().any(|event| event.event_type == "tool_call"));
    assert!(
        !events.iter().any(|event| {
            event.event_type == "user_input" && event.payload["text"] == "Continue"
        })
    );
    assert!(
        !serde_json::to_string(&events)
            .unwrap()
            .contains("UNSAFE_PARTIAL_MARKER")
    );
    assert!(events.iter().any(|event| {
        event.event_type == "diagnostic"
            && event.payload["message"]
                .as_str()
                .is_some_and(|message| message.contains("partial tool-call progress observed"))
    }));
    let replay = crate::context::build_conversation_replay(Some(&session)).unwrap();
    let replay_debug = format!("{:?}", replay.items);
    assert!(replay_debug.contains("recover body error"));
    assert!(replay_debug.contains("done"));
    assert!(!replay_debug.contains("Continue"));
    assert!(!replay_debug.contains("UNSAFE_PARTIAL_MARKER"));
    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::AutomaticUserPrompt { text } if text == "Continue"
    )));
}

#[test]
fn anthropic_pending_tool_message_stop_retries_once_then_records_provider_stream_trace() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let transport = AnthropicPendingToolMessageStopTransport::new();
    let requests = transport.requests_handle();
    let provider = AnthropicProvider::new("claude-test", "secret", transport);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "trace pending tool",
            None,
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap_err();
    let error = error.to_string();

    assert!(error.contains("incomplete tool_use"), "{error}");
    assert!(error.contains("unsafe tool-call progress"), "{error}");
    assert_eq!(requests.lock().unwrap().len(), 2);
    let events = session.read_events().unwrap();
    let event_types = events
        .iter()
        .map(|event| event.event_type.as_str())
        .collect::<Vec<_>>();
    assert!(event_types.contains(&"user_input"));
    assert!(event_types.contains(&"turn_status"));
    assert!(event_types.contains(&"provider_stream_trace"));
    assert!(event_types.contains(&"abort_recovery"));
    assert!(!event_types.contains(&"tool_call"));
    assert!(!event_types.contains(&"provider_response_item"));
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "user_input")
            .count(),
        1
    );
    let turn_status_index = event_types
        .iter()
        .position(|kind| *kind == "turn_status")
        .unwrap();
    let trace_index = event_types
        .iter()
        .position(|kind| *kind == "provider_stream_trace")
        .unwrap();
    let recovery_index = event_types
        .iter()
        .position(|kind| *kind == "abort_recovery")
        .unwrap();
    assert!(turn_status_index < trace_index && trace_index < recovery_index);
    let trace = &events[trace_index].payload;
    assert_eq!(trace["provider"], "anthropic");
    assert_eq!(trace["failure_context"], "message_stop");
    assert_eq!(trace["message_delta_stop_reason"], "tool_use");
    assert_eq!(
        trace["recent_events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|event| event["event_type"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec![
            "content_block_start",
            "content_block_delta",
            "message_delta",
            "message_stop"
        ]
    );
    let pending = &trace["pending_tools"][0];
    assert_eq!(pending["index"], 1);
    assert_eq!(pending["id"], "toolu_trace_full_id");
    assert_eq!(pending["name"], "read");
    assert_eq!(pending["argument_bytes"], 13);
    let hash = pending["argument_sha256"].as_str().unwrap();
    assert_eq!(hash.len(), 64);
    assert!(
        hash.chars()
            .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
    );
    let serialized = serde_json::to_string(trace).unwrap();
    assert!(!serialized.contains("/tmp"));
    assert!(!serialized.contains(r#"{\"path\":\"/tmp"#));

    let replay = crate::context::build_conversation_replay(Some(&session)).unwrap();
    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User
                && message.content == "trace pending tool"
    )));
    let replay_debug = format!("{replay:?}");
    assert!(!replay_debug.contains("Session recovery summary for failed historical turn"));
    assert!(!replay_debug.contains("Abort recovery facts"));
    assert!(replay.replay_diagnostics.iter().any(|diagnostic| {
        diagnostic.contains("without_recovery_summary unsafe_tool_call_progress=true")
    }));
}

#[test]
fn unsafe_tool_call_replay_preserves_completed_pre_failure_session_replay_items() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let append = |event_type: &str, payload: serde_json::Value| {
        session
            .append(&SessionEvent::new(
                event_type,
                session.id().to_string(),
                temp.path().to_path_buf(),
                payload,
            ))
            .unwrap();
    };

    append("user_input", json!({"text":"inspect file before bad tool"}));
    append("assistant_chunk", json!({"text":"I will inspect first."}));
    append(
        "tool_call",
        json!({"id":"call_1","name":"read","arguments":{"path":"file.txt"}}),
    );
    append(
        "tool_result",
        json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"file body"}}),
    );
    append(
        "turn_status",
        json!({"status":"failed","assistant_text":""}),
    );
    append(
        "abort_recovery",
        json!({
            "observed_reasoning_delta": true,
            "unsafe_tool_call_progress": true,
            "reasoning_preview": "private repair preview",
            "partial_tool_call_summary": "partial invalid tool call omitted"
        }),
    );

    let replay = crate::context::build_conversation_replay(Some(&session)).unwrap();

    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User
                && message.content == "inspect file before bad tool"
    )));
    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::Assistant
                && message.content == "I will inspect first."
    )));
    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::ResponseItem(value)
            if value.get("type").and_then(serde_json::Value::as_str) == Some("function_call")
                && value.get("call_id").and_then(serde_json::Value::as_str) == Some("call_1")
                && value.get("name").and_then(serde_json::Value::as_str) == Some("read")
    )));
    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::ToolResult(ProviderToolResult {
            call_id,
            tool_name: _,
            success: _,
            output,
            ..
        }) if call_id == "call_1" && output == "file body"
    )));
    let replay_debug = format!("{replay:?}");
    assert!(!replay_debug.contains("Session recovery summary for failed historical turn"));
    assert!(!replay_debug.contains("Abort recovery facts"));
    assert!(!replay_debug.contains("partial invalid tool call omitted"));
    assert!(replay.replay_diagnostics.iter().any(|diagnostic| {
        diagnostic.contains("without_recovery_summary unsafe_tool_call_progress=true")
    }));
}

#[test]
fn provider_stream_auto_continue_retry_cap_records_one_final_failure() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = AutoContinueProvider::new(vec![
        AutoContinueStep::TextThenEligibleTimeout("partial one "),
        AutoContinueStep::TextThenEligibleTimeout("partial two"),
    ]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "will fail once after recovery",
            None,
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap_err();

    assert!(
        error
            .to_string()
            .contains("provider stream no semantic progress before timeout")
    );
    assert_eq!(provider.requests().len(), 2);
    let events = session.read_events().unwrap();
    let failed = events
        .iter()
        .filter(|event| event.event_type == "turn_status" && event.payload["status"] == "failed")
        .collect::<Vec<_>>();
    assert_eq!(failed.len(), 1);
    assert_eq!(
        failed[0].payload["assistant_text"],
        "partial one partial two"
    );
}

#[test]
fn provider_error_without_text_records_failed_terminal_status_for_replay() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = FailingProvider { events: vec![] };
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "reasoning-only failure objective",
            None,
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap_err();

    assert_eq!(error.to_string(), "provider broke");
    let events = session.read_events().unwrap();
    let turn_status = events
        .iter()
        .find(|event| event.event_type == "turn_status")
        .unwrap();
    assert_eq!(turn_status.payload["status"], "failed");
    assert_eq!(turn_status.payload["assistant_text"], "");

    let replay = crate::context::build_conversation_replay(Some(&session)).unwrap();
    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User
                && message.content == "reasoning-only failure objective"
    )));
}

#[test]
fn provider_error_after_reasoning_delta_records_abort_recovery_without_raw_tool_args() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = FailingProvider {
        events: vec![ProviderEvent::ReasoningSummaryDelta(
            "consider sk-1234567890abcdef".to_string(),
        )],
    };
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "recover reasoning",
            None,
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap_err();

    assert_eq!(error.to_string(), "provider broke");
    let events = session.read_events().unwrap();
    let recovery = events
        .iter()
        .find(|event| event.event_type == "abort_recovery")
        .unwrap();
    assert_eq!(recovery.payload["observed_reasoning_delta"], true);
    assert_eq!(recovery.payload["unsafe_tool_call_progress"], false);
    assert!(!recovery.payload.to_string().contains("sk-1234567890abcdef"));

    let replay = crate::context::build_conversation_replay(Some(&session)).unwrap();
    let replay_debug = format!("{replay:?}");
    assert!(replay_debug.contains("Abort recovery facts"));
    assert!(!replay_debug.contains("sk-1234567890abcdef"));
}

#[test]
fn provider_error_after_text_records_failed_terminal_status_for_replay() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = FailingProvider {
        events: vec![text("partial before error")],
    };
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "will fail",
            None,
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap_err();

    assert_eq!(error.to_string(), "provider broke");
    let events = session.read_events().unwrap();
    assert_eq!(assistant_chunk_text(&events), "partial before error");
    let turn_status = events
        .iter()
        .find(|event| event.event_type == "turn_status")
        .unwrap();
    assert_eq!(turn_status.payload["status"], "failed");
    assert_eq!(
        turn_status.payload["assistant_text"],
        "partial before error"
    );

    let replay = crate::context::build_conversation_replay(Some(&session)).unwrap();
    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::Assistant
                && message.content == "partial before error"
    )));
}
