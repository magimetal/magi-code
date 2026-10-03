use super::*;

#[test]
fn oversized_failed_turn_replays_completed_tool_pairs_and_excludes_unpaired_calls() {
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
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
    let output = "x".repeat(70_000);
    append("user_input", json!({"text":"inspect large files"}));
    for (call_id, tool_name) in [("call_1", "read"), ("call_2", "grep")] {
        append(
            "tool_call",
            json!({"id":call_id,"name":tool_name,"arguments":{"path":"file.txt"}}),
        );
        append(
            "tool_result",
            json!({"call_id":call_id,"result":{"tool_name":tool_name,"success":true,"content":output}}),
        );
    }
    append(
        "tool_call",
        json!({"id":"call_unpaired","name":"write","arguments":{"path":"danger.txt"}}),
    );
    append(
        "turn_status",
        json!({"status":"failed","assistant_text":""}),
    );

    let replay = crate::context::build_conversation_replay(Some(&session)).unwrap();
    let call_ids = replay
        .items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::ResponseItem(value) if value["type"] == "function_call" => {
                value["call_id"].as_str()
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(call_ids, vec!["call_1", "call_2"]);
    assert_eq!(
        replay
            .items
            .iter()
            .filter(|item| matches!(item, ProviderConversationItem::ToolResult(_)))
            .count(),
        2
    );
    assert!(
        !replay
            .replay_diagnostics
            .iter()
            .any(|diagnostic| diagnostic.contains("skipped_partial_historical_turn"))
    );
}

#[test]
fn herdr_unknown_provider_tool_name_is_generic_and_not_leaked() {
    let temp = tempfile::TempDir::new().unwrap();
    let marker = "private_prompt_marker_7f3a";
    let provider = ScriptedProvider::new(vec![
        vec![tool_call("unknown_call", marker, json!({})), done()],
        text_done("complete"),
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let (herdr_owner, herdr_lines) = crate::herdr::HerdrOwner::new_for_test();

    let output = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                herdr_reporter: Some(herdr_owner.reporter()),
                ..run_request("prompt", temp.path())
            },
        )
        .unwrap();

    assert!(output.text.contains("complete"));
    assert_eq!(
        herdr_statuses(&herdr_lines),
        vec![
            ("working".to_string(), "thinking".to_string()),
            ("working".to_string(), "running tool".to_string()),
            ("idle".to_string(), "done".to_string()),
        ]
    );
    let herdr_payload = herdr_lines.lock().unwrap().join("\n");
    assert!(
        !herdr_payload.contains(marker),
        "HERDR leaked provider tool name"
    );
}

#[test]
fn herdr_primary_cancellation_after_completed_tool_result_reports_cancelled() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "file text").unwrap();
    let provider = ScriptedProvider::new(vec![read_done("completed_read")]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let mut sink = BashCancelSink {
        cancel: Arc::clone(&cancel),
        point: BashCancelPoint::ToolResult,
    };
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let (herdr_owner, herdr_lines) = crate::herdr::HerdrOwner::new_for_test();

    let error = agent
        .run_print_with_tools_streaming_output_cancellable(
            &provider,
            AgentRunRequest {
                tools: Some(&tools),
                output_sink: Some(&mut sink),
                cancellation: AgentCancellation::new(cancel),
                herdr_reporter: Some(herdr_owner.reporter()),
                ..run_request("read file", temp.path())
            },
        )
        .unwrap_err();

    assert!(is_run_canceled(&error));
    assert_eq!(provider.requests().len(), 1);
    assert_eq!(
        herdr_statuses(&herdr_lines),
        vec![
            ("working".to_string(), "thinking".to_string()),
            ("working".to_string(), "running read".to_string()),
            ("idle".to_string(), "cancelled".to_string()),
        ]
    );
}
