use super::event::{SessionEvent, SessionEventKind};
use super::manager::Session;
use super::metadata::{
    metadata_for_append, metadata_path_for_session, report_session_diagnostic,
    update_session_metadata_after_append_batch,
};
use super::read::validate_session_id;
use crate::{
    output::{is_credential_like_key, redact_sensitive_text},
    persistence::CrossProcessFileLock,
};

pub(crate) const SESSION_TITLE_MAX_CHARS: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SessionAppendOutcome {
    Durable,
    DurableJsonlMetadataUpdateFailed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SessionAppendError {
    NotWritten(String),
    BatchByteLimitExceeded { requested: usize, remaining: usize },
    SessionByteLimitExceeded { requested: usize, remaining: u64 },
    RolledBack(String),
    Uncertain(String),
}

/// Independent limits on one producer's appends and the resulting JSONL file.
pub(crate) struct SessionAppendBudget {
    pub(crate) remaining_bytes: usize,
    pub(crate) max_session_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompactionRotationStage {
    PreCommit,
    PostCommit,
}

#[derive(Debug)]
pub(crate) struct CompactionRotationError {
    pub(crate) stage: CompactionRotationStage,
    message: String,
    committed_summary: Option<String>,
}

impl CompactionRotationError {
    fn pre_commit(error: impl std::fmt::Display) -> Self {
        Self::new(CompactionRotationStage::PreCommit, error, None)
    }

    fn post_commit_with_summary(error: impl std::fmt::Display, summary: &str) -> Self {
        Self::new(
            CompactionRotationStage::PostCommit,
            error,
            Some(summary.to_string()),
        )
    }

    fn new(
        stage: CompactionRotationStage,
        error: impl std::fmt::Display,
        committed_summary: Option<String>,
    ) -> Self {
        let message = crate::output::redact_sensitive_text(&error.to_string());
        let message = message.chars().take(240).collect::<String>();
        Self {
            stage,
            message,
            committed_summary,
        }
    }

    pub(crate) fn committed_summary(&self) -> Option<&str> {
        self.committed_summary.as_deref()
    }
}

impl std::fmt::Display for CompactionRotationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let authority = match self.stage {
            CompactionRotationStage::PreCommit => "old primary remains authoritative",
            CompactionRotationStage::PostCommit => "new checkpoint remains authoritative",
        };
        write!(
            formatter,
            "compaction rotation failed; {authority}: {}",
            self.message
        )
    }
}

impl std::error::Error for CompactionRotationError {}

impl From<anyhow::Error> for CompactionRotationError {
    fn from(error: anyhow::Error) -> Self {
        Self::pre_commit(error)
    }
}

impl From<std::io::Error> for CompactionRotationError {
    fn from(error: std::io::Error) -> Self {
        Self::pre_commit(error)
    }
}

impl std::fmt::Display for SessionAppendError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotWritten(message) => write!(formatter, "session append not written: {message}"),
            Self::BatchByteLimitExceeded {
                requested,
                remaining,
            } => write!(
                formatter,
                "session append not written: batch history byte limit exceeded (requested {requested}, remaining {remaining})"
            ),
            Self::SessionByteLimitExceeded {
                requested,
                remaining,
            } => write!(
                formatter,
                "session append not written: session history byte limit exceeded (requested {requested}, remaining {remaining})"
            ),
            Self::RolledBack(message) => write!(formatter, "session append rolled back: {message}"),
            Self::Uncertain(message) => {
                write!(
                    formatter,
                    "session append outcome uncertain: on-disk state uncertain: {message}"
                )
            }
        }
    }
}

impl std::error::Error for SessionAppendError {}
use anyhow::Context;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, Weak},
};

