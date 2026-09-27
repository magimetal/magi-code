#[test]
fn code_mode_history_keeps_nested_failures_inspectable_without_transcript_rows() {
    let temp = tempfile::tempdir().unwrap();
    let event = |kind, payload| {
        SessionEvent::new(kind, "batch-history".into(), temp.path().into(), payload)
    };
    let events = vec![
        event(
            "tool_call",
            serde_json::json!({"id":"batch","name":"code_mode","arguments":{"code":"return tools.call('read', {});"}}),
        ),
        event(
            "code_mode_tool_call",
            serde_json::json!({"id":"inner","parent_call_id":"batch","sequence":1,"name":"read","arguments":{}}),
        ),
        event(
            "code_mode_tool_result",
            serde_json::json!({"call_id":"inner","parent_call_id":"batch","sequence":1,"result":{"tool_name":"read","success":false,"content":"missing paths","metadata":{}}}),
        ),
        event(
            "tool_result",
            serde_json::json!({"call_id":"batch","result":{"tool_name":"code_mode","success":true,"content":"completed with one failure","metadata":{}}}),
        ),
    ];
    let mut ui = state::MissionControlState::default();
    hydrate_session_history(&mut ui, &events, &InjectedContentSettings::default());
    assert_eq!(ui.roots, vec![ActivityId::new("batch")]);
    assert_eq!(
        ui.nodes[&ActivityId::new("inner")].status,
        ActivityStatus::Failed
    );
    assert_eq!(
        ui.nodes[&ActivityId::new("inner")].parent_id,
        Some(ActivityId::new("batch"))
    );
    assert!(
        !ui.transcript
            .iter()
            .any(|line| line.contains("missing paths"))
    );
    let text = ui.transcript_visual_text();
    assert!(
        text.contains("Script completed · 0 succeeded · 1 failed"),
        "{text}"
    );
    assert!(text.contains("read: missing paths"), "{text}");
    let tokens = crate::context::estimate_text_tokens("completed with one failure");
    assert!(
        text.contains(&format!("Model response: ≈{tokens} tokens")),
        "{text}"
    );
}

use super::*;

#[test]
fn hydrated_protection_card_uses_durable_assessment_and_hides_disabled_checks() {
    for (action, enforced) in [("pending", true), ("not_assessed", false)] {
        let temp = tempfile::tempdir().unwrap();
        let event = |kind, payload| {
            crate::sessions::SessionEvent::new(
                kind,
                "assessment-session".into(),
                temp.path().to_path_buf(),
                payload,
            )
        };
        let mut events = vec![
            event(
                "tool_call",
                serde_json::json!({"id": "call_1", "name": "read", "arguments": {"paths": ["source.txt"]}}),
            ),
            event(
                "tool_result",
                serde_json::json!({"call_id": "call_1", "result": {
                    "tool_name": "read", "success": true, "content": "Raw source content",
                    "metadata": {"prompt_injection_protection": {"action": action, "enforced": enforced, "result_id": "result_1"}}
                }}),
            ),
        ];
        if enforced {
            events.push(event(
                "session_title",
                serde_json::json!({"title": "Read source"}),
            ));
            events.push(event("tool_result_assessment", serde_json::json!({"call_id": "call_1", "prompt_injection_protection": {"action": "quarantine", "enforced": true, "result_id": "result_1"}})));
        }
        let mut ui_state = state::MissionControlState::default();
        hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());
        let cards = crate::tui::transcript_cards::project_cards(&ui_state);
        let rows = cards
            .iter()
            .flat_map(|card| &card.metadata)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(rows.contains("quarantine"), enforced, "{rows}");
        assert!(!rows.contains("pending"));
        assert!(!rows.contains("not_assessed"));
    }
}

#[test]
fn hydrate_multiple_compaction_checkpoints_projects_distinct_cards() {
    let temp = tempfile::TempDir::new().unwrap();
    let event = |summary| {
        crate::sessions::SessionEvent::new(
            "compaction",
            "hydrated-compactions".to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"summary": summary}),
        )
    };
    let mut ui_state = state::MissionControlState::default();
    hydrate_session_history(
        &mut ui_state,
        &[event("first"), event("second")],
        &InjectedContentSettings::default(),
    );
    let cards = crate::tui::transcript_cards::project_cards(&ui_state);
    assert_eq!(cards.len(), 2);
    assert!(cards.iter().all(|card| card.body != "0/0"));
}

#[test]
fn persisted_compaction_summary_is_intact_in_primary_tui_card() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let summary = (0..600)
        .map(|index| format!("第{index} 行 — persisted summary 😀"))
        .collect::<Vec<_>>()
        .join("\n");

    crate::sessions::record_session_compaction(
        &session,
        temp.path(),
        &summary,
        "test-provider",
        "test-model",
        0,
    )
    .unwrap();
    let events = session.read_events().unwrap();
    let (checkpoint, diagnostics) =
        crate::sessions::latest_valid_compaction_checkpoint(session.id(), &events);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let checkpoint = checkpoint.expect("persisted compaction checkpoint");
    assert_eq!(checkpoint.summary, summary);

    let mut ui_state = state::MissionControlState::default();
    ui_state.apply_compaction_history_summary_at(&checkpoint.summary, None);
    let cards = crate::tui::transcript_cards::project_cards(&ui_state);
    assert_eq!(cards.len(), 1);
    assert_eq!(
        cards[0].role,
        crate::tui::transcript_cards::TranscriptCardRole::Compaction
    );
    assert!(cards[0].body.ends_with(&summary), "{}", cards[0].body);
    assert!(
        !cards[0].body.contains("… [truncated]"),
        "{}",
        cards[0].body
    );
}

#[test]
fn completion_only_compaction_event_creates_one_card() {
    let mut ui_state = state::MissionControlState::default();
    ui_state.apply_compaction_history_summary_at("summary", None);
    let cards = crate::tui::transcript_cards::project_cards(&ui_state);
    assert_eq!(cards.len(), 1);
    assert_eq!(
        cards[0].role,
        crate::tui::transcript_cards::TranscriptCardRole::Compaction
    );
}

