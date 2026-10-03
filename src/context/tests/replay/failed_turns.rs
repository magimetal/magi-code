use super::*;

#[test]
fn optimization_harness_replays_large_synthetic_session_without_dropping_tool_pairs() {
    // Large count is fixture data for optimization measurement, not a runtime ceiling.
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let tool_pair_count = 256;
    session
        .append(&SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"start large replay"}),
        ))
        .unwrap();
    for index in 0..tool_pair_count {
        session
            .append(&SessionEvent::new(
                "tool_call",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({
                    "id": format!("call_{index}"),
                    "name": "read",
                    "arguments": {"path": format!("fixtures/{index}.txt")}
                }),
            ))
            .unwrap();
        session
            .append(&SessionEvent::new(
                "tool_result",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({
                    "call_id": format!("call_{index}"),
                    "result": {
                        "tool_name": "read",
                        "success": true,
                        "content": format!("file contents {index}")
                    }
                }),
            ))
            .unwrap();
    }
    session
        .append(&SessionEvent::new(
            "assistant_output",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"done"}),
        ))
        .unwrap();

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let function_calls = replay
        .items
        .iter()
        .filter(|item| {
            matches!(
                item,
                ProviderConversationItem::ResponseItem(value)
                    if value.get("type").and_then(Value::as_str) == Some("function_call")
            )
        })
        .count();
    let tool_results = replay
        .items
        .iter()
        .filter(|item| matches!(item, ProviderConversationItem::ToolResult(_)))
        .count();
    let material = conversation_cache_material("p", "m", "sys", &replay.items);

    assert_eq!(replay.legacy_lossy_events, Vec::<String>::new());
    assert_eq!(function_calls, tool_pair_count);
    assert_eq!(tool_results, tool_pair_count);
    assert!(material.contains(&format!("call_{}", tool_pair_count - 1)));
    assert!(material.contains(&format!("file contents {}", tool_pair_count - 1)));
}

#[test]
fn conversation_replay_recovers_failed_provider_body_turn_as_summary() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"latest objective: fix resume recovery after provider body error"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"call_subagents","name":"subagents","arguments":{"tasks":[{"intent":"CODE_WRITING_EXECUTION"}]}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_result",
        json!({"call_id":"call_subagents","result":{"tool_name":"subagents","success":true,"content":"g1 PASS\nVerification: cargo test context::tests::conversation_replay passed\nNext action: run cargo clippy -- -D warnings"}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "diagnostic",
        json!({"message":"provider request failed: request or response body error while streaming response body"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"continue"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);
    let summary = match &replay.items[0] {
        ProviderConversationItem::Message(message) => &message.content,
        other => panic!("expected recovery summary message, got {other:?}"),
    };

    assert_eq!(replay.items.len(), 2);
    assert!(summary.contains("Session recovery summary for failed historical turn"));
    assert!(summary.contains("not exact structured replay"));
    assert!(summary.contains("latest objective: fix resume recovery"));
    assert!(summary.contains("CWD:"));
    assert!(summary.contains(&temp.path().display().to_string()));
    assert!(summary.contains("tool=subagents success=true"));
    assert!(summary.contains("g1 PASS"));
    assert!(
        summary.contains("Verification: cargo test context::tests::conversation_replay passed")
    );
    assert!(summary.contains("Next action: run cargo clippy -- -D warnings"));
    assert!(summary.contains("Last diagnostic/error category: provider_body_error"));
    assert!(matches!(
        &replay.items[1],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User && message.content == "continue"
    ));
    assert!(!replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::ResponseItem(_) | ProviderConversationItem::ToolResult(_)
    )));
    assert!(
        material.find("Session recovery summary").unwrap() < material.find("continue").unwrap()
    );
    assert!(replay.replay_diagnostics.iter().any(|diagnostic| {
        diagnostic.contains("recovered_failed_historical_turn")
            && diagnostic.contains("summary_chars=")
    }));
}

