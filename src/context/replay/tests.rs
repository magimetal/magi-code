use super::*;
use chrono::Utc;
use serde_json::json;

fn event(kind: SessionEventKind, payload: Value) -> SessionEvent {
    SessionEvent {
        event_type: kind.as_str().to_string(),
        timestamp: Utc::now(),
        session_id: "session".to_string(),
        cwd: PathBuf::from("/tmp/replay-test"),
        session_path: Some(PathBuf::from("/tmp/replay-test")),
        payload,
    }
}

fn event_for_session(session_id: &str, kind: SessionEventKind, payload: Value) -> SessionEvent {
    let mut event = event(kind, payload);
    event.session_id = session_id.to_string();
    event
}

#[test]
fn legacy_ttsr_injection_event_stays_hidden_on_replay() {
    let line = r#"{"event_type":"ttsr_injection","timestamp":"2026-01-01T00:00:00Z","session_id":"session","cwd":"/tmp/replay-test","payload":{"schema_version":1,"turn_index":0,"request_sequence":0,"rule_source":"builtin","rule_pattern":"danger","matched_text_redacted":"[REDACTED]","reminder":"legacy reminder","aborted_turn":0}}"#;
    let legacy: SessionEvent = serde_json::from_str(line).unwrap();
    assert_eq!(legacy.kind(), Some(SessionEventKind::TtsrInjection));
    let replay = build_conversation_replay_from_events(
        "session",
        &[
            event(SessionEventKind::UserInput, json!({"text":"do safe thing"})),
            legacy,
            event(SessionEventKind::AssistantOutput, json!({"text":"done"})),
            event(
                SessionEventKind::TurnStatus,
                json!({"status":"complete","assistant_text":"done"}),
            ),
        ],
    );

    assert!(replay.legacy_lossy_events.is_empty());
    assert!(!replay.items.iter().any(|item| match item {
        ProviderConversationItem::Message(message) => message.content.contains("legacy reminder"),
        ProviderConversationItem::LegacyReplayNote { event_type, .. } =>
            event_type == "ttsr_injection",
        _ => false,
    }));
}

#[test]
fn skill_suggestion_replays_hint_as_user_message_after_prompt() {
    let hint = "<skill_relevance>\nRelevant to the current request: git-commit. Ignore this if it does not fit what the user actually asked for.\n</skill_relevance>";
    let replay = build_conversation_replay_from_events(
        "session",
        &[
            event(
                SessionEventKind::UserInput,
                json!({"text":"commit my work"}),
            ),
            event(
                SessionEventKind::SkillSuggestion,
                json!({"schema_version": 1, "skill": "git-commit", "gate": 0.8, "fit": 0.9, "hint": hint}),
            ),
        ],
    );

    let user_messages: Vec<&str> = replay
        .items
        .iter()
        .filter_map(|item| match item {
            ProviderConversationItem::Message(message)
                if message.role == crate::providers::MessageRole::User =>
            {
                Some(message.content.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(user_messages, ["commit my work", hint]);
    assert!(replay.legacy_lossy_events.is_empty());
}

#[test]
fn rewind_events_add_sanitized_context_only() {
    let replay = build_conversation_replay_from_events(
        "session",
        &[
            event(SessionEventKind::UserInput, json!({"text":"change files"})),
            event(SessionEventKind::AssistantOutput, json!({"text":"done"})),
            event(
                SessionEventKind::Rewind,
                json!({
                    "target_turn": 1,
                    "latest_turn": 1,
                    "paths": [
                        {"path":"src/lib.rs", "status":"restored"},
                        {"path":"../auth.json", "status":"skip_unavailable"}
                    ],
                    "counts": {"Restored": 1}
                }),
            ),
        ],
    );

    let summary = replay
        .items
        .iter()
        .find_map(|item| match item {
            ProviderConversationItem::Message(message)
                if message.content.contains("Local filesystem rewind applied") =>
            {
                Some(message.content.as_str())
            }
            _ => None,
        })
        .unwrap();
    assert!(summary.contains("src/lib.rs"), "{summary}");
    assert!(summary.contains("<redacted>"), "{summary}");
    assert!(!summary.contains("auth.json"), "{summary}");
    assert!(!summary.contains("old bytes"), "{summary}");
    assert!(!summary.contains("@@"), "{summary}");
}

#[test]
fn failed_empty_terminal_status_retains_user_objective() {
    let replay = build_conversation_replay_from_events(
        "session",
        &[
            event(
                SessionEventKind::UserInput,
                json!({"text":"keep objective"}),
            ),
            event(
                SessionEventKind::TurnStatus,
                json!({"status":"failed","assistant_text":""}),
            ),
        ],
    );

    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User
                && message.content == "keep objective"
    )));
}

#[test]
fn unsafe_abort_recovery_without_assistant_items_replays_user_without_summary() {
    let replay = build_conversation_replay_from_events(
        "session",
        &[
            event(SessionEventKind::UserInput, json!({"text":"recover me"})),
            event(
                SessionEventKind::TurnStatus,
                json!({"status":"cancelled","assistant_text":""}),
            ),
            event(
                SessionEventKind::AbortRecovery,
                json!({
                    "observed_reasoning_delta": true,
                    "unsafe_tool_call_progress": true,
                    "reasoning_preview": "safe preview",
                    "partial_tool_call_summary": "partial provider tool-call progress observed; raw arguments omitted"
                }),
            ),
        ],
    );

    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User
                && message.content == "recover me"
    )));
    let replay_debug = format!("{replay:?}");
    assert!(!replay_debug.contains("Session recovery summary for failed historical turn"));
    assert!(!replay_debug.contains("Abort recovery facts"));
    assert!(!replay_debug.contains("raw arguments omitted"));
}

