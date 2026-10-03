use super::*;

#[test]
fn write_tool_transcript_pending_row_resolves_to_success_without_duplicate() {
    let mut state = MissionControlState::default();
    let call = test_tool_call(
        "call_write",
        "write",
        serde_json::json!({"path":"file.txt","content":"secret payload"}),
    );

    apply_tool_started(&mut state, call.clone(), "write file.txt");
    assert_eq!(state.transcript.len(), 1);
    assert!(state.transcript[0].contains("tool: ● write file.txt • writing • 14 bytes"));
    assert!(!state.transcript[0].contains("secret payload"));

    apply_tool_result(
        &mut state,
        call,
        test_tool_result(
            "write",
            true,
            "wrote 14 bytes",
            serde_json::json!({"bytes":14}),
        ),
    );
    assert_eq!(state.transcript.len(), 1);
    assert!(state.transcript[0].contains("tool: ✓ write file.txt • 14 bytes"));
    assert!(state.active_tool_transcripts.is_empty());
}

#[test]
fn hash_edit_tool_transcript_pending_row_resolves_to_failure_without_duplicate() {
    let mut state = MissionControlState::default();
    let call = test_tool_call(
        "call_hash_edit",
        "hash_edit",
        serde_json::json!({"input":"[file.txt#ABCD]\nSWAP 1.=1:\n+other"}),
    );

    apply_tool_started(&mut state, call.clone(), "hash_edit");
    assert_eq!(state.transcript.len(), 1);
    assert!(state.transcript[0].contains("tool: ● hash_edit • running • 33 bytes"));
    assert!(!state.transcript[0].contains("SWAP"));
    assert!(!state.transcript[0].contains("secret"));

    apply_tool_result(
        &mut state,
        call,
        test_tool_result("hash_edit", false, "missing text", serde_json::json!({})),
    );
    assert_eq!(state.transcript.len(), 1);
    assert!(state.transcript[0].contains("tool: ✗ hash_edit"));
    assert!(state.active_tool_transcripts.is_empty());
}

#[test]
fn subagents_transcript_start_creates_live_task_rows() {
    let mut state = MissionControlState::default();

    apply_tool_started(&mut state, subagents_call(), "subagents • 2 tasks");

    assert_eq!(state.transcript.len(), 1);
    let entry = &state.transcript[0];
    assert!(entry.contains("tool: ● subagents • 2 tasks • starting"));
    assert!(entry.contains("├─ g1 • identity frontend-dev • queued"));
    assert!(entry.contains("└─ g2 • agent reviewer • queued"));
}

#[test]
fn subagents_transcript_usage_update_renders_live_task_context() {
    let mut state = MissionControlState::default();
    apply_tool_started(&mut state, subagents_call(), "subagents • 2 tasks");
    let task = ActivityId::new("call_subagents/g1");
    state.apply_activity_event(ActivityEvent::Started {
        id: task.clone(),
        parent_id: Some(ActivityId::new("call_subagents")),
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("g1 inspect"),
    });

    state.apply_activity_event(ActivityEvent::UsageUpdate {
        id: task.clone(),
        current_tokens: 13_000,
        max_tokens: 128_000,
        reasoning_tokens: Some(99),
        source: ContextUsageSource::ProviderExact,
        request_sequence: 1,
    });
    state.apply_activity_event(ActivityEvent::UsageUpdate {
        id: task,
        current_tokens: 10,
        max_tokens: 128_000,
        reasoning_tokens: None,
        source: ContextUsageSource::FallbackProjection,
        request_sequence: 1,
    });

    let entry = &state.transcript[0];
    assert!(entry.contains("g1 • identity frontend-dev • running • ctx 10%/128k • thinking 99"));
    assert!(entry.contains("g2 • agent reviewer • queued"));
}

#[test]
fn subagents_result_transcript_includes_total_tokens() {
    let mut state = MissionControlState::default();
    let call = subagents_call();
    apply_tool_started(&mut state, call.clone(), "subagents • 2 tasks");
    apply_tool_result(
        &mut state,
        call,
        test_tool_result(
            "subagents",
            true,
            "child output sk-childSecret123456",
            serde_json::json!({"summary":{"total":2,"completed":2,"failed":0,"total_tokens":12345}}),
        ),
    );

    let entry = &state.transcript[0];
    assert!(entry.contains("12345 tokens"), "{entry}");
    assert!(!entry.contains("sk-childSecret123456"), "{entry}");
}

#[test]
fn subagents_transcript_read_start_stays_single_line() {
    let mut state = MissionControlState::default();

    apply_tool_started(
        &mut state,
        test_tool_call(
            "call_read",
            "read",
            serde_json::json!({"path":"src/lib.rs"}),
        ),
        "read src/lib.rs",
    );

    assert_eq!(state.transcript, vec!["tool: ● read src/lib.rs • starting"]);
}

