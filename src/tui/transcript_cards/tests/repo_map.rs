use super::*;

#[test]
fn repo_map_card_projects_state_stats_and_preview_limit() {
    let running = repo_map_card_state(
        "repo-map-running",
        ActivityStatus::Running,
        serde_json::json!({"path":"src", "query":"needle", "maxTokens":99}),
        serde_json::json!({}),
        "",
    );
    let card = &project_cards(&running)[0];
    assert_eq!(card.role, TranscriptCardRole::RepoMap);
    assert_eq!(card.title, "Repo Map");
    assert_eq!(card.body, "in src\nquery \"needle\"\n99 token budget");
    assert!(card.metadata.is_empty());

    let default_running = repo_map_card_state(
        "repo-map-running-default",
        ActivityStatus::Running,
        serde_json::json!({}),
        serde_json::json!({}),
        "",
    );
    assert_eq!(project_cards(&default_running)[0].body, "in .");

    let success = repo_map_card_state(
        "repo-map-success",
        ActivityStatus::Success,
        serde_json::json!({"path":"param", "query":"params win", "maxTokens":99}),
        serde_json::json!({"path":"metadata", "query":"metadata loses", "max_tokens":123,
            "files_scanned":1, "files_parsed":1, "symbols":1, "references":2,
            "languages":["Rust", "TypeScript", "Go", "Python", "Ruby"]}),
        "one\ntwo\nthree\nfour\nfive",
    );
    let card = &project_cards(&success)[0];
    assert_eq!(card.title, "Repo Map");
    assert!(card.metadata.is_empty());
    assert!(card.body.contains("in metadata"));
    assert!(card.body.contains("query \"params win\""));
    assert!(card.body.contains("123 token budget"));
    assert!(
        card.body
            .contains("1 scanned · 1 parsed · 1 symbol · 2 references"),
        "{}",
        card.body
    );
    assert!(
        card.body
            .contains("languages Rust, TypeScript, Go, Python, Ruby")
    );
    assert!(card.body.contains("four\n… preview limited to 4 lines"));
    assert!(!card.body.contains("five"));
}

#[test]
fn repo_map_card_defaults_and_truncation_reasons() {
    let state = repo_map_card_state(
        "repo-map-default",
        ActivityStatus::Success,
        serde_json::json!({}),
        serde_json::json!({}),
        "",
    );
    assert_eq!(project_cards(&state)[0].body, "in .");
    for (reason, suffix) in [
        ("file_count", ": file count limit"),
        ("output_bytes", ": output limit"),
        ("unknown", ""),
    ] {
        let state = repo_map_card_state(
            "repo-map-truncated",
            ActivityStatus::Success,
            serde_json::json!({}),
            serde_json::json!({"truncated":true,"limit_reason":reason}),
            "",
        );
        assert_eq!(
            project_cards(&state)[0].body,
            format!("in .\n… map incomplete{suffix}")
        );
    }
}

#[test]
fn repo_map_card_failures_cancellation_and_redaction() {
    let failed = repo_map_card_state(
        "repo-map-failed",
        ActivityStatus::Failed,
        serde_json::json!({"path":"param-path", "maxTokens":7}),
        serde_json::json!({"path":"metadata-path"}),
        "authorization: Bearer repo-map-secret\nsecond error",
    );
    let card = &project_cards(&failed)[0];
    assert_eq!(
        card.body,
        "in param-path\n7 token budget\nauthorization: <redacted> <redacted>"
    );
    for (status, output) in [
        (ActivityStatus::Canceled, "partial output"),
        (ActivityStatus::Failed, "prompt canceled"),
    ] {
        let state = repo_map_card_state(
            "repo-map-canceled",
            status,
            serde_json::json!({"path":"cancel-path"}),
            serde_json::json!({}),
            output,
        );
        let card = &project_cards(&state)[0];
        assert_eq!(card.status, TranscriptCardStatus::Canceled);
        assert_eq!(card.title, "Repo Map • canceled");
        assert_eq!(card.body, "in cancel-path\nCanceled before completion");
    }

    let failed_with_cancel_line = repo_map_card_state(
        "repo-map-failed-with-cancel-line",
        ActivityStatus::Failed,
        serde_json::json!({"path":"failed-path"}),
        serde_json::json!({}),
        "repository scan failed\nprompt canceled",
    );
    let card = &project_cards(&failed_with_cancel_line)[0];
    assert_eq!(card.status, TranscriptCardStatus::Failed);
    assert_eq!(card.title, "Repo Map");
    assert_eq!(card.body, "in failed-path\nrepository scan failed");
    let state = repo_map_card_state(
        "repo-map-safe",
        ActivityStatus::Success,
        serde_json::json!({"path":"path=token=repo-map-secret\u{1b}[31m", "query":"authorization: Bearer repo-map-secret\nforged"}),
        serde_json::json!({"languages":["authorization: Bearer repo-map-secret\u{1b}]0;hidden\u{7}"]}),
        "authorization: Bearer repo-map-secret\u{1b}[2J",
    );
    let card = &project_cards(&state)[0];
    assert!(!card.body.contains("repo-map-secret"));
    assert!(!card.body.contains('\u{1b}'));
    for line in card.body.lines() {
        assert!(
            UnicodeWidthStr::width(line) <= PREVIEW_LINE_MAX_DISPLAY_WIDTH,
            "{line:?}"
        );
    }

    let long = "界".repeat(PREVIEW_LINE_MAX_DISPLAY_WIDTH);
    let state = repo_map_card_state(
        "repo-map-long-unicode",
        ActivityStatus::Success,
        serde_json::json!({"path":long, "query":long}),
        serde_json::json!({"languages":[long]}),
        &long,
    );
    assert!(
        project_cards(&state)[0]
            .body
            .lines()
            .all(|line| UnicodeWidthStr::width(line) <= PREVIEW_LINE_MAX_DISPLAY_WIDTH)
    );
}

#[test]
fn repo_map_card_visual_copy_is_bounded_and_dedicated() {
    let state = repo_map_card_state(
        "repo-map-header",
        ActivityStatus::Success,
        serde_json::json!({"path":"src/λ"}),
        serde_json::json!({"languages":["Rust"]}),
        "ok",
    );
    let rendered = state.transcript_visual_text();
    assert!(rendered.starts_with("✓ Repo Map"), "{rendered}");
    assert!(!rendered.contains("Tool:"));
    for width in [1, 2, 3, 12, CARD_LAYOUT_MIN_WIDTH, 80] {
        let lines = visual_lines(&state, width);
        assert!(lines.iter().all(
            |line| UnicodeWidthStr::width(line_text(&line.line).as_str()) == usize::from(width)
        ));
        let copied = visual_text_for_width(&state, width);
        assert!(copied.contains("Repo Map"));
        assert!(copied.contains("src/λ"));
        assert!(copied.contains("ok"));
    }
}
