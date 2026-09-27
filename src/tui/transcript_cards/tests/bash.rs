use super::*;
use crate::rendering::DisplayRole;

#[test]
fn projects_bash_command_as_bash_card_not_user_turn() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::BashCommand {
        command: "printf hi".into(),
    });

    let cards = project_cards(&state);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].role, TranscriptCardRole::Bash);
    assert_eq!(cards[0].title, "Bash");
    assert_eq!(cards[0].body, "printf hi");
}

#[test]
fn bash_mode_tool_card_uses_full_activity_preview_inline() {
    let mut state = MissionControlState::default();
    let id = ActivityId::new("bash_mode_1");
    state.apply_output_event(&OutputEvent::BashCommand {
        command: "printf 'one\\ntwo\\nthree\\nfour\\nfive\\n'".into(),
    });
    state
        .transcript
        .push_back("tool: ✓ bash • exit 0".to_string());
    state.transcript.link_activity(
        1,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: "bash".to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: None,
        kind: ActivityKind::Tool,
        status: ActivityStatus::Success,
        metadata: ActivityMetadata::new("bash"),
    });
    state.apply_activity_event(ActivityEvent::Delta {
        id,
        preview:
            "STATUS: success\nCOMMAND: printf\nEXIT_CODE: 0\nOUTPUT:\none\ntwo\nthree\nfour\nfive\n"
                .to_string(),
    });

    let cards = project_cards(&state);
    assert_eq!(cards.len(), 2);
    assert_eq!(cards[0].role, TranscriptCardRole::Bash);
    assert_eq!(cards[1].role, TranscriptCardRole::Tool);
    assert_eq!(cards[1].title, BASH_MODE_RESPONSE_TITLE);
    assert!(cards[1].body.contains("OUTPUT:"), "{}", cards[1].body);
    assert!(cards[1].body.contains("five"), "{}", cards[1].body);
    assert!(cards[1].body.lines().count() > TOOL_PREVIEW_LINES);

    let visual = state.transcript_visual_text();
    assert!(visual.contains("Bash\n  printf"), "{visual}");
    assert!(
        visual.contains("✓ Tool • Bash Mode Response\n  STATUS: success"),
        "{visual}"
    );
    assert!(visual.contains("OUTPUT:\n  one"), "{visual}");
    assert!(visual.contains("five"), "{visual}");
}

#[test]
fn bash_mode_response_cache_rebuilds_after_command_rollover() {
    let mut state = MissionControlState::default();
    let id = ActivityId::new("bash-rollover");
    state.apply_output_event(&OutputEvent::BashCommand {
        command: "printf response".into(),
    });
    state
        .transcript
        .push_back("tool: ✓ bash • exit 0".to_string());
    state.transcript.link_activity(
        1,
        TranscriptActivityLink {
            activity_id: id.clone(),
            tool_name: "bash".to_string(),
        },
    );
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id,
        detail: crate::output::ToolActivityDetail {
            tool_name: "bash".into(),
            label: "bash".into(),
            params: serde_json::json!({"command":"printf response"}),
            metadata: serde_json::json!({
                "exit_code": 0,
                "stdout": "one\ntwo\n",
                "stderr": ""
            }),
            status: ActivityStatus::Success,
            output: "stdout:\none\ntwo\nstderr:\n".into(),
            applied_diff: None,
        },
    });
    state
        .transcript
        .extend((0..498).map(|index| format!("session: filler {index}")));
    assert_eq!(state.transcript.len(), 500);
    state.invalidate_transcript_cache();

    let warmed = project_cards(&state);
    assert_eq!(warmed[1].title, BASH_MODE_RESPONSE_TITLE);
    let _ = state.cached_transcript_lines(80);

    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "after rollover".into(),
    });
    assert_eq!(state.transcript.index_base(), 1);
    assert_eq!(
        state.transcript.front().map(String::as_str),
        Some("tool: ✓ bash • exit 0")
    );

    let cached_cards = project_cards(&state);
    assert_eq!(cached_cards[0].role, TranscriptCardRole::Bash);
    assert_eq!(cached_cards[0].title, "Bash • exit 0");
    let cached_lines = state
        .cached_transcript_lines(80)
        .into_iter()
        .map(|line| line_text(&line))
        .collect::<Vec<_>>();

    state.invalidate_transcript_cache();
    let rebuilt_cards = project_cards(&state);
    let rebuilt_lines = state
        .cached_transcript_lines(80)
        .into_iter()
        .map(|line| line_text(&line))
        .collect::<Vec<_>>();

    assert_eq!(cached_cards, rebuilt_cards);
    assert_eq!(cached_lines, rebuilt_lines);
}

