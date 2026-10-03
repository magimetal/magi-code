use super::*;
#[test]
fn compaction_start_and_complete_reuses_one_card_and_keeps_full_unicode_summary() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::CompactionTriggered {
        current_tokens: 10,
        max_tokens: 20,
        threshold: "hard".to_string(),
    });
    state.apply_output_event(&OutputEvent::CompactionStarted);
    let summary = (0..100)
        .map(|i| format!("第{i} 行 😀"))
        .collect::<Vec<_>>()
        .join("\n");
    state.apply_output_event(&OutputEvent::CompactionCompleted {
        current_tokens: 5,
        max_tokens: 20,
        summary: summary.clone(),
    });

    assert_eq!(state.transcript.len(), 1);
    assert!(state.transcript[0].ends_with(&summary));
    assert!(!state.transcript[0].contains("… [truncated]"));
}

#[test]
fn compaction_failure_replaces_pending_card_once_and_clears_identity() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::CompactionTriggered {
        current_tokens: 10,
        max_tokens: 20,
        threshold: "hard".to_string(),
    });
    state.apply_output_event(&OutputEvent::CompactionStarted);
    state.apply_output_event(&OutputEvent::CompactionFailed {
        message: "no summary".to_string(),
        canceled: false,
    });

    assert_eq!(state.transcript.len(), 1);
    assert!(state.transcript[0].contains("error: no summary"));
    assert!(state.pending_compaction_transcript_index.is_none());
}

#[test]
fn reset_for_new_session_clears_pending_compaction_identity() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::CompactionTriggered {
        current_tokens: 10,
        max_tokens: 20,
        threshold: "hard".to_string(),
    });
    assert!(state.pending_compaction_transcript_index.is_some());
    state.reset_for_new_session();
    assert!(state.pending_compaction_transcript_index.is_none());
}

#[test]
fn tool_activity_started_before_tool_started_links_row_to_existing_node() {
    let mut state = MissionControlState::default();
    let call = test_tool_call(
        "call_read",
        "read",
        serde_json::json!({"path":"src/lib.rs"}),
    );
    let id = ActivityId::new("call_read");

    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("read src/lib.rs"),
    });
    apply_tool_started(&mut state, call.clone(), "read src/lib.rs");
    apply_tool_result(
        &mut state,
        call,
        test_tool_result(
            "read",
            true,
            "file contents",
            serde_json::json!({"bytes":13}),
        ),
    );

    assert_eq!(state.roots, vec![id.clone()]);
    assert_eq!(state.transcript.len(), 1);
    assert_eq!(
        state
            .transcript
            .activity_links()
            .get(&0)
            .map(|link| &link.activity_id),
        Some(&id)
    );
    assert_eq!(state.nodes[&id].status, ActivityStatus::Success);
    assert!(state.transcript[0].contains("tool: ✓ read"));
}

#[test]
fn live_output_events_keep_typed_kinds_through_streaming_and_tool_updates() {
    use crate::tui::transcript::TranscriptEntryKind;

    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "prompt".to_string(),
    });
    state.apply_output_event(&OutputEvent::AutomaticUserPrompt {
        text: "continue".to_string(),
    });
    state.apply_output_event(&OutputEvent::BashCommand {
        command: "printf hi".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "plan".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: " more".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "draft".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: " answer".to_string(),
    });

    let call = test_tool_call(
        "typed-tool",
        "read",
        serde_json::json!({"path":"src/lib.rs"}),
    );
    apply_tool_started(&mut state, call.clone(), "src/lib.rs");
    apply_tool_result(
        &mut state,
        call,
        test_tool_result("read", true, "contents", serde_json::json!({})),
    );

    assert_eq!(state.transcript.len(), 6);
    assert_eq!(
        state.transcript.get(0).unwrap().kind(),
        &TranscriptEntryKind::UserPrompt { automatic: false }
    );
    assert_eq!(
        state.transcript.get(1).unwrap().kind(),
        &TranscriptEntryKind::UserPrompt { automatic: true }
    );
    assert_eq!(
        state.transcript.get(2).unwrap().kind(),
        &TranscriptEntryKind::Bash
    );
    assert_eq!(
        state.transcript.get(3).unwrap().kind(),
        &TranscriptEntryKind::Thinking
    );
    assert_eq!(
        state.transcript.get(4).unwrap().kind(),
        &TranscriptEntryKind::Assistant
    );
    assert_eq!(
        state.transcript.get(5).unwrap().kind(),
        &TranscriptEntryKind::Tool
    );
    assert!(state.transcript[3].contains("plan more"));
    assert!(state.transcript[4].contains("draft answer"));
}
#[test]
fn interleaved_thinking_and_assistant_complete_update_existing_cards() {
    let mut state = MissionControlState::default();

    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "R1".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "A1".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
        text: "R1".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "A1".to_string(),
    });

    assert_eq!(state.transcript, vec!["thinking: R1", "assistant: A1"]);
}