#[test]
fn hydrate_session_history_preserves_assistant_turn_with_repeated_prefix() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = "prefix-session";
    let events = vec![
        crate::sessions::SessionEvent::new(
            "user_input",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"first prompt"}),
        ),
        crate::sessions::SessionEvent::new(
            "assistant_output",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"shared prefix"}),
        ),
        crate::sessions::SessionEvent::new(
            "user_input",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"second prompt"}),
        ),
        crate::sessions::SessionEvent::new(
            "assistant_output",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"shared prefix and new content"}),
        ),
    ];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    assert_eq!(
        ui_state.transcript,
        vec![
            "you: first prompt".to_string(),
            "assistant: shared prefix".to_string(),
            "you: second prompt".to_string(),
            "assistant: shared prefix and new content".to_string(),
        ]
    );
}

#[test]
fn hydrate_session_history_reconciles_assistant_output_after_tool_segment() {
    let cases = [
        (
            "diagnostic after segment",
            "I'll read.",
            "Done.",
            vec![
                (
                    "diagnostic",
                    serde_json::json!({"level":"info","message":"provider metadata"}),
                ),
                ("assistant_output", serde_json::json!({"text":"Done."})),
            ],
            vec!["assistant: Done.", "info: provider metadata"],
        ),
        (
            "cumulative output strips prior segment",
            "I'll read.",
            "Found it.",
            vec![(
                "assistant_output",
                serde_json::json!({"text":"I'll read.Found it."}),
            )],
            vec!["assistant: Found it."],
        ),
        (
            "repeated identical cumulative segments",
            "Same.",
            "Same.",
            vec![("assistant_output", serde_json::json!({"text":"Same.Same."}))],
            vec!["assistant: Same."],
        ),
    ];

    for (case, first_chunk, second_chunk, tail, expected_after_tool) in cases {
        let temp = tempfile::TempDir::new().unwrap();
        let event = |event_type: &str, payload| {
            crate::sessions::SessionEvent::new(
                event_type,
                "assistant-reconcile-session".to_string(),
                temp.path().to_path_buf(),
                payload,
            )
        };
        let mut events = vec![
            event("assistant_chunk", serde_json::json!({"text": first_chunk})),
            event(
                "tool_call",
                serde_json::json!({"id":"call_read","name":"read","arguments":{"paths":["src/lib.rs"]}}),
            ),
            event(
                "tool_result",
                serde_json::json!({"call_id":"call_read","result":{"tool_name":"read","success":true,"content":"contents","metadata":{}}}),
            ),
            event("assistant_chunk", serde_json::json!({"text": second_chunk})),
        ];
        events.extend(
            tail.into_iter()
                .map(|(event_type, payload)| event(event_type, payload)),
        );
        let mut ui_state = state::MissionControlState::default();

        hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

        assert_eq!(
            ui_state.transcript.len(),
            2 + expected_after_tool.len(),
            "{case}"
        );
        assert_eq!(
            ui_state.transcript[0],
            format!("assistant: {first_chunk}"),
            "{case}"
        );
        assert!(ui_state.transcript[1].starts_with("tool: "), "{case}");
        for (offset, expected) in expected_after_tool.iter().enumerate() {
            assert_eq!(ui_state.transcript[2 + offset], *expected, "{case}");
        }
    }
}

#[test]
fn hydrate_session_history_replays_reasoning_summary_in_order() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = "reasoning-session";
    let events = vec![
        crate::sessions::SessionEvent::new(
            "user_input",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"first prompt"}),
        ),
        crate::sessions::SessionEvent::new(
            "reasoning_summary",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"provider summary"}),
        ),
        crate::sessions::SessionEvent::new(
            "reasoning_summary",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"planned tool"}),
        ),
        crate::sessions::SessionEvent::new(
            "assistant_output",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"answer"}),
        ),
    ];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    assert_eq!(
        ui_state.transcript,
        vec![
            "you: first prompt".to_string(),
            "thinking: provider summary".to_string(),
            "thinking: planned tool".to_string(),
            "assistant: answer".to_string(),
        ]
    );
    assert_eq!(
        ui_state.roots,
        vec![
            ActivityId::new("history/reasoning/1/legacy-1-1"),
            ActivityId::new("history/reasoning/1/legacy-1-2")
        ]
    );
}

#[test]
fn hydrate_reasoning_identity_uses_persisted_turn_namespace() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = "reasoning-turn-id-session";
    let make_event = |text: &str, turn_id: &str| {
        crate::sessions::SessionEvent::new(
            "reasoning_summary",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({
                "text": text,
                "item_id": "rs_same",
                "turn_id": turn_id
            }),
        )
    };
    let events = vec![
        make_event("first", "persisted-a"),
        make_event("updated", "persisted-a"),
        make_event("second", "persisted-b"),
    ];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    assert_eq!(
        ui_state.roots,
        vec![
            ActivityId::new("history/reasoning/persisted-a/rs_same"),
            ActivityId::new("history/reasoning/persisted-b/rs_same"),
        ]
    );
    assert_eq!(
        ui_state.transcript,
        vec![
            "thinking: updated".to_string(),
            "thinking: second".to_string()
        ]
    );
}

#[test]
fn hydrate_session_history_resets_reasoning_group_per_user_turn() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = "reasoning-session";
    let events = vec![
        crate::sessions::SessionEvent::new(
            "user_input",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"first prompt"}),
        ),
        crate::sessions::SessionEvent::new(
            "reasoning_summary",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"first summary"}),
        ),
        crate::sessions::SessionEvent::new(
            "user_input",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"second prompt"}),
        ),
        crate::sessions::SessionEvent::new(
            "reasoning_summary",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"second summary"}),
        ),
    ];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    assert_eq!(
        ui_state.roots,
        vec![
            ActivityId::new("history/reasoning/1/legacy-1-1"),
            ActivityId::new("history/reasoning/2/legacy-2-3")
        ]
    );
    assert_eq!(
        ui_state.nodes[&ActivityId::new("history/reasoning/1/legacy-1-1")]
            .metadata
            .detail
            .as_deref(),
        Some("first summary")
    );
    assert_eq!(
        ui_state.nodes[&ActivityId::new("history/reasoning/2/legacy-2-3")]
            .metadata
            .detail
            .as_deref(),
        Some("second summary")
    );
}

