use super::*;

#[test]
fn subagents_final_result_is_sent_to_parent_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = Arc::new(ParentSubagentProvider {
        requests: RecordedRequests::default(),
    });
    let parent_agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let base_tools = ToolRuntime::new(temp.path()).unwrap();
    let subagent_config = crate::subagents::SubagentRunConfig {
        subagent_controls: None,
        parent_agent: parent_agent.clone(),
        provider: provider.clone(),
        provider_override: None,
        parent_tools: base_tools.clone(),
        parent_cwd: temp.path().to_path_buf(),
        cancellation: AgentCancellation::default(),
        profiles: Default::default(),
        subagent_profiles_prompt: None,
        sessions_root: None,
        parent_session_id: None,
        depth: 0,
        parent_activity_id: None,
        activity_sender: None,
        inherited_hooks: None,
        semantic_progress_timeout: std::time::Duration::from_millis(40),
        schema_validation_max_retries: 2,
        compaction: None,
    };
    let tools = base_tools.with_subagents(move |arguments, context| {
        let mut config = subagent_config.clone();
        config.parent_session_id = context.hook_context.session_id;
        config.parent_activity_id = context.parent_activity_id;
        config.activity_sender = context.activity_sender;
        crate::subagents::dispatch_subagents(arguments, config)
    });

    parent_agent
        .run_print_with_tools_streaming_output(
            provider.as_ref(),
            "run subagent",
            Some(&tools),
            None,
            temp.path(),
            None,
        )
        .unwrap();

    let requests = provider.requests();
    let parent_continuation = requests
        .iter()
        .find(|request| {
            request
                .tool_results()
                .iter()
                .any(|result| result.call_id == "parent_subagents")
        })
        .expect("parent continuation with subagents result");
    let parent_tool_results = parent_continuation.tool_results();
    let result = parent_tool_results
        .iter()
        .find(|result| result.call_id == "parent_subagents")
        .unwrap();
    assert_eq!(result.tool_name, "subagents");
    assert!(
        result.output.contains("child raw output"),
        "{}",
        result.output
    );
    for display_only in ["--- TOOL START", "STATUS:", "TASK_COUNT:"] {
        assert!(
            !result.output.contains(display_only),
            "{display_only} leaked"
        );
    }
}