/// Append a session event, returning failures for the caller to handle.
pub(crate) fn record_session_event(
    session: Option<&Session>,
    cwd: &Path,
    event_type: impl AsRef<str>,
    payload: Value,
) -> anyhow::Result<SessionAppendOutcome> {
    let Some(session) = session else {
        return Ok(SessionAppendOutcome::Durable);
    };
    session.append_with_outcome(&SessionEvent::new(
        event_type.as_ref(),
        session.id().to_string(),
        cwd.to_path_buf(),
        payload,
    ))
}

pub(crate) fn sanitize_session_title(raw: &str) -> Option<String> {
    let redacted = redact_sensitive_text(raw);
    let trimmed = redacted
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
    Some(title.chars().take(SESSION_TITLE_MAX_CHARS).collect())
}

pub(crate) fn record_session_title(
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

pub(crate) fn record_session_compaction_at_byte_offset_with_snapshot(
    session: &Session,
    cwd: &Path,
    summary: &str,
    provider: &str,
    model: &str,
    cutoff_byte_offset: u64,
    snapshot: Option<SessionSnapshot>,
) -> Result<(), CompactionRotationError> {
    let Some(summary) = sanitize_compaction_summary(summary) else {
        return Err(CompactionRotationError::pre_commit(
            "compaction summary is empty after sanitization",
        ));
    };
    let provider = provider.trim();
    let model = model.trim();
    if provider.is_empty() || model.is_empty() {
        return Err(CompactionRotationError::pre_commit(
            "compaction provider and model must be non-empty",
        ));
    }
    rotate_session_history(
        session,
        cwd,
        &summary,
        provider,
        model,
        cutoff_byte_offset,
        snapshot,
    )
}

fn rotate_session_history(
    session: &Session,
    cwd: &Path,
    summary: &str,
    provider: &str,
    model: &str,
    cutoff_byte_offset: u64,
    snapshot: Option<SessionSnapshot>,
) -> Result<(), CompactionRotationError> {
    rotate_session_history_with_injected_failure(
        session,
        cwd,
        summary,
        provider,
        model,
        cutoff_byte_offset,
        snapshot,
        None,
    )
}

#[expect(clippy::too_many_arguments)]
fn rotate_session_history_with_injected_failure(
    session: &Session,
    cwd: &Path,
    summary: &str,
    provider: &str,
    model: &str,
    cutoff_byte_offset: u64,
    snapshot: Option<SessionSnapshot>,
    injected_failure: Option<CompactionRotationStage>,
) -> Result<(), CompactionRotationError> {
    // Snapshot captured before provider work; validation under both locks rejects rotation/prune replacement.
    validate_session_id(session.id.clone())?;
    let parent = session
        .path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("session file has no parent directory"))?;
    ensure_directory(parent)?;
    let append_lock = session_append_lock(&session.path)?;
    let _append_guard = append_lock
        .lock()
        .map_err(|_| anyhow::anyhow!("session append lock was poisoned"))?;
    let _file_guard = CrossProcessFileLock::acquire(&session.path)?;
    validate_session_snapshot(&session.path, snapshot.as_ref())?;
    if injected_failure == Some(CompactionRotationStage::PreCommit) {
        return Err(CompactionRotationError::pre_commit(
            "injected failure before active checkpoint commit",
        ));
    }
    let previous_metadata = if session.path.exists() {
        match super::metadata::read_complete_session_metadata(session)? {
            Some(record) => Some(record),
            None => Some(super::metadata::rebuild_session_metadata_from_jsonl(
                session,
            )?),
        }
    } else {
        None
    };
    let old_len = open_secure_session_path(&session.path)?
        .as_ref()
        .map(|file| file.metadata().map(|metadata| metadata.len()))
        .transpose()?
        .unwrap_or(0);
    let suffix_start = cutoff_byte_offset.min(old_len);
    let usage_checkpoint = match open_secure_session_path(&session.path)? {
        Some(source) => super::usage::checkpoint_usage(session.id(), source, suffix_start)?,
        None => super::usage::checkpoint_usage(session.id(), std::io::empty(), 0)?,
    };
    let mut checkpoint = SessionEvent::new_kind(
        SessionEventKind::Compaction,
        session.id.to_string(),
        cwd.to_path_buf(),
        serde_json::json!({"schema_version": COMPACTION_SCHEMA_VERSION, "summary": summary, "provider": provider, "model": model, "cutoff_event_count": 0, "aggregate": previous_metadata.as_ref().map(|record| record.checkpoint_aggregate()).unwrap_or_else(|| serde_json::json!({})), "session_usage": usage_checkpoint["session_usage"], "primary_usage_since_output": usage_checkpoint["primary_usage_since_output"], "session_active_ms": usage_checkpoint["session_active_ms"], "execution_effects": usage_checkpoint["execution_effects"]}),
    );
    if !usage_checkpoint["task_scope"].is_null() {
        checkpoint.payload["task_scope_version"] = 1.into();
        checkpoint.payload["task_scope"] = usage_checkpoint["task_scope"].clone();
    }
    if !usage_checkpoint["session_preferences"].is_null() {
        checkpoint.payload["session_preferences"] = usage_checkpoint["session_preferences"].clone();
    }
    let history_parent = parent.join(".history");
    ensure_directory_or_create(&history_parent)?;
    let history_root = history_parent.join(&session.id);
    ensure_directory_or_create(&history_root)?;
    remove_stale_rotation_temps(parent, &session.id)?;
    let generation = fs::read_dir(&history_root)?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_suffix(".jsonl"))
                .and_then(|name| name.parse::<u64>().ok())
        })
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    remove_stale_rotation_archive_temps(&history_root, generation)?;
    let archive = history_root.join(format!("{generation}.jsonl"));
    let archive_temp = history_root.join(format!(".{generation}.jsonl.compact-tmp"));
    let archive_result = (|| -> anyhow::Result<()> {
        let mut archive_file = fs::OpenOptions::new();
        archive_file.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            archive_file.mode(super::store::SESSION_FILE_MODE);
        }
        let mut archive_file = archive_file.open(&archive_temp)?;
        if let Some(mut source) = open_secure_session_path(&session.path)? {
            std::io::copy(&mut source, &mut archive_file)?;
        }
        archive_file.sync_all()?;
        fs::rename(&archive_temp, &archive)?;
        sync_session_parent_dir(&history_root)?;
        Ok(())
    })();
    if let Err(error) = archive_result {
        remove_validated_rotation_temp(&archive_temp);
        return Err(error.into());
    }
    assign_event_ids(parent, std::slice::from_mut(&mut checkpoint))?;
    let checkpoint_line = serialize_session_event_line(&checkpoint)?;
    let temporary = parent.join(format!(
        ".{}.jsonl.compact-{}-{}",
        session.id,
        std::process::id(),
        generation
    ));
    let mut active_file = fs::OpenOptions::new();
    active_file.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        active_file.mode(super::store::SESSION_FILE_MODE);
    }
    let mut active_file = active_file.open(&temporary)?;
    active_file.write_all(&checkpoint_line)?;
    if let Some(mut source) = open_secure_session_path(&session.path)? {
        source.seek(std::io::SeekFrom::Start(suffix_start))?;
        std::io::copy(&mut source, &mut active_file)?;
    }
    active_file.sync_all()?;
    if let Err(error) = fs::rename(&temporary, &session.path) {
        remove_validated_rotation_temp(&temporary);
        return Err(error.into());
    }
    session.mark_replay_changed();
    super::metadata::invalidate_session_metadata_cache(session)
        .map_err(|error| CompactionRotationError::post_commit_with_summary(error, summary))?;
    if injected_failure == Some(CompactionRotationStage::PostCommit) {
        return Err(CompactionRotationError::post_commit_with_summary(
            "injected failure after active checkpoint commit",
            summary,
        ));
    }
    sync_session_parent_dir(parent)
        .map_err(|error| CompactionRotationError::post_commit_with_summary(error, summary))?;
    if let Some(previous) = previous_metadata
        && let Err(error) =
            super::metadata::write_rotated_session_metadata(session, previous, &checkpoint)
    {
        report_session_diagnostic(
            super::metadata::SessionDiagnosticOperation::Metadata,
            &metadata_path_for_session(session),
            error,
        );
    }
    Ok(())
}