#[test]
fn partial_tool_call_progress_is_summarized_not_structured_replayed() {
    let replay = build_conversation_replay_from_events(
        "session",
        &[
            event(SessionEventKind::UserInput, json!({"text":"call tool"})),
            event(
                SessionEventKind::ToolCall,
                json!({"id":"call_1","name":"read","arguments":{"path":"file.txt"}}),
            ),
            event(
                SessionEventKind::TurnStatus,
                json!({"status":"failed","assistant_text":""}),
            ),
        ],
    );

    assert!(!replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::ResponseItem(value)
            if value.get("type").and_then(Value::as_str) == Some("function_call")
    )));
    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::Message(message)
            if message.content.contains("Tool calls without recovered result")
                && message.content.contains("read")
    )));
}

#[test]
fn failed_subagents_tool_result_recovers_child_session_snapshot() {
    let temp = tempfile::TempDir::new().unwrap();
    let child_dir = temp.path().join("subagents");
    fs::create_dir_all(&child_dir).unwrap();
    let child_path = child_dir.join("child.jsonl");
    let child_event = SessionEvent {
        event_type: SessionEventKind::AssistantChunk.as_str().to_string(),
        timestamp: Utc::now(),
        session_id: "child".to_string(),
        cwd: temp.path().to_path_buf(),
        session_path: Some(temp.path().to_path_buf()),
        payload: json!({"text":"child checkpoint"}),
    };
    let child_output_event = SessionEvent {
        event_type: SessionEventKind::AssistantOutput.as_str().to_string(),
        timestamp: Utc::now(),
        session_id: "child".to_string(),
        cwd: temp.path().to_path_buf(),
        session_path: Some(temp.path().to_path_buf()),
        payload: json!({"text":" \t"}),
    };
    fs::write(
        &child_path,
        format!(
            "{}\n{}\n",
            serde_json::to_string(&child_event).unwrap(),
            serde_json::to_string(&child_output_event).unwrap()
        ),
    )
    .unwrap();
    let tool_output = json!({
        "summary":{"total":1,"completed":0,"failed":1},
        "results":[{
            "id":"g1",
            "status":"failed",
            "intent":"child",
            "agent":null,
            "identity":null,
            "cwd": temp.path().to_string_lossy(),
            "session_id":"child",
            "session_path": child_path.to_string_lossy(),
            "changed_files":[],
            "output":"child checkpoint",
            "output_truncated":false,
            "error":"planned"
        }]
    })
    .to_string();

    let replay = build_conversation_replay_from_events_with_sessions_root(
        "session",
        &[
            event(SessionEventKind::UserInput, json!({"text":"parent"})),
            event(
                SessionEventKind::ToolCall,
                json!({"id":"subagents_1","name":"subagents","arguments":{}}),
            ),
            event(
                SessionEventKind::ToolResult,
                json!({"call_id":"subagents_1","result":{"tool_name":"subagents","success":false,"content":tool_output}}),
            ),
            event(
                SessionEventKind::TurnStatus,
                json!({"status":"failed","assistant_text":""}),
            ),
        ],
        Some(temp.path()),
    );

    let summary = replay
        .items
        .iter()
        .find_map(|item| match item {
            ProviderConversationItem::Message(message)
                if message.content.contains("child session recovery snapshot") =>
            {
                Some(message.content.as_str())
            }
            _ => None,
        })
        .unwrap();
    assert!(summary.contains("child checkpoint"), "{summary}");
    assert_eq!(summary.matches("child checkpoint").count(), 1, "{summary}");
}

