use super::*;
use crate::tui::PADDED_INLINE_SEPARATOR;

#[test]
fn web_card_shows_operation_target_results_and_preview() {
    let state = bash_card_state(
        "web-search",
        "web",
        ActivityStatus::Success,
        serde_json::json!({"operation":"search","query":"rust terminal UI"}),
        serde_json::json!({"results":2,"truncated":true}),
        "[web:one] First result\nURL: https://example.com/one\nSummary\n\n[web:two] Second result",
    );

    let card = &project_cards(&state)[0];
    assert_eq!(card.role, TranscriptCardRole::Web);
    assert_eq!(card.title, "Web Search");
    assert_eq!(card.metadata, ["2 results", "output truncated"]);
    assert!(
        card.body
            .starts_with("rust terminal UI\n[web:one] First result")
    );
    assert!(card.body.contains("preview limited to 4 lines"));
}

#[test]
fn web_activity_tree_metadata_shows_operation_target_and_result_count() {
    let state = bash_card_state(
        "web-open",
        "web",
        ActivityStatus::Success,
        serde_json::json!({"operation":"open","url":"https://example.com/docs"}),
        serde_json::json!({"results":1}),
        "Documentation",
    );
    let node = state.nodes.values().next().expect("web activity");

    assert_eq!(
        crate::tui::activity::compact_activity_tree_metadata(node),
        format!(
            "open{PADDED_INLINE_SEPARATOR}https://example.com/docs{PADDED_INLINE_SEPARATOR}1 results"
        )
    );
}
