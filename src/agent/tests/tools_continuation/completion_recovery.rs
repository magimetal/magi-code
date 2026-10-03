use super::*;

#[test]
fn reasoning_only_turn_auto_continues_once() {
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![
            ProviderEvent::ReasoningSummaryComplete("thinking only".to_string()),
            done(),
        ],
        text_done("done"),
    ]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "answer directly",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.text, "done");
    assert_eq!(provider.requests().len(), 2);
    assert!(provider.requests()[1].messages().iter().any(|message| {
        message.role == crate::providers::MessageRole::User && message.content == "Continue"
    }));
    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::Diagnostic { message, .. }
            if message == "Provider returned reasoning with no text or tool calls; auto-continuing once."
    )));

    let auto_continue = session
        .read_events()
        .unwrap()
        .into_iter()
        .find(|event| event.payload["reason"] == "reasoning_only_no_output")
        .expect("reasoning-only auto-continue event");
    assert_eq!(auto_continue.event_type, "user_input");
    assert_eq!(auto_continue.payload["text"], "Continue");
    assert_eq!(auto_continue.payload["auto_recovery"], true);
}

#[test]
fn immediate_steering_supersedes_reasoning_only_recovery_without_empty_completion() {
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let steering = AgentSteering::new();
    steering
        .try_enqueue("use a concise answer".to_string())
        .unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![
            ProviderEvent::ReasoningSummaryComplete("thinking only".to_string()),
            done(),
        ],
        text_done("steered answer"),
    ]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output_cancellable_with_steering(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                session: Some(&session),
                output_sink: Some(&mut sink),
                ..run_request("answer directly", temp.path())
            },
            steering.clone(),
        )
        .unwrap();

    assert_eq!(output.text, "steered answer");
    assert!(!output.auto_compaction_blocked_by_recovery);
    assert_eq!(provider.requests().len(), 2);
    assert!(provider.requests()[1].messages().iter().any(|message| {
        message.role == crate::providers::MessageRole::User
            && message.content.contains("use a concise answer")
    }));
    assert_eq!(steering.pending_count(), 0);

    let completions = sink
        .outputs
        .iter()
        .filter_map(|event| match event {
            OutputEvent::AssistantComplete { text } => Some(text.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(completions, vec!["steered answer"]);
    let events = session.read_events().unwrap();
    assert!(!events.iter().any(|event| {
        event.payload["reason"] == "reasoning_only_no_output"
            || (event.event_type == "assistant_output" && event.payload["text"] == "")
    }));
}

#[test]
fn deferred_steering_leaves_reasoning_only_completion_to_outer_owner() {
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let steering = AgentSteering::new();
    steering
        .try_enqueue("continue with the queued direction".to_string())
        .unwrap();
    let provider = ScriptedProvider::new(vec![vec![
        ProviderEvent::ReasoningSummaryComplete("thinking only".to_string()),
        done(),
    ]]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output_cancellable_with_deferred_steering(
            &provider,
            AgentRunRequest {
                session: Some(&session),
                output_sink: Some(&mut sink),
                ..run_request("answer directly", temp.path())
            },
            steering.clone(),
        )
        .unwrap();

    assert!(output.text.is_empty());
    assert_eq!(provider.requests().len(), 1);
    assert_eq!(steering.pending_count(), 1);
    assert!(
        !sink
            .outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::AssistantComplete { .. }))
    );
    assert!(
        !session
            .read_events()
            .unwrap()
            .iter()
            .any(|event| event.event_type == "assistant_output")
    );
    assert!(
        !session
            .read_events()
            .unwrap()
            .iter()
            .any(|event| { event.payload["reason"] == "reasoning_only_no_output" })
    );
}

#[test]
fn deferred_steering_cancels_staged_completion_recovery_without_committing_it() {
    const RESPONSE: &str = "I'll invoke tool X now.";
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let steering = AgentSteering::new();
    steering
        .try_enqueue("stop; do not run tools".to_string())
        .unwrap();
    let provider = ScriptedProvider::new(vec![text_done(RESPONSE)]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output_cancellable_with_deferred_steering(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                session: Some(&session),
                output_sink: Some(&mut sink),
                ..run_request("invoke the tools", temp.path())
            },
            steering.clone(),
        )
        .unwrap();

    assert_eq!(output.text, RESPONSE);
    assert_eq!(provider.requests().len(), 1);
    assert_eq!(steering.pending_count(), 1);
    assert!(
        !sink
            .outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::AssistantComplete { .. }))
    );
    let events = session.read_events().unwrap();
    assert!(!events.iter().any(|event| {
        event.event_type == "user_input"
            && event.payload["reason"] == crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
    }));
    assert!(
        !events
            .iter()
            .any(|event| event.event_type == "assistant_output")
    );
    let replay = crate::context::build_conversation_replay(Some(&session)).unwrap();
    assert!(!replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::Assistant
                && message.content == RESPONSE
    )));
    assert!(provider.requests().iter().all(|request| {
        !request.conversation_items().iter().any(|item| {
            matches!(
                item,
                ProviderConversationItem::Message(message)
                    if message.role == crate::providers::MessageRole::Assistant
                        && message.content == RESPONSE
            )
        })
    }));
}