#[test]
fn regression_preserves_hydrated_tool_detail_and_transcript_row() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = "tool-session";
    let events = vec![
        crate::sessions::SessionEvent::new(
            "tool_call",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"id":"call_bash","name":"bash","arguments":{"command":"false","intent":"Check failure reporting","timeout":5}}),
        ),
        crate::sessions::SessionEvent::new(
            "tool_result",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"call_id":"call_bash","result":{"tool_name":"bash","success":false,"content":"stderr: boom","metadata":{"exit_code":1}}}),
        ),
    ];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    let detail = ui_state.selected_activity_text();
    assert!(!detail.contains("TOOL START"));
    assert!(detail.contains("Status: FAILED"));
    assert!(detail.contains("▾ Metadata / Params"));
    assert!(detail.contains("\"command\": \"false\""));
    assert!(detail.contains("Sanitized Output:"));
    assert!(detail.contains("stderr: boom"));
    assert!(!detail.contains("TOOL END"));
    assert!(
        ui_state
            .transcript
            .iter()
            .any(|line| line.starts_with("tool:") && line.contains("bash"))
    );
    let transcript = ui_state.transcript_visual_text();
    assert!(
        transcript.contains("Check failure reporting\n  false"),
        "{transcript}"
    );
}

#[test]
fn round_four_hydrates_local_before_hook_failure_detail() {
    let temp = tempfile::TempDir::new().unwrap();
    let events = vec![
        crate::sessions::SessionEvent::new(
            "tool_call",
            "hook-failure".to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"id":"call_hook","name":"bash","arguments":{"command":"false"}}),
        ),
        crate::sessions::SessionEvent::new(
            "tool_display_result",
            "hook-failure".to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"call_id":"call_hook","result":{"tool_name":"bash","success":false,"content":"tool call failed by local before_tool hook policy: tool=bash hook=<redacted> category=exit","metadata":{"call_id":"call_hook","hook_failed":true}}}),
        ),
    ];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    let detail = ui_state.selected_activity_text();
    assert!(detail.contains("Status: FAILED"), "{detail}");
    assert!(detail.contains("\"hook_failed\": true"), "{detail}");
    assert!(detail.contains("before_tool hook policy"), "{detail}");
}

#[test]
fn hydrate_interrupted_tool_accepts_legacy_canceled_status_and_keeps_params() {
    let temp = tempfile::TempDir::new().unwrap();
    let events = vec![
        crate::sessions::SessionEvent::new(
            "tool_call",
            "interrupted".to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"id":"call_write","name":"write","arguments":{"path":"a.txt","content":"draft"}}),
        ),
        crate::sessions::SessionEvent::new(
            "turn_status",
            "interrupted".to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"status":"canceled","assistant_text":""}),
        ),
    ];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    let detail = ui_state.selected_activity_text();
    assert!(detail.contains("Status: CANCELED"), "{detail}");
    assert!(detail.contains("\"path\": \"a.txt\""), "{detail}");
    assert!(detail.contains("\"content\": \"draft\""), "{detail}");
    assert!(detail.contains("\"metadata\": {}"), "{detail}");
    let (_, output) = detail.split_once("Sanitized Output:").unwrap();
    assert!(output.trim().is_empty(), "{detail}");
}

#[test]
fn hydrate_interrupted_tools_close_with_malformed_assistant_text() {
    let temp = tempfile::TempDir::new().unwrap();
    for (status, expected_status, expected_label) in [
        ("failed", ActivityStatus::Failed, "Status: FAILED"),
        ("cancelled", ActivityStatus::Canceled, "Status: CANCELED"),
    ] {
        let session_id = format!("interrupted-{status}");
        let events = vec![
            crate::sessions::SessionEvent::new(
                "tool_call",
                session_id.clone(),
                temp.path().to_path_buf(),
                serde_json::json!({
                    "id":"call_interrupted",
                    "name":"write",
                    "arguments":{"path":"a.txt","content":"draft"}
                }),
            ),
            crate::sessions::SessionEvent::new(
                "turn_status",
                session_id,
                temp.path().to_path_buf(),
                serde_json::json!({
                    "status":status,
                    "assistant_text":{"not":"text"}
                }),
            ),
        ];
        let mut ui_state = state::MissionControlState::default();

        hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

        let node = ui_state
            .nodes
            .get(&ActivityId::new("call_interrupted"))
            .unwrap();
        assert_eq!(node.status, expected_status, "{status}: {node:?}");
        let detail = ui_state.selected_activity_text();
        assert!(detail.contains(expected_label), "{status}: {detail}");
        assert!(detail.contains("\"path\": \"a.txt\""), "{status}: {detail}");
    }
}

#[test]
fn hydrate_session_history_warns_for_malformed_tool_result() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = "malformed-tool-result-session";
    let events = vec![crate::sessions::SessionEvent::new(
        "tool_result",
        session_id.to_string(),
        temp.path().to_path_buf(),
        serde_json::json!({"call_id":"call_bash","result":{"tool_name":42,"success":"nope"}}),
    )];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    assert_eq!(ui_state.transcript.len(), 1);
    assert!(
        ui_state.transcript[0].contains(
            "warning: session replay warning: tool_result event has malformed result payload"
        ),
        "{:?}",
        ui_state.transcript
    );
    assert!(!ui_state.transcript[0].contains("call_bash"));
    assert!(!ui_state.transcript[0].contains("tool_name"));
}

#[test]
fn hydrate_session_history_hook_lifecycle_nests_under_tool() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = "hook-session";
    let events = vec![
        crate::sessions::SessionEvent::new(
            "tool_call",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"id":"call_bash","name":"bash","arguments":{"command":"true"}}),
        ),
        crate::sessions::SessionEvent::new(
            "hook_lifecycle",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({
                "phase":"before_tool",
                "label":"audit",
                "target_tool":"bash",
                "status":"started",
                "policy":"warn",
                "target_ran":false,
                "tool_call_id":"call_bash",
                "activity_id":"call_bash/before_tool-hook-0",
                "hook_index":0
            }),
        ),
        crate::sessions::SessionEvent::new(
            "hook_lifecycle",
            session_id.to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({
                "phase":"before_tool",
                "label":"audit",
                "target_tool":"bash",
                "status":"success",
                "policy":"warn",
                "target_ran":false,
                "tool_call_id":"call_bash",
                "activity_id":"call_bash/before_tool-hook-0",
                "hook_index":0,
                "elapsed_ms":1
            }),
        ),
    ];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    let hook_id = ActivityId::new("call_bash/before_tool-hook-0");
    assert_eq!(
        ui_state.nodes.get(&hook_id).unwrap().kind,
        ActivityKind::Hook
    );
    assert_eq!(
        ui_state.nodes.get(&hook_id).unwrap().parent_id,
        Some(ActivityId::new("call_bash"))
    );
    assert_eq!(
        ui_state.nodes.get(&hook_id).unwrap().status,
        ActivityStatus::Success
    );
}

