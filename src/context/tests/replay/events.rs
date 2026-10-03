use super::*;

#[test]
fn injection_projection_precedes_history_compaction_and_rejects_incomplete_clearance() {
    use sha2::{Digest, Sha256};
    let raw = format!("{}\nUNTRUSTED_SUFFIX", "x".repeat(30_000));
    for (action, bytes, hash, enforced, withheld) in [
        (
            "allow",
            raw.len(),
            crate::hex::lower_hex(Sha256::digest(raw.as_bytes())),
            true,
            false,
        ),
        (
            "allow",
            16,
            crate::hex::lower_hex(Sha256::digest(raw.as_bytes())),
            true,
            true,
        ),
        ("annotate", raw.len(), "mismatch".into(), true, true),
        ("quarantine", raw.len(), String::new(), true, true),
        ("quarantine", raw.len(), String::new(), false, false),
    ] {
        let temp = TempDir::new().unwrap();
        let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        for (kind, payload) in [
            ("user_input", json!({"text": "Read source"})),
            (
                "tool_call",
                json!({"id": "read_1", "name": "read", "arguments": {}}),
            ),
            (
                "tool_result",
                json!({"call_id": "read_1", "result": {
                    "tool_name": "read", "success": true, "content": raw,
                    "metadata": {"prompt_injection_protection": {"action": action, "enforced": enforced, "assessed_bytes": bytes, "sha256": hash}}
                }}),
            ),
            ("assistant_output", json!({"text": "Done"})),
            ("turn_status", json!({"status": "complete"})),
        ] {
            append_test_event(&session, temp.path(), kind, payload);
        }
        let replay = build_conversation_replay(Some(&session)).unwrap();
        let result = replay
            .items
            .iter()
            .find_map(|item| match item {
                ProviderConversationItem::ToolResult(result) => Some(result),
                _ => None,
            })
            .unwrap();
        assert_eq!(result.output.contains("withheld"), withheld);
        assert_eq!(result.output.contains("xxxxxxxx"), !withheld);
        assert!(!result.output.contains("UNTRUSTED_SUFFIX") || !withheld);
        let events = session
            .read_events()
            .unwrap()
            .into_iter()
            .filter(|event| event.event_type != "tool_call")
            .collect::<Vec<_>>();
        let orphan = build_conversation_replay_from_events(session.id(), &events);
        assert_eq!(
            replay_material(&orphan).contains("UNTRUSTED_SUFFIX"),
            !enforced
        );
    }
}

#[test]
fn protected_code_mode_replay_preserves_completed_actions_without_untrusted_output() {
    for action in ["pending", "quarantine"] {
        let temp = TempDir::new().unwrap();
        let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        let execution = json!({"successful": 1, "changed_paths": ["done.txt"]});
        for (kind, payload) in [
            (
                "user_input",
                json!({"text": "Write done.txt and inspect output"}),
            ),
            (
                "tool_call",
                json!({"id": "batch", "name": "code_mode", "arguments": {}}),
            ),
            (
                "tool_result",
                json!({"call_id": "batch", "result": {
                    "tool_name": "code_mode", "success": true,
                    "content": json!({"value": "UNTRUSTED_CONTENT", "execution": execution}).to_string(),
                    "metadata": {
                        "code_mode_execution": execution,
                        "prompt_injection_protection": {"action": action, "enforced": true}
                    }
                }}),
            ),
            ("turn_status", json!({"status": "complete"})),
        ] {
            append_test_event(&session, temp.path(), kind, payload);
        }
        let replay = build_conversation_replay(Some(&session)).unwrap();
        let result = replay
            .items
            .iter()
            .find_map(|item| match item {
                ProviderConversationItem::ToolResult(result) => Some(result),
                _ => None,
            })
            .unwrap();
        assert!(result.output.contains("withheld"));
        assert!(!result.output.contains("UNTRUSTED_CONTENT"));
        assert!(result.output.contains(&execution.to_string()));
    }
}