#[test]
fn normal_bash_tool_card_uses_structured_command_and_result_summary() {
    let state = bash_card_state(
        "call_bash",
        "bash",
        ActivityStatus::Success,
        serde_json::json!({"command":"printf hi", "intent":"Check greeting output"}),
        serde_json::json!({
            "exit_code":0,
            "timed_out":false,
            "stdout":"one\ntwo\nthree\nfour\nfive\n",
            "stderr":""
        }),
        "stdout:\none\ntwo\nthree\nfour\nfive\nstderr:\n",
    );

    let cards = project_cards(&state);
    assert_eq!(cards[0].role, TranscriptCardRole::Bash);
    assert_eq!(cards[0].title, "Bash • exit 0");
    assert_eq!(cards[0].body, "Check greeting output\nprintf hi\n5 lines");
    assert_eq!(cards[0].body_lines[0].plain_text(), "printf hi");
    assert!(
        cards[0].body_lines[0]
            .spans
            .iter()
            .any(|span| !matches!(span.role, DisplayRole::Plain | DisplayRole::FallbackCode))
    );

    let visual = state.transcript_visual_text();
    assert!(visual.contains("✓ Bash • exit 0"), "{visual}");
    assert!(visual.contains("Check greeting output"), "{visual}");
    let rendered = visual_lines(&state, 48)
        .iter()
        .map(|line| rendered_line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        rendered.contains("│ Intent: Check greeting output"),
        "{rendered}"
    );
    assert!(rendered.contains("╰"), "{rendered}");
    assert!(visual.contains("  printf hi\n  5 lines"), "{visual}");
    assert!(!visual.contains("STATUS:"), "{visual}");
    assert!(!visual.contains("COMMAND:"), "{visual}");
    assert!(!visual.contains("OUTPUT:"), "{visual}");
    assert!(!visual.contains("one"), "{visual}");
}

#[test]
fn bash_card_projects_running_failure_timeout_cancel_and_alias() {
    let running = bash_card_state(
        "bash-running",
        "shell",
        ActivityStatus::Running,
        serde_json::json!({"cmd":"cargo check", "intent":"Check compilation"}),
        serde_json::json!({}),
        "",
    );
    let card = &project_cards(&running)[0];
    assert_eq!(card.title, "Bash");
    assert_eq!(card.body, "Check compilation\ncargo check");

    let failed = bash_card_state(
        "bash-failed",
        "bash",
        ActivityStatus::Failed,
        serde_json::json!({"command":"cargo test", "intent":"Run the test suite"}),
        serde_json::json!({"exit_code":101,"timed_out":false,"stdout":"","stderr":"test parser failed\nmore"}),
        "stdout:\n\nstderr:\ntest parser failed\nmore",
    );
    let card = &project_cards(&failed)[0];
    assert_eq!(card.title, "Bash • exit 101");
    assert_eq!(
        card.body,
        "Run the test suite\ncargo test\ntest parser failed"
    );

    let timed_out = bash_card_state(
        "bash-timeout",
        "bash",
        ActivityStatus::Failed,
        serde_json::json!({"command":"sleep 60", "intent":"Wait for completion", "timeout":9}),
        serde_json::json!({"exit_code":null,"timed_out":true,"stdout":"","stderr":""}),
        "stdout:\n\nstderr:\n",
    );
    let card = &project_cards(&timed_out)[0];
    assert_eq!(card.title, "Bash • timed out");
    assert_eq!(
        card.body,
        "Wait for completion\nsleep 60\ntimed out after 9s"
    );

    let canceled = bash_card_state(
        "bash-canceled",
        "bash",
        ActivityStatus::Canceled,
        serde_json::json!({"command":"sleep 60", "intent":"Wait for completion"}),
        serde_json::json!({}),
        "prompt canceled",
    );
    let card = &project_cards(&canceled)[0];
    assert_eq!(card.title, "Bash • canceled");
    assert_eq!(card.body, "Wait for completion\nsleep 60\ncanceled");

    let runtime_canceled = bash_card_state(
        "bash-runtime-canceled",
        "bash",
        ActivityStatus::Failed,
        serde_json::json!({"command":"sleep 60"}),
        serde_json::json!({}),
        "prompt canceled",
    );
    let card = &project_cards(&runtime_canceled)[0];
    assert_eq!(card.status, TranscriptCardStatus::Canceled);
    assert_eq!(card.title, "Bash • canceled");
    assert_eq!(card.body, "sleep 60\ncanceled");
}