#[test]
fn hydrate_session_history_hook_lifecycle_missing_correlation_is_root() {
    let temp = tempfile::TempDir::new().unwrap();
    let event = crate::sessions::SessionEvent::new(
        "hook_lifecycle",
        "hook-session".to_string(),
        temp.path().to_path_buf(),
        serde_json::json!({
            "phase":"after_tool",
            "label":"orphan",
            "target_tool":"bash",
            "status":"failed",
            "policy":"warn",
            "category":"exit",
            "message":"failed without correlation"
        }),
    );
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &[event], &InjectedContentSettings::default());

    assert_eq!(ui_state.roots.len(), 1);
    let root = ui_state.roots[0].clone();
    assert_eq!(ui_state.nodes.get(&root).unwrap().kind, ActivityKind::Hook);
    assert_eq!(
        ui_state.nodes.get(&root).unwrap().status,
        ActivityStatus::Failed
    );
}

#[test]
fn hydrate_session_history_hook_lifecycle_detail_is_sanitized() {
    let temp = tempfile::TempDir::new().unwrap();
    let secret = "sk-hookSecret123456";
    let event = crate::sessions::SessionEvent::new(
        "hook_lifecycle",
        "hook-session".to_string(),
        temp.path().to_path_buf(),
        serde_json::json!({
            "phase":"before_tool",
            "label":format!("audit {secret}"),
            "target_tool":"bash",
            "status":"failed",
            "policy":"warn",
            "category":"exit",
            "message":format!("Authorization: Bearer {secret}"),
            "command":format!("echo {secret}"),
            "stdout":secret,
            "stderr":secret
        }),
    );
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &[event], &InjectedContentSettings::default());

    let detail = ui_state.selected_activity_text();
    assert!(detail.contains("<redacted>"));
    assert!(!detail.contains(secret));
    assert!(!detail.contains("echo"));
    assert!(!detail.contains("stdout"));
    assert!(!detail.contains("stderr"));
}

#[test]
fn hydrate_session_history_replays_provider_context_injection_metadata_style() {
    let temp = tempfile::TempDir::new().unwrap();
    let events = vec![provider_context_injection_event(
        temp.path(),
        "success",
        1,
        Some("after_tool:call_bash:0"),
        None,
    )];
    let mut ui_state = state::MissionControlState::default();
    let settings = InjectedContentSettings {
        show_in_transcript: true,
        show_in_activity_tree: true,
        style: InjectedContentStyle::Metadata,
    };

    hydrate_session_history(&mut ui_state, &events, &settings);

    assert_eq!(
        ui_state.transcript,
        vec!["provider context injection · inject docs · success · 1 item · 42 bytes"]
    );
    let id = ActivityId::new("provider-context-injection/bash/after_tool/after_tool:call_bash:0");
    let node = ui_state.nodes.get(&id).unwrap();
    assert_eq!(node.kind, ActivityKind::ProviderContextInjection);
    assert_eq!(node.status, ActivityStatus::Success);
    assert_eq!(
        node.metadata.fields,
        vec![
            ("phase".to_string(), "after_tool".to_string()),
            ("hook_label".to_string(), "inject docs".to_string()),
            ("target".to_string(), "bash".to_string()),
            ("status".to_string(), "success".to_string()),
            ("item_count".to_string(), "1".to_string()),
            ("bytes".to_string(), "42".to_string()),
        ]
    );
}

#[test]
fn hydrate_session_history_replays_provider_context_injection_content_style() {
    let temp = tempfile::TempDir::new().unwrap();
    let events = vec![
        provider_context_injection_event(
            temp.path(),
            "success",
            1,
            Some("after_tool:call_bash:0"),
            None,
        ),
        provider_context_item_event(temp.path(), "injected content body"),
    ];
    let mut ui_state = state::MissionControlState::default();
    let settings = InjectedContentSettings {
        show_in_transcript: true,
        show_in_activity_tree: false,
        style: InjectedContentStyle::Content,
    };

    hydrate_session_history(&mut ui_state, &events, &settings);

    assert_eq!(
        ui_state.transcript,
        vec![
            "provider context injection · inject docs · success · 1 item · 42 bytes\ninjected content body"
        ]
    );
    assert!(ui_state.nodes.is_empty());
}

#[test]
fn hydrate_session_history_provider_context_injection_ambiguous_multi_hook_is_metadata_only() {
    let temp = tempfile::TempDir::new().unwrap();
    let events = vec![
        provider_context_injection_event(temp.path(), "success", 1, None, None),
        provider_context_injection_event(temp.path(), "success", 1, None, None),
        provider_context_item_event(temp.path(), "first injected content"),
        provider_context_item_event(temp.path(), "second injected content"),
    ];
    let mut ui_state = state::MissionControlState::default();
    let settings = InjectedContentSettings {
        show_in_transcript: true,
        show_in_activity_tree: false,
        style: InjectedContentStyle::Content,
    };

    hydrate_session_history(&mut ui_state, &events, &settings);

    assert_eq!(ui_state.transcript.len(), 2);
    assert!(!ui_state.transcript[0].contains("first injected content"));
    assert!(!ui_state.transcript[1].contains("second injected content"));
}

#[test]
fn hydrate_session_history_provider_context_injection_distinguishes_repeated_call_ids() {
    let temp = tempfile::TempDir::new().unwrap();
    let events = vec![
        provider_context_injection_event(
            temp.path(),
            "success",
            1,
            Some("after_tool:call_one:0"),
            Some("call_one"),
        ),
        provider_context_injection_event(
            temp.path(),
            "success",
            1,
            Some("after_tool:call_two:0"),
            Some("call_two"),
        ),
        provider_context_item_event(temp.path(), "first injected content"),
        provider_context_item_event(temp.path(), "second injected content"),
    ];
    let mut ui_state = state::MissionControlState::default();
    let settings = InjectedContentSettings {
        show_in_transcript: true,
        show_in_activity_tree: false,
        style: InjectedContentStyle::Content,
    };

    hydrate_session_history(&mut ui_state, &events, &settings);

    assert!(ui_state.transcript[0].contains("first injected content"));
    assert!(ui_state.transcript[1].contains("second injected content"));
}

