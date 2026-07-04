use super::*;
use crate::tui::transcript_cards::{
    project_cards, project_entry_count_for_test, reset_project_entry_count_for_test,
};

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

fn login_entry(id: &str) -> LoginProviderEntry {
    LoginProviderEntry {
        id: id.to_string(),
        label: id.to_string(),
        description: String::new(),
        status: String::new(),
    }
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

fn assert_all_picker_clamps(
    selected: usize,
    scroll: usize,
    visible_rows: usize,
    expected: (usize, usize),
) {
    let mut login = LoginPickerState {
        entries: vec![login_entry("a"), login_entry("b"), login_entry("c")],
        selected,
        scroll,
        notice: None,
        mode: AuthPickerMode::Login,
    };
    login.clamp(visible_rows);
    assert_eq!((login.selected, login.scroll), expected);

    let mut model = ModelPickerState {
        entries: vec![
            crate::model_catalog::ModelCatalogEntry::new_codex("a"),
            crate::model_catalog::ModelCatalogEntry::new_codex("b"),
            crate::model_catalog::ModelCatalogEntry::new_codex("c"),
        ],
        selected,
        scroll,
        current_model_id: String::new(),
        notice: None,
    };
    model.clamp(visible_rows);
    assert_eq!((model.selected, model.scroll), expected);

    let mut session = SessionPickerState {
        rows: vec![session_row("a"), session_row("b"), session_row("c")],
        selected,
        scroll,
        focus: SessionPickerFocus::List,
        preview_scroll: 0,
    };
    session.clamp(visible_rows);
    assert_eq!((session.selected, session.scroll), expected);

    let mut skills = SkillsModalState {
        rows: vec![skill_row("a"), skill_row("b"), skill_row("c")],
        selected,
        scroll,
        settings_scope: crate::config::SettingsScope::Global,
        scope_label: "Global".to_string(),
    };
    skills.clamp(visible_rows);
    assert_eq!((skills.selected, skills.scroll), expected);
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
        AutocompleteCandidate::file_tag("src/tui/input/autocomplete.rs"),
        AutocompleteCandidate::file_tag("src/main.rs"),
    ]
}

mod activity;
mod git_context;
mod layout_focus;
mod misc;
mod modals;
mod pickers;
mod provider_context_injection;
mod transcript;
