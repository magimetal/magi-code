use super::*;
use crate::rendering::DisplayRole;

fn assert_colored_body_preserves_copy(state: &MissionControlState) {
    let cards = project_cards(state);
    let card = &cards[0];
    assert_eq!(plain_projection(&card.body_lines), card.body);
    let rendered = visual_lines(state, 120);
    for semantic in card
        .body_lines
        .iter()
        .flat_map(|line| &line.spans)
        .filter(|span| span.role != DisplayRole::Plain && !span.text.is_empty())
    {
        assert!(
            rendered
                .iter()
                .flat_map(|line| &line.line.spans)
                .any(|span| {
                    span.content.contains(&semantic.text)
                        && span.style.fg == state.theme.display_role(semantic.role).fg
                }),
            "missing rendered color for {semantic:?}"
        );
    }
    for width in [1, 2, 24, CARD_LAYOUT_MIN_WIDTH, 120] {
        let copied = visual_text_for_width(state, width);
        let expected = card
            .body
            .lines()
            .map(|line| format!("  {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            copied.contains(&expected),
            "width {width}: {copied:?} missing {expected:?}"
        );
    }
}

#[test]
fn tool_coloring_read_write_keep_compact_unicode_paths_counts_and_errors() {
    let read = read_card_state(
        "colored-read",
        ActivityStatus::Success,
        serde_json::json!({"paths":["src/界e\u{0301}.rs"]}),
        serde_json::json!({"hashline_seen_lines":[1,2]}),
        "hidden source",
    );
    let card = &project_cards(&read)[0];
    assert_eq!(card.body_lines[0].spans[0].role, DisplayRole::InlineCode);
    assert!(
        card.body_lines[0]
            .spans
            .iter()
            .any(|span| span.role == DisplayRole::Number && span.text == "2")
    );
    assert!(!card.body.contains("hidden source"));
    assert_colored_body_preserves_copy(&read);

    let multi = read_card_state(
        "colored-multi",
        ActivityStatus::Success,
        serde_json::json!({"paths":["a.rs", "界.rs"]}),
        serde_json::json!({"files":2,"succeeded":1,"failed":1,"results":[{"success":true},{"success":false,"error":"+not a diff"}]}),
        "",
    );
    let card = &project_cards(&multi)[0];
    assert_eq!(card.body_lines[0].spans[0].role, DisplayRole::ListMarker);
    assert_eq!(card.body_lines[1].spans[1].role, DisplayRole::InlineCode);
    assert_eq!(card.body_lines[2].spans[0].role, DisplayRole::Plain);
    assert_colored_body_preserves_copy(&multi);

    for status in [
        ActivityStatus::Success,
        ActivityStatus::Failed,
        ActivityStatus::Canceled,
    ] {
        let write = write_card_state(
            "colored-write",
            status,
            serde_json::json!({"path":"src/界.rs", "content":"hidden source"}),
            serde_json::json!({"bytes":12}),
            "+permission denied\u{1b}[31m",
        );
        let card = &project_cards(&write)[0];
        assert_eq!(card.body_lines[0].spans[0].role, DisplayRole::InlineCode);
        if status != ActivityStatus::Success {
            assert_eq!(card.body_lines[1].spans[0].role, DisplayRole::Plain);
        }
        assert!(!card.body.contains('\u{1b}'));
        assert_colored_body_preserves_copy(&write);
    }
}

#[test]
fn tool_coloring_hash_edit_only_marks_actual_diff_preview() {
    let metadata = serde_json::json!({"outcome":"success", "added":1,"removed":1,
        "files":[{"path":"界.rs","operation":"update","status":"committed"}]});
    let state = hash_edit_card_state(
        "colored-edit",
        ActivityStatus::Success,
        "",
        metadata.clone(),
        "",
        Some("--- a/界.rs\n+++ b/界.rs\n@@ -1 +1 @@\n-旧\n+新\u{1b}[31m"),
    );
    let card = &project_cards(&state)[0];
    assert_eq!(card.body, "Updated 界.rs\n-旧\n+新");
    assert_eq!(card.body_lines[0].spans[0].role, DisplayRole::Plain);
    assert_eq!(card.body_lines[1].spans[0].role, DisplayRole::DiffRemoved);
    assert_eq!(card.body_lines[2].spans[0].role, DisplayRole::DiffInserted);
    assert_colored_body_preserves_copy(&state);

    for error in ["+cannot apply", "-cannot apply"] {
        let failed = hash_edit_card_state(
            "colored-edit-error",
            ActivityStatus::Failed,
            "",
            metadata.clone(),
            error,
            Some("+not committed"),
        );
        let card = &project_cards(&failed)[0];
        assert!(
            card.body_lines
                .iter()
                .flat_map(|line| &line.spans)
                .all(|span| span.role == DisplayRole::Plain)
        );
        assert_colored_body_preserves_copy(&failed);
    }
}

#[test]
fn tool_coloring_grep_marks_structure_without_interpreting_source_or_errors() {
    let state = grep_card_state(
        "colored-grep",
        "grep",
        ActivityStatus::Success,
        serde_json::json!({"patterns":["**literal**"],"path":"src/界"}),
        serde_json::json!({"matches_returned":1}),
        "src/界.rs:42:**literal** e\u{0301}\u{1b}[31m",
    );
    let card = &project_cards(&state)[0];
    assert_eq!(card.body_lines[0].spans[0].role, DisplayRole::String);
    assert_eq!(card.body_lines[1].spans[1].role, DisplayRole::InlineCode);
    assert_eq!(card.body_lines[2].spans[0].role, DisplayRole::InlineCode);
    assert_eq!(card.body_lines[2].spans[2].role, DisplayRole::Number);
    assert_eq!(card.body_lines[2].spans[4].text, "**literal** e\u{0301}");
    assert_eq!(card.body_lines[2].spans[4].role, DisplayRole::Plain);
    assert_colored_body_preserves_copy(&state);

    let failed = grep_card_state(
        "colored-grep-error",
        "grep",
        ActivityStatus::Failed,
        serde_json::json!({"patterns":["["]}),
        serde_json::json!({}),
        "error:12:bad pattern",
    );
    assert_eq!(
        project_cards(&failed)[0].body_lines[2].spans[0].role,
        DisplayRole::Plain
    );
    assert_colored_body_preserves_copy(&failed);
}

#[test]
fn tool_coloring_preserves_combining_sequences_at_style_boundaries() {
    let state = grep_card_state(
        "colored-combining",
        "grep",
        ActivityStatus::Success,
        serde_json::json!({"patterns":["x"], "path":"\u{0301}dir"}),
        serde_json::json!({"matches_returned":1}),
        "界.rs:1:\u{0301}source",
    );
    let card = &project_cards(&state)[0];
    assert_eq!(card.body_lines[1].spans.len(), 1);
    assert_eq!(card.body_lines[2].spans.len(), 1);
    assert_colored_body_preserves_copy(&state);
}