#[test]
fn hydrate_session_history_provider_context_injection_nests_under_tool_call_id() {
    let temp = tempfile::TempDir::new().unwrap();
    let events = vec![
        crate::sessions::SessionEvent::new(
            "tool_call",
            "injection-session".to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"id":"call_bash","name":"bash","arguments":{"command":"true"}}),
        ),
        provider_context_injection_event(
            temp.path(),
            "success",
            1,
            Some("after_tool:call_bash:0"),
            Some("call_bash"),
        ),
    ];
    let mut ui_state = state::MissionControlState::default();
    let settings = InjectedContentSettings {
        show_in_transcript: false,
        show_in_activity_tree: true,
        style: InjectedContentStyle::Metadata,
    };

    hydrate_session_history(&mut ui_state, &events, &settings);

    let id =
        ActivityId::new("call_bash/after_tool-provider-context-injection-after_tool:call_bash:0");
    assert_eq!(
        ui_state.nodes.get(&id).unwrap().parent_id,
        Some(ActivityId::new("call_bash"))
    );
}

#[test]
fn hydrate_session_history_provider_context_injection_disabled_settings_emit_no_rows() {
    let temp = tempfile::TempDir::new().unwrap();
    let events = vec![
        provider_context_injection_event(
            temp.path(),
            "success",
            1,
            Some("after_tool:call_bash:0"),
            None,
        ),
        provider_context_item_event(temp.path(), "injected content body"),
    ];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    assert!(ui_state.transcript.is_empty());
    assert!(ui_state.nodes.is_empty());
}

#[test]
fn hydrate_session_history_replays_subdir_instruction_load() {
    let temp = tempfile::TempDir::new().unwrap();
    let path = temp.path().join("nested/AGENTS.md");
    let events = vec![crate::sessions::SessionEvent::new(
        "subdir_instruction_load",
        "subdir-session".to_string(),
        temp.path().to_path_buf(),
        serde_json::json!({
            "source":"subdir_agents",
            "path":path,
            "status":"success",
            "bytes":1234
        }),
    )];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    let expected_label = format!(
        "Loaded subdirectory instructions: {}",
        temp.path().join("nested/AGENTS.md").display()
    );
    assert_eq!(ui_state.transcript, vec![expected_label.clone()]);
    assert_eq!(ui_state.roots.len(), 1);
    let node = ui_state.nodes.get(&ui_state.roots[0]).unwrap();
    assert_eq!(node.kind, ActivityKind::ProviderContextInjection);
    assert_eq!(node.status, ActivityStatus::Success);
    assert_eq!(node.metadata.label, expected_label);
    assert_eq!(
        node.metadata.fields,
        vec![
            ("source".to_string(), "subdir_agents".to_string()),
            (
                "path".to_string(),
                temp.path().join("nested/AGENTS.md").display().to_string()
            ),
            ("status".to_string(), "success".to_string()),
            ("bytes".to_string(), "1234".to_string()),
        ]
    );
}

#[test]
fn hydrate_automatic_compaction_prompt_preserves_legacy_display_provenance() {
    let temp = tempfile::TempDir::new().unwrap();
    let mut event = crate::sessions::SessionEvent::new(
        "user_input",
        "automatic-prompt".to_string(),
        temp.path().to_path_buf(),
        serde_json::json!({
            "text":"continue after compaction",
            "origin":"automatic_compaction"
        }),
    );
    event.timestamp =
        chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2024, 1, 2, 3, 4, 5).unwrap();
    let timestamp = event.timestamp;
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &[event], &InjectedContentSettings::default());

    assert_eq!(
        ui_state.transcript.get(0).unwrap().kind(),
        &crate::tui::transcript::TranscriptEntryKind::UserPrompt { automatic: true }
    );
    let card = &crate::tui::transcript_cards::project_cards(&ui_state)[0];
    assert_eq!(
        card.role,
        crate::tui::transcript_cards::TranscriptCardRole::Diagnostic
    );
    assert_eq!(card.body, "you [automatic]: continue after compaction");
    assert!(
        crate::tui::transcript_cards::visual_text(&ui_state)
            .contains("you [automatic]: continue after compaction")
    );
    assert_eq!(
        ui_state.transcript_timestamp(0),
        Some(timestamp.with_timezone(&chrono::Local))
    );
}

#[test]
fn hydrate_terminal_status_restores_chunkless_assistant_text_once() {
    let temp = tempfile::TempDir::new().unwrap();
    for wire_status in ["cancelled", "failed", "compaction_required"] {
        let session_id = format!("terminal-{wire_status}");
        let event = |event_type, payload| {
            crate::sessions::SessionEvent::new(
                event_type,
                session_id.clone(),
                temp.path().to_path_buf(),
                payload,
            )
        };
        let user = event("user_input", serde_json::json!({"text":"prompt"}));
        let mut terminal = event(
            "turn_status",
            serde_json::json!({
                "status":wire_status,
                "assistant_text":"partial answer"
            }),
        );
        terminal.timestamp =
            chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2024, 1, 2, 3, 4, 6).unwrap();
        let terminal_timestamp = terminal.timestamp;
        let repeated = event(
            "turn_status",
            serde_json::json!({
                "status":wire_status,
                "assistant_text":"different duplicate"
            }),
        );
        let mut ui_state = state::MissionControlState::default();

        hydrate_session_history(
            &mut ui_state,
            &[user, terminal, repeated],
            &InjectedContentSettings::default(),
        );

        assert_eq!(
            ui_state.transcript,
            vec![
                "you: prompt".to_string(),
                "assistant: partial answer".to_string(),
            ],
            "{wire_status}"
        );
        assert_eq!(
            ui_state.transcript.get(1).unwrap().kind(),
            &crate::tui::transcript::TranscriptEntryKind::Assistant
        );
        assert_eq!(
            ui_state.transcript_timestamp(1),
            Some(terminal_timestamp.with_timezone(&chrono::Local)),
            "{wire_status}"
        );
    }
}