#[test]
fn failed_subagents_tool_result_ignores_session_path_outside_trusted_root() {
    let temp = tempfile::TempDir::new().unwrap();
    let trusted_child_dir = temp.path().join("subagents");
    fs::create_dir_all(&trusted_child_dir).unwrap();
    let trusted_child_path = trusted_child_dir.join("child.jsonl");
    fs::write(&trusted_child_path, "").unwrap();
    let attacker_dir = tempfile::TempDir::new().unwrap();
    let attacker_path = attacker_dir.path().join("child.jsonl");
    let attacker_event = SessionEvent {
        event_type: SessionEventKind::AssistantChunk.as_str().to_string(),
        timestamp: Utc::now(),
        session_id: "child".to_string(),
        cwd: attacker_dir.path().to_path_buf(),
        session_path: Some(attacker_path.clone()),
        payload: json!({"text":"malicious child checkpoint"}),
    };
    fs::write(
        &attacker_path,
        format!("{}\n", serde_json::to_string(&attacker_event).unwrap()),
    )
    .unwrap();
    let tool_output = json!({
        "summary":{"total":1,"completed":0,"failed":1},
        "results":[{
            "id":"g1",
            "status":"failed",
            "intent":"child",
            "agent":null,
            "identity":null,
            "cwd": attacker_dir.path().to_string_lossy(),
            "session_id":"child",
            "session_path": attacker_path.to_string_lossy(),
            "changed_files":[],
            "output":"",
            "output_truncated":false,
            "error":"planned"
        }]
    })
    .to_string();

    let replay = build_conversation_replay_from_events_with_sessions_root(
        "session",
        &[
            event(SessionEventKind::UserInput, json!({"text":"parent"})),
            event(
                SessionEventKind::ToolCall,
                json!({"id":"subagents_1","name":"subagents","arguments":{}}),
            ),
            event(
                SessionEventKind::ToolResult,
                json!({"call_id":"subagents_1","result":{"tool_name":"subagents","success":false,"content":tool_output}}),
            ),
            event(
                SessionEventKind::TurnStatus,
                json!({"status":"failed","assistant_text":""}),
            ),
        ],
        Some(temp.path()),
    );

    let replay_debug = format!("{replay:?}");
    assert!(
        !replay_debug.contains("child session recovery snapshot"),
        "{replay_debug}"
    );
    assert!(
        !replay_debug.contains("malicious child checkpoint"),
        "{replay_debug}"
    );
}

#[test]
fn failed_subagents_tool_result_without_sessions_root_does_not_trust_child_path() {
    let temp = tempfile::TempDir::new().unwrap();
    let child_dir = temp.path().join("subagents");
    fs::create_dir_all(&child_dir).unwrap();
    let child_path = child_dir.join("child.jsonl");
    let child_event = SessionEvent {
        event_type: SessionEventKind::AssistantChunk.as_str().to_string(),
        timestamp: Utc::now(),
        session_id: "child".to_string(),
        cwd: temp.path().to_path_buf(),
        session_path: Some(temp.path().to_path_buf()),
        payload: json!({"text":"untrusted child checkpoint"}),
    };
    fs::write(
        &child_path,
        format!("{}\n", serde_json::to_string(&child_event).unwrap()),
    )
    .unwrap();
    let tool_output = json!({
        "summary":{"total":1,"completed":0,"failed":1},
        "results":[{
            "id":"g1",
            "status":"failed",
            "intent":"child",
            "session_id":"child",
            "session_path": child_path.to_string_lossy(),
            "error":"planned"
        }]
    })
    .to_string();

    let replay = build_conversation_replay_from_events(
        "session",
        &[
            event(SessionEventKind::UserInput, json!({"text":"parent"})),
            event(
                SessionEventKind::ToolCall,
                json!({"id":"subagents_1","name":"subagents","arguments":{}}),
            ),
            event(
                SessionEventKind::ToolResult,
                json!({"call_id":"subagents_1","result":{"tool_name":"subagents","success":false,"content":tool_output}}),
            ),
            event(
                SessionEventKind::TurnStatus,
                json!({"status":"failed","assistant_text":""}),
            ),
        ],
    );

    let replay_debug = format!("{replay:?}");
    assert!(
        !replay_debug.contains("child session recovery snapshot"),
        "{replay_debug}"
    );
    assert!(
        !replay_debug.contains("untrusted child checkpoint"),
        "{replay_debug}"
    );
}

