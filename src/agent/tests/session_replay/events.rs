use super::*;

#[test]
fn reasoning_summary_event_reaches_sink_and_session_without_answer_pollution() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    std::fs::write(temp.path().join("file.txt"), "file body").unwrap();
    let session = manager.create().unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![
            ProviderEvent::ReasoningSummaryDelta("provider ".to_string()),
            ProviderEvent::ReasoningSummaryCompleteIdentified(crate::providers::ReasoningSummary {
                text: "provider summary".to_string(),
                item_id: Some("rs_1".to_string()),
                turn_id: Some("turn_1".to_string()),
                provider_summary: true,
            }),
            ProviderEvent::ResponseItem(json!({
                "id":"rs_1",
                "type":"reasoning",
                "summary":[{"type":"summary_text","text":"provider summary"}],
                "encrypted_content":{"nested":[{"encrypted_content":"opaque"}]}
            })),
            text("answer"),
            read_call("call_reasoning"),
            done(),
        ],
        vec![done()],
    ]);
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "say hi",
            Some(&ToolRuntime::new(temp.path()).unwrap()),
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.text, "answer");
    assert_eq!(sink.provider_summaries, ["provider summary"]);
    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::ThinkingSummaryCompleteIdentified { text, .. } if text == "provider summary"
    )));
    assert!(sink.outputs.iter().any(|event| matches!(
        event,
        OutputEvent::ThinkingSummaryCompleteIdentified {
            item_id: Some(item_id),
            turn_id: Some(turn_id),
            ..
        } if item_id == "rs_1" && turn_id == "turn_1"
    )));
    let events = session.read_events().unwrap();
    let reasoning_events = events
        .iter()
        .filter(|event| event.event_type == "reasoning_summary")
        .collect::<Vec<_>>();
    assert_eq!(reasoning_events.len(), 1);
    assert_eq!(reasoning_events[0].payload["text"], "provider summary");
    assert_eq!(reasoning_events[0].payload["item_id"], "rs_1");
    assert_eq!(reasoning_events[0].payload["turn_id"], "turn_1");
    assert!(events.iter().any(|event| {
        event.event_type == "provider_response_item"
            && event.payload["item"].get("encrypted_content").is_none()
    }));

    assert!(
        !std::fs::read_to_string(session.path())
            .unwrap()
            .contains("opaque")
    );
    assert!(format!("{:?}", provider.requests()[1]).contains("opaque"));
}

#[test]
fn provider_summary_callback_excludes_raw_and_mixed_reasoning() {
    let temp = tempfile::TempDir::new().unwrap();
    let raw = json!({"choices":[{"delta":{"reasoning_content":"private thought"}}]});
    let summary_delta =
        json!({"type":"response.reasoning_summary_text.delta","delta":"safe summary"});
    let summary_done = json!({"type":"response.reasoning_summary_text.done","text":"safe summary"});
    let cases = [
        (vec![raw.clone()], false),
        (
            vec![
                json!({"type":"response.reasoning_summary_text.delta","choices":[{"delta":{"reasoning_content":"private thought"}}]}),
            ],
            false,
        ),
        (
            vec![json!({"choices":[{"message":{"reasoning_content":"private thought"}}]})],
            false,
        ),
        (
            vec![json!({"choices":[{"delta":{"content":"<think>private thought</think>"}}]})],
            false,
        ),
        (
            vec![json!({"choices":[{"delta":{"content":"private thought</think>"}}]})],
            false,
        ),
        (vec![raw.clone(), summary_delta.clone()], false),
        (vec![summary_delta], true),
        (vec![raw, summary_done.clone()], true),
        (vec![summary_done], true),
        (
            vec![
                json!({"type":"response.output_item.done","item":{"type":"reasoning","id":"rs_1","summary":[{"type":"summary_text","text":"safe summary"}]}}),
            ],
            true,
        ),
    ];
    for (payloads, verified) in cases {
        let wire = payloads
            .iter()
            .map(|value| format!("data: {value}\n\n"))
            .collect::<String>();
        let mut parser = crate::providers::StreamParser::default();
        let mut events = parser.push_chunk(&wire).unwrap();
        events.push(text("answer"));
        events.extend(parser.push_chunk("data: [DONE]\n\n").unwrap());
        let provider = ScriptedProvider::new(vec![events]);
        let mut sink = CapturingOutputSink::default();
        let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
        let output = agent
            .run_print_with_tools_streaming_output(
                &provider,
                "hello",
                None,
                None,
                temp.path(),
                Some(&mut sink),
            )
            .unwrap();
        assert_eq!(output.text, "answer", "{wire}");
        assert_eq!(
            sink.provider_summaries,
            if verified {
                vec!["safe summary"]
            } else {
                vec![]
            },
            "{wire}"
        );
        assert!(
            sink.outputs.iter().any(|event| matches!(
                event,
                OutputEvent::ThinkingSummaryCompleteIdentified { .. }
            )),
            "reasoning still reaches local displays: {wire}"
        );
    }
}

