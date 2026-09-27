use super::*;

#[test]
fn generic_tool_card_keeps_existing_preview_behavior() {
    let state = linked_tool_state(
        "call_dynamic",
        "dynamic_tool",
        "dynamic_tool inspect",
        ActivityStatus::Success,
        vec![("path".to_string(), "src/lib.rs".to_string())],
        "STATUS: success\nPATH: src/lib.rs\nOUTPUT:\ncontents",
    );

    let cards = project_cards(&state);
    assert_eq!(cards[0].role, TranscriptCardRole::Tool);
    assert_eq!(cards[0].title, "dynamic_tool");
    assert!(cards[0].body.contains("STATUS: success"));
    assert!(cards[0].body.contains("PATH: src/lib.rs"));

    let visual = state.transcript_visual_text();
    assert!(
        visual.contains("✓ Tool • dynamic_tool\n  STATUS: success"),
        "{visual}"
    );
    assert!(visual.contains("PATH: src/lib.rs"), "{visual}");
}

#[test]
fn typed_tool_summary_controls_card_even_when_body_looks_like_another_tool() {
    use crate::tui::transcript::{TranscriptEntry, TranscriptToolData, TranscriptToolIdentity};
    let mut state = MissionControlState::default();
    state.transcript.push_back(TranscriptEntry::tool(
        "✗ subagents • misleading display text".to_string(),
        TranscriptToolData {
            identity: TranscriptToolIdentity::Summary(crate::output::ToolDisplaySummary {
                tool_name: "dynamic_tool".to_string(),
                status: crate::output::ToolStatus::Success,
                unicode_mark: "✓",
                ascii_mark: "+",
                label: "inspect".to_string(),
                metadata: Vec::new(),
            }),
            children: Vec::new(),
        },
    ));
    let cards = project_cards(&state);
    assert_eq!(cards[0].role, TranscriptCardRole::Tool);
    assert_eq!(cards[0].title, "dynamic_tool");
    assert_eq!(cards[0].status, TranscriptCardStatus::Success);
    assert!(cards[0].body.contains("misleading display text"));
}

#[test]
fn bash_tool_card_header_and_body_use_dedicated_projection() {
    let state = bash_card_state(
        "call_bash_header",
        "bash",
        ActivityStatus::Success,
        serde_json::json!({"command":"cargo check", "intent":"Check compilation"}),
        serde_json::json!({"exit_code":0,"timed_out":false,"stdout":"ok","stderr":""}),
        "stdout:\nok\nstderr:\n",
    );

    let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
    let wide_header = line_text(&wide_lines[0].line);
    assert!(wide_header.starts_with(" ✓ Bash • exit 0"), "{wide_header}");
    assert!(!wide_header.contains("cargo check"), "{wide_header}");

    let visual = state.transcript_visual_text();
    assert_eq!(
        visual,
        "✓ Bash • exit 0\nIntent: Check compilation\n  cargo check\n  1 line"
    );
}

#[test]
fn subagents_card_header_uses_dispatch_name_without_task_metadata() {
    let state = linked_tool_state(
        "call_parallel",
        "subagents",
        "subagents • 2 tasks",
        ActivityStatus::Running,
        vec![("tasks".to_string(), "2".to_string())],
        "STATUS: running\nTASK_COUNT: 2\nTASK_IDS: g1, g2\nsummary: total=2 completed=0 failed=0",
    );

    let cards = project_cards(&state);
    assert_eq!(cards[0].role, TranscriptCardRole::SubagentBatch);
    // Subagent card panel carries aggregate progress, not raw tool-output metadata.
    assert!(cards[0].metadata.is_empty());
    let subagent_card = cards[0]
        .subagent_card
        .as_ref()
        .expect("subagent batch carries subagent card summary");
    assert_eq!(subagent_card.total, 2);
    assert_eq!(subagent_card.done, 0);
    assert_eq!(subagent_card.failed, 0);

    let wide_lines = visual_lines(&state, CARD_LAYOUT_MIN_WIDTH);
    let wide_header = line_text(&wide_lines[0].line);
    assert!(wide_header.contains("Subagents"), "{wide_header}");
    assert!(wide_header.contains("0/2 settled"), "{wide_header}");
    // Raw tool-output noise stays out of the card.
    assert!(!wide_header.contains("TASK_COUNT"), "{wide_header}");
    assert!(!wide_header.contains("Tool:"), "{wide_header}");

    let rendered = wide_lines
        .iter()
        .map(|line| line_text(&line.line))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!rendered.contains("[view-activity]"), "{rendered}");
    assert!(!rendered.contains("TASK_COUNT"), "{rendered}");
    assert!(!rendered.contains("TASK_IDS"), "{rendered}");
}