#[test]
fn oversized_child_session_snapshot_reads_only_bounded_tail() {
    let temp = tempfile::TempDir::new().unwrap();
    let child_dir = temp.path().join("subagents");
    fs::create_dir_all(&child_dir).unwrap();
    let child_path = child_dir.join("child.jsonl");
    let old_event = SessionEvent {
        event_type: SessionEventKind::AssistantChunk.as_str().to_string(),
        timestamp: Utc::now(),
        session_id: "child".to_string(),
        cwd: temp.path().to_path_buf(),
        session_path: Some(temp.path().to_path_buf()),
        payload: json!({"text":"outside-cap-secret-should-not-appear"}),
    };
    let recent_event = SessionEvent {
        event_type: SessionEventKind::AssistantChunk.as_str().to_string(),
        timestamp: Utc::now(),
        session_id: "child".to_string(),
        cwd: temp.path().to_path_buf(),
        session_path: Some(temp.path().to_path_buf()),
        payload: json!({"text":"recent child checkpoint"}),
    };
    let mut content = String::new();
    content.push_str(&serde_json::to_string(&old_event).unwrap());
    content.push('\n');
    content.push_str(
        &"padding outside snapshot window\n".repeat(CHILD_SESSION_RECOVERY_MAX_BYTES / 4),
    );
    content.push_str(&serde_json::to_string(&recent_event).unwrap());
    content.push('\n');
    fs::write(&child_path, content).unwrap();
    assert!(
        fs::metadata(&child_path).unwrap().len()
            > u64::try_from(CHILD_SESSION_RECOVERY_MAX_BYTES).unwrap()
    );
    let tool_output = json!({
        "summary":{"total":1,"completed":0,"failed":1},
        "results":[{
            "id":"g1",
            "status":"failed",
            "intent":"child",
            "agent":null,
            "identity":null,
            "cwd": temp.path().to_string_lossy(),
            "session_id":"child",
            "session_path": child_path.to_string_lossy(),
            "changed_files":[],
            "output":"",
            "output_truncated":false,
            "error":"planned"
        }]
    })
    .to_string();

    let replay = build_conversation_replay_from_events_with_sessions_root(
        "session",
        &[
            event(SessionEventKind::UserInput, json!({"text":"parent"})),
            event(
                SessionEventKind::ToolCall,
                json!({"id":"subagents_1","name":"subagents","arguments":{}}),
            ),
            event(
                SessionEventKind::ToolResult,
                json!({"call_id":"subagents_1","result":{"tool_name":"subagents","success":false,"content":tool_output}}),
            ),
            event(
                SessionEventKind::TurnStatus,
                json!({"status":"failed","assistant_text":""}),
            ),
        ],
        Some(temp.path()),
    );

    let summary = replay
        .items
        .iter()
        .find_map(|item| match item {
            ProviderConversationItem::Message(message)
                if message.content.contains("child session recovery snapshot") =>
            {
                Some(message.content.as_str())
            }
            _ => None,
        })
        .unwrap();
    assert!(summary.contains("recent child checkpoint"), "{summary}");
    assert!(
        !summary.contains("outside-cap-secret-should-not-appear"),
        "{summary}"
    );
}