#[test]
fn assistant_complete_updates_assistant_card_after_interleaved_thinking() {
    let mut state = MissionControlState::default();

    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "A1".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "R".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "A2".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "A1A2".to_string(),
    });

    assert_eq!(
        state
            .transcript
            .iter()
            .filter(|entry| entry.starts_with("assistant: "))
            .count(),
        1
    );
    assert_eq!(state.transcript, vec!["assistant: A1A2", "thinking: R"]);
}

#[test]
fn assistant_complete_reconciles_streamed_card_across_diagnostic() {
    let mut state = MissionControlState::default();

    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "Hi. What are we working on?".to_string(),
    });
    state.apply_output_event(&OutputEvent::Diagnostic {
        level: "info".to_string(),
        message: "provider metadata".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "Hi. What are we working on?".to_string(),
    });

    assert_eq!(
        state.transcript,
        vec![
            "assistant: Hi. What are we working on?",
            "info: provider metadata",
        ]
    );
}

#[test]
fn assistant_stream_resumes_same_card_after_diagnostic() {
    let mut state = MissionControlState::default();

    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "hello ".to_string(),
    });
    state.apply_output_event(&OutputEvent::Diagnostic {
        level: "info".to_string(),
        message: "provider metadata".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "world".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "hello world".to_string(),
    });

    assert_eq!(
        state.transcript,
        vec!["assistant: hello world", "info: provider metadata"]
    );
}

#[test]
fn assistant_complete_stays_idempotent_across_diagnostic() {
    let mut state = MissionControlState::default();

    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "answer".to_string(),
    });
    state.apply_output_event(&OutputEvent::Diagnostic {
        level: "info".to_string(),
        message: "provider metadata".to_string(),
    });
    for _ in 0..2 {
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "answer".to_string(),
        });
    }

    assert_eq!(
        state.transcript,
        vec!["assistant: answer", "info: provider metadata"]
    );
}

#[test]
fn chained_diagnostics_do_not_duplicate_assistant_completion() {
    let mut state = MissionControlState::default();

    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "answer".to_string(),
    });
    for message in ["provider metadata", "another note"] {
        state.apply_output_event(&OutputEvent::Diagnostic {
            level: "info".to_string(),
            message: message.to_string(),
        });
    }
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "answer".to_string(),
    });

    assert_eq!(
        state.transcript,
        vec![
            "assistant: answer",
            "info: provider metadata",
            "info: another note",
        ]
    );
}

#[test]
fn assistant_complete_before_tool_boundary_updates_existing_card() {
    let mut state = MissionControlState::default();

    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "old".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "old new".to_string(),
    });
    apply_tool_started(
        &mut state,
        test_tool_call(
            "call_read",
            "read",
            serde_json::json!({"path":"src/lib.rs"}),
        ),
        "read src/lib.rs",
    );

    assert_eq!(
        state
            .transcript
            .iter()
            .filter(|entry| entry.starts_with("assistant: "))
            .count(),
        1
    );
    assert_eq!(state.transcript.len(), 2);
    assert_eq!(state.transcript[0], "assistant: old new");
    assert!(state.transcript[1].contains("tool: ● read src/lib.rs"));
}