#[test]
fn durable_full_text_repairs_missing_chunks_across_tool_continuations() {
    for status in ["complete", "cancelled", "failed"] {
        for lost_output in [false, true] {
            for final_chunk in ["", "first", "first segment. again λ\n\nFinal paragraph."] {
                let temp = TempDir::new().unwrap();
                let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
                let session = manager.create().unwrap();
                append_test_event(
                    &session,
                    temp.path(),
                    "user_input",
                    json!({"text":"question"}),
                );
                for (call_id, text) in [("call_1", "first segment."), ("call_2", "second segment.")]
                {
                    append_test_event(
                        &session,
                        temp.path(),
                        "assistant_chunk",
                        json!({"text": if lost_output { text } else { "" }}),
                    );
                    if !lost_output {
                        // A full segment record can survive a failed chunk append.
                        append_test_event(
                            &session,
                            temp.path(),
                            "assistant_output",
                            json!({"text":text}),
                        );
                    }
                    append_test_event(
                        &session,
                        temp.path(),
                        "tool_call",
                        json!({
                            "id":call_id, "name":"read", "arguments":{}
                        }),
                    );
                    append_test_event(
                        &session,
                        temp.path(),
                        "tool_result",
                        json!({
                            "call_id":call_id,
                            "result":{"tool_name":"read", "success":true, "content":"ok"}
                        }),
                    );
                }
                append_test_event(
                    &session,
                    temp.path(),
                    "assistant_chunk",
                    json!({"text":final_chunk}),
                );
                let final_text = "first segment. again λ\n\nFinal paragraph.";
                if !lost_output {
                    append_test_event(
                        &session,
                        temp.path(),
                        "assistant_output",
                        json!({"text":final_text}),
                    );
                }
                // provider_stream adds separators to cumulative output, not durable chunks.
                append_test_event(
                    &session,
                    temp.path(),
                    "turn_status",
                    json!({
                        "status":status,
                        "assistant_text":format!("first segment.\n\nsecond segment.\n\n{final_text}")
                    }),
                );
                let replay = build_conversation_replay(Some(&session)).unwrap();
                let ordered: Vec<_> = replay
                    .items
                    .iter()
                    .map(|item| match item {
                        ProviderConversationItem::Message(message) => {
                            format!("{:?}:{}", message.role, message.content)
                        }
                        ProviderConversationItem::ResponseItem(item) => {
                            format!("call:{}", item["call_id"].as_str().unwrap())
                        }
                        ProviderConversationItem::ToolResult(result) => {
                            format!("result:{}:{}", result.call_id, result.output)
                        }
                        other => panic!("unexpected replay item: {other:?}"),
                    })
                    .collect();
                assert_eq!(
                    ordered,
                    [
                        "User:question",
                        "Assistant:first segment.",
                        "call:call_1",
                        "result:call_1:ok",
                        "Assistant:second segment.",
                        "call:call_2",
                        "result:call_2:ok",
                        "Assistant:first segment. again λ\n\nFinal paragraph.",
                    ],
                    "{status}, lost_output={lost_output}, final_chunk={final_chunk:?}"
                );
            }
        }
    }
}

#[test]
fn conversation_replay_drops_incomplete_marked_user_only_turn() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    for (kind, payload) in [
        (
            SessionEventKind::UserInput,
            json!({"text":"unreliable prompt"}),
        ),
        (SessionEventKind::TurnStatus, json!({"status":"incomplete"})),
    ] {
        session
            .append(&SessionEvent::new_kind(
                kind,
                session.id().to_string(),
                temp.path().to_path_buf(),
                payload,
            ))
            .unwrap();
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();

    assert!(replay.items.is_empty());
    assert!(
        replay
            .replay_diagnostics
            .iter()
            .any(|message| { message.contains("dropped_incomplete_historical_user_only_turn") })
    );
}