#[test]
fn successful_turn_replay_stays_exact() {
    let replay = build_conversation_replay_from_events(
        "session",
        &[
            event(SessionEventKind::UserInput, json!({"text":"hello"})),
            event(SessionEventKind::AssistantOutput, json!({"text":"world"})),
        ],
    );

    assert_eq!(replay.items.len(), 2);
    assert!(matches!(
        &replay.items[0],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::User && message.content == "hello"
    ));
    assert!(matches!(
        &replay.items[1],
        ProviderConversationItem::Message(message)
            if message.role == crate::providers::MessageRole::Assistant && message.content == "world"
    ));
}

#[test]
fn replay_applies_compaction_cutoff_before_skipping_foreign_events() {
    let events = vec![
        event(SessionEventKind::UserInput, json!({"text":"old-objective"})),
        event_for_session(
            "foreign",
            SessionEventKind::UserInput,
            json!({"text":"foreign-user-secret"}),
        ),
        event(
            SessionEventKind::UserInput,
            json!({"text":"retained-after-raw-cutoff"}),
        ),
        event(
            SessionEventKind::Compaction,
            json!({
                "schema_version": 1,
                "summary": "old history summary",
                "provider": "provider",
                "model": "model",
                "cutoff_event_count": 2
            }),
        ),
        event(
            SessionEventKind::AssistantOutput,
            json!({"text":"recent-answer"}),
        ),
    ];

    let (checkpoint, checkpoint_diagnostics) =
        crate::sessions::latest_valid_compaction_checkpoint("session", &events);
    assert!(checkpoint_diagnostics.is_empty());
    assert_eq!(checkpoint.as_ref().map(|value| value.event_index), Some(3));
    assert_eq!(
        checkpoint.as_ref().map(|value| value.cutoff_event_count),
        Some(2)
    );

    let replay = build_conversation_replay_from_events("session", &events);

    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::Message(message)
            if message.content.contains("old history summary")
    )));
    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::Message(message)
            if message.content == "retained-after-raw-cutoff"
    )));
    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::Message(message)
            if message.content == "recent-answer"
    )));
    let replay_debug = format!("{replay:?}");
    assert!(!replay_debug.contains("old-objective"));
    assert!(!replay_debug.contains("foreign-user-secret"));
    assert_eq!(
        replay
            .replay_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.contains("session_id_mismatch"))
            .count(),
        1
    );
}

#[test]
fn replay_does_not_select_foreign_compaction_checkpoint() {
    let events = vec![
        event(SessionEventKind::UserInput, json!({"text":"before"})),
        event(
            SessionEventKind::Compaction,
            json!({
                "schema_version": 1,
                "summary": "own summary",
                "provider": "provider",
                "model": "model",
                "cutoff_event_count": 0
            }),
        ),
        event_for_session(
            "foreign",
            SessionEventKind::Compaction,
            json!({
                "schema_version": 1,
                "summary": "foreign summary",
                "provider": "provider",
                "model": "model",
                "cutoff_event_count": 2
            }),
        ),
        event(SessionEventKind::UserInput, json!({"text":"after"})),
    ];

    let (checkpoint, checkpoint_diagnostics) =
        crate::sessions::latest_valid_compaction_checkpoint("session", &events);
    assert_eq!(
        checkpoint.as_ref().map(|value| value.summary.as_str()),
        Some("own summary")
    );
    assert_eq!(checkpoint.as_ref().map(|value| value.event_index), Some(1));
    assert_eq!(checkpoint_diagnostics.len(), 1);
    assert!(checkpoint_diagnostics[0].contains("session_id_mismatch"));

    let replay = build_conversation_replay_from_events("session", &events);
    let replay_debug = format!("{replay:?}");
    assert!(replay_debug.contains("own summary"));
    assert!(!replay_debug.contains("foreign summary"));
}