#[test]
fn subagent_activity_keeps_replies_in_order_around_tools() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "child file text").unwrap();
    let provider = Arc::new(ParentSubagentMixedToolProvider {
        requests: RecordedRequests::default(),
    });
    let parent_agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let base_tools = ToolRuntime::new(temp.path()).unwrap();
    let subagent_config = crate::subagents::SubagentRunConfig {
        subagent_controls: None,
        parent_agent: parent_agent.clone(),
        provider: provider.clone(),
        provider_override: None,
        parent_tools: base_tools.clone(),
        parent_cwd: temp.path().to_path_buf(),
        cancellation: AgentCancellation::default(),
        profiles: Default::default(),
        subagent_profiles_prompt: None,
        sessions_root: None,
        parent_session_id: None,
        depth: 0,
        parent_activity_id: None,
        activity_sender: None,
        inherited_hooks: None,
        semantic_progress_timeout: std::time::Duration::from_millis(40),
        schema_validation_max_retries: 2,
        compaction: None,
    };
    let tools = base_tools.with_subagents(move |arguments, context| {
        let mut config = subagent_config.clone();
        config.parent_session_id = context.hook_context.session_id;
        config.parent_activity_id = context.parent_activity_id;
        config.activity_sender = context.activity_sender;
        crate::subagents::dispatch_subagents(arguments, config)
    });
    let mut sink = ProbeActivitySink::new(|_| {});

    parent_agent
        .run_print_with_tools_streaming_output(
            provider.as_ref(),
            "run subagent",
            Some(&tools),
            None,
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    let events = sink.sender_events.lock().unwrap();
    let assistants = events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| match event {
            ActivityEvent::Started {
                id,
                kind: ActivityKind::Assistant,
                ..
            } => Some((index, id)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        assistants.len(),
        2,
        "each child reply needs its own activity"
    );
    assert_ne!(assistants[0].1, assistants[1].1);

    let tool_started = events
        .iter()
        .position(|event| matches!(event, ActivityEvent::Started { id, kind: ActivityKind::Tool, .. } if id.as_str().ends_with("/child_read")))
        .expect("child tool started");
    let tool_finished = events
        .iter()
        .position(|event| matches!(event, ActivityEvent::Finished { id, .. } if id.as_str().ends_with("/child_read")))
        .expect("child tool finished");
    for ((started, id), text) in assistants.iter().zip(["child will read", " child done"]) {
        let preview = events
            .iter()
            .position(|event| matches!(event, ActivityEvent::FinalPreview { id: event_id, preview, .. } if event_id == *id && preview == text))
            .expect("complete child reply is recoverable without streaming deltas");
        let finished = events
            .iter()
            .position(|event| matches!(event, ActivityEvent::Finished { id: event_id, status: ActivityStatus::Success, .. } if event_id == *id))
            .expect("child reply finished");
        assert!(*started < preview && preview < finished);
        if *id == assistants[0].1 {
            assert!(finished < tool_started);
        } else {
            assert!(tool_finished < *started);
        }
    }

    // Exercise the actual tree projection both normally and with best-effort
    // streaming previews dropped, as can happen while the UI is busy.
    for drop_deltas in [false, true] {
        let mut state = crate::tui::state::MissionControlState::default();
        for event in events.iter() {
            if drop_deltas && matches!(event, ActivityEvent::Delta { .. }) {
                continue;
            }
            state.apply_activity_event(event.clone());
        }
        let parent = state.nodes[assistants[0].1].parent_id.clone().unwrap();
        state.expanded.extend(state.nodes.keys().cloned());
        let visible = state.visible_activity_ids();
        let replies_and_tools = visible
            .iter()
            .map(|id| &state.nodes[id])
            .filter(|node| node.parent_id.as_ref() == Some(&parent))
            .map(|node| (&node.kind, node.preview.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(replies_and_tools.len(), 3);
        assert_eq!(
            replies_and_tools[0],
            (&ActivityKind::Assistant, "child will read")
        );
        assert_eq!(replies_and_tools[1].0, &ActivityKind::Tool);
        assert_eq!(
            replies_and_tools[2],
            (&ActivityKind::Assistant, " child done")
        );
    }
}

#[test]
fn inherited_child_hook_context_stays_child_local() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "child file text").unwrap();
    std::fs::write(
        temp.path().join("hook.out"),
        r#"{"context_items":[{"role":"user","content":"CHILD_HOOK_CONTEXT_SENTINEL"}]}"#,
    )
    .unwrap();
    let provider = Arc::new(ParentSubagentMixedToolProvider {
        requests: RecordedRequests::default(),
    });
    let parent_agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let session_root = temp.path().join("sessions");
    let parent_session = crate::sessions::SessionManager::new(session_root.clone())
        .create()
        .unwrap();
    let base_tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            provider_context_injection: true,
            after_tool: vec![crate::config::HookDefinition {
                label: Some("child-memory".into()),
                command: "cat hook.out".into(),
                include_tools: vec!["read".into()],
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let subagent_config = crate::subagents::SubagentRunConfig {
        subagent_controls: None,
        parent_agent: parent_agent.clone(),
        provider: provider.clone(),
        provider_override: None,
        parent_tools: base_tools.clone(),
        parent_cwd: temp.path().to_path_buf(),
        cancellation: AgentCancellation::default(),
        profiles: Default::default(),
        subagent_profiles_prompt: None,
        sessions_root: Some(session_root.clone()),
        parent_session_id: None,
        depth: 0,
        parent_activity_id: None,
        activity_sender: None,
        inherited_hooks: Some(hooks),
        semantic_progress_timeout: std::time::Duration::from_millis(40),
        schema_validation_max_retries: 2,
        compaction: None,
    };
    let tools = base_tools.with_subagents(move |arguments, context| {
        let mut config = subagent_config.clone();
        config.parent_session_id = context.hook_context.session_id;
        config.parent_activity_id = context.parent_activity_id;
        config.activity_sender = context.activity_sender;
        crate::subagents::dispatch_subagents(arguments, config)
    });

    parent_agent
        .run_print_with_tools_streaming_output(
            provider.as_ref(),
            "run subagent",
            Some(&tools),
            Some(&parent_session),
            temp.path(),
            None,
        )
        .unwrap();

    let requests = provider.requests();
    let child_continuation = requests
        .iter()
        .find(|request| {
            request
                .tool_results()
                .iter()
                .any(|result| result.call_id == "child_read")
        })
        .expect("child continuation with read result");
    assert!(child_continuation.conversation_items().windows(2).any(|pair| matches!(
        (&pair[0], &pair[1]),
        (
            ProviderConversationItem::ToolResult(result),
            ProviderConversationItem::Message(message),
        ) if result.call_id == "child_read" && message.content == "CHILD_HOOK_CONTEXT_SENTINEL"
    )));

    let parent_continuation = requests
        .iter()
        .find(|request| {
            request
                .tool_results()
                .iter()
                .any(|result| result.call_id == "parent_subagents")
        })
        .expect("parent continuation with subagents result");
    assert!(!format!("{parent_continuation:?}").contains("CHILD_HOOK_CONTEXT_SENTINEL"));
    let parent_result = parent_continuation
        .tool_results()
        .into_iter()
        .find(|result| result.call_id == "parent_subagents")
        .unwrap();
    assert!(!parent_result.output.contains("CHILD_HOOK_CONTEXT_SENTINEL"));

    let parent_session_text = std::fs::read_to_string(parent_session.path()).unwrap();
    assert!(!parent_session_text.contains("CHILD_HOOK_CONTEXT_SENTINEL"));
    assert!(!parent_session_text.contains("hook_context_injection"));

    let mut session_files = Vec::new();
    let mut pending = vec![session_root.clone()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if path != parent_session.path() {
                session_files.push(path);
            }
        }
    }
    let child_session_texts = session_files
        .into_iter()
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect::<Vec<_>>();
    assert!(child_session_texts.iter().any(|text| {
        text.contains("CHILD_HOOK_CONTEXT_SENTINEL")
            && text.contains("hook_context_injection")
            && text.contains("provider_context_item")
    }));
}

#[test]
fn inherited_child_hook_failure_is_sanitized_in_parent_provider_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = Arc::new(ParentSubagentHookFailureProvider {
        requests: RecordedRequests::default(),
    });
    let parent_agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let base_tools = ToolRuntime::new(temp.path()).unwrap();
    let hooks = HookRuntime::new(
        temp.path(),
        crate::config::HookSettings {
            enabled: true,
            before_tool: vec![crate::config::HookDefinition {
                label: Some("PARENT_PROVIDER_LEAK_MARKER".into()),
                command: "printf CHILD_STDOUT_PROVIDER_POISON; printf CHILD_STDERR_PROVIDER_POISON >&2; exit 7".into(),
                failure_policy: Some(crate::config::HookFailurePolicy::Fail),
                include_tools: vec!["write".into()],
                ..crate::config::HookDefinition::default()
            }],
            ..crate::config::HookSettings::default()
        },
        true,
    )
    .unwrap();
    let subagent_config = crate::subagents::SubagentRunConfig {
        subagent_controls: None,
        parent_agent: parent_agent.clone(),
        provider: provider.clone(),
        provider_override: None,
        parent_tools: base_tools.clone(),
        parent_cwd: temp.path().to_path_buf(),
        cancellation: AgentCancellation::default(),
        profiles: Default::default(),
        subagent_profiles_prompt: None,
        sessions_root: Some(temp.path().join("sessions")),
        parent_session_id: None,
        depth: 0,
        parent_activity_id: None,
        activity_sender: None,
        inherited_hooks: Some(hooks),
        semantic_progress_timeout: std::time::Duration::from_millis(40),
        schema_validation_max_retries: 2,
        compaction: None,
    };
    let tools = base_tools.with_subagents(move |arguments, context| {
        let mut config = subagent_config.clone();
        config.parent_session_id = context.hook_context.session_id;
        config.parent_activity_id = context.parent_activity_id;
        config.activity_sender = context.activity_sender;
        crate::subagents::dispatch_subagents(arguments, config)
    });

    parent_agent
        .run_print_with_tools_streaming_output(
            provider.as_ref(),
            "run subagent",
            Some(&tools),
            None,
            temp.path(),
            None,
        )
        .unwrap();

    let requests = provider.requests();
    let parent_continuation = requests
        .iter()
        .find(|request| {
            request
                .tool_results()
                .iter()
                .any(|result| result.call_id == "parent_subagents")
        })
        .expect("parent continuation with subagents result");
    let result = parent_continuation
        .tool_results()
        .into_iter()
        .find(|result| result.call_id == "parent_subagents")
        .unwrap();
    assert!(
        result
            .output
            .contains("child subagent stopped by local hook policy"),
        "{}",
        result.output
    );
    for marker in [
        "PARENT_PROVIDER_LEAK_MARKER",
        "CHILD_STDOUT_PROVIDER_POISON",
        "CHILD_STDERR_PROVIDER_POISON",
        "hook_lifecycle",
        "hook_diagnostic",
    ] {
        assert!(
            !result.output.contains(marker),
            "{marker} leaked: {}",
            result.output
        );
        assert!(
            !format!("{parent_continuation:?}").contains(marker),
            "{marker} leaked in request"
        );
    }
}

#[test]
fn agent_executes_subagents_tool_call_and_continues() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![
            ProviderEvent::ToolCall(ToolCall {
                id: "call_subagents".to_string(),
                name: "subagents".to_string(),
                arguments: json!({"tasks":[{"intent":"inspect"}],"concurrency":1}),
            }),
            done(),
        ],
        vec![text("aggregated"), done()],
    ]);
    let captured_args = Arc::new(Mutex::new(Vec::new()));
    let captured_args_for_runner = Arc::clone(&captured_args);
    let tools =
        ToolRuntime::new(temp.path())
            .unwrap()
            .with_subagents(move |arguments, _context| {
                captured_args_for_runner.lock().unwrap().push(arguments);
                ToolResult {
                    tool_name: "subagents".to_string(),
                    success: true,
                    content: "{\"summary\":{\"total\":1,\"completed\":1}}".to_string(),
                    metadata: json!({}),
                    display: crate::tools::ToolResultDisplay::default(),
                }
            });
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools(&provider, "delegate", Some(&tools), None, temp.path())
        .unwrap();

    assert_eq!(output.text, "aggregated");
    assert_eq!(
        captured_args.lock().unwrap()[0]["tasks"][0]["intent"],
        "inspect"
    );
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].tool_results()[0].call_id, "call_subagents");
    assert_eq!(requests[1].tool_results()[0].tool_name, "subagents");
}