#[test]
fn full_conversation_replay_reads_all_provider_visible_events_in_order() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let call_item = json!({
        "type": "function_call",
        "call_id": "call_1",
        "name": "read",
        "arguments": "{\"path\":\"a.txt\"}",
        "status": "completed"
    });
    for (event_type, payload) in [
        ("user_input", json!({"text":"old request"})),
        ("assistant_chunk", json!({"text":"I'll read."})),
        ("assistant_output", json!({"text":"I'll read."})),
        ("provider_response_item", json!({"item": call_item.clone()})),
        (
            "tool_call",
            json!({"id":"call_1","name":"read","arguments":{"path":"a.txt"}}),
        ),
        (
            "tool_result",
            json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"file contents"}}),
        ),
        ("assistant_chunk", json!({"text":"Found it."})),
        ("assistant_output", json!({"text":"Found it."})),
        ("user_input", json!({"text":"next request"})),
    ] {
        session
            .append(&SessionEvent::new(
                event_type,
                session.id().to_string(),
                temp.path().to_path_buf(),
                payload,
            ))
            .unwrap();
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();
    assert_eq!(replay.legacy_lossy_events, Vec::<String>::new());
    assert!(matches!(
        &replay.items[0],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User && message.content == "old request"
    ));
    assert!(matches!(
        &replay.items[1],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::Assistant && message.content == "I'll read."
    ));
    assert_eq!(
        replay.items[2],
        ProviderConversationItem::ResponseItem(call_item)
    );
    assert!(matches!(
        &replay.items[3],
        ProviderConversationItem::ToolResult(result)
            if result.call_id == "call_1" && result.output == "file contents"
    ));
    assert!(matches!(
        &replay.items[4],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::Assistant && message.content == "Found it."
    ));
    assert!(matches!(
        &replay.items[5],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User && message.content == "next request"
    ));
}

#[test]
fn auto_recovery_continue_replays_inside_active_turn() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    for (event_type, payload) in [
        ("user_input", json!({"text":"initial request"})),
        ("assistant_chunk", json!({"text":"partial answer"})),
        (
            "user_input",
            json!({"text":"Continue", "auto_recovery": true, "reason":"incomplete_semantic_progress_timeout"}),
        ),
        ("assistant_chunk", json!({"text":" final answer"})),
        ("assistant_output", json!({"text":" final answer"})),
    ] {
        append_test_event(&session, temp.path(), event_type, payload);
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();

    assert_eq!(
        replay.items,
        vec![
            user_message("initial request"),
            assistant_message("partial answer"),
            user_message("Continue"),
            assistant_message(" final answer"),
        ]
    );
}

#[test]
fn dangling_tool_intent_recovery_replays_inside_active_turn() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let prompt = crate::agent::recovery::DANGLING_TOOL_INTENT_PROMPT;
    for (event_type, payload) in [
        ("user_input", json!({"text":"initial request"})),
        (
            "assistant_chunk",
            json!({"text":"Let me actually invoke the browser and subagents tools now."}),
        ),
        (
            "user_input",
            json!({"text":prompt,"auto_recovery":true,"reason":crate::agent::recovery::DANGLING_TOOL_INTENT_REASON}),
        ),
        ("assistant_chunk", json!({"text":"final answer"})),
        ("assistant_output", json!({"text":"final answer"})),
    ] {
        append_test_event(&session, temp.path(), event_type, payload);
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();

    assert_eq!(
        replay.items,
        vec![
            user_message("initial request"),
            assistant_message("Let me actually invoke the browser and subagents tools now."),
            user_message(prompt),
            assistant_message("final answer"),
        ]
    );
}

#[test]
fn dangling_tool_intent_recovery_requires_the_canonical_prompt() {
    for invalid_text in [
        "",
        "modified corrective prompt",
        "Please continue with the task.",
    ] {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        for (event_type, payload) in [
            ("user_input", json!({"text":"initial request"})),
            (
                "assistant_chunk",
                json!({"text":"I'll invoke browser now."}),
            ),
            (
                "user_input",
                json!({
                    "text":invalid_text,
                    "auto_recovery":true,
                    "reason":crate::agent::recovery::DANGLING_TOOL_INTENT_REASON
                }),
            ),
            ("assistant_chunk", json!({"text":"final answer"})),
            ("assistant_output", json!({"text":"final answer"})),
        ] {
            append_test_event(&session, temp.path(), event_type, payload);
        }

        let replay = build_conversation_replay(Some(&session)).unwrap();

        assert_eq!(
            replay.items,
            vec![
                user_message(invalid_text),
                assistant_message("final answer")
            ],
            "invalid recovery prompt was treated as active-turn recovery: {invalid_text:?}"
        );
    }
}