#[test]
fn assistant_delta_reaches_sink_before_best_effort_session_chunk_recording() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![text_done("hello")]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut event_types_seen_by_sink = Vec::new();
    let mut sink = |delta: &str| {
        assert_eq!(delta, "hello");
        event_types_seen_by_sink = session
            .read_events()
            .unwrap()
            .into_iter()
            .map(|event| event.event_type)
            .collect::<Vec<_>>();
        Ok(())
    };

    let output = agent
        .run_print_with_tools_streaming(
            &provider,
            "say hi",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.text, "hello");
    assert_eq!(event_types_seen_by_sink, vec!["user_input"]);
    let final_event_types = session
        .read_events()
        .unwrap()
        .into_iter()
        .map(|event| event.event_type)
        .collect::<Vec<_>>();
    assert_eq!(
        final_event_types,
        vec!["user_input", "assistant_chunk", "assistant_output"]
    );
}

#[test]
fn assistant_delta_sink_failure_does_not_advance_output_or_session_state() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![text_done("not accepted")]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = |_delta: &str| anyhow::bail!("sink rejected delta");

    let error = agent
        .run_print_with_tools_streaming(
            &provider,
            "say hi",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap_err();

    assert_eq!(error.to_string(), "sink rejected delta");
    let events = session.read_events().unwrap();
    let event_types = events
        .iter()
        .map(|event| event.event_type.as_str())
        .collect::<Vec<_>>();
    assert_eq!(event_types, vec!["user_input", "turn_status"]);
    assert_eq!(events[1].payload["status"], "failed");
    assert_eq!(events[1].payload["assistant_text"], "");
}

