use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::SystemTime,
};
use uuid::Uuid;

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
}

#[derive(Debug, Clone)]
pub struct SessionManager {
    root: PathBuf,
}

impl SessionManager {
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
        if !self.root.exists() {
            return Ok(Vec::new());
        }
        let mut sessions = fs::read_dir(&self.root)?
            .filter_map(Result::ok)
            .filter_map(|entry| session_from_entry(entry.path()))
            .filter_map(|(id, path)| validate_session_id(id).ok().map(|id| Session { id, path }))
            .collect::<Vec<_>>();
        sessions.sort_by(|left, right| {
            session_activity_time(left)
                .cmp(&session_activity_time(right))
                .then_with(|| left.id.cmp(&right.id))
        });
        Ok(sessions)
    }

    pub fn most_recent(&self) -> anyhow::Result<Option<Session>> {
        Ok(self.list()?.into_iter().last())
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

/// Append a session event for paths where persistence is part of user-visible behavior.
///
/// Use this for CLI-managed user input, diagnostics, explicit session creation/resume flows,
/// and manual context compaction where append failures should be returned to the caller.
pub fn record_session_event(
    session: Option<&Session>,
    cwd: &Path,
    event_type: &str,
    payload: Value,
) -> anyhow::Result<()> {
    if let Some(session) = session {
        session.append(&SessionEvent::new(
            event_type,
            session.id.clone(),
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
pub fn try_record_session_event(
    session: Option<&Session>,
    cwd: &Path,
    event_type: &str,
    payload: Value,
) {
    let _ = record_session_event(session, cwd, event_type, payload);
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

fn session_activity_time(session: &Session) -> SystemTime {
    latest_event_timestamp(session).unwrap_or_else(|| {
        session
            .path
            .metadata()
            .and_then(|metadata| metadata.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH)
    })
}

fn latest_event_timestamp(session: &Session) -> Option<SystemTime> {
    let events = session.read_events().ok()?;
    events.into_iter().map(|event| event.timestamp.into()).max()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub path: PathBuf,
}

impl Session {
    pub fn append(&self, event: &SessionEvent) -> anyhow::Result<()> {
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
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(file, "{}", serde_json::to_string(event)?)?;
        Ok(())
    }

    pub fn read_events(&self) -> anyhow::Result<Vec<SessionEvent>> {
        validate_session_id(self.id.clone())?;
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let text = fs::read_to_string(&self.path)?;
        text.lines()
            .enumerate()
            .map(|(index, line)| {
                serde_json::from_str::<SessionEvent>(line).map_err(|error| {
                    anyhow::anyhow!(
                        "failed to parse session JSONL at {} line {}: {error}",
                        self.path.display(),
                        index + 1
                    )
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    #[test]
    fn record_session_event_propagates_append_failure() {
        let temp = TempDir::new().unwrap();
        let invalid_session = Session {
            id: "../unsafe".to_string(),
            path: temp.path().join("unsafe.jsonl"),
        };

        let error = record_session_event(
            Some(&invalid_session),
            temp.path(),
            "diagnostic",
            json!({"message":"persist me"}),
        )
        .unwrap_err();

        assert!(error.to_string().contains("must not contain '..'"));
        assert!(!invalid_session.path.exists());
    }

    #[test]
    fn try_record_session_event_ignores_append_failure() {
        let temp = TempDir::new().unwrap();
        let invalid_session = Session {
            id: "../unsafe".to_string(),
            path: temp.path().join("unsafe.jsonl"),
        };

        try_record_session_event(
            Some(&invalid_session),
            temp.path(),
            "assistant_chunk",
            json!({"text":"best effort"}),
        );

        assert!(!invalid_session.path.exists());
    }
}
