use super::modal::{SessionPickerState, SkillsModalState};
use super::transcript_state::transcript_tool_metadata_part;
use super::*;
use crate::output::ActivityEvent;
use crate::tui::activity::compact_activity_metadata;
use crate::tui::prompt_editor::{MAX_PROMPT_BYTES, MAX_VISIBLE_ROWS as MAX_PROMPT_VISIBLE_ROWS};
use crate::tui::transcript::{ratatui_wrapped_visual_rows, sanitize_preview};
use crate::tui::transcript_cards::{
    project_cards, project_entry_count_for_test, reset_project_entry_count_for_test,
};
use ratatui::text::Line;

fn cached_render_line_text(lines: &[Line<'static>]) -> String {
    lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn session_row(id: &str) -> SessionPickerRow {
    SessionPickerRow {
        id: id.to_string(),
        label: id.to_string(),
        is_current: false,
        preview: None,
    }
}

fn skill_row(name: &str) -> SkillToggleRow {
    SkillToggleRow {
        name: name.to_string(),
        source: "test".to_string(),
        enabled: true,
    }
}

fn test_tool_call(
    id: &str,
    name: &str,
    arguments: serde_json::Value,
) -> crate::providers::ToolCall {
    crate::providers::ToolCall {
        id: id.to_string(),
        name: name.to_string(),
        arguments,
    }
}

fn test_tool_result(
    name: &str,
    success: bool,
    content: &str,
    metadata: serde_json::Value,
) -> crate::tools::ToolResult {
    crate::tools::ToolResult {
        tool_name: name.to_string(),
        success,
        content: content.to_string(),
        metadata,
        display: crate::tools::ToolResultDisplay::default(),
    }
}

fn apply_tool_result(
    state: &mut MissionControlState,
    call: crate::providers::ToolCall,
    result: crate::tools::ToolResult,
) {
    let summary = crate::output::tool_display_summary(&call, &result);
    state.apply_output_event(&OutputEvent::ToolResult {
        changed_paths: Vec::new(),
        call: Box::new(call),
        result: Box::new(result),
        summary: Box::new(summary),
    });
}

fn apply_tool_started(
    state: &mut MissionControlState,
    call: crate::providers::ToolCall,
    label: &str,
) {
    state.apply_output_event(&OutputEvent::ToolStarted {
        call: Box::new(call),
        label: label.to_string(),
    });
}

fn subagents_call() -> crate::providers::ToolCall {
    test_tool_call(
        "call_subagents",
        "subagents",
        serde_json::json!({
            "tasks": [
                {"identity":"frontend-dev"},
                {"agent":"reviewer"}
            ]
        }),
    )
}

fn autocomplete_candidates() -> Vec<AutocompleteCandidate> {
    vec![
        AutocompleteCandidate::slash_command("new", "start a new session"),
        AutocompleteCandidate::slash_command("quit", "exit magi-code"),
    ]
}

fn file_autocomplete_candidates() -> Vec<AutocompleteCandidate> {
    vec![
        AutocompleteCandidate::slash_command("new", "start a new session"),
        AutocompleteCandidate::file_tag("README.md"),
        AutocompleteCandidate::file_tag("src/tui/autocomplete.rs"),
        AutocompleteCandidate::file_tag("src/main.rs"),
    ]
}

mod activity;
mod git_context;
mod layout_focus;
mod misc;
mod modals;
mod pickers;
mod primary_agent;
mod provider_context_injection;
mod transcript;