#[test]
fn agent_streaming_batches_assistant_chunk_persistence() {
    let temp = tempfile::TempDir::new().unwrap();
    let deltas = (0..100)
        .map(|index| text(format!("{index},")))
        .chain(std::iter::once(done()))
        .collect::<Vec<_>>();
    let provider = ScriptedProvider::new(vec![deltas]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "count",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    let expected = (0..100)
        .map(|index| format!("{index},"))
        .collect::<String>();
    assert_eq!(output.text, expected);
    let streamed = sink
        .outputs
        .iter()
        .filter_map(|event| match event {
            OutputEvent::AssistantDelta { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(streamed.len(), 100);
    assert_eq!(streamed.concat(), expected);
    let events = session.read_events().unwrap();
    let assistant_chunks = events
        .iter()
        .filter(|event| event.event_type == "assistant_chunk")
        .count();
    assert!(assistant_chunks < 100);
    assert_eq!(assistant_chunk_text(&events), expected);
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "assistant_output")
            .count(),
        1
    );
}

#[test]
fn agent_skips_whitespace_only_assistant_persistence() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = ScriptedProvider::new(vec![text_done("\n\n")]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "blank",
            None,
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(output.text, "");
    assert!(
        sink.outputs
            .iter()
            .any(|event| matches!(event, OutputEvent::AssistantDelta { text } if text == "\n\n"))
    );
    assert!(
        sink.outputs.iter().any(
            |event| matches!(event, OutputEvent::AssistantComplete { text } if text == "\n\n")
        )
    );
    let events = session.read_events().unwrap();
    assert_eq!(
        events
            .iter()
            .map(|event| event.event_type.as_str())
            .collect::<Vec<_>>(),
        vec!["user_input"]
    );
}

#[test]
fn streaming_tool_turn_preserves_session_event_order() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![
        read_done("call_1"),
        vec![text("read "), text("complete"), done()],
    ]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut streamed = String::new();
    let mut sink = |delta: &str| {
        streamed.push_str(delta);
        Ok(())
    };

    let output = agent
        .run_print_with_tools_streaming(
            &provider,
            "read file",
            Some(&tools),
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert_eq!(streamed, "read complete");
    assert_eq!(output.text, "read complete");
    let event_types = session
        .read_events()
        .unwrap()
        .into_iter()
        .map(|event| event.event_type)
        .collect::<Vec<_>>();
    assert_eq!(
        event_types,
        vec![
            "user_input",
            "tool_call",
            "tool_result",
            "assistant_chunk",
            "assistant_output"
        ]
    );
}

#[test]
fn write_start_activity_happens_before_file_mutation_and_session_order_is_unchanged() {
    enum CapturedEvent {
        Output(OutputEvent),
        Activity(ActivityEvent),
    }

    struct FileAbsentOnStartSink {
        target: std::path::PathBuf,
        events: Vec<CapturedEvent>,
    }

    impl AgentOutputSink for FileAbsentOnStartSink {
        fn assistant_delta(&mut self, _text: &str) -> anyhow::Result<()> {
            Ok(())
        }

        fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
            self.events.push(CapturedEvent::Output(event));
            Ok(())
        }

        fn activity_event(&mut self, event: ActivityEvent) -> anyhow::Result<()> {
            if matches!(event, ActivityEvent::Started { .. }) {
                assert!(
                    !self.target.exists(),
                    "write executed before started activity event"
                );
            }
            self.events.push(CapturedEvent::Activity(event));
            Ok(())
        }

        fn tool_block(&mut self, _block: &str) -> anyhow::Result<()> {
            Ok(())
        }
    }

    let temp = tempfile::TempDir::new().unwrap();
    let target = temp.path().join("new.txt");
    let provider = ScriptedProvider::new(vec![
        vec![write_call("call_write", "new.txt", "hello"), done()],
        vec![done()],
    ]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = FileAbsentOnStartSink {
        target,
        events: Vec::new(),
    };

    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "write file",
            Some(&tools),
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    let tool_event_positions = sink
        .events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| match event {
            CapturedEvent::Activity(ActivityEvent::Started { id, .. })
                if id.as_str() == "call_write" =>
            {
                Some(("activity_started", index))
            }
            CapturedEvent::Output(OutputEvent::ToolStarted { call, .. })
                if call.id == "call_write" =>
            {
                Some(("tool_started", index))
            }
            CapturedEvent::Output(OutputEvent::ToolResult { call, .. })
                if call.id == "call_write" =>
            {
                Some(("tool_result", index))
            }
            CapturedEvent::Activity(ActivityEvent::Finished { id, .. })
                if id.as_str() == "call_write" =>
            {
                Some(("activity_finished", index))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        tool_event_positions
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>(),
        vec![
            "activity_started",
            "tool_started",
            "tool_result",
            "activity_finished"
        ]
    );
    let event_types = session
        .read_events()
        .unwrap()
        .into_iter()
        .map(|event| event.event_type)
        .collect::<Vec<_>>();
    assert_eq!(
        event_types,
        vec!["user_input", "tool_call", "tool_result", "assistant_output"]
    );
}

#[test]
fn lifecycle_events_wrap_tool_result_without_persistence_or_provider_changes() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![read_done("call_1"), text_done("done")]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "read file",
            Some(&tools),
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    assert!(matches!(sink.outputs[0], OutputEvent::UserPrompt { .. }));
    assert!(
        matches!(sink.activities[0], ActivityEvent::Started { ref id, .. } if id.as_str() == "call_1")
    );
    assert!(
        matches!(sink.activities[1], ActivityEvent::Finished { ref id, status: ActivityStatus::Success, .. } if id.as_str() == "call_1")
    );
    assert_eq!(sink.activities.len(), 2);
    assert!(matches!(
        sink.outputs
            .iter()
            .find(|event| matches!(event, OutputEvent::ToolResult { .. })),
        Some(OutputEvent::ToolResult { .. })
    ));

    let requests = provider.requests();
    assert_eq!(requests[1].tool_results()[0].output, "hello");
    let event_types = session
        .read_events()
        .unwrap()
        .into_iter()
        .map(|event| event.event_type)
        .collect::<Vec<_>>();
    assert_eq!(
        event_types,
        vec![
            "user_input",
            "tool_call",
            "tool_result",
            "assistant_chunk",
            "assistant_output"
        ]
    );
}

#[test]
fn agent_continues_after_one_tool_result_and_records_session_events() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![read_done("call_1"), text_done("read complete")]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools(
            &provider,
            "read file",
            Some(&tools),
            Some(&session),
            temp.path(),
        )
        .unwrap();

    assert_eq!(output.text, "read complete");
    assert_eq!(output.tool_results[0].content, "hello");
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].tool_results().is_empty());
    assert_eq!(requests[1].response_items()[0]["type"], "function_call");
    assert_eq!(requests[1].response_items()[0]["call_id"], "call_1");
    assert_eq!(
        requests[1].response_items()[1]["type"],
        "function_call_output"
    );
    assert_eq!(requests[1].response_items()[1]["output"], "hello");
    assert_eq!(requests[1].tool_results()[0].call_id, "call_1");
    assert_eq!(requests[1].tool_results()[0].output, "hello");

    let event_types = session
        .read_events()
        .unwrap()
        .into_iter()
        .map(|event| event.event_type)
        .collect::<Vec<_>>();
    assert_eq!(
        event_types,
        vec![
            "user_input",
            "tool_call",
            "tool_result",
            "assistant_chunk",
            "assistant_output"
        ]
    );
}