#[test]
fn hydrate_terminal_status_skips_existing_chunks_and_malformed_text() {
    let temp = tempfile::TempDir::new().unwrap();
    let event = |event_type, payload| {
        crate::sessions::SessionEvent::new(
            event_type,
            "terminal-chunk".to_string(),
            temp.path().to_path_buf(),
            payload,
        )
    };
    let mut with_chunk = state::MissionControlState::default();
    hydrate_session_history(
        &mut with_chunk,
        &[
            event("user_input", serde_json::json!({"text":"prompt"})),
            event("assistant_chunk", serde_json::json!({"text":"streamed"})),
            event(
                "turn_status",
                serde_json::json!({
                    "status":"failed",
                    "assistant_text":"fallback must not duplicate"
                }),
            ),
        ],
        &InjectedContentSettings::default(),
    );
    assert_eq!(
        with_chunk.transcript,
        vec!["you: prompt".to_string(), "assistant: streamed".to_string()]
    );

    let mut malformed = state::MissionControlState::default();
    hydrate_session_history(
        &mut malformed,
        &[
            event("user_input", serde_json::json!({"text":"prompt"})),
            event(
                "turn_status",
                serde_json::json!({
                    "status":"failed",
                    "assistant_text":{"not":"text"}
                }),
            ),
        ],
        &InjectedContentSettings::default(),
    );
    assert_eq!(malformed.transcript, vec!["you: prompt".to_string()]);
}

fn provider_context_injection_event(
    path: &std::path::Path,
    status: &str,
    item_count: usize,
    injection_id: Option<&str>,
    tool_call_id: Option<&str>,
) -> crate::sessions::SessionEvent {
    let mut payload = serde_json::json!({
        "phase":"after_tool",
        "label":"inject docs",
        "target_tool":"bash",
        "status":status,
        "item_count":item_count,
        "byte_count":42,
        "max_bytes":2048,
        "hook_index":0
    });
    if let Some(injection_id) = injection_id {
        payload["injection_id"] = serde_json::Value::String(injection_id.to_string());
    }
    if let Some(tool_call_id) = tool_call_id {
        payload["tool_call_id"] = serde_json::Value::String(tool_call_id.to_string());
    }
    crate::sessions::SessionEvent::new(
        "hook_context_injection",
        "injection-session".to_string(),
        path.to_path_buf(),
        payload,
    )
}

fn provider_context_item_event(
    path: &std::path::Path,
    content: &str,
) -> crate::sessions::SessionEvent {
    crate::sessions::SessionEvent::new(
        "provider_context_item",
        "injection-session".to_string(),
        path.to_path_buf(),
        serde_json::json!({"role":"user","content":content}),
    )
}
#[test]
fn hydrate_session_history_replays_diagnostics_with_redaction_and_order() {
    let temp = tempfile::TempDir::new().unwrap();
    let secret = "sentinelHydratedToken123";
    let events = vec![
        crate::sessions::SessionEvent::new(
            "assistant_chunk",
            "diagnostic-session".to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"partial"}),
        ),
        crate::sessions::SessionEvent::new(
            "diagnostic",
            "diagnostic-session".to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"level":"warning","message":format!("Bearer {secret}")}),
        ),
        crate::sessions::SessionEvent::new(
            "hook_diagnostic",
            "diagnostic-session".to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({
                "phase":"after_tool",
                "tool":"bash",
                "label":"audit",
                "category":"exit",
                "policy":"warn",
                "target_ran":false,
                "message":format!("hook Bearer {secret}")
            }),
        ),
    ];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    assert_eq!(
        ui_state.transcript,
        vec![
            "assistant: partial".to_string(),
            "warning: Bearer <redacted>".to_string(),
            "hook: hook Bearer <redacted>".to_string(),
        ]
    );
    assert!(!ui_state.transcript.iter().any(|line| line.contains(secret)));

    let mut live_state = state::MissionControlState::default();
    for event in [
        OutputEvent::AssistantDelta {
            text: "partial".to_string(),
        },
        OutputEvent::Diagnostic {
            level: "warning".to_string(),
            message: format!("Bearer {secret}"),
        },
        OutputEvent::HookDiagnostic {
            diagnostic: Box::new(HookDiagnostic {
                phase: HookPhase::After,
                tool_name: "bash".to_string(),
                label: "audit".to_string(),
                category: HookFailureCategory::Exit,
                policy: HookFailurePolicy::Warn,
                target_ran: false,
                message: format!("hook Bearer {secret}"),
            }),
        },
    ] {
        live_state.apply_output_event(&event);
    }
    assert_eq!(ui_state.transcript, live_state.transcript);
}

#[test]
fn hydrate_session_history_ignores_malformed_diagnostic_fields() {
    let temp = tempfile::TempDir::new().unwrap();
    let events = vec![
        crate::sessions::SessionEvent::new(
            "diagnostic",
            "malformed-diagnostic-session".to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"message":42}),
        ),
        crate::sessions::SessionEvent::new(
            "hook_diagnostic",
            "malformed-diagnostic-session".to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"message":"ok","target_ran":"yes"}),
        ),
    ];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    assert_eq!(ui_state.transcript, vec!["hook: ok".to_string()]);
}

