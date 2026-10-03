use super::*;

#[test]
fn initial_user_and_steering_events_follow_persistence_without_duplicates() {
    use crate::output::UserPromptOrigin;
    for origin in [UserPromptOrigin::User, UserPromptOrigin::Steering] {
        let temp = tempfile::TempDir::new().unwrap();
        let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        let mut sink = PersistedPromptSink {
            session: &session,
            expected_persisted_text: None,
            prompts: Vec::new(),
        };
        let provider = ScriptedProvider::new(vec![text_done("done")]);
        AgentSession::new("model", &[], &SkillDiscovery::default())
            .run_print_with_tools_streaming_output_cancellable_with_deferred_steering(
                &provider,
                AgentRunRequest {
                    prompt_origin: origin,
                    session: Some(&session),
                    output_sink: Some(&mut sink),
                    ..run_request("plain text without a steering prefix", temp.path())
                },
                AgentSteering::new(),
            )
            .unwrap();
        let text = "plain text without a steering prefix".to_string();
        let expected = match origin {
            UserPromptOrigin::User => OutputEvent::UserPrompt { text },
            UserPromptOrigin::Steering => OutputEvent::SteeringInjected { text },
            UserPromptOrigin::AutomaticCompaction => unreachable!(),
        };
        assert_eq!(sink.prompts, vec![expected]);
    }
}

#[cfg(unix)]
#[test]
fn initial_user_and_steering_persistence_failure_emits_no_prompt() {
    use crate::output::UserPromptOrigin;
    use std::os::unix::fs::PermissionsExt;
    for origin in [UserPromptOrigin::User, UserPromptOrigin::Steering] {
        let temp = tempfile::TempDir::new().unwrap();
        let root = temp.path().join("sessions");
        let session = crate::sessions::SessionManager::new(root.clone())
            .create()
            .unwrap();
        let provider = ScriptedProvider::new(vec![text_done("unused")]);
        let mut sink = CapturingOutputSink::default();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o500)).unwrap();
        let result = AgentSession::new("model", &[], &SkillDiscovery::default())
            .run_print_with_tools_streaming_output_cancellable_with_deferred_steering(
                &provider,
                AgentRunRequest {
                    prompt_origin: origin,
                    session: Some(&session),
                    output_sink: Some(&mut sink),
                    ..run_request("must persist", temp.path())
                },
                AgentSteering::new(),
            );
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(result.is_err());
        assert!(provider.requests().is_empty());
        assert!(!sink.outputs.iter().any(|event| matches!(
            event,
            OutputEvent::UserPrompt { .. } | OutputEvent::SteeringInjected { .. }
        )));
    }
}

#[test]
fn steering_without_prior_tools_attributes_the_next_edit_to_the_accepted_prompt() {
    for first_response in [
        text_done("first answer"),
        vec![
            ProviderEvent::ReasoningSummaryComplete("thinking".into()),
            done(),
        ],
        vec![done()],
        text_done("I'll invoke tool X now."),
    ] {
        let temp = tempfile::TempDir::new().unwrap();
        let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
        let tools = ToolRuntime::new_with_full_settings_and_mcp(
            temp.path(),
            paths.clone(),
            crate::config::Settings::default(),
            None,
        )
        .unwrap();
        let steering = AgentSteering::new();
        steering.try_enqueue("write the file".to_string()).unwrap();
        let provider = ScriptedProvider::new(vec![
            first_response,
            vec![
                tool_call(
                    "steered_write",
                    "write",
                    json!({"path": "file.txt", "content": "steered"}),
                ),
                done(),
            ],
            text_done("done"),
        ]);
        AgentSession::new("model", &[], &SkillDiscovery::default())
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
        let store = crate::checkpoints::CheckpointStore::from_paths(&paths);
        let records = store.read_records(session.id());
        assert!(records.diagnostics.is_empty());
        assert_eq!(records.records.len(), 1);
        assert_eq!(records.records[0].event.user_turn, 2);
        let plan = store.plan_rewind(session.id(), temp.path(), 2);
        let execution = store.execute_plan(&plan, temp.path());
        assert_eq!(execution.results.len(), 1);
        assert_eq!(
            execution.results[0].status,
            crate::checkpoints::RestoreStatus::DeletedCreated
        );
        assert!(!temp.path().join("file.txt").exists());
    }
}