fn open_secure_session_path(path: &Path) -> anyhow::Result<Option<fs::File>> {
    let root = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("session file has no parent"))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| anyhow::anyhow!("session file has no filename"))?;
    let id = name
        .strip_suffix(".jsonl")
        .ok_or_else(|| anyhow::anyhow!("session file has unexpected name"))?;
    super::store::open_existing_primary(root, id)
}

#[derive(Debug)]
pub(crate) struct SessionSnapshot {
    len: u64,
    prefix: Vec<u8>,
    digest: Option<[u8; 32]>,
    identity: Option<(u64, u64)>,
}

impl Session {
    pub(crate) fn prepare_compaction_snapshot(&self) -> anyhow::Result<Option<SessionSnapshot>> {
        let parent = self
            .path
            .parent()
            .ok_or_else(|| anyhow::anyhow!("session file has no parent"))?;
        super::store::prepare_session_root(parent)?;
        self.ensure_active_lease()?;
        let append_lock = session_append_lock(&self.path)?;
        let _append_guard = append_lock
            .lock()
            .map_err(|_| anyhow::anyhow!("session append lock was poisoned"))?;
        let _file_guard = CrossProcessFileLock::acquire(&self.path)?;
        // Usage observations can append during the provider request. Establish the
        // primary's identity first, including for sessions with no events yet.
        let (file, created) = super::store::open_primary(parent, &self.id)?;
        if created {
            file.sync_all()?;
            sync_session_parent_dir(parent)?;
        }
        capture_session_snapshot(&self.path)
    }
}