#[test]
fn hydrate_session_history_restores_subagent_children_and_card_statuses() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = "subagent-history";
    let event = |event_type, payload| {
        crate::sessions::SessionEvent::new(
            event_type,
            session_id.to_string(),
            temp.path().to_path_buf(),
            payload,
        )
    };
    let output = serde_json::json!({
        "summary": {"total": 2, "completed": 1, "failed": 1},
        "results": [
            {
                "id": "g1",
                "status": "completed",
                "intent": "inspect hydration",
                "agent": "reviewer",
                "identity": null,
                "cwd": temp.path().display().to_string(),
                "session_id": null,
                "session_path": null,
                "changed_files": [],
                "output": "child completed",
                "output_truncated": false,
                "error": null,
                "usage": {
                    "whole_run": {
                        "effective_input": 18,
                        "output": 3,
                        "cache_read": 6,
                        "cache_known": true
                    },
                    "latest": {
                        "effective_input": 12,
                        "output": 2,
                        "cache_read": 4,
                        "cache_known": true
                    },
                    "latest_request_sequence": 7,
                    "latest_final": false
                }
            },
            {
                "id": "g2",
                "status": "failed",
                "intent": "check fallback",
                "agent": null,
                "identity": null,
                "cwd": temp.path().display().to_string(),
                "session_id": null,
                "session_path": null,
                "changed_files": [],
                "output": "",
                "output_truncated": false,
                "error": "child failed"
            }
        ]
    });
    let events = vec![
        event(
            "tool_call",
            serde_json::json!({
                "id": "call_subagents",
                "name": tool_name::SUBAGENTS,
                "arguments": {
                    "tasks": [
                        {
                            "intent": "inspect hydration",
                            "agent": "reviewer",
                            "identity": "frontend-dev",
                            "context": "private child context",
                            "cwd": null
                        },
                        {
                            "intent": "check fallback",
                            "agent": null,
                            "identity": null,
                            "context": null,
                            "cwd": null
                        }
                    ],
                    "concurrency": 2
                }
            }),
        ),
        event(
            "tool_result",
            serde_json::json!({
                "call_id": "call_subagents",
                "result": {
                    "tool_name": tool_name::SUBAGENTS,
                    "success": false,
                    "content": serde_json::to_string(&output).unwrap(),
                    "metadata": {}
                }
            }),
        ),
    ];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    let parent = ActivityId::new("call_subagents");
    let g1 = ActivityId::new("call_subagents/g1");
    let g2 = ActivityId::new("call_subagents/g2");
    assert_eq!(
        ui_state.children.get(&parent),
        Some(&vec![g1.clone(), g2.clone()])
    );
    assert_eq!(ui_state.nodes[&g1].kind, ActivityKind::SubagentTask);
    assert_eq!(ui_state.nodes[&g1].status, ActivityStatus::Success);
    assert_eq!(ui_state.nodes[&g1].preview, "child completed");
    let expected_usage = crate::output::NormalizedUsageAggregate {
        whole_run: crate::output::NormalizedUsageSnapshot {
            effective_input: 18,
            output: 3,
            cache_read: 6,
            cache_known: true,
        },
        latest: Some(crate::output::NormalizedUsageSnapshot {
            effective_input: 12,
            output: 2,
            cache_read: 4,
            cache_known: true,
        }),
        latest_request_sequence: Some(7),
        latest_final: false,
    };
    assert_eq!(ui_state.nodes[&g1].usage, Some(expected_usage));
    assert!(ui_state.nodes[&g2].usage.is_none());
    assert_eq!(
        ui_state.nodes[&g1].metadata.label,
        "g1 · depth 1 · inspect hydration"
    );
    assert_eq!(
        ui_state.nodes[&g1].metadata.fields[1],
        ("identity".to_string(), "frontend-dev".to_string())
    );
    assert_eq!(ui_state.nodes[&g2].status, ActivityStatus::Failed);
    assert_eq!(ui_state.nodes[&g2].preview, "child failed");
    assert!(ui_state.nodes[&g1].metadata.detail.is_none());
    assert!(
        !ui_state
            .tick_subagent_elapsed(std::time::Instant::now() + std::time::Duration::from_secs(60))
    );
    for child in [&g1, &g2] {
        assert!(ui_state.nodes[child].subagent_display.started.is_none());
    }

    let card = &crate::tui::transcript_cards::project_cards(&ui_state)[0];
    assert_eq!(
        card.role,
        crate::tui::transcript_cards::TranscriptCardRole::SubagentBatch
    );
    assert_eq!(card.children.len(), 2);
    assert_eq!(card.children[0].task_id, "g1");
    assert_eq!(
        card.children[0].status,
        crate::tui::transcript_cards::TranscriptCardStatus::Success
    );
    assert_eq!(card.children[1].task_id, "g2");
    assert_eq!(
        card.children[1].status,
        crate::tui::transcript_cards::TranscriptCardStatus::Failed
    );
    let summary = card.subagent_card.as_ref().expect("subagent card summary");
    assert_eq!(
        (summary.total, summary.done, summary.failed, summary.running),
        (2, 1, 1, 0)
    );
    assert!(!card.children[0].label.contains("private child context"));
    let expected_totals = crate::output::NormalizedUsageSnapshot {
        cache_known: false,
        ..expected_usage.whole_run
    };
    assert_eq!(ui_state.session_usage_totals(), expected_totals);
    let mut journaled_events = events.clone();
    journaled_events.push(event(
        "session_usage",
        serde_json::json!({
            "id": "session-usage/run/activity/call_subagents/g1",
            "usage": expected_usage.whole_run,
            "request_sequence": 7,
            "final_usage": false,
        }),
    ));
    let mut restored = state::MissionControlState::default();
    hydrate_session_history(
        &mut restored,
        &journaled_events,
        &InjectedContentSettings::default(),
    );
    assert_eq!(restored.session_usage_totals(), expected_totals);
}

#[test]
fn hydrate_session_history_falls_back_to_parent_status_for_malformed_subagent_output() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = "malformed-subagent-history";
    let event = |event_type, payload| {
        crate::sessions::SessionEvent::new(
            event_type,
            session_id.to_string(),
            temp.path().to_path_buf(),
            payload,
        )
    };
    let events = vec![
        event(
            "tool_call",
            serde_json::json!({
                "id": "call_subagents",
                "name": tool_name::SUBAGENTS,
                "arguments": {
                    "tasks": [{"intent": "recover child status"}],
                    "concurrency": 1
                }
            }),
        ),
        event(
            "tool_result",
            serde_json::json!({
                "call_id": "call_subagents",
                "result": {
                    "tool_name": tool_name::SUBAGENTS,
                    "success": true,
                    "content": "not structured subagent output",
                    "metadata": {}
                }
            }),
        ),
    ];
    let mut ui_state = state::MissionControlState::default();

    hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

    let child = ActivityId::new("call_subagents/g1");
    assert_eq!(ui_state.nodes[&child].status, ActivityStatus::Success);
    assert!(ui_state.nodes[&child].preview.is_empty());
    let card = &crate::tui::transcript_cards::project_cards(&ui_state)[0];
    assert_eq!(card.children.len(), 1);
    assert_eq!(
        card.children[0].status,
        crate::tui::transcript_cards::TranscriptCardStatus::Success
    );
}

#[test]
fn hydrate_session_history_finishes_subagent_children_on_terminal_turn_status() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = "interrupted-subagent-history";
    let event = |event_type, payload| {
        crate::sessions::SessionEvent::new(
            event_type,
            session_id.to_string(),
            temp.path().to_path_buf(),
            payload,
        )
    };

    for (turn_status, expected_status) in [
        ("cancelled", ActivityStatus::Canceled),
        ("failed", ActivityStatus::Failed),
    ] {
        let events = vec![
            event(
                "tool_call",
                serde_json::json!({
                    "id": "call_subagents",
                    "name": tool_name::SUBAGENTS,
                    "arguments": {
                        "tasks": [{"intent": "first child"}, {"intent": "second child"}],
                        "concurrency": 2
                    }
                }),
            ),
            event("turn_status", serde_json::json!({"status": turn_status})),
        ];
        let mut ui_state = state::MissionControlState::default();
        hydrate_session_history(
            &mut ui_state,
            &events[..1],
            &InjectedContentSettings::default(),
        );
        assert!(
            !ui_state.tick_subagent_elapsed(
                std::time::Instant::now() + std::time::Duration::from_secs(60)
            )
        );
        for task_id in ["g1", "g2"] {
            let child = ActivityId::new(format!("call_subagents/{task_id}"));
            assert!(ui_state.nodes[&child].subagent_display.started.is_none());
        }

        hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

        let parent = ActivityId::new("call_subagents");
        assert_eq!(ui_state.nodes[&parent].status, expected_status);
        for task_id in ["g1", "g2"] {
            let child = ActivityId::new(format!("call_subagents/{task_id}"));
            assert_eq!(ui_state.nodes[&child].status, expected_status);
        }
    }
}

