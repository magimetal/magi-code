use super::*;

#[test]
fn canonical_search_cards_route_and_render_runtime_metadata() {
    let code = search_card_state(
        "code-search",
        "code_search",
        ActivityStatus::Success,
        serde_json::json!({"query":"reqwest timeout"}),
        serde_json::json!({"results":1}),
        "one result\ntwo result",
    );
    let card = &project_cards(&code)[0];
    assert_eq!(card.role, TranscriptCardRole::CodeSearch);
    assert_eq!(card.title, "Code Search • 1 result");
    assert_eq!(card.body, "\"reqwest timeout\"\none result\ntwo result");
    assert!(card.metadata.is_empty());

    let web = search_card_state(
        "web-search",
        "web_search",
        ActivityStatus::Success,
        serde_json::json!({"queries":["rust", "cargo"]}),
        serde_json::json!({"total_results":2,"truncated":true}),
        "title one\ntitle two\ntitle three\ntitle four\ntitle five",
    );
    let card = &project_cards(&web)[0];
    assert_eq!(card.role, TranscriptCardRole::WebSearch);
    assert_eq!(card.title, "Web Search • 2 results returned");
    assert!(card.body.starts_with("\"rust\"\n\"cargo\"\n"));
    assert!(card.body.contains("… preview limited to 4 lines"));
    assert!(card.body.ends_with("… search incomplete"));
    assert!(card.metadata.is_empty());
}

#[test]
fn search_cards_preserve_partial_success_and_failure_variants() {
    let partial = search_card_state(
        "web-partial",
        "web_search",
        ActivityStatus::Success,
        serde_json::json!({"queries":["ok", "failed"]}),
        serde_json::json!({"total_results":1,"rate_limited":true}),
        "# ok\nEXA search failed: rate limited",
    );
    assert_eq!(project_cards(&partial)[0].title, "Web Search • 1 result");
    assert!(
        project_cards(&partial)[0]
            .body
            .ends_with("… some queries rate limited")
    );

    for (metadata, title) in [
        (
            serde_json::json!({"timed_out":true}),
            "Code Search • timed out",
        ),
        (
            serde_json::json!({"rate_limited":true}),
            "Code Search • rate limited",
        ),
        (
            serde_json::json!({"timed_out":true,"rate_limited":true}),
            "Code Search • timed out",
        ),
    ] {
        let state = search_card_state(
            "code-failure",
            "code_search",
            ActivityStatus::Failed,
            serde_json::json!({"query":"secret"}),
            metadata,
            "authorization: Bearer hidden",
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.title, title);
        assert!(!card.body.contains("hidden"));
    }
    for (tool, params, role, title, query_row) in [
        (
            "code_search",
            serde_json::json!({"query":"cancellation query"}),
            TranscriptCardRole::CodeSearch,
            "Code Search • canceled",
            "\"cancellation query\"\ncanceled",
        ),
        (
            "web_search",
            serde_json::json!({"queries":["rust cancellation", "second query"]}),
            TranscriptCardRole::WebSearch,
            "Web Search • canceled",
            "\"rust cancellation\"\n\"second query\"\ncanceled",
        ),
    ] {
        let state = search_card_state(
            &format!("{tool}-canceled"),
            tool,
            ActivityStatus::Canceled,
            params,
            serde_json::json!({}),
            "partial output",
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.role, role);
        assert_eq!(card.status, TranscriptCardStatus::Canceled);
        assert_eq!(card.title, title);
        assert_eq!(card.body, query_row);
    }

    let canceled = search_card_state(
        "code-canceled",
        "code_search",
        ActivityStatus::Failed,
        serde_json::json!({"query":"x"}),
        serde_json::json!({}),
        "prompt canceled",
    );
    assert_eq!(project_cards(&canceled)[0].title, "Code Search • canceled");
    let not_canceled = search_card_state(
        "code-not-canceled",
        "code_search",
        ActivityStatus::Failed,
        serde_json::json!({"query":"x"}),
        serde_json::json!({}),
        "failure\nprompt canceled",
    );
    assert_eq!(
        project_cards(&not_canceled)[0].status,
        TranscriptCardStatus::Failed
    );
}