#[test]
fn subagents_transcript_tracks_recent_activity_and_bounds_to_three() {
    let mut state = MissionControlState::default();
    apply_tool_started(&mut state, subagents_call(), "subagents • 2 tasks");
    let parent = ActivityId::new("call_subagents");
    let task = ActivityId::new("call_subagents/g1");
    state.apply_activity_event(ActivityEvent::Started {
        id: task.clone(),
        parent_id: Some(parent),
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("g1 inspect"),
    });

    for (index, label) in ["read a", "bash b", "assistant", "read d"]
        .iter()
        .enumerate()
    {
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new(format!("call_subagents/g1/activity-{index}")),
            parent_id: Some(task.clone()),
            kind: if *label == "assistant" {
                ActivityKind::Assistant
            } else {
                ActivityKind::Tool
            },
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new(*label),
        });
    }

    let entry = &state.transcript[0];
    assert!(entry.contains("g1 • identity frontend-dev • running"));
    assert!(!entry.contains("started g1 inspect"));
    assert!(!entry.contains("tool: read a"));
    assert!(entry.contains("tool: bash b"));
    assert!(entry.contains("assistant: assistant"));
    assert!(entry.contains("tool: read d"));
    assert_eq!(entry.matches("  │  • ").count(), 3);
}

#[test]
fn subagents_transcript_maps_parent_id_child_activity_to_owner_task() {
    let mut state = MissionControlState::default();
    apply_tool_started(&mut state, subagents_call(), "subagents • 2 tasks");
    let parent = ActivityId::new("call_subagents");
    let task = ActivityId::new("call_subagents/g1");
    state.apply_activity_event(ActivityEvent::Started {
        id: task.clone(),
        parent_id: Some(parent),
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("g1 inspect"),
    });

    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("write_1"),
        parent_id: Some(task),
        kind: ActivityKind::Tool,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("write src/lib.rs"),
    });

    let entry = &state.transcript[0];
    assert!(entry.contains("g1 • identity frontend-dev • running"));
    assert!(entry.contains("tool: write src/lib.rs"));
    assert!(!entry.contains("g2 • agent reviewer • running"));
}

#[test]
fn subagents_transcript_failed_task_updates_row_and_keeps_recent_bounded() {
    let mut state = MissionControlState::default();
    apply_tool_started(&mut state, subagents_call(), "subagents • 2 tasks");
    let task = ActivityId::new("call_subagents/g1");
    state.apply_activity_event(ActivityEvent::Started {
        id: task.clone(),
        parent_id: Some(ActivityId::new("call_subagents")),
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("g1 inspect"),
    });
    for index in 0..3 {
        state.apply_activity_event(ActivityEvent::FinalPreview {
            id: ActivityId::new(format!("call_subagents/g1/final-{index}")),
            preview: "secret child output should not be used here".to_string(),
            metadata: Some(ActivityMetadata {
                label: format!("child {index}"),
                detail: Some(format!("detail {index}")),
                fields: Vec::new(),
            }),
            status: Some(ActivityStatus::Success),
        });
    }
    state.apply_activity_event(ActivityEvent::Finished {
        id: task,
        status: ActivityStatus::Failed,
        metadata: None,
    });

    let entry = &state.transcript[0];
    assert!(entry.contains("g1 • identity frontend-dev • failed"));
    assert!(entry.contains("finished: failed"));
    assert!(!entry.contains("secret child output"));
    assert!(entry.matches("  │  • ").count() <= 3);
}

#[test]
fn subagents_transcript_tool_result_replaces_live_rows() {
    let mut state = MissionControlState::default();
    apply_tool_started(&mut state, subagents_call(), "subagents • 2 tasks");
    state.apply_activity_event(ActivityEvent::Started {
        id: ActivityId::new("call_subagents/g1"),
        parent_id: Some(ActivityId::new("call_subagents")),
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("g1 inspect"),
    });

    apply_tool_result(
        &mut state,
        subagents_call(),
        test_tool_result(
            "subagents",
            true,
            "safe aggregate",
            serde_json::json!({"completed":2}),
        ),
    );

    assert_eq!(state.transcript.len(), 1);
    let entry = &state.transcript[0];
    assert!(entry.starts_with("tool: ✓ subagents"));
    assert!(!entry.contains("queued"));
    assert!(!entry.contains("running"));
    assert!(!entry.contains("g1 inspect"));
}

