use super::*;

#[test]
fn conversation_replay_uses_latest_valid_compaction_as_hard_boundary() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"RAW_BEFORE_BOUNDARY"}),
    );
    crate::sessions::record_session_compaction(
        &session,
        temp.path(),
        "SUMMARY_ONCE",
        "provider-a",
        "model-a",
        1,
    )
    .unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"AFTER_BOUNDARY"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("SUMMARY_ONCE"));
    assert_eq!(material.matches("SUMMARY_ONCE").count(), 1);
    assert!(material.contains("AFTER_BOUNDARY"));
    assert!(!material.contains("RAW_BEFORE_BOUNDARY"));
}

#[test]
fn conversation_replay_uses_compaction_cutoff_not_checkpoint_index() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"RAW_BEFORE_CUTOFF"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"CONCURRENT_AFTER_CUTOFF"}),
    );
    crate::sessions::record_session_compaction(
        &session,
        temp.path(),
        "SUMMARY_CUTOFF",
        "provider-a",
        "model-a",
        1,
    )
    .unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"AFTER_CHECKPOINT"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("SUMMARY_CUTOFF"));
    assert!(material.contains("CONCURRENT_AFTER_CUTOFF"));
    assert!(material.contains("AFTER_CHECKPOINT"));
    assert!(!material.contains("RAW_BEFORE_CUTOFF"));
}

#[test]
fn conversation_replay_malformed_latest_compaction_falls_back_to_previous_valid() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"RAW_BEFORE_FIRST"}),
    );
    crate::sessions::record_session_compaction(
        &session,
        temp.path(),
        "VALID_SUMMARY",
        "provider-a",
        "model-a",
        1,
    )
    .unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"AFTER_VALID"}),
    );
    let malformed = crate::sessions::SessionEvent::new(
        "compaction",
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"schema_version": 1, "summary":" "}),
    );
    session.append(&malformed).unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"AFTER_MALFORMED"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("VALID_SUMMARY"));
    assert_eq!(material.matches("VALID_SUMMARY").count(), 1);
    assert!(material.contains("AFTER_VALID"));
    assert!(material.contains("AFTER_MALFORMED"));
    assert!(!material.contains("RAW_BEFORE_FIRST"));
    assert!(
        replay
            .replay_diagnostics
            .iter()
            .any(|message| message.contains("empty_summary"))
    );
}

#[test]
fn conversation_replay_ignores_compaction_with_cutoff_after_checkpoint_index() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"RAW_BEFORE_FIRST"}),
    );
    crate::sessions::record_session_compaction(
        &session,
        temp.path(),
        "VALID_SUMMARY",
        "provider-a",
        "model-a",
        1,
    )
    .unwrap();
    let malformed = crate::sessions::SessionEvent::new(
        "compaction",
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({
            "schema_version": 1,
            "summary":"BAD_SUMMARY",
            "provider":"provider-a",
            "model":"model-a",
            "cutoff_event_count": 99,
        }),
    );
    session.append(&malformed).unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"AFTER_BAD"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("VALID_SUMMARY"));
    assert!(material.contains("AFTER_BAD"));
    assert!(!material.contains("BAD_SUMMARY"));
    assert!(!material.contains("RAW_BEFORE_FIRST"));
    assert!(
        replay
            .replay_diagnostics
            .iter()
            .any(|message| message.contains("cutoff_event_count_out_of_bounds"))
    );
}

#[test]
fn conversation_replay_repeated_compaction_uses_only_latest_summary_and_suffix() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"ERA_ONE_RAW"}),
    );
    crate::sessions::record_session_compaction(
        &session,
        temp.path(),
        "FIRST_SUMMARY",
        "provider-a",
        "model-a",
        1,
    )
    .unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"ERA_TWO_RAW"}),
    );
    crate::sessions::record_session_compaction(
        &session,
        temp.path(),
        "SECOND_SUMMARY",
        "provider-a",
        "model-a",
        3,
    )
    .unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"ERA_THREE_RAW"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("SECOND_SUMMARY"));
    assert_eq!(material.matches("SECOND_SUMMARY").count(), 1);
    assert!(material.contains("ERA_THREE_RAW"));
    assert!(!material.contains("FIRST_SUMMARY"));
    assert!(!material.contains("ERA_ONE_RAW"));
    assert!(!material.contains("ERA_TWO_RAW"));
}

#[test]
fn conversation_replay_preserves_post_compaction_tool_pairs() {
    let temp = TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"before"}),
    );
    crate::sessions::record_session_compaction(
        &session,
        temp.path(),
        "SUMMARY",
        "provider-a",
        "model-a",
        1,
    )
    .unwrap();
    append_test_event(
        &session,
        temp.path(),
        "user_input",
        json!({"text":"use tool"}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_call",
        json!({"id":"post_call","name":"read","arguments":{"path":"a.txt"}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "tool_result",
        json!({"call_id":"post_call","result":{"tool_name":"read","success":true,"content":"POST_TOOL_OUTPUT"}}),
    );
    append_test_event(
        &session,
        temp.path(),
        "assistant_output",
        json!({"text":"done"}),
    );

    let replay = build_conversation_replay(Some(&session)).unwrap();
    let material = replay_material(&replay);

    assert!(material.contains("SUMMARY"));
    assert!(material.contains("post_call"));
    assert!(material.contains("POST_TOOL_OUTPUT"));
    assert!(replay.items.iter().any(|item| matches!(
        item,
        ProviderConversationItem::ToolResult(result) if result.call_id == "post_call"
    )));
}