#[test]
fn thinking_complete_after_hard_boundary_appends_new_card() {
    let mut state = MissionControlState::default();

    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "old".to_string(),
    });
    state.apply_output_event(&OutputEvent::Diagnostic {
        level: "warning".to_string(),
        message: "boundary".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
        text: "old new".to_string(),
    });

    assert_eq!(
        state.transcript,
        vec!["thinking: old", "warning: boundary", "thinking: old new"]
    );
}

#[test]
fn identified_completion_claims_active_delta_row_and_replaces_draft() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "draft".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryCompleteIdentified {
        text: "final".to_string(),
        item_id: Some("rs_1".to_string()),
        turn_id: Some("turn_1".to_string()),
    });

    assert_eq!(state.transcript, vec!["thinking: final"]);
    assert_eq!(
        state
            .thinking_transcript_identities
            .get(&ThinkingTranscriptIdentity {
                item_id: "rs_1".to_string(),
                turn_id: Some("turn_1".to_string()),
            }),
        Some(&0)
    );
}

#[test]
fn identified_completion_reconciles_new_active_row_without_stranding_it() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "draft A".into(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryCompleteIdentified {
        text: "final A".into(),
        item_id: Some("rs_1".into()),
        turn_id: Some("turn_1".into()),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "draft B".into(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryCompleteIdentified {
        text: "final B".into(),
        item_id: Some("rs_1".into()),
        turn_id: Some("turn_1".into()),
    });

    assert_eq!(state.transcript, vec!["thinking: final B"]);
    assert_eq!(state.active_thinking_transcript_index, None);
}

#[test]
fn identified_revision_preserves_order_across_distinct_reasoning_identity() {
    let mut state = MissionControlState::default();
    for (item_id, text) in [("rs_a", "final A"), ("rs_b", "final B")] {
        state.apply_output_event(&OutputEvent::ThinkingSummaryCompleteIdentified {
            text: text.into(),
            item_id: Some(item_id.into()),
            turn_id: Some("turn_1".into()),
        });
    }
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "draft A revision".into(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryCompleteIdentified {
        text: "revised A".into(),
        item_id: Some("rs_a".into()),
        turn_id: Some("turn_1".into()),
    });

    assert_eq!(
        state.transcript,
        vec!["thinking: revised A", "thinking: final B"]
    );
    assert_eq!(state.active_thinking_transcript_index, None);
}
#[test]
fn identified_completion_updates_same_identity_without_appending() {
    let mut state = MissionControlState::default();
    for text in ["draft", "final", "final revised"] {
        state.apply_output_event(&OutputEvent::ThinkingSummaryCompleteIdentified {
            text: text.to_string(),
            item_id: Some("rs_1".to_string()),
            turn_id: Some("turn_1".to_string()),
        });
    }

    assert_eq!(state.transcript, vec!["thinking: final revised"]);
}

#[test]
fn identified_equal_text_items_remain_distinct_rows() {
    let mut state = MissionControlState::default();
    for item_id in ["rs_1", "rs_2"] {
        state.apply_output_event(&OutputEvent::ThinkingSummaryCompleteIdentified {
            text: "same".to_string(),
            item_id: Some(item_id.to_string()),
            turn_id: Some("turn_1".to_string()),
        });
    }

    assert_eq!(state.transcript, vec!["thinking: same", "thinking: same"]);
    assert_eq!(state.thinking_transcript_identities.len(), 2);
}

#[test]
fn identified_completion_with_stale_same_segment_index_recovers_active_row() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "draft".to_string(),
    });
    state.active_thinking_transcript_index = Some(1);
    state.apply_output_event(&OutputEvent::ThinkingSummaryCompleteIdentified {
        text: "final".to_string(),
        item_id: Some("rs_1".to_string()),
        turn_id: Some("turn_1".to_string()),
    });

    assert_eq!(state.transcript, vec!["thinking: final"]);
}

