pub(crate) mod titles;

use crate::{
    output::{is_credential_like_key, redact_sensitive_text},
    persistence::{CrossProcessFileLock, atomic_write},
};
use anyhow::Context;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, VecDeque},
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SessionEventKind {
    UserInput,
    AssistantChunk,
    AssistantOutput,
    ProviderResponseItem,
    ReasoningSummary,
    ToolCall,
    ToolResult,
    ProviderContextItem,
    HookDiagnostic,
    HookLifecycle,
    HookContextInjection,
    TurnStatus,
    AbortRecovery,
    ContextCache,
    SessionTitle,
    Compaction,
    Diagnostic,
    SubdirInstructionLoad,
}

impl SessionEventKind {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::UserInput => "user_input",
            Self::AssistantChunk => "assistant_chunk",
            Self::AssistantOutput => "assistant_output",
            Self::ProviderResponseItem => "provider_response_item",
            Self::ReasoningSummary => "reasoning_summary",
            Self::ToolCall => "tool_call",
            Self::ToolResult => "tool_result",
            Self::ProviderContextItem => "provider_context_item",
            Self::HookDiagnostic => "hook_diagnostic",
            Self::HookLifecycle => "hook_lifecycle",
            Self::HookContextInjection => "hook_context_injection",
            Self::TurnStatus => "turn_status",
            Self::AbortRecovery => "abort_recovery",
            Self::ContextCache => "context_cache",
            Self::SessionTitle => "session_title",
            Self::Compaction => "compaction",
            Self::Diagnostic => "diagnostic",
            Self::SubdirInstructionLoad => "subdir_instruction_load",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "user_input" => Some(Self::UserInput),
            "assistant_chunk" => Some(Self::AssistantChunk),
            "assistant_output" => Some(Self::AssistantOutput),
            "provider_response_item" => Some(Self::ProviderResponseItem),
            "reasoning_summary" => Some(Self::ReasoningSummary),
            "tool_call" => Some(Self::ToolCall),
            "tool_result" => Some(Self::ToolResult),
            "provider_context_item" => Some(Self::ProviderContextItem),
            "hook_diagnostic" => Some(Self::HookDiagnostic),
            "hook_lifecycle" => Some(Self::HookLifecycle),
            "hook_context_injection" => Some(Self::HookContextInjection),
            "turn_status" => Some(Self::TurnStatus),
            "abort_recovery" => Some(Self::AbortRecovery),
            "context_cache" => Some(Self::ContextCache),
            "session_title" => Some(Self::SessionTitle),
            "compaction" => Some(Self::Compaction),
            "diagnostic" => Some(Self::Diagnostic),
            "subdir_instruction_load" => Some(Self::SubdirInstructionLoad),
            _ => None,
        }
    }

    pub(crate) const fn is_local_only(self) -> bool {
        matches!(
            self,
            Self::HookDiagnostic
                | Self::HookLifecycle
                | Self::HookContextInjection
                | Self::TurnStatus
                | Self::AbortRecovery
                | Self::ContextCache
                | Self::SessionTitle
                | Self::Diagnostic
                | Self::SubdirInstructionLoad
        )
    }
}

impl AsRef<str> for SessionEventKind {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionEvent {
    pub event_type: String,
    pub timestamp: DateTime<Utc>,
    pub session_id: String,
    pub cwd: PathBuf,
    pub payload: Value,
}

impl SessionEvent {
    pub fn new(
        event_type: impl Into<String>,
        session_id: String,
        cwd: PathBuf,
        payload: Value,
    ) -> Self {
        Self {
            event_type: event_type.into(),
            timestamp: Utc::now(),
            session_id,
            cwd,
            payload,
        }
    }

    pub(crate) fn new_kind(
        kind: SessionEventKind,
        session_id: String,
        cwd: PathBuf,
        payload: Value,
    ) -> Self {
        Self::new(kind.as_str(), session_id, cwd, payload)
    }

    pub(crate) fn kind(&self) -> Option<SessionEventKind> {
        SessionEventKind::parse(&self.event_type)
    }
}

pub(crate) const PRUNE_SESSIONS_DEFAULT_DAYS: u64 = 30;
pub(crate) const PRUNE_SESSIONS_USAGE: &str =
    "usage: /prune-sessions [days]; days must be a positive integer";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PruneSessionsReport {
    pub(crate) retention_days: u64,
    pub(crate) deleted_ids: Vec<String>,
    pub(crate) skipped_active_id: Option<String>,
    pub(crate) failed_ids: Vec<String>,
    pub(crate) diagnostics: Vec<SessionInternalDiagnostic>,
}

impl PruneSessionsReport {
    pub(crate) fn summary(&self) -> String {
        let mut parts = vec![format!(
            "pruned {} sessions older than {} days",
            self.deleted_ids.len(),
            self.retention_days
        )];
        if self.skipped_active_id.is_some() {
            parts.push("skipped active session".to_string());
        }
        if !self.failed_ids.is_empty() {
            parts.push(format!(
                "failed to delete {} sessions: {}",
                self.failed_ids.len(),
                self.failed_ids.join(", ")
            ));
        }
        parts.join("; ")
    }
}

pub(crate) fn parse_prune_sessions_days(arg: Option<&str>) -> Result<u64, &'static str> {
    let tokens = arg
        .unwrap_or("")
        .split_whitespace()
        .filter(|token| !token.is_empty())
        .collect::<Vec<_>>();
    match tokens.as_slice() {
        [] => Ok(PRUNE_SESSIONS_DEFAULT_DAYS),
        [token] if token.chars().all(|ch| ch.is_ascii_digit()) && !token.is_empty() => {
            let days = token.parse::<u64>().map_err(|_| PRUNE_SESSIONS_USAGE)?;
            if days == 0 || days.checked_mul(86_400).is_none() {
                return Err(PRUNE_SESSIONS_USAGE);
            }
            Ok(days)
        }
        _ => Err(PRUNE_SESSIONS_USAGE),
    }
}