pub(crate) fn capture_session_snapshot(path: &Path) -> anyhow::Result<Option<SessionSnapshot>> {
    let Some(mut file) = open_secure_session_path(path)? else {
        return Ok(None);
    };
    let metadata = file.metadata()?;
    let identity = file_identity(&metadata);
    let mut prefix = vec![0; usize::try_from(metadata.len().min(4096)).unwrap_or(4096)];
    file.read_exact(&mut prefix)?;
    let digest = if identity.is_none() {
        file.rewind()?;
        Some(hash_exact_prefix(&mut file, metadata.len())?)
    } else {
        None
    };
    Ok(Some(SessionSnapshot {
        len: metadata.len(),
        prefix,
        digest,
        identity,
    }))
}

fn hash_exact_prefix(file: &mut fs::File, len: u64) -> anyhow::Result<[u8; 32]> {
    let mut digest = Sha256::new();
    let mut remaining = len;
    let mut buffer = [0u8; 8192];
    while remaining > 0 {
        let read_len = usize::try_from(remaining.min(buffer.len() as u64)).unwrap_or(buffer.len());
        file.read_exact(&mut buffer[..read_len])?;
        digest.update(&buffer[..read_len]);
        remaining -= read_len as u64;
    }
    Ok(digest.finalize().into())
}

fn validate_session_snapshot(
    path: &Path,
    snapshot: Option<&SessionSnapshot>,
) -> anyhow::Result<()> {
    let current = open_secure_session_path(path)?;
    match (snapshot, current) {
        (None, None) => Ok(()),
        (Some(expected), Some(mut file)) => {
            let metadata = file.metadata()?;
            if metadata.len() < expected.len {
                return snapshot_mismatch();
            }
            let mut prefix = vec![0; expected.prefix.len()];
            file.read_exact(&mut prefix)?;
            if prefix != expected.prefix {
                return snapshot_mismatch();
            }

            let current_identity = file_identity(&metadata);
            let generation_matches = match (expected.identity, current_identity) {
                (Some(expected), Some(current)) => expected == current,
                (None, None) => {
                    file.rewind()?;
                    expected.digest == Some(hash_exact_prefix(&mut file, expected.len)?)
                }
                _ => false,
            };
            if generation_matches {
                Ok(())
            } else {
                snapshot_mismatch()
            }
        }
        _ => snapshot_mismatch(),
    }
}