#[test]
fn hydrate_session_history_restores_subagents_from_result_without_usable_call() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = "result-only-subagent-history";
    let event = |event_type, payload| {
        crate::sessions::SessionEvent::new(
            event_type,
            session_id.to_string(),
            temp.path().to_path_buf(),
            payload,
        )
    };
    let output = serde_json::json!({
        "summary": {"total": 2, "completed": 1, "failed": 1},
        "results": [
            {
                "id": "g1",
                "status": "completed",
                "intent": "recover child",
                "agent": "reviewer",
                "identity": "frontend-dev",
                "cwd": "/private/child",
                "session_id": "child-session",
                "session_path": "/private/child/session.json",
                "changed_files": ["/private/child/file"],
                "output": "child completed",
                "output_truncated": false,
                "error": null
            },
            {
                "id": "g2",
                "status": "failed",
                "intent": "recover failed child",
                "agent": null,
                "identity": null,
                "cwd": "/private/child-2",
                "session_id": null,
                "session_path": "/private/child-2/session.json",
                "changed_files": ["/private/child-2/file"],
                "output": "",
                "output_truncated": false,
                "error": "child failed"
            }
        ]
    });
    let output_content = serde_json::to_string(&output).unwrap();

    for preceding_call in [
        Some(serde_json::json!({
            "id": "call_subagents",
            "name": tool_name::SUBAGENTS,
            "arguments": {"tasks": "malformed"}
        })),
        None,
    ] {
        let mut events = Vec::new();
        if let Some(preceding_call) = preceding_call {
            events.push(event("tool_call", preceding_call));
        }
        events.push(event(
            "tool_result",
            serde_json::json!({
                "call_id": "call_subagents",
                "result": {
                    "tool_name": tool_name::SUBAGENTS,
                    "success": false,
                    "content": output_content.clone(),
                    "metadata": {}
                }
            }),
        ));
        let mut ui_state = state::MissionControlState::default();

        hydrate_session_history(&mut ui_state, &events, &InjectedContentSettings::default());

        let parent = ActivityId::new("call_subagents");
        let g1 = ActivityId::new("call_subagents/g1");
        let g2 = ActivityId::new("call_subagents/g2");
        assert_eq!(ui_state.nodes[&parent].kind, ActivityKind::Tool);
        assert_eq!(
            ui_state.children.get(&parent),
            Some(&vec![g1.clone(), g2.clone()])
        );
        assert_eq!(ui_state.nodes[&g1].parent_id, Some(parent.clone()));
        assert_eq!(ui_state.nodes[&g1].status, ActivityStatus::Success);
        assert_eq!(ui_state.nodes[&g1].preview, "child completed");
        assert_eq!(ui_state.nodes[&g2].status, ActivityStatus::Failed);
        assert_eq!(ui_state.nodes[&g2].preview, "child failed");
        assert_eq!(
            ui_state.nodes[&g1].metadata.label,
            "g1 · depth 1 · recover child"
        );
        assert_eq!(
            ui_state.nodes[&g1].metadata.fields,
            vec![
                ("depth".to_string(), "1".to_string()),
                ("identity".to_string(), "frontend-dev".to_string()),
                ("agent".to_string(), "reviewer".to_string()),
            ]
        );

        let link = ui_state
            .transcript
            .activity_links()
            .values()
            .next()
            .expect("result transcript link");
        assert_eq!(link.activity_id, parent);
        assert_eq!(link.tool_name, tool_name::SUBAGENTS);
        let card = &crate::tui::transcript_cards::project_cards(&ui_state)[0];
        assert_eq!(
            card.role,
            crate::tui::transcript_cards::TranscriptCardRole::SubagentBatch
        );
        assert_eq!(card.children.len(), 2);
        assert_eq!(
            card.children
                .iter()
                .map(|child| child.status)
                .collect::<Vec<_>>(),
            vec![
                crate::tui::transcript_cards::TranscriptCardStatus::Success,
                crate::tui::transcript_cards::TranscriptCardStatus::Failed,
            ]
        );
        assert!(card.children.iter().all(|child| {
            !child.label.contains("/private") && !child.body.contains("/private")
        }));
        assert!(
            !ui_state
                .transcript
                .iter()
                .any(|line| line.contains("/private"))
        );
    }
}

#[test]
fn hydrate_history_uses_event_timestamps_for_rows_and_pending_chunks() {
    let temp = tempfile::TempDir::new().unwrap();
    let session_id = "timestamp-history";
    let event = |event_type: &str, payload: serde_json::Value, second: u32| {
        let mut event = crate::sessions::SessionEvent::new(
            event_type,
            session_id.to_string(),
            temp.path().to_path_buf(),
            payload,
        );
        event.timestamp =
            chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2024, 1, 2, 3, 4, second).unwrap();
        event
    };
    let events = vec![
        event("user_input", serde_json::json!({"text":"prompt"}), 1),
        event("assistant_chunk", serde_json::json!({"text":"answer"}), 2),
        event(
            "diagnostic",
            serde_json::json!({"level":"info","message":"boundary"}),
            3,
        ),
    ];
    let mut state = state::MissionControlState::default();

    hydrate_session_history(&mut state, &events, &InjectedContentSettings::default());

    assert_eq!(
        state.transcript,
        vec![
            "you: prompt".to_string(),
            "assistant: answer".to_string(),
            "info: boundary".to_string(),
        ]
    );
    assert_eq!(
        state.transcript_timestamp(0),
        Some(events[0].timestamp.with_timezone(&chrono::Local))
    );
    assert_eq!(
        state.transcript_timestamp(1),
        Some(events[1].timestamp.with_timezone(&chrono::Local))
    );
    assert_eq!(
        state.transcript_timestamp(2),
        Some(events[2].timestamp.with_timezone(&chrono::Local))
    );
}