#[derive(Debug, Clone)]
struct PruneCandidate {
    session: Session,
    activity_time: SystemTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionInternalDiagnostic {
    pub(crate) session_id: Option<String>,
    pub(crate) message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionListReport {
    pub(crate) summaries: Vec<SessionMetadataSummary>,
    pub(crate) diagnostics: Vec<SessionInternalDiagnostic>,
}

#[derive(Debug, Clone)]
struct PruneCandidatesReport {
    candidates: Vec<PruneCandidate>,
    diagnostics: Vec<SessionInternalDiagnostic>,
}

const MAX_SESSION_INTERNAL_DIAGNOSTICS: usize = 64;

fn push_session_diagnostic(
    diagnostics: &mut Vec<SessionInternalDiagnostic>,
    session_id: Option<String>,
    message: String,
) {
    if diagnostics.len() < MAX_SESSION_INTERNAL_DIAGNOSTICS {
        diagnostics.push(SessionInternalDiagnostic {
            session_id,
            message: redact_sensitive_text(&message),
        });
    }
}

fn report_session_diagnostic(operation: &str, path: &Path, error: impl std::fmt::Display) {
    let raw = format!(
        "warning: session {operation} failed at {}: {error}",
        path.display()
    );
    let redacted = redact_sensitive_text(&raw);
    let single_line = redacted
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = single_line.chars();
    let mut bounded = chars.by_ref().take(500).collect::<String>();
    if chars.next().is_some() {
        bounded.push('…');
    }
    if !bounded.is_empty() {
        eprintln!("{bounded}");
    }
}

const SESSION_METADATA_SCHEMA_VERSION: u64 = 2;
const SESSION_METADATA_EXTENSION: &str = "metadata.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct SessionMetadataRecord {
    schema_version: u64,
    session_id: String,
    latest_activity_timestamp: Option<DateTime<Utc>>,
    latest_title: Option<String>,
    user_input_count: usize,
    jsonl_len: u64,
    jsonl_modified_ns: Option<u128>,
    complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionMetadataSummary {
    pub(crate) session: Session,
    pub(crate) latest_activity_time: SystemTime,
    pub(crate) latest_title: Option<String>,
}

impl SessionMetadataRecord {
    fn empty(session: &Session, marker: JsonlMarker, complete: bool) -> Self {
        Self {
            schema_version: SESSION_METADATA_SCHEMA_VERSION,
            session_id: session.id.clone(),
            latest_activity_timestamp: None,
            latest_title: None,
            user_input_count: 0,
            jsonl_len: marker.len,
            jsonl_modified_ns: marker.modified_ns,
            complete,
        }
    }

    fn apply_event(&mut self, event: &SessionEvent) {
        self.latest_activity_timestamp = Some(
            self.latest_activity_timestamp
                .map_or(event.timestamp, |current| current.max(event.timestamp)),
        );
        match event.kind() {
            Some(SessionEventKind::SessionTitle) => {
                if let Some(title) = event.payload.get("title").and_then(Value::as_str)
                    && let Some(title) = sanitize_session_title(title)
                {
                    self.latest_title = Some(title);
                }
            }
            Some(SessionEventKind::UserInput) => {
                self.user_input_count = self.user_input_count.saturating_add(1);
            }
            _ => {}
        }
    }

    fn activity_time(&self, session: &Session) -> SystemTime {
        self.latest_activity_timestamp
            .map(SystemTime::from)
            .unwrap_or_else(|| jsonl_modified_time(session).unwrap_or(SystemTime::UNIX_EPOCH))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct JsonlMarker {
    len: u64,
    modified_ns: Option<u128>,
}

#[derive(Debug, Clone)]
pub struct SessionManager {
    root: PathBuf,
}

impl SessionManager {
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn create(&self) -> anyhow::Result<Session> {
        fs::create_dir_all(&self.root)?;
        let id = Uuid::new_v4().to_string();
        let path = self.path_for_valid_id(&id)?;
        // Do not create the JSONL file until the first event is appended. This
        // keeps abandoned interactive shells from leaving orphan session files.
        Ok(Session { id, path })
    }

    pub fn open(&self, id: impl Into<String>) -> anyhow::Result<Session> {
        let id = validate_session_id(id.into())?;
        Ok(Session {
            path: self.path_for_valid_id(&id)?,
            id,
        })
    }

    pub fn list(&self) -> anyhow::Result<Vec<Session>> {
        Ok(self
            .list_metadata_summaries()?
            .into_iter()
            .map(|summary| summary.session)
            .collect())
    }

    pub(crate) fn list_metadata_summaries(&self) -> anyhow::Result<Vec<SessionMetadataSummary>> {
        Ok(self.list_metadata_report()?.summaries)
    }

    pub(crate) fn list_metadata_report(&self) -> anyhow::Result<SessionListReport> {
        if !self.root.exists() {
            return Ok(SessionListReport {
                summaries: Vec::new(),
                diagnostics: Vec::new(),
            });
        }
        let mut summaries = Vec::new();
        let mut diagnostics = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    push_session_diagnostic(
                        &mut diagnostics,
                        None,
                        format!("failed to read session directory entry: {error}"),
                    );
                    continue;
                }
            };
            let path = entry.path();
            let Some((id, path)) = session_from_entry(path) else {
                continue;
            };
            let id = match validate_session_id(id) {
                Ok(id) => id,
                Err(error) => {
                    push_session_diagnostic(
                        &mut diagnostics,
                        None,
                        format!("ignored invalid session file {}: {error}", path.display()),
                    );
                    continue;
                }
            };
            let session = Session { id, path };
            match session_metadata_summary(session) {
                Ok(summary) => summaries.push(summary),
                Err(error) => push_session_diagnostic(
                    &mut diagnostics,
                    None,
                    format!("failed to load session metadata: {error}"),
                ),
            }
        }
        summaries.sort_by(|left, right| {
            left.latest_activity_time
                .cmp(&right.latest_activity_time)
                .then_with(|| left.session.id.cmp(&right.session.id))
        });
        Ok(SessionListReport {
            summaries,
            diagnostics,
        })
    }

    pub fn most_recent(&self) -> anyhow::Result<Option<Session>> {
        Ok(self
            .list_metadata_summaries()?
            .into_iter()
            .last()
            .map(|summary| summary.session))
    }

    pub(crate) fn prune_sessions(
        &self,
        retention_days: u64,
        active_session_id: Option<&str>,
    ) -> anyhow::Result<PruneSessionsReport> {
        self.prune_sessions_with(
            SystemTime::now(),
            retention_days,
            active_session_id,
            |path| fs::remove_file(path),
        )
    }

    fn prune_sessions_with(
        &self,
        now: SystemTime,
        retention_days: u64,
        active_session_id: Option<&str>,
        mut remove_file: impl FnMut(&Path) -> std::io::Result<()>,
    ) -> anyhow::Result<PruneSessionsReport> {
        let retention_secs = retention_days
            .checked_mul(86_400)
            .ok_or_else(|| anyhow::anyhow!(PRUNE_SESSIONS_USAGE))?;
        let cutoff = now
            .checked_sub(Duration::from_secs(retention_secs))
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let mut report = PruneSessionsReport {
            retention_days,
            deleted_ids: Vec::new(),
            skipped_active_id: None,
            failed_ids: Vec::new(),
            diagnostics: Vec::new(),
        };
        let candidates_report = self.prune_candidates()?;
        report.diagnostics = candidates_report.diagnostics;
        for candidate in candidates_report.candidates {
            if candidate.activity_time >= cutoff {
                continue;
            }
            if active_session_id == Some(candidate.session.id()) {
                report.skipped_active_id = Some(candidate.session.id().to_string());
                continue;
            }
            match remove_file(candidate.session.path()) {
                Ok(()) => {
                    let _ = fs::remove_file(metadata_path_for_session(&candidate.session));
                    report.deleted_ids.push(candidate.session.id().to_string());
                }
                Err(_) => report.failed_ids.push(candidate.session.id().to_string()),
            }
        }
        Ok(report)
    }

    fn prune_candidates(&self) -> anyhow::Result<PruneCandidatesReport> {
        if !self.root.exists() {
            return Ok(PruneCandidatesReport {
                candidates: Vec::new(),
                diagnostics: Vec::new(),
            });
        }
        let mut candidates = Vec::new();
        let mut diagnostics = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    push_session_diagnostic(
                        &mut diagnostics,
                        None,
                        format!("failed to read session directory entry: {error}"),
                    );
                    continue;
                }
            };
            let Ok(file_type) = entry.file_type() else {
                push_session_diagnostic(
                    &mut diagnostics,
                    None,
                    format!(
                        "failed to read session file type at {}",
                        entry.path().display()
                    ),
                );
                continue;
            };
            if !file_type.is_file() {
                continue;
            }
            let path = entry.path();
            let Some((id, path)) = session_from_entry(path) else {
                continue;
            };
            let id = match validate_session_id(id) {
                Ok(id) => id,
                Err(error) => {
                    push_session_diagnostic(
                        &mut diagnostics,
                        None,
                        format!("ignored invalid session file {}: {error}", path.display()),
                    );
                    continue;
                }
            };
            let expected_path = self.path_for_valid_id(&id)?;
            if path != expected_path {
                push_session_diagnostic(
                    &mut diagnostics,
                    Some(id),
                    format!(
                        "ignored session file with unexpected path {}",
                        path.display()
                    ),
                );
                continue;
            }
            let session = Session { id, path };
            let metadata = match session_metadata_for_listing(&session) {
                Ok(metadata) => metadata,
                Err(error) => {
                    report_session_diagnostic(
                        "metadata load for prune",
                        &metadata_path_for_session(&session),
                        &error,
                    );
                    push_session_diagnostic(
                        &mut diagnostics,
                        Some(session.id.clone()),
                        format!("failed to load session metadata for prune: {error}"),
                    );
                    continue;
                }
            };
            candidates.push(PruneCandidate {
                activity_time: metadata.activity_time(&session),
                session,
            });
        }
        Ok(PruneCandidatesReport {
            candidates,
            diagnostics,
        })
    }

    #[cfg(test)]
    fn prune_sessions_for_test(
        &self,
        now: SystemTime,
        retention_days: u64,
        active_session_id: Option<&str>,
        remove_file: impl FnMut(&Path) -> std::io::Result<()>,
    ) -> anyhow::Result<PruneSessionsReport> {
        self.prune_sessions_with(now, retention_days, active_session_id, remove_file)
    }

    fn path_for_valid_id(&self, id: &str) -> anyhow::Result<PathBuf> {
        let id = validate_session_id(id.to_string())?;
        Ok(self.root.join(format!("{id}.jsonl")))
    }
}

fn session_from_entry(path: PathBuf) -> Option<(String, PathBuf)> {
    if path
        .extension()
        .is_none_or(|extension| extension != "jsonl")
    {
        return None;
    }
    let id = path.file_stem()?.to_string_lossy().to_string();
    Some((id, path))
}

fn metadata_path_for_session(session: &Session) -> PathBuf {
    session.path.with_extension(SESSION_METADATA_EXTENSION)
}

fn jsonl_marker(session: &Session) -> anyhow::Result<JsonlMarker> {
    let metadata = fs::metadata(&session.path)?;
    Ok(JsonlMarker {
        len: metadata.len(),
        modified_ns: metadata.modified().ok().map(system_time_ns),
    })
}

fn jsonl_modified_time(session: &Session) -> Option<SystemTime> {
    session
        .path
        .metadata()
        .and_then(|metadata| metadata.modified())
        .ok()
}

fn system_time_ns(time: SystemTime) -> u128 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

fn read_session_metadata_with_policy(
    session: &Session,
    require_complete: bool,
) -> anyhow::Result<Option<SessionMetadataRecord>> {
    let path = metadata_path_for_session(session);
    if !path.exists() || !session.path.exists() {
        return Ok(None);
    }
    let Ok(bytes) = fs::read(&path) else {
        return Ok(None);
    };
    let Ok(record) = serde_json::from_slice::<SessionMetadataRecord>(&bytes) else {
        return Ok(None);
    };
    if record.schema_version != SESSION_METADATA_SCHEMA_VERSION
        || record.session_id != session.id
        || (require_complete && !record.complete)
    {
        return Ok(None);
    }
    let marker = jsonl_marker(session)?;
    if record.jsonl_len != marker.len || record.jsonl_modified_ns != marker.modified_ns {
        return Ok(None);
    }
    Ok(Some(record))
}

fn read_session_metadata(session: &Session) -> anyhow::Result<Option<SessionMetadataRecord>> {
    read_session_metadata_with_policy(session, true)
}

fn read_session_metadata_for_append(
    session: &Session,
) -> anyhow::Result<Option<SessionMetadataRecord>> {
    read_session_metadata_with_policy(session, false)
}

fn write_session_metadata(session: &Session, record: &SessionMetadataRecord) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec_pretty(record)?;
    atomic_write(&metadata_path_for_session(session), &bytes)
}

fn rebuild_session_metadata_from_jsonl(session: &Session) -> anyhow::Result<SessionMetadataRecord> {
    validate_session_id(session.id.clone())?;
    let marker = jsonl_marker(session)?;
    let mut record = SessionMetadataRecord::empty(session, marker, true);
    session.visit_events_tolerant_bounded(usize::MAX, usize::MAX, |event| {
        if event.session_id == session.id {
            record.apply_event(&event);
        }
    })?;
    let marker = jsonl_marker(session)?;
    record.jsonl_len = marker.len;
    record.jsonl_modified_ns = marker.modified_ns;
    if let Err(error) = write_session_metadata(session, &record) {
        report_session_diagnostic(
            "metadata sidecar write",
            &metadata_path_for_session(session),
            &error,
        );
    }
    Ok(record)
}