#[test]
fn conversation_replay_recovers_stream_timeout_turns_as_summary() {
    for diagnostic in [
        "provider stream no semantic progress before timeout",
        "provider stream idle timeout after 60s without bytes",
    ] {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"original objective: fix timeout replay recovery"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"timeout_call","name":"subagents","arguments":{"tasks":[{"intent":"IMPLEMENT"}]}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_result",
            json!({"call_id":"timeout_call","result":{"tool_name":"subagents","success":true,"content":"subagent finished narrow fix\nverification ready"}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "diagnostic",
            json!({"level":"error","message":diagnostic}),
        );
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text":"continue"}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);
        let summary = match &replay.items[0] {
            ProviderConversationItem::Message(message) => &message.content,
            other => panic!("{diagnostic}: expected recovery summary message, got {other:?}"),
        };

        assert_eq!(replay.items.len(), 2, "{diagnostic}");
        assert!(
            summary.contains("Session recovery summary for failed historical turn"),
            "{diagnostic}"
        );
        assert!(
            summary.contains("original objective: fix timeout replay recovery"),
            "{diagnostic}"
        );
        assert!(
            summary.contains("tool=subagents success=true"),
            "{diagnostic}"
        );
        assert!(
            summary.contains("subagent finished narrow fix"),
            "{diagnostic}"
        );
        assert!(
            summary.contains("Last diagnostic/error category: provider_stream_timeout"),
            "{diagnostic}"
        );
        assert!(
            summary.contains("Diagnostic categories: provider_stream_timeout"),
            "{diagnostic}"
        );
        assert!(
            matches!(
                &replay.items[1],
                ProviderConversationItem::Message(message)
                    if message.role == crate::providers::MessageRole::User && message.content == "continue"
            ),
            "{diagnostic}"
        );
        assert!(
            !replay.items.iter().any(|item| matches!(
                item,
                ProviderConversationItem::ResponseItem(_) | ProviderConversationItem::ToolResult(_)
            )),
            "{diagnostic}"
        );
        assert!(
            material.find("Session recovery summary").unwrap() < material.find("continue").unwrap(),
            "{diagnostic}"
        );
    }
}

#[test]
fn conversation_replay_recovery_summary_redacts_secrets() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("safe").unwrap();
    let user_api_key = format!("sk-{}", "x".repeat(24));
    let tool_bearer = format!("Bearer {}", "x".repeat(24));
    let tool_api_key = format!("sk-{}", "x".repeat(24));
    let diagnostic_bearer = format!("Bearer {}", "x".repeat(24));
    let raw_events = [
        SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":format!("recover without leaking api_key={user_api_key}")}),
        ),
        SessionEvent::new(
            "tool_call",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"id":"secret_call","name":"subagents","arguments":{}}),
        ),
        SessionEvent::new(
            "tool_result",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"call_id":"secret_call","result":{"tool_name":"subagents","success":true,"content":format!("PASS {tool_bearer} api_key={tool_api_key} code=SECRETCODE")}}),
        ),
        SessionEvent::new(
            "diagnostic",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"message":format!("request body failed Authorization: {diagnostic_bearer}")}),
        ),
        SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"continue safely"}),
        ),
    ];
    fs::create_dir_all(session.path().parent().unwrap()).unwrap();
    fs::write(
        session.path(),
        raw_events
            .iter()
            .map(|event| serde_json::to_string(event).unwrap())
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
    crate::sessions::secure_test_session_root(session.path().parent().unwrap());

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("<redacted>"));
    for secret in [
        user_api_key.as_str(),
        tool_bearer.as_str(),
        tool_api_key.as_str(),
        diagnostic_bearer.as_str(),
    ] {
        assert!(!material.contains(secret), "leaked generated fixture");
    }
    assert!(material.contains("code=SECRETCODE"));
}

#[test]
fn conversation_replay_recovery_summary_tolerates_malformed_jsonl() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("safe").unwrap();
    let events = [
        SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"objective survives malformed line"}),
        ),
        SessionEvent::new(
            "tool_result",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"call_id":"malformed_safe","result":{"tool_name":"subagents","success":true,"content":"PASS after malformed line"}}),
        ),
        SessionEvent::new(
            "diagnostic",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"message":"failed to read provider error body"}),
        ),
        SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"continue after malformed"}),
        ),
    ];
    fs::create_dir_all(session.path().parent().unwrap()).unwrap();
    fs::write(
        session.path(),
        format!(
            "{}\nmalformed sk-malformedSecret999 line\n{}\n{}\n{}\n",
            serde_json::to_string(&events[0]).unwrap(),
            serde_json::to_string(&events[1]).unwrap(),
            serde_json::to_string(&events[2]).unwrap(),
            serde_json::to_string(&events[3]).unwrap()
        ),
    )
    .unwrap();
    crate::sessions::secure_test_session_root(session.path().parent().unwrap());

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert_eq!(replay.session_read_diagnostics.len(), 1);
    assert_eq!(replay.session_read_diagnostics[0].line, 2);
    assert!(
        !replay.session_read_diagnostics[0]
            .message
            .contains("sk-malformedSecret999")
    );
    assert!(material.contains("objective survives malformed line"));
    assert!(material.contains("PASS after malformed line"));
    assert!(material.contains("continue after malformed"));
}