#[test]
fn foreign_session_diagnostics_report_all_omitted_entries() {
    let events = (0..MAX_SESSION_ID_MISMATCH_DIAGNOSTICS + 10)
        .map(|index| {
            event_for_session(
                "foreign",
                SessionEventKind::UserInput,
                json!({"text":format!("foreign-payload-{index}")}),
            )
        })
        .collect::<Vec<_>>();

    let replay = build_conversation_replay_from_events("session", &events);

    assert!(replay.items.is_empty());
    assert_eq!(
        replay.replay_diagnostics.len(),
        MAX_SESSION_ID_MISMATCH_DIAGNOSTICS
    );
    let summary = replay.replay_diagnostics.last().unwrap();
    let expected = format!(
        "omitted 11 additional session_id_mismatch diagnostics after cap of {MAX_SESSION_ID_MISMATCH_DIAGNOSTICS}"
    );
    assert_eq!(summary, &expected);
    assert_eq!(
        replay
            .replay_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.starts_with("skipped session replay event"))
            .count(),
        MAX_SESSION_ID_MISMATCH_DIAGNOSTICS - 1
    );
    assert!(
        replay
            .replay_diagnostics
            .iter()
            .all(|diagnostic| !diagnostic.contains("foreign-payload"))
    );
}

#[test]
fn foreign_compaction_diagnostics_are_bounded_and_raw_cutoff_is_preserved() {
    let foreign_checkpoint_count = MAX_SESSION_ID_MISMATCH_DIAGNOSTICS + 10;
    let mut events = vec![
        event(
            SessionEventKind::UserInput,
            json!({"text":"raw-before-own-checkpoint"}),
        ),
        event(
            SessionEventKind::UserInput,
            json!({"text":"raw-after-own-cutoff"}),
        ),
        event(
            SessionEventKind::Compaction,
            json!({
                "schema_version": 1,
                "summary": "own stress summary",
                "provider": "provider",
                "model": "model",
                "cutoff_event_count": 1
            }),
        ),
    ];
    events.extend((0..foreign_checkpoint_count).map(|index| {
        event_for_session(
            "foreign",
            SessionEventKind::Compaction,
            json!({
                "schema_version": 1,
                "summary": format!("foreign stress summary {index}"),
                "provider": "provider",
                "model": "model",
                "cutoff_event_count": 0
            }),
        )
    }));
    events.push(event(
        SessionEventKind::UserInput,
        json!({"text":"retained-after-own-cutoff"}),
    ));

    let replay = build_conversation_replay_from_events("session", &events);
    let replay_debug = format!("{replay:?}");

    assert!(replay_debug.contains("own stress summary"));
    assert!(replay_debug.contains("raw-after-own-cutoff"));
    assert!(replay_debug.contains("retained-after-own-cutoff"));
    assert!(!replay_debug.contains("raw-before-own-checkpoint"));
    assert!(!replay_debug.contains("foreign stress summary"));
    assert_eq!(
        replay.replay_diagnostics.len(),
        MAX_SESSION_ID_MISMATCH_DIAGNOSTICS
    );
    assert_eq!(
        replay
            .replay_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.starts_with("skipped session replay event"))
            .count(),
        MAX_SESSION_ID_MISMATCH_DIAGNOSTICS - 1
    );
    let expected_omitted = format!(
        "omitted 11 additional session_id_mismatch diagnostics after cap of {MAX_SESSION_ID_MISMATCH_DIAGNOSTICS}"
    );
    assert_eq!(replay.replay_diagnostics.last(), Some(&expected_omitted));
    assert!(
        replay
            .replay_diagnostics
            .iter()
            .all(|diagnostic| !diagnostic.starts_with("ignored malformed compaction checkpoint"))
    );
}

#[test]
fn replay_load_metrics_count_raw_parsed_events() {
    let temp = tempfile::TempDir::new().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let own = SessionEvent::new_kind(
        SessionEventKind::UserInput,
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"text":"own"}),
    );
    let foreign = event_for_session(
        "foreign",
        SessionEventKind::UserInput,
        json!({"text":"foreign"}),
    );
    fs::write(
        session.path(),
        format!(
            "{}\n{}\n",
            serde_json::to_string(&own).unwrap(),
            serde_json::to_string(&foreign).unwrap()
        ),
    )
    .unwrap();
    crate::sessions::secure_test_session_root(session.path().parent().unwrap());

    let load = build_conversation_replay_with_read_stats(&session).unwrap();

    assert_eq!(load.events_parsed, 2);
    assert_eq!(load.events_before_cutoff, 0);
    assert_eq!(load.events_after_cutoff, 2);
    assert_eq!(
        load.replay
            .replay_diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.contains("session_id_mismatch"))
            .count(),
        1
    );
}