#[test]
fn bash_card_handles_metadata_free_failure_truncation_and_cleanup_warning() {
    let failed = bash_card_state(
        "bash-preflight",
        "bash",
        ActivityStatus::Failed,
        serde_json::json!({"command":"cat ../outside"}),
        serde_json::json!({}),
        "cwd-scope preflight rejected parent traversal",
    );
    assert_eq!(
        project_cards(&failed)[0].body,
        "cat ../outside\ncwd-scope preflight rejected parent traversal"
    );

    let truncated = bash_card_state(
        "bash-truncated",
        "bash",
        ActivityStatus::Failed,
        serde_json::json!({"command":"yes"}),
        serde_json::json!({"exit_code":0,"stdout_truncated":true,"stderr_truncated":false,"stdout":"many","stderr":""}),
        "stdout:\nmany\nstderr:\n\n[output truncated]",
    );
    assert_eq!(project_cards(&truncated)[0].body, "yes\noutput truncated");

    let cleanup = bash_card_state(
        "bash-cleanup",
        "bash",
        ActivityStatus::Failed,
        serde_json::json!({"command":"sleep 1"}),
        serde_json::json!({"cleanup_warning":"process cleanup incomplete"}),
        "stdout:\n\nstderr:\n\n[process cleanup incomplete]",
    );
    assert_eq!(
        project_cards(&cleanup)[0].body,
        "sleep 1\nprocess cleanup incomplete"
    );
}

#[test]
fn bash_card_shows_compact_jev_decisions() {
    let state = bash_card_state(
        "bash-jev",
        "bash",
        ActivityStatus::Success,
        serde_json::json!({"command":"rm -rf target"}),
        serde_json::json!({
            "exit_code": 0,
            "humanize_protection": {
                "content_probability": 0.87,
                "humanized_probability": 0.91,
                "decision": "allowed"
            },
            "bash_protection": {
                "score": 1.92,
                "confidence": 0.94,
                "decision": "allowed by user"
            },
            "bash_file_tracking": {"status": "completed", "source": "jev"},
            "inferred_file_activity": [
                {"path": "src/a.rs", "operation": "read", "confidence": 0.97},
                {"path": "src/b.rs", "operation": "edit", "confidence": 0.94}
            ]
        }),
        "",
    );

    assert_eq!(
        project_cards(&state)[0].metadata,
        [
            "Jev: prose 87% · humanized 91% · allowed",
            "Jev: risk 1.92/2 · confidence 94% · allowed by user",
            "Jev: file tracking · 2 files inferred · R 1 / W 0 / E 1 · min confidence 94%",
        ]
    );
}

#[test]
fn bash_card_shows_file_tracking_empty_skipped_failed_and_local_outcomes() {
    for (tracking, activity, expected) in [
        (
            serde_json::json!({"status": "completed", "source": "jev"}),
            serde_json::json!([]),
            "no files inferred",
        ),
        (
            serde_json::json!({"status": "busy"}),
            serde_json::json!([]),
            "skipped (worker busy)",
        ),
        (
            serde_json::json!({"status": "error"}),
            serde_json::json!([]),
            "assessment failed",
        ),
        (
            serde_json::json!({"status": "timed_out"}),
            serde_json::json!([]),
            "timed out",
        ),
        (
            serde_json::json!({"status": "completed", "source": "shell"}),
            serde_json::json!([{"path":"src/a.rs", "operation":"read", "source":"shell"}]),
            "1 file inferred · R 1 / W 0 / E 0 · local",
        ),
    ] {
        let state = bash_card_state(
            "tracking",
            "bash",
            ActivityStatus::Success,
            serde_json::json!({"command": "cat src/a.rs"}),
            serde_json::json!({"bash_file_tracking": tracking, "inferred_file_activity": activity}),
            "",
        );
        let row = format!("Jev: file tracking · {expected}");
        assert_eq!(
            project_cards(&state)[0].metadata,
            std::slice::from_ref(&row)
        );
        assert!(
            visual_lines(&state, 160)
                .iter()
                .any(|line| line.copy_text == row)
        );
    }
}