fn session_metadata_for_listing(session: &Session) -> anyhow::Result<SessionMetadataRecord> {
    if let Some(record) = read_session_metadata(session)? {
        return Ok(record);
    }
    rebuild_session_metadata_from_jsonl(session)
}

fn update_session_metadata_after_append(
    session: &Session,
    previous: Option<SessionMetadataRecord>,
    event: &SessionEvent,
) -> anyhow::Result<()> {
    if let Some(mut record) = previous {
        record.apply_event(event);
        let marker = jsonl_marker(session)?;
        record.jsonl_len = marker.len;
        record.jsonl_modified_ns = marker.modified_ns;
        write_session_metadata(session, &record)
    } else {
        let marker = jsonl_marker(session)?;
        let mut record = SessionMetadataRecord::empty(session, marker, false);
        record.apply_event(event);
        let marker = jsonl_marker(session)?;
        record.jsonl_len = marker.len;
        record.jsonl_modified_ns = marker.modified_ns;
        write_session_metadata(session, &record)
    }
}

fn session_metadata_summary(session: Session) -> anyhow::Result<SessionMetadataSummary> {
    let record = session_metadata_for_listing(&session)?;
    let latest_activity_time = record.activity_time(&session);
    Ok(SessionMetadataSummary {
        session,
        latest_activity_time,
        latest_title: record.latest_title,
    })
}

pub const SESSION_TITLE_EVENT: &str = SessionEventKind::SessionTitle.as_str();

/// Append a session event for paths where persistence is part of user-visible behavior.
///
/// Use this for CLI-managed user input, diagnostics, explicit session creation/resume flows,
/// and other user-visible append paths where failures should be returned to the caller.
pub fn record_session_event(
    session: Option<&Session>,
    cwd: &Path,
    event_type: impl AsRef<str>,
    payload: Value,
) -> anyhow::Result<()> {
    if let Some(session) = session {
        session.append_owned(SessionEvent::new(
            event_type.as_ref(),
            session.id().to_string(),
            cwd.to_path_buf(),
            payload,
        ))?;
    }
    Ok(())
}

/// Best-effort session event recording for runtime telemetry.
///
/// Use this for provider streaming chunks, tool call/result telemetry, automatic context cache
/// events, and other agent-internal events that must not abort an in-flight provider/tool run.
///
/// Returns append failures so callers can surface one bounded warning while continuing execution.
pub fn try_record_session_event(
    session: Option<&Session>,
    cwd: &Path,
    event_type: impl AsRef<str>,
    payload: Value,
) -> anyhow::Result<()> {
    record_session_event(session, cwd, event_type, payload)
}

pub fn sanitize_session_title(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_matches(|ch| matches!(ch, '"' | '\'' | '“' | '”' | '‘' | '’'));
    let collapsed = trimmed
        .chars()
        .map(|ch| {
            if matches!(ch, '"' | '\'' | '“' | '”' | '‘' | '’') {
                return ' ';
            }
            if ch.is_control() || ch.is_whitespace() {
                ' '
            } else {
                ch
            }
        })
        .collect::<String>();
    let collapsed = collapsed.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = collapsed
        .trim()
        .trim_matches(|ch| matches!(ch, '"' | '\'' | '“' | '”' | '‘' | '’'))
        .trim();
    if title.is_empty() {
        return None;
    }
    Some(
        title
            .chars()
            .take(crate::sessions::titles::SESSION_TITLE_MAX_CHARS)
            .collect(),
    )
}

pub fn record_session_title(
    session: &Session,
    cwd: &Path,
    title: &str,
    provider: &str,
    model: &str,
) -> anyhow::Result<()> {
    let Some(title) = sanitize_session_title(title) else {
        anyhow::bail!("session title is empty after sanitization");
    };
    session.append(&SessionEvent::new_kind(
        SessionEventKind::SessionTitle,
        session.id().to_string(),
        cwd.to_path_buf(),
        serde_json::json!({"title": title, "provider": provider, "model": model}),
    ))
}

pub(crate) const COMPACTION_SCHEMA_VERSION: u64 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CompactionCheckpoint {
    pub(crate) summary: String,
    pub(crate) provider: String,
    pub(crate) model: String,
    pub(crate) cutoff_event_count: usize,
    pub(crate) event_index: usize,
}

pub(crate) fn sanitize_compaction_summary(raw: &str) -> Option<String> {
    let cleaned = raw
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_control() && !matches!(ch, '\n' | '\t') {
                ' '
            } else {
                ch
            }
        })
        .collect::<String>();
    let redacted = redact_sensitive_text(cleaned.trim());
    if redacted.trim().is_empty() {
        None
    } else {
        Some(redacted.trim().to_string())
    }
}

pub(crate) fn record_session_compaction(
    session: &Session,
    cwd: &Path,
    summary: &str,
    provider: &str,
    model: &str,
    cutoff_event_count: usize,
) -> anyhow::Result<()> {
    let Some(summary) = sanitize_compaction_summary(summary) else {
        anyhow::bail!("compaction summary is empty after sanitization");
    };
    let provider = provider.trim();
    let model = model.trim();
    if provider.is_empty() || model.is_empty() {
        anyhow::bail!("compaction provider and model must be non-empty");
    }
    session.append(&SessionEvent::new_kind(
        SessionEventKind::Compaction,
        session.id().to_string(),
        cwd.to_path_buf(),
        serde_json::json!({
            "schema_version": COMPACTION_SCHEMA_VERSION,
            "summary": summary,
            "provider": provider,
            "model": model,
            "cutoff_event_count": cutoff_event_count,
        }),
    ))
}

pub(crate) fn latest_valid_compaction_checkpoint(
    session_id: &str,
    events: &[SessionEvent],
) -> (Option<CompactionCheckpoint>, Vec<String>) {
    let mut diagnostics = Vec::new();
    for (event_index, event) in events.iter().enumerate().rev() {
        if event.kind() != Some(SessionEventKind::Compaction) {
            continue;
        }
        match validate_compaction_checkpoint(session_id, event, event_index, events.len()) {
            Ok(checkpoint) => return (Some(checkpoint), diagnostics),
            Err(message) => diagnostics.push(message),
        }
    }
    (None, diagnostics)
}

fn validate_compaction_checkpoint(
    session_id: &str,
    event: &SessionEvent,
    event_index: usize,
    total_event_count: usize,
) -> Result<CompactionCheckpoint, String> {
    if event.session_id != session_id {
        return Err(format!(
            "ignored malformed compaction checkpoint at event_index={event_index}: session_id_mismatch"
        ));
    }
    let schema_version = event
        .payload
        .get("schema_version")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            format!(
                "ignored malformed compaction checkpoint at event_index={event_index}: missing_schema_version"
            )
        })?;
    if schema_version != COMPACTION_SCHEMA_VERSION {
        return Err(format!(
            "ignored malformed compaction checkpoint at event_index={event_index}: unsupported_schema_version"
        ));
    }
    let summary = event
        .payload
        .get("summary")
        .and_then(Value::as_str)
        .and_then(sanitize_compaction_summary)
        .ok_or_else(|| {
            format!(
                "ignored malformed compaction checkpoint at event_index={event_index}: empty_summary"
            )
        })?;
    let provider = required_non_blank_payload_string(event, "provider", event_index)?;
    let model = required_non_blank_payload_string(event, "model", event_index)?;
    let cutoff_event_count = event
        .payload
        .get("cutoff_event_count")
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| {
            format!(
                "ignored malformed compaction checkpoint at event_index={event_index}: missing_cutoff_event_count"
            )
        })?;
    if cutoff_event_count > event_index || cutoff_event_count > total_event_count {
        return Err(format!(
            "ignored malformed compaction checkpoint at event_index={event_index}: cutoff_event_count_out_of_bounds"
        ));
    }
    Ok(CompactionCheckpoint {
        summary,
        provider,
        model,
        cutoff_event_count,
        event_index,
    })
}

fn required_non_blank_payload_string(
    event: &SessionEvent,
    key: &str,
    event_index: usize,
) -> Result<String, String> {
    event.payload.get(key).and_then(Value::as_str).map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
        .ok_or_else(|| format!("ignored malformed compaction checkpoint at event_index={event_index}: missing_{key}"))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SessionTitleMetadata {
    pub(crate) latest_title: Option<String>,
    pub(crate) user_input_count: usize,
    pub(crate) first_user_input_text: Option<String>,
}

pub(crate) fn session_title_metadata(session: &Session) -> anyhow::Result<SessionTitleMetadata> {
    let mut metadata = SessionTitleMetadata::default();
    session.visit_events_tolerant_bounded(usize::MAX, usize::MAX, |event| match event.kind() {
        Some(SessionEventKind::SessionTitle) => {
            if let Some(title) = event.payload.get("title").and_then(Value::as_str)
                && let Some(title) = sanitize_session_title(title)
            {
                metadata.latest_title = Some(title);
            }
        }
        Some(SessionEventKind::UserInput) => {
            metadata.user_input_count = metadata.user_input_count.saturating_add(1);
            if metadata.first_user_input_text.is_none()
                && let Some(text) = event.payload.get("text").and_then(Value::as_str)
                && !text.trim().is_empty()
            {
                metadata.first_user_input_text = Some(text.to_string());
            }
        }
        _ => {}
    })?;
    Ok(metadata)
}

pub fn latest_session_title(session: &Session) -> anyhow::Result<Option<String>> {
    Ok(session_title_metadata(session)?.latest_title)
}

pub fn session_user_input_count(session: &Session) -> anyhow::Result<usize> {
    Ok(session_title_metadata(session)?.user_input_count)
}

pub fn validate_session_id(id: String) -> anyhow::Result<String> {
    if id.is_empty() {
        anyhow::bail!("session id must not be empty");
    }
    if id == "." || id == ".." || id.contains("..") {
        anyhow::bail!("session id must not contain '..'");
    }
    if id.contains('/') || id.contains('\\') {
        anyhow::bail!("session id must not contain path separators");
    }
    if PathBuf::from(&id).is_absolute() {
        anyhow::bail!("session id must not be an absolute path");
    }
    if !id
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '_' || character == '-')
    {
        anyhow::bail!("session id must match [A-Za-z0-9_-]+");
    }
    Ok(id)
}