#[test]
fn identified_completion_with_stale_non_thinking_index_appends_once() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "draft".to_string(),
    });
    state.apply_output_event(&OutputEvent::Diagnostic {
        level: "warning".to_string(),
        message: "mutation".to_string(),
    });
    state.active_thinking_transcript_index = Some(1);
    state.apply_output_event(&OutputEvent::ThinkingSummaryCompleteIdentified {
        text: "final".to_string(),
        item_id: Some("rs_1".to_string()),
        turn_id: Some("turn_1".to_string()),
    });

    assert_eq!(
        state.transcript,
        vec!["thinking: draft", "warning: mutation", "thinking: final"]
    );
}

#[test]
fn identified_identity_keys_do_not_collide_on_delimiters_or_missing_turn() {
    let mut state = MissionControlState::default();
    for (item_id, turn_id) in [
        ("a::b", Some("c")),
        ("b", Some("a::c")),
        ("current", None),
        ("current", Some("current")),
    ] {
        state.apply_output_event(&OutputEvent::ThinkingSummaryCompleteIdentified {
            text: item_id.to_string(),
            item_id: Some(item_id.to_string()),
            turn_id: turn_id.map(str::to_string),
        });
    }

    assert_eq!(state.transcript.len(), 4);
    assert_eq!(state.thinking_transcript_identities.len(), 4);
}

#[test]
fn identified_completion_does_not_overwrite_non_thinking_identity_target() {
    let mut state = MissionControlState::default();
    let event = || OutputEvent::ThinkingSummaryCompleteIdentified {
        text: "final".to_string(),
        item_id: Some("rs_1".to_string()),
        turn_id: Some("turn_1".to_string()),
    };
    state.apply_output_event(&event());
    state
        .transcript
        .replace(0, "warning: replaced externally".to_string());
    state.apply_output_event(&event());

    assert_eq!(
        state.transcript,
        vec!["warning: replaced externally", "thinking: final"]
    );
}

#[test]
fn identified_completion_after_hard_boundary_does_not_claim_old_row() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "old".to_string(),
    });
    state.apply_output_event(&OutputEvent::Diagnostic {
        level: "warning".to_string(),
        message: "boundary".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryCompleteIdentified {
        text: "new".to_string(),
        item_id: Some("rs_1".to_string()),
        turn_id: Some("turn_1".to_string()),
    });

    assert_eq!(
        state.transcript,
        vec!["thinking: old", "warning: boundary", "thinking: new"]
    );
}
#[test]
fn sequential_thinking_then_assistant_behavior_is_preserved() {
    let mut state = MissionControlState::default();

    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "reason".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
        text: "reason final".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "answer".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "answer final".to_string(),
    });

    assert_eq!(
        state.transcript,
        vec!["thinking: reason final", "assistant: answer final"]
    );
}

#[test]
fn multiple_thinking_segments_before_assistant_do_not_duplicate() {
    let mut state = MissionControlState::default();

    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "R1".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
        text: "R1 final".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "R2".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "A".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
        text: "R2 final".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "A final".to_string(),
    });

    assert_eq!(
        state.transcript,
        vec![
            "thinking: R1 final",
            "thinking: R2 final",
            "assistant: A final"
        ]
    );
}

#[test]
fn tool_result_upserts_final_preview_without_duplicate_activity_root() {
    let mut state = MissionControlState::default();
    let call = test_tool_call(
        "call_read",
        "read",
        serde_json::json!({"path":"src/lib.rs"}),
    );
    let id = ActivityId::new("call_read");

    apply_tool_started(&mut state, call.clone(), "read src/lib.rs");
    apply_tool_result(
        &mut state,
        call,
        test_tool_result(
            "read",
            true,
            "file contents",
            serde_json::json!({"bytes":13}),
        ),
    );
    state.apply_activity_event(ActivityEvent::FinalPreview {
        id: id.clone(),
        preview: "final preview".to_string(),
        metadata: Some(ActivityMetadata::new("read src/lib.rs")),
        status: Some(ActivityStatus::Success),
    });

    assert_eq!(state.roots, vec![id.clone()]);
    assert_eq!(state.visible_nodes(), vec![(0, id.clone())]);
    assert_eq!(state.nodes[&id].preview, "final preview");
    assert_eq!(state.nodes[&id].status, ActivityStatus::Success);
}