#[test]
fn normal_continue_does_not_replay_inside_active_turn() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    for (event_type, payload) in [
        ("user_input", json!({"text":"initial request"})),
        ("assistant_chunk", json!({"text":"partial answer"})),
        ("user_input", json!({"text":"Continue"})),
        ("assistant_output", json!({"text":"later answer"})),
    ] {
        append_test_event(&session, temp.path(), event_type, payload);
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();

    assert_eq!(
        replay.items,
        vec![user_message("Continue"), assistant_message("later answer")]
    );
}

#[test]
fn mid_run_steering_user_input_preserves_preceding_tool_lifecycle_on_replay() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let call_item = function_call_item("call_1", "read");
    for (event_type, payload) in [
        ("user_input", json!({"text":"initial request"})),
        ("assistant_chunk", json!({"text":"I'll read."})),
        ("provider_response_item", json!({"item": call_item.clone()})),
        (
            "tool_result",
            json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"file contents"}}),
        ),
        (
            "user_input",
            json!({"text":"Steering update from user while current run was active:\n\nstay focused"}),
        ),
        ("assistant_chunk", json!({"text":"Done."})),
        ("assistant_output", json!({"text":"Done."})),
    ] {
        append_test_event(&session, temp.path(), event_type, payload);
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();

    assert_eq!(replay.legacy_lossy_events, Vec::<String>::new());
    assert_eq!(
        replay.items,
        vec![
            user_message("initial request"),
            assistant_message("I'll read."),
            ProviderConversationItem::ResponseItem(call_item),
            tool_result("call_1", "read", "file contents"),
            user_message("Steering update from user while current run was active:\n\nstay focused"),
            assistant_message("Done."),
        ]
    );
}

#[test]
fn text_only_steering_after_completed_assistant_continues_active_turn() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    for (event_type, payload) in [
        ("user_input", json!({"text":"initial request"})),
        ("assistant_chunk", json!({"text":"first text-only answer"})),
        ("assistant_output", json!({"text":"first text-only answer"})),
        (
            "user_input",
            json!({"text":"Steering update from user while current run was active:\n\nrevise with detail"}),
        ),
        ("assistant_chunk", json!({"text":"continuation answer"})),
        ("assistant_output", json!({"text":"continuation answer"})),
    ] {
        append_test_event(&session, temp.path(), event_type, payload);
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();

    assert_eq!(
        replay.items,
        vec![
            user_message("initial request"),
            assistant_message("first text-only answer"),
            user_message(
                "Steering update from user while current run was active:\n\nrevise with detail"
            ),
            assistant_message("continuation answer"),
        ]
    );
}

#[test]
fn normal_user_input_after_completed_tool_turn_still_starts_new_replay_turn() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let call_item = function_call_item("call_1", "read");
    for (event_type, payload) in [
        ("user_input", json!({"text":"initial request"})),
        ("assistant_chunk", json!({"text":"I'll read."})),
        ("provider_response_item", json!({"item": call_item.clone()})),
        (
            "tool_result",
            json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"file contents"}}),
        ),
        ("assistant_output", json!({"text":" Done."})),
        ("user_input", json!({"text":"next normal request"})),
    ] {
        append_test_event(&session, temp.path(), event_type, payload);
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();

    assert_eq!(
        replay.items,
        vec![
            user_message("initial request"),
            assistant_message("I'll read."),
            ProviderConversationItem::ResponseItem(call_item),
            tool_result("call_1", "read", "file contents"),
            assistant_message(" Done."),
            user_message("next normal request"),
        ]
    );
}