#[test]
fn multi_file_read_result_detail_and_transcript_show_path_values() {
    let mut state = MissionControlState::default();
    let call = test_tool_call(
        "call_read_multi",
        "read",
        serde_json::json!({"paths":["a.txt", "b.txt"],"limit":2}),
    );

    apply_tool_result(
        &mut state,
        call,
        test_tool_result(
            "read",
            true,
            "--- FILE: a.txt ---\na\n--- FILE: b.txt ---\nb",
            serde_json::json!({
                "files": 2,
                "succeeded": 2,
                "failed": 0,
                "results": [
                    {"requested_path":"a.txt", "success":true},
                    {"requested_path":"b.txt", "success":true}
                ]
            }),
        ),
    );

    let detail = state.selected_activity_text();
    assert!(detail.contains("Status: SUCCESS"), "{detail}");
    assert!(detail.contains("\"paths\": ["), "{detail}");
    assert!(detail.contains("\"a.txt\""), "{detail}");
    assert!(detail.contains("\"b.txt\""), "{detail}");
    assert!(!detail.contains("activity preview truncated"), "{detail}");

    let visual = state.transcript_visual_text();
    assert!(visual.contains("✓ Read • 2 resources"), "{visual}");
    assert!(visual.contains("✓ a.txt"), "{visual}");
    assert!(visual.contains("✓ b.txt"), "{visual}");
    assert!(!visual.contains("TOOL START"), "{visual}");
    assert!(!visual.contains("activity preview truncated"), "{visual}");
}

#[test]
fn bash_tool_result_transcript_uses_compact_label_but_detail_keeps_command() {
    let mut state = MissionControlState::default();
    let command = "printf 'a very long command that belongs in detail, not transcript'";
    let call = crate::providers::ToolCall {
        id: "call_bash_long".to_string(),
        name: "bash".to_string(),
        arguments: serde_json::json!({"command": command}),
    };
    let result = crate::tools::ToolResult {
        tool_name: "bash".to_string(),
        success: true,
        content: "ok\n".to_string(),
        metadata: serde_json::json!({"exit_code":0}),
        display: crate::tools::ToolResultDisplay::default(),
    };
    let summary = crate::output::tool_display_summary(&call, &result);

    state.apply_output_event(&OutputEvent::ToolResult {
        changed_paths: Vec::new(),
        call: Box::new(call),
        result: Box::new(result),
        summary: Box::new(summary),
    });

    assert_eq!(
        state.transcript,
        vec!["tool: ✓ bash • exit 0 • 1 line".to_string()]
    );
    assert!(!state.transcript[0].contains(command));

    let node = state
        .nodes
        .get(&ActivityId::new("call_bash_long"))
        .expect("tool result should upsert an activity node");
    assert_eq!(node.metadata.label, format!("bash {command}"));

    let detail = state.selected_activity_text();
    assert!(detail.contains(&format!("Tool • bash • bash {command}")));
    assert!(detail.contains("ok"));
}

#[test]
fn successful_read_tool_result_transcript_shows_status_label_and_lines() {
    let mut state = MissionControlState::default();
    let call = crate::providers::ToolCall {
        id: "call_read_lines".to_string(),
        name: "read".to_string(),
        arguments: serde_json::json!({"path":"src/lib.rs"}),
    };
    let result = crate::tools::ToolResult {
        tool_name: "read".to_string(),
        success: true,
        content: "one\ntwo\n".to_string(),
        metadata: serde_json::json!({}),
        display: crate::tools::ToolResultDisplay::default(),
    };
    let summary = crate::output::tool_display_summary(&call, &result);

    state.apply_output_event(&OutputEvent::ToolResult {
        changed_paths: Vec::new(),
        call: Box::new(call),
        result: Box::new(result),
        summary: Box::new(summary),
    });

    assert_eq!(
        state.transcript,
        vec!["tool: ✓ read src/lib.rs • 2 lines".to_string()]
    );
}

#[test]
fn subagents_transcript_uses_singular_task_label_without_duplicate_metadata() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::ToolResult {
        changed_paths: Vec::new(),
        call: Box::new(crate::providers::ToolCall {
            id: "call_subagents_one".to_string(),
            name: "subagents".to_string(),
            arguments: serde_json::json!({}),
        }),
        result: Box::new(crate::tools::ToolResult {
            tool_name: "subagents".to_string(),
            success: true,
            content: "done".to_string(),
            metadata: serde_json::json!({}),
            display: crate::tools::ToolResultDisplay::default(),
        }),
        summary: Box::new(crate::output::ToolDisplaySummary {
            tool_name: "subagents".to_string(),
            status: crate::output::ToolStatus::Success,
            unicode_mark: "✓",
            ascii_mark: "OK",
            label: "subagents • 1 task".to_string(),
            metadata: vec![
                ("tasks".to_string(), "1".to_string()),
                ("completed".to_string(), "1".to_string()),
            ],
        }),
    });

    assert_eq!(
        state.transcript,
        vec!["tool: ✓ subagents • 1 task • 1 completed".to_string()]
    );
}