#[test]
fn running_bash_card_shows_jev_metadata_update_immediately_in_matching_border() {
    let id = ActivityId::new("bash-jev-running");
    let mut state = linked_tool_state(
        id.as_str(),
        "bash",
        "bash rm",
        ActivityStatus::Running,
        Vec::new(),
        "",
    );
    state.apply_activity_event(ActivityEvent::ToolStartedDetail {
        id: id.clone(),
        detail: crate::output::ToolActivityDetail {
            tool_name: "bash".into(),
            label: "bash rm".into(),
            params: serde_json::json!({"command":"rm -rf target", "intent":"Remove build output"}),
            metadata: serde_json::json!({}),
            status: ActivityStatus::Running,
            output: "".into(),
            applied_diff: None,
        },
    });

    state.apply_activity_event(ActivityEvent::ToolMetadata {
        id,
        metadata: serde_json::json!({
            "bash_protection": {
                "score": 1.92,
                "confidence": 0.94,
                "decision": "approval required"
            }
        }),
    });

    assert_eq!(
        project_cards(&state)[0].metadata,
        ["Jev: risk 1.92/2 · confidence 94% · approval required"]
    );
    let lines = visual_lines(&state, 60);
    let metadata_index = lines
        .iter()
        .position(|line| line.copy_text.starts_with("Jev:"))
        .expect("Jev metadata row");
    let metadata_color = lines[metadata_index]
        .line
        .spans
        .iter()
        .find(|span| span.content.contains("Jev:"))
        .and_then(|span| span.style.fg);
    let border_color = lines.iter().find_map(|line| {
        line.line
            .spans
            .iter()
            .find(|span| span.content.contains('╭'))
            .and_then(|span| span.style.fg)
    });
    assert_eq!(border_color, metadata_color);
    assert!(
        lines[metadata_index + 2]
            .line
            .spans
            .iter()
            .any(|span| span.content.contains('╭'))
    );
    assert!(
        lines
            .iter()
            .any(|line| line.copy_text == "Intent: Remove build output")
    );
}

#[test]
fn bash_card_decodes_fallback_commands_at_ingestion_and_prefers_structured_params() {
    let id = ActivityId::new("typed-bash");
    let mut state = linked_tool_state(
        id.as_str(),
        "bash",
        "bash printf label",
        ActivityStatus::Running,
        Vec::new(),
        "",
    );
    assert_eq!(project_cards(&state)[0].body, "printf label");
    state.apply_activity_event(ActivityEvent::Delta {
        id: id.clone(),
        preview: "COMMAND: printf preview\n".into(),
    });
    let node = state.nodes.get_mut(&id).unwrap();
    node.preview = "COMMAND: should not be decoded during rendering".into();
    node.metadata.label = "bash also not the command".into();
    state.invalidate_transcript_cache();
    assert_eq!(project_cards(&state)[0].body, "printf preview");
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id,
        detail: crate::output::ToolActivityDetail {
            tool_name: "bash".into(),
            label: "bash".into(),
            params: serde_json::json!({"command": " ", "cmd": "printf structured"}),
            metadata: serde_json::json!({"exit_code": 0, "stdout": "done\n"}),
            status: ActivityStatus::Success,
            output: "done\n".into(),
            applied_diff: None,
        },
    });
    assert_eq!(project_cards(&state)[0].body, "printf structured\n1 line");
}

#[test]
fn bash_intent_stays_visible_and_safe_from_start_to_finish_and_when_copied() {
    let mut state = MissionControlState::default();
    let call = crate::providers::ToolCall {
        id: "bash-intent".into(),
        name: "bash".into(),
        arguments: serde_json::json!({
            "command": "printf ok",
            "intent": "  Check 界 greeting output\nwith api_key=sk-secret123456789\u{001b}[31m  "
        }),
    };
    state.apply_output_event(&OutputEvent::ToolStarted {
        call: Box::new(call.clone()),
        label: "bash printf ok".into(),
    });
    let intent = "Check 界 greeting output\\nwith api_key=<redacted>";
    let running = state.transcript_visual_text();
    assert!(running.contains(intent), "{running}");
    assert!(running.contains("printf ok"), "{running}");

    let result = crate::tools::ToolResult {
        tool_name: "bash".into(),
        success: true,
        content: "stdout:\nok\nstderr:\n".into(),
        metadata: serde_json::json!({"exit_code":0,"stdout":"ok","stderr":""}),
        display: Default::default(),
    };
    state.apply_output_event(&OutputEvent::ToolResult {
        changed_paths: Vec::new(),
        summary: Box::new(crate::output::tool_display_summary(&call, &result)),
        call: Box::new(call),
        result: Box::new(result),
    });
    for width in [12, 40, 100] {
        let copied = visual_text_for_width(&state, width);
        assert!(copied.contains(intent), "width {width}: {copied}");
        assert!(copied.contains("printf ok"), "{copied}");
        assert!(copied.contains("1 line"), "{copied}");
        assert!(!copied.contains("sk-secret123456789"), "{copied}");
        assert!(!copied.contains('\u{001b}'), "{copied:?}");
        let lines = visual_lines(&state, width);
        for line in lines {
            let text = line_text(&line.line);
            assert!(UnicodeWidthStr::width(text.as_str()) <= usize::from(width));
            assert!(!text.contains("sk-secret123456789"), "{text}");
            assert!(!text.contains('\u{001b}'), "{text:?}");
        }
    }
}