fn snapshot_mismatch() -> anyhow::Result<()> {
    anyhow::bail!(
        "session changed during compaction; rotation aborted safely (snapshot/current generation mismatch)"
    )
}

fn file_identity(metadata: &fs::Metadata) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some((metadata.dev(), metadata.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

fn remove_validated_rotation_temp(path: &Path) {
    if let Ok(metadata) = fs::symlink_metadata(path)
        && metadata.file_type().is_file()
        && !metadata.file_type().is_symlink()
    {
        let _ = fs::remove_file(path);
    }
}

fn ensure_directory(path: &Path) -> anyhow::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_dir() || metadata.file_type().is_symlink() {
        anyhow::bail!("session history path is not a directory");
    }
    Ok(())
}

fn ensure_directory_or_create(path: &Path) -> anyhow::Result<()> {
    if !path.exists() {
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = fs::DirBuilder::new();
            builder.mode(super::store::SESSION_ROOT_MODE);
            builder
        };
        #[cfg(not(unix))]
        let builder = fs::DirBuilder::new();
        builder.create(path)?;
        if let Some(parent) = path.parent() {
            sync_session_parent_dir(parent)?;
        }
    }
    ensure_directory(path)
}

fn remove_stale_rotation_temps(parent: &Path, id: &str) -> anyhow::Result<()> {
    let prefix = format!(".{id}.jsonl.compact-");
    for entry in fs::read_dir(parent)? {
        let entry = entry?;
        if !entry.file_name().to_string_lossy().starts_with(&prefix) {
            continue;
        }
        let metadata = fs::symlink_metadata(entry.path())?;
        if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
            continue;
        }
        fs::remove_file(entry.path())?;
    }
    Ok(())
}
fn remove_stale_rotation_archive_temps(history_root: &Path, generation: u64) -> anyhow::Result<()> {
    let prefix = format!(".{generation}.jsonl.compact-tmp");
    for entry in fs::read_dir(history_root)? {
        let entry = entry?;
        if !entry.file_name().to_string_lossy().starts_with(&prefix) {
            continue;
        }
        let metadata = fs::symlink_metadata(entry.path())?;
        if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
            continue;
        }
        fs::remove_file(entry.path())?;
    }
    Ok(())
}
fn redact_event_payload(event: &mut SessionEvent) {
    // Exempt only provider-issued opaque fields, never ordinary text or tools.
    let opaque_field = if event.kind() == Some(SessionEventKind::ProviderResponseItem) {
        match event.payload.pointer("/item/type").and_then(Value::as_str) {
            Some("thinking") => Some("signature"),
            Some("redacted_thinking") => Some("data"),
            _ => None,
        }
    } else {
        None
    };
    let opaque_value = opaque_field.and_then(|field| {
        use base64::{Engine, prelude::BASE64_STANDARD};
        let item = event.payload.get_mut("item")?.as_object_mut()?;
        let value = item.get(field)?.as_str()?;
        if value.is_empty() || BASE64_STANDARD.decode(value).is_err() {
            return None;
        }
        item.remove(field).map(|value| (field, value))
    });
    event.payload = redact_json_value(std::mem::take(&mut event.payload));
    if let Some((field, value)) = opaque_value
        && let Some(item) = event.payload.get_mut("item").and_then(Value::as_object_mut)
    {
        item.insert(field.to_owned(), value);
    }
}

const MAX_REDACTION_DEPTH: usize = 128;
pub(crate) fn redact_json_value(value: Value) -> Value {
    redact_json_value_at_depth(value, 0)
}

