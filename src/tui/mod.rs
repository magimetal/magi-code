mod activity;
mod autocomplete;
mod clipboard;
mod events;
mod input;
mod keybindings;
mod layout;
mod prompt;
mod render;
mod render_activity;
mod render_header;
mod render_prompt;
mod render_transcript;
mod selection;
pub(crate) mod state;
mod terminal;
mod theme;
mod toast;
mod transcript;

use crate::{
    agent_runner::{
        append_primary_agent_to_main_prompt, new_parent_agent_with_subagent_profiles,
        run_provider_once_streaming, ProviderRunOptions,
    },
    commands::{BuiltInCommand, CommandKind, CommandRegistry},
    config::EffectiveConfig,
    instructions::InstructionFile,
    output::{
        ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivitySender, ActivityStatus,
        OutputEvent,
    },
    providers::ToolCall,
    sessions::{record_session_event, Session, SessionEvent, SessionManager},
    shell::{handle_builtin, ShellState},
    skills::{filter_enabled_skills, SkillDiscovery},
    tools::ToolResult,
    update_check::UpdateCheckResult,
};
use anyhow::Result;
use crossbeam_channel::{bounded, Receiver, Sender, TrySendError};
use std::{
    fs,
    ops::Not,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub(crate) struct TuiSessionConfig {
    pub(crate) config: EffectiveConfig,
    pub(crate) instructions: Vec<InstructionFile>,
    pub(crate) discovered_skills: SkillDiscovery,
    pub(crate) skills: SkillDiscovery,
    pub(crate) commands: CommandRegistry,
    pub(crate) manager: SessionManager,
    pub(crate) active_session: Option<Session>,
    pub(crate) cwd: PathBuf,
}

#[derive(Debug, Clone)]
pub(crate) enum TuiEvent {
    Output(OutputEvent),
    Activity(ActivityEvent),
    Error(String),
    ModelCatalog(Result<crate::model_catalog::CatalogForUi, String>),
    LoginInstructions(crate::login::LoginInstructions),
    LoginFinished {
        provider_id: String,
        result: Result<String, String>,
    },
    Done,
    RunCanceled {
        prompt: String,
    },
    RunFinished,
    SessionTitleUpdated {
        session_id: String,
        title: String,
    },
    UpdateCheck(UpdateCheckResult),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SubmitDecision {
    Accept,
    IgnoreEmpty,
    RejectActive,
}

const CRITICAL_EVENT_TIMEOUT: Duration = Duration::from_millis(250);
const LOW_LATENCY_EVENT_POLL_INTERVAL: Duration = Duration::from_millis(5);
const PROMPT_CURSOR_BLINK_INTERVAL: Duration = Duration::from_millis(500);
const CANCEL_JOIN_GRACE_PERIOD: Duration = Duration::from_millis(50);
const CANCEL_JOIN_POLL_INTERVAL: Duration = Duration::from_millis(1);
static NEXT_TUI_RUN_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) fn send_critical(sender: &Sender<TuiEvent>, event: TuiEvent) -> anyhow::Result<()> {
    // PRD-0005: user prompts, final assistant reconciliation, tool lifecycle,
    // tool results, errors, and Done are critical display-state events. Use a
    // bounded wait so the provider worker reports saturation instead of silently
    // losing final state or deadlocking forever.
    sender
        .send_timeout(event, CRITICAL_EVENT_TIMEOUT)
        .map_err(|error| anyhow::anyhow!("tui event channel blocked or closed: {error}"))
}

pub(crate) fn send_best_effort(sender: &Sender<TuiEvent>, event: TuiEvent) {
    // PRD-0005: high-volume assistant/tool preview deltas are allowed to drop
    // under pressure. Critical final events reconcile readable state.
    match sender.try_send(event) {
        Ok(()) | Err(TrySendError::Full(_)) => {}
        Err(TrySendError::Disconnected(_)) => {}
    }
}

pub(crate) fn run_tui(config: TuiSessionConfig) -> Result<()> {
    let _terminal = terminal::TerminalGuard::enter()?;
    let (sender, receiver) = bounded::<TuiEvent>(1024);
    let mut app = MissionControlApp::new(config, sender);
    app.run(receiver)
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct DrainResult {
    changed: bool,
    run_finished: bool,
}

fn drain_tui_events(
    receiver: &Receiver<TuiEvent>,
    state: &mut state::MissionControlState,
) -> DrainResult {
    let mut result = DrainResult::default();
    while let Ok(event) = receiver.try_recv() {
        match event {
            TuiEvent::Output(event) => state.apply_output_event(&event),
            TuiEvent::Activity(event) => state.apply_activity_event(event),
            TuiEvent::Error(error) => {
                state.finish_assistant_streaming();
                state.record_error_transcript(&error);
                state.status = error;
            }
            TuiEvent::ModelCatalog(result) => match result {
                Ok(catalog) => {
                    state.open_model_picker(catalog.entries, catalog.notice, 10);
                    state.status = if catalog.stale {
                        "model catalog loaded from stale cache".to_string()
                    } else {
                        "model catalog loaded".to_string()
                    };
                }
                Err(error) => {
                    state.record_error_transcript(&error);
                    state.status = error;
                }
            },
            TuiEvent::LoginInstructions(instructions) => {
                state.set_login_instructions(instructions.url, instructions.message);
                state.status = "OpenAI Codex login waiting for browser callback or pasted redirect"
                    .to_string();
            }
            TuiEvent::LoginFinished {
                provider_id,
                result,
            } => match result {
                Ok(message) => {
                    state.clear_active_login();
                    if state.provider == provider_id {
                        state.provider_ready = true;
                    }
                    state.status = message;
                }
                Err(error) => {
                    state.clear_active_login();
                    state.record_error_transcript(&error);
                    state.status = error;
                }
            },
            TuiEvent::Done => {
                state.finish_assistant_streaming();
                state.status = "run complete".to_string();
            }
            TuiEvent::RunCanceled { prompt } => {
                state.finish_assistant_streaming();
                let preview = crate::tui::transcript::sanitize_preview(&prompt);
                state.mark_running_prompt_canceled();
                state.record_canceled_transcript(&preview);
                state.status = format!("canceled: {preview}");
            }
            TuiEvent::RunFinished => {
                state.finish_assistant_streaming();
                state.clear_running_prompt();
                result.run_finished = true;
            }
            TuiEvent::SessionTitleUpdated { session_id, title } => {
                state.apply_session_title_update(&session_id, &title);
            }
            TuiEvent::UpdateCheck(result_value) => {
                state.apply_update_check_result(result_value, Instant::now());
            }
        }
        result.changed = true;
    }
    result
}

fn drain_stale_tui_events(receiver: &Receiver<TuiEvent>) -> DrainResult {
    let mut result = DrainResult::default();
    while let Ok(event) = receiver.try_recv() {
        if matches!(event, TuiEvent::RunFinished) {
            result.run_finished = true;
        }
        result.changed = true;
    }
    result
}

fn tui_autocomplete_candidates(commands: &CommandRegistry) -> Vec<state::AutocompleteCandidate> {
    commands
        .list()
        .into_iter()
        .filter(|command| {
            matches!(
                command.kind,
                CommandKind::BuiltIn(
                    BuiltInCommand::Login
                        | BuiltInCommand::Logout
                        | BuiltInCommand::New
                        | BuiltInCommand::Model
                        | BuiltInCommand::SystemPrompt
                        | BuiltInCommand::Skills
                        | BuiltInCommand::Sessions
                        | BuiltInCommand::Quit
                )
            )
        })
        .map(|command| {
            state::AutocompleteCandidate::slash_command(
                command.name.clone(),
                command.description.clone(),
            )
        })
        .collect()
}

fn tui_skill_autocomplete_candidates(skills: &SkillDiscovery) -> Vec<state::AutocompleteCandidate> {
    skills
        .skills
        .keys()
        .map(|name| state::AutocompleteCandidate::skill_tag(name.clone()))
        .collect()
}

fn refresh_skill_autocomplete_candidates(
    candidates: &mut Vec<state::AutocompleteCandidate>,
    skills: &SkillDiscovery,
) {
    candidates.retain(|candidate| candidate.kind != state::AutocompleteKind::SkillTag);
    candidates.extend(tui_skill_autocomplete_candidates(skills));
}

const MAX_FILE_AUTOCOMPLETE_CANDIDATES: usize = 2000;
const MAX_FILE_AUTOCOMPLETE_VISITED_ENTRIES: usize = 10_000;

fn tui_file_autocomplete_candidates(
    cwd: &Path,
    respect_gitignore: bool,
) -> Vec<state::AutocompleteCandidate> {
    tui_file_autocomplete_candidates_with_limits(
        cwd,
        respect_gitignore,
        MAX_FILE_AUTOCOMPLETE_CANDIDATES,
        MAX_FILE_AUTOCOMPLETE_VISITED_ENTRIES,
    )
}

fn tui_file_autocomplete_candidates_with_limits(
    cwd: &Path,
    respect_gitignore: bool,
    max_candidates: usize,
    max_visited_entries: usize,
) -> Vec<state::AutocompleteCandidate> {
    if max_candidates == 0 || max_visited_entries == 0 {
        return Vec::new();
    }
    let Ok(root) = cwd.canonicalize() else {
        return Vec::new();
    };
    let mut paths = if respect_gitignore {
        gitignore_respecting_file_autocomplete_paths(&root, max_candidates, max_visited_entries)
    } else {
        unfiltered_file_autocomplete_paths(&root, max_candidates, max_visited_entries)
    };
    paths.sort();
    paths.dedup();
    paths
        .into_iter()
        .map(state::AutocompleteCandidate::file_tag)
        .collect()
}

fn unfiltered_file_autocomplete_paths(
    root: &Path,
    max_candidates: usize,
    max_visited_entries: usize,
) -> Vec<String> {
    let mut paths = Vec::new();
    for entry in walkdir::WalkDir::new(root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .take(max_visited_entries)
        .filter_map(Result::ok)
    {
        collect_file_autocomplete_path(root, entry.path(), entry.file_type().is_file(), &mut paths);
        if paths.len() >= max_candidates {
            break;
        }
    }
    paths
}

fn gitignore_respecting_file_autocomplete_paths(
    root: &Path,
    max_candidates: usize,
    max_visited_entries: usize,
) -> Vec<String> {
    let mut builder = ignore::WalkBuilder::new(root);
    builder
        .follow_links(false)
        .hidden(false)
        .ignore(false)
        .git_ignore(true)
        .require_git(false)
        .git_global(false)
        .git_exclude(false)
        .sort_by_file_name(|left, right| left.cmp(right));

    let mut paths = Vec::new();
    for entry in builder
        .build()
        .take(max_visited_entries)
        .filter_map(Result::ok)
    {
        let is_file = entry
            .file_type()
            .is_some_and(|file_type| file_type.is_file());
        collect_file_autocomplete_path(root, entry.path(), is_file, &mut paths);
        if paths.len() >= max_candidates {
            break;
        }
    }
    paths
}

fn collect_file_autocomplete_path(
    root: &Path,
    path: &Path,
    is_file: bool,
    paths: &mut Vec<String>,
) {
    if !is_file {
        return;
    }
    let Ok(path) = path.canonicalize() else {
        return;
    };
    if !path.starts_with(root) {
        return;
    }
    let Ok(relative) = path.strip_prefix(root) else {
        return;
    };
    let normalized = slash_normalized_relative_path(relative);
    if !normalized.is_empty() {
        paths.push(normalized);
    }
}

fn slash_normalized_relative_path(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(value) => Some(value.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn send_completion(sender: &Sender<TuiEvent>, final_event: Option<TuiEvent>) {
    if let Some(event) = final_event {
        if let Err(error) = send_critical(sender, event) {
            let _ = sender.try_send(TuiEvent::Error(error.to_string()));
        }
    }
    if let Err(error) = send_critical(sender, TuiEvent::RunFinished) {
        let _ = sender.try_send(TuiEvent::Error(error.to_string()));
    }
}

fn spawn_startup_update_check<F>(sender: Sender<TuiEvent>, check_fn: F) -> JoinHandle<()>
where
    F: FnOnce() -> UpdateCheckResult + Send + 'static,
{
    thread::spawn(move || {
        let result = check_fn();
        if matches!(result, UpdateCheckResult::Available(_)) {
            send_best_effort(&sender, TuiEvent::UpdateCheck(result));
        }
    })
}

fn slash_command_token(prompt: &str) -> Option<&str> {
    let trimmed = prompt.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    Some(
        trimmed
            .split_once(char::is_whitespace)
            .map(|(command, _)| command)
            .unwrap_or(trimmed),
    )
}

fn slash_command_arg(prompt: &str) -> Option<&str> {
    prompt
        .trim()
        .split_once(char::is_whitespace)
        .map(|(_, arg)| arg.trim())
        .filter(|arg| !arg.is_empty())
}

fn built_in_command_for_token(token: &str) -> Option<BuiltInCommand> {
    let name = token.strip_prefix('/')?;
    BuiltInCommand::ALL
        .iter()
        .copied()
        .find(|command| command.name() == name)
}

#[derive(Debug, PartialEq, Eq)]
enum TuiSubmitCommand<'a> {
    Login(Option<&'a str>),
    Logout(Option<&'a str>),
    Model(Option<&'a str>),
    Skills,
    Sessions(Option<&'a str>),
    SystemPrompt,
    New,
    Quit,
    Unsupported(&'a str),
    None,
}

impl TuiSubmitCommand<'_> {
    fn requires_idle(&self) -> bool {
        matches!(
            self,
            Self::Login(_)
                | Self::Logout(_)
                | Self::Model(_)
                | Self::Skills
                | Self::Sessions(_)
                | Self::New
        )
    }

    fn active_run_error(&self) -> Option<&'static str> {
        match self {
            Self::Login(_) => Some("cannot start login while a prompt is running"),
            Self::Logout(_) => Some("cannot logout while a prompt is running"),
            Self::Model(_) => Some("cannot change model while a prompt is running"),
            Self::Skills => Some("cannot manage skills while a prompt is running"),
            Self::Sessions(_) => Some("cannot switch sessions while a prompt is running"),
            Self::New => Some("cannot start a new session while a prompt is running"),
            Self::SystemPrompt | Self::Quit | Self::Unsupported(_) | Self::None => None,
        }
    }
}

fn tui_submit_command(prompt: &str) -> TuiSubmitCommand<'_> {
    let Some(token) = slash_command_token(prompt) else {
        return TuiSubmitCommand::None;
    };
    let arg = slash_command_arg(prompt);
    match built_in_command_for_token(token) {
        Some(BuiltInCommand::Login) => TuiSubmitCommand::Login(arg),
        Some(BuiltInCommand::Logout) => TuiSubmitCommand::Logout(arg),
        Some(BuiltInCommand::New) => TuiSubmitCommand::New,
        Some(BuiltInCommand::Model) => TuiSubmitCommand::Model(arg),
        Some(BuiltInCommand::SystemPrompt) => TuiSubmitCommand::SystemPrompt,
        Some(BuiltInCommand::Skills) => TuiSubmitCommand::Skills,
        Some(BuiltInCommand::Sessions) => TuiSubmitCommand::Sessions(arg),
        Some(BuiltInCommand::Quit) => TuiSubmitCommand::Quit,
        None => TuiSubmitCommand::Unsupported(token),
    }
}

#[cfg(test)]
fn is_new_session_command(prompt: &str) -> bool {
    matches!(tui_submit_command(prompt), TuiSubmitCommand::New)
}

#[cfg(test)]
fn is_quit_command(prompt: &str) -> bool {
    matches!(tui_submit_command(prompt), TuiSubmitCommand::Quit)
}

fn codex_refresh_error_message(error: impl std::fmt::Display) -> String {
    let error = error.to_string();
    if error.contains("run /login openai-codex") {
        format!("openai-codex credential refresh failed: {error}")
    } else {
        format!("openai-codex credential refresh failed: {error}; run /login openai-codex")
    }
}

#[cfg(test)]
fn unsupported_slash_command(prompt: &str) -> Option<&str> {
    match tui_submit_command(prompt) {
        TuiSubmitCommand::Unsupported(command) => Some(command),
        TuiSubmitCommand::Login(_)
        | TuiSubmitCommand::Logout(_)
        | TuiSubmitCommand::Model(_)
        | TuiSubmitCommand::Skills
        | TuiSubmitCommand::Sessions(_)
        | TuiSubmitCommand::SystemPrompt
        | TuiSubmitCommand::New
        | TuiSubmitCommand::Quit
        | TuiSubmitCommand::None => None,
    }
}

fn submit_decision(active_run: bool, prompt: &str) -> SubmitDecision {
    if prompt.trim().is_empty() {
        SubmitDecision::IgnoreEmpty
    } else if active_run {
        SubmitDecision::RejectActive
    } else {
        SubmitDecision::Accept
    }
}

fn next_activity_namespace() -> String {
    let run_id = NEXT_TUI_RUN_ID.fetch_add(1, Ordering::Relaxed);
    format!("run-{run_id}/")
}

fn session_picker_rows(
    manager: &SessionManager,
    active_session_id: Option<&str>,
) -> anyhow::Result<Vec<state::SessionPickerRow>> {
    let mut sessions = manager.list()?;
    sessions.reverse();
    Ok(sessions
        .into_iter()
        .map(|session| {
            let id = session.id().to_string();
            state::SessionPickerRow {
                label: session_title_label(&session),
                is_current: active_session_id == Some(id.as_str()),
                id,
            }
        })
        .collect())
}

fn execute_switch_session_command(
    shell_state: &mut ShellState,
    ui_state: &mut state::MissionControlState,
    session_id: &str,
    receiver: &Receiver<TuiEvent>,
) -> anyhow::Result<String> {
    let sessions = shell_state.session_manager.list()?;
    if !sessions
        .iter()
        .any(|session| session.id() == session_id && session.path().exists())
    {
        anyhow::bail!("session no longer exists: {}", short_session_id(session_id));
    }
    if shell_state.active_session_id() == Some(session_id) {
        ui_state.close_session_picker();
        return Ok(format!(
            "session unchanged: {}",
            short_session_id(session_id)
        ));
    }
    let session = shell_state.session_manager.open(session_id)?;
    let events = session.read_events()?;
    let _ = drain_stale_tui_events(receiver);
    shell_state.current_session = Some(session);
    ui_state.reset_for_new_session();
    hydrate_session_history(ui_state, &events);
    apply_footer_context(
        ui_state,
        shell_state.current_session.as_ref(),
        &shell_state.cwd,
    );
    Ok(format!(
        "switched session: {}",
        short_session_id(session_id)
    ))
}

fn hydrate_session_history(ui_state: &mut state::MissionControlState, events: &[SessionEvent]) {
    let mut tool_calls = std::collections::HashMap::<String, ToolCall>::new();
    let mut pending_assistant_text = String::new();
    let mut flushed_assistant_text = String::new();

    for event in events {
        match event.event_type.as_str() {
            "user_input" => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut flushed_assistant_text,
                );
                flushed_assistant_text.clear();
                if let Some(text) = event
                    .payload
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                {
                    ui_state.apply_output_event(&OutputEvent::UserPrompt {
                        text: text.to_string(),
                    });
                }
            }
            "assistant_chunk" => {
                if let Some(text) = event
                    .payload
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                {
                    pending_assistant_text.push_str(text);
                }
            }
            "assistant_output" => {
                let text = event
                    .payload
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                    .map(|full_text| {
                        full_text
                            .strip_prefix(&flushed_assistant_text)
                            .unwrap_or(full_text)
                            .to_string()
                    })
                    .unwrap_or_else(|| pending_assistant_text.clone());
                pending_assistant_text.clear();
                if !text.is_empty() {
                    flushed_assistant_text.push_str(&text);
                    ui_state.apply_output_event(&OutputEvent::AssistantComplete { text });
                }
            }
            "tool_call" => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut flushed_assistant_text,
                );
                let Some(call) = session_event_tool_call(event) else {
                    continue;
                };
                if !call.id.trim().is_empty() {
                    tool_calls.insert(call.id.clone(), call.clone());
                }
                ui_state.apply_activity_event(ActivityEvent::Started {
                    id: ActivityId::new(history_tool_activity_id(&call)),
                    parent_id: None,
                    kind: ActivityKind::Tool,
                    status: ActivityStatus::Running,
                    metadata: ActivityMetadata::new(crate::output::tool_display_label(&call)),
                });
            }
            "tool_result" => {
                flush_pending_assistant_history(
                    ui_state,
                    &mut pending_assistant_text,
                    &mut flushed_assistant_text,
                );
                let Some((call, result)) = session_event_tool_result(event, &tool_calls) else {
                    continue;
                };
                let summary = crate::output::tool_display_summary(&call, &result);
                ui_state.apply_output_event(&OutputEvent::ToolResult {
                    call: Box::new(call),
                    result: Box::new(result),
                    summary: Box::new(summary),
                });
            }
            _ => {}
        }
    }
    flush_pending_assistant_history(
        ui_state,
        &mut pending_assistant_text,
        &mut flushed_assistant_text,
    );
    ui_state.finish_assistant_streaming();
}

fn flush_pending_assistant_history(
    ui_state: &mut state::MissionControlState,
    pending_assistant_text: &mut String,
    flushed_assistant_text: &mut String,
) {
    if !pending_assistant_text.is_empty() {
        let text = std::mem::take(pending_assistant_text);
        flushed_assistant_text.push_str(&text);
        ui_state.apply_output_event(&OutputEvent::AssistantComplete { text });
    }
}

fn session_event_tool_call(event: &SessionEvent) -> Option<ToolCall> {
    Some(ToolCall {
        id: event.payload.get("id")?.as_str()?.to_string(),
        name: event.payload.get("name")?.as_str()?.to_string(),
        arguments: event
            .payload
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({})),
    })
}

fn session_event_tool_result(
    event: &SessionEvent,
    tool_calls: &std::collections::HashMap<String, ToolCall>,
) -> Option<(ToolCall, ToolResult)> {
    let result: ToolResult = serde_json::from_value(event.payload.get("result")?.clone()).ok()?;
    let call_id = event
        .payload
        .get("call_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let call = tool_calls
        .get(call_id)
        .cloned()
        .unwrap_or_else(|| ToolCall {
            id: call_id.to_string(),
            name: result.tool_name.clone(),
            arguments: serde_json::json!({}),
        });
    Some((call, result))
}

fn history_tool_activity_id(call: &ToolCall) -> String {
    if call.id.trim().is_empty() {
        format!("history/tool-{}", call.name)
    } else {
        call.id.clone()
    }
}

fn execute_new_session_command(
    shell_state: &mut ShellState,
    ui_state: &mut state::MissionControlState,
) -> anyhow::Result<String> {
    let status = handle_builtin(BuiltInCommand::New, None, shell_state)?;
    ui_state.reset_for_new_session();
    apply_footer_context(
        ui_state,
        shell_state.current_session.as_ref(),
        &shell_state.cwd,
    );
    Ok(status)
}

fn apply_footer_context(
    ui_state: &mut state::MissionControlState,
    session: Option<&Session>,
    cwd: &Path,
) {
    ui_state.footer_session_id = session.map(|session| session.id().to_string());
    ui_state.footer_session = session
        .map(session_title_label)
        .unwrap_or_else(|| "<disabled>".to_string());
    ui_state.footer_cwd = cwd.display().to_string();
    ui_state.footer_git_branch = current_git_branch(cwd);
}

fn session_title_label(session: &Session) -> String {
    match crate::sessions::latest_session_title(session)
        .ok()
        .flatten()
    {
        Some(title) => format!("{}  [{}]", title, short_session_id(session.id())),
        None => short_session_id(session.id()),
    }
}

fn short_session_id(session_id: &str) -> String {
    let char_count = session_id.chars().count();
    if char_count <= 8 {
        return session_id.to_string();
    }
    let prefix: String = session_id.chars().take(4).collect();
    let suffix: String = session_id
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{prefix}...{suffix}")
}

fn current_git_branch(cwd: &Path) -> Option<String> {
    let git_dir = find_git_dir(cwd)?;
    let head = fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    if let Some(branch) = head.strip_prefix("ref: refs/heads/") {
        return Some(branch.to_string());
    }
    None
}

fn find_git_dir(cwd: &Path) -> Option<PathBuf> {
    for dir in cwd.ancestors() {
        let dot_git = dir.join(".git");
        if dot_git.is_dir() {
            return Some(dot_git);
        }
        if dot_git.is_file() {
            let contents = fs::read_to_string(&dot_git).ok()?;
            if let Some(path) = contents.trim().strip_prefix("gitdir: ") {
                let git_dir = PathBuf::from(path);
                return Some(if git_dir.is_absolute() {
                    git_dir
                } else {
                    dir.join(git_dir)
                });
            }
        }
    }
    None
}

#[derive(Debug, Default, PartialEq, Eq)]
struct MouseHandlingResult {
    changed: bool,
    copy: Option<String>,
}

impl MouseHandlingResult {
    fn changed(changed: bool) -> Self {
        Self {
            changed,
            copy: None,
        }
    }

    fn copy(text: String) -> Self {
        Self {
            changed: true,
            copy: Some(text),
        }
    }
}

impl Not for MouseHandlingResult {
    type Output = bool;

    fn not(self) -> Self::Output {
        !self.changed && self.copy.is_none()
    }
}

fn handle_mouse_event(
    mouse: crossterm::event::MouseEvent,
    terminal_area: ratatui::layout::Rect,
    state: &mut state::MissionControlState,
) -> MouseHandlingResult {
    use crossterm::event::{MouseButton, MouseEventKind};

    if state.session_picker_visible() {
        let changed = matches!(
            mouse.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        ) && render::sessions_modal_list_area(terminal_area).is_some_and(|area| {
            point_in_rect(mouse.column, mouse.row, area)
                && match mouse.kind {
                    MouseEventKind::ScrollUp => state.session_picker_up(area.height as usize),
                    MouseEventKind::ScrollDown => state.session_picker_down(area.height as usize),
                    _ => false,
                }
        });
        return MouseHandlingResult::changed(changed);
    }

    if state.skills_modal_visible() {
        return MouseHandlingResult::changed(false);
    }

    if state.system_prompt_modal_visible()
        && matches!(
            mouse.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        )
    {
        let changed = render::system_prompt_text_area(terminal_area).is_some_and(|area| {
            point_in_rect(mouse.column, mouse.row, area)
                && match mouse.kind {
                    MouseEventKind::ScrollUp => state.scroll_system_prompt_up_by(
                        state::MOUSE_WHEEL_SCROLL_ROWS,
                        area.height.max(1),
                        area.width.max(1),
                    ),
                    MouseEventKind::ScrollDown => state.scroll_system_prompt_down_by(
                        state::MOUSE_WHEEL_SCROLL_ROWS,
                        area.height.max(1),
                        area.width.max(1),
                    ),
                    _ => false,
                }
        });
        return MouseHandlingResult::changed(changed);
    }

    let layout = render::layout_for(terminal_area, state);
    let pane = layout.pane_at(mouse.column, mouse.row);

    match (pane, mouse.kind) {
        (Some(render::TuiPane::Transcript), MouseEventKind::ScrollUp) => {
            MouseHandlingResult::changed(layout.pane_area(render::TuiPane::Transcript).is_some_and(
                |area| {
                    let text_area =
                        render::content_text_area_for_pane(render::TuiPane::Transcript, area);
                    state.scroll_transcript_mouse_up(text_area.height, text_area.width.max(1))
                },
            ))
        }
        (Some(render::TuiPane::Transcript), MouseEventKind::ScrollDown) => {
            MouseHandlingResult::changed(layout.pane_area(render::TuiPane::Transcript).is_some_and(
                |area| {
                    let text_area =
                        render::content_text_area_for_pane(render::TuiPane::Transcript, area);
                    state.scroll_transcript_mouse_down(text_area.height, text_area.width.max(1))
                },
            ))
        }
        (Some(render::TuiPane::ActivityTree), MouseEventKind::ScrollUp) => {
            MouseHandlingResult::changed(
                layout
                    .pane_area(render::TuiPane::ActivityTree)
                    .is_some_and(|area| {
                        let text_area =
                            render::content_text_area_for_pane(render::TuiPane::ActivityTree, area);
                        state.scroll_activity_tree_mouse_up(text_area.height)
                    }),
            )
        }
        (Some(render::TuiPane::ActivityTree), MouseEventKind::ScrollDown) => {
            MouseHandlingResult::changed(
                layout
                    .pane_area(render::TuiPane::ActivityTree)
                    .is_some_and(|area| {
                        let text_area =
                            render::content_text_area_for_pane(render::TuiPane::ActivityTree, area);
                        state.scroll_activity_tree_mouse_down(text_area.height)
                    }),
            )
        }
        (Some(render::TuiPane::ActivityTree), MouseEventKind::Down(MouseButton::Left)) => layout
            .pane_area(render::TuiPane::ActivityTree)
            .and_then(|area| {
                text_cell(mouse.column, mouse.row, render::TuiPane::ActivityTree, area)
            })
            .map(|(row, _, text_area)| {
                let selection_changed = state.clear_selection();
                let focus_changed = state.focus_input;
                state.focus_input = false;
                let activity_changed = state.click_activity_tree_row(row, text_area.height.max(1));
                MouseHandlingResult::changed(selection_changed || focus_changed || activity_changed)
            })
            .unwrap_or_else(|| MouseHandlingResult::changed(state.clear_selection())),
        (Some(render::TuiPane::Detail), MouseEventKind::ScrollUp) => {
            MouseHandlingResult::changed(layout.pane_area(render::TuiPane::Detail).is_some_and(
                |area| {
                    let text_area =
                        render::content_text_area_for_pane(render::TuiPane::Detail, area);
                    state.scroll_detail_mouse_up(text_area.height, text_area.width.max(1))
                },
            ))
        }
        (Some(render::TuiPane::Detail), MouseEventKind::ScrollDown) => {
            MouseHandlingResult::changed(layout.pane_area(render::TuiPane::Detail).is_some_and(
                |area| {
                    let text_area =
                        render::content_text_area_for_pane(render::TuiPane::Detail, area);
                    state.scroll_detail_mouse_down(text_area.height, text_area.width.max(1))
                },
            ))
        }
        (Some(render::TuiPane::Prompt), MouseEventKind::ScrollUp) => {
            MouseHandlingResult::changed(layout.pane_area(render::TuiPane::Prompt).is_some_and(
                |area| {
                    let text_area =
                        render::content_text_area_for_pane(render::TuiPane::Prompt, area);
                    state.scroll_prompt_up_by(
                        state::MOUSE_WHEEL_SCROLL_ROWS,
                        text_area.height.max(1),
                        text_area.width.max(1),
                    )
                },
            ))
        }
        (Some(render::TuiPane::Prompt), MouseEventKind::ScrollDown) => {
            MouseHandlingResult::changed(layout.pane_area(render::TuiPane::Prompt).is_some_and(
                |area| {
                    let text_area =
                        render::content_text_area_for_pane(render::TuiPane::Prompt, area);
                    state.scroll_prompt_down_by(
                        state::MOUSE_WHEEL_SCROLL_ROWS,
                        text_area.height.max(1),
                        text_area.width.max(1),
                    )
                },
            ))
        }
        (Some(render::TuiPane::Help), MouseEventKind::ScrollUp) => MouseHandlingResult::changed(
            layout.pane_area(render::TuiPane::Help).is_some_and(|area| {
                let text_area = render::content_text_area_for_pane(render::TuiPane::Help, area);
                let help_text = input::help_text();
                state.scroll_help_mouse_up(
                    text_area.height.max(1),
                    text_area.width.max(1),
                    &help_text,
                )
            }),
        ),
        (Some(render::TuiPane::Help), MouseEventKind::ScrollDown) => MouseHandlingResult::changed(
            layout.pane_area(render::TuiPane::Help).is_some_and(|area| {
                let text_area = render::content_text_area_for_pane(render::TuiPane::Help, area);
                let help_text = input::help_text();
                state.scroll_help_mouse_down(
                    text_area.height.max(1),
                    text_area.width.max(1),
                    &help_text,
                )
            }),
        ),
        (Some(render::TuiPane::Prompt), MouseEventKind::Down(MouseButton::Left)) => layout
            .pane_area(render::TuiPane::Prompt)
            .and_then(|area| text_cell(mouse.column, mouse.row, render::TuiPane::Prompt, area))
            .map(|(row, col, text_area)| {
                let pos = state.prompt_text_position_for_cell(
                    row,
                    col,
                    text_area.height.max(1),
                    text_area.width.max(1),
                );
                state.start_selection(render::TuiPane::Prompt, pos);
                MouseHandlingResult::changed(true)
            })
            .unwrap_or_else(|| MouseHandlingResult::changed(state.clear_selection())),
        (Some(render::TuiPane::Transcript), MouseEventKind::Down(MouseButton::Left)) => layout
            .pane_area(render::TuiPane::Transcript)
            .and_then(|area| text_cell(mouse.column, mouse.row, render::TuiPane::Transcript, area))
            .and_then(|(row, col, text_area)| {
                state.transcript_text_position_for_cell(
                    row,
                    col,
                    text_area.height.max(1),
                    text_area.width.max(1),
                )
            })
            .map(|pos| {
                state.start_selection(render::TuiPane::Transcript, pos);
                MouseHandlingResult::changed(true)
            })
            .unwrap_or_else(|| MouseHandlingResult::changed(state.clear_selection())),
        (Some(render::TuiPane::Prompt), MouseEventKind::Drag(MouseButton::Left)) => layout
            .pane_area(render::TuiPane::Prompt)
            .and_then(|area| text_cell(mouse.column, mouse.row, render::TuiPane::Prompt, area))
            .map(|(row, col, text_area)| {
                let pos = state.prompt_text_position_for_cell(
                    row,
                    col,
                    text_area.height.max(1),
                    text_area.width.max(1),
                );
                MouseHandlingResult::changed(state.update_selection(render::TuiPane::Prompt, pos))
            })
            .unwrap_or_else(|| MouseHandlingResult::changed(state.clear_selection())),
        (Some(render::TuiPane::Transcript), MouseEventKind::Drag(MouseButton::Left)) => layout
            .pane_area(render::TuiPane::Transcript)
            .and_then(|area| text_cell(mouse.column, mouse.row, render::TuiPane::Transcript, area))
            .and_then(|(row, col, text_area)| {
                state.transcript_text_position_for_cell(
                    row,
                    col,
                    text_area.height.max(1),
                    text_area.width.max(1),
                )
            })
            .map(|pos| {
                MouseHandlingResult::changed(
                    state.update_selection(render::TuiPane::Transcript, pos),
                )
            })
            .unwrap_or_else(|| MouseHandlingResult::changed(state.clear_selection())),
        (Some(render::TuiPane::Prompt), MouseEventKind::Up(MouseButton::Left)) => {
            let copy = state.finish_selection(render::TuiPane::Prompt);
            if let Some(text) = copy {
                MouseHandlingResult::copy(text)
            } else if let Some(area) = layout
                .pane_area(render::TuiPane::Prompt)
                .and_then(|area| text_cell(mouse.column, mouse.row, render::TuiPane::Prompt, area))
            {
                let (row, col, text_area) = area;
                let pos = state.prompt_text_position_for_cell(
                    row,
                    col,
                    text_area.height.max(1),
                    text_area.width.max(1),
                );
                state.move_prompt_cursor_to(
                    pos.byte,
                    text_area.height.max(1),
                    text_area.width.max(1),
                );
                MouseHandlingResult::changed(true)
            } else {
                MouseHandlingResult::changed(false)
            }
        }
        (Some(render::TuiPane::Transcript), MouseEventKind::Up(MouseButton::Left)) => state
            .finish_selection(render::TuiPane::Transcript)
            .map(MouseHandlingResult::copy)
            .unwrap_or_else(|| MouseHandlingResult::changed(false)),
        (_, MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Drag(MouseButton::Left)) => {
            MouseHandlingResult::changed(state.clear_selection())
        }
        _ => MouseHandlingResult::changed(false),
    }
}

fn apply_copy_request(
    text: &str,
    state: &mut state::MissionControlState,
    clipboard: &mut impl clipboard::ClipboardWriter,
    now: Instant,
) -> bool {
    if text.is_empty() {
        return false;
    }
    if clipboard.copy(text).is_ok() {
        state.show_copy_success_toast(now);
    } else {
        state.show_copy_failure_toast(now);
    }
    true
}

fn open_url_in_browser(url: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(url);
        command
    };

    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("rundll32");
        command.args(["url.dll,FileProtocolHandler", url]);
        command
    };

    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    };

    #[cfg(not(any(unix, target_os = "windows")))]
    {
        let _ = url;
        anyhow::bail!("opening a browser is not supported on this platform");
    }

    #[cfg(any(unix, target_os = "windows"))]
    {
        let mut child = command.spawn()?;
        thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

fn point_in_rect(column: u16, row: u16, area: ratatui::layout::Rect) -> bool {
    column >= area.x
        && row >= area.y
        && column < area.x.saturating_add(area.width)
        && row < area.y.saturating_add(area.height)
}

fn text_cell(
    column: u16,
    row: u16,
    pane: render::TuiPane,
    pane_area: ratatui::layout::Rect,
) -> Option<(u16, u16, ratatui::layout::Rect)> {
    let text_area = render::content_text_area_for_pane(pane, pane_area);
    if column < text_area.x
        || row < text_area.y
        || column >= text_area.x.saturating_add(text_area.width)
        || row >= text_area.y.saturating_add(text_area.height)
    {
        return None;
    }
    Some((row - text_area.y, column - text_area.x, text_area))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PersistedPrimaryAgentResolution {
    selected_id: Option<String>,
    diagnostics: Vec<crate::primary_agents::PrimaryAgentProfileDiagnostic>,
}

fn resolve_persisted_primary_agent_selection(
    selected_id: Option<&str>,
    profiles: &std::collections::BTreeMap<String, crate::primary_agents::PrimaryAgentProfile>,
) -> PersistedPrimaryAgentResolution {
    let Some(selected_id) = selected_id else {
        return PersistedPrimaryAgentResolution {
            selected_id: None,
            diagnostics: Vec::new(),
        };
    };
    match crate::primary_agents::validate_primary_agent_id(selected_id) {
        Ok(id) if profiles.contains_key(&id) => PersistedPrimaryAgentResolution {
            selected_id: Some(id),
            diagnostics: Vec::new(),
        },
        Ok(id) => PersistedPrimaryAgentResolution {
            selected_id: None,
            diagnostics: vec![crate::primary_agents::PrimaryAgentProfileDiagnostic {
                id: Some(id),
                path: None,
                message: "stored primary agent selection is unavailable; using None".to_string(),
            }],
        },
        Err(error) => PersistedPrimaryAgentResolution {
            selected_id: None,
            diagnostics: vec![crate::primary_agents::PrimaryAgentProfileDiagnostic {
                id: Some(sanitized_primary_agent_diagnostic_text(selected_id)),
                path: None,
                message: format!("stored primary agent selection is invalid; using None: {error}"),
            }],
        },
    }
}

fn record_primary_agent_startup_diagnostics(
    state: &mut state::MissionControlState,
    diagnostics: &[crate::primary_agents::PrimaryAgentProfileDiagnostic],
) {
    if diagnostics.is_empty() {
        return;
    }
    let summary = format!(
        "{} primary agent profile diagnostic(s); invalid profiles skipped",
        diagnostics.len()
    );
    state.status = summary.clone();
    state.record_error_transcript(&summary);
    for diagnostic in diagnostics.iter().take(5) {
        state.record_error_transcript(&format!(
            "primary agent profile skipped: profile={} reason={}",
            sanitized_primary_agent_diagnostic_label(diagnostic),
            sanitized_primary_agent_diagnostic_text(&diagnostic.message)
        ));
    }
    if diagnostics.len() > 5 {
        state.record_error_transcript(&format!(
            "{} additional primary agent profile diagnostic(s) omitted",
            diagnostics.len() - 5
        ));
    }
}

fn sanitized_primary_agent_diagnostic_label(
    diagnostic: &crate::primary_agents::PrimaryAgentProfileDiagnostic,
) -> String {
    let label = diagnostic
        .path
        .as_ref()
        .and_then(|path| path.file_name())
        .and_then(|name| name.to_str())
        .or(diagnostic.id.as_deref())
        .unwrap_or("<unknown>");
    sanitized_primary_agent_diagnostic_text(label)
}

fn sanitized_primary_agent_diagnostic_text(text: &str) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = one_line.to_ascii_lowercase();
    let looks_secret = lower.contains("secret")
        || lower.contains("token")
        || lower.contains("password")
        || lower.contains("apikey")
        || lower.contains("api_key")
        || lower.contains("openai")
        || one_line.starts_with("sk-");
    if looks_secret {
        "<redacted>".to_string()
    } else if one_line.chars().count() > 160 {
        format!("{}…", one_line.chars().take(160).collect::<String>())
    } else {
        one_line
    }
}

struct MissionControlApp {
    config: EffectiveConfig,
    instructions: Vec<InstructionFile>,
    discovered_skills: SkillDiscovery,
    skills: SkillDiscovery,
    commands: CommandRegistry,
    state: ShellState,
    events: Sender<TuiEvent>,
    active_run: bool,
    worker: Option<WorkerState>,
}

struct WorkerState {
    handle: JoinHandle<()>,
    cancel: Arc<AtomicBool>,
    login_manual: Option<mpsc::Sender<String>>,
}

impl MissionControlApp {
    fn new(config: TuiSessionConfig, events: Sender<TuiEvent>) -> Self {
        let model = config
            .config
            .model
            .clone()
            .unwrap_or_else(|| crate::providers::DEFAULT_CODEX_MODEL.to_string());
        let state = ShellState::new(
            config.manager,
            config.active_session,
            config.cwd,
            model,
            config.config.auth_state(),
        )
        .with_config(config.config.clone());
        Self {
            config: config.config,
            instructions: config.instructions,
            discovered_skills: config.discovered_skills,
            skills: config.skills,
            commands: config.commands,
            state,
            events,
            active_run: false,
            worker: None,
        }
    }

    fn run(&mut self, receiver: Receiver<TuiEvent>) -> Result<()> {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(std::io::stdout()))?;
        let mut autocomplete_candidates = tui_autocomplete_candidates(&self.commands);
        autocomplete_candidates.extend(tui_file_autocomplete_candidates(
            &self.state.cwd,
            self.config.file_autocomplete_respects_gitignore,
        ));
        autocomplete_candidates.extend(tui_skill_autocomplete_candidates(&self.skills));
        let mut state = state::MissionControlState {
            provider: self.state.auth_state.provider().to_string(),
            model: self.state.model.clone(),
            provider_ready: self.state.auth_state.is_ready(),
            thinking_level: self.config.thinking_level,
            focus_input: true,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        state.refresh_thinking_levels(self.config.thinking_level);
        let primary_agent_discovery = crate::primary_agents::discover_primary_agent_profiles(
            &self.config.paths.primary_agents,
        );
        let persisted_primary_agent =
            match crate::config::selected_primary_agent(&self.config.paths) {
                Ok(selected) => selected,
                Err(error) => {
                    let diagnostic = crate::primary_agents::PrimaryAgentProfileDiagnostic {
                        id: None,
                        path: None,
                        message: format!(
                            "could not read stored primary agent selection; using None: {error}"
                        ),
                    };
                    record_primary_agent_startup_diagnostics(&mut state, &[diagnostic]);
                    None
                }
            };
        let persisted_resolution = resolve_persisted_primary_agent_selection(
            persisted_primary_agent.as_deref(),
            &primary_agent_discovery.profiles,
        );
        state.set_primary_agents(
            primary_agent_discovery
                .profiles
                .into_values()
                .map(Into::into)
                .collect(),
        );
        state.set_selected_primary_agent_id(persisted_resolution.selected_id.as_deref());
        record_primary_agent_startup_diagnostics(&mut state, &primary_agent_discovery.diagnostics);
        record_primary_agent_startup_diagnostics(&mut state, &persisted_resolution.diagnostics);
        apply_footer_context(
            &mut state,
            self.state.current_session.as_ref(),
            &self.state.cwd,
        );
        let _update_check_handle = spawn_startup_update_check(
            self.events.clone(),
            crate::update_check::check_github_for_update,
        );
        let mut needs_redraw = true;
        let mut last_area = ratatui::layout::Rect::default();
        let mut last_prompt_cursor_blink = Instant::now();
        let mut clipboard = clipboard::Osc52Clipboard;
        loop {
            let drain_result = drain_tui_events(&receiver, &mut state);
            if drain_result.run_finished {
                self.join_completed_worker();
                self.active_run = false;
            }
            if self
                .worker
                .as_ref()
                .is_some_and(|worker| worker.handle.is_finished())
            {
                self.finish_worker_if_ready();
                needs_redraw = true;
            }
            if drain_result.changed {
                needs_redraw = true;
            }
            if state.expire_toast(Instant::now()) {
                needs_redraw = true;
            }
            if last_prompt_cursor_blink.elapsed() >= PROMPT_CURSOR_BLINK_INTERVAL {
                state.toggle_prompt_cursor();
                last_prompt_cursor_blink = Instant::now();
                needs_redraw = true;
            }
            if needs_redraw {
                terminal.draw(|frame| {
                    last_area = frame.area();
                    render::draw(frame, &state);
                })?;
                needs_redraw = false;
            }
            if !crossterm::event::poll(LOW_LATENCY_EVENT_POLL_INTERVAL)? {
                continue;
            }
            match crossterm::event::read()? {
                crossterm::event::Event::Key(key) => {
                    let layout = render::layout_for(last_area, &state);
                    let prompt_viewport = layout.pane_area(render::TuiPane::Prompt).map(|area| {
                        let text_area =
                            render::content_text_area_for_pane(render::TuiPane::Prompt, area);
                        input::PromptViewport {
                            visible_rows: text_area.height.max(1),
                            wrap_width: text_area.width.max(1),
                        }
                    });
                    let transcript_viewport =
                        layout.pane_area(render::TuiPane::Transcript).map(|area| {
                            let text_area = render::content_text_area_for_pane(
                                render::TuiPane::Transcript,
                                area,
                            );
                            input::TranscriptViewport {
                                visible_rows: text_area.height.max(1),
                                wrap_width: text_area.width.max(1),
                            }
                        });
                    let system_prompt_viewport =
                        render::system_prompt_text_area(last_area).map(|area| {
                            input::SystemPromptViewport {
                                visible_rows: area.height.max(1),
                                wrap_width: area.width.max(1),
                            }
                        });
                    let sessions_modal_viewport =
                        render::sessions_modal_list_area(last_area).map(|area| {
                            input::SessionsModalViewport {
                                visible_rows: area.height.max(1),
                            }
                        });
                    let skills_modal_viewport =
                        render::skills_modal_list_area(last_area).map(|area| {
                            input::SkillsModalViewport {
                                visible_rows: area.height.max(1),
                            }
                        });
                    match input::handle_key_with_all_viewports(
                        key,
                        &mut state,
                        input::KeyViewports {
                            prompt: prompt_viewport,
                            transcript: transcript_viewport,
                            system_prompt: system_prompt_viewport,
                            sessions_modal: sessions_modal_viewport,
                            skills_modal: skills_modal_viewport,
                        },
                        &autocomplete_candidates,
                    ) {
                        input::InputAction::Submit(prompt) => {
                            self.submit(prompt, &mut state, &receiver)
                        }
                        input::InputAction::SelectModel(model_id) => {
                            self.select_model(&model_id, &mut state);
                        }
                        input::InputAction::SelectSession(session_id) => {
                            match execute_switch_session_command(
                                &mut self.state,
                                &mut state,
                                &session_id,
                                &receiver,
                            ) {
                                Ok(status) => state.status = status,
                                Err(error) => state.status = error.to_string(),
                            }
                        }
                        input::InputAction::SetSkillEnabled { name, enabled } => {
                            self.set_skill_enabled(&name, enabled, &mut state);
                            refresh_skill_autocomplete_candidates(
                                &mut autocomplete_candidates,
                                &self.skills,
                            );
                        }
                        input::InputAction::PrimaryAgentSelectionChanged(selected_id) => {
                            self.persist_primary_agent_selection(
                                selected_id.as_deref(),
                                &mut state,
                            );
                        }
                        input::InputAction::ThinkingLevelSelectionChanged(level) => {
                            self.persist_thinking_level(level, &mut state);
                        }
                        input::InputAction::SelectLoginProvider(provider_id) => {
                            self.start_login(&provider_id, &mut state);
                        }
                        input::InputAction::SelectLogoutProvider(provider_id) => {
                            self.logout_provider(&provider_id, &mut state);
                        }
                        input::InputAction::SubmitLoginFallback(input) => {
                            self.submit_login_fallback(input, &mut state);
                        }
                        input::InputAction::SubmitCustomProviderSetupStep => {
                            self.submit_custom_provider_setup_step(&mut state);
                        }
                        input::InputAction::CopyLoginUrl => {
                            if let Some(url) =
                                state.active_login.as_ref().map(|login| login.url.clone())
                            {
                                apply_copy_request(
                                    &url,
                                    &mut state,
                                    &mut clipboard,
                                    Instant::now(),
                                );
                            }
                        }
                        input::InputAction::OpenLoginUrl => {
                            state.status =
                                match state.active_login.as_ref().map(|login| login.url.as_str()) {
                                    Some(url) if !url.is_empty() => {
                                        match open_url_in_browser(url) {
                                            Ok(()) => "opened OAuth URL in browser".to_string(),
                                            Err(error) => format!(
                                        "could not open browser: {error}; press Ctrl-Y to copy URL"
                                    ),
                                        }
                                    }
                                    _ => "OAuth URL is not ready yet".to_string(),
                                };
                        }
                        input::InputAction::CancelLogin => {
                            if state.custom_provider_setup.is_some() {
                                state.clear_custom_provider_setup();
                                state.status =
                                    "custom provider setup cancelled; settings unchanged"
                                        .to_string();
                            } else if let Some(status) = self.cancel_active_worker() {
                                state.status = status;
                                state.clear_active_login();
                            } else {
                                state.status =
                                    "OpenAI Codex login cancelled; credentials unchanged"
                                        .to_string();
                                state.clear_active_login();
                            }
                        }
                        input::InputAction::ConfirmLogout(provider_id) => {
                            self.remove_logout_provider(&provider_id, &mut state);
                        }
                        input::InputAction::CancelLogout => {
                            state.status = "logout cancelled; credentials unchanged".to_string();
                        }
                        input::InputAction::ConfirmCustomProviderReplacement => {
                            self.confirm_custom_provider_replacement(&mut state);
                        }
                        input::InputAction::CancelCustomProviderReplacement => {
                            state.clear_custom_provider_setup();
                            state.status = "custom provider replacement cancelled; existing provider unchanged".to_string();
                        }
                        input::InputAction::CancelRunningPrompt => {
                            self.cancel_running_prompt(&mut state);
                        }
                        input::InputAction::Exit => {
                            if let Some(status) = self.cancel_active_worker() {
                                state.status = status;
                            }
                            break;
                        }
                        input::InputAction::None => {}
                    }
                    needs_redraw = true;
                }
                crossterm::event::Event::Paste(text) => {
                    let layout = render::layout_for(last_area, &state);
                    let prompt_viewport = layout.pane_area(render::TuiPane::Prompt).map(|area| {
                        let text_area =
                            render::content_text_area_for_pane(render::TuiPane::Prompt, area);
                        input::PromptViewport {
                            visible_rows: text_area.height.max(1),
                            wrap_width: text_area.width.max(1),
                        }
                    });
                    let _ = input::handle_paste_with_all_viewports(
                        &text,
                        &mut state,
                        input::KeyViewports {
                            prompt: prompt_viewport,
                            ..input::KeyViewports::default()
                        },
                        &autocomplete_candidates,
                    );
                    needs_redraw = true;
                }
                crossterm::event::Event::Mouse(mouse) => {
                    let result = handle_mouse_event(mouse, last_area, &mut state);
                    if let Some(text) = result.copy {
                        needs_redraw |=
                            apply_copy_request(&text, &mut state, &mut clipboard, Instant::now());
                    } else if result.changed {
                        needs_redraw = true;
                    }
                }
                crossterm::event::Event::Resize(_, _) => needs_redraw = true,
                _ => {}
            }
        }
        self.cancel_active_worker();
        Ok(())
    }

    fn open_skills_modal(&mut self, ui_state: &mut state::MissionControlState) {
        let disabled = match crate::config::disabled_skill_names(&self.config.paths) {
            Ok(disabled) => disabled,
            Err(error) => {
                ui_state.status = format!("failed to read skill settings: {error}");
                return;
            }
        };
        let rows = self
            .discovered_skills
            .skills
            .keys()
            .map(|name| state::SkillToggleRow {
                name: name.clone(),
                enabled: !disabled.contains(name),
            })
            .collect();
        ui_state.open_skills_modal(rows, 10);
        ui_state.status = "showing skills".to_string();
    }

    fn open_sessions_modal(&mut self, ui_state: &mut state::MissionControlState) {
        match session_picker_rows(&self.state.session_manager, self.state.active_session_id()) {
            Ok(rows) => {
                ui_state.open_session_picker(rows, 10);
                ui_state.status = "select session".to_string();
            }
            Err(error) => {
                ui_state.status = format!("failed to list sessions: {error}");
            }
        }
    }

    fn set_skill_enabled(
        &mut self,
        name: &str,
        enabled: bool,
        ui_state: &mut state::MissionControlState,
    ) {
        match crate::config::set_skill_disabled(&self.config.paths, name, !enabled) {
            Ok(disabled) => {
                self.skills = filter_enabled_skills(&self.discovered_skills, &disabled);
                ui_state.status = if enabled {
                    format!("skill enabled: {name}")
                } else {
                    format!("skill disabled: {name}")
                };
            }
            Err(error) => {
                ui_state.set_skill_row_enabled(name, !enabled);
                ui_state.status = format!("failed to save skill setting: {error}");
            }
        }
    }

    fn persist_thinking_level(
        &mut self,
        level: crate::thinking::ThinkingLevel,
        ui_state: &mut state::MissionControlState,
    ) {
        if self.active_run || self.worker.is_some() {
            ui_state.refresh_thinking_levels(self.config.thinking_level);
            ui_state.status = "cannot change thinking while a prompt is running".to_string();
            return;
        }
        match crate::config::set_thinking_level(&self.config.paths, level) {
            Ok(level) => {
                self.config.thinking_level = level;
                if let Some(config) = &mut self.state.config {
                    config.thinking_level = level;
                }
                ui_state.refresh_thinking_levels(level);
                ui_state.status = format!("thinking level selected: {}", ui_state.thinking_label());
            }
            Err(error) => {
                ui_state.refresh_thinking_levels(self.config.thinking_level);
                ui_state.status = format!("failed to save thinking level: {error}");
            }
        }
    }

    fn persist_primary_agent_selection(
        &mut self,
        selected_id: Option<&str>,
        ui_state: &mut state::MissionControlState,
    ) {
        match crate::config::set_selected_primary_agent(&self.config.paths, selected_id) {
            Ok(Some(id)) => ui_state.status = format!("primary agent selected: {id}"),
            Ok(None) => ui_state.status = "primary agent selection cleared".to_string(),
            Err(error) => {
                ui_state.status = format!("failed to save primary agent selection: {error}");
            }
        }
    }

    fn finish_worker_if_ready(&mut self) -> bool {
        let Some(worker) = self.worker.take() else {
            self.active_run = false;
            return false;
        };
        if worker.handle.is_finished() {
            let _ = worker.handle.join();
            self.active_run = false;
            true
        } else {
            self.worker = Some(worker);
            false
        }
    }

    fn join_completed_worker(&mut self) {
        self.finish_worker_if_ready();
    }

    fn cancel_active_worker(&mut self) -> Option<String> {
        let Some(worker) = self.worker.take() else {
            self.active_run = false;
            return None;
        };
        worker.cancel.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + CANCEL_JOIN_GRACE_PERIOD;
        while !worker.handle.is_finished() && Instant::now() < deadline {
            thread::sleep(CANCEL_JOIN_POLL_INTERVAL);
        }
        if worker.handle.is_finished() {
            let _ = worker.handle.join();
            self.active_run = false;
            None
        } else {
            self.worker = Some(worker);
            self.active_run = false;
            Some(
                "cancellation requested; provider worker is still shutting down its current blocking call"
                    .to_string(),
            )
        }
    }

    fn cancel_running_prompt(&mut self, ui_state: &mut state::MissionControlState) {
        let prompt = ui_state.request_running_prompt_cancel().unwrap_or_default();
        let preview = crate::tui::transcript::sanitize_preview(&prompt);
        if let Some(status) = self.cancel_active_worker() {
            ui_state.status = status;
        } else if preview.trim().is_empty() {
            ui_state.status = "prompt cancellation requested".to_string();
        } else {
            ui_state.status = format!("canceling: {preview}");
        }
    }

    fn submit(
        &mut self,
        prompt: String,
        ui_state: &mut state::MissionControlState,
        receiver: &Receiver<TuiEvent>,
    ) {
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.handle.is_finished())
        {
            self.finish_worker_if_ready();
        }

        let command = tui_submit_command(&prompt);
        if command.requires_idle() && (self.active_run || self.worker.is_some()) {
            if let Some(message) = command.active_run_error() {
                let _ = send_critical(&self.events, TuiEvent::Error(message.to_string()));
            }
            return;
        }

        match command {
            TuiSubmitCommand::Login(Some(provider_id)) => {
                self.start_login(provider_id, ui_state);
                return;
            }
            TuiSubmitCommand::Login(None) => {
                self.open_login_picker(ui_state);
                return;
            }
            TuiSubmitCommand::Logout(Some(provider_id)) => {
                self.logout_provider(provider_id, ui_state);
                return;
            }
            TuiSubmitCommand::Logout(None) => {
                self.open_logout_picker(ui_state);
                return;
            }
            TuiSubmitCommand::Model(Some(model_id)) => {
                self.select_model(model_id, ui_state);
                return;
            }
            TuiSubmitCommand::Model(None) => {
                self.open_model_picker(ui_state);
                return;
            }
            TuiSubmitCommand::Skills => {
                self.open_skills_modal(ui_state);
                return;
            }
            TuiSubmitCommand::Sessions(Some(_)) => {
                ui_state.status = "usage: /sessions".to_string();
                return;
            }
            TuiSubmitCommand::Sessions(None) => {
                self.open_sessions_modal(ui_state);
                return;
            }
            TuiSubmitCommand::SystemPrompt => {
                let mut run_config = self
                    .state
                    .config
                    .clone()
                    .unwrap_or_else(|| self.config.clone());
                run_config.model = Some(self.state.model.clone());
                let discovery = crate::subagents::profiles::discover_subagent_profiles(
                    &run_config.paths.subagents,
                );
                let agent = new_parent_agent_with_subagent_profiles(
                    run_config
                        .model
                        .clone()
                        .unwrap_or_else(|| crate::providers::DEFAULT_CODEX_MODEL.to_string()),
                    Some(&run_config.paths.prompts),
                    &self.instructions,
                    &self.skills,
                    &discovery,
                );
                match agent {
                    Ok(agent) => {
                        let agent = append_primary_agent_to_main_prompt(
                            agent,
                            ui_state.selected_primary_agent_profile().as_ref(),
                        );
                        ui_state.open_system_prompt_modal(agent.system_prompt().to_string());
                        ui_state.status = "showing current computed system prompt".to_string();
                    }
                    Err(error) => {
                        ui_state.open_system_prompt_modal(format!(
                            "Failed to compute system prompt: {error}"
                        ));
                        ui_state.status = "failed to compute system prompt".to_string();
                    }
                }
                return;
            }
            TuiSubmitCommand::New => {
                let _ = drain_stale_tui_events(receiver);
                match execute_new_session_command(&mut self.state, ui_state) {
                    Ok(status) => ui_state.status = status,
                    Err(error) => {
                        let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
                    }
                }
                return;
            }
            TuiSubmitCommand::Unsupported(command) => {
                let message = format!("unknown command: {command}");
                let _ = record_session_event(
                    self.state.current_session.as_ref(),
                    &self.state.cwd,
                    "diagnostic",
                    serde_json::json!({"level":"error", "message": message}),
                );
                let _ = send_critical(&self.events, TuiEvent::Error(message));
                return;
            }
            TuiSubmitCommand::Quit => return,
            TuiSubmitCommand::None => {}
        }

        match submit_decision(self.active_run, &prompt) {
            SubmitDecision::Accept => {}
            SubmitDecision::IgnoreEmpty => return,
            SubmitDecision::RejectActive => {
                let _ = send_critical(
                    &self.events,
                    TuiEvent::Error("prompt already running; wait for completion".to_string()),
                );
                return;
            }
        }
        if self.worker.is_some() {
            let _ = send_critical(
                &self.events,
                TuiEvent::Error("previous prompt worker still shutting down".to_string()),
            );
            return;
        }
        let sender = self.events.clone();
        let activity_namespace = next_activity_namespace();
        let activity_sender: ActivitySender = Arc::new({
            let sender = sender.clone();
            let activity_namespace = activity_namespace.clone();
            move |event| {
                let event = events::namespace_activity_event(event, &activity_namespace);
                match event {
                    ActivityEvent::Delta { .. } => {
                        send_best_effort(&sender, TuiEvent::Activity(event))
                    }
                    ActivityEvent::Started { .. }
                    | ActivityEvent::FinalPreview { .. }
                    | ActivityEvent::Finished { .. } => {
                        if let Err(error) = send_critical(&sender, TuiEvent::Activity(event)) {
                            let _ = sender.try_send(TuiEvent::Error(error.to_string()));
                        }
                    }
                }
            }
        });
        let mut run_config = self
            .state
            .config
            .clone()
            .unwrap_or_else(|| self.config.clone());
        run_config.model = Some(self.state.model.clone());
        run_config.thinking_level = ui_state.thinking_level;
        let auth_state =
            match crate::login::refreshed_auth_state(&run_config.paths, &self.state.auth_state) {
                Ok(auth_state) => auth_state,
                Err(error) => {
                    ui_state.provider_ready = false;
                    let message = codex_refresh_error_message(error);
                    let _ = send_critical(&sender, TuiEvent::Error(message));
                    return;
                }
            };
        if auth_state.is_ready() {
            self.state.auth_state = auth_state.clone();
            ui_state.provider_ready = true;
            run_config.auth = auth_state.credential().cloned();
        } else {
            ui_state.provider_ready = false;
        }
        let session = self.state.current_session.clone();
        let cwd = self.state.cwd.clone();
        let instructions = self.instructions.clone();
        let skills = self.skills.clone();
        let selected_primary_agent = ui_state.selected_primary_agent_profile();
        if !auth_state.is_ready() {
            let message = format!("provider not configured for '{}'", auth_state.provider());
            let _ = record_session_event(
                session.as_ref(),
                &cwd,
                "diagnostic",
                serde_json::json!({"level":"error", "message": message}),
            );
            let _ = send_critical(&sender, TuiEvent::Error(message));
            return;
        }
        ui_state.start_running_prompt(prompt.clone());
        ui_state.status = "running prompt…".to_string();
        self.active_run = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let handle = thread::spawn(move || {
            if worker_cancel.load(Ordering::SeqCst) {
                send_completion(
                    &sender,
                    Some(TuiEvent::RunCanceled {
                        prompt: prompt.clone(),
                    }),
                );
                return;
            }
            let mut sink =
                events::TuiOutputSink::new(sender.clone(), activity_sender, activity_namespace);
            let title_sender = sender.clone();
            let title_notifier: crate::session_titles::SessionTitleNotifier =
                Arc::new(move |update| {
                    let _ = send_critical(
                        &title_sender,
                        TuiEvent::SessionTitleUpdated {
                            session_id: update.session_id,
                            title: update.title,
                        },
                    );
                });
            let result = run_provider_once_streaming(
                &run_config,
                &instructions,
                &skills,
                ProviderRunOptions {
                    prompt: &prompt,
                    session: session.as_ref(),
                    cwd: &cwd,
                    output_sink: Some(&mut sink),
                    selected_primary_agent,
                    cancellation: Some(Arc::clone(&worker_cancel)),
                    session_title_notifier: Some(title_notifier),
                },
            );
            if worker_cancel.load(Ordering::SeqCst) {
                send_completion(
                    &sender,
                    Some(TuiEvent::RunCanceled {
                        prompt: prompt.clone(),
                    }),
                );
                return;
            }
            match result {
                Ok(_) => {
                    send_completion(&sender, Some(TuiEvent::Done));
                }
                Err(error) if crate::agent::is_run_canceled(&error) => {
                    send_completion(
                        &sender,
                        Some(TuiEvent::RunCanceled {
                            prompt: prompt.clone(),
                        }),
                    );
                }
                Err(error) => {
                    let _ = record_session_event(
                        session.as_ref(),
                        &cwd,
                        "diagnostic",
                        serde_json::json!({"level":"error", "message": error.to_string()}),
                    );
                    send_completion(&sender, Some(TuiEvent::Error(error.to_string())));
                }
            }
        });
        self.worker = Some(WorkerState {
            handle,
            cancel,
            login_manual: None,
        });
    }

    fn open_login_picker(&mut self, ui_state: &mut state::MissionControlState) {
        let entries = crate::login::providers()
            .into_iter()
            .map(|provider| state::LoginProviderEntry {
                id: provider.id.to_string(),
                label: provider.label.to_string(),
                description: provider.description.to_string(),
                status: crate::login::provider_status(&self.config.paths, provider.id)
                    .label()
                    .to_string(),
            })
            .collect();
        ui_state.open_login_picker(entries, None, 10);
        ui_state.status = "select login provider".to_string();
    }

    fn open_logout_picker(&mut self, ui_state: &mut state::MissionControlState) {
        let entries_result: anyhow::Result<Vec<_>> = crate::login::providers()
            .into_iter()
            .map(|provider| {
                Ok(state::LoginProviderEntry {
                    id: provider.id.to_string(),
                    label: provider.label.to_string(),
                    description: provider.description.to_string(),
                    status: crate::login::logout_provider_status(&self.config.paths, provider.id)?
                        .label()
                        .to_string(),
                })
            })
            .collect();
        match entries_result {
            Ok(mut entries) => {
                if let Ok(settings) = crate::config::read_settings(&self.config.paths) {
                    entries.extend(settings.custom_providers.into_iter().map(|(id, provider)| {
                        state::LoginProviderEntry {
                            id,
                            label: provider.label,
                            description: "custom provider metadata".to_string(),
                            status: "configured".to_string(),
                        }
                    }));
                }
                ui_state.open_logout_picker(entries, None, 10);
                ui_state.status = "select logout provider".to_string();
            }
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
            }
        }
    }

    fn logout_provider(&mut self, provider_id: &str, ui_state: &mut state::MissionControlState) {
        if self.active_run || self.worker.is_some() {
            let _ = send_critical(
                &self.events,
                TuiEvent::Error("cannot logout while a prompt is running".to_string()),
            );
            return;
        }
        if let Ok(settings) = crate::config::read_settings(&self.config.paths) {
            if let Some(provider) = settings.custom_providers.get(provider_id) {
                ui_state.open_logout_confirmation(provider_id.to_string(), provider.label.clone());
                ui_state.status = format!("confirm removal for custom provider {provider_id}");
                return;
            }
        }
        let provider = match crate::login::validate_logout_provider(provider_id) {
            Ok(provider) => provider,
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
                return;
            }
        };
        match crate::login::logout_provider_status(&self.config.paths, provider.id) {
            Ok(crate::login::LogoutProviderStatus::Missing) => {
                ui_state.status = format!(
                    "{} ({}) is not configured; credentials unchanged",
                    provider.label, provider.id
                );
            }
            Ok(_) => {
                ui_state
                    .open_logout_confirmation(provider.id.to_string(), provider.label.to_string());
                ui_state.status =
                    format!("confirm logout for {} ({})", provider.label, provider.id);
            }
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
            }
        }
    }

    fn remove_logout_provider(
        &mut self,
        provider_id: &str,
        ui_state: &mut state::MissionControlState,
    ) {
        if let Ok(settings) = crate::config::read_settings(&self.config.paths) {
            if settings.custom_providers.contains_key(provider_id) {
                match crate::config::remove_custom_provider(&self.config.paths, provider_id) {
                    Ok(true) => {
                        if self.state.auth_state.provider() == provider_id {
                            self.state.auth_state = crate::config::AuthState::Missing {
                                provider: provider_id.to_string(),
                            };
                            ui_state.provider_ready = false;
                        }
                        if let Some(config) = &mut self.state.config {
                            config.custom_providers.remove(provider_id);
                            if config.provider_id() == provider_id {
                                config.auth = None;
                            }
                        }
                        self.config.custom_providers.remove(provider_id);
                        ui_state.status = format!("removed custom provider {provider_id}");
                    }
                    Ok(false) => {
                        ui_state.status =
                            format!("custom provider {provider_id} is not configured");
                    }
                    Err(error) => {
                        let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
                    }
                }
                return;
            }
        }
        let provider = match crate::login::validate_logout_provider(provider_id) {
            Ok(provider) => provider,
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
                return;
            }
        };
        match crate::config::remove_provider_auth(&self.config.paths, provider.id) {
            Ok(removal) if removal.removed => {
                if self.state.auth_state.provider() == provider.id {
                    self.state.auth_state = crate::config::AuthState::Missing {
                        provider: provider.id.to_string(),
                    };
                    ui_state.provider_ready = false;
                }
                if let Some(config) = &mut self.state.config {
                    if config.provider_id() == provider.id {
                        config.auth = None;
                    }
                }
                if self.config.provider_id() == provider.id {
                    self.config.auth = None;
                }
                ui_state.status = format!(
                    "removed local auth for {} ({})",
                    provider.label, provider.id
                );
            }
            Ok(_) => {
                ui_state.status = format!(
                    "{} ({}) is not configured; credentials unchanged",
                    provider.label, provider.id
                );
            }
            Err(error) => {
                let _ = send_critical(&self.events, TuiEvent::Error(error.to_string()));
            }
        }
    }

    fn start_login(&mut self, provider_id: &str, ui_state: &mut state::MissionControlState) {
        if provider_id == crate::login::CUSTOM_PROVIDER_LOGIN_ID || provider_id == "custom" {
            if self.active_run || self.worker.is_some() {
                let _ = send_critical(
                    &self.events,
                    TuiEvent::Error("cannot start login while a prompt is running".to_string()),
                );
                return;
            }
            ui_state.start_custom_provider_setup();
            ui_state.status = "custom provider setup: enter provider label".to_string();
            return;
        }
        if provider_id != crate::providers::OPENAI_CODEX_PROVIDER {
            let message = format!(
                "unsupported login provider '{provider_id}'; supported providers: openai-codex, custom-provider"
            );
            let _ = send_critical(&self.events, TuiEvent::Error(message));
            return;
        }
        if self.active_run || self.worker.is_some() {
            let _ = send_critical(
                &self.events,
                TuiEvent::Error("cannot start login while a prompt is running".to_string()),
            );
            return;
        }
        ui_state.status = "starting OpenAI Codex login…".to_string();
        ui_state.start_active_login(provider_id.to_string());
        let paths = self.config.paths.clone();
        let sender = self.events.clone();
        self.active_run = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let (manual_tx, manual_rx) = mpsc::channel();
        let progress_sender = sender.clone();
        let handle = thread::spawn(move || {
            if worker_cancel.load(Ordering::SeqCst) {
                send_completion(&sender, None);
                return;
            }
            let result = crate::login::login_openai_codex_with_controls(
                &paths,
                Arc::clone(&worker_cancel),
                Some(manual_rx),
                move |instructions| {
                    let _ =
                        send_critical(&progress_sender, TuiEvent::LoginInstructions(instructions));
                },
            )
            .map(|result| result.message);
            let event = TuiEvent::LoginFinished {
                provider_id: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
                result: result.map_err(|error| error.to_string()),
            };
            send_completion(&sender, Some(event));
        });
        self.worker = Some(WorkerState {
            handle,
            cancel,
            login_manual: Some(manual_tx),
        });
    }

    fn submit_custom_provider_setup_step(&mut self, ui_state: &mut state::MissionControlState) {
        let Some(setup) = ui_state.custom_provider_setup.clone() else {
            ui_state.status = "no custom provider setup is active".to_string();
            return;
        };
        match setup.step {
            state::CustomProviderSetupStep::Label => {
                match crate::config::derive_custom_provider_id(&setup.label) {
                    Ok(provider_id) => {
                        if let Some(active) = &mut ui_state.custom_provider_setup {
                            active.provider_id = Some(provider_id.clone());
                            active.step = state::CustomProviderSetupStep::BaseUrl;
                            active.error = None;
                        }
                        ui_state.status =
                            format!("custom provider id will be '{provider_id}'; enter base URL");
                    }
                    Err(error) => {
                        ui_state.set_custom_provider_setup_error(error.to_string());
                        ui_state.status = error.to_string();
                    }
                }
            }
            state::CustomProviderSetupStep::BaseUrl => {
                match crate::config::normalize_custom_provider_base_url(&setup.base_url) {
                    Ok(base_url) => {
                        if let Some(active) = &mut ui_state.custom_provider_setup {
                            active.base_url = base_url;
                            active.step = state::CustomProviderSetupStep::ApiKeyEnvVar;
                            active.error = None;
                        }
                        ui_state.status =
                            "enter API key env var, or leave blank for no auth".to_string();
                    }
                    Err(error) => {
                        ui_state.set_custom_provider_setup_error(error.to_string());
                        ui_state.status = error.to_string();
                    }
                }
            }
            state::CustomProviderSetupStep::ApiKeyEnvVar => {
                let provider_id = match setup
                    .provider_id
                    .or_else(|| crate::config::derive_custom_provider_id(&setup.label).ok())
                {
                    Some(provider_id) => provider_id,
                    None => {
                        ui_state.set_custom_provider_setup_error(
                            "provider label does not derive a valid id".to_string(),
                        );
                        return;
                    }
                };
                let api_key_env_var =
                    match crate::config::validate_optional_env_var_name(&setup.api_key_env_var) {
                        Ok(value) => value,
                        Err(error) => {
                            ui_state.set_custom_provider_setup_error(error.to_string());
                            ui_state.status = error.to_string();
                            return;
                        }
                    };
                if let Ok(settings) = crate::config::read_settings(&self.config.paths) {
                    if let Some(existing) = settings.custom_providers.get(&provider_id) {
                        ui_state.open_custom_provider_replacement_confirmation(
                            provider_id.clone(),
                            existing.label.clone(),
                            setup.label.trim().to_string(),
                            setup.base_url,
                            api_key_env_var,
                        );
                        ui_state.status = format!(
                            "custom provider '{provider_id}' already exists; press Enter to replace or Esc to cancel"
                        );
                        return;
                    }
                }
                self.configure_custom_provider_from_parts(
                    &provider_id,
                    &setup.label,
                    &setup.base_url,
                    setup.api_key_env_var.as_str(),
                    ui_state,
                );
            }
        }
    }

    fn submit_login_fallback(&mut self, input: String, ui_state: &mut state::MissionControlState) {
        let Some(worker) = &self.worker else {
            ui_state.clear_active_login();
            ui_state.status = "no active login to receive fallback input".to_string();
            return;
        };
        if let Some(sender) = &worker.login_manual {
            if sender.send(input).is_ok() {
                ui_state.status = "manual OAuth redirect submitted; exchanging token…".to_string();
            } else {
                ui_state.status = "login worker is no longer accepting fallback input".to_string();
            }
        } else {
            ui_state.status = "active worker is not a login flow".to_string();
        }
    }

    fn confirm_custom_provider_replacement(&mut self, ui_state: &mut state::MissionControlState) {
        let Some(confirmation) = ui_state.custom_provider_replacement_confirmation.clone() else {
            ui_state.status = "no custom provider replacement pending".to_string();
            return;
        };
        self.configure_custom_provider_from_parts(
            &confirmation.provider_id,
            &confirmation.label,
            &confirmation.base_url,
            confirmation.api_key_env_var.as_deref().unwrap_or(""),
            ui_state,
        );
    }

    fn configure_custom_provider_from_parts(
        &mut self,
        provider_id: &str,
        label: &str,
        base_url: &str,
        api_key_env_var: &str,
        ui_state: &mut state::MissionControlState,
    ) {
        match crate::login::configure_custom_provider(
            &self.config.paths,
            provider_id,
            label,
            base_url,
            api_key_env_var,
        ) {
            Ok(result) => {
                if let Ok(settings) = crate::config::read_settings(&self.config.paths) {
                    self.config.custom_providers = settings.custom_providers.clone();
                    if let Some(config) = &mut self.state.config {
                        config.custom_providers = settings.custom_providers;
                    }
                }
                ui_state.clear_active_login();
                ui_state.clear_custom_provider_setup();
                ui_state.close_custom_provider_replacement_confirmation();
                ui_state.status = result.message;
            }
            Err(error) => {
                ui_state.status = error.to_string();
            }
        }
    }

    fn select_model(&mut self, model_id: &str, ui_state: &mut state::MissionControlState) {
        match crate::model_catalog::switch_model(
            &self.config.paths,
            &self.state.auth_state,
            model_id,
        ) {
            Ok((model, notice)) => {
                let provider = crate::model_catalog::ModelId::parse(model_id)
                    .map(|id| id.provider().to_string())
                    .unwrap_or_else(|_| self.state.auth_state.provider().to_string());
                self.state.model = model.clone();
                if let Ok(refreshed) = crate::config::load_effective_provider_selection(
                    self.config.paths.clone(),
                    &provider,
                    &model,
                ) {
                    self.state.auth_state = refreshed.auth_state();
                    self.state.config = Some(refreshed.clone());
                    self.config.provider = refreshed.provider.clone();
                    self.config.model = refreshed.model.clone();
                    self.config.auth = refreshed.auth.clone();
                    self.config.api_key = refreshed.api_key.clone();
                    self.config.custom_providers = refreshed.custom_providers.clone();
                    self.config.thinking_level = refreshed.thinking_level;
                }
                ui_state.provider = provider.clone();
                ui_state.provider_ready = self.state.auth_state.is_ready();
                ui_state.model = model.clone();
                ui_state.refresh_thinking_levels(self.config.thinking_level);
                let context_window = crate::model_catalog::cached_model_context_window(
                    &self.config.paths,
                    &provider,
                    &model,
                )
                .unwrap_or_else(|| {
                    crate::config::load_context_budget(&self.config)
                        .map(|budget| budget.max_tokens)
                        .unwrap_or_else(|_| crate::context::ContextBudget::default().max_tokens)
                });
                ui_state.update_context_window(context_window);
                ui_state.status = format!("model switched to {provider}/{model}");
                if let Some(notice) = notice {
                    ui_state.status.push_str(&format!(" ({notice})"));
                }
            }
            Err(error) => {
                let _ = record_session_event(
                    self.state.current_session.as_ref(),
                    &self.state.cwd,
                    "diagnostic",
                    serde_json::json!({"level":"error", "message": error}),
                );
                let _ = send_critical(&self.events, TuiEvent::Error(error));
            }
        }
    }

    fn open_model_picker(&mut self, ui_state: &mut state::MissionControlState) {
        ui_state.status = "loading model catalogs…".to_string();
        let paths = self.config.paths.clone();
        let sender = self.events.clone();
        thread::spawn(move || {
            let agg = crate::model_catalog::load_aggregated_catalog(
                &paths,
                crate::model_catalog::CachePreference::AllowStale,
            );
            let notice = if agg.notices.is_empty() {
                None
            } else {
                Some(agg.notices.join("; "))
            };
            let result = Ok(crate::model_catalog::CatalogForUi {
                entries: agg.entries,
                stale: false,
                notice,
            });
            let _ = send_critical(&sender, TuiEvent::ModelCatalog(result));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_autocomplete_candidates_use_enabled_skill_discovery_and_refresh_in_place() {
        let mut enabled = SkillDiscovery::default();
        enabled.skills.insert(
            "rust-dev".to_string(),
            crate::skills::Skill {
                name: "rust-dev".to_string(),
                path: PathBuf::from("/tmp/rust-dev/SKILL.md"),
                frontmatter: Default::default(),
                body: String::new(),
            },
        );
        let mut candidates = vec![
            state::AutocompleteCandidate::slash_command("skills", "manage skills"),
            state::AutocompleteCandidate::file_tag("src/lib.rs"),
            state::AutocompleteCandidate::skill_tag("disabled-skill"),
        ];

        refresh_skill_autocomplete_candidates(&mut candidates, &enabled);

        assert!(candidates.iter().any(|candidate| {
            candidate.kind == state::AutocompleteKind::SlashCommand && candidate.name == "skills"
        }));
        assert!(candidates.iter().any(|candidate| {
            candidate.kind == state::AutocompleteKind::FileTag && candidate.name == "src/lib.rs"
        }));
        assert!(!candidates
            .iter()
            .any(|candidate| candidate.name == "disabled-skill"));
        assert!(candidates.iter().any(|candidate| {
            candidate.kind == state::AutocompleteKind::SkillTag && candidate.name == "rust-dev"
        }));
    }

    #[test]
    fn primary_agent_startup_diagnostics_include_sanitized_actionable_details() {
        let mut state = state::MissionControlState::default();
        let diagnostics = vec![crate::primary_agents::PrimaryAgentProfileDiagnostic {
            id: Some("bad".to_string()),
            path: Some(PathBuf::from("bad.md")),
            message:
                "skipping primary agent profile: frontmatter field 'name' must be a YAML string"
                    .to_string(),
        }];

        record_primary_agent_startup_diagnostics(&mut state, &diagnostics);

        let transcript = state.transcript_visual_text();
        assert_eq!(
            state.status,
            "1 primary agent profile diagnostic(s); invalid profiles skipped"
        );
        assert!(transcript.contains("profile=bad.md"), "{transcript}");
        assert!(
            transcript.contains("frontmatter field 'name' must be a YAML string"),
            "{transcript}"
        );
    }

    #[test]
    fn primary_agent_startup_diagnostics_redact_secret_like_details() {
        let mut state = state::MissionControlState::default();
        let diagnostics = vec![crate::primary_agents::PrimaryAgentProfileDiagnostic {
            id: Some("OPENAI_TOKEN".to_string()),
            path: Some(PathBuf::from("sk-secret.md")),
            message: "sk-secret body text must not leak".to_string(),
        }];

        record_primary_agent_startup_diagnostics(&mut state, &diagnostics);

        let transcript = state.transcript_visual_text();
        assert!(transcript.contains("profile=<redacted>"), "{transcript}");
        assert!(transcript.contains("reason=<redacted>"), "{transcript}");
        assert!(!transcript.contains("sk-secret"), "{transcript}");
        assert!(!transcript.contains("body text"), "{transcript}");
    }

    fn profile(id: &str, name: &str, prompt: &str) -> crate::primary_agents::PrimaryAgentProfile {
        crate::primary_agents::PrimaryAgentProfile {
            id: id.to_string(),
            name: name.to_string(),
            description: String::new(),
            path: PathBuf::from(format!("{id}.md")),
            prompt: prompt.to_string(),
        }
    }

    #[test]
    fn persisted_primary_agent_resolution_accepts_absent_and_valid_ids() {
        let mut profiles = std::collections::BTreeMap::new();
        profiles.insert("tars".to_string(), profile("tars", "TARS", "body"));

        let absent = resolve_persisted_primary_agent_selection(None, &profiles);
        assert_eq!(absent.selected_id, None);
        assert!(absent.diagnostics.is_empty());

        let valid = resolve_persisted_primary_agent_selection(Some("tars"), &profiles);
        assert_eq!(valid.selected_id.as_deref(), Some("tars"));
        assert!(valid.diagnostics.is_empty());
    }

    #[test]
    fn persisted_primary_agent_resolution_warns_for_malformed_or_unknown_ids() {
        let profiles = std::collections::BTreeMap::new();

        let malformed = resolve_persisted_primary_agent_selection(Some("bad/token"), &profiles);
        assert_eq!(malformed.selected_id, None);
        assert_eq!(malformed.diagnostics.len(), 1);
        assert!(malformed.diagnostics[0].message.contains("invalid"));
        assert!(!malformed.diagnostics[0].message.contains("prompt body"));

        let unknown = resolve_persisted_primary_agent_selection(Some("missing"), &profiles);
        assert_eq!(unknown.selected_id, None);
        assert_eq!(unknown.diagnostics.len(), 1);
        assert!(unknown.diagnostics[0].message.contains("unavailable"));
    }

    fn test_paths(root: &std::path::Path) -> crate::config::McPaths {
        crate::config::McPaths {
            root: root.join("mc"),
            cache: root.join("mc/cache"),
            state: root.join("mc/state"),
            sessions: root.join("mc/sessions"),
            skills: root.join("mc/skills"),
            prompts: root.join("mc/prompts"),
            subagents: root.join("mc/subagents"),
            primary_agents: root.join("mc/primary-agents"),
            user_agents: root.join("mc/agents"),
            settings_file: root.join("mc/settings.json"),
            auth_file: root.join("mc/auth.json"),
        }
    }

    fn test_app(temp: &tempfile::TempDir, sender: Sender<TuiEvent>) -> MissionControlApp {
        test_app_with_active_session(temp, sender, None)
    }

    fn test_app_with_active_session(
        temp: &tempfile::TempDir,
        sender: Sender<TuiEvent>,
        active_session: Option<Session>,
    ) -> MissionControlApp {
        MissionControlApp::new(
            TuiSessionConfig {
                config: EffectiveConfig {
                    provider: Some("openai".to_string()),
                    model: Some("test-model".to_string()),
                    no_color: false,
                    file_autocomplete_respects_gitignore: true,
                    custom_providers: std::collections::BTreeMap::new(),
                    thinking_level: crate::thinking::ThinkingLevel::Default,
                    api_key: None,
                    auth: None,
                    paths: test_paths(temp.path()),
                },
                instructions: Vec::new(),
                discovered_skills: SkillDiscovery::default(),
                skills: SkillDiscovery::default(),
                commands: CommandRegistry::default(),
                manager: SessionManager::new(temp.path().join("sessions")),
                active_session,
                cwd: temp.path().to_path_buf(),
            },
            sender,
        )
    }

    fn write_codex_auth(paths: &crate::config::McPaths) {
        let mut auth = crate::config::Auth::default();
        auth.providers.insert(
            crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            crate::config::AuthProviderRecord::OAuth {
                access: "access".into(),
                refresh: Some("refresh".into()),
                expires: None,
                account_id: Some("acct".into()),
            },
        );
        crate::config::write_auth(paths, &auth).unwrap();
    }

    fn ready_codex_app(temp: &tempfile::TempDir, sender: Sender<TuiEvent>) -> MissionControlApp {
        let mut app = test_app(temp, sender);
        app.config.provider = Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string());
        app.config.auth = Some(crate::config::ProviderCredential::OAuth {
            access: "access".into(),
            account_id: Some("acct".into()),
        });
        app.state.config = Some(app.config.clone());
        app.state.auth_state = crate::config::AuthState::Ready {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            credential: crate::config::ProviderCredential::OAuth {
                access: "access".into(),
                account_id: Some("acct".into()),
            },
        };
        write_codex_auth(&app.config.paths);
        app
    }

    #[test]
    fn primary_agent_selection_persistence_writes_id_and_none() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(1);
        let mut app = test_app(&temp, sender);
        let mut state = state::MissionControlState::default();

        app.persist_primary_agent_selection(Some("tars"), &mut state);
        assert_eq!(state.status, "primary agent selected: tars");
        assert_eq!(
            crate::config::selected_primary_agent(&app.config.paths)
                .unwrap()
                .as_deref(),
            Some("tars")
        );

        app.persist_primary_agent_selection(None, &mut state);
        assert_eq!(state.status, "primary agent selection cleared");
        assert_eq!(
            crate::config::selected_primary_agent(&app.config.paths).unwrap(),
            None
        );
        let raw: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(&app.config.paths.settings_file).unwrap(),
        )
        .unwrap();
        assert_eq!(raw["selected_primary_agent"], serde_json::Value::Null);
    }

    #[test]
    fn primary_agent_selection_persistence_reports_invalid_id_without_write() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(1);
        let mut app = test_app(&temp, sender);
        let mut state = state::MissionControlState::default();

        app.persist_primary_agent_selection(Some("bad/id"), &mut state);
        assert!(
            state
                .status
                .contains("failed to save primary agent selection"),
            "{}",
            state.status
        );
        assert!(!app.config.paths.settings_file.exists());
    }

    #[test]
    fn startup_update_check_sends_available_event_without_network() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        let handle = spawn_startup_update_check(sender, || {
            UpdateCheckResult::Available(crate::update_check::UpdateNotice {
                tag: "v0.9.1".to_string(),
                version: "0.9.1".to_string(),
                command: crate::update_check::install_command_for_tag("v0.9.1"),
            })
        });
        handle.join().unwrap();
        let event = receiver.try_recv().unwrap();
        assert!(matches!(
            event,
            TuiEvent::UpdateCheck(UpdateCheckResult::Available(crate::update_check::UpdateNotice { ref tag, .. })) if tag == "v0.9.1"
        ));
    }

    #[test]
    fn startup_update_check_does_not_send_up_to_date_or_failure_events() {
        let (sender, receiver) = bounded::<TuiEvent>(2);
        spawn_startup_update_check(sender.clone(), || UpdateCheckResult::UpToDate)
            .join()
            .unwrap();
        spawn_startup_update_check(sender, || {
            UpdateCheckResult::Failed("sanitized".to_string())
        })
        .join()
        .unwrap();
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn update_check_event_sets_display_only_notice() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        sender
            .send(TuiEvent::UpdateCheck(UpdateCheckResult::Available(
                crate::update_check::UpdateNotice {
                    tag: "v0.9.1".to_string(),
                    version: "0.9.1".to_string(),
                    command: crate::update_check::install_command_for_tag("v0.9.1"),
                },
            )))
            .unwrap();
        let mut state = state::MissionControlState::default();

        let result = drain_tui_events(&receiver, &mut state);

        assert!(result.changed);
        let notice = state.update_notice.as_deref().unwrap();
        assert!(notice.contains("Update available: v0.9.1"), "{notice}");
        assert!(notice.contains("--tag v0.9.1 --locked --force"), "{notice}");
        assert_eq!(state.status, notice);
        assert!(state.toast.is_some());
        assert!(state.transcript.is_empty());
    }

    #[test]
    fn best_effort_drops_when_channel_is_full() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        sender.send(TuiEvent::Done).unwrap();
        send_best_effort(&sender, TuiEvent::Error("drop".to_string()));
        assert!(matches!(receiver.recv().unwrap(), TuiEvent::Done));
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn critical_reports_saturation_without_deadlock() {
        let (sender, _receiver) = bounded::<TuiEvent>(1);
        sender.send(TuiEvent::Done).unwrap();
        let error = send_critical(&sender, TuiEvent::Done)
            .unwrap_err()
            .to_string();
        assert!(error.contains("tui event channel blocked or closed"));
    }

    #[test]
    fn input_poll_interval_keeps_output_latency_bounded() {
        assert!(LOW_LATENCY_EVENT_POLL_INTERVAL <= Duration::from_millis(10));
    }

    #[test]
    fn drain_tui_events_applies_all_pending_events() {
        let (sender, receiver) = bounded::<TuiEvent>(8);
        sender
            .send(TuiEvent::Output(
                crate::output::OutputEvent::AssistantDelta {
                    text: "fast".to_string(),
                },
            ))
            .unwrap();
        sender
            .send(TuiEvent::Output(
                crate::output::OutputEvent::AssistantComplete {
                    text: "fast enough".to_string(),
                },
            ))
            .unwrap();
        sender
            .send(TuiEvent::Error("running prompt…".to_string()))
            .unwrap();
        sender.send(TuiEvent::Done).unwrap();

        let mut state = state::MissionControlState::default();
        let result = drain_tui_events(&receiver, &mut state);
        assert!(result.changed);
        assert!(!result.run_finished);
        assert_eq!(state.transcript, vec!["assistant: fast enough".to_string()]);
        assert_eq!(state.status, "run complete");
        assert!(receiver.try_recv().is_err());
        assert_eq!(
            drain_tui_events(&receiver, &mut state),
            DrainResult::default()
        );
    }

    #[test]
    fn drain_tui_events_reports_run_finished_without_overwriting_status() {
        let (sender, receiver) = bounded::<TuiEvent>(2);
        sender.send(TuiEvent::Error("failed".to_string())).unwrap();
        sender.send(TuiEvent::RunFinished).unwrap();

        let mut state = state::MissionControlState::default();
        let result = drain_tui_events(&receiver, &mut state);

        assert!(result.changed);
        assert!(result.run_finished);
        assert_eq!(state.status, "failed");
    }

    #[test]
    fn drain_tui_events_records_canceled_prompt_without_error_event() {
        let (sender, receiver) = bounded::<TuiEvent>(2);
        sender
            .send(TuiEvent::RunCanceled {
                prompt: "inspect repo".to_string(),
            })
            .unwrap();
        sender.send(TuiEvent::RunFinished).unwrap();

        let mut state = state::MissionControlState::default();
        state.start_running_prompt("inspect repo".to_string());
        let result = drain_tui_events(&receiver, &mut state);

        assert!(result.changed);
        assert!(result.run_finished);
        assert_eq!(state.status, "canceled: inspect repo");
        assert_eq!(state.transcript, vec!["canceled: inspect repo".to_string()]);
        assert!(state.running_prompt.is_none());
    }

    #[test]
    fn provider_ready_stays_false_when_login_finishes_for_non_active_provider() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        sender
            .send(TuiEvent::LoginFinished {
                provider_id: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
                result: Ok("OpenAI Codex configured".to_string()),
            })
            .unwrap();

        let mut state = state::MissionControlState {
            provider: "openai".to_string(),
            provider_ready: false,
            ..Default::default()
        };
        state.start_active_login(crate::providers::OPENAI_CODEX_PROVIDER.to_string());

        let result = drain_tui_events(&receiver, &mut state);

        assert!(result.changed);
        assert!(!state.provider_ready);
        assert!(state.active_login.is_none());
        assert_eq!(state.status, "OpenAI Codex configured");
    }

    #[test]
    fn provider_ready_becomes_false_when_refresh_fails_before_prompt_run() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.state.auth_state = crate::config::AuthState::Ready {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            credential: crate::config::ProviderCredential::OAuth {
                access: "expired-token".to_string(),
                account_id: Some("acct".to_string()),
            },
        };
        let mut ui_state = state::MissionControlState {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            model: "test-model".to_string(),
            provider_ready: true,
            ..Default::default()
        };

        app.submit("hello".to_string(), &mut ui_state, &receiver);

        assert!(!ui_state.provider_ready);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message)
                if message.starts_with("openai-codex credential refresh failed:")
                    && message.ends_with("; run /login openai-codex")
        ));
        assert!(receiver.try_recv().is_err());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
    }

    #[test]
    fn slash_command_recognizers_use_command_token_after_trim() {
        assert_eq!(slash_command_token("/new"), Some("/new"));
        assert_eq!(slash_command_token("  /new please  "), Some("/new"));
        assert_eq!(slash_command_token("/new\ntext"), Some("/new"));
        assert_eq!(slash_command_token("not /new"), None);
        assert!(is_new_session_command("/new"));
        assert!(is_new_session_command("  /new  "));
        assert!(is_new_session_command("/new please"));
        assert!(is_new_session_command("/new\ntext"));
        assert!(!is_new_session_command("/new-session"));
        assert!(!is_new_session_command("/model"));
        assert!(is_quit_command(" /quit "));
        assert!(is_quit_command(" /quit now "));
    }

    #[test]
    fn unsupported_slash_command_recognizer_treats_all_builtins_as_supported() {
        for command in BuiltInCommand::ALL {
            let prompt = format!(" /{} ignored ", command.name());
            assert_eq!(unsupported_slash_command(&prompt), None, "{prompt}");
            assert!(
                !matches!(
                    tui_submit_command(&prompt),
                    TuiSubmitCommand::Unsupported(_)
                ),
                "{prompt}"
            );
        }
    }

    #[test]
    fn unsupported_slash_command_recognizer_keeps_new_model_skills_system_prompt_and_quit_tokens() {
        assert_eq!(unsupported_slash_command("/model gpt-next"), None);
        assert_eq!(unsupported_slash_command("/skills"), None);
        assert_eq!(unsupported_slash_command("/system-prompt"), None);
        assert_eq!(unsupported_slash_command("/system-prompt ignored"), None);
        assert_eq!(
            unsupported_slash_command("/skill:review"),
            Some("/skill:review")
        );
        assert_eq!(
            unsupported_slash_command("  /missing arg  "),
            Some("/missing")
        );
        assert_eq!(unsupported_slash_command("/new"), None);
        assert_eq!(unsupported_slash_command("/new extra"), None);
        assert_eq!(unsupported_slash_command("/quit"), None);
        assert_eq!(unsupported_slash_command("/quit extra"), None);
        assert_eq!(unsupported_slash_command("hello"), None);
    }

    #[test]
    fn submit_idle_only_commands_reject_while_provider_run_active() {
        let cases = [
            ("/login", "cannot start login while a prompt is running"),
            ("/logout", "cannot logout while a prompt is running"),
            ("/model", "cannot change model while a prompt is running"),
            ("/skills", "cannot manage skills while a prompt is running"),
            (
                "/sessions",
                "cannot switch sessions while a prompt is running",
            ),
            (
                "/new",
                "cannot start a new session while a prompt is running",
            ),
        ];

        for (prompt, expected) in cases {
            let temp = tempfile::TempDir::new().unwrap();
            let (sender, receiver) = bounded::<TuiEvent>(4);
            let mut app = test_app(&temp, sender);
            app.active_run = true;
            let mut ui_state = state::MissionControlState::default();

            app.submit(prompt.to_string(), &mut ui_state, &receiver);

            assert!(matches!(
                receiver.try_recv().unwrap(),
                TuiEvent::Error(message) if message == expected
            ));
            assert!(receiver.try_recv().is_err());
            assert!(app.worker.is_none());
            assert!(app.active_run, "{prompt}");
        }
    }

    #[test]
    fn submit_system_prompt_and_quit_preserve_active_run_bypass_behavior() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        let mut ui_state = state::MissionControlState::default();

        app.submit("/system-prompt".to_string(), &mut ui_state, &receiver);

        assert!(ui_state.system_prompt_modal_visible());
        assert!(app.active_run);
        assert!(app.worker.is_none());
        assert!(receiver.try_recv().is_err());

        app.submit("/quit".to_string(), &mut ui_state, &receiver);

        assert!(app.active_run);
        assert!(app.worker.is_none());
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn submit_system_prompt_opens_modal_without_worker_or_session_event() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let session = SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        let mut app = test_app_with_active_session(&temp, sender, Some(session.clone()));
        fs::create_dir_all(&app.config.paths.subagents).unwrap();
        fs::write(
            app.config.paths.subagents.join("reviewer.md"),
            "---\nname: Reviewer\ndescription: Code review\n---\nSECRET REVIEW PROMPT\n",
        )
        .unwrap();
        let mut ui_state = state::MissionControlState {
            input: "preserved draft".to_string(),
            prompt_cursor: "preserved draft".len(),
            transcript: vec!["existing transcript".to_string()],
            detail_scroll: 3,
            model: "test-model".to_string(),
            provider_ready: false,
            ..Default::default()
        };

        app.submit("/system-prompt".to_string(), &mut ui_state, &receiver);

        let modal = ui_state.system_prompt_modal.as_ref().unwrap();
        assert!(!modal.content.trim().is_empty());
        assert!(modal.content.contains("Available built-in tools:"));
        assert!(modal.content.contains("## Subagent identities"));
        assert!(modal.content.contains("- `reviewer` — Code review"));
        let tools_index = modal.content.find("Available built-in tools:").unwrap();
        let subagents_index = modal.content.find("## Subagent identities").unwrap();
        let skills_index = modal.content.find("Available discovered skills").unwrap();
        let instructions_index = modal
            .content
            .find("No AGENTS.md instruction files")
            .unwrap();
        assert!(tools_index < subagents_index);
        assert!(subagents_index < skills_index);
        assert!(skills_index < instructions_index);
        assert!(!modal.content.contains("SECRET REVIEW PROMPT"));
        assert_eq!(modal.scroll, 0);
        assert_eq!(ui_state.input, "preserved draft");
        assert_eq!(ui_state.transcript, vec!["existing transcript"]);
        assert_eq!(ui_state.detail_scroll, 3);
        assert!(!app.active_run);
        assert!(app.worker.is_none());
        assert!(receiver.try_recv().is_err());
        assert!(session.read_events().unwrap().is_empty());
    }

    #[test]
    fn drain_stale_tui_events_discards_queued_previous_run_events() {
        let (sender, receiver) = bounded::<TuiEvent>(8);
        sender
            .send(TuiEvent::Output(OutputEvent::UserPrompt {
                text: "old".to_string(),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Activity(ActivityEvent::Started {
                id: crate::output::ActivityId::new("old-tool"),
                parent_id: None,
                kind: crate::output::ActivityKind::Tool,
                status: crate::output::ActivityStatus::Running,
                metadata: crate::output::ActivityMetadata::new("old tool"),
            }))
            .unwrap();
        sender.send(TuiEvent::Done).unwrap();
        sender.send(TuiEvent::RunFinished).unwrap();

        let result = drain_stale_tui_events(&receiver);

        assert!(result.changed);
        assert!(result.run_finished);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn execute_new_session_command_switches_session_and_resets_ui() {
        let temp = tempfile::TempDir::new().unwrap();
        let mut shell_state = ShellState::new(
            SessionManager::new(temp.path().join("sessions")),
            None,
            temp.path().to_path_buf(),
            "test-model".to_string(),
            crate::config::AuthState::Missing {
                provider: "openai".to_string(),
            },
        );
        let mut ui_state = state::MissionControlState {
            help_scroll: 7,
            ..Default::default()
        };
        ui_state.apply_output_event(&OutputEvent::UserPrompt {
            text: "old".to_string(),
        });
        ui_state.apply_activity_event(ActivityEvent::Started {
            id: crate::output::ActivityId::new("old-tool"),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("old tool"),
        });

        let status = execute_new_session_command(&mut shell_state, &mut ui_state).unwrap();

        let session_id = shell_state.active_session_id().unwrap();
        assert!(status.starts_with("new session: "));
        assert!(status.ends_with(session_id));
        assert!(ui_state.transcript.is_empty());
        assert_eq!(ui_state.selected_activity_text(), "No activity selected.");
        assert!(ui_state.nodes.is_empty());
        assert_eq!(ui_state.help_scroll, 0);
    }

    #[test]
    fn submit_new_rejects_while_provider_run_active() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        let mut ui_state = state::MissionControlState::default();

        app.submit("/new".to_string(), &mut ui_state, &receiver);

        assert!(app.state.current_session.is_none());
        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message)
                if message == "cannot start a new session while a prompt is running"
        ));
    }

    #[test]
    fn submit_new_drains_stale_events_resets_ui_and_creates_no_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(8);
        let mut app = test_app(&temp, sender.clone());
        let mut ui_state = state::MissionControlState {
            help_scroll: 7,
            ..Default::default()
        };
        ui_state.apply_output_event(&OutputEvent::UserPrompt {
            text: "visible old".to_string(),
        });
        ui_state.apply_activity_event(ActivityEvent::Started {
            id: crate::output::ActivityId::new("visible-old-tool"),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("visible old tool"),
        });
        sender
            .send(TuiEvent::Output(OutputEvent::UserPrompt {
                text: "queued old".to_string(),
            }))
            .unwrap();
        sender
            .send(TuiEvent::Activity(ActivityEvent::Started {
                id: crate::output::ActivityId::new("queued-old-tool"),
                parent_id: None,
                kind: crate::output::ActivityKind::Tool,
                status: crate::output::ActivityStatus::Running,
                metadata: crate::output::ActivityMetadata::new("queued old tool"),
            }))
            .unwrap();
        sender.send(TuiEvent::Done).unwrap();
        sender.send(TuiEvent::RunFinished).unwrap();

        app.submit("  /new  ".to_string(), &mut ui_state, &receiver);
        let status = ui_state.status.clone();
        let drain_after_submit = drain_tui_events(&receiver, &mut ui_state);

        assert!(status.starts_with("new session: "));
        assert_eq!(ui_state.status, status);
        assert!(ui_state.transcript.is_empty());
        assert_eq!(ui_state.selected_activity_text(), "No activity selected.");
        assert!(ui_state.nodes.is_empty());
        assert_eq!(ui_state.help_scroll, 0);
        assert!(app.state.current_session.is_some());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert_eq!(drain_after_submit, DrainResult::default());
    }

    #[test]
    fn submit_new_with_args_resets_ui_and_creates_no_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();
        ui_state.apply_output_event(&OutputEvent::UserPrompt {
            text: "old".to_string(),
        });

        app.submit("/new extra".to_string(), &mut ui_state, &receiver);

        assert!(ui_state.status.starts_with("new session: "));
        assert!(ui_state.transcript.is_empty());
        assert!(app.state.current_session.is_some());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert_eq!(
            drain_tui_events(&receiver, &mut ui_state),
            DrainResult::default()
        );
    }

    #[test]
    fn submit_quit_with_args_creates_no_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();

        app.submit("/quit extra".to_string(), &mut ui_state, &receiver);

        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn submit_invalid_model_command_reports_error_and_creates_no_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app_with_active_session(&temp, sender, Some(session.clone()));
        let mut ui_state = state::MissionControlState::default();

        app.submit("/model gpt-next".to_string(), &mut ui_state, &receiver);

        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message) if message == "model id must use provider/model-name format"
        ));
        assert!(receiver.try_recv().is_err());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        let events = session.read_events().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "diagnostic");
        assert_eq!(
            events[0].payload["message"],
            "model id must use provider/model-name format"
        );
    }

    #[test]
    fn submit_model_picker_rejects_fresh_codex_cache_when_active_provider_is_openai() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        crate::model_catalog::write_catalog_cache(
            &app.config.paths,
            crate::providers::OPENAI_CODEX_PROVIDER,
            &[crate::model_catalog::ModelCatalogEntry::new_codex(
                "gpt-next",
            )],
        )
        .unwrap();
        let mut ui_state = state::MissionControlState {
            provider: "openai".to_string(),
            model: "test-model".to_string(),
            ..Default::default()
        };

        app.submit("/model".to_string(), &mut ui_state, &receiver);

        assert!(ui_state.status.contains("loading model catalogs"));
        assert!(ui_state.model_picker.is_none());
        assert_eq!(ui_state.model, "test-model");
        assert!(receiver.try_recv().is_err());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
    }

    #[test]
    fn tui_custom_provider_login_setup_persists_metadata_without_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();

        app.start_login(crate::login::CUSTOM_PROVIDER_LOGIN_ID, &mut ui_state);

        assert!(ui_state.custom_provider_setup.is_some());
        assert!(ui_state.status.contains("custom provider setup"));
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        ui_state.custom_provider_setup.as_mut().unwrap().label = "Local AI".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        ui_state.custom_provider_setup.as_mut().unwrap().base_url =
            "http://localhost:8080/v1".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        ui_state
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .api_key_env_var = "LOCAL_AI_KEY".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);

        assert!(ui_state.custom_provider_setup.is_none());
        assert!(ui_state
            .status
            .contains("Custom provider 'Local AI' (local-ai) configured"));
        let settings = crate::config::read_settings(&app.config.paths).unwrap();
        let provider = settings.custom_providers.get("local-ai").unwrap();
        assert_eq!(provider.label, "Local AI");
        assert_eq!(provider.base_url, "http://localhost:8080/v1");
        assert_eq!(provider.api_key_env_var.as_deref(), Some("LOCAL_AI_KEY"));
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn tui_custom_provider_login_blank_env_var_persists_no_auth_without_export_instruction() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();

        app.start_login(crate::login::CUSTOM_PROVIDER_LOGIN_ID, &mut ui_state);
        ui_state.custom_provider_setup.as_mut().unwrap().label = "Local Llama".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        ui_state.custom_provider_setup.as_mut().unwrap().base_url =
            "http://localhost:11434/v1".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        app.submit_custom_provider_setup_step(&mut ui_state);

        assert!(ui_state.custom_provider_setup.is_none());
        assert!(ui_state.status.contains("API key not required"));
        assert!(!ui_state.status.contains("Set/export"));
        let settings = crate::config::read_settings(&app.config.paths).unwrap();
        let provider = settings.custom_providers.get("local-llama").unwrap();
        assert_eq!(provider.api_key_env_var, None);
    }

    #[test]
    fn tui_duplicate_custom_provider_setup_requires_confirmation_and_cancel_preserves_record() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();
        crate::login::configure_custom_provider(
            &app.config.paths,
            "local-ai",
            "Old Local AI",
            "http://localhost:8080/v1",
            "OLD_LOCAL_AI_KEY",
        )
        .unwrap();

        app.start_login(crate::login::CUSTOM_PROVIDER_LOGIN_ID, &mut ui_state);
        ui_state.custom_provider_setup.as_mut().unwrap().label = "Local AI".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        ui_state.custom_provider_setup.as_mut().unwrap().label = "New Local AI".to_string();
        ui_state.custom_provider_setup.as_mut().unwrap().base_url =
            "http://localhost:9090/v1".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        ui_state
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .api_key_env_var = "NEW_LOCAL_AI_KEY".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);

        let confirmation = ui_state
            .custom_provider_replacement_confirmation
            .as_ref()
            .expect("duplicate custom provider should require replacement confirmation");
        assert_eq!(confirmation.provider_id, "local-ai");
        assert_eq!(confirmation.existing_label, "Old Local AI");
        assert_eq!(confirmation.label, "New Local AI");
        assert!(ui_state.custom_provider_setup.is_some());
        assert!(ui_state.status.contains("already exists"));
        let settings = crate::config::read_settings(&app.config.paths).unwrap();
        let provider = settings.custom_providers.get("local-ai").unwrap();
        assert_eq!(provider.label, "Old Local AI");
        assert_eq!(provider.base_url, "http://localhost:8080/v1");
        assert_eq!(
            provider.api_key_env_var.as_deref(),
            Some("OLD_LOCAL_AI_KEY")
        );

        ui_state.close_custom_provider_replacement_confirmation();
        ui_state.clear_custom_provider_setup();
        ui_state.status =
            "custom provider replacement cancelled; existing provider unchanged".to_string();

        let settings = crate::config::read_settings(&app.config.paths).unwrap();
        let provider = settings.custom_providers.get("local-ai").unwrap();
        assert_eq!(provider.label, "Old Local AI");
        assert_eq!(provider.base_url, "http://localhost:8080/v1");
        assert_eq!(
            provider.api_key_env_var.as_deref(),
            Some("OLD_LOCAL_AI_KEY")
        );
        assert!(ui_state.custom_provider_replacement_confirmation.is_none());
        assert!(ui_state.custom_provider_setup.is_none());
    }

    #[test]
    fn tui_duplicate_custom_provider_setup_confirm_replaces_record() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();
        crate::login::configure_custom_provider(
            &app.config.paths,
            "local-ai",
            "Old Local AI",
            "http://localhost:8080/v1",
            "OLD_LOCAL_AI_KEY",
        )
        .unwrap();

        app.start_login(crate::login::CUSTOM_PROVIDER_LOGIN_ID, &mut ui_state);
        ui_state.custom_provider_setup.as_mut().unwrap().label = "Local AI".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        ui_state.custom_provider_setup.as_mut().unwrap().label = "New Local AI".to_string();
        ui_state.custom_provider_setup.as_mut().unwrap().base_url =
            "http://localhost:9090/v1".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        ui_state
            .custom_provider_setup
            .as_mut()
            .unwrap()
            .api_key_env_var = "NEW_LOCAL_AI_KEY".to_string();
        app.submit_custom_provider_setup_step(&mut ui_state);
        app.confirm_custom_provider_replacement(&mut ui_state);

        assert!(ui_state.custom_provider_replacement_confirmation.is_none());
        assert!(ui_state.custom_provider_setup.is_none());
        let settings = crate::config::read_settings(&app.config.paths).unwrap();
        let provider = settings.custom_providers.get("local-ai").unwrap();
        assert_eq!(provider.label, "New Local AI");
        assert_eq!(provider.base_url, "http://localhost:9090/v1");
        assert_eq!(
            provider.api_key_env_var.as_deref(),
            Some("NEW_LOCAL_AI_KEY")
        );
    }

    #[test]
    fn tui_direct_model_switch_preserves_provider_when_active_provider_is_codex() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.state.auth_state = crate::config::AuthState::Missing {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
        };
        crate::config::write_settings(
            &app.config.paths,
            &crate::config::Settings {
                provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
                model: Some("gpt-old".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        let mut entry = crate::model_catalog::ModelCatalogEntry::new_codex("gpt-next");
        entry.context_window = Some(196_000);
        crate::model_catalog::write_catalog_cache(
            &app.config.paths,
            crate::providers::OPENAI_CODEX_PROVIDER,
            &[entry],
        )
        .unwrap();
        let mut ui_state = state::MissionControlState {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            model: "gpt-old".to_string(),
            context_usage: Some(state::ContextUsageState {
                current_tokens: 12_345,
                max_tokens: 128_000,
            }),
            ..Default::default()
        };

        app.select_model("openai-codex/gpt-next", &mut ui_state);

        assert_eq!(app.state.model, "gpt-next");
        assert_eq!(ui_state.provider, crate::providers::OPENAI_CODEX_PROVIDER);
        assert_eq!(ui_state.model, "gpt-next");
        assert_eq!(
            ui_state.context_usage,
            Some(state::ContextUsageState {
                current_tokens: 12_345,
                max_tokens: 196_000,
            })
        );
        let saved = crate::config::read_settings(&app.config.paths).unwrap();
        assert_eq!(
            saved.provider.as_deref(),
            Some(crate::providers::OPENAI_CODEX_PROVIDER)
        );
        assert_eq!(saved.model.as_deref(), Some("gpt-next"));
    }

    #[test]
    fn tui_direct_model_switch_uses_configured_context_fallback_when_catalog_lacks_metadata() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.state.auth_state = crate::config::AuthState::Missing {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
        };
        crate::config::write_settings(
            &app.config.paths,
            &crate::config::Settings {
                provider: Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string()),
                model: Some("gpt-old".to_string()),
                context: Some(crate::context::ContextBudget {
                    max_tokens: 64_000,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .unwrap();
        crate::model_catalog::write_catalog_cache(
            &app.config.paths,
            crate::providers::OPENAI_CODEX_PROVIDER,
            &[crate::model_catalog::ModelCatalogEntry::new_codex(
                "gpt-next",
            )],
        )
        .unwrap();
        let mut ui_state = state::MissionControlState {
            provider: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            model: "gpt-old".to_string(),
            context_usage: Some(state::ContextUsageState {
                current_tokens: 12_345,
                max_tokens: 128_000,
            }),
            ..Default::default()
        };

        app.select_model("openai-codex/gpt-next", &mut ui_state);

        assert_eq!(
            ui_state.context_usage,
            Some(state::ContextUsageState {
                current_tokens: 12_345,
                max_tokens: 64_000,
            })
        );
    }

    #[test]
    fn submit_unknown_skill_slash_command_reports_error_and_creates_no_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();

        app.submit("/skill:review".to_string(), &mut ui_state, &receiver);

        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message) if message == "unknown command: /skill:review"
        ));
        assert!(receiver.try_recv().is_err());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
    }

    #[test]
    fn system_prompt_modal_mouse_wheel_scrolls_content_and_blocks_fallthrough() {
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let mut state = state::MissionControlState::default();
        for line in 0..30 {
            state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
                text: format!("transcript line {line}"),
            });
        }
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: crate::output::ActivityId::new("tool-1"),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("long detail"),
        });
        state.apply_activity_event(crate::output::ActivityEvent::Delta {
            id: crate::output::ActivityId::new("tool-1"),
            preview: (0..20)
                .map(|line| format!("detail line {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
        });
        state.input = "x".repeat(1000);
        state.open_system_prompt_modal(
            (0..40)
                .map(|line| format!("system prompt line {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        let modal_content = render::system_prompt_text_area(area).unwrap();

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: modal_content.x + modal_content.width / 2,
                row: modal_content.y + modal_content.height / 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(
            state.system_prompt_render_scroll(modal_content.height, modal_content.width.max(1)),
            state::MOUSE_WHEEL_SCROLL_ROWS
        );
        assert_eq!(state.transcript_scroll, 0);
        assert_eq!(state.prompt_scroll, 0);
        assert_eq!(state.activity_scroll, 0);
        assert_eq!(state.detail_scroll, 0);
        assert_eq!(state.help_scroll, 0);

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: modal_content.x + modal_content.width / 2,
                row: modal_content.y + modal_content.height / 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(
            state.system_prompt_render_scroll(modal_content.height, modal_content.width.max(1)),
            0
        );

        let before = (
            state.transcript_scroll,
            state.prompt_scroll,
            state.activity_scroll,
            state.detail_scroll,
            state.help_scroll,
            state.system_prompt_render_scroll(modal_content.height, modal_content.width.max(1)),
        );
        assert!(!handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: 1,
                row: 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(
            before,
            (
                state.transcript_scroll,
                state.prompt_scroll,
                state.activity_scroll,
                state.detail_scroll,
                state.help_scroll,
                state.system_prompt_render_scroll(modal_content.height, modal_content.width.max(1)),
            )
        );
    }

    #[test]
    fn mouse_wheel_scrolls_hovered_scrollable_pane() {
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let mut state = state::MissionControlState::default();
        for line in 0..30 {
            state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
                text: format!("line {line}"),
            });
        }
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: crate::output::ActivityId::new("tool-1"),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("long detail"),
        });
        state.apply_activity_event(crate::output::ActivityEvent::Delta {
            id: crate::output::ActivityId::new("tool-1"),
            preview: (0..20)
                .map(|line| format!("detail line {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
        });

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: 61,
                row: 18,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.detail_scroll, state::MOUSE_WHEEL_SCROLL_ROWS);

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: 61,
                row: 18,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.detail_scroll, 0);
        assert!(!handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: 61,
                row: 18,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));

        for index in 0..20 {
            state.apply_activity_event(crate::output::ActivityEvent::Started {
                id: crate::output::ActivityId::new(format!("tree-{index}")),
                parent_id: None,
                kind: crate::output::ActivityKind::Tool,
                status: crate::output::ActivityStatus::Running,
                metadata: crate::output::ActivityMetadata::new(format!("tree item {index}")),
            });
        }
        state.selected = 0;
        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: 61,
                row: 4,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.activity_scroll, state::MOUSE_WHEEL_SCROLL_ROWS);
        assert_eq!(state.selected, usize::from(state::MOUSE_WHEEL_SCROLL_ROWS));
        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: 61,
                row: 4,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.activity_scroll, 0);

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: 1,
                row: 4,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.transcript_scroll, state::MOUSE_WHEEL_SCROLL_ROWS);

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: 1,
                row: 4,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.transcript_scroll, 0);
        assert!(!handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: 1,
                row: 4,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));

        state.input = "x".repeat(1000);
        state.prompt_cursor = 0;
        let layout = render::layout_for(area, &state);
        let prompt = layout.pane_area(render::TuiPane::Prompt).unwrap();
        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: prompt.x + 1,
                row: prompt.y + 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.prompt_scroll, state::MOUSE_WHEEL_SCROLL_ROWS);
        assert_eq!(state.prompt_cursor, 0);
        assert_eq!(state.detail_scroll, 0);
        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: prompt.x + 1,
                row: prompt.y + 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.prompt_scroll, 0);

        state.show_help = true;
        let help = render::layout_for(area, &state)
            .pane_area(render::TuiPane::Help)
            .unwrap();
        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: help.x + help.width / 2,
                row: help.y + help.height / 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.help_scroll, state::MOUSE_WHEEL_SCROLL_ROWS);
        assert_eq!(state.transcript_scroll, 0);
        assert_eq!(state.activity_scroll, 0);
        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: help.x + help.width / 2,
                row: help.y + help.height / 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.help_scroll, 0);

        assert!(!handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: 99,
                row: 29,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
    }

    #[test]
    fn mouse_activity_tree_click_selects_and_second_click_toggles() {
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let mut state = state::MissionControlState {
            focus_input: true,
            ..Default::default()
        };
        let parent = crate::output::ActivityId::new("parent");
        let child = crate::output::ActivityId::new("child");
        let sibling = crate::output::ActivityId::new("sibling");
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: parent.clone(),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("parent item"),
        });
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: child,
            parent_id: Some(parent.clone()),
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("child item"),
        });
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: sibling.clone(),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("sibling item"),
        });

        let tree = render::layout_for(area, &state)
            .pane_area(render::TuiPane::ActivityTree)
            .unwrap();
        let text = render::content_text_area_for_pane(render::TuiPane::ActivityTree, tree);

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x,
                row: text.y + 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert!(!state.focus_input);
        assert_eq!(state.selected_activity_id(), Some(sibling.clone()));
        assert!(state.expanded.contains(&parent));

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.selected_activity_id(), Some(parent.clone()));
        assert!(state.expanded.contains(&parent));

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.selected_activity_id(), Some(parent.clone()));
        assert!(!state.expanded.contains(&parent));

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.selected_activity_id(), Some(parent.clone()));
        assert!(state.expanded.contains(&parent));
    }

    #[test]
    fn mouse_prompt_drag_returns_copy_and_up_without_down_does_not() {
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let mut state = state::MissionControlState {
            input: "hello world".to_string(),
            focus_input: true,
            ..Default::default()
        };
        let prompt = render::layout_for(area, &state)
            .pane_area(render::TuiPane::Prompt)
            .unwrap();
        let text = render::content_text_area_for_pane(render::TuiPane::Prompt, prompt);

        let no_down = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
                column: text.x + 1,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        assert_eq!(no_down.copy, None);
        assert_eq!(state.prompt_cursor, 1);

        handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
                column: text.x + 6,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        let copied = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
                column: text.x + 6,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        assert_eq!(copied.copy.as_deref(), Some("hello"));
        assert!(state.selection.is_none());
    }

    struct FakeClipboard {
        result: anyhow::Result<()>,
        calls: usize,
    }

    impl clipboard::ClipboardWriter for FakeClipboard {
        fn copy(&mut self, _text: &str) -> anyhow::Result<()> {
            self.calls += 1;
            self.result
                .as_ref()
                .map(|_| ())
                .map_err(|error| anyhow::anyhow!(error.to_string()))
        }
    }

    #[test]
    fn copy_request_updates_toast_for_success_failure_and_empty() {
        let now = Instant::now();
        let mut state = state::MissionControlState::default();
        let mut ok = FakeClipboard {
            result: Ok(()),
            calls: 0,
        };
        assert!(apply_copy_request("text", &mut state, &mut ok, now));
        assert_eq!(ok.calls, 1);
        assert_eq!(state.toast.as_ref().unwrap().message, "Copied to clipboard");

        let mut failed = FakeClipboard {
            result: Err(anyhow::anyhow!("no clipboard")),
            calls: 0,
        };
        assert!(apply_copy_request("text", &mut state, &mut failed, now));
        assert_eq!(failed.calls, 1);
        assert_eq!(
            state.toast.as_ref().unwrap().message,
            "Clipboard copy failed"
        );

        assert!(!apply_copy_request("", &mut state, &mut failed, now));
        assert_eq!(failed.calls, 1);
    }

    #[test]
    fn mouse_transcript_drag_copies_visible_text_without_soft_wrap_newline() {
        let area = ratatui::layout::Rect::new(0, 0, 80, 24);
        let mut state = state::MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
            text: "abcdef ghij".to_string(),
        });
        let transcript = render::layout_for(area, &state)
            .pane_area(render::TuiPane::Transcript)
            .unwrap();
        let text = render::content_text_area_for_pane(render::TuiPane::Transcript, transcript);

        handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x + 2,
                row: text.y + 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
                column: text.x + 8,
                row: text.y + 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        let copied = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
                column: text.x + 8,
                row: text.y + 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        assert_eq!(copied.copy.as_deref(), Some("abcdef"));
    }

    #[test]
    fn mouse_transcript_word_wrap_selection_keeps_spaces_and_no_soft_newline() {
        let area = ratatui::layout::Rect::new(0, 0, 32, 40);
        let mut state = state::MissionControlState {
            transcript: vec!["assistant: alpha beta supercalifragilistic".to_string()],
            ..Default::default()
        };
        let transcript = render::layout_for(area, &state)
            .pane_area(render::TuiPane::Transcript)
            .unwrap();
        let text = render::content_text_area_for_pane(render::TuiPane::Transcript, transcript);
        handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x + 2,
                row: text.y + 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
                column: text.x + 4,
                row: text.y + 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        let copied = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
                column: text.x + 4,
                row: text.y + 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );

        assert_eq!(copied.copy.as_deref(), Some("alpha beta supe"));
    }

    #[test]
    fn submit_decision_characterizes_empty_active_and_normal_prompts() {
        assert_eq!(submit_decision(false, "   \t"), SubmitDecision::IgnoreEmpty);
        assert_eq!(
            submit_decision(true, "next prompt"),
            SubmitDecision::RejectActive
        );
        assert_eq!(
            submit_decision(false, "next prompt"),
            SubmitDecision::Accept
        );
    }

    #[test]
    fn submit_decision_rejects_while_run_active() {
        assert_eq!(submit_decision(true, "next"), SubmitDecision::RejectActive);
    }

    #[test]
    fn submit_decision_accepts_after_run_finished() {
        let (sender, receiver) = bounded::<TuiEvent>(2);
        sender.send(TuiEvent::RunFinished).unwrap();
        let mut state = state::MissionControlState::default();
        assert!(drain_tui_events(&receiver, &mut state).run_finished);
        assert_eq!(submit_decision(false, "next"), SubmitDecision::Accept);
    }

    #[test]
    fn worker_handle_is_joined_after_run_finished() {
        let temp = tempfile::TempDir::new().unwrap();
        let paths = crate::config::McPaths {
            root: temp.path().join("mc"),
            cache: temp.path().join("mc/cache"),
            state: temp.path().join("mc/state"),
            sessions: temp.path().join("mc/sessions"),
            skills: temp.path().join("mc/skills"),
            prompts: temp.path().join("mc/prompts"),
            subagents: temp.path().join("mc/subagents"),
            primary_agents: temp.path().join("mc/primary-agents"),
            user_agents: temp.path().join("mc/agents"),
            settings_file: temp.path().join("mc/settings.json"),
            auth_file: temp.path().join("mc/auth.json"),
        };
        let (sender, _receiver) = bounded::<TuiEvent>(2);
        let mut app = MissionControlApp::new(
            TuiSessionConfig {
                config: EffectiveConfig {
                    provider: Some("openai".to_string()),
                    model: Some("test-model".to_string()),
                    no_color: false,
                    file_autocomplete_respects_gitignore: true,
                    custom_providers: std::collections::BTreeMap::new(),
                    thinking_level: crate::thinking::ThinkingLevel::Default,
                    api_key: None,
                    auth: None,
                    paths,
                },
                instructions: Vec::new(),
                discovered_skills: SkillDiscovery::default(),
                skills: SkillDiscovery::default(),
                commands: CommandRegistry::default(),
                manager: SessionManager::new(temp.path().join("sessions")),
                active_session: None,
                cwd: temp.path().to_path_buf(),
            },
            sender,
        );
        app.active_run = true;
        app.worker = Some(WorkerState {
            handle: thread::spawn(|| {}),
            cancel: Arc::new(AtomicBool::new(false)),
            login_manual: None,
        });
        while !app.worker.as_ref().unwrap().handle.is_finished() {
            thread::yield_now();
        }

        app.join_completed_worker();

        assert!(!app.active_run);
        assert!(app.worker.is_none());
    }

    #[test]
    fn submit_decision_rejects_concurrent_prompt_but_keeps_input_available() {
        assert_eq!(submit_decision(false, "hello"), SubmitDecision::Accept);
        assert_eq!(submit_decision(false, "   "), SubmitDecision::IgnoreEmpty);
        assert_eq!(submit_decision(true, "next"), SubmitDecision::RejectActive);
    }

    #[test]
    fn tui_autocomplete_includes_supported_commands() {
        let registry = CommandRegistry::mvp();

        let candidates = tui_autocomplete_candidates(&registry);
        let names = candidates
            .iter()
            .map(|candidate| candidate.name.as_str())
            .collect::<Vec<_>>();

        assert_eq!(
            names,
            vec![
                "login",
                "logout",
                "model",
                "new",
                "quit",
                "sessions",
                "skills",
                "system-prompt"
            ]
        );
        assert!(names.contains(&"model"));
        assert!(names.contains(&"login"));
        assert!(names.contains(&"sessions"));
        assert!(names.contains(&"system-prompt"));
        assert!(candidates
            .iter()
            .all(|candidate| candidate.kind == state::AutocompleteKind::SlashCommand));
    }

    #[test]
    fn tui_file_autocomplete_candidates_are_relative_slash_normalized_regular_files() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(temp.path().join("src/nested")).unwrap();
        fs::write(temp.path().join("README.md"), "readme").unwrap();
        fs::write(temp.path().join("src/nested/main.rs"), "fn main() {}").unwrap();
        fs::create_dir(temp.path().join("empty-dir")).unwrap();

        let candidates = tui_file_autocomplete_candidates(temp.path(), true);
        let names = candidates
            .iter()
            .map(|candidate| candidate.name.as_str())
            .collect::<Vec<_>>();

        assert_eq!(names, vec!["README.md", "src/nested/main.rs"]);
        assert!(candidates
            .iter()
            .all(|candidate| candidate.kind == state::AutocompleteKind::FileTag));
    }

    #[test]
    fn tui_file_autocomplete_candidates_stop_at_visited_entry_limit() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(temp.path().join("00-first")).unwrap();
        fs::create_dir_all(temp.path().join("01-second")).unwrap();
        fs::create_dir_all(temp.path().join("zz-late")).unwrap();
        fs::write(temp.path().join("zz-late/target.rs"), "late").unwrap();

        let candidates = tui_file_autocomplete_candidates_with_limits(temp.path(), true, 10, 3);

        assert!(
            candidates.is_empty(),
            "late file should not be reached after the root plus first two sorted entries: {candidates:?}"
        );
    }

    #[test]
    fn tui_file_autocomplete_candidates_do_not_follow_symlinked_files() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::write(temp.path().join("real.txt"), "real").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(temp.path().join("real.txt"), temp.path().join("link.txt"))
            .unwrap();

        let candidates = tui_file_autocomplete_candidates(temp.path(), true);
        let names = candidates
            .iter()
            .map(|candidate| candidate.name.as_str())
            .collect::<Vec<_>>();

        assert!(names.contains(&"real.txt"));
        #[cfg(unix)]
        assert!(!names.contains(&"link.txt"));
    }

    #[test]
    fn tui_file_autocomplete_candidates_respect_gitignore_by_default_policy() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(temp.path().join("target")).unwrap();
        fs::write(
            temp.path().join(".gitignore"),
            "target/\n*.log\n!important.log\n",
        )
        .unwrap();
        fs::write(temp.path().join("target/generated.rs"), "generated").unwrap();
        fs::write(temp.path().join("debug.log"), "debug").unwrap();
        fs::write(temp.path().join("important.log"), "important").unwrap();
        fs::write(temp.path().join("keep.rs"), "keep").unwrap();

        let candidates = tui_file_autocomplete_candidates(temp.path(), true);
        let names = candidates
            .iter()
            .map(|candidate| candidate.name.as_str())
            .collect::<Vec<_>>();

        assert!(names.contains(&".gitignore"));
        assert!(names.contains(&"keep.rs"));
        assert!(names.contains(&"important.log"));
        assert!(!names.contains(&"debug.log"));
        assert!(!names.contains(&"target/generated.rs"));
    }

    #[test]
    fn tui_file_autocomplete_candidates_can_include_gitignored_files() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(temp.path().join("target")).unwrap();
        fs::write(temp.path().join(".gitignore"), "target/\n*.log\n").unwrap();
        fs::write(temp.path().join("target/generated.rs"), "generated").unwrap();
        fs::write(temp.path().join("debug.log"), "debug").unwrap();

        let candidates = tui_file_autocomplete_candidates(temp.path(), false);
        let names = candidates
            .iter()
            .map(|candidate| candidate.name.as_str())
            .collect::<Vec<_>>();

        assert!(names.contains(&"debug.log"));
        assert!(names.contains(&"target/generated.rs"));
    }

    #[test]
    fn tui_file_autocomplete_candidates_keep_dotfiles_when_not_ignored() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(temp.path().join(".github/workflows")).unwrap();
        fs::write(temp.path().join(".github/workflows/ci.yml"), "ci").unwrap();

        let candidates = tui_file_autocomplete_candidates(temp.path(), true);
        let names = candidates
            .iter()
            .map(|candidate| candidate.name.as_str())
            .collect::<Vec<_>>();

        assert!(names.contains(&".github/workflows/ci.yml"));
    }

    #[test]
    fn logout_custom_provider_opens_confirmation_and_removes_metadata() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        crate::login::configure_custom_provider(
            &app.config.paths,
            "local-ai",
            "Local AI",
            "http://localhost:8080/v1",
            "LOCAL_AI_KEY",
        )
        .unwrap();
        let mut ui_state = state::MissionControlState::default();

        app.logout_provider("local-ai", &mut ui_state);

        assert!(matches!(
            ui_state.logout_confirmation.as_ref(),
            Some(confirmation) if confirmation.provider_id == "local-ai"
        ));
        ui_state.close_logout_confirmation();
        app.remove_logout_provider("local-ai", &mut ui_state);

        assert!(ui_state.status.contains("removed custom provider local-ai"));
        assert!(!crate::config::read_settings(&app.config.paths)
            .unwrap()
            .custom_providers
            .contains_key("local-ai"));
        assert!(app.worker.is_none());
        assert!(!app.active_run);
    }

    #[test]
    fn logout_direct_provider_opens_confirmation_without_worker_or_prompt() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.config.provider = Some(crate::providers::OPENAI_CODEX_PROVIDER.to_string());
        app.state.config = Some(app.config.clone());
        let mut auth = crate::config::Auth::default();
        auth.providers.insert(
            crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
            crate::config::AuthProviderRecord::OAuth {
                access: "access".into(),
                refresh: Some("refresh".into()),
                expires: None,
                account_id: Some("acct".into()),
            },
        );
        crate::config::write_auth(&app.config.paths, &auth).unwrap();
        let mut ui_state = state::MissionControlState::default();

        app.submit("/logout openai-codex".to_string(), &mut ui_state, &receiver);

        assert!(ui_state.logout_confirmation.is_some());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(receiver.try_recv().is_err());
        assert!(crate::config::read_auth(&app.config.paths)
            .unwrap()
            .providers
            .contains_key(crate::providers::OPENAI_CODEX_PROVIDER));
    }

    #[test]
    fn logout_confirmation_removes_auth_and_clears_runtime_state() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = ready_codex_app(&temp, sender);
        let mut ui_state = state::MissionControlState {
            provider_ready: true,
            ..Default::default()
        };

        app.remove_logout_provider(crate::providers::OPENAI_CODEX_PROVIDER, &mut ui_state);

        assert!(!crate::config::read_auth(&app.config.paths)
            .unwrap()
            .providers
            .contains_key(crate::providers::OPENAI_CODEX_PROVIDER));
        assert!(!app.state.auth_state.is_ready());
        assert!(!ui_state.provider_ready);
        assert!(app.config.auth.is_none());
        assert!(app.state.config.as_ref().unwrap().auth.is_none());
    }

    #[test]
    fn logout_picker_escape_preserves_auth_runtime_state_and_workers() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let app = ready_codex_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();
        ui_state.open_logout_picker(
            vec![state::LoginProviderEntry {
                id: crate::providers::OPENAI_CODEX_PROVIDER.to_string(),
                label: "OpenAI Codex".to_string(),
                description: "codex".to_string(),
                status: "configured".to_string(),
            }],
            None,
            10,
        );

        let action = input::handle_key(
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Esc,
                crossterm::event::KeyModifiers::NONE,
            ),
            &mut ui_state,
        );

        assert!(matches!(action, input::InputAction::None));
        assert!(ui_state.login_picker.is_none());
        assert!(crate::config::read_auth(&app.config.paths)
            .unwrap()
            .providers
            .contains_key(crate::providers::OPENAI_CODEX_PROVIDER));
        assert!(app.state.auth_state.is_ready());
        assert!(app.config.auth.is_some());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn logout_bad_provider_and_auth_read_failures_do_not_start_workers_or_submit_prompts() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = ready_codex_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();

        app.submit("/logout bad-provider".to_string(), &mut ui_state, &receiver);

        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message) if message.contains("unsupported logout provider 'bad-provider'")
        ));
        assert!(crate::config::read_auth(&app.config.paths)
            .unwrap()
            .providers
            .contains_key(crate::providers::OPENAI_CODEX_PROVIDER));

        std::fs::write(&app.config.paths.auth_file, b"not json").unwrap();
        app.submit("/logout openai-codex".to_string(), &mut ui_state, &receiver);

        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message) if message.contains("expected ident") || message.contains("key must be a string")
        ));
        assert!(ui_state.logout_confirmation.is_none());
    }

    #[cfg(unix)]
    #[test]
    fn logout_unsafe_auth_file_failure_does_not_start_worker_or_submit_prompt() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = ready_codex_app(&temp, sender);
        let mut permissions = std::fs::metadata(&app.config.paths.auth_file)
            .unwrap()
            .permissions();
        permissions.set_mode(0o644);
        std::fs::set_permissions(&app.config.paths.auth_file, permissions).unwrap();
        let mut ui_state = state::MissionControlState::default();

        app.submit("/logout openai-codex".to_string(), &mut ui_state, &receiver);

        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message) if message.contains("auth.json permissions must be private")
        ));
        assert!(ui_state.logout_confirmation.is_none());
    }

    #[test]
    fn post_logout_prompt_requires_relogin_without_starting_provider_worker() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(8);
        let mut app = ready_codex_app(&temp, sender);
        let mut ui_state = state::MissionControlState {
            provider_ready: true,
            ..Default::default()
        };

        app.remove_logout_provider(crate::providers::OPENAI_CODEX_PROVIDER, &mut ui_state);
        app.submit("hello".to_string(), &mut ui_state, &receiver);

        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(!ui_state.provider_ready);
        let message = match receiver.try_recv().unwrap() {
            TuiEvent::Error(message) => message,
            other => panic!("expected provider configuration error, got {other:?}"),
        };
        assert!(
            message.contains("openai-codex credential refresh failed")
                && message.contains("run /login openai-codex"),
            "unexpected message: {message}"
        );
    }

    #[test]
    fn post_logout_model_discovery_requires_relogin() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let mut app = ready_codex_app(&temp, sender);
        let mut ui_state = state::MissionControlState {
            provider_ready: true,
            ..Default::default()
        };

        app.remove_logout_provider(crate::providers::OPENAI_CODEX_PROVIDER, &mut ui_state);
        app.open_model_picker(&mut ui_state);

        assert!(ui_state.model_picker.is_none());
        assert!(ui_state.status.contains("loading model catalogs"));
    }

    #[test]
    fn finished_worker_is_joined_without_run_finished_event() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(2);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        app.worker = Some(WorkerState {
            handle: thread::spawn(|| {}),
            cancel: Arc::new(AtomicBool::new(false)),
            login_manual: None,
        });
        while !app.worker.as_ref().unwrap().handle.is_finished() {
            thread::yield_now();
        }

        assert!(app.finish_worker_if_ready());

        assert!(!app.active_run);
        assert!(app.worker.is_none());
    }

    #[test]
    fn cancel_finished_worker_joins_and_clears_state() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(2);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        let cancel = Arc::new(AtomicBool::new(false));
        app.worker = Some(WorkerState {
            handle: thread::spawn(|| {}),
            cancel: cancel.clone(),
            login_manual: None,
        });
        while !app.worker.as_ref().unwrap().handle.is_finished() {
            thread::yield_now();
        }

        let status = app.cancel_active_worker();

        assert!(status.is_none());
        assert!(cancel.load(Ordering::SeqCst));
        assert!(!app.active_run);
        assert!(app.worker.is_none());
    }

    #[test]
    fn cancel_running_worker_joins_if_it_finishes_within_grace_period() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(2);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        app.worker = Some(WorkerState {
            handle: thread::spawn(move || {
                while !worker_cancel.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(1));
                }
            }),
            cancel: cancel.clone(),
            login_manual: None,
        });

        let status = app.cancel_active_worker();

        assert!(status.is_none());
        assert!(cancel.load(Ordering::SeqCst));
        assert!(!app.active_run);
        assert!(app.worker.is_none());
    }

    #[test]
    fn cancel_blocked_worker_reports_blocking_call_limitation_without_joining() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(2);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        app.worker = Some(WorkerState {
            handle: thread::spawn(move || {
                while !worker_cancel.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(1));
                }
                thread::sleep(CANCEL_JOIN_GRACE_PERIOD + Duration::from_millis(25));
            }),
            cancel: cancel.clone(),
            login_manual: None,
        });

        let status = app.cancel_active_worker();

        assert_eq!(
            status.as_deref(),
            Some(
                "cancellation requested; provider worker is still shutting down its current blocking call"
            )
        );
        assert!(cancel.load(Ordering::SeqCst));
        assert!(!app.active_run);
        assert!(app.worker.is_some());
        while !app.worker.as_ref().unwrap().handle.is_finished() {
            thread::yield_now();
        }
        assert!(app.finish_worker_if_ready());
    }

    #[test]
    fn completion_send_attempts_run_finished_after_saturated_final_status() {
        let (sender, receiver) = bounded::<TuiEvent>(1);
        sender.send(TuiEvent::Error("fill".to_string())).unwrap();

        send_completion(&sender, Some(TuiEvent::Done));

        assert!(matches!(receiver.recv().unwrap(), TuiEvent::Error(message) if message == "fill"));
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn submit_skills_opens_modal_and_toggle_persists_for_fresh_load() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(8);
        let mut app = test_app(&temp, sender);
        let skill_path = temp.path().join("skills/review/SKILL.md");
        std::fs::create_dir_all(skill_path.parent().unwrap()).unwrap();
        std::fs::write(&skill_path, "# Review\n").unwrap();
        let skill = crate::skills::load_skill(&skill_path).unwrap();
        app.discovered_skills
            .skills
            .insert("review".to_string(), skill.clone());
        app.skills.skills.insert("review".to_string(), skill);
        let mut ui_state = state::MissionControlState::default();

        app.submit("/skills".to_string(), &mut ui_state, &receiver);
        assert!(ui_state.skills_modal_visible());
        assert!(ui_state.skills_modal.as_ref().unwrap().rows[0].enabled);

        app.set_skill_enabled("review", false, &mut ui_state);
        assert!(!app.skills.skills.contains_key("review"));
        assert_eq!(
            crate::config::disabled_skill_names(&app.config.paths).unwrap(),
            std::collections::BTreeSet::from(["review".to_string()])
        );

        let mut fresh_state = state::MissionControlState::default();
        app.open_skills_modal(&mut fresh_state);
        assert!(!fresh_state.skills_modal.as_ref().unwrap().rows[0].enabled);
    }

    #[test]
    fn session_picker_rows_are_newest_first_and_mark_active() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let old = manager.open("old-session").unwrap();
        let new = manager.open("new-session").unwrap();
        let mut old_event = crate::sessions::SessionEvent::new(
            "diagnostic",
            old.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({}),
        );
        old_event.timestamp =
            chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2024, 1, 1, 0, 0, 0).unwrap();
        old.append(&old_event).unwrap();
        let mut new_event = crate::sessions::SessionEvent::new(
            "diagnostic",
            new.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({}),
        );
        new_event.timestamp =
            chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2024, 1, 2, 0, 0, 0).unwrap();
        new.append(&new_event).unwrap();

        let rows = session_picker_rows(&manager, Some(old.id())).unwrap();

        assert_eq!(
            rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            vec!["new-session", "old-session"]
        );
        assert!(!rows[0].is_current);
        assert!(rows[1].is_current);
    }

    #[test]
    fn session_picker_rows_empty_when_no_sessions() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        assert!(session_picker_rows(&manager, None).unwrap().is_empty());
    }

    #[test]
    fn sessions_command_opens_modal_without_provider_submission() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("saved-session").unwrap();
        session
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                session.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({}),
            ))
            .unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();

        app.submit("/sessions".to_string(), &mut ui_state, &receiver);

        assert!(ui_state.session_picker_visible());
        assert_eq!(ui_state.session_picker.as_ref().unwrap().rows.len(), 1);
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn sessions_command_rejects_arguments_without_provider_submission() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let mut ui_state = state::MissionControlState::default();
        app.submit("/sessions extra".to_string(), &mut ui_state, &receiver);
        assert_eq!(ui_state.status, "usage: /sessions");
        assert!(!ui_state.session_picker_visible());
        assert!(app.worker.is_none());
        assert!(!app.active_run);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn sessions_command_rejects_while_run_active() {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        app.active_run = true;
        let mut ui_state = state::MissionControlState::default();
        app.submit("/sessions".to_string(), &mut ui_state, &receiver);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            TuiEvent::Error(message) if message == "cannot switch sessions while a prompt is running"
        ));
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

        hydrate_session_history(&mut ui_state, &events);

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
    fn hydrate_session_history_tool_result_detail_uses_formatted_failure_output() {
        let temp = tempfile::TempDir::new().unwrap();
        let session_id = "tool-session";
        let events = vec![
            crate::sessions::SessionEvent::new(
                "tool_call",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"id":"call_bash","name":"bash","arguments":{"command":"false","timeout":5}}),
            ),
            crate::sessions::SessionEvent::new(
                "tool_result",
                session_id.to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"call_id":"call_bash","result":{"tool_name":"bash","success":false,"content":"stderr: boom","metadata":{"exit_code":1}}}),
            ),
        ];
        let mut ui_state = state::MissionControlState::default();

        hydrate_session_history(&mut ui_state, &events);

        let detail = ui_state.selected_activity_text();
        assert!(detail.contains("--- TOOL START: bash ---"));
        assert!(detail.contains("STATUS: failure"));
        assert!(detail.contains("COMMAND: false"));
        assert!(detail.contains("OUTPUT:\nstderr: boom"));
        assert!(detail.contains("--- TOOL END: bash ---"));
    }

    #[test]
    fn selecting_session_switches_current_session_and_hydrates_display() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let active = manager.open("active-session").unwrap();
        let target = manager.open("target-session").unwrap();
        active
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                active.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({}),
            ))
            .unwrap();
        target
            .append(&crate::sessions::SessionEvent::new(
                "user_input",
                target.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"target prompt"}),
            ))
            .unwrap();
        target
            .append(&crate::sessions::SessionEvent::new(
                "assistant_output",
                target.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"text":"target answer"}),
            ))
            .unwrap();
        target
            .append(&crate::sessions::SessionEvent::new(
                "tool_call",
                target.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"id":"call_1","name":"read","arguments":{"path":"file.txt"}}),
            ))
            .unwrap();
        target
            .append(&crate::sessions::SessionEvent::new(
                "tool_result",
                target.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"call_id":"call_1","result":{"tool_name":"read","success":true,"content":"file body","metadata":{"bytes":9}}}),
            ))
            .unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(8);
        let mut app = test_app_with_active_session(&temp, sender.clone(), Some(active.clone()));
        let mut ui_state = state::MissionControlState {
            transcript: vec!["old".into()],
            ..Default::default()
        };
        sender
            .send(TuiEvent::Output(OutputEvent::UserPrompt {
                text: "queued".into(),
            }))
            .unwrap();

        let status =
            execute_switch_session_command(&mut app.state, &mut ui_state, target.id(), &receiver)
                .unwrap();

        assert_eq!(app.state.active_session_id(), Some(target.id()));
        assert!(status.contains("switched session"));
        assert_eq!(
            ui_state.transcript,
            vec![
                "you: target prompt".to_string(),
                "assistant: target answer".to_string(),
                "tool: ✓ read file.txt · 1 line".to_string(),
            ]
        );
        assert_eq!(ui_state.visible_nodes().len(), 1);
        assert_eq!(ui_state.visible_nodes()[0].1.as_str(), "call_1");
        assert!(ui_state.selected_activity_text().contains("file body"));
        assert_eq!(
            drain_tui_events(&receiver, &mut ui_state),
            DrainResult::default()
        );
    }

    #[test]
    fn selecting_deleted_session_reports_error_and_preserves_active_state() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let active = manager.open("active-session").unwrap();
        active
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                active.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({}),
            ))
            .unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app_with_active_session(&temp, sender, Some(active.clone()));
        let mut ui_state = state::MissionControlState {
            transcript: vec!["keep".into()],
            ..Default::default()
        };
        let error = execute_switch_session_command(
            &mut app.state,
            &mut ui_state,
            "deleted-session",
            &receiver,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("session no longer exists"));
        assert_eq!(app.state.active_session_id(), Some(active.id()));
        assert_eq!(ui_state.transcript, vec!["keep".to_string()]);
    }

    #[test]
    fn selecting_active_session_closes_modal_without_mutating_history() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let active = manager.open("active-session").unwrap();
        active
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                active.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({}),
            ))
            .unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app_with_active_session(&temp, sender, Some(active.clone()));
        let mut ui_state = state::MissionControlState::default();
        ui_state.open_session_picker(
            vec![state::SessionPickerRow {
                id: active.id().into(),
                label: active.id().into(),
                is_current: true,
            }],
            1,
        );
        let before = active.read_events().unwrap().len();
        let status =
            execute_switch_session_command(&mut app.state, &mut ui_state, active.id(), &receiver)
                .unwrap();
        assert!(status.contains("session unchanged"));
        assert!(!ui_state.session_picker_visible());
        assert_eq!(active.read_events().unwrap().len(), before);
    }

    #[test]
    fn session_picker_mouse_wheel_scrolls_list_and_blocks_fallthrough() {
        let mut state = state::MissionControlState::default();
        state.transcript = vec!["hello\nworld\nagain".to_string()];
        state.open_session_picker(
            (0..4)
                .map(|index| state::SessionPickerRow {
                    id: format!("session-{index}"),
                    label: format!("session-{index}"),
                    is_current: false,
                })
                .collect(),
            2,
        );
        let area = ratatui::layout::Rect::new(0, 0, 80, 24);
        let list = render::sessions_modal_list_area(area).unwrap();
        let result = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: list.x,
                row: list.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        assert!(result.changed);
        assert_eq!(state.session_picker.as_ref().unwrap().selected, 1);
        assert_eq!(state.transcript_scroll, 0);
    }

    #[test]
    fn session_picker_mouse_wheel_at_bounds_is_bounded() {
        let mut state = state::MissionControlState::default();
        state.transcript = vec!["hello\nworld\nagain".to_string()];
        state.activity_scroll = 4;
        state.detail_scroll = 5;
        state.help_scroll = 6;
        state.open_session_picker(
            (0..3)
                .map(|index| state::SessionPickerRow {
                    id: format!("session-{index}"),
                    label: format!("session-{index}"),
                    is_current: false,
                })
                .collect(),
            2,
        );
        let area = ratatui::layout::Rect::new(0, 0, 80, 24);
        let list = render::sessions_modal_list_area(area).unwrap();

        let at_top = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: list.x,
                row: list.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        assert!(!at_top.changed);
        assert_eq!(state.session_picker.as_ref().unwrap().selected, 0);
        assert_eq!(state.session_picker.as_ref().unwrap().scroll, 0);
        assert_eq!(state.transcript_scroll, 0);
        assert_eq!(state.activity_scroll, 4);
        assert_eq!(state.detail_scroll, 5);
        assert_eq!(state.help_scroll, 6);

        for _ in 0..4 {
            let _ = handle_mouse_event(
                crossterm::event::MouseEvent {
                    kind: crossterm::event::MouseEventKind::ScrollDown,
                    column: list.x,
                    row: list.y,
                    modifiers: crossterm::event::KeyModifiers::NONE,
                },
                area,
                &mut state,
            );
        }
        let picker = state.session_picker.as_ref().unwrap();
        assert_eq!(picker.selected, 2);
        assert_eq!(picker.scroll, 0);
        assert_eq!(state.transcript_scroll, 0);
        assert_eq!(state.activity_scroll, 4);
        assert_eq!(state.detail_scroll, 5);
        assert_eq!(state.help_scroll, 6);
    }

    #[test]
    fn cancelling_session_picker_preserves_active_session() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let active = manager.open("active-session").unwrap();
        let target = manager.open("target-session").unwrap();
        active
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                active.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({}),
            ))
            .unwrap();
        target
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                target.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({}),
            ))
            .unwrap();
        let (sender, _receiver) = bounded::<TuiEvent>(4);
        let app = test_app_with_active_session(&temp, sender, Some(active.clone()));
        let mut ui_state = state::MissionControlState::default();
        ui_state.open_session_picker(
            vec![state::SessionPickerRow {
                id: target.id().to_string(),
                label: target.id().to_string(),
                is_current: false,
            }],
            1,
        );

        let action = input::handle_key(
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Esc,
                crossterm::event::KeyModifiers::NONE,
            ),
            &mut ui_state,
        );

        assert_eq!(action, input::InputAction::None);
        assert!(!ui_state.session_picker_visible());
        assert_eq!(app.state.active_session_id(), Some(active.id()));
    }

    #[test]
    fn selected_session_is_used_for_next_provider_run() {
        let temp = tempfile::TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let active = manager.open("active-session").unwrap();
        let target = manager.open("target-session").unwrap();
        active
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                active.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"seed":"active"}),
            ))
            .unwrap();
        target
            .append(&crate::sessions::SessionEvent::new(
                "diagnostic",
                target.id().to_string(),
                temp.path().to_path_buf(),
                serde_json::json!({"seed":"target"}),
            ))
            .unwrap();
        let active_before = active.read_events().unwrap().len();
        let target_before = target.read_events().unwrap().len();
        let (sender, receiver) = bounded::<TuiEvent>(8);
        let mut app = test_app_with_active_session(&temp, sender, Some(active.clone()));
        let mut ui_state = state::MissionControlState::default();

        execute_switch_session_command(&mut app.state, &mut ui_state, target.id(), &receiver)
            .unwrap();
        app.submit("next prompt".to_string(), &mut ui_state, &receiver);

        assert_eq!(app.state.active_session_id(), Some(target.id()));
        assert_eq!(active.read_events().unwrap().len(), active_before);
        let target_events = target.read_events().unwrap();
        assert_eq!(target_events.len(), target_before + 1);
        assert_eq!(target_events.last().unwrap().session_id, target.id());
        assert_eq!(target_events.last().unwrap().event_type, "diagnostic");
    }

    #[test]
    fn skills_modal_mouse_blocks_fallthrough() {
        let mut state = state::MissionControlState::default();
        state.transcript = vec!["hello\nworld\nagain".to_string()];
        state.open_skills_modal(
            vec![state::SkillToggleRow {
                name: "review".to_string(),
                enabled: true,
            }],
            10,
        );
        let result = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: 1,
                row: 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            ratatui::layout::Rect::new(0, 0, 80, 24),
            &mut state,
        );
        assert!(!result.changed);
        assert_eq!(state.transcript_scroll, 0);
    }
}