#[test]
fn conversation_replay_detects_provider_body_diagnostics() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    for diagnostic in [
        "request body failed before provider response",
        "response body stream ended early",
        "failed to read provider error body",
    ] {
        append_test_event(
            &session,
            temp.path(),
            "user_input",
            json!({"text": diagnostic}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id": format!("call_{diagnostic}"), "name":"read", "arguments":{}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "diagnostic",
            json!({"message": diagnostic}),
        );
    }
    append_test_event(&session, temp.path(), "user_input", json!({"text":"after"}));

    let replay = build_conversation_replay(Some(&session)).unwrap();

    let summary_count = replay
        .items
        .iter()
        .filter(|item| {
            matches!(
                item,
                ProviderConversationItem::Message(message)
                    if message.content.contains("Session recovery summary")
            )
        })
        .count();
    assert_eq!(summary_count, 3);
    assert!(
        replay
            .items
            .iter()
            .filter_map(|item| match item {
                ProviderConversationItem::Message(message)
                    if message.content.contains("Session recovery summary") =>
                {
                    Some(&message.content)
                }
                _ => None,
            })
            .all(|summary| summary.contains("provider_body_error"))
    );
}

#[test]
fn conversation_replay_does_not_recover_unrelated_local_diagnostic() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"local shell failure should not become context"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"local_diag_call","name":"bash","arguments":{}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "diagnostic",
        json!({"message":"shell command exited with status 1"}),
    );
    append_test_event(&session, temp.path(), "user_input", json!({"text":"after"}));

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("after"));
    assert!(!material.contains("Session recovery summary"));
    assert!(!material.contains("local shell failure should not become context"));
    assert!(!material.contains("local_diag_call"));
}

#[test]
fn conversation_replay_preserves_consecutive_historical_user_only_turns() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"first historical user-only turn"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"second historical user-only turn"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "assistant_output",
        json!({"text":"answer to second turn"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("first historical user-only turn"));
    assert!(material.contains("second historical user-only turn"));
    assert!(material.contains("answer to second turn"));
}