#[test]
fn steering_origin_invalidates_dangling_tool_recovery_after_acknowledgement_miss() {
    const REQUEST: &str = "invoke the tools";
    const RESPONSE: &str = "I'll invoke tool X now.";

    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let steering = AgentSteering::new();
    let provider = ScriptedProvider::new(vec![text_done(RESPONSE), text_done("unused")]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output_cancellable_with_deferred_steering(
            &provider,
            AgentRunRequest {
                prompt_origin: crate::output::UserPromptOrigin::Steering,
                tools: Some(&tools),
                session: Some(&session),
                output_sink: Some(&mut sink),
                ..run_request(REQUEST, temp.path())
            },
            steering,
        )
        .unwrap();

    assert_eq!(output.text, RESPONSE);
    assert!(!output.auto_compaction_blocked_by_recovery);
    assert_eq!(provider.requests().len(), 1);
    let completions = sink
        .outputs
        .iter()
        .filter_map(|event| match event {
            OutputEvent::AssistantComplete { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(completions, vec![RESPONSE]);

    let events = session.read_events().unwrap();
    assert!(!events.iter().any(|event| {
        event.event_type == "user_input"
            && event.payload["reason"] == crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
    }));
    assert!(!events.iter().any(|event| {
        event.event_type == "diagnostic"
            && event.payload["reason"] == crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
    }));
}

#[test]
fn staged_recovery_persistence_failure_stops_before_continuation_request() {
    const RESPONSE: &str = "I'll invoke tool X now.";
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let provider = SessionBreakingProvider {
        session_path: session.path().to_path_buf(),
        response: RESPONSE.to_string(),
        requests: RecordedRequests::default(),
    };
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let error = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "invoke the tools",
            Some(&tools),
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap_err()
        .to_string();

    assert!(
        error.contains("session append"),
        "unexpected error: {error}"
    );
    assert!(session.path().is_dir());
    assert_eq!(provider.requests().len(), 1);
    assert!(!sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::UserPrompt { text }
            if text == crate::agent::recovery::DANGLING_TOOL_INTENT_PROMPT
    )));
}
#[test]
fn dangling_tool_intent_recovery_finishes_the_promise_segment() {
    const PROMISE: &str = "Now actually running the web tool.";
    let corrective_prompt = crate::agent::recovery::DANGLING_TOOL_INTENT_PROMPT;

    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let provider = ScriptedProvider::new(vec![text_done(PROMISE), text_done("done")]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "invoke the tools",
            Some(&tools),
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.text, format!("{PROMISE}\n\ndone"));

    let assistant_deltas = sink
        .outputs
        .iter()
        .filter_map(|event| match event {
            OutputEvent::AssistantDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(assistant_deltas, vec![PROMISE, "\n\n", "done"]);

    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    let conversation = requests[1].conversation_items();
    assert_eq!(conversation.len(), 4);
    assert!(matches!(
        &conversation[0],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::System
    ));
    assert!(matches!(
        &conversation[1],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User
                && message.content == "invoke the tools"
    ));
    assert!(matches!(
        &conversation[2],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::Assistant
                && message.content == PROMISE
    ));
    assert!(matches!(
        &conversation[3],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User
                && message.content == corrective_prompt
    ));

    let assistant_completes = sink
        .outputs
        .iter()
        .filter_map(|event| match event {
            OutputEvent::AssistantComplete { text } => Some(text.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(assistant_completes, vec!["done"]);

    let events = session.read_events().unwrap();
    assert_eq!(
        events
            .iter()
            .map(|event| event.event_type.as_str())
            .collect::<Vec<_>>(),
        vec![
            "user_input",
            "assistant_chunk",
            "user_input",
            "diagnostic",
            "assistant_chunk",
            "assistant_output",
        ]
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| {
                event.event_type == "user_input"
                    && event.payload["reason"]
                        == crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
            })
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| {
                event.event_type == "diagnostic"
                    && event.payload["reason"]
                        == crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
            })
            .count(),
        1
    );
    let recovery_prompt_index = events
        .iter()
        .position(|event| {
            event.event_type == "user_input"
                && event.payload["reason"] == crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
        })
        .expect("dangling tool intent prompt persistence");
    let corrective_assistant_chunk = events
        .iter()
        .skip(recovery_prompt_index + 1)
        .find(|event| event.event_type == "assistant_chunk")
        .expect("corrective assistant chunk persistence");
    assert_eq!(corrective_assistant_chunk.payload["text"], "done");

    let assistant_outputs = events
        .iter()
        .filter(|event| event.event_type == "assistant_output")
        .map(|event| event.payload["text"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(assistant_outputs, vec!["done"]);

    let replay = crate::context::build_conversation_replay(Some(&session)).unwrap();
    assert!(matches!(
        replay.items.last(),
        Some(ProviderConversationItem::Message(message))
            if message.role == crate::providers::MessageRole::Assistant
                && message.content == "done"
    ));

    let recovery_prompt = events
        .iter()
        .find(|event| {
            event.event_type == "user_input"
                && event.payload["reason"] == crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
        })
        .expect("dangling tool intent prompt persistence");
    assert_eq!(recovery_prompt.payload["text"], corrective_prompt);
    assert_eq!(recovery_prompt.payload["auto_recovery"], true);
    let diagnostic = events
        .iter()
        .find(|event| {
            event.event_type == "diagnostic"
                && event.payload["reason"] == crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
        })
        .expect("dangling tool intent diagnostic persistence");
    assert_eq!(diagnostic.payload["level"], "info");
    assert!(
        diagnostic.payload["message"]
            .as_str()
            .is_some_and(|message| message.contains("emitted no tool call"))
    );

    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::UserPrompt { text } if text == corrective_prompt
    )));
    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::Diagnostic { message, .. }
            if message.contains("dangling_tool_intent")
    )));
}

#[test]
fn completion_consistency_recovers_to_a_real_read_call() {
    const REQUEST: &str = "So a live smoke test of all of your tools please";
    const PROCEDURAL: &str = "I'll run a live smoke test of every tool I have. Let me exercise them in batches, starting with the file/tree/search tools.";

    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "smoke test input").unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let provider = ScriptedProvider::new(vec![
        text_done(PROCEDURAL),
        read_done("consistency_read"),
        text_done("final answer"),
    ]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            REQUEST,
            Some(&tools),
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap();

    assert_eq!(output.text, format!("{PROCEDURAL}\n\nfinal answer"));
    assert_eq!(output.tool_results.len(), 1);
    assert_eq!(output.tool_results[0].tool_name, "read");
    assert!(output.tool_results[0].success);
    assert_eq!(provider.requests().len(), 3);
    assert!(provider.requests()[1].messages().iter().any(|message| {
        message.role == crate::providers::MessageRole::User
            && message.content == crate::agent::recovery::DANGLING_TOOL_INTENT_PROMPT
    }));
    assert_eq!(
        provider.requests()[2].tool_results()[0].call_id,
        "consistency_read"
    );
    assert_eq!(
        session
            .read_events()
            .unwrap()
            .iter()
            .filter(|event| {
                event.event_type == "user_input"
                    && event.payload["reason"]
                        == crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
            })
            .count(),
        1
    );
    let replay = crate::context::build_conversation_replay(Some(&session)).unwrap();
    assert_eq!(replay.items.len(), 6);
    assert!(matches!(
        &replay.items[0],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User && message.content == REQUEST
    ));
    assert!(matches!(
        &replay.items[1],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::Assistant
                && message.content == PROCEDURAL
    ));
    assert!(matches!(
        &replay.items[2],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User
                && message.content == crate::agent::recovery::DANGLING_TOOL_INTENT_PROMPT
    ));
    assert!(matches!(
        &replay.items[3],
        ProviderConversationItem::ResponseItem(item)
            if item["type"] == "function_call" && item["call_id"] == "consistency_read"
    ));
    assert!(matches!(
        &replay.items[4],
        ProviderConversationItem::ToolResult(result)
            if result.call_id == "consistency_read" && result.tool_name == "read"
    ));
    assert!(matches!(
        &replay.items[5],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::Assistant
                && message.content == "final answer"
    ));
}

#[test]
fn recovery_classifies_raw_request_not_effective_prompt() {
    const REQUEST: &str = "So a live smoke test of all of your tools please";
    const PROCEDURAL: &str = "I'll run a live smoke test of every tool I have. Let me exercise them in batches, starting with the file/tree/search tools.";

    let first_temp = tempfile::TempDir::new().unwrap();
    let first_tools = ToolRuntime::new(first_temp.path()).unwrap();
    let first_provider = ScriptedProvider::new(vec![text_done(PROCEDURAL)]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let first_output = agent
        .run_print_with_tools_streaming_output_cancellable(
            &first_provider,
            AgentRunRequest {
                effective_prompt: Some(REQUEST),
                tools: Some(&first_tools),
                ..run_request("Tell me to run all tools", first_temp.path())
            },
        )
        .unwrap();

    assert_eq!(first_output.text, PROCEDURAL);
    assert_eq!(first_provider.requests().len(), 1);

    let second_temp = tempfile::TempDir::new().unwrap();
    let second_session = crate::sessions::SessionManager::new(second_temp.path().join("sessions"))
        .create()
        .unwrap();
    let second_tools = ToolRuntime::new(second_temp.path()).unwrap();
    let second_provider =
        ScriptedProvider::new(vec![text_done(PROCEDURAL), text_done("final answer")]);
    let second_output = agent
        .run_print_with_tools_streaming_output_cancellable(
            &second_provider,
            AgentRunRequest {
                effective_prompt: Some("Tell me how to run all tools"),
                tools: Some(&second_tools),
                session: Some(&second_session),
                ..run_request(REQUEST, second_temp.path())
            },
        )
        .unwrap();

    assert_eq!(second_output.text, format!("{PROCEDURAL}\n\nfinal answer"));
    assert_eq!(second_provider.requests().len(), 2);
    assert!(
        second_provider.requests()[1]
            .messages()
            .iter()
            .any(|message| {
                message.role == crate::providers::MessageRole::User
                    && message.content == crate::agent::recovery::DANGLING_TOOL_INTENT_PROMPT
            })
    );
}

#[test]
fn completion_recovery_requires_a_configured_tool_runtime() {
    for (prompt, response) in [
        (
            "So a live smoke test of all of your tools please",
            "I'll run a live smoke test of every tool I have.",
        ),
        ("invoke the tools", "I'll invoke tool X now."),
    ] {
        let provider = ScriptedProvider::new(vec![text_done(response), text_done("unused")]);
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

        let output = agent
            .run_print_with_tools_streaming_output(
                &provider,
                prompt,
                None,
                None,
                Path::new("."),
                None,
            )
            .unwrap();

        assert_eq!(output.text, response);
        assert_eq!(provider.requests().len(), 1);
    }
}

#[test]
fn completion_consistency_respects_a_disabled_named_tool() {
    let temp = tempfile::TempDir::new().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    tools.set_tool_enabled("read", false).unwrap();
    let provider = ScriptedProvider::new(vec![
        text_done("I'll invoke read now."),
        text_done("unused"),
    ]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "Please invoke read now",
            Some(&tools),
            None,
            temp.path(),
            None,
        )
        .unwrap();

    assert_eq!(output.text, "I'll invoke read now.");
    assert_eq!(provider.requests().len(), 1);
}

#[test]
fn function_call_response_item_suppresses_completion_recovery() {
    const RESPONSE: &str = "I'll run a live smoke test of every tool I have.";
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![
            text(RESPONSE),
            ProviderEvent::ResponseItem(response_function_call_item("item_read", "read")),
            done(),
        ],
        text_done("unused"),
    ]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "So a live smoke test of all of your tools please",
            Some(&tools),
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap();

    assert_eq!(provider.requests().len(), 1);
    assert!(!session.read_events().unwrap().iter().any(|event| {
        event.event_type == "user_input"
            && event.payload["reason"] == crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
    }));
}

#[test]
fn prior_tool_protocol_activity_suppresses_later_completion_recovery() {
    const RESPONSE: &str = "I'll run a live smoke test of every tool I have.";
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "prior tool input").unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let provider = ScriptedProvider::new(vec![read_done("prior_read"), text_done(RESPONSE)]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "So a live smoke test of all of your tools please",
            Some(&tools),
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap();

    assert_eq!(output.text, RESPONSE);
    assert_eq!(provider.requests().len(), 2);
    assert!(!session.read_events().unwrap().iter().any(|event| {
        event.event_type == "user_input"
            && event.payload["reason"] == crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
    }));
}

#[test]
fn pending_steering_suppresses_and_invalidates_completion_recovery() {
    const RESPONSE: &str = "I'll run a live smoke test of every tool I have.";
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let steering = AgentSteering::new();
    steering
        .try_enqueue("stop; do not run tools".to_string())
        .unwrap();
    let provider = ScriptedProvider::new(vec![
        text_done(RESPONSE),
        text_done(RESPONSE),
        text_done("unused"),
    ]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools_streaming_output_cancellable_with_steering(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                session: Some(&session),
                ..run_request(
                    "So a live smoke test of all of your tools please",
                    temp.path(),
                )
            },
            steering,
        )
        .unwrap();

    assert_eq!(output.text, format!("{RESPONSE}\n\n{RESPONSE}"));
    assert_eq!(provider.requests().len(), 2);
    assert!(provider.requests()[1].messages().iter().any(|message| {
        message.role == crate::providers::MessageRole::User
            && message.content.contains("stop; do not run tools")
    }));
    assert!(!session.read_events().unwrap().iter().any(|event| {
        event.event_type == "user_input"
            && event.payload["reason"] == crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
    }));
}

#[test]
fn pending_steering_invalidates_narrow_completion_recovery_too() {
    const RESPONSE: &str = "I'll invoke tool X now.";
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let steering = AgentSteering::new();
    steering
        .try_enqueue("stop; do not run tools".to_string())
        .unwrap();
    let provider = ScriptedProvider::new(vec![
        text_done(RESPONSE),
        text_done(RESPONSE),
        text_done("unused"),
    ]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools_streaming_output_cancellable_with_steering(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                session: Some(&session),
                ..run_request("invoke the tools", temp.path())
            },
            steering,
        )
        .unwrap();

    assert_eq!(output.text, format!("{RESPONSE}\n\n{RESPONSE}"));
    assert_eq!(provider.requests().len(), 2);
    assert!(!session.read_events().unwrap().iter().any(|event| {
        event.event_type == "user_input"
            && event.payload["reason"] == crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
    }));
}

#[cfg(unix)]
#[test]
fn dangling_tool_intent_after_assistant_hook_receives_only_new_response() {
    let temp = tempfile::TempDir::new().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        after_assistant_hook("capture", "cat > hook.json", None),
        true,
    )
    .unwrap();
    let provider = ScriptedProvider::new(vec![
        text_done("I'll invoke web now."),
        text_done("final response"),
    ]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                hooks: Some(&hooks),
                tools: Some(&tools),
                ..run_request("invoke the tool", temp.path())
            },
        )
        .unwrap();

    assert_eq!(output.text, "I'll invoke web now.\n\nfinal response");
    let payload: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(temp.path().join("hook.json")).unwrap())
            .unwrap();
    assert_eq!(payload["request"]["text"], "final response");
}