#[test]
fn steering_rewind_restores_only_later_edits_and_forks_only_earlier_checkpoints() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
    let tools = ToolRuntime::new_with_full_settings_and_mcp(
        temp.path(),
        paths.clone(),
        crate::config::Settings::default(),
        None,
    )
    .unwrap();
    let file = temp.path().join("file.txt");
    std::fs::write(&file, "original").unwrap();
    let steering = AgentSteering::new();
    steering
        .try_enqueue("make later edits".to_string())
        .unwrap();
    let write = |id: &str, path: &str, content: &str| {
        tool_call(id, "write", json!({"path": path, "content": content}))
    };
    let provider = ScriptedProvider::new(vec![
        vec![
            write("before", "file.txt", "before steering"),
            write("before_other", "earlier.txt", "keep this"),
            done(),
        ],
        vec![
            write("after", "file.txt", "after steering"),
            write("after_other", "later.txt", "remove this"),
            done(),
        ],
        text_done("done"),
    ]);
    AgentSession::new("model", &[], &SkillDiscovery::default())
        .run_print_with_tools_streaming_output_cancellable_with_steering(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                session: Some(&session),
                ..run_request("make earlier edits", temp.path())
            },
            steering.clone(),
        )
        .unwrap();

    assert_eq!(steering.pending_count(), 0);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "after steering");
    let prompts = session.rewind_prompts().unwrap();
    assert_eq!(prompts.len(), 2);
    assert!(prompts[1].text.ends_with("make later edits"));
    let target = prompts[1].turn;
    let store = crate::checkpoints::CheckpointStore::from_paths(&paths);
    let records = store.read_records(session.id());
    assert!(records.diagnostics.is_empty());
    assert_eq!(
        records
            .records
            .iter()
            .map(|record| record.event.user_turn)
            .collect::<Vec<_>>(),
        vec![1, 1, target, target]
    );

    let fork = session.fork_before_prompt(&manager, target).unwrap();
    store
        .copy_before_turn(session.id(), fork.id(), target)
        .unwrap();
    let inherited = store.read_records(fork.id());
    assert!(inherited.diagnostics.is_empty());
    let mut expected = records.records[..2].to_vec();
    for record in &mut expected {
        record.event.session_id = fork.id().to_string();
    }
    assert_eq!(inherited.records, expected);

    let plan = store.plan_rewind(session.id(), temp.path(), target);
    assert!(plan.diagnostics.is_empty());
    assert_eq!(plan.operations.len(), 2);
    let result = store.execute_plan(&plan, temp.path());
    assert!(result.results.iter().all(|result| matches!(
        result.status,
        crate::checkpoints::RestoreStatus::Restored
            | crate::checkpoints::RestoreStatus::DeletedCreated
    )));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "before steering");
    assert_eq!(
        std::fs::read_to_string(temp.path().join("earlier.txt")).unwrap(),
        "keep this"
    );
    assert!(!temp.path().join("later.txt").exists());
    // The inherited first-turn checkpoint remains useful after rewinding both.
    let plan = store.plan_rewind(fork.id(), temp.path(), prompts[0].turn);
    store.execute_plan(&plan, temp.path());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "original");
    assert!(!temp.path().join("earlier.txt").exists());
}

