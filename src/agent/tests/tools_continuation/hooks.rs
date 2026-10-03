use super::*;

#[test]
fn cancellation_during_provider_callback_stops_before_tool_dispatch() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "secret").unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let provider = CancelingProvider::new(Arc::clone(&cancel));
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                initial_instructions: &[],
                prompt: "read file",
                prompt_origin: crate::output::UserPromptOrigin::User,
                effective_prompt: None,
                tools: Some(&tools),
                hooks: None,
                session: None,
                cwd: temp.path(),
                output_sink: Some(&mut sink),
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
    assert!(sink.blocks.is_empty());
    assert!(sink.outputs.iter().all(|event| !matches!(
        event,
        OutputEvent::ToolStarted { .. } | OutputEvent::ToolResult { .. }
    )));
}

#[test]
fn hooks_warn_continue_and_do_not_change_provider_tool_output() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![read_done("call_1"), vec![done()]]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            before_tool: vec![crate::config::HookDefinition {
                label: Some("noisy".into()),
                command: "printf hook-secret; exit 7".into(),
                failure_policy: Some(crate::config::HookFailurePolicy::Warn),
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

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
                session: None,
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

    let requests = provider.requests();
    assert_eq!(requests[1].tool_results()[0].output, "hello");
    assert!(!format!("{:?}", requests[1]).contains("hook-secret"));
    assert!(
        sink.outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::HookDiagnostic { .. }))
    );
}

#[test]
fn before_hook_block_prevents_target_tool_dispatch() {
    let temp = tempfile::TempDir::new().unwrap();
    let target = temp.path().join("blocked.txt");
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
        before_tool_hook(
            "gate",
            "exit 9",
            Some(crate::config::HookFailurePolicy::Block),
        ),
        true,
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                initial_instructions: &[],
                prompt: "write file",
                prompt_origin: crate::output::UserPromptOrigin::User,
                effective_prompt: None,
                tools: Some(&tools),
                hooks: Some(&hooks),
                session: None,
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

    assert!(!target.exists());
    let requests = provider.requests();
    assert!(
        requests[1].tool_results()[0]
            .output
            .contains("blocked by local before_tool hook policy")
    );
    assert!(!requests[1].tool_results()[0].output.contains("exit 9"));
}

#[test]
fn after_hook_fail_preserves_tool_result_and_stops_before_provider_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![
        read_done("call_1"),
        vec![text("should-not-continue"), done()],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        after_tool_hook(
            "strict",
            "printf after-secret; exit 4",
            Some(crate::config::HookFailurePolicy::Fail),
        ),
        true,
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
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
        .unwrap_err()
        .to_string();

    assert!(error.contains("after_tool"));
    assert!(!error.contains("after-secret"));
    assert_eq!(provider.requests().len(), 1);
    let events = session.read_events().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "turn_status" && event.payload["status"] == "failed")
            .count(),
        1
    );
    assert!(events.iter().any(|event| {
        event.event_type == "tool_result" && event.payload["result"]["content"] == "hello"
    }));
}

#[test]
fn after_hook_block_action_stops_before_provider_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![
        read_done("call_1"),
        vec![text("should-not-continue"), done()],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            after_tool: vec![crate::config::HookDefinition {
                label: Some("invalid-after-block".into()),
                command: "exit 4".into(),
                failure_policy: Some(crate::config::HookFailurePolicy::Block),
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                initial_instructions: &[],
                prompt: "read file",
                prompt_origin: crate::output::UserPromptOrigin::User,
                effective_prompt: None,
                tools: Some(&tools),
                hooks: Some(&hooks),
                session: None,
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
        .unwrap_err()
        .to_string();

    assert!(error.contains("after_tool"));
    assert_eq!(provider.requests().len(), 1);
}

#[test]
fn before_hook_fail_records_one_failed_terminal_status() {
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let provider = ScriptedProvider::new(vec![vec![read_call("call_1"), done()], vec![done()]]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        before_tool_hook(
            "strict",
            "exit 4",
            Some(crate::config::HookFailurePolicy::Fail),
        ),
        true,
    )
    .unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                prompt: "read file",
                tools: Some(&tools),
                hooks: Some(&hooks),
                session: Some(&session),
                cwd: temp.path(),
                ..run_request("read file", temp.path())
            },
        )
        .unwrap_err();

    let events = session.read_events().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "turn_status" && event.payload["status"] == "failed")
            .count(),
        1
    );
    assert!(!events.iter().any(|event| event.event_type == "tool_result"));
}