#[test]
fn search_cards_bound_rows_sanitize_both_roles_and_preserve_partial_markers() {
    let secret = "search-card-secret";
    let long = "界".repeat(PREVIEW_LINE_MAX_DISPLAY_WIDTH);
    for (tool, role, params) in [
        (
            "code_search",
            TranscriptCardRole::CodeSearch,
            serde_json::json!({"query":format!("authorization: Bearer {secret} {long}")}),
        ),
        (
            "web_search",
            TranscriptCardRole::WebSearch,
            serde_json::json!({"queries":[format!("token={secret} {long}"), "second"]}),
        ),
    ] {
        let state = search_card_state(
            tool,
            tool,
            ActivityStatus::Success,
            params,
            serde_json::json!({"results":1,"total_results":1,"timed_out":true,"rate_limited":true}),
            &format!("authorization: Bearer {secret}\u{1b}[31m\n{long}"),
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.role, role);
        assert!(!card.body.contains(secret));
        assert!(!card.body.contains('\u{1b}'));
        assert!(
            card.body
                .lines()
                .all(|line| UnicodeWidthStr::width(line) <= PREVIEW_LINE_MAX_DISPLAY_WIDTH)
        );
        if role == TranscriptCardRole::WebSearch {
            assert!(card.body.ends_with("… some queries timed out"));
        } else {
            assert!(!card.body.contains("some queries timed out"));
        }
        let tiny_params = if role == TranscriptCardRole::WebSearch {
            serde_json::json!({"queries":["safe query"]})
        } else {
            serde_json::json!({"query":"safe query"})
        };
        let tiny = search_card_state(
            &format!("{tool}-tiny"),
            tool,
            ActivityStatus::Success,
            tiny_params,
            serde_json::json!({"results":1,"total_results":1}),
            "safe output",
        );
        for width in [1, 2, 3, 12, CARD_LAYOUT_MIN_WIDTH, 80] {
            let lines = visual_lines(&tiny, width);
            assert!(!lines.is_empty());
            assert!(lines.iter().all(|line| {
                UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
            }));
            let copied = visual_text_for_width(&tiny, width);
            assert!(copied.contains(if role == TranscriptCardRole::WebSearch {
                "Web Search"
            } else {
                "Code Search"
            }));
            assert!(copied.contains("safe query"));
            assert!(copied.contains("safe output"));
            assert!(!copied.contains(secret));
            assert!(!copied.contains("Tool:"));
        }
    }

    let failed = search_card_state(
        "search-error",
        "code_search",
        ActivityStatus::Failed,
        serde_json::json!({"query":"x"}),
        serde_json::json!({}),
        &format!("authorization: Bearer {secret}\u{1b}[2J {long}"),
    );
    let body = &project_cards(&failed)[0].body;
    assert!(!body.contains(secret));
    assert!(!body.contains('\u{1b}'));
    assert!(
        body.lines()
            .all(|line| UnicodeWidthStr::width(line) <= PREVIEW_LINE_MAX_DISPLAY_WIDTH)
    );
}

#[test]
fn search_card_cache_refreshes_running_to_result() {
    let mut state = search_card_state(
        "search-refresh",
        "web_search",
        ActivityStatus::Running,
        serde_json::json!({"queries":["rust"]}),
        serde_json::json!({}),
        "",
    );
    assert_eq!(project_cards(&state)[0].title, "Web Search");
    state.apply_activity_event(ActivityEvent::ToolResultDetail {
        id: ActivityId::new("search-refresh"),
        detail: crate::output::ToolActivityDetail {
            tool_name: "web_search".into(),
            label: "web_search".into(),
            params: serde_json::json!({"queries":["rust"]}),
            metadata: serde_json::json!({"total_results":1}),
            status: ActivityStatus::Success,
            output: "result".into(),
            applied_diff: None,
        },
    });
    assert_eq!(project_cards(&state)[0].title, "Web Search • 1 result");
    assert_eq!(project_cards(&state)[0].body, "\"rust\"\nresult");
}
#[test]
fn search_cards_keep_running_and_missing_count_compact() {
    let running = search_card_state(
        "web-running",
        "web_search",
        ActivityStatus::Running,
        serde_json::json!({"queries":["界"]}),
        serde_json::json!({}),
        "",
    );
    let card = &project_cards(&running)[0];
    assert_eq!(card.title, "Web Search");
    assert_eq!(card.body, "\"界\"");
    let missing = search_card_state(
        "code-missing-count",
        "code_search",
        ActivityStatus::Success,
        serde_json::json!({"query":"x"}),
        serde_json::json!({}),
        "safe",
    );
    assert_eq!(project_cards(&missing)[0].title, "Code Search");
    assert!(project_cards(&missing)[0].metadata.is_empty());
}

#[test]
fn noncanonical_search_names_remain_generic() {
    for name in ["web-search", "code-search"] {
        let state = linked_tool_state(
            name,
            name,
            name,
            ActivityStatus::Running,
            Vec::new(),
            "pending",
        );
        assert_eq!(project_cards(&state)[0].role, TranscriptCardRole::Tool);
    }
}