#[test]
fn tool_and_subagent_cards_have_no_activity_affordance() {
    let mut state = MissionControlState::default();
    state
        .transcript
        .push_back("tool: ✓ read • done".to_string());
    state
        .transcript
        .push_back("tool: ⟳ subagents • running".to_string());
    state.transcript.link_activity(
        0,
        TranscriptActivityLink {
            activity_id: ActivityId::new("call_read"),
            tool_name: "read".to_string(),
        },
    );
    state.transcript.link_activity(
        1,
        TranscriptActivityLink {
            activity_id: ActivityId::new("call_parallel"),
            tool_name: "subagents".to_string(),
        },
    );
    state.invalidate_transcript_cache();

    for width in [20, CARD_LAYOUT_MIN_WIDTH, 80] {
        let rendered = visual_lines(&state, width)
            .iter()
            .map(|line| line_text(&line.line))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !rendered.contains("[view-activity]"),
            "width {width}: {rendered}"
        );
        assert!(
            !rendered.contains("[activity]"),
            "width {width}: {rendered}"
        );
    }
}

#[test]
fn visual_text_excludes_card_decoration_and_keeps_labels() {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "hello".into(),
    });
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "**world**".into(),
    });

    let text = visual_text(&state);
    assert!(text.contains("User: hello"));
    assert!(text.contains("Agent\n  world"));
    for border in ['┌', '┐', '└', '┘', '│', '─'] {
        assert!(!text.contains(border), "copy text leaked {border}: {text}");
    }
}

#[test]
fn relevant_cards_show_muted_token_estimates_at_bottom_right() {
    let mut conversation = MissionControlState::default();
    conversation.apply_output_event(&OutputEvent::UserPrompt {
        text: "measure this prompt".into(),
    });
    conversation.apply_output_event(&OutputEvent::AssistantComplete {
        text: "measured response".into(),
    });
    let states = [
        conversation,
        hash_edit_card_state(
            "token-hash-edit",
            ActivityStatus::Success,
            "[src/lib.rs#AAAA]\nSWAP 1:\n+updated",
            serde_json::json!({"added":1,"removed":1}),
            "updated src/lib.rs",
            None,
        ),
        write_card_state(
            "token-write",
            ActivityStatus::Success,
            serde_json::json!({"path":"out.txt","content":"written content"}),
            serde_json::json!({"path":"out.txt","bytes":15}),
            "wrote out.txt",
        ),
        bash_card_state(
            "token-bash",
            "bash",
            ActivityStatus::Success,
            serde_json::json!({"command":"printf hello"}),
            serde_json::json!({"exit_code":0}),
            "hello",
        ),
        grep_card_state(
            "token-grep",
            "grep",
            ActivityStatus::Success,
            serde_json::json!({"patterns":["needle"],"path":"src"}),
            serde_json::json!({"matches_returned":1}),
            "src/lib.rs:1:needle",
        ),
        list_files_card_state(
            "token-list-files",
            ActivityStatus::Success,
            serde_json::json!({"path":"src"}),
            serde_json::json!({"entries":2}),
            "lib.rs\nmain.rs",
        ),
    ];

    for state in states {
        let lines = visual_lines(&state, 80);
        let footers = lines
            .iter()
            .filter(|line| line_text(&line.line).contains('≈'))
            .collect::<Vec<_>>();
        assert!(!footers.is_empty(), "{}", state.transcript_visual_text());
        for footer in footers {
            let rendered = line_text(&footer.line);
            assert_eq!(UnicodeWidthStr::width(rendered.as_str()), 80);
            assert!(rendered.ends_with(' '), "{rendered:?}");
            assert!(!footer.copyable);
            let estimate = footer
                .line
                .spans
                .iter()
                .find(|span| span.content.contains('≈'))
                .expect("token estimate span");
            assert_eq!(estimate.style.fg, Some(state.theme.text_muted()));
            assert!(
                estimate
                    .style
                    .add_modifier
                    .contains(ratatui::style::Modifier::DIM)
            );
        }
    }

    let narrow = visual_lines(&states_for_narrow_token_footer(), 5);
    assert!(
        !narrow
            .iter()
            .any(|line| line_text(&line.line).contains('≈'))
    );
}

fn states_for_narrow_token_footer() -> MissionControlState {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "response".into(),
    });
    state
}

#[test]
fn tui_perf_projected_card_counter_only_updates_when_enabled() {
    let mut disabled = MissionControlState::default();
    disabled.transcript.push_back("assistant: off".to_string());
    let _ = project_cards(&disabled);
    assert_eq!(disabled.perf.latest_snapshot(), None);

    let mut enabled = MissionControlState {
        perf: crate::tui::perf::TuiPerfCounters::with_enabled(true),
        ..Default::default()
    };
    enabled.transcript.push_back("assistant: on".to_string());
    enabled.perf.reset_projected_cards();
    let _ = project_cards(&enabled);
    enabled.perf.record_draw_us(1);

    let snapshot = enabled.perf.latest_snapshot().unwrap();
    assert_eq!(snapshot.projected_cards, 1);
}