#[test]
fn transcript_skips_whitespace_only_assistant_output() {
    let mut state = MissionControlState::default();

    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "\n\n".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "\n\n".to_string(),
    });

    assert!(state.transcript.is_empty());

    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "\nvisible\n".to_string(),
    });

    assert_eq!(state.transcript, vec!["assistant: \nvisible\n"]);
}

#[test]
fn thinking_summary_event_appends_distinct_transcript_entry() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
        text: "provider summary".to_string(),
    });

    assert_eq!(
        state.transcript,
        vec!["thinking: provider summary".to_string()]
    );
    assert!(state.transcript_visual_text().contains("Reasoning"));
}

#[test]
fn thinking_summary_deltas_update_one_active_transcript_entry() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "think".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "ing".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
        text: "thinking".to_string(),
    });

    assert_eq!(state.transcript, vec!["thinking: thinking".to_string()]);
}

#[test]
fn user_prompt_starts_new_thinking_card_after_incomplete_stream() {
    let mut state = MissionControlState::default();

    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "old".to_string(),
    });
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "next".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
        text: "new".to_string(),
    });
    state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
        text: "new".to_string(),
    });

    assert_eq!(
        state.transcript,
        vec![
            "thinking: old".to_string(),
            "you: next".to_string(),
            "thinking: new".to_string(),
        ]
    );
}

#[test]
fn transient_running_status_does_not_add_error_transcript_spam() {
    let mut state = MissionControlState::default();
    state.record_error_transcript("running prompt…");
    assert!(state.transcript.is_empty());
}

#[test]
fn assistant_deltas_redact_split_secret_preview_without_buffering_safe_text() {
    let secret = "sentinelAssistantPreview123";
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "Answer: ".to_string(),
    });

    assert_eq!(state.transcript, vec!["assistant: Answer: ".to_string()]);

    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "api_".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "key=".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: format!("{secret}\n"),
    });

    let joined = state.transcript.join("\n");
    assert!(joined.contains("api_key=<redacted>"), "{joined}");
    assert!(!joined.contains(secret), "{joined}");
}

#[test]
fn assistant_deltas_redact_secret_split_by_diagnostic() {
    let secret = "sentinelDiagnosticSplit123";
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "api_key=".to_string(),
    });
    state.apply_output_event(&OutputEvent::Diagnostic {
        level: "info".to_string(),
        message: "provider metadata".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: format!("{secret}\n"),
    });

    let joined = state.transcript.join("\n");
    assert!(joined.contains("api_key=<redacted>"), "{joined}");
    assert!(!joined.contains(secret), "{joined}");
}

#[test]
fn transcript_visual_text_adds_scannable_role_blocks() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "inspect\nthen summarize".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "I'll read.".to_string(),
    });

    assert_eq!(
        state.transcript_visual_text(),
        "User: inspect\nthen summarize\n\nAgent …\n  I'll read."
    );
}

#[test]
fn assistant_complete_restores_normal_transcript_label() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "Streaming".to_string(),
    });

    assert_eq!(state.transcript_visual_text(), "Agent …\n  Streaming");

    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "Streaming done".to_string(),
    });

    assert!(!state.assistant_streaming);
    assert_eq!(state.transcript_visual_text(), "Agent\n  Streaming done");
}

#[test]
fn transcript_run_finish_reset_clears_streaming_assistant_label() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "Still running".to_string(),
    });

    assert_eq!(state.transcript_visual_text(), "Agent …\n  Still running");
    state.finish_assistant_streaming();

    assert!(!state.assistant_streaming);
    assert_eq!(state.transcript_visual_text(), "Agent\n  Still running");
}

#[test]
fn markdown_assistant_stream_label_clears_after_finish() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "**hello**".to_string(),
    });
    assert!(state.transcript_visual_text().contains("Agent …"));

    state.finish_assistant_streaming();
    assert!(state.transcript_visual_text().contains("Agent\n"));
    assert!(!state.transcript_visual_text().contains("Agent …"));
}

