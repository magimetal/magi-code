//! Authoritative session JSONL format admission.
//!
//! Every event written by this build serializes `format_version` as its first field, so the
//! leading bytes of a history file identify its format without parsing whole records. Files
//! without that prefix predate versioned histories and stay byte-for-byte untouched: they are
//! never listed, previewed, loaded, appended, pruned or migrated.

use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

pub(crate) const SESSION_FORMAT_VERSION: u32 = 1;
const SESSION_FORMAT_PREFIX: &[u8] = b"{\"format_version\":";
const SESSION_FORMAT_PROBE_BYTES: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IncompatibleSessionFormat {
    Legacy,
    Unsupported(u32),
}

#[derive(Debug)]
pub(crate) struct IncompatibleSessionFormatError {
    session_id: String,
    format: IncompatibleSessionFormat,
}

impl std::fmt::Display for IncompatibleSessionFormatError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let format = match self.format {
            IncompatibleSessionFormat::Legacy => "a legacy unversioned format".to_string(),
            IncompatibleSessionFormat::Unsupported(version) => {
                format!("unsupported format version {version}")
            }
        };
        write!(
            formatter,
            "session {} uses {format}; its history is kept unchanged but cannot be opened or modified by this version",
            self.session_id
        )
    }
}

impl std::error::Error for IncompatibleSessionFormatError {}

pub(crate) fn is_incompatible_session_format_error(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<IncompatibleSessionFormatError>()
        .is_some()
}

/// Reads the format prefix from `file` and rewinds it to the start.
pub(crate) fn ensure_supported_session_format(
    mut file: &fs::File,
    session_id: &str,
) -> anyhow::Result<()> {
    let mut prefix = [0u8; SESSION_FORMAT_PROBE_BYTES];
    let mut filled = 0;
    while filled < prefix.len() {
        let read = file.read(&mut prefix[filled..])?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    file.seek(SeekFrom::Start(0))?;
    match classify_session_format_prefix(&prefix[..filled]) {
        None => Ok(()),
        Some(format) => Err(IncompatibleSessionFormatError {
            session_id: session_id.to_string(),
            format,
        }
        .into()),
    }
}

/// Checks an existing primary JSONL; a missing file is a new session and is admissible.
pub(crate) fn ensure_primary_session_format(root: &Path, session_id: &str) -> anyhow::Result<()> {
    match super::store::open_existing_primary(root, session_id)? {
        Some(file) => ensure_supported_session_format(&file, session_id),
        None => Ok(()),
    }
}

fn classify_session_format_prefix(prefix: &[u8]) -> Option<IncompatibleSessionFormat> {
    if prefix.is_empty() {
        return None;
    }
    let Some(rest) = prefix.strip_prefix(SESSION_FORMAT_PREFIX) else {
        return Some(IncompatibleSessionFormat::Legacy);
    };
    let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let version = std::str::from_utf8(&rest[..digits])
        .ok()
        .and_then(|digits| digits.parse::<u32>().ok());
    match version {
        Some(SESSION_FORMAT_VERSION) if rest.get(digits) == Some(&b',') => None,
        Some(version) => Some(IncompatibleSessionFormat::Unsupported(version)),
        None => Some(IncompatibleSessionFormat::Legacy),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::{SessionEvent, SessionManager};
    use serde_json::json;
    use std::path::Path;
    use tempfile::TempDir;

    const LEGACY_LINE: &str = r#"{"event_type":"user_input","timestamp":"2026-01-01T00:00:00Z","session_id":"legacy","cwd":"/tmp","payload":{"text":"old"}}"#;

    #[test]
    fn current_events_serialize_supported_format_prefix() {
        let event = SessionEvent::new("user_input", "safe".into(), "/tmp".into(), json!({}));
        let line = serde_json::to_vec(&event).unwrap();
        assert_eq!(classify_session_format_prefix(&line), None);
        assert_eq!(
            classify_session_format_prefix(LEGACY_LINE.as_bytes()),
            Some(IncompatibleSessionFormat::Legacy)
        );
        assert_eq!(
            classify_session_format_prefix(br#"{"format_version":7,"event_type":"x"}"#),
            Some(IncompatibleSessionFormat::Unsupported(7))
        );
        assert_eq!(
            classify_session_format_prefix(br#"{"format_version":12,"#),
            Some(IncompatibleSessionFormat::Unsupported(12))
        );
    }

    #[test]
    fn incompatible_sessions_are_never_listed_loaded_appended_or_pruned() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("sessions");
        let manager = SessionManager::new(root.clone());
        let current = manager.create().unwrap();
        crate::sessions::record_session_event(
            Some(&current),
            Path::new("/tmp"),
            "user_input",
            json!({}),
        )
        .unwrap();

        let legacy_bytes = format!("{LEGACY_LINE}\n").into_bytes();
        let future_bytes = br#"{"format_version":9,"event_type":"user_input"}
"#
        .to_vec();
        let legacy_path = root.join("legacy.jsonl");
        let future_path = root.join("future.jsonl");
        let child_root = root.join("subagents");
        crate::sessions::prepare_session_root(&child_root).unwrap();
        let child_path = child_root.join("legacy-child.jsonl");
        for (path, bytes) in [
            (&legacy_path, &legacy_bytes),
            (&future_path, &future_bytes),
            (&child_path, &legacy_bytes),
        ] {
            std::fs::write(path, bytes).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
            }
            let old = filetime_days_ago(400);
            std::fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }

        let report = manager.list_metadata_report().unwrap();
        assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
        assert_eq!(
            report
                .summaries
                .iter()
                .map(|summary| summary.session.id())
                .collect::<Vec<_>>(),
            vec![current.id()]
        );
        let mut incompatible = report.incompatible_session_ids.clone();
        incompatible.sort();
        assert_eq!(incompatible, vec!["future", "legacy"]);
        assert_eq!(manager.most_recent().unwrap().unwrap().id(), current.id());

        let error = manager.open_existing("legacy").unwrap_err();
        assert!(is_incompatible_session_format_error(&error));
        assert!(error.to_string().contains("kept unchanged"));
        let legacy = manager.open("legacy").unwrap();
        assert!(legacy.read_events_tolerant().is_err());
        assert!(
            legacy
                .read_recent_events_tolerant_tail(10, 4096, 4096)
                .is_err()
        );
        assert!(
            crate::sessions::record_session_event(
                Some(&legacy),
                Path::new("/tmp"),
                "user_input",
                json!({}),
            )
            .is_err()
        );

        manager.run_auto_prune_for_test(1);

        assert_eq!(std::fs::read(&legacy_path).unwrap(), legacy_bytes);
        assert_eq!(std::fs::read(&future_path).unwrap(), future_bytes);
        assert_eq!(std::fs::read(&child_path).unwrap(), legacy_bytes);
        assert!(!root.join("legacy.metadata.json").exists());
    }

    fn filetime_days_ago(days: u64) -> std::time::SystemTime {
        std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86_400)
    }
}