#[test]
fn visible_tool_blocks_preserve_session_tool_result_content() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![read_done("call_1"), vec![done()]]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "read file",
            Some(&tools),
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap();

    let events = session.read_events().unwrap();
    let tool_result = events
        .iter()
        .find(|event| event.event_type == "tool_result")
        .unwrap();
    assert_eq!(tool_result.payload["result"]["content"], "hello");
    assert!(!tool_result.payload.to_string().contains("TOOL START"));
}

#[test]
fn provider_response_items_are_persisted_for_replay() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let response_item = json!({
        "type": "function_call",
        "call_id": "call_1",
        "name": "read",
        "arguments": "{\"path\":\"file.txt:raw\"}",
        "status": "completed"
    });
    let provider = ScriptedProvider::new(vec![
        vec![
            ProviderEvent::ResponseItem(response_item.clone()),
            read_call("call_1"),
            done(),
        ],
        vec![done()],
    ]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
        .run_print_with_tools(&provider, "read", Some(&tools), Some(&session), temp.path())
        .unwrap();

    let events = session.read_events().unwrap();
    assert!(events.iter().any(|event| {
        event.event_type == "provider_response_item" && event.payload["item"] == response_item
    }));
}

#[test]
fn current_turn_replay_preserves_text_response_item_tool_result_order() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "file body").unwrap();
    let response_item = json!({
        "type": "function_call",
        "call_id": "call_1",
        "name": "read",
        "arguments": "{\"path\":\"file.txt:raw\"}",
        "status": "completed"
    });
    let provider = ScriptedProvider::new(vec![
        vec![
            text("I'll read."),
            ProviderEvent::ResponseItem(response_item.clone()),
            read_call("call_1"),
            done(),
        ],
        vec![done()],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    agent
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
    assert_eq!(requests.len(), 2);
    let continuation = requests[1].conversation_items();
    let assistant_index = continuation
        .iter()
        .position(|item| {
            matches!(
                item,
                ProviderConversationItem::Message(message)
                    if message.role == crate::providers::MessageRole::Assistant
                        && message.content == "I'll read."
            )
        })
        .unwrap();
    let response_index = continuation
        .iter()
        .position(|item| item == &ProviderConversationItem::ResponseItem(response_item.clone()))
        .unwrap();
    let tool_result_index = continuation
        .iter()
        .position(|item| {
            matches!(
                item,
                ProviderConversationItem::ToolResult(result)
                    if result.call_id == "call_1" && result.output == "file body"
            )
        })
        .unwrap();

    assert!(assistant_index < response_index);
    assert!(response_index < tool_result_index);
}
