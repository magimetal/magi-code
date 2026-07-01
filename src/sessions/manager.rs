use super::metadata::SessionMetadataSummary;
use super::read::validate_session_id;
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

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
pub struct SessionManager {
    pub(in crate::sessions) root: PathBuf,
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

    pub fn most_recent(&self) -> anyhow::Result<Option<Session>> {
        Ok(self
            .list_metadata_summaries()?
            .into_iter()
            .last()
            .map(|summary| summary.session))
    }

    pub(crate) fn path_for_valid_id(&self, id: &str) -> anyhow::Result<PathBuf> {
        let id = validate_session_id(id.to_string())?;
        Ok(self.root.join(format!("{id}.jsonl")))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub(in crate::sessions) id: String,
    pub(in crate::sessions) path: PathBuf,
}

impl Session {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    #[cfg(test)]
    pub(crate) fn unchecked_for_test(id: String, path: PathBuf) -> Self {
        Self { id, path }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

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
}