#[test]
fn multiple_mid_run_steering_inputs_across_tool_boundaries_replay_in_provider_order() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let first_call = function_call_item("call_1", "read");
    let second_call = function_call_item("call_2", "bash");
    for (event_type, payload) in [
        ("user_input", json!({"text":"initial request"})),
        ("assistant_chunk", json!({"text":"Read first."})),
        (
            "provider_response_item",
            json!({"item": first_call.clone()}),
        ),
        (
            "tool_result",
            json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"first output"}}),
        ),
        (
            "user_input",
            json!({"text":"Steering update from user while current run was active:\n\nsteering one"}),
        ),
        ("assistant_chunk", json!({"text":"Run command."})),
        (
            "provider_response_item",
            json!({"item": second_call.clone()}),
        ),
        (
            "tool_result",
            json!({"call_id":"call_2","result":{"tool_name":"bash","success":true,"content":"second output"}}),
        ),
        (
            "user_input",
            json!({"text":"Steering update from user while current run was active:\n\nsteering two"}),
        ),
        ("assistant_chunk", json!({"text":"Finished."})),
        ("assistant_output", json!({"text":"Finished."})),
    ] {
        append_test_event(&session, temp.path(), event_type, payload);
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();

    assert_eq!(
        replay.items,
        vec![
            user_message("initial request"),
            assistant_message("Read first."),
            ProviderConversationItem::ResponseItem(first_call),
            tool_result("call_1", "read", "first output"),
            user_message("Steering update from user while current run was active:\n\nsteering one"),
            assistant_message("Run command."),
            ProviderConversationItem::ResponseItem(second_call),
            tool_result("call_2", "bash", "second output"),
            user_message("Steering update from user while current run was active:\n\nsteering two"),
            assistant_message("Finished."),
        ]
    );
}

#[test]
fn steering_input_followed_immediately_by_another_tool_call_replays_as_turn_continuation() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let first_call = function_call_item("call_1", "read");
    let second_call = function_call_item("call_2", "bash");
    for (event_type, payload) in [
        ("user_input", json!({"text":"initial request"})),
        (
            "provider_response_item",
            json!({"item": first_call.clone()}),
        ),
        (
            "tool_result",
            json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"first output"}}),
        ),
        (
            "user_input",
            json!({"text":"Steering update from user while current run was active:\n\nuse bash next"}),
        ),
        (
            "provider_response_item",
            json!({"item": second_call.clone()}),
        ),
        (
            "tool_result",
            json!({"call_id":"call_2","result":{"tool_name":"bash","success":true,"content":"second output"}}),
        ),
        ("assistant_output", json!({"text":"done"})),
    ] {
        append_test_event(&session, temp.path(), event_type, payload);
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();

    assert_eq!(
        replay.items,
        vec![
            user_message("initial request"),
            ProviderConversationItem::ResponseItem(first_call),
            tool_result("call_1", "read", "first output"),
            user_message(
                "Steering update from user while current run was active:\n\nuse bash next"
            ),
            ProviderConversationItem::ResponseItem(second_call),
            tool_result("call_2", "bash", "second output"),
            assistant_message("done"),
        ]
    );
}

#[test]
fn conversation_replay_downgrades_orphan_tool_results_without_structured_replay() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    for (event_type, payload) in [
        ("user_input", json!({"text":"old request"})),
        (
            "tool_result",
            json!({"call_id":"orphan_call","result":{"tool_name":"read","success":true,"content":"orphan output"}}),
        ),
        (
            "provider_response_item",
            json!({"item":{"type":"function_call_output","call_id":"orphan_provider","output":"provider orphan"}}),
        ),
        ("assistant_output", json!({"text":"done"})),
    ] {
        session
            .append(&SessionEvent::new(
                event_type,
                session.id().to_string(),
                temp.path().to_path_buf(),
                payload,
            ))
            .unwrap();
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();
    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::LegacyReplayNote { event_type, content }
            if event_type == "tool_result" && content.contains("orphan output")
    )));
    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::LegacyReplayNote { event_type, content }
            if event_type == "provider_response_item" && content.contains("provider orphan")
    )));
    assert!(!replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::ToolResult(result) if result.call_id == "orphan_call"
    )));
    assert!(!replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::ResponseItem(value)
            if value.get("type").and_then(Value::as_str) == Some("function_call_output")
    )));
    assert!(
        replay
            .replay_diagnostics
            .iter()
            .any(|message| message.contains("downgraded_orphan_session_tool_result"))
    );
    assert!(
        replay
            .replay_diagnostics
            .iter()
            .any(|message| message.contains("downgraded_orphan_provider_tool_result"))
    );
}