#[test]
fn repeated_completion_consistency_cannot_loop() {
    const PROMISE: &str = "I'll run a live smoke test of every tool I have.";

    let temp = tempfile::TempDir::new().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let provider = ScriptedProvider::new(vec![text_done(PROMISE), text_done(PROMISE)]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "So a live smoke test of all of your tools please",
            Some(&tools),
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap();

    assert_eq!(provider.requests().len(), 2);
    assert_eq!(
        session
            .read_events()
            .unwrap()
            .iter()
            .filter(|event| {
                event.event_type == "user_input"
                    && event.payload["reason"]
                        == crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
            })
            .count(),
        1
    );
}

#[test]
fn dangling_tool_intent_respects_another_auto_recovery() {
    const PROMISE: &str = "I'll invoke browser now.";
    let temp = tempfile::TempDir::new().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();

    let provider = ScriptedProvider::new(vec![
        vec![
            ProviderEvent::ReasoningSummaryComplete("thinking only".to_string()),
            done(),
        ],
        text_done(PROMISE),
    ]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "invoke the tool",
            Some(&tools),
            None,
            temp.path(),
            None,
        )
        .unwrap();

    assert_eq!(provider.requests().len(), 2);
}

#[test]
fn reasoning_only_recovery_blocks_soft_compaction_after_tool_growth() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "large enough").unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![
            ProviderEvent::ReasoningSummaryComplete("thinking only".to_string()),
            done(),
        ],
        read_done("recovery_read"),
        text_done("done"),
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                continuation_auto_compaction_policy: Some((1, "1 token".to_string())),
                ..run_request("read after reasoning", temp.path())
            },
        )
        .unwrap();

    assert_eq!(provider.requests().len(), 3);
    assert_eq!(output.text, "done");
    assert!(output.auto_compaction_blocked_by_recovery);
}

#[test]
fn incomplete_stream_recovery_blocks_soft_compaction_after_tool_growth() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "large enough").unwrap();
    let provider = AutoContinueProvider::new(vec![
        AutoContinueStep::TextThenEligibleTimeout("partial "),
        AutoContinueStep::ReadThenDone,
        AutoContinueStep::TextThenDone("done"),
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                continuation_auto_compaction_policy: Some((1, "1 token".to_string())),
                ..run_request("read after incomplete stream", temp.path())
            },
        )
        .unwrap();

    assert_eq!(provider.requests().len(), 3);
    assert!(output.text.contains("partial"));
    assert!(output.text.contains("done"));
    assert!(output.recovered_incomplete_stream);
    assert!(output.auto_compaction_blocked_by_recovery);
}