#[test]
fn steering_update_injects_after_tool_result_and_persists_as_user_input() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "file text").unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let provider = ScriptedProvider::new(vec![read_done("call_steer"), text_done("done")]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let steering = AgentSteering::new();
    steering
        .try_enqueue("prefer concise answer".to_string())
        .unwrap();

    let mut sink = CapturingOutputSink::default();

    agent
        .run_print_with_tools_streaming_output_cancellable_with_steering(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                session: Some(&session),
                output_sink: Some(&mut sink),
                ..run_request("read file", temp.path())
            },
            steering,
        )
        .unwrap();

    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    let continuation = requests[1].conversation_items();
    let tool_index = continuation
        .iter()
        .position(|item| {
            matches!(
                item,
                ProviderConversationItem::ToolResult(result)
                    if result.call_id == "call_steer" && result.output == "file text"
            )
        })
        .expect("tool result in continuation");
    let steering_index = continuation
        .iter()
        .position(|item| matches!(
            item,
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User
                    && message.content == "Steering update from user while current run was active:\n\nprefer concise answer"
        ))
        .expect("steering user message in continuation");
    assert!(tool_index < steering_index);

    let user_prompt_events = sink
        .outputs
        .iter()
        .filter_map(|event| match event {
            OutputEvent::UserPrompt { text } | OutputEvent::SteeringInjected { text } => {
                Some(text.as_str())
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        user_prompt_events,
        vec![
            "read file",
            "Steering update from user while current run was active:\n\nprefer concise answer",
        ]
    );
    let tool_result_event = sink
        .outputs
        .iter()
        .position(|event| matches!(event, OutputEvent::ToolResult { call, .. } if call.id == "call_steer"))
        .expect("tool result event");
    let steering_prompt_event = sink
        .outputs
        .iter()
        .position(|event| matches!(event, OutputEvent::SteeringInjected { text } if text.contains("prefer concise answer")))
        .expect("steering prompt event");
    assert!(tool_result_event < steering_prompt_event);

    let user_inputs = session
        .read_events()
        .unwrap()
        .into_iter()
        .filter(|event| event.event_type == "user_input")
        .map(|event| event.payload["text"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        user_inputs,
        vec![
            "read file".to_string(),
            "Steering update from user while current run was active:\n\nprefer concise answer"
                .to_string(),
        ]
    );
}

#[cfg(unix)]
#[test]
fn steering_persistence_failure_retains_queue_and_blocks_continuation() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::TempDir::new().unwrap();
    let sessions_root = temp.path().join("sessions");
    let session = crate::sessions::SessionManager::new(sessions_root.clone())
        .create()
        .unwrap();
    let steering = AgentSteering::new();
    steering.try_enqueue("must survive".to_string()).unwrap();
    std::fs::set_permissions(&sessions_root, std::fs::Permissions::from_mode(0o500)).unwrap();

    let persistence = SessionPersistence::new(Some(&session), temp.path());
    let mut turn_state = AgentTurnState::default();
    let history_path = temp.path().join("history.json");
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let mut sink =
        crate::tui::PromptHistoryTestSink::new(sender, std::sync::Arc::new(|_| {}), String::new());
    sink.prompt_history_recorder = Some(crate::tui::PromptHistoryRecorder::new(
        history_path.clone(),
        "initial".into(),
    ));
    let mut output_sink: Option<&mut dyn AgentOutputSink> = Some(&mut sink);
    let error = super::super::inject_steering_update_at_continuation_boundary(
        Some(&steering),
        steering.observe_collapsed(),
        &mut turn_state,
        &persistence,
        &mut output_sink,
        str::to_string,
    )
    .unwrap_err()
    .to_string();

    std::fs::set_permissions(&sessions_root, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(receiver.is_empty());
    assert!(
        !history_path.exists(),
        "failed persistence must not record history"
    );
    assert!(error.contains("failed to persist steering input before provider continuation"));
    assert_eq!(steering.pending_count(), 1);
    assert_eq!(
        steering.observe_collapsed().unwrap().text,
        "Steering update from user while current run was active:\n\nmust survive"
    );
    assert!(
        !session
            .read_events()
            .unwrap()
            .iter()
            .any(|event| event.event_type == "user_input")
    );
}

#[test]
fn prompt_history_records_original_steering_only_after_real_boundary_acknowledgement() {
    use crate::tui::{
        PromptHistory, PromptHistoryRecorder, PromptHistoryTestSink as TuiOutputSink,
    };

    let temp = tempfile::tempdir().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let path = temp.path().join("history.json");
    let (sender, _receiver) = crossbeam_channel::bounded(64);
    let mut sink = TuiOutputSink::new(sender, std::sync::Arc::new(|_| {}), String::new());
    sink.prompt_history_recorder = Some(PromptHistoryRecorder::new(path.clone(), "initial".into()));
    let steering = AgentSteering::new();
    let persistence = SessionPersistence::new(Some(&session), temp.path());
    let mut turn_state = AgentTurnState::default();
    for prompts in [
        vec!["check docs"],
        vec!["check tests", "check formatting", "multiline\nexcluded"],
    ] {
        for prompt in &prompts {
            steering.try_enqueue((*prompt).into()).unwrap();
        }
        let batch = steering.observe_collapsed().unwrap();
        let before = PromptHistory::load(&path).unwrap();
        for prompt in &prompts {
            assert_eq!(before.suffix(&prompt[..prompt.len() - 1]), None);
        }
        let mut output_sink: Option<&mut dyn AgentOutputSink> = Some(&mut sink);
        assert!(
            super::super::inject_steering_update_at_continuation_boundary(
                Some(&steering),
                Some(batch.clone()),
                &mut turn_state,
                &persistence,
                &mut output_sink,
                |text| format!("{text}\n\nexpanded context"),
            )
            .unwrap()
        );
        assert_eq!(steering.pending_count(), 0);
        assert!(
            session
                .read_events()
                .unwrap()
                .iter()
                .any(|event| event.event_type == "user_input"
                    && event.payload["text"] == format!("{}\n\nexpanded context", batch.text))
        );
    }
    let history = PromptHistory::load(&path).unwrap();
    assert_eq!(history.suffix("check doc"), Some("s"));
    assert_eq!(history.suffix("check test"), Some("s"));
    assert_eq!(history.suffix("check formattin"), Some("g"));
    assert_eq!(history.suffix("multiline"), None);
    assert_eq!(
        history.suffix(crate::agent::steering::STEERING_HEADER),
        None
    );
}

#[test]
fn steering_boundary_injects_only_observed_batch_and_leaves_later_input_queued() {
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let steering = AgentSteering::new();
    steering.try_enqueue("projected input".to_string()).unwrap();
    let projected_batch = steering.observe_collapsed();
    steering.try_enqueue("later input".to_string()).unwrap();
    let persistence = SessionPersistence::new(Some(&session), temp.path());
    let mut turn_state = AgentTurnState::default();
    let expected_provider_text = "Steering update from user while current run was active:\n\nprojected input\n\nUnresolved Diff review comment: fix the guard";
    let mut sink = PersistedPromptSink {
        session: &session,
        expected_persisted_text: Some(expected_provider_text),
        prompts: Vec::new(),
    };
    let mut output_sink: Option<&mut dyn AgentOutputSink> = Some(&mut sink);

    assert!(
        super::super::inject_steering_update_at_continuation_boundary(
            Some(&steering),
            projected_batch,
            &mut turn_state,
            &persistence,
            &mut output_sink,
            |text| format!("{text}\n\nUnresolved Diff review comment: fix the guard"),
        )
        .unwrap()
    );

    assert_eq!(
        sink.prompts,
        vec![OutputEvent::SteeringInjected {
            text: expected_provider_text.into(),
        }]
    );
    assert_eq!(steering.pending_count(), 1);
    assert_eq!(
        steering.observe_collapsed().unwrap().text,
        "Steering update from user while current run was active:\n\nlater input"
    );
    let persisted = session.read_events().unwrap();
    assert_eq!(persisted.len(), 1);
    assert_eq!(persisted[0].payload["text"], expected_provider_text);
    assert_eq!(
        turn_state.request_items_slice(),
        &[ProviderConversationItem::Message(ChatMessage::user(
            persisted[0].payload["text"].as_str().unwrap()
        ))]
    );
}

#[test]
fn steering_diff_tag_is_expanded_before_provider_continuation_and_persisted() {
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let provider = ScriptedProvider::new(vec![text_done("first"), text_done("second")]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();
    let steering = AgentSteering::new();
    steering
        .try_enqueue("inspect #diff-changes".to_string())
        .unwrap();
    agent
        .run_print_with_tools_streaming_output_cancellable_with_steering(
            &provider,
            AgentRunRequest {
                session: Some(&session),
                output_sink: Some(&mut sink),
                ..run_request("start", temp.path())
            },
            steering.clone(),
        )
        .unwrap();
    assert_eq!(steering.pending_count(), 0);
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    let messages = requests[1].messages();
    let injected = messages
        .iter()
        .find(|message| message.content.contains("inspect #diff-changes"))
        .unwrap();
    assert!(
        injected
            .content
            .contains("Diff comments unavailable: Not a Git worktree")
    );
    let events = session.read_events().unwrap();
    let persisted = events
        .iter()
        .filter(|event| event.event_type == "user_input")
        .nth(1)
        .unwrap();
    assert_eq!(persisted.payload["text"], injected.content);
    assert_eq!(persisted.payload["origin"], "steering");
    assert!(sink.outputs.contains(&OutputEvent::SteeringInjected {
        text: injected.content.clone(),
    }));
}

#[test]
fn empty_steering_queue_does_not_inject_or_persist_mid_turn_input() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "file text").unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let provider = ScriptedProvider::new(vec![read_done("call_empty_steer"), text_done("done")]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools_streaming_output_cancellable_with_steering(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                session: Some(&session),
                ..run_request("read file", temp.path())
            },
            AgentSteering::new(),
        )
        .unwrap();

    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert!(!requests[1].messages().iter().any(|message| {
        message
            .content
            .contains("Steering update from user while current run was active")
    }));
    let user_input_count = session
        .read_events()
        .unwrap()
        .into_iter()
        .filter(|event| event.event_type == "user_input")
        .count();
    assert_eq!(user_input_count, 1);
}

#[test]
fn absent_steering_handle_does_not_inject_and_continuation_still_runs() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "file text").unwrap();
    let provider = ScriptedProvider::new(vec![read_done("call_no_steer"), text_done("done")]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "read file",
            Some(&tools),
            None,
            temp.path(),
            None,
        )
        .unwrap();

    let requests = provider.requests();
    assert_eq!(output.text, "done");
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].tool_results().len(), 1);
    assert!(!requests[1].messages().iter().any(|message| {
        message
            .content
            .contains("Steering update from user while current run was active")
    }));
}