#[test]
fn conversation_replay_downgrades_orphan_tool_result_with_call_id() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    for (event_type, payload) in [
        ("user_input", json!({"text":"old request"})),
        (
            "tool_call",
            json!({"id":"call_1","name":"read","arguments":{"path":"a.txt"}}),
        ),
        (
            "tool_result",
            json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"matched output"}}),
        ),
        (
            "tool_result",
            json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"orphan duplicate output"}}),
        ),
        ("assistant_output", json!({"text":"done"})),
    ] {
        session
            .append(&SessionEvent::new(
                event_type,
                session.id().to_string(),
                temp.path().to_path_buf(),
                payload,
            ))
            .unwrap();
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let structured_results = replay
        .items
        .iter()
        .filter(|item| {
            matches!(
                item,
                ProviderConversationItem::ToolResult(result) if result.call_id == "call_1"
            )
        })
        .count();

    assert_eq!(structured_results, 1);
    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::ToolResult(result)
            if result.output == "matched output"
    )));
    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::LegacyReplayNote { event_type, content }
            if event_type == "tool_result" && content.contains("orphan duplicate output")
    )));
    assert!(replay.replay_diagnostics.iter().any(|message| {
        message.contains("downgraded_orphan_session_tool_result") && message.contains("call_1")
    }));
}

#[test]
fn full_conversation_replay_excludes_local_only_session_events() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    for event_type in [
        "hook_diagnostic",
        "hook_lifecycle",
        "hook_context_injection",
        "context_cache",
        "session_title",
        "diagnostic",
    ] {
        session
            .append(&SessionEvent::new(
                event_type,
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"message":"LOCAL_ONLY_MARKER"}),
            ))
            .unwrap();
    }
    session
        .append(&SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"visible"}),
        ))
        .unwrap();

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = conversation_cache_material("p", "m", "sys", &replay.items);
    assert!(material.contains("visible"));
    assert!(!material.contains("LOCAL_ONLY_MARKER"));
}

#[test]
fn provider_stream_trace_is_local_only_and_not_replayed() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"visible"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "provider_stream_trace",
        json!({"pending_tools":[{"argument_sha256":"trace_hash_marker_123"}]}),
    );
    append_test_event(
        &session,
        temp.path(),
        "assistant_output",
        json!({"text":"done"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = conversation_cache_material("p", "m", "sys", &replay.items);
    let debug = format!("{replay:?}");

    assert!(material.contains("visible"));
    assert!(material.contains("done"));
    for provider_context in [material, debug] {
        assert!(!provider_context.contains("provider_stream_trace"));
        assert!(!provider_context.contains("trace_hash_marker_123"));
    }
    assert!(
        !replay
            .legacy_lossy_events
            .contains(&"provider_stream_trace".to_string())
    );
}

#[test]
fn hook_context_injection_audit_is_local_only_but_provider_context_replays() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    for (event_type, payload) in [
        ("user_input", json!({"text":"start"})),
        (
            "tool_call",
            json!({"id":"call_1","name":"read","arguments":{"path":"a.txt"}}),
        ),
        (
            "tool_result",
            json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"file text"}}),
        ),
        (
            "hook_context_injection",
            json!({"status":"success","label":"audit","item_count":1,"byte_count":21}),
        ),
        (
            "provider_context_item",
            json!({"role":"user","content":"injected memory note"}),
        ),
        ("assistant_output", json!({"text":"done"})),
    ] {
        append_test_event(&session, temp.path(), event_type, payload);
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(replay.items.windows(2).any(|pair| matches!(
        (&pair[0], &pair[1]),
        (
            ProviderConversationItem::ToolResult(result),
            ProviderConversationItem::Message(message),
        ) if result.output == "file text" && message.content == "injected memory note"
    )));
    assert!(material.contains("injected memory note"));
    assert!(!material.contains("hook_context_injection"));
}
#[test]
fn conversation_replay_exposes_only_compaction_summary_not_checkpoint_aggregate() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "compaction",
        json!({
            "schema_version": 1,
            "summary": "intended summary boundary",
            "provider": "provider-marker",
            "model": "model-marker",
            "aggregate": {
                "first_user_input_text": "first-user-marker",
                "session_path": "session-path-marker",
                "latest_title": "title-marker",
                "aggregate_marker": "aggregate-marker",
                "secret": "sk-compaction-secret-marker"
            },
            "cutoff_event_count": 0
        }),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let replay_payload = serde_json::to_string(&replay.items).unwrap();
    assert!(replay_payload.contains("intended summary boundary"));
    for marker in [
        "first-user-marker",
        "session-path-marker",
        "title-marker",
        "aggregate-marker",
        "sk-compaction-secret-marker",
        "provider-marker",
        "model-marker",
    ] {
        assert!(!replay_payload.contains(marker), "leaked marker: {marker}");
    }
}