fn redact_json_value_at_depth(value: Value, depth: usize) -> Value {
    match value {
        Value::String(text) => Value::String(redact_sensitive_text(&text)),
        Value::Array(items) => {
            if depth >= MAX_REDACTION_DEPTH {
                return Value::String("<redacted: max depth>".to_string());
            }
            Value::Array(
                items
                    .into_iter()
                    .map(|value| redact_json_value_at_depth(value, depth + 1))
                    .collect(),
            )
        }
        Value::Object(map) => {
            if depth >= MAX_REDACTION_DEPTH {
                return Value::String("<redacted: max depth>".to_string());
            }
            Value::Object(
                map.into_iter()
                    .map(|(key, value)| {
                        let redacted = if is_credential_like_key(&key) {
                            match value {
                                Value::String(_) => Value::String("<redacted>".to_string()),
                                other => redact_json_value_at_depth(other, depth + 1),
                            }
                        } else {
                            redact_json_value_at_depth(value, depth + 1)
                        };
                        (key, redacted)
                    })
                    .collect(),
            )
        }
        other => other,
    }
}
pub(super) trait DurableSessionWriter {
    fn write_all_durable(&mut self, bytes: &[u8]) -> std::io::Result<()>;
    fn flush_durable(&mut self) -> std::io::Result<()>;
    fn sync_data_durable(&mut self) -> std::io::Result<()>;
    fn set_len_durable(&mut self, len: u64) -> std::io::Result<()>;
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

    fn set_len_durable(&mut self, len: u64) -> std::io::Result<()> {
        self.set_len(len)
    }
}

const EVENT_ID_BLOCK_SIZE: u64 = 1024;

#[derive(Default)]
struct EventIdBlock {
    // Zero means no block, including after handing out u64::MAX.
    next: u64,
    end: u64,
}

static EVENT_ID_BLOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<EventIdBlock>>>>> =
    OnceLock::new();

/// Reserve IDs durably before publishing events. Failed appends leave gaps, never reused IDs.
fn assign_event_ids(root: &Path, events: &mut [SessionEvent]) -> anyhow::Result<()> {
    if events.is_empty() {
        return Ok(());
    }
    // Child sessions share their parent's sequence, including concurrent child writers.
    let root = if root.file_name().is_some_and(|name| name == "subagents") {
        root.parent()
            .ok_or_else(|| anyhow::anyhow!("subagent session root has no parent"))?
    } else {
        root
    };
    super::store::prepare_session_root(root)?;
    let root = root.canonicalize()?;
    let block = {
        let mut blocks = EVENT_ID_BLOCKS
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .map_err(|_| anyhow::anyhow!("session event ID block registry was poisoned"))?;
        Arc::clone(blocks.entry(root.clone()).or_default())
    };
    let mut block = block
        .lock()
        .map_err(|_| anyhow::anyhow!("session event ID block was poisoned"))?;
    let count = u64::try_from(events.len()).context("too many session events")?;
    if block.next == 0 || block.next > block.end || count > block.end - block.next + 1 {
        let path = root.join(super::store::EVENT_ID_SEQUENCE_FILE);
        let _guard = CrossProcessFileLock::acquire(&path)?;
        let previous =
            match super::store::open_existing_named(&root, super::store::EVENT_ID_SEQUENCE_FILE)? {
                Some(file) => {
                    let bytes = crate::persistence::read_regular_file_bounded(&file, 20)?;
                    std::str::from_utf8(&bytes)
                        .context("session event ID sequence is not UTF-8")?
                        .parse::<u64>()
                        .context("session event ID sequence is invalid")?
                }
                None => 0,
            };
        let end = previous
            .checked_add(EVENT_ID_BLOCK_SIZE.max(count))
            .ok_or_else(|| anyhow::anyhow!("session event ID sequence is exhausted"))?;
        crate::persistence::atomic_write_with_permissions(
            &path,
            end.to_string().as_bytes(),
            Some(super::store::SESSION_FILE_MODE),
        )?;
        // Publish only after durable reservation; abandon any old block remainder.
        block.next = previous + 1;
        block.end = end;
    }
    let last = block.next + (count - 1);
    let first = block.next;
    block.next = last.checked_add(1).unwrap_or(0);
    for (event, id) in events.iter_mut().zip(first..=last) {
        // Appending a copied event (for example, a rewind fork) creates a new identity.
        event.event_id = Some(format!("{id:x}"));
    }
    Ok(())
}