#[test]
fn text_only_steering_continues_after_assistant_action() {
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let provider = ScriptedProvider::new(vec![text_done("first"), text_done("second")]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let steering = AgentSteering::new();
    steering
        .try_enqueue("prefer concise answer".to_string())
        .unwrap();
    let steering_probe = steering.clone();
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output_cancellable_with_steering(
            &provider,
            AgentRunRequest {
                session: Some(&session),
                output_sink: Some(&mut sink),
                invocation_mode: InvocationMode::MissionControl,
                ..run_request("answer directly", temp.path())
            },
            steering,
        )
        .unwrap();

    assert_eq!(output.text, "first\n\nsecond");
    assert_eq!(steering_probe.pending_count(), 0);
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    let second_messages = requests[1].messages();
    assert_eq!(second_messages.len(), 4);
    assert_eq!(second_messages[1].content, "answer directly");
    assert_eq!(second_messages[2].content, "first");
    assert_eq!(
        second_messages[3].content,
        "Steering update from user while current run was active:\n\nprefer concise answer"
    );
    let first_complete = sink
        .outputs
        .iter()
        .position(
            |event| matches!(event, OutputEvent::AssistantComplete { text } if text == "first"),
        )
        .expect("first assistant complete");
    let steering_prompt = sink
        .outputs
        .iter()
        .position(|event| matches!(event, OutputEvent::SteeringInjected { text } if text.contains("prefer concise answer")))
        .expect("steering prompt");
    assert!(first_complete < steering_prompt);

    let user_inputs = session
        .read_events()
        .unwrap()
        .into_iter()
        .filter(|event| event.event_type == "user_input")
        .map(|event| event.payload["text"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        user_inputs,
        vec![
            "answer directly".to_string(),
            "Steering update from user while current run was active:\n\nprefer concise answer"
                .to_string()
        ]
    );
    let assistant_outputs = session
        .read_events()
        .unwrap()
        .into_iter()
        .filter(|event| event.event_type == "assistant_output")
        .map(|event| event.payload["text"].as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    assert_eq!(assistant_outputs, vec!["first", "second"]);
}

#[test]
fn after_assistant_hook_context_follows_text_before_steering_continuation() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![text_done("first"), text_done("second")]);
    let mut hook_settings = after_assistant_hook(
        "memory",
        "printf '%s' '{\"context_items\":[{\"role\":\"user\",\"content\":\"HOOK_CONTEXT\"}]}'",
        None,
    );
    hook_settings.after_assistant[0].provider_context_injection = Some(true);
    let hooks = HookRuntime::new(temp.path(), hook_settings, true).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let steering = AgentSteering::new();
    steering
        .try_enqueue("prefer concise answer".to_string())
        .unwrap();

    agent
        .run_print_with_tools_streaming_output_cancellable_with_steering(
            &provider,
            AgentRunRequest {
                initial_instructions: &[],
                prompt: "answer directly",
                prompt_origin: crate::output::UserPromptOrigin::User,
                effective_prompt: None,
                tools: None,
                hooks: Some(&hooks),
                session: None,
                cwd: temp.path(),
                output_sink: None,
                cancellation: AgentCancellation::default(),
                session_title_job: None,
                semantic_progress_timeout: None,
                invocation_mode: InvocationMode::MissionControl,
                agent_id: None,
                herdr_reporter: None,
                continuation_auto_compaction_policy: None,
            },
            steering,
        )
        .unwrap();

    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    let second_messages = requests[1].messages();
    assert_eq!(second_messages.len(), 5);
    assert_eq!(second_messages[1].content, "answer directly");
    assert_eq!(second_messages[2].content, "first");
    assert_eq!(second_messages[3].content, "HOOK_CONTEXT");
    assert_eq!(
        second_messages[4].content,
        "Steering update from user while current run was active:\n\nprefer concise answer"
    );
}