#[test]
fn conversation_replay_ignores_reasoning_summary_but_keeps_reasoning_item() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let reasoning_item = json!({
        "id":"rs_1",
        "type":"reasoning",
        "summary":[{"type":"summary_text","text":"provider summary"}],
        "encrypted_content":{"nested":[{"encrypted_content":"CACHE_OPAQUE"}]}
    });
    for (event_type, payload) in [
        ("user_input", json!({"text":"hello"})),
        ("reasoning_summary", json!({"text":"provider summary"})),
        (
            "provider_response_item",
            json!({"item": reasoning_item.clone()}),
        ),
        ("assistant_output", json!({"text":"answer"})),
    ] {
        session
            .append(&SessionEvent::new(
                event_type,
                session.id().to_string(),
                temp.path().to_path_buf(),
                payload,
            ))
            .unwrap();
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = conversation_cache_material("p", "m", "sys", &replay.items);

    assert!(!material.contains("reasoning_summary"));
    let replay_serialized = serde_json::to_string(&replay.items).unwrap();
    assert!(replay_serialized.contains("\"type\":\"reasoning"));
    assert!(!replay_serialized.contains("CACHE_OPAQUE"));
}

#[test]
fn legacy_text_only_session_replays_best_effort() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    for (event_type, payload) in [
        ("user_input", json!({"text":"hello"})),
        ("assistant_output", json!({"text":"hi there"})),
    ] {
        session
            .append(&SessionEvent::new(
                event_type,
                session.id().to_string(),
                temp.path().to_path_buf(),
                payload,
            ))
            .unwrap();
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();
    assert_eq!(replay.legacy_lossy_events, Vec::<String>::new());
    assert!(matches!(
        &replay.items[0],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User && message.content == "hello"
    ));
    assert!(matches!(
        &replay.items[1],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::Assistant && message.content == "hi there"
    ));
}

#[test]
fn conversation_replay_skips_whitespace_only_assistant_messages() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    for (event_type, payload) in [
        ("user_input", json!({"text":"hello"})),
        ("assistant_chunk", json!({"text":"\n\n"})),
        ("assistant_output", json!({"text":"\n\n"})),
        ("user_input", json!({"text":"next"})),
        ("assistant_output", json!({"text":"\nvisible\n"})),
    ] {
        session
            .append(&SessionEvent::new(
                event_type,
                session.id().to_string(),
                temp.path().to_path_buf(),
                payload,
            ))
            .unwrap();
    }

    let replay = build_conversation_replay(Some(&session)).unwrap();

    assert_eq!(replay.legacy_lossy_events, Vec::<String>::new());
    assert_eq!(replay.items.len(), 3);
    assert!(matches!(
        &replay.items[0],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User && message.content == "hello"
    ));
    assert!(matches!(
        &replay.items[1],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User && message.content == "next"
    ));
    assert!(matches!(
        &replay.items[2],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::Assistant && message.content == "\nvisible\n"
    ));
}