#[test]
fn transcript_visual_text_has_no_separator_before_later_user_turns() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "first".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "answer".to_string(),
    });
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "second".to_string(),
    });

    assert_eq!(
        state.transcript_visual_text(),
        "User: first\n\nAgent\n  answer\n\nUser: second"
    );
}

#[test]
fn user_prompt_starts_new_transcript_boundary_after_assistant_delta() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "First".to_string(),
    });
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "Next prompt".to_string(),
    });
    state.apply_output_event(&OutputEvent::AssistantDelta {
        text: "Second".to_string(),
    });

    assert_eq!(
        state.transcript,
        vec![
            "assistant: First".to_string(),
            "you: Next prompt".to_string(),
            "assistant: Second".to_string(),
        ]
    );
}

#[test]
fn thinking_fixed_stream_has_equivalent_transcript_and_linear_append_work() {
    fn run(chunks: &[&str]) -> (Vec<String>, usize) {
        let mut state = MissionControlState::default();
        for chunk in chunks {
            state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
                text: (*chunk).to_string(),
            });
        }
        state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
            text: "α line\nmultiline authoritative".to_string(),
        });
        (
            state.transcript.iter().cloned().collect(),
            state.thinking_append_work_bytes,
        )
    }

    let text = "α line\nmultiline authoritative";
    let coarse = run(&[text]);
    let tiny_chunks = text
        .char_indices()
        .map(|(start, ch)| {
            let end = start + ch.len_utf8();
            &text[start..end]
        })
        .chain(std::iter::once(&text[text.len()..]))
        .collect::<Vec<_>>();
    let tiny = run(&tiny_chunks);
    assert_eq!(coarse.0, tiny.0);
    assert!(coarse.1 <= text.len());
    assert!(tiny.1 <= text.len());
}

#[test]
fn thinking_control_sequences_are_safe_when_split_by_byte() {
    for sequence in ["\u{1b}[31m", "\u{1b}]0;hidden title\u{7}"] {
        fn run(chunks: &[&str]) -> Vec<String> {
            let mut state = MissionControlState::default();
            for chunk in chunks {
                state.apply_output_event(&OutputEvent::ThinkingSummaryDelta {
                    text: (*chunk).to_string(),
                });
                for line in &state.transcript {
                    assert!(!line.contains('\u{1b}'));
                }
            }
            state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
                text: "safe final".to_string(),
            });
            state.transcript.iter().cloned().collect()
        }

        let coarse = run(&[&format!("before{sequence}after")]);
        let stream = format!("before{sequence}after");
        let tiny = stream
            .char_indices()
            .map(|(start, ch)| &stream[start..start + ch.len_utf8()])
            .collect::<Vec<_>>();
        let split = run(&tiny);
        assert_eq!(coarse, split);
        assert!(split.iter().all(|line| !line.contains("hidden title")));
        assert!(split.iter().all(|line| !line.contains("31m")));
    }
}

#[test]
fn streamed_osc_payload_stays_hidden_across_non_backslash_escape_chunks() {
    let source = "safe \u{1b}]hidden\u{1b}Xtail\u{7}visible";
    let coarse_chunks = vec!["safe ", "\u{1b}]hidden\u{1b}", "Xtail\u{7}", "visible"];
    let byte_chunks = source
        .chars()
        .map(|character| character.to_string())
        .collect::<Vec<_>>();

    let stream = |chunks: Vec<String>| {
        let mut state = MissionControlState::default();
        for chunk in chunks {
            state.apply_output_event(&OutputEvent::ThinkingSummaryDelta { text: chunk });
            assert!(
                state
                    .transcript
                    .iter()
                    .all(|entry| !entry.contains("hidden") && !entry.contains("tail"))
            );
        }
        state.apply_output_event(&OutputEvent::ThinkingSummaryComplete {
            text: source.to_string(),
        });
        state.transcript
    };

    let coarse = stream(
        coarse_chunks
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>(),
    );
    let bytewise = stream(byte_chunks);

    assert_eq!(coarse, vec!["thinking: safe visible"]);
    assert_eq!(bytewise, coarse);
}