fn serialize_session_event_line(event: &SessionEvent) -> anyhow::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(event).context("failed to serialize session event")?;
    line.push(b'\n');
    Ok(line)
}

fn rollback_session_append(writer: &mut dyn DurableSessionWriter, pre_append_len: u64) -> bool {
    writer.set_len_durable(pre_append_len).is_ok() && writer.sync_data_durable().is_ok()
}

pub(super) fn append_event_line_durably(
    writer: &mut dyn DurableSessionWriter,
    line: &[u8],
    pre_append_len: u64,
) -> Result<(), SessionAppendError> {
    let append = |writer: &mut dyn DurableSessionWriter, error: std::io::Error, stage: &str| {
        let message = format!("failed to {stage} session JSONL event: {error}");
        if rollback_session_append(writer, pre_append_len) {
            SessionAppendError::RolledBack(message)
        } else {
            SessionAppendError::Uncertain(message)
        }
    };
    if let Err(error) = writer.write_all_durable(line) {
        return Err(append(writer, error, "write"));
    }
    if let Err(error) = writer.flush_durable() {
        return Err(append(writer, error, "flush"));
    }
    if let Err(error) = writer.sync_data_durable() {
        return Err(append(writer, error, "sync"));
    }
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

pub(super) fn session_append_lock(path: &Path) -> anyhow::Result<Arc<Mutex<()>>> {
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

impl Session {
    pub(crate) fn append(&self, event: &SessionEvent) -> anyhow::Result<()> {
        self.append_with_outcome(event).map(|_| ())
    }

    pub(crate) fn append_with_outcome(
        &self,
        event: &SessionEvent,
    ) -> anyhow::Result<SessionAppendOutcome> {
        self.append_owned_batch(vec![event.clone()])
            .map_err(anyhow::Error::new)
    }

    pub(crate) fn append_with_budget(
        &self,
        event: SessionEvent,
        budget: &mut SessionAppendBudget,
    ) -> anyhow::Result<SessionAppendOutcome> {
        self.append_owned_batch_with_budget(vec![event], Some(budget))
            .map_err(anyhow::Error::new)
    }

    pub(super) fn append_owned_batch(
        &self,
        events: Vec<SessionEvent>,
    ) -> Result<SessionAppendOutcome, SessionAppendError> {
        self.append_owned_batch_with_budget(events, None)
    }

    fn append_owned_batch_with_budget(
        &self,
        mut events: Vec<SessionEvent>,
        budget: Option<&mut SessionAppendBudget>,
    ) -> Result<SessionAppendOutcome, SessionAppendError> {
        let not_written =
            |error: &dyn std::fmt::Display| SessionAppendError::NotWritten(error.to_string());
        validate_session_id(self.id.clone()).map_err(|error| not_written(&error))?;
        let parent = self.path.parent().ok_or_else(|| {
            SessionAppendError::NotWritten("session file has no parent".to_string())
        })?;
        super::store::prepare_session_root(parent).map_err(|error| not_written(&error))?;
        self.ensure_active_lease()
            .map_err(|error| not_written(&error))?;
        for event in &mut events {
            validate_session_id(event.session_id.clone()).map_err(|error| not_written(&error))?;
            if event.session_id != self.id {
                return Err(SessionAppendError::NotWritten(
                    "event session id does not match session".to_string(),
                ));
            }
            redact_event_payload(event);
        }
        assign_event_ids(parent, &mut events).map_err(|error| not_written(&error))?;
        let mut line = Vec::new();
        for event in &events {
            line.extend(serialize_session_event_line(event).map_err(|error| not_written(&error))?);
        }
        let append_lock = session_append_lock(&self.path).map_err(|error| not_written(&error))?;
        let _append_guard = append_lock.lock().map_err(|_| {
            SessionAppendError::NotWritten("session append lock was poisoned".to_string())
        })?;
        let _file_guard =
            CrossProcessFileLock::acquire(&self.path).map_err(|error| not_written(&error))?;
        let (mut file, is_new_session_file) =
            super::store::open_primary(parent, &self.id).map_err(|error| not_written(&error))?;
        let pre_append_metadata = file.metadata().map_err(|error| not_written(&error))?;
        // Check serialized, redacted bytes while holding the append locks. Refusal
        // never writes a partial record or races another session writer.
        if let Some(budget) = budget.as_ref() {
            let remaining = budget
                .max_session_bytes
                .saturating_sub(pre_append_metadata.len());
            if line.len() as u64 > remaining {
                return Err(SessionAppendError::SessionByteLimitExceeded {
                    requested: line.len(),
                    remaining,
                });
            }
            if line.len() > budget.remaining_bytes {
                return Err(SessionAppendError::BatchByteLimitExceeded {
                    requested: line.len(),
                    remaining: budget.remaining_bytes,
                });
            }
        }
        let mut metadata_rebuild_error = None;
        let previous_metadata = if is_new_session_file {
            None
        } else {
            match metadata_for_append(self, &pre_append_metadata) {
                Ok(record) => Some(record),
                Err(error) => {
                    metadata_rebuild_error = Some(error);
                    None
                }
            }
        };
        let pre_append_len = pre_append_metadata.len();
        append_event_line_durably(&mut file, &line, pre_append_len)?;
        if let Some(budget) = budget {
            budget.remaining_bytes -= line.len();
        }
        // Mark immediately after the source of truth changes, including the path where a later
        // metadata update fails. Replay reuse must never hide a durable append.
        self.mark_replay_changed();
        if is_new_session_file {
            sync_session_parent_dir(parent)
                .map_err(|error| SessionAppendError::Uncertain(error.to_string()))?;
        }
        crate::progressive_session_maintenance::observe(self, &events);
        if let Some(error) = metadata_rebuild_error {
            let error = redact_sensitive_text(&error.to_string())
                .chars()
                .take(500)
                .collect();
            // JSONL is durable even when bounded metadata rebuild fails; next append or reader
            // retries from source of truth instead of risking an incomplete sidecar.
            return Ok(SessionAppendOutcome::DurableJsonlMetadataUpdateFailed(
                error,
            ));
        }
        let sidecar_exists = fs::symlink_metadata(metadata_path_for_session(self)).is_ok();
        if let Err(error) = update_session_metadata_after_append_batch(
            self,
            previous_metadata,
            &events,
            sidecar_exists,
        ) {
            let error = redact_sensitive_text(&error.to_string())
                .chars()
                .take(500)
                .collect();
            return Ok(SessionAppendOutcome::DurableJsonlMetadataUpdateFailed(
                error,
            ));
        }
        Ok(SessionAppendOutcome::Durable)
    }
}
pub(crate) fn try_record_session_event_batch(
    session: Option<&Session>,
    cwd: &Path,
    event_type: impl AsRef<str>,
    payloads: impl IntoIterator<Item = Value>,
) -> anyhow::Result<SessionAppendOutcome> {
    let Some(session) = session else {
        return Ok(SessionAppendOutcome::Durable);
    };
    let event_type = event_type.as_ref();
    let events = payloads
        .into_iter()
        .map(|payload| {
            SessionEvent::new(
                event_type,
                session.id().to_string(),
                cwd.to_path_buf(),
                payload,
            )
        })
        .collect();
    session
        .append_owned_batch(events)
        .map_err(anyhow::Error::new)
}

#[cfg(test)]
mod profiling;