fn redact_json_value(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(redact_sensitive_text(&text)),
        Value::Array(items) => Value::Array(items.into_iter().map(redact_json_value).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| {
                    let redacted = if is_credential_like_key(&key) {
                        match value {
                            Value::String(_) => Value::String("<redacted>".to_string()),
                            other => redact_json_value(other),
                        }
                    } else {
                        redact_json_value(value)
                    };
                    (key, redacted)
                })
                .collect(),
        ),
        other => other,
    }
}

#[cfg(test)]
fn latest_valid_event_timestamp_streaming(session: &Session) -> Option<SystemTime> {
    let file = fs::File::open(&session.path).ok()?;
    let mut latest = None;
    for line in BufReader::new(file).lines() {
        let Ok(line) = line else {
            continue;
        };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(event) = serde_json::from_str::<SessionEvent>(&line) else {
            continue;
        };
        let timestamp = SystemTime::from(event.timestamp);
        latest = Some(latest.map_or(timestamp, |current: SystemTime| current.max(timestamp)));
    }
    latest
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionReadDiagnostic {
    pub line: usize,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TolerantSessionEvents {
    pub events: Vec<SessionEvent>,
    pub diagnostics: Vec<SessionReadDiagnostic>,
}

const MAX_TOLERANT_READ_DIAGNOSTICS: usize = 64;

fn push_tolerant_read_diagnostic(
    diagnostics: &mut Vec<SessionReadDiagnostic>,
    omitted_count: &mut usize,
    diagnostic: SessionReadDiagnostic,
) {
    if diagnostics.len() < MAX_TOLERANT_READ_DIAGNOSTICS {
        diagnostics.push(diagnostic);
    } else {
        *omitted_count = omitted_count.saturating_add(1);
    }
}

fn finalize_tolerant_read_diagnostics(
    mut diagnostics: Vec<SessionReadDiagnostic>,
    omitted_count: usize,
) -> Vec<SessionReadDiagnostic> {
    if omitted_count == 0 {
        return diagnostics;
    }
    if diagnostics.len() == MAX_TOLERANT_READ_DIAGNOSTICS {
        diagnostics.pop();
    }
    diagnostics.push(SessionReadDiagnostic {
        line: 0,
        message: format!(
            "omitted {omitted_count} additional session JSONL diagnostics after cap of {MAX_TOLERANT_READ_DIAGNOSTICS}"
        ),
    });
    diagnostics
}

trait DurableSessionWriter {
    fn write_all_durable(&mut self, bytes: &[u8]) -> std::io::Result<()>;
    fn flush_durable(&mut self) -> std::io::Result<()>;
    fn sync_data_durable(&mut self) -> std::io::Result<()>;
}

impl DurableSessionWriter for fs::File {
    fn write_all_durable(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.write_all(bytes)
    }

    fn flush_durable(&mut self) -> std::io::Result<()> {
        self.flush()
    }

    fn sync_data_durable(&mut self) -> std::io::Result<()> {
        self.sync_data()
    }
}

fn append_event_line_durably(
    writer: &mut dyn DurableSessionWriter,
    event: &SessionEvent,
) -> anyhow::Result<()> {
    let mut line = serde_json::to_vec(event).context("failed to serialize session event")?;
    line.push(b'\n');
    writer
        .write_all_durable(&line)
        .context("failed to write session JSONL event")?;
    writer
        .flush_durable()
        .context("failed to flush session JSONL event")?;
    writer
        .sync_data_durable()
        .context("failed to sync session JSONL event")?;
    Ok(())
}

fn sync_session_parent_dir(parent: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        fs::File::open(parent)?.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        let _ = parent;
    }
    Ok(())
}

static SESSION_APPEND_LOCKS: OnceLock<Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>> = OnceLock::new();

fn session_append_lock(path: &Path) -> anyhow::Result<Arc<Mutex<()>>> {
    let key = normalize_session_append_lock_path(path);
    let registry = SESSION_APPEND_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut locks = registry
        .lock()
        .map_err(|_| anyhow::anyhow!("session append lock registry was poisoned"))?;
    if let Some(lock) = locks.get(&key).and_then(Weak::upgrade) {
        return Ok(lock);
    }
    locks.retain(|_, lock| lock.strong_count() > 0);
    let lock = Arc::new(Mutex::new(()));
    locks.insert(key, Arc::downgrade(&lock));
    Ok(lock)
}

fn normalize_session_append_lock_path(path: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    if let (Some(parent), Some(file_name)) = (path.parent(), path.file_name())
        && let Ok(parent) = parent.canonicalize()
    {
        return parent.join(file_name);
    }
    path.to_path_buf()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    id: String,
    path: PathBuf,
}

impl Session {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    #[cfg(test)]
    fn unchecked_for_test(id: String, path: PathBuf) -> Self {
        Self { id, path }
    }

    pub fn append(&self, event: &SessionEvent) -> anyhow::Result<()> {
        self.append_owned(event.clone())
    }

    fn append_owned(&self, mut event: SessionEvent) -> anyhow::Result<()> {
        validate_session_id(self.id.clone())?;
        validate_session_id(event.session_id.clone())?;
        if event.session_id != self.id {
            anyhow::bail!(
                "event session id {} does not match session {}",
                event.session_id,
                self.id
            );
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let append_lock = session_append_lock(&self.path)?;
        let _append_guard = append_lock
            .lock()
            .map_err(|_| anyhow::anyhow!("session append lock was poisoned"))?;
        let _file_guard = CrossProcessFileLock::acquire(&self.path)?;
        let previous_metadata = read_session_metadata_for_append(self).ok().flatten();
        let is_new_session_file = !self.path.exists();
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .with_context(|| format!("failed to open session JSONL at {}", self.path.display()))?;
        event.payload = redact_json_value(event.payload);
        append_event_line_durably(&mut file, &event).with_context(|| {
            format!("failed to append session JSONL at {}", self.path.display())
        })?;
        if is_new_session_file && let Some(parent) = self.path.parent() {
            sync_session_parent_dir(parent).with_context(|| {
                format!(
                    "failed to sync session JSONL parent directory at {}",
                    parent.display()
                )
            })?;
        }
        if let Err(error) = update_session_metadata_after_append(self, previous_metadata, &event) {
            report_session_diagnostic(
                "metadata sidecar update",
                &metadata_path_for_session(self),
                &error,
            );
        }
        Ok(())
    }

    pub fn read_events(&self) -> anyhow::Result<Vec<SessionEvent>> {
        validate_session_id(self.id.clone())?;
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        self.read_event_lines_streaming()?
            .map(|event_line| event_line.map(|(event, _)| event))
            .collect()
    }

    pub fn read_recent_events(
        &self,
        max_events: usize,
        max_bytes: usize,
    ) -> anyhow::Result<Vec<SessionEvent>> {
        validate_session_id(self.id.clone())?;
        if !self.path.exists() || max_events == 0 || max_bytes == 0 {
            return Ok(Vec::new());
        }
        let mut retained = VecDeque::new();
        let mut retained_bytes = 0usize;
        for event_line in self.read_event_lines_streaming()? {
            let (event, line_bytes) = event_line?;
            // Intentional: use original JSONL line bytes, not reserialized event size; preserve this hardening.
            retained_bytes = retained_bytes.saturating_add(line_bytes);
            retained.push_back((event, line_bytes));
            while retained.len() > max_events || retained_bytes > max_bytes {
                if let Some((_, bytes)) = retained.pop_front() {
                    retained_bytes = retained_bytes.saturating_sub(bytes);
                } else {
                    break;
                }
            }
        }
        Ok(retained.into_iter().map(|(event, _)| event).collect())
    }

    pub fn read_events_tolerant(&self) -> anyhow::Result<TolerantSessionEvents> {
        self.read_events_tolerant_bounded(usize::MAX, usize::MAX)
    }

    pub(crate) fn read_events_tolerant_bounded(
        &self,
        max_lines: usize,
        max_bytes: usize,
    ) -> anyhow::Result<TolerantSessionEvents> {
        let mut events = Vec::new();
        let diagnostics = self.visit_events_tolerant_bounded(max_lines, max_bytes, |event| {
            events.push(event);
        })?;
        Ok(TolerantSessionEvents {
            events,
            diagnostics,
        })
    }

    fn visit_events_tolerant_bounded(
        &self,
        max_lines: usize,
        max_bytes: usize,
        mut visit: impl FnMut(SessionEvent),
    ) -> anyhow::Result<Vec<SessionReadDiagnostic>> {
        validate_session_id(self.id.clone())?;
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let metadata_len = fs::metadata(&self.path)
            .map(|metadata| usize::try_from(metadata.len()).unwrap_or(usize::MAX))?;
        if metadata_len > max_bytes {
            anyhow::bail!(
                "session JSONL tolerant read limit exceeded at {}: {} bytes > {} bytes",
                self.path.display(),
                metadata_len,
                max_bytes
            );
        }
        let file = fs::File::open(&self.path)?;
        let mut diagnostics = Vec::new();
        let mut omitted_diagnostics = 0usize;
        let mut total_bytes = 0usize;
        for (index, line) in BufReader::new(file).lines().enumerate() {
            let line_number = index + 1;
            if line_number > max_lines {
                anyhow::bail!(
                    "session JSONL tolerant read limit exceeded at {}: {} lines > {} lines",
                    self.path.display(),
                    line_number,
                    max_lines
                );
            }
            match line {
                Ok(line) => {
                    let line_bytes = line.len() + 1;
                    total_bytes = total_bytes.saturating_add(line_bytes);
                    if total_bytes > max_bytes {
                        anyhow::bail!(
                            "session JSONL tolerant read limit exceeded at {} line {}: {} bytes > {} bytes",
                            self.path.display(),
                            line_number,
                            total_bytes,
                            max_bytes
                        );
                    }
                    match serde_json::from_str::<SessionEvent>(&line) {
                        Ok(event) => visit(event),
                        Err(error) => push_tolerant_read_diagnostic(
                            &mut diagnostics,
                            &mut omitted_diagnostics,
                            SessionReadDiagnostic {
                                line: line_number,
                                message: format!(
                                    "failed to parse session JSONL at {} line {}: {error}",
                                    self.path.display(),
                                    line_number
                                ),
                            },
                        ),
                    }
                }
                Err(error) => push_tolerant_read_diagnostic(
                    &mut diagnostics,
                    &mut omitted_diagnostics,
                    SessionReadDiagnostic {
                        line: line_number,
                        message: format!(
                            "failed to read session JSONL at {} line {}: {error}",
                            self.path.display(),
                            line_number
                        ),
                    },
                ),
            }
        }
        Ok(finalize_tolerant_read_diagnostics(
            diagnostics,
            omitted_diagnostics,
        ))
    }

    pub fn read_recent_events_tolerant(
        &self,
        max_events: usize,
        max_bytes: usize,
    ) -> anyhow::Result<TolerantSessionEvents> {
        validate_session_id(self.id.clone())?;
        if !self.path.exists() || max_events == 0 || max_bytes == 0 {
            return Ok(TolerantSessionEvents {
                events: Vec::new(),
                diagnostics: Vec::new(),
            });
        }
        let file = fs::File::open(&self.path)?;
        let mut retained = VecDeque::new();
        let mut retained_bytes = 0usize;
        let mut malformed_bytes = 0usize;
        let mut diagnostics = Vec::new();
        let mut omitted_diagnostics = 0usize;
        for (index, line) in BufReader::new(file).lines().enumerate() {
            let line_number = index + 1;
            match line {
                Ok(line) => {
                    let line_bytes = line.len() + 1;
                    match serde_json::from_str::<SessionEvent>(&line) {
                        Ok(event) => {
                            retained_bytes = retained_bytes.saturating_add(line_bytes);
                            retained.push_back((event, line_bytes));
                            while retained.len() > max_events || retained_bytes > max_bytes {
                                if let Some((_, bytes)) = retained.pop_front() {
                                    retained_bytes = retained_bytes.saturating_sub(bytes);
                                } else {
                                    break;
                                }
                            }
                        }
                        Err(error) => {
                            malformed_bytes = malformed_bytes.saturating_add(line_bytes);
                            if malformed_bytes > max_bytes {
                                anyhow::bail!(
                                    "session JSONL tolerant recent read limit exceeded at {} line {}: {} malformed bytes > {} bytes",
                                    self.path.display(),
                                    line_number,
                                    malformed_bytes,
                                    max_bytes
                                );
                            }
                            push_tolerant_read_diagnostic(
                                &mut diagnostics,
                                &mut omitted_diagnostics,
                                SessionReadDiagnostic {
                                    line: line_number,
                                    message: format!(
                                        "failed to parse session JSONL at {} line {}: {error}",
                                        self.path.display(),
                                        line_number
                                    ),
                                },
                            );
                        }
                    }
                }
                Err(error) => push_tolerant_read_diagnostic(
                    &mut diagnostics,
                    &mut omitted_diagnostics,
                    SessionReadDiagnostic {
                        line: line_number,
                        message: format!(
                            "failed to read session JSONL at {} line {}: {error}",
                            self.path.display(),
                            line_number
                        ),
                    },
                ),
            }
        }
        Ok(TolerantSessionEvents {
            events: retained.into_iter().map(|(event, _)| event).collect(),
            diagnostics: finalize_tolerant_read_diagnostics(diagnostics, omitted_diagnostics),
        })
    }

    pub fn latest_event_timestamp_bounded(&self) -> anyhow::Result<Option<SystemTime>> {
        validate_session_id(self.id.clone())?;
        if !self.path.exists() {
            return Ok(None);
        }
        let mut latest = None;
        for event_line in self.read_event_lines_streaming()? {
            let timestamp = SystemTime::from(event_line?.0.timestamp);
            latest = Some(latest.map_or(timestamp, |current: SystemTime| current.max(timestamp)));
        }
        Ok(latest)
    }

    fn read_event_lines_streaming(
        &self,
    ) -> anyhow::Result<impl Iterator<Item = anyhow::Result<(SessionEvent, usize)>> + '_> {
        let file = fs::File::open(&self.path)?;
        Ok(BufReader::new(file)
            .lines()
            .enumerate()
            .map(|(index, line)| {
                let line = line.map_err(|error| {
                    anyhow::anyhow!(
                        "failed to read session JSONL at {} line {}: {error}",
                        self.path.display(),
                        index + 1
                    )
                })?;
                // Intentional accounting: retain the original line size to avoid per-event reserialization.
                let line_bytes = line.len() + 1;
                let event = serde_json::from_str::<SessionEvent>(&line).map_err(|error| {
                    anyhow::anyhow!(
                        "failed to parse session JSONL at {} line {}: {error}",
                        self.path.display(),
                        index + 1
                    )
                })?;
                Ok((event, line_bytes))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Timelike};
    use serde_json::json;
    use tempfile::TempDir;

    #[test]
    fn compaction_checkpoint_appends_round_trip_and_redacts_summary() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        record_session_compaction(
            &session,
            temp.path(),
            "summary with sk-testSecret123456",
            "provider-a",
            "model-a",
            0,
        )
        .unwrap();

        let events = session.read_events().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "compaction");
        assert_eq!(
            events[0].payload["schema_version"],
            COMPACTION_SCHEMA_VERSION
        );
        assert_eq!(events[0].payload["provider"], "provider-a");
        assert_eq!(events[0].payload["model"], "model-a");
        assert_eq!(events[0].payload["cutoff_event_count"], 0);
        assert!(
            !events[0].payload["summary"]
                .to_string()
                .contains("sk-testSecret")
        );

        let (checkpoint, diagnostics) = latest_valid_compaction_checkpoint(session.id(), &events);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let checkpoint = checkpoint.unwrap();
        assert_eq!(checkpoint.provider, "provider-a");
        assert_eq!(checkpoint.model, "model-a");
        assert_eq!(checkpoint.cutoff_event_count, 0);
        assert_eq!(checkpoint.event_index, 0);
    }

    #[test]
    fn compaction_checkpoint_rejects_empty_summary() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();

        let error = record_session_compaction(&session, temp.path(), " \n\t ", "p", "m", 0)
            .unwrap_err()
            .to_string();

        assert!(error.contains("empty"), "{error}");
        assert!(session.read_events().unwrap().is_empty());
    }

    #[test]
    fn latest_valid_compaction_falls_back_after_malformed_or_mismatched_latest() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("safe").unwrap();
        let valid = SessionEvent::new_kind(
            SessionEventKind::Compaction,
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({
                "schema_version": COMPACTION_SCHEMA_VERSION,
                "summary":"valid summary",
                "provider":"p",
                "model":"m",
                "cutoff_event_count": 0,
            }),
        );
        let malformed = SessionEvent::new_kind(
            SessionEventKind::Compaction,
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"schema_version": COMPACTION_SCHEMA_VERSION, "summary":" "}),
        );
        let mismatched = SessionEvent::new_kind(
            SessionEventKind::Compaction,
            "other".to_string(),
            temp.path().to_path_buf(),
            json!({
                "schema_version": COMPACTION_SCHEMA_VERSION,
                "summary":"wrong session",
                "provider":"p",
                "model":"m",
                "cutoff_event_count": 2,
            }),
        );

        let (checkpoint, diagnostics) = latest_valid_compaction_checkpoint(
            session.id(),
            &[valid.clone(), malformed, mismatched],
        );

        assert_eq!(checkpoint.unwrap().summary, "valid summary");
        assert_eq!(diagnostics.len(), 2);
        assert!(
            diagnostics
                .iter()
                .any(|message| message.contains("session_id_mismatch"))
        );
        assert!(
            diagnostics
                .iter()
                .any(|message| message.contains("empty_summary"))
        );
        assert!(!diagnostics.join("\n").contains("wrong session"));
    }

    #[test]
    fn session_titles_sanitize_round_trip_and_latest_wins() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();

        assert_eq!(latest_session_title(&session).unwrap(), None);
        assert_eq!(
            sanitize_session_title(" \"Fix parser\"\nnow "),
            Some("Fix parser now".to_string())
        );
        assert_eq!(sanitize_session_title("\n\t\r"), None);
        assert_eq!(
            sanitize_session_title(&"é".repeat(60))
                .unwrap()
                .chars()
                .count(),
            50
        );

        record_session_title(
            &session,
            temp.path(),
            "First title",
            "provider-a",
            "model-a",
        )
        .unwrap();
        record_session_title(
            &session,
            temp.path(),
            "'Second title'",
            "provider-b",
            "model-b",
        )
        .unwrap();

        let events = session.read_events().unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_type, SESSION_TITLE_EVENT);
        assert_eq!(events[0].payload["title"], "First title");
        assert_eq!(events[0].payload["provider"], "provider-a");
        assert_eq!(events[0].payload["model"], "model-a");
        assert!(events[0].payload.get("access_token").is_none());
        assert_eq!(
            latest_session_title(&session).unwrap().as_deref(),
            Some("Second title")
        );
    }

    #[test]
    fn session_user_input_count_supports_first_message_trigger() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        assert_eq!(session_user_input_count(&session).unwrap(), 0);
        record_session_event(
            Some(&session),
            temp.path(),
            "user_input",
            json!({"text":"one"}),
        )
        .unwrap();
        assert_eq!(session_user_input_count(&session).unwrap(), 1);
        record_session_event(
            Some(&session),
            temp.path(),
            "user_input",
            json!({"text":"two"}),
        )
        .unwrap();
        assert_eq!(session_user_input_count(&session).unwrap(), 2);
    }

    #[test]
    fn session_title_metadata_uses_first_persisted_non_empty_text() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        record_session_event(
            Some(&session),
            temp.path(),
            "diagnostic",
            json!({"text":"ignore"}),
        )
        .unwrap();
        record_session_event(
            Some(&session),
            temp.path(),
            "user_input",
            json!({"text":"   "}),
        )
        .unwrap();
        record_session_event(
            Some(&session),
            temp.path(),
            "user_input",
            json!({"text":"first durable prompt"}),
        )
        .unwrap();
        record_session_event(
            Some(&session),
            temp.path(),
            "user_input",
            json!({"text":"second prompt"}),
        )
        .unwrap();

        assert_eq!(
            session_title_metadata(&session)
                .unwrap()
                .first_user_input_text
                .as_deref(),
            Some("first durable prompt")
        );
    }

    #[test]
    fn session_title_and_user_count_tolerate_malformed_lines() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("safe").unwrap();
        let first_title = SessionEvent::new_kind(
            SessionEventKind::SessionTitle,
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"title":"First title", "provider":"p", "model":"m"}),
        );
        let user_input = SessionEvent::new_kind(
            SessionEventKind::UserInput,
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"one"}),
        );
        let latest_title = SessionEvent::new_kind(
            SessionEventKind::SessionTitle,
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"title":"Latest title", "provider":"p", "model":"m"}),
        );
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        fs::write(
            session.path(),
            format!(
                "{}\nnot json\n{}\n{}\n",
                serde_json::to_string(&first_title).unwrap(),
                serde_json::to_string(&user_input).unwrap(),
                serde_json::to_string(&latest_title).unwrap()
            ),
        )
        .unwrap();

        assert!(session.read_events().is_err());
        let metadata = session_title_metadata(&session).unwrap();
        assert_eq!(metadata.latest_title.as_deref(), Some("Latest title"));
        assert_eq!(metadata.user_input_count, 1);
        assert_eq!(metadata.first_user_input_text.as_deref(), Some("one"));
        assert_eq!(
            latest_session_title(&session).unwrap().as_deref(),
            Some("Latest title")
        );
        assert_eq!(session_user_input_count(&session).unwrap(), 1);
    }

    #[test]
    fn session_jsonl_append_and_read_round_trip() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let event = SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"hello"}),
        );
        session.append(&event).unwrap();

        let events = session.read_events().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "user_input");
        assert_eq!(events[0].payload["text"], "hello");
    }

    #[test]
    fn session_append_lock_is_shared_per_jsonl_path() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("session.jsonl");

        let first = session_append_lock(&path).unwrap();
        let second = session_append_lock(&path).unwrap();
        let other = session_append_lock(&temp.path().join("other.jsonl")).unwrap();

        assert!(Arc::ptr_eq(&first, &second));
        assert!(!Arc::ptr_eq(&first, &other));
    }

    #[test]
    fn concurrent_session_appends_remain_parseable_jsonl() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let mut handles = Vec::new();
        for index in 0..24 {
            let session = session.clone();
            let cwd = temp.path().to_path_buf();
            handles.push(std::thread::spawn(move || {
                let event = SessionEvent::new(
                    "diagnostic",
                    session.id().to_string(),
                    cwd,
                    json!({"index": index}),
                );
                session.append(&event).unwrap();
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }

        let tolerant = session.read_events_tolerant().unwrap();
        assert!(
            tolerant.diagnostics.is_empty(),
            "{:?}",
            tolerant.diagnostics
        );
        assert_eq!(tolerant.events.len(), 24);
    }

    #[test]
    fn session_event_kind_preserves_jsonl_event_type_strings() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let event = SessionEvent::new_kind(
            SessionEventKind::UserInput,
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"hello"}),
        );

        let serialized = serde_json::to_value(&event).unwrap();
        assert_eq!(
            serialized["event_type"],
            SessionEventKind::UserInput.as_str()
        );
        assert!(serialized.get("kind").is_none());
        assert_eq!(event.kind(), Some(SessionEventKind::UserInput));
    }

    #[test]
    fn hook_lifecycle_event_kind_is_local_only() {
        assert_eq!(SessionEventKind::HookLifecycle.as_str(), "hook_lifecycle");
        assert_eq!(
            SessionEventKind::parse("hook_lifecycle"),
            Some(SessionEventKind::HookLifecycle)
        );
        assert!(SessionEventKind::HookLifecycle.is_local_only());
        assert_eq!(
            SessionEventKind::HookContextInjection.as_str(),
            "hook_context_injection"
        );
        assert_eq!(
            SessionEventKind::parse("hook_context_injection"),
            Some(SessionEventKind::HookContextInjection)
        );
        assert!(SessionEventKind::HookContextInjection.is_local_only());
        assert_eq!(
            SessionEventKind::ProviderContextItem.as_str(),
            "provider_context_item"
        );
        assert_eq!(SessionEventKind::AbortRecovery.as_str(), "abort_recovery");
        assert_eq!(
            SessionEventKind::parse("abort_recovery"),
            Some(SessionEventKind::AbortRecovery)
        );
        assert!(SessionEventKind::AbortRecovery.is_local_only());
        assert!(!SessionEventKind::ProviderContextItem.is_local_only());
        assert!(!SessionEventKind::ReasoningSummary.is_local_only());
        assert!(!SessionEventKind::ToolResult.is_local_only());
        assert_eq!(
            SessionEvent::new(
                "future_event",
                "safe".to_string(),
                PathBuf::new(),
                json!({})
            )
            .kind(),
            None
        );
    }

    #[test]
    fn session_event_kind_tolerates_unknown_legacy_event_type() {
        let temp = TempDir::new().unwrap();
        let event = SessionEvent::new(
            "legacy_future_event",
            "legacy-session".to_string(),
            temp.path().to_path_buf(),
            json!({"value":1}),
        );
        let line = serde_json::to_string(&event).unwrap();
        let parsed: SessionEvent = serde_json::from_str(&line).unwrap();

        assert_eq!(parsed.event_type, "legacy_future_event");
        assert_eq!(parsed.kind(), None);
        assert_eq!(parsed.payload["value"], 1);
    }

    #[test]
    fn session_open_rejects_unsafe_ids_before_joining_paths() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        for id in [
            "",
            "..",
            "../escape",
            "nested/id",
            "nested\\id",
            "/absolute",
            "bad.jsonl",
        ] {
            assert!(manager.open(id).is_err(), "accepted unsafe id {id:?}");
        }
        assert!(manager.open("safe_ID-123").is_ok());
    }

    #[test]
    fn session_append_rejects_mismatched_or_unsafe_event_ids() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("safe").unwrap();
        let mismatched = SessionEvent::new(
            "user_input",
            "other".to_string(),
            temp.path().to_path_buf(),
            json!({"text":"hello"}),
        );
        assert!(session.append(&mismatched).is_err());

        let unsafe_event = SessionEvent::new(
            "user_input",
            "../escape".to_string(),
            temp.path().to_path_buf(),
            json!({"text":"hello"}),
        );
        assert!(session.append(&unsafe_event).is_err());
    }

    #[test]
    fn continue_uses_most_recent_session_by_latest_event_timestamp() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        fs::create_dir_all(temp.path().join("sessions")).unwrap();

        let z_old = manager.open("zzzz").unwrap();
        let a_new = manager.open("aaaa").unwrap();

        let z_old_event = event_at(&z_old, temp.path(), 2024, 1, 3);
        fs::write(
            z_old.path(),
            format!("{}\n", serde_json::to_string(&z_old_event).unwrap()),
        )
        .unwrap();

        let a_latest_outside_tail = event_at(&a_new, temp.path(), 2024, 1, 4);
        let a_tail_older = event_at(&a_new, temp.path(), 2024, 1, 2);
        fs::write(
            a_new.path(),
            format!(
                "{}\n{}\n{}\n",
                serde_json::to_string(&a_latest_outside_tail).unwrap(),
                "not-json".repeat(300 * 1024),
                serde_json::to_string(&a_tail_older).unwrap()
            ),
        )
        .unwrap();

        let sessions = manager.list().unwrap();
        assert_eq!(sessions.last().unwrap().id(), "aaaa");
        assert_eq!(manager.most_recent().unwrap().unwrap().id(), "aaaa");
    }

    #[test]
    fn session_list_activity_streams_latest_valid_timestamp_without_event_vec() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let older = manager.open("older").unwrap();
        let newer = manager.open("newer").unwrap();
        let older_event = event_at(&older, temp.path(), 2024, 1, 1);
        let newer_event = event_at(&newer, temp.path(), 2024, 1, 2);
        fs::create_dir_all(newer.path().parent().unwrap()).unwrap();
        fs::write(
            older.path(),
            format!("{}\n", serde_json::to_string(&older_event).unwrap()),
        )
        .unwrap();
        fs::write(
            newer.path(),
            format!(
                "not json\n{}\n",
                serde_json::to_string(&newer_event).unwrap()
            ),
        )
        .unwrap();

        let sessions = manager.list().unwrap();

        assert_eq!(sessions.last().unwrap().id(), "newer");
        assert_eq!(
            latest_valid_event_timestamp_streaming(&newer),
            Some(SystemTime::from(newer_event.timestamp))
        );
    }

    #[test]
    fn session_activity_streaming_uses_latest_valid_event_across_full_file() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("tail-session").unwrap();
        let old = event_at(&session, temp.path(), 2024, 1, 1);
        let recent = event_at(&session, temp.path(), 2024, 1, 2);
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        fs::write(
            session.path(),
            format!(
                "{}\n{}\nnot json\n",
                serde_json::to_string(&old).unwrap(),
                serde_json::to_string(&recent).unwrap()
            ),
        )
        .unwrap();

        assert_eq!(
            latest_valid_event_timestamp_streaming(&session),
            Some(SystemTime::from(recent.timestamp))
        );
    }

    #[test]
    fn record_session_event_propagates_append_failure() {
        let temp = TempDir::new().unwrap();
        let invalid_session =
            Session::unchecked_for_test("../unsafe".to_string(), temp.path().join("unsafe.jsonl"));

        let error = record_session_event(
            Some(&invalid_session),
            temp.path(),
            "diagnostic",
            json!({"message":"persist me"}),
        )
        .unwrap_err();

        assert!(error.to_string().contains("must not contain '..'"));
        assert!(!invalid_session.path().exists());
    }

    #[test]
    fn recent_and_latest_session_reads_are_bounded_streaming_paths() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        for index in 0..25 {
            session
                .append(&SessionEvent::new(
                    "event",
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    json!({"index": index}),
                ))
                .unwrap();
        }
        let recent = session.read_recent_events(3, 4096).unwrap();
        assert_eq!(recent.len(), 3);
        assert_eq!(recent[0].payload["index"], 22);
        assert!(session.latest_event_timestamp_bounded().unwrap().is_some());
        assert_eq!(manager.most_recent().unwrap().unwrap().id(), session.id());
    }

    #[test]
    fn read_recent_events_uses_original_jsonl_line_bytes() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let padded = SessionEvent::new(
            "event",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"index": 1}),
        );
        let recent = SessionEvent::new(
            "event",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"index": 2}),
        );
        let padded_compact_len = serde_json::to_vec(&padded).unwrap().len();
        let mut padded_line = serde_json::to_value(&padded).unwrap();
        padded_line["padding"] = json!("x".repeat(2048));
        let padded_line = serde_json::to_string(&padded_line).unwrap();
        let recent_line = serde_json::to_string(&recent).unwrap();
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        fs::write(session.path(), format!("{padded_line}\n{recent_line}\n")).unwrap();

        let max_bytes = padded_compact_len + recent_line.len() + 2;
        let events = session.read_recent_events(10, max_bytes).unwrap();

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].payload["index"], 2);
    }

    #[test]
    fn session_metadata_sidecar_excludes_raw_transcript_and_secrets() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"raw prompt secret sk-testSecret123456", "api_key":"abc123"}),
            ))
            .unwrap();
        session
            .append(&SessionEvent::new(
                "tool_result",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"result":{"content":"tool output bearer secret-token"}}),
            ))
            .unwrap();
        record_session_title(
            &session,
            temp.path(),
            "Safe Indexed Title",
            "provider-a",
            "model-a",
        )
        .unwrap();

        let sidecar = fs::read_to_string(metadata_path_for_session(&session)).unwrap();

        assert!(sidecar.contains("Safe Indexed Title"));
        for forbidden in [
            "raw prompt secret",
            "sk-testSecret123456",
            "api_key",
            "abc123",
            "tool output",
            "bearer secret-token",
            "provider-a",
            "model-a",
            "access_token",
            "account_id",
        ] {
            assert!(!sidecar.contains(forbidden), "sidecar leaked {forbidden}");
        }
    }

    #[test]
    fn most_recent_uses_valid_sidecar_without_parsing_jsonl() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("indexed-session").unwrap();
        let event = event_at(&session, temp.path(), 2024, 1, 5);
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        fs::write(
            session.path(),
            format!("{}\n", serde_json::to_string(&event).unwrap()),
        )
        .unwrap();
        let mut record = rebuild_session_metadata_from_jsonl(&session).unwrap();
        fs::write(
            session.path(),
            "not valid jsonl but marker matches sidecar\n",
        )
        .unwrap();
        let marker = jsonl_marker(&session).unwrap();
        record.jsonl_len = marker.len;
        record.jsonl_modified_ns = marker.modified_ns;
        write_session_metadata(&session, &record).unwrap();

        let latest = manager.most_recent().unwrap().unwrap();

        assert_eq!(latest.id(), session.id());
    }

    #[test]
    fn corrupt_sidecar_falls_back_to_jsonl_and_rebuilds() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("fallback-session").unwrap();
        let event = event_at(&session, temp.path(), 2024, 2, 1);
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        fs::write(
            session.path(),
            format!("{}\n", serde_json::to_string(&event).unwrap()),
        )
        .unwrap();
        fs::write(metadata_path_for_session(&session), "{not json").unwrap();

        let sessions = manager.list().unwrap();
        let rebuilt: SessionMetadataRecord =
            serde_json::from_slice(&fs::read(metadata_path_for_session(&session)).unwrap())
                .unwrap();

        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id(), session.id());
        assert_eq!(rebuilt.session_id, session.id());
        assert_eq!(rebuilt.latest_activity_timestamp, Some(event.timestamp));
    }

    #[test]
    fn list_metadata_report_surfaces_invalid_session_entries_without_failing() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        fs::create_dir_all(temp.path().join("sessions")).unwrap();
        let valid = manager.open("valid-session").unwrap();
        append_event_at(&valid, temp.path(), 2024, 2, 1);
        fs::write(temp.path().join("sessions/bad.name.jsonl"), "{}").unwrap();

        let report = manager.list_metadata_report().unwrap();

        assert_eq!(report.summaries.len(), 1);
        assert_eq!(report.summaries[0].session.id(), "valid-session");
        assert_eq!(report.diagnostics.len(), 1);
        assert!(report.diagnostics[0].message.contains("invalid session"));
    }

    #[test]
    fn append_without_metadata_writes_incomplete_sidecar_without_jsonl_rebuild() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("missing-sidecar").unwrap();
        let old_title = SessionEvent::new_kind(
            SessionEventKind::SessionTitle,
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"title":"Old Title", "provider":"p", "model":"m"}),
        );
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        fs::write(
            session.path(),
            format!("{}\n", serde_json::to_string(&old_title).unwrap()),
        )
        .unwrap();

        session
            .append(&SessionEvent::new(
                "diagnostic",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"message":"new append"}),
            ))
            .unwrap();

        let append_record: SessionMetadataRecord =
            serde_json::from_slice(&fs::read(metadata_path_for_session(&session)).unwrap())
                .unwrap();
        assert!(!append_record.complete);
        assert_eq!(append_record.latest_title, None);

        let summaries = manager.list_metadata_summaries().unwrap();
        let rebuilt: SessionMetadataRecord =
            serde_json::from_slice(&fs::read(metadata_path_for_session(&session)).unwrap())
                .unwrap();
        assert_eq!(summaries[0].latest_title.as_deref(), Some("Old Title"));
        assert!(rebuilt.complete);
    }

    #[test]
    fn metadata_sidecar_write_failure_warns_but_append_succeeds() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("metadata-fails").unwrap();
        fs::create_dir_all(metadata_path_for_session(&session)).unwrap();

        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"durable"}),
            ))
            .unwrap();

        let events = session.read_events().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].payload["text"], "durable");
        assert!(metadata_path_for_session(&session).is_dir());
    }

    #[test]
    fn concurrent_session_appends_update_metadata_without_losing_latest() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let mut handles = Vec::new();
        for index in 0..16 {
            let session = session.clone();
            let cwd = temp.path().to_path_buf();
            handles.push(std::thread::spawn(move || {
                let mut event = SessionEvent::new(
                    "diagnostic",
                    session.id().to_string(),
                    cwd,
                    json!({"index": index}),
                );
                event.timestamp = Utc.with_ymd_and_hms(2024, 3, 1, 0, 0, index).unwrap();
                session.append(&event).unwrap();
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }

        let record: SessionMetadataRecord =
            serde_json::from_slice(&fs::read(metadata_path_for_session(&session)).unwrap())
                .unwrap();
        let tolerant = session.read_events_tolerant().unwrap();

        assert!(tolerant.diagnostics.is_empty());
        assert_eq!(tolerant.events.len(), 16);
        assert_eq!(record.latest_activity_timestamp.unwrap().second(), 15);
    }

    #[test]
    fn redacted_session_events_remain_readable_for_resume() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let secret = "sk-testSecret123456";
        session
            .append(&SessionEvent::new(
                "tool_result",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"tool":"bash", "success": true, "output": secret}),
            ))
            .unwrap();
        let events = session.read_events().unwrap();
        assert_eq!(events[0].event_type, "tool_result");
        assert_eq!(events[0].payload["tool"], "bash");
        assert_eq!(events[0].payload["success"], true);
        assert!(!events[0].payload.to_string().contains(secret));
    }

    #[test]
    fn redaction_preserves_numeric_token_usage_fields() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                "usage",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({
                    "input_tokens": 12,
                    "output_tokens": 34,
                    "cache_creation_input_tokens": 56,
                    "token_estimate": 78,
                    "access_token": "secret-token",
                }),
            ))
            .unwrap();
        let payload = session.read_events().unwrap().remove(0).payload;
        assert_eq!(payload["input_tokens"], 12);
        assert_eq!(payload["output_tokens"], 34);
        assert_eq!(payload["cache_creation_input_tokens"], 56);
        assert_eq!(payload["token_estimate"], 78);
        assert_eq!(payload["access_token"], "<redacted>");
    }

    #[test]
    fn session_append_flushes_and_syncs_event_line() {
        #[derive(Default)]
        struct RecordingWriter {
            bytes: Vec<u8>,
            flushed: bool,
            synced: bool,
        }

        impl DurableSessionWriter for RecordingWriter {
            fn write_all_durable(&mut self, bytes: &[u8]) -> std::io::Result<()> {
                self.bytes.extend_from_slice(bytes);
                Ok(())
            }

            fn flush_durable(&mut self) -> std::io::Result<()> {
                self.flushed = true;
                Ok(())
            }

            fn sync_data_durable(&mut self) -> std::io::Result<()> {
                self.synced = true;
                Ok(())
            }
        }

        let temp = TempDir::new().unwrap();
        let event = SessionEvent::new(
            "user_input",
            "safe".to_string(),
            temp.path().to_path_buf(),
            json!({"text":"hello"}),
        );
        let mut writer = RecordingWriter::default();

        append_event_line_durably(&mut writer, &event).unwrap();

        assert!(writer.flushed);
        assert!(writer.synced);
        assert!(writer.bytes.ends_with(b"\n"));
        let parsed: SessionEvent = serde_json::from_slice(&writer.bytes[..writer.bytes.len() - 1])
            .expect("durable append writes one valid JSONL event");
        assert_eq!(parsed.event_type, "user_input");
    }

    #[test]
    fn tolerant_read_reports_malformed_lines_without_payload_leak() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("safe").unwrap();
        let first = SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"before"}),
        );
        let second = SessionEvent::new(
            "assistant_output",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"after"}),
        );
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        fs::write(
            session.path(),
            format!(
                "{}\n{{\"access_token\":\"secret-token\",\n{}\n",
                serde_json::to_string(&first).unwrap(),
                serde_json::to_string(&second).unwrap()
            ),
        )
        .unwrap();

        assert!(session.read_events().is_err());
        let tolerant = session.read_events_tolerant().unwrap();

        assert_eq!(tolerant.events.len(), 2);
        assert_eq!(tolerant.events[0].payload["text"], "before");
        assert_eq!(tolerant.events[1].payload["text"], "after");
        assert_eq!(tolerant.diagnostics.len(), 1);
        assert_eq!(tolerant.diagnostics[0].line, 2);
        assert!(tolerant.diagnostics[0].message.contains("line 2"));
        assert!(!tolerant.diagnostics[0].message.contains("secret-token"));
    }

    #[test]
    fn tolerant_session_read_caps_malformed_diagnostics() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("safe").unwrap();
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        let mut lines = Vec::new();
        for index in 0..(MAX_TOLERANT_READ_DIAGNOSTICS + 10) {
            lines.push(format!("not json {index}"));
        }
        fs::write(session.path(), lines.join("\n")).unwrap();

        let tolerant = session.read_events_tolerant().unwrap();

        assert!(tolerant.events.is_empty());
        assert_eq!(tolerant.diagnostics.len(), MAX_TOLERANT_READ_DIAGNOSTICS);
        let summary = tolerant.diagnostics.last().unwrap();
        assert_eq!(summary.line, 0);
        assert!(summary.message.contains("omitted 10 additional"));
        assert!(summary.message.contains("cap of 64"));
        assert!(
            !tolerant
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.message.contains("not json"))
        );
    }

    #[test]
    fn read_recent_events_tolerant_preserves_valid_events_after_malformed_line() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("safe").unwrap();
        let old = SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"old"}),
        );
        let recent = SessionEvent::new(
            "assistant_output",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"recent"}),
        );
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        fs::write(
            session.path(),
            format!(
                "{}\nnot json\n{}\n",
                serde_json::to_string(&old).unwrap(),
                serde_json::to_string(&recent).unwrap()
            ),
        )
        .unwrap();

        let tolerant = session.read_recent_events_tolerant(10, 4096).unwrap();

        assert_eq!(tolerant.events.len(), 2);
        assert_eq!(tolerant.events[1].payload["text"], "recent");
        assert_eq!(tolerant.diagnostics[0].line, 2);
        assert!(!tolerant.diagnostics[0].message.contains("not json"));
    }

    #[test]
    fn read_recent_events_tolerant_bounds_malformed_input_bytes() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("safe").unwrap();
        let valid = SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"valid"}),
        );
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        let malformed = "{".repeat(128);
        fs::write(
            session.path(),
            format!("{}\n{malformed}\n", serde_json::to_string(&valid).unwrap()),
        )
        .unwrap();

        let error = session
            .read_recent_events_tolerant(10, 64)
            .unwrap_err()
            .to_string();

        assert!(
            error.contains("tolerant recent read limit exceeded"),
            "{error}"
        );
        assert!(error.contains("malformed bytes"), "{error}");
    }

    #[test]
    fn prune_sessions_parser_accepts_default_and_positive_integer_only() {
        assert_eq!(parse_prune_sessions_days(None).unwrap(), 30);
        assert_eq!(parse_prune_sessions_days(Some("   ")).unwrap(), 30);
        assert_eq!(parse_prune_sessions_days(Some("7")).unwrap(), 7);
        assert_eq!(parse_prune_sessions_days(Some("  07  ")).unwrap(), 7);
        for invalid in [
            "0",
            "-1",
            "+7",
            "1.5",
            "seven",
            "7 now",
            "18446744073709551616",
        ] {
            assert_eq!(
                parse_prune_sessions_days(Some(invalid)),
                Err(PRUNE_SESSIONS_USAGE)
            );
        }
    }

    #[test]
    fn prune_sessions_deletes_only_old_inactive_top_level_jsonl() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        fs::create_dir_all(temp.path().join("sessions/nested")).unwrap();
        let now = SystemTime::from(Utc.with_ymd_and_hms(2026, 1, 31, 0, 0, 0).unwrap());
        let old = manager.open("old-session").unwrap();
        let active = manager.open("active-session").unwrap();
        let new = manager.open("new-session").unwrap();
        let invalid = temp.path().join("sessions/bad.name.jsonl");
        let wrong_ext = temp.path().join("sessions/old-note.txt");
        let nested = temp.path().join("sessions/nested/nested-session.jsonl");
        append_event_at(&old, temp.path(), 2025, 12, 1);
        append_event_at(&active, temp.path(), 2025, 12, 1);
        append_event_at(&new, temp.path(), 2026, 1, 15);
        fs::write(&invalid, "{}").unwrap();
        fs::write(&wrong_ext, "keep").unwrap();
        fs::write(&nested, "keep").unwrap();

        let report = manager
            .prune_sessions_for_test(now, 30, Some(active.id()), |path| fs::remove_file(path))
            .unwrap();

        assert_eq!(report.deleted_ids, vec!["old-session"]);
        assert_eq!(report.skipped_active_id.as_deref(), Some("active-session"));
        assert!(report.failed_ids.is_empty());
        assert_eq!(report.diagnostics.len(), 1);
        assert!(report.diagnostics[0].message.contains("invalid session"));
        assert!(!old.path().exists());
        assert!(active.path().exists());
        assert!(new.path().exists());
        assert!(invalid.exists());
        assert!(wrong_ext.exists());
        assert!(nested.exists());
        assert_eq!(
            report.summary(),
            "pruned 1 sessions older than 30 days; skipped active session"
        );
    }

    #[test]
    fn prune_sessions_retains_equal_cutoff_and_uses_latest_valid_event() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let now = SystemTime::from(Utc.with_ymd_and_hms(2026, 1, 31, 0, 0, 0).unwrap());
        let equal = manager.open("equal-cutoff").unwrap();
        let malformed_then_recent = manager.open("malformed-recent").unwrap();
        append_event_at(&equal, temp.path(), 2026, 1, 1);
        let old = event_at(&malformed_then_recent, temp.path(), 2025, 12, 1);
        let recent = event_at(&malformed_then_recent, temp.path(), 2026, 1, 30);
        fs::create_dir_all(malformed_then_recent.path().parent().unwrap()).unwrap();
        fs::write(
            malformed_then_recent.path(),
            format!(
                "{}\nnot json\n{}\n",
                serde_json::to_string(&old).unwrap(),
                serde_json::to_string(&recent).unwrap()
            ),
        )
        .unwrap();

        let report = manager
            .prune_sessions_for_test(now, 30, None, |path| fs::remove_file(path))
            .unwrap();

        assert!(report.deleted_ids.is_empty(), "{report:?}");
        assert!(equal.path().exists());
        assert!(malformed_then_recent.path().exists());
    }

    #[test]
    fn prune_sessions_reports_partial_delete_failures_and_continues() {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let now = SystemTime::from(Utc.with_ymd_and_hms(2026, 1, 31, 0, 0, 0).unwrap());
        let fail = manager.open("fail-session").unwrap();
        let delete = manager.open("delete-session").unwrap();
        append_event_at(&fail, temp.path(), 2025, 12, 1);
        append_event_at(&delete, temp.path(), 2025, 12, 1);

        let report = manager
            .prune_sessions_for_test(now, 30, None, |path| {
                if path.file_stem().and_then(|stem| stem.to_str()) == Some("fail-session") {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "nope",
                    ))
                } else {
                    fs::remove_file(path)
                }
            })
            .unwrap();

        assert_eq!(report.deleted_ids, vec!["delete-session"]);
        assert_eq!(report.failed_ids, vec!["fail-session"]);
        assert!(fail.path().exists());
        assert!(!delete.path().exists());
        assert_eq!(
            report.summary(),
            "pruned 1 sessions older than 30 days; failed to delete 1 sessions: fail-session"
        );
    }

    fn append_event_at(session: &Session, cwd: &Path, year: i32, month: u32, day: u32) {
        session
            .append(&event_at(session, cwd, year, month, day))
            .unwrap();
    }

    fn event_at(session: &Session, cwd: &Path, year: i32, month: u32, day: u32) -> SessionEvent {
        let mut event = SessionEvent::new(
            "diagnostic",
            session.id().to_string(),
            cwd.to_path_buf(),
            json!({}),
        );
        event.timestamp = Utc.with_ymd_and_hms(year, month, day, 0, 0, 0).unwrap();
        event
    }

    #[test]
    fn try_record_session_event_returns_append_failure() {
        let temp = TempDir::new().unwrap();
        let invalid_session =
            Session::unchecked_for_test("../unsafe".to_string(), temp.path().join("unsafe.jsonl"));

        let error = try_record_session_event(
            Some(&invalid_session),
            temp.path(),
            "assistant_chunk",
            json!({"text":"best effort"}),
        )
        .unwrap_err();

        assert!(error.to_string().contains("must not contain '..'"));
        assert!(!invalid_session.path().exists());
    }
}