#[test]
fn conversation_replay_skips_balanced_tool_turn_with_provider_failure_and_no_assistant_answer() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"safe prior"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "assistant_output",
        json!({"text":"done"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"failed turn"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"call_failed","name":"read","arguments":{"path":"x"}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_result",
        json!({"call_id":"call_failed","result":{"tool_name":"read","success":true,"content":"failed output"}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "diagnostic",
        json!({"message":"provider stream ended with failed or incomplete response: response.failed"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"latest pending"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("safe prior"));
    assert!(material.contains("done"));
    assert!(material.contains("latest pending"));
    assert!(material.contains("failed turn"));
    assert!(!material.contains("call_failed"));
    assert!(material.contains("failed output"));
    assert!(
        replay
            .replay_diagnostics
            .iter()
            .any(|d| d.contains("recovered_failed_historical_turn"))
    );
}

#[test]
fn conversation_replay_uses_local_diagnostic_as_skip_evidence_without_replaying_it() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let diagnostic = "response.failed LOCAL_DIAGNOSTIC_MARKER";
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"do tool"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"call_diag","name":"read","arguments":{}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "diagnostic",
        json!({"message": diagnostic}),
    );
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"pending"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("pending"));
    assert!(material.contains("do tool"));
    assert!(material.contains("tool=read"));
    assert!(!material.contains("call_diag"));
    assert!(!material.contains("LOCAL_DIAGNOSTIC_MARKER"));
    assert!(!material.contains("response.failed"));
}

#[test]
fn conversation_replay_keeps_only_latest_pending_user_input_after_failed_retries() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"old ok"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "assistant_output",
        json!({"text":"old answer"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"retry one"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"retry_one","name":"read","arguments":{}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "diagnostic",
        json!({"message":"failed or incomplete response"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"retry two"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"retry_two","name":"read","arguments":{}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "diagnostic",
        json!({"message":"response.incomplete"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"final pending"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("old ok"));
    assert!(material.contains("old answer"));
    assert!(material.contains("final pending"));
    assert!(material.contains("retry one"));
    assert!(material.contains("retry two"));
    let summary_count = replay
        .items
        .iter()
        .filter(|item| {
            matches!(
                item,
                ProviderConversationItem::Message(message)
                    if message.content.contains("Session recovery summary")
            )
        })
        .count();
    assert_eq!(summary_count, 2);
}

#[test]
fn conversation_replay_skips_failed_oversized_turn_and_keeps_later_user_input() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let poison = "POISON".repeat(100_000);
    append_test_event(&session, temp.path(), "user_input", json!({"text":"safe"}));
    append_test_event(
        &session,
        temp.path(),
        "assistant_output",
        json!({"text":"answer"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"oversized failed"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"huge_call","name":"read","arguments":{}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_result",
        json!({"call_id":"huge_call","result":{"tool_name":"read","success":true,"content":poison}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "diagnostic",
        json!({"message":"response.failed"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"Just respond HI"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("safe"));
    assert!(material.contains("answer"));
    assert!(material.contains("Just respond HI"));
    assert!(material.contains("oversized failed"));
    assert!(!material.contains("huge_call"));
    assert!(!material.contains("POISON"));
}

#[test]
fn conversation_replay_drops_eof_uncommitted_tool_call_but_keeps_user() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"pending with partial tool"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"eof_call","name":"read","arguments":{"path":"x"}}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("pending with partial tool"));
    assert!(!material.contains("eof_call"));
    assert!(!material.contains("function_call"));
}

#[test]
fn conversation_replay_drops_eof_uncommitted_tool_pair_but_keeps_user() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"pending with partial tool pair"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"eof_pair","name":"read","arguments":{}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_result",
        json!({"call_id":"eof_pair","result":{"tool_name":"read","success":true,"content":"partial result"}}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("pending with partial tool pair"));
    assert!(!material.contains("eof_pair"));
    assert!(!material.contains("partial result"));
}

#[test]
fn conversation_replay_replays_failed_partial_assistant_chunk() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"chunk failed"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "assistant_chunk",
        json!({"text":"partial answer"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "turn_status",
        json!({"status":"failed", "assistant_text":"partial answer"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"new pending"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("new pending"));
    assert!(material.contains("chunk failed"));
    assert!(material.contains("partial answer"));
    assert!(replay.replay_diagnostics.iter().any(|diagnostic| {
        diagnostic.contains("replayed_partial_historical_turn")
            && diagnostic.contains("failed=true")
    }));
}

#[test]
fn conversation_replay_preserves_compaction_required_tool_progress() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"run tool before compaction"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"compact_boundary_call","name":"read","arguments":{}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_result",
        json!({"call_id":"compact_boundary_call","result":{"tool_name":"read","success":true,"content":"COMPACTION_BOUNDARY_RESULT"}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "turn_status",
        json!({"status":"compaction_required", "assistant_text":"tool phase"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("run tool before compaction"));
    assert!(material.contains("compact_boundary_call"));
    assert!(material.contains("COMPACTION_BOUNDARY_RESULT"));
    assert!(material.contains("tool phase"));
}

#[test]
fn conversation_replay_replays_legacy_canceled_partial_assistant_chunk_at_eof() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"cancelled prompt"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "assistant_chunk",
        json!({"text":"partial cancelled answer"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "turn_status",
        json!({"status":"canceled", "assistant_text":"partial cancelled answer"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("cancelled prompt"));
    assert!(material.contains("partial cancelled answer"));
    assert!(replay.replay_diagnostics.iter().any(|diagnostic| {
        diagnostic.contains("replayed_partial_historical_turn")
            && diagnostic.contains("cancelled=true")
    }));
}

#[test]
fn conversation_replay_keeps_terminal_status_with_malformed_assistant_text() {
    for (status, diagnostic_marker) in [("failed", "failed=true"), ("cancelled", "cancelled=true")]
    {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let prompt = format!("{status} prompt");
        append_test_event(&session, temp.path(), "user_input", json!({"text": prompt}));
        append_test_event(
            &session,
            temp.path(),
            "assistant_chunk",
            json!({"text":"partial assistant survives"}),
        );
        append_test_event(
            &session,
            temp.path(),
            "tool_call",
            json!({"id":"interrupted_call","name":"read","arguments":{"path":"draft.txt"}}),
        );
        append_test_event(
            &session,
            temp.path(),
            "turn_status",
            json!({"status": status, "assistant_text": {"not": "text"}}),
        );

        let replay = build_conversation_replay(Some(&session)).unwrap();
        let material = replay_material(&replay);

        assert!(material.contains(&prompt), "{status}: {material}");
        assert!(
            material.contains("partial assistant survives"),
            "{status}: {material}"
        );
        assert!(
            !material.contains("interrupted_call"),
            "{status}: {material}"
        );
        assert!(
            replay.replay_diagnostics.iter().any(|diagnostic| {
                diagnostic.contains("replayed_partial_historical_turn")
                    && diagnostic.contains(diagnostic_marker)
            }),
            "{status}: {:?}",
            replay.replay_diagnostics
        );
    }
}

#[test]
fn conversation_replay_oversized_detection_counts_tool_result_original_once() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let large_but_below_uncommitted_limit = "B".repeat(120_000);
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"large failed"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"large_once","name":"read","arguments":{}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_result",
        json!({"call_id":"large_once","result":{"tool_name":"read","success":true,"content":large_but_below_uncommitted_limit}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "diagnostic",
        json!({"message":"response.failed"}),
    );
    append_test_event(&session, temp.path(), "user_input", json!({"text":"after"}));

    let replay = build_conversation_replay(Some(&session)).unwrap();

    assert!(replay.replay_diagnostics.iter().any(|diagnostic| {
        diagnostic.contains("recovered_failed_historical_turn")
            && diagnostic.contains("oversized=false")
    }));
}

#[test]
fn conversation_replay_preserves_successful_large_completed_tool_turn() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"large success"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"large_call","name":"read","arguments":{}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_result",
        json!({"call_id":"large_call","result":{"tool_name":"read","success":true,"content":"A".repeat(REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT + 100)}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "assistant_output",
        json!({"text":"completed"}),
    );
    append_test_event(&session, temp.path(), "user_input", json!({"text":"next"}));

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("large success"));
    assert!(material.contains("large_call"));
    assert!(material.contains("historical replay compacted tool result"));
    assert!(material.contains("completed"));
    assert!(material.contains("next"));
}

#[test]
fn conversation_replay_compacts_oversized_historical_tool_result_output() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"compact"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"compact_call","name":"read","arguments":{}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_result",
        json!({"call_id":"compact_call","result":{"tool_name":"read","success":true,"content":"0123456789".repeat(3_000)}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "assistant_output",
        json!({"text":"ok"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let result = replay
        .items
        .iter()
        .find_map(|item| match item {
            ProviderConversationItem::ToolResult(result) => Some(result),
            _ => None,
        })
        .unwrap();

    assert!(
        result
            .output
            .contains("historical replay compacted tool result")
    );
    assert!(result.output.chars().count() < 30_000);
    assert!(!result.output.contains(&"0123456789".repeat(3_000)));
    assert!(
        replay
            .replay_diagnostics
            .iter()
            .any(|d| d.contains("compacted_historical_tool_result_output"))
    );
}

#[test]
fn historical_tool_output_compaction_preserves_multibyte_suffix_boundary() {
    let edge_chars = REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT / 4;
    let suffix = format!("{}TAIL", "🦀".repeat(edge_chars - 4));
    let output = format!(
        "{}{}",
        "A".repeat(REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT),
        suffix
    );

    let compacted = compact_historical_tool_output(&output, "read", true);

    assert!(compacted.is_char_boundary(compacted.len()));
    assert!(compacted.ends_with(&suffix));
    assert!(compacted.contains("historical replay compacted tool result"));
}

#[test]
fn failed_child_recovery_prefers_authoritative_assistant_output() {
    let temp = TempDir::new().unwrap();
    let sessions_root = temp.path().join("sessions");
    let manager = crate::sessions::SessionManager::new(sessions_root.clone());
    let session = manager.create().unwrap();
    let child_id = "child-replay";
    let child_dir = sessions_root.join("subagents");
    fs::create_dir_all(&child_dir).unwrap();
    let child_path = child_dir.join(format!("{child_id}.jsonl"));
    let child_events = [
        SessionEvent::new(
            "assistant_chunk",
            child_id.to_string(),
            temp.path().to_path_buf(),
            json!({"text":"first "}),
        ),
        SessionEvent::new(
            "assistant_chunk",
            child_id.to_string(),
            temp.path().to_path_buf(),
            json!({"text":"second"}),
        ),
        SessionEvent::new(
            "assistant_output",
            child_id.to_string(),
            temp.path().to_path_buf(),
            json!({"text":"first second"}),
        ),
    ];
    fs::write(
        &child_path,
        child_events
            .iter()
            .map(|event| serde_json::to_string(event).unwrap())
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"parent"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"subagents","name":"subagents","arguments":{}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_result",
        json!({
            "call_id":"subagents",
            "result": {
                "tool_name":"subagents",
                "success":true,
                "content": serde_json::to_string(&json!({
                    "results":[{"status":"failed","session_id":child_id,"session_path":child_path}]
                })).unwrap()
            }
        }),
    );
    append_test_event(
        &session,
        temp.path(),
        "turn_status",
        json!({"status":"failed"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"continue"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);
    assert!(material.contains("first second"));
    assert!(!material.contains("first secondfirst second"));
}