#[test]
fn transcript_tool_metadata_uses_singular_and_plural_count_labels() {
    assert_eq!(
        transcript_tool_metadata_part("output_lines", "1"),
        Some("1 line".to_string())
    );
    assert_eq!(
        transcript_tool_metadata_part("output_lines", "2"),
        Some("2 lines".to_string())
    );
    assert_eq!(
        transcript_tool_metadata_part("edit_count", "1"),
        Some("1 edit".to_string())
    );
    assert_eq!(
        transcript_tool_metadata_part("edit_count", "3"),
        Some("3 edits".to_string())
    );
    assert_eq!(
        transcript_tool_metadata_part("matches_returned", "1"),
        Some("1 match".to_string())
    );
    assert_eq!(
        transcript_tool_metadata_part("matches_returned", "4"),
        Some("4 matches".to_string())
    );
    assert_eq!(
        transcript_tool_metadata_part("tasks", "1"),
        Some("1 task".to_string())
    );
    assert_eq!(
        transcript_tool_metadata_part("tasks", "5"),
        Some("5 tasks".to_string())
    );
    assert_eq!(
        transcript_tool_metadata_part("reference", "references/checklist.md"),
        Some("reference references/checklist.md".to_string())
    );
}

#[test]
fn subagents_transcript_omits_duplicate_task_metadata() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::ToolResult {
        changed_paths: Vec::new(),
        call: Box::new(crate::providers::ToolCall {
            id: "call_subagents".to_string(),
            name: "subagents".to_string(),
            arguments: serde_json::json!({}),
        }),
        result: Box::new(crate::tools::ToolResult {
            tool_name: "subagents".to_string(),
            success: true,
            content: "done".to_string(),
            metadata: serde_json::json!({}),
            display: crate::tools::ToolResultDisplay::default(),
        }),
        summary: Box::new(crate::output::ToolDisplaySummary {
            tool_name: "subagents".to_string(),
            status: crate::output::ToolStatus::Success,
            unicode_mark: "✓",
            ascii_mark: "OK",
            label: "subagents • 2 tasks".to_string(),
            metadata: vec![
                ("tasks".to_string(), "2".to_string()),
                ("completed".to_string(), "2".to_string()),
            ],
        }),
    });

    assert_eq!(
        state.transcript,
        vec!["tool: ✓ subagents • 2 tasks • 2 completed".to_string()]
    );
}

#[test]
fn subagents_transcript_includes_selected_task_identities() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::ToolResult {
        changed_paths: Vec::new(),
        call: Box::new(crate::providers::ToolCall {
            id: "call_subagents_identity".to_string(),
            name: "subagents".to_string(),
            arguments: serde_json::json!({}),
        }),
        result: Box::new(crate::tools::ToolResult {
            tool_name: "subagents".to_string(),
            success: true,
            content: "done".to_string(),
            metadata: serde_json::json!({}),
            display: crate::tools::ToolResultDisplay::default(),
        }),
        summary: Box::new(crate::output::ToolDisplaySummary {
            tool_name: "subagents".to_string(),
            status: crate::output::ToolStatus::Success,
            unicode_mark: "✓",
            ascii_mark: "OK",
            label: "subagents • 2 tasks".to_string(),
            metadata: vec![
                ("tasks".to_string(), "2".to_string()),
                ("identities".to_string(), "g1=frontend-dev".to_string()),
                ("completed".to_string(), "2".to_string()),
            ],
        }),
    });

    assert_eq!(
        state.transcript,
        vec!["tool: ✓ subagents • 2 tasks • identities g1=frontend-dev • 2 completed".to_string()]
    );
}

#[test]
fn failed_bash_tool_result_transcript_shows_status_exit_and_lines_without_command() {
    let mut state = MissionControlState::default();
    let command = "cargo test super_secret_token=sk-testcredential";
    let call = crate::providers::ToolCall {
        id: "call_bash_fail".to_string(),
        name: "bash".to_string(),
        arguments: serde_json::json!({"command": command, "timeout": 10}),
    };
    let result = crate::tools::ToolResult {
        tool_name: "bash".to_string(),
        success: false,
        content: "error\nmore\n".to_string(),
        metadata: serde_json::json!({"exit_code":101,"timed_out":false}),
        display: crate::tools::ToolResultDisplay::default(),
    };
    let summary = crate::output::tool_display_summary(&call, &result);

    state.apply_output_event(&OutputEvent::ToolResult {
        changed_paths: Vec::new(),
        call: Box::new(call),
        result: Box::new(result),
        summary: Box::new(summary),
    });

    assert_eq!(
        state.transcript,
        vec!["tool: ✗ bash • exit 101 • 2 lines".to_string()]
    );
    assert!(!state.transcript[0].contains(command));
    assert!(!state.transcript[0].contains("sk-testcredential"));
}
