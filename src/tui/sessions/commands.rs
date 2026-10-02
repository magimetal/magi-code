use super::history;
use crate::{
    commands::BuiltInCommand,
    sessions::{
        Session, SessionEvent, SessionEventKind, SessionManager, parse_prune_sessions_days,
        resolve_session_scope_path,
    },
    shell::{ShellState, handle_builtin},
    tui::{
        PADDED_INLINE_SEPARATOR, TuiEvent,
        events::delivery::{EventDelivery, tui_event_delivery},
        state,
    },
};
use crossbeam_channel::Receiver;
use std::{
    collections::VecDeque,
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

pub(crate) fn preserve_critical_tui_events(
    receiver: &Receiver<TuiEvent>,
    pending: &mut VecDeque<TuiEvent>,
) {
    // Only one finite snapshot can be retained. Repeated switches cannot
    // accumulate a second backlog while producers refill the live channel.
    if !pending.is_empty() {
        return;
    }
    let snapshot_len = receiver.len().min(1024);
    for _ in 0..snapshot_len {
        let Ok(event) = receiver.try_recv() else {
            break;
        };
        if tui_event_delivery(&event) == EventDelivery::Critical {
            pending.push_back(event);
        }
    }
}

pub(crate) fn session_picker_rows(
    manager: &SessionManager,
    active_session_id: Option<&str>,
    current_cwd: &Path,
) -> anyhow::Result<Vec<state::SessionPickerRow>> {
    let current_session_path = resolve_session_scope_path(current_cwd);
    let mut sessions = manager.list_metadata_summaries()?;
    sessions.reverse();
    Ok(sessions
        .into_iter()
        .filter(|summary| summary.session_path.as_deref() == Some(current_session_path.as_path()))
        .map(|summary| {
            let id = summary.session.id().to_string();
            state::SessionPickerRow {
                label: session_title_label(summary.session.id(), summary.latest_title.as_deref()),
                is_current: active_session_id == Some(id.as_str()),
                preview: None,
                id,
            }
        })
        .collect())
}

pub(crate) fn workspace_session_picker_rows(
    manager: &SessionManager,
    active: Option<&str>,
    paths: &crate::config::McPaths,
    cwd: &Path,
) -> anyhow::Result<Vec<state::SessionPickerRow>> {
    let Some(context) = &paths.instance else {
        return session_picker_rows(manager, active, cwd);
    };
    let store = crate::workspaces::WorkspaceStore::for_config_root(&paths.root);
    let summaries = manager.list_metadata_summaries()?;
    let (mut instances, _) = store.list_instances(&context.workspace_id)?;
    instances.sort_by_key(|instance| (instance.history_loaded_at, instance.created_at));
    instances.reverse();
    let mut rows = instances
        .into_iter()
        .filter(|instance| instance.copied_roots.is_some() && instance.removed_at.is_none())
        .map(|instance| {
            let instance = store.ensure_instance_history(&instance, manager)?;
            let id = instance
                .history_id
                .as_ref()
                .expect("history admitted")
                .as_str()
                .to_owned();
            let title = summaries
                .iter()
                .find(|summary| summary.session.id() == id)
                .and_then(|summary| summary.latest_title.as_deref());
            Ok(state::SessionPickerRow {
                label: session_title_label(
                    &id,
                    title.or(instance.title.as_deref()).or(Some(&instance.name)),
                ),
                is_current: active == Some(id.as_str()),
                id,
                preview: None,
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let mut seen = std::collections::HashSet::new();
    rows.retain(|row| seen.insert(row.id.clone()));
    Ok(rows)
}

pub(crate) const SESSION_PREVIEW_MESSAGE_MAX_CHARS: usize = 2_000;
pub(crate) const SESSION_PREVIEW_MAX_FORWARD_EVENTS: usize = 256;
pub(crate) const SESSION_PREVIEW_MAX_RECENT_EVENTS: usize = 256;
pub(crate) const SESSION_PREVIEW_MAX_SCAN_BYTES: u64 = 256 * 1024;

pub(crate) fn load_session_preview(session: &Session) -> state::SessionPreviewState {
    match load_session_preview_inner(session) {
        Ok(preview) => preview,
        Err(error) => state::SessionPreviewState::Error(compact_preview_error(&error.to_string())),
    }
}

fn load_session_preview_inner(session: &Session) -> anyhow::Result<state::SessionPreviewState> {
    if !session.path().exists() {
        return Ok(state::SessionPreviewState::Empty);
    }
    let first = scan_first_preview_message(session)?;
    let recent = scan_recent_preview_message(session)?;
    let limited = first.limited || recent.limited;
    match (first.message, recent.message) {
        (Some(first), Some(recent)) if first == recent => {
            if limited {
                Ok(state::SessionPreviewState::Partial(
                    state::SessionPreviewPartial {
                        first: Some(first),
                        most_recent: None,
                        reason: "scan bounds reached",
                    },
                ))
            } else {
                Ok(state::SessionPreviewState::Ready(state::SessionPreview {
                    first,
                    most_recent: None,
                }))
            }
        }
        (Some(first), Some(recent)) => {
            if limited {
                Ok(state::SessionPreviewState::Partial(
                    state::SessionPreviewPartial {
                        first: Some(first),
                        most_recent: Some(recent),
                        reason: "scan bounds reached",
                    },
                ))
            } else {
                Ok(state::SessionPreviewState::Ready(state::SessionPreview {
                    first,
                    most_recent: Some(recent),
                }))
            }
        }
        (Some(first), None) => Ok(if limited {
            state::SessionPreviewState::Partial(state::SessionPreviewPartial {
                first: Some(first),
                most_recent: None,
                reason: "scan bounds reached",
            })
        } else {
            state::SessionPreviewState::Ready(state::SessionPreview {
                first,
                most_recent: None,
            })
        }),
        (None, Some(recent)) => Ok(state::SessionPreviewState::Partial(
            state::SessionPreviewPartial {
                first: None,
                most_recent: Some(recent),
                reason: "scan bounds reached before first message",
            },
        )),
        (None, None) => Ok(if limited {
            state::SessionPreviewState::Partial(state::SessionPreviewPartial {
                first: None,
                most_recent: None,
                reason: "scan bounds reached",
            })
        } else {
            state::SessionPreviewState::Empty
        }),
    }
}

#[derive(Debug)]
struct PreviewScanResult {
    message: Option<state::PreviewMessage>,
    limited: bool,
}

fn scan_first_preview_message(session: &Session) -> anyhow::Result<PreviewScanResult> {
    let file = fs::File::open(session.path())?;
    crate::sessions::ensure_supported_session_format(&file, session.id())?;
    let mut bytes_read = 0u64;
    let mut events_read = 0usize;
    for (index, line) in BufReader::new(file).lines().enumerate() {
        if events_read >= SESSION_PREVIEW_MAX_FORWARD_EVENTS {
            return Ok(PreviewScanResult {
                message: None,
                limited: true,
            });
        }
        let line = line?;
        let line_bytes = line.len() as u64 + 1;
        if bytes_read.saturating_add(line_bytes) > SESSION_PREVIEW_MAX_SCAN_BYTES {
            return Ok(PreviewScanResult {
                message: None,
                limited: true,
            });
        }
        bytes_read = bytes_read.saturating_add(line_bytes);
        if line.trim().is_empty() {
            continue;
        }
        events_read = events_read.saturating_add(1);
        let event = parse_preview_event(&line, index + 1)?;
        if let Some(message) = preview_message_from_event(&event)
            && message.role == "user"
        {
            return Ok(PreviewScanResult {
                message: Some(message),
                limited: false,
            });
        }
    }
    Ok(PreviewScanResult {
        message: None,
        limited: false,
    })
}

fn scan_recent_preview_message(session: &Session) -> anyhow::Result<PreviewScanResult> {
    let mut file = fs::File::open(session.path())?;
    crate::sessions::ensure_supported_session_format(&file, session.id())?;
    let len = file.metadata()?.len();
    let start = len.saturating_sub(SESSION_PREVIEW_MAX_SCAN_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut buffer = Vec::new();
    file.take(SESSION_PREVIEW_MAX_SCAN_BYTES)
        .read_to_end(&mut buffer)?;
    if start > 0 {
        if let Some(newline) = buffer.iter().position(|byte| *byte == b'\n') {
            buffer.drain(..=newline);
        } else {
            buffer.clear();
        }
    }
    let text = String::from_utf8_lossy(&buffer);
    let lines = text.lines().collect::<Vec<_>>();
    let mut assistant_chunks = Vec::new();
    let mut events_read = 0usize;
    for (reverse_index, line) in lines.iter().rev().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if events_read >= SESSION_PREVIEW_MAX_RECENT_EVENTS {
            return Ok(PreviewScanResult {
                message: assistant_chunks_preview(&assistant_chunks),
                limited: true,
            });
        }
        events_read = events_read.saturating_add(1);
        let event = parse_preview_event(line, lines.len().saturating_sub(reverse_index))?;
        if let Some(message) = preview_message_from_event(&event) {
            if message.role == "assistant" && event.kind() != Some(SessionEventKind::AssistantChunk)
            {
                return Ok(PreviewScanResult {
                    message: Some(message),
                    limited: start > 0,
                });
            }
            if message.role == "assistant" {
                assistant_chunks.push(message.text);
                continue;
            }
        }
        if event.kind() == Some(SessionEventKind::UserInput) {
            return Ok(PreviewScanResult {
                message: assistant_chunks_preview(&assistant_chunks),
                limited: start > 0,
            });
        }
    }
    if let Some(message) = assistant_chunks_preview(&assistant_chunks) {
        return Ok(PreviewScanResult {
            message: Some(message),
            limited: start > 0,
        });
    }
    Ok(PreviewScanResult {
        message: None,
        limited: start > 0,
    })
}

fn assistant_chunks_preview(chunks: &[String]) -> Option<state::PreviewMessage> {
    if chunks.is_empty() {
        return None;
    }
    let text = chunks.iter().rev().map(String::as_str).collect::<String>();
    Some(state::PreviewMessage {
        role: "assistant",
        text: bounded_preview_text(&text),
    })
}

fn parse_preview_event(line: &str, line_number: usize) -> anyhow::Result<SessionEvent> {
    serde_json::from_str::<SessionEvent>(line)
        .map_err(|error| anyhow::anyhow!("malformed session event at line {line_number}: {error}"))
}

fn preview_message_from_event(event: &SessionEvent) -> Option<state::PreviewMessage> {
    let kind = event.kind()?;
    let role = match kind {
        SessionEventKind::UserInput => "user",
        SessionEventKind::AssistantOutput | SessionEventKind::AssistantChunk => "assistant",
        SessionEventKind::TurnStatus => "assistant",
        _ => return None,
    };
    let text = match kind {
        SessionEventKind::UserInput
        | SessionEventKind::AssistantOutput
        | SessionEventKind::AssistantChunk => event.payload.get("text")?.as_str()?.to_string(),
        SessionEventKind::TurnStatus => event.turn_status_payload()?.assistant_text?,
        _ => return None,
    };
    let text = if kind == SessionEventKind::AssistantChunk {
        if text.trim().is_empty() {
            return None;
        }
        text
    } else {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        trimmed.to_string()
    };
    Some(state::PreviewMessage {
        role,
        text: if kind == SessionEventKind::AssistantChunk {
            text
        } else {
            bounded_preview_text(&text)
        },
    })
}

fn bounded_preview_text(text: &str) -> String {
    let sanitized = crate::tui::transcript::sanitize_preview(text);
    let mut chars = sanitized.chars();
    let mut bounded = chars
        .by_ref()
        .take(SESSION_PREVIEW_MESSAGE_MAX_CHARS)
        .collect::<String>();
    if chars.next().is_some() {
        bounded.push('…');
    }
    bounded
}

fn compact_preview_error(error: &str) -> String {
    crate::tui::transcript::sanitize_preview(error)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(1)
        .collect::<Vec<_>>()
        .join(PADDED_INLINE_SEPARATOR)
}

pub(crate) const SESSION_SWITCH_MAX_EVENTS: usize = 20_000;
pub(crate) const SESSION_SWITCH_MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct SessionHydrationSnapshot {
    pub(crate) session_usage: crate::tui::session_usage::SessionUsageLedger,
    pub(crate) session_active_time: crate::sessions::active_time::SessionActiveTime,
    pub(crate) last_known_session_cache_percent: Option<u64>,
    pub(crate) transcript: state::TranscriptEntries,
    pub(crate) session_files: state::session_files::SessionFiles,
    pub(crate) thinking_transcript_identities:
        std::collections::HashMap<state::ThinkingTranscriptIdentity, usize>,
    pub(crate) nodes:
        std::collections::HashMap<crate::output::ActivityId, crate::tui::activity::ActivityNode>,
    pub(crate) roots: Vec<crate::output::ActivityId>,
    pub(crate) children:
        std::collections::HashMap<crate::output::ActivityId, Vec<crate::output::ActivityId>>,
    pub(crate) expanded: std::collections::HashSet<crate::output::ActivityId>,
    pub(crate) active_tool_transcripts:
        std::collections::HashMap<crate::output::ActivityId, state::ActiveToolTranscript>,
    pub(crate) selected: usize,
    pub(crate) rewind_prompt: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) enum HistoryReload {
    Prepared,
    Committed {
        attachment: std::sync::Arc<crate::sessions::RuntimeAttachment>,
        context: std::sync::Arc<crate::workspaces::runtime::InstanceContext>,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct SessionSwitchLoad {
    pub(crate) session: Session,
    pub(crate) latest_title: Option<String>,
    pub(crate) snapshot: SessionHydrationSnapshot,
    pub(crate) diagnostics: Vec<String>,
    pub(crate) status: String,
    pub(crate) preferences: Option<crate::sessions::preferences::RestoredSessionPreferences>,
    pub(crate) runtime: Option<super::runtime::LoadedRuntime>,
    pub(crate) reload: Option<HistoryReload>,
}

pub(crate) fn hydrate_session_history_snapshot(
    events: &[SessionEvent],
    injected_content_settings: &crate::config::InjectedContentSettings,
) -> SessionHydrationSnapshot {
    let mut ui_state = state::MissionControlState::default();
    history::hydrate_session_history(&mut ui_state, events, injected_content_settings);
    SessionHydrationSnapshot {
        rewind_prompt: events
            .iter()
            .rev()
            .take_while(|event| event.kind() != Some(SessionEventKind::UserInput))
            .filter(|event| event.kind() == Some(SessionEventKind::Diagnostic))
            .find_map(|event| {
                event
                    .payload
                    .get("rewind_prompt")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            }),
        session_usage: ui_state.session_usage,
        session_active_time: ui_state.session_active_time,
        last_known_session_cache_percent: ui_state.last_known_session_cache_percent,
        transcript: ui_state.transcript,
        session_files: ui_state.session_files,
        thinking_transcript_identities: ui_state.thinking_transcript_identities,
        nodes: ui_state.nodes,
        roots: ui_state.roots,
        children: ui_state.children,
        expanded: ui_state.expanded,
        active_tool_transcripts: ui_state.active_tool_transcripts,
        selected: ui_state.selected,
    }
}

pub(crate) fn apply_session_hydration_snapshot(
    ui_state: &mut state::MissionControlState,
    snapshot: SessionHydrationSnapshot,
) {
    if ui_state.prompt_is_empty()
        && let Some(prompt) = &snapshot.rewind_prompt
    {
        ui_state.set_prompt_text(prompt, prompt.len());
    }
    ui_state.activity_motion = Default::default();
    ui_state.session_usage = snapshot.session_usage;
    ui_state.session_active_time = snapshot.session_active_time;
    ui_state.last_known_session_cache_percent = snapshot.last_known_session_cache_percent;
    ui_state.transcript = snapshot.transcript;
    ui_state.session_files = snapshot.session_files;
    ui_state.thinking_transcript_identities = snapshot.thinking_transcript_identities;
    ui_state.nodes = snapshot.nodes;
    ui_state.roots = snapshot.roots;
    ui_state.children = snapshot.children;
    ui_state.expanded = snapshot.expanded;
    ui_state.active_tool_transcripts = snapshot.active_tool_transcripts;
    ui_state.selected = snapshot.selected;
    ui_state.invalidate_transcript_cache();
    ui_state.invalidate_activity_render_cache();
}

#[cfg(test)]
pub(crate) fn start_session_switch_load(
    manager: &SessionManager,
    config: Option<&crate::config::EffectiveConfig>,
    session_id: &str,
) -> Result<SessionSwitchLoad, String> {
    start_session_switch_load_cancellable(manager, config, session_id, &Default::default())
}

pub(crate) fn start_session_switch_load_cancellable(
    manager: &SessionManager,
    config: Option<&crate::config::EffectiveConfig>,
    session_id: &str,
    cancellation: &crate::cancellation::AgentCancellation,
) -> Result<SessionSwitchLoad, String> {
    load_session_switch(manager, config, session_id, cancellation)
        .map_err(|error| error.to_string())
}

fn load_session_switch(
    manager: &SessionManager,
    config: Option<&crate::config::EffectiveConfig>,
    session_id: &str,
    cancellation: &crate::cancellation::AgentCancellation,
) -> anyhow::Result<SessionSwitchLoad> {
    let sessions = manager.list_metadata_summaries()?;
    let target_summary = sessions
        .iter()
        .find(|summary| summary.session.id() == session_id && summary.session.path().exists());
    let Some(target_summary) = target_summary else {
        anyhow::bail!("session no longer exists: {}", short_session_id(session_id));
    };
    let latest_title = target_summary.latest_title.clone();
    let session = manager
        .open_existing(session_id)?
        .admit_standalone_writer()?;
    load_admitted_session_switch_cancellable(session, config, latest_title, cancellation)
}

#[cfg(test)]
pub(crate) fn load_admitted_session_switch(
    session: Session,
    config: Option<&crate::config::EffectiveConfig>,
    latest_title: Option<String>,
) -> anyhow::Result<SessionSwitchLoad> {
    load_admitted_session_switch_cancellable(session, config, latest_title, &Default::default())
}

pub(crate) fn load_admitted_session_switch_cancellable(
    session: Session,
    config: Option<&crate::config::EffectiveConfig>,
    latest_title: Option<String>,
    cancellation: &crate::cancellation::AgentCancellation,
) -> anyhow::Result<SessionSwitchLoad> {
    load_session_history(session, config, latest_title, cancellation, true)
}

pub(crate) fn load_startup_session_history(
    session: Session,
    config: &crate::config::EffectiveConfig,
    cancellation: &crate::cancellation::AgentCancellation,
) -> anyhow::Result<SessionSwitchLoad> {
    // Startup already owns discovery and MCP initialization for this context.
    load_session_history(session, Some(config), None, cancellation, false)
}

fn load_session_history(
    session: Session,
    config: Option<&crate::config::EffectiveConfig>,
    latest_title: Option<String>,
    cancellation: &crate::cancellation::AgentCancellation,
    load_runtime: bool,
) -> anyhow::Result<SessionSwitchLoad> {
    cancellation.check()?;
    let mut session = session.admit_standalone_writer()?;
    if let Some(config) = config {
        let store = crate::workspaces::WorkspaceStore::for_config_root(&config.paths.root);
        let context = if load_runtime {
            store.context_for_history(session.id())?
        } else {
            config
                .paths
                .instance
                .as_ref()
                .filter(|context| {
                    context
                        .history_id
                        .as_ref()
                        .is_some_and(|id| id.as_str() == session.id())
                })
                .map(|context| context.as_ref().clone())
        };
        if let Some(context) = context {
            session = session.admit_instance_writer(
                &store.instance_writer_target(&context.workspace_id, &context.instance_id),
            )?;
        }
    }
    let status = format!("switched session: {}", short_session_id(session.id()));
    let tolerant = session
        .read_events_tolerant_bounded(SESSION_SWITCH_MAX_EVENTS, SESSION_SWITCH_MAX_BYTES)?;
    let latest_title = latest_title.or_else(|| {
        tolerant
            .events
            .iter()
            .rev()
            .filter(|event| event.kind() == Some(SessionEventKind::SessionTitle))
            .find_map(|event| {
                event
                    .payload
                    .get("title")
                    .and_then(serde_json::Value::as_str)
                    .and_then(crate::sessions::sanitize_session_title)
            })
    });
    let runtime = config
        .filter(|_| load_runtime)
        .map(|config| {
            let cwd = tolerant
                .events
                .first()
                .map(|event| event.cwd.clone())
                .or_else(|| {
                    config
                        .paths
                        .instance
                        .as_ref()
                        .map(|instance| instance.cwd.clone())
                })
                .unwrap_or_else(|| {
                    config
                        .paths
                        .project_settings_file
                        .parent()
                        .and_then(Path::parent)
                        .unwrap_or(Path::new("."))
                        .to_path_buf()
                });
            super::runtime::LoadedRuntime::load(config, session.id(), cwd, cancellation)
        })
        .transpose()?;
    let config = runtime.as_ref().map(|runtime| &runtime.config).or(config);
    let injected_content_settings = config
        .and_then(|config| crate::config::read_settings(&config.paths).ok())
        .map(|settings| settings.hooks.injected_content)
        .unwrap_or_default();
    let mut snapshot =
        hydrate_session_history_snapshot(&tolerant.events, &injected_content_settings);
    if let Some(config) = config
        && let Some(context) = &config.paths.instance
    {
        let store = crate::workspaces::WorkspaceStore::for_config_root(&config.paths.root);
        snapshot
            .session_files
            .relocate_workspace_paths(&context.cwd, &store.history_root_mappings(context)?);
    }
    let mut preferences = None;
    for event in &tolerant.events {
        if event.session_id == session.id() {
            crate::sessions::preferences::observe(&mut preferences, event);
        }
    }
    let preferences = preferences
        .zip(config)
        .map(|(saved, config)| crate::sessions::preferences::restore(config, saved));
    Ok(SessionSwitchLoad {
        session,
        latest_title,
        snapshot,
        preferences,
        runtime,
        reload: None,
        diagnostics: tolerant
            .diagnostics
            .into_iter()
            .map(|diagnostic| diagnostic.message)
            .collect(),
        status,
    })
}

pub(crate) fn load_history_into_destination(
    manager: &SessionManager,
    config: &crate::config::EffectiveConfig,
    history: &str,
    cancellation: &crate::cancellation::AgentCancellation,
) -> anyhow::Result<SessionSwitchLoad> {
    let session = manager.open_existing(history)?.admit_standalone_writer()?;
    let mut loaded = load_session_history(session, Some(config), None, cancellation, false)?;
    anyhow::ensure!(
        loaded.diagnostics.is_empty(),
        "history is unreadable; old attachment retained"
    );
    loaded.reload = Some(HistoryReload::Prepared);
    Ok(loaded)
}

#[cfg(test)]
pub(crate) fn execute_switch_session_command(
    shell_state: &mut ShellState,
    ui_state: &mut state::MissionControlState,
    session_id: &str,
    receiver: &Receiver<TuiEvent>,
    pending: &mut VecDeque<TuiEvent>,
) -> anyhow::Result<String> {
    let sessions = shell_state.session_manager.list_metadata_summaries()?;
    let target_summary = sessions
        .iter()
        .find(|summary| summary.session.id() == session_id && summary.session.path().exists());
    let Some(target_summary) = target_summary else {
        anyhow::bail!("session no longer exists: {}", short_session_id(session_id));
    };
    let target_latest_title = target_summary.latest_title.clone();
    if shell_state.active_session_id() == Some(session_id) {
        ui_state.close_session_picker();
        return Ok(format!(
            "session unchanged: {}",
            short_session_id(session_id)
        ));
    }
    let session = shell_state
        .session_manager
        .open_existing(session_id)?
        .admit_standalone_writer()?;
    let tolerant = session
        .read_events_tolerant_bounded(SESSION_SWITCH_MAX_EVENTS, SESSION_SWITCH_MAX_BYTES)?;
    let events = tolerant.events;
    preserve_critical_tui_events(receiver, pending);
    shell_state.current_session = Some(session);
    shell_state.clear_fast_observations();
    ui_state.reset_for_new_session();
    let injected_content_settings = shell_state
        .config
        .as_ref()
        .and_then(|config| crate::config::read_settings(&config.paths).ok())
        .map(|settings| settings.hooks.injected_content)
        .unwrap_or_default();
    history::hydrate_session_history(ui_state, &events, &injected_content_settings);
    for diagnostic in tolerant.diagnostics {
        ui_state.apply_output_event(&crate::output::OutputEvent::Diagnostic {
            level: "warning".to_string(),
            message: diagnostic.message,
        });
    }
    apply_footer_context(
        ui_state,
        shell_state.current_session.as_ref(),
        target_latest_title.as_deref(),
        &shell_state.cwd,
    );
    Ok(format!(
        "switched session: {}",
        short_session_id(session_id)
    ))
}

pub(crate) fn execute_new_session_command(
    shell_state: &mut ShellState,
    ui_state: &mut state::MissionControlState,
) -> anyhow::Result<String> {
    let status = handle_builtin(BuiltInCommand::New, None, shell_state)?;
    ui_state.reset_for_new_session();
    apply_footer_context(
        ui_state,
        shell_state.current_session.as_ref(),
        None,
        &shell_state.cwd,
    );
    Ok(status)
}

pub(crate) fn execute_prune_sessions_command(
    manager: &SessionManager,
    active_session_id: Option<&str>,
    arg: Option<&str>,
) -> anyhow::Result<String> {
    let retention_days = parse_prune_sessions_days(arg).map_err(|usage| anyhow::anyhow!(usage))?;
    let report = manager.prune_sessions(retention_days, active_session_id)?;
    Ok(report.summary())
}

pub(crate) fn apply_footer_context(
    ui_state: &mut state::MissionControlState,
    session: Option<&Session>,
    latest_title: Option<&str>,
    cwd: &Path,
) {
    ui_state.footer_session_id = session.map(|session| session.id().to_string());
    ui_state.footer_session = session
        .map(|session| session_title_label(session.id(), latest_title))
        .unwrap_or_else(|| "<disabled>".to_string());
    ui_state.footer_cwd = cwd.display().to_string();
    ui_state.session_files.cwd = cwd.to_path_buf();
}

#[cfg(test)]
pub(crate) fn refresh_footer_git_branch(
    ui_state: &mut state::MissionControlState,
    cwd: &Path,
) -> bool {
    let git_branch = current_git_branch(cwd);
    if ui_state.footer_git_branch == git_branch {
        return false;
    }
    ui_state.footer_git_branch = git_branch;
    true
}

fn session_title_label(session_id: &str, latest_title: Option<&str>) -> String {
    match latest_title {
        Some(title) => format!("{}  [{}]", title, short_session_id(session_id)),
        None => short_session_id(session_id),
    }
}

pub(crate) fn short_session_id(session_id: &str) -> String {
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

pub(crate) fn current_git_branch(cwd: &Path) -> Option<String> {
    let git_dir = find_git_dir(cwd)?;
    let head = fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    if let Some(branch) = head.strip_prefix("ref: refs/heads/") {
        return Some(branch.to_string());
    }
    None
}

pub(crate) fn runtime_git_branches(paths: &crate::config::McPaths, cwd: &Path) -> Option<String> {
    let Some(instance) = &paths.instance else {
        return current_git_branch(cwd);
    };
    let branches = instance
        .roots
        .iter()
        .filter_map(|root| {
            // A folder root must not inherit an ancestor repository.
            root.copy
                .join(".git")
                .exists()
                .then(|| current_git_branch(&root.copy))
                .flatten()
                .map(|branch| format!("{}:{branch}", root.alias))
        })
        .collect::<Vec<_>>();
    (!branches.is_empty()).then(|| branches.join(" · "))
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

#[cfg(test)]
mod tests;