#[test]
fn legacy_lossy_tool_event_is_marked_not_exact() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    session
        .append(&SessionEvent::new(
            "tool_result",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"result":{"tool_name":"read","success":true,"content":"orphan"}}),
        ))
        .unwrap();

    let replay = build_conversation_replay(Some(&session)).unwrap();
    assert_eq!(replay.legacy_lossy_events, vec!["tool_result"]);
    assert!(matches!(
        &replay.items[0],
        ProviderConversationItem::LegacyReplayNote { event_type, content }
            if event_type == "tool_result" && content.contains("orphan")
    ));
}

#[test]
fn unknown_provider_visible_legacy_event_becomes_replay_note() {
    for (legacy_type, payload, expected_content) in [
        (
            "context_compaction",
            json!({"summary":"old compacted facts"}),
            "old compacted facts",
        ),
        (
            "legacy_text",
            json!({"text":"retained legacy text"}),
            "legacy_text: retained legacy text",
        ),
        (
            "legacy_message",
            json!({"message":"retained legacy message"}),
            "legacy_message: retained legacy message",
        ),
    ] {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                legacy_type,
                session.id().to_string(),
                temp.path().to_path_buf(),
                payload,
            ))
            .unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"new request"}),
            ))
            .unwrap();

        let replay = build_conversation_replay(Some(&session)).unwrap();

        assert_eq!(replay.legacy_lossy_events, vec![legacy_type]);
        assert!(matches!(
            &replay.items[0],
            ProviderConversationItem::LegacyReplayNote { event_type, content }
                if event_type == legacy_type && content.contains(expected_content)
        ));
        assert!(matches!(
            &replay.items[1],
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User && message.content == "new request"
        ));
        assert!(!replay_material(&replay).contains("Latest compacted session summary"));
    }
}

#[test]
fn conversation_replay_tolerates_truncated_session_tail() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("safe").unwrap();
    let first = SessionEvent::new(
        "user_input",
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"text":"survives"}),
    );
    fs::create_dir_all(session.path().parent().unwrap()).unwrap();
    fs::write(
        session.path(),
        format!(
            "{}\n{{\"event_type\":\"assistant_output\",\"payload\":",
            serde_json::to_string(&first).unwrap()
        ),
    )
    .unwrap();
    crate::sessions::secure_test_session_root(session.path().parent().unwrap());

    let replay = build_conversation_replay(Some(&session)).unwrap();

    assert_eq!(replay.session_read_diagnostics.len(), 1);
    assert_eq!(replay.session_read_diagnostics[0].line, 2);
    assert!(matches!(
        &replay.items[0],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User && message.content == "survives"
    ));
}

#[test]
fn provider_session_context_excludes_hook_diagnostics() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let marker = "HOOK_DIAGNOSTIC_PROVIDER_LEAK_MARKER";
    session
        .append(&SessionEvent::new(
            "hook_diagnostic",
            session.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"message": marker, "tool": "bash"}),
        ))
        .unwrap();
    session
        .append(&SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"provider-visible continuity"}),
        ))
        .unwrap();

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let replay_material = conversation_cache_material("p", "m", "sys", &replay.items);
    let persisted = session.read_events().unwrap();

    assert!(
        persisted
            .iter()
            .any(|event| event.event_type == "hook_diagnostic")
    );
    assert!(replay_material.contains("provider-visible continuity"));
    assert!(!replay_material.contains(marker));
    assert!(!replay_material.contains("hook_diagnostic"));
}

#[test]
fn provider_session_context_excludes_hook_lifecycle() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let marker = "HOOK_LIFECYCLE_PROVIDER_LEAK_MARKER";
    session
        .append(&SessionEvent::new(
            "hook_lifecycle",
            session.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({
                "phase":"before_tool",
                "label": marker,
                "target_tool":"bash",
                "status":"success",
                "policy":"warn",
                "target_ran": false
            }),
        ))
        .unwrap();
    session
        .append(&SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"provider-visible continuity"}),
        ))
        .unwrap();

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let replay_material = conversation_cache_material("p", "m", "sys", &replay.items);

    assert!(replay_material.contains("provider-visible continuity"));
    assert!(!replay_material.contains(marker));
    assert!(!replay_material.contains("hook_lifecycle"));
}
