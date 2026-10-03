use super::*;

#[test]
fn visible_successful_hooks_do_not_persist_hook_diagnostics() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = ScriptedProvider::new(vec![read_done("call_1"), vec![done()]]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            show_in_tui: true,
            before_tool: vec![crate::config::HookDefinition {
                label: Some("successful".into()),
                command: "true".into(),
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let mut sink = ProbeActivitySink::new(|_| {});
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                initial_instructions: &[],
                prompt: "read file",
                prompt_origin: crate::output::UserPromptOrigin::User,
                effective_prompt: None,
                tools: Some(&tools),
                hooks: Some(&hooks),
                session: Some(&session),
                cwd: temp.path(),
                output_sink: Some(&mut sink),
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
                continuation_auto_compaction_policy: None,
            },
        )
        .unwrap();

    assert!(sink.sender_events.lock().unwrap().iter().any(|event| {
        matches!(
            event,
            ActivityEvent::Finished {
                status: ActivityStatus::Success,
                ..
            }
        )
    }));
    assert!(
        !sink
            .outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::HookDiagnostic { .. }))
    );
    let event_types = session
        .read_events()
        .unwrap()
        .iter()
        .map(|event| event.event_type.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        event_types,
        vec![
            "user_input",
            "tool_call",
            "hook_lifecycle",
            "hook_lifecycle",
            "tool_result",
            "assistant_output",
        ]
    );
    assert!(
        !event_types
            .iter()
            .any(|event_type| event_type == "hook_diagnostic")
    );
    assert_eq!(provider.requests()[1].tool_results()[0].output, "hello");
}

#[test]
fn after_hook_provider_context_reaches_next_request_and_session_replay() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    std::fs::write(
        temp.path().join("hook.out"),
        r#"{"context_items":[{"role":"user","content":"hook memory note"}]}"#,
    )
    .unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = ScriptedProvider::new(vec![read_done("call_1"), text_done("done")]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            provider_context_injection: true,
            after_tool: vec![crate::config::HookDefinition {
                label: Some("memory".into()),
                command: "cat hook.out".into(),
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                initial_instructions: &[],
                prompt: "read file",
                prompt_origin: crate::output::UserPromptOrigin::User,
                effective_prompt: None,
                tools: Some(&tools),
                hooks: Some(&hooks),
                session: Some(&session),
                cwd: temp.path(),
                output_sink: None,
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
                continuation_auto_compaction_policy: None,
            },
        )
        .unwrap();

    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    let continuation = requests[1].conversation_items();
    assert!(continuation.windows(2).any(|pair| matches!(
        (&pair[0], &pair[1]),
        (
            ProviderConversationItem::ToolResult(result),
            ProviderConversationItem::Message(message),
        ) if result.call_id == "call_1" && message.content == "hook memory note"
    )));
    let events = session.read_events().unwrap();
    assert!(
        events
            .iter()
            .any(|event| event.event_type == "hook_context_injection")
    );
    assert!(
        events
            .iter()
            .any(|event| event.event_type == "provider_context_item"
                && event.payload["content"] == "hook memory note")
    );
    let replay = crate::context::build_conversation_replay(Some(&session)).unwrap();
    assert!(replay.items.windows(2).any(|pair| matches!(
        (&pair[0], &pair[1]),
        (
            ProviderConversationItem::ToolResult(result),
            ProviderConversationItem::Message(message),
        ) if result.call_id == "call_1" && message.content == "hook memory note"
    )));
}

#[test]
fn before_hook_fail_emits_local_diagnostic_and_skips_tool_dispatch() {
    let temp = tempfile::TempDir::new().unwrap();
    let target = temp.path().join("blocked.txt");
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![
            write_call("call_write", "blocked.txt", "should-not-write"),
            done(),
        ],
        vec![done()],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            before_tool: vec![crate::config::HookDefinition {
                label: Some("strict".into()),
                command: "printf before-secret; exit 9".into(),
                failure_policy: Some(crate::config::HookFailurePolicy::Fail),
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                initial_instructions: &[],
                prompt: "write file",
                prompt_origin: crate::output::UserPromptOrigin::User,
                effective_prompt: None,
                tools: Some(&tools),
                hooks: Some(&hooks),
                session: Some(&session),
                cwd: temp.path(),
                output_sink: Some(&mut sink),
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: crate::output::InvocationMode::Print,
                agent_id: None,
                herdr_reporter: None,
                continuation_auto_compaction_policy: None,
            },
        )
        .unwrap_err()
        .to_string();

    assert!(error.contains("before_tool"));
    assert!(!error.contains("before-secret"));
    assert!(!target.exists());
    assert_eq!(provider.requests().len(), 1);
    assert_eq!(
        sink.outputs
            .iter()
            .filter(|event| matches!(event, OutputEvent::HookDiagnostic { .. }))
            .count(),
        1
    );
    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::ToolResult { call, result, .. }
            if call.id == "call_write"
                && !result.success
                && result.metadata["hook_failed"] == true
                && !result.content.contains("before-secret")
    )));
    assert!(sink.activities.iter().any(|event| matches!(
        event,
        ActivityEvent::Finished {
            status: ActivityStatus::Failed,
            ..
        }
    )));
    let events = session.read_events().unwrap();
    assert_eq!(
        events
            .iter()
            .map(|event| event.event_type.as_str())
            .collect::<Vec<_>>(),
        vec![
            "user_input",
            "tool_call",
            "hook_lifecycle",
            "hook_lifecycle",
            "hook_diagnostic",
            "tool_display_result",
            "turn_status",
        ]
    );
    let display_event = events
        .iter()
        .find(|event| event.event_type == "tool_display_result")
        .unwrap();
    assert_eq!(display_event.payload["call_id"], "call_write");
    assert_eq!(display_event.payload["result"]["success"], false);
    assert_eq!(
        display_event.payload["result"]["metadata"]["hook_failed"],
        true
    );
    let hook_event = events
        .iter()
        .find(|event| event.event_type == "hook_diagnostic")
        .unwrap();
    assert_eq!(hook_event.payload["phase"], "before_tool");
    assert_eq!(hook_event.payload["policy"], "fail");
    assert_eq!(hook_event.payload["target_ran"], false);
    assert!(
        !hook_event.payload["message"]
            .as_str()
            .unwrap()
            .contains("before-secret")
    );
    let request_debug = format!("{:?}", provider.requests());
    let cache_material = conversation_cache_material(
        "provider",
        "model",
        agent.system_prompt(),
        provider.requests()[0].conversation_items().as_ref(),
    );
    for forbidden in [
        "before-secret",
        "hook_diagnostic",
        "before_tool",
        "hook exited with status",
    ] {
        assert!(
            !request_debug.contains(forbidden),
            "request leaked {forbidden}"
        );
        assert!(
            !cache_material.contains(forbidden),
            "material leaked {forbidden}"
        );
    }
}
