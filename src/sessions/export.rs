#[cfg(unix)]
use super::format;
#[cfg(unix)]
mod archive;
#[cfg(unix)]
mod discovery;
#[cfg(unix)]
use super::manager::{Session, SessionManager};
#[cfg(unix)]
use super::{
    read::validate_session_id,
    store::{
        SESSION_FILE_MODE, open_existing_named, open_existing_primary, primary_path,
        validate_session_root,
    },
};
use crate::cancellation::AgentCancellation;
#[cfg(unix)]
use crate::persistence::CrossProcessFileLock;
#[cfg(unix)]
use crate::subagents::SubagentsOutput;
#[cfg(unix)]
use crate::{hex::lower_hex, output::sanitize_display_text};
#[cfg(unix)]
#[cfg(unix)]
#[cfg(unix)]
#[cfg(unix)]
use archive::validate_destination;
#[cfg(unix)]
#[cfg(unix)]
#[cfg(unix)]
#[cfg(unix)]
#[cfg(unix)]
#[cfg(unix)]
#[cfg(unix)]
#[cfg(unix)]
use archive::write_archive;
#[cfg(unix)]
#[cfg(unix)]
use discovery::add_member;
#[cfg(unix)]
use discovery::add_optional_member;
#[cfg(unix)]
use discovery::checked_source_length;
#[cfg(unix)]
#[cfg(unix)]
#[cfg(unix)]
use discovery::collect_child;
#[cfg(unix)]
use discovery::collect_history;
#[cfg(unix)]
#[cfg(unix)]
use discovery::discover_children;
#[cfg(unix)]
use serde::Serialize;
#[cfg(unix)]
use serde_json::Value;
#[cfg(unix)]
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    sync::atomic::{AtomicU64, Ordering},
};
#[cfg(unix)]
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

#[cfg(unix)]
pub(crate) const SESSION_EXPORT_MAX_MEMBERS: usize = 10_000;
#[cfg(unix)]
pub(crate) const SESSION_EXPORT_MAX_SOURCE_BYTES: u64 = 1024 * 1024 * 1024;
#[cfg(unix)]
const SESSION_EXPORT_MAX_WARNINGS: usize = 64;
#[cfg(unix)]
const SESSION_EXPORT_MAX_WARNING_CHARS: usize = 500;
#[cfg(unix)]
const SESSION_EXPORT_MAX_DISCOVERY_LINE_BYTES: usize = 8 * 1024 * 1024;
#[cfg(unix)]
const SESSION_EXPORT_TEMP_ATTEMPTS: usize = 32;
#[cfg(unix)]
static NEXT_EXPORT_TEMP: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionExportReport {
    pub(crate) destination: PathBuf,
    pub(crate) member_count: usize,
    pub(crate) source_bytes: u64,
    pub(crate) warnings: Vec<String>,
}

#[cfg(unix)]
struct ExportManifest {
    root_session_id: String,
    members: Vec<SourceMember>,
    relationships: BTreeSet<ExportRelationship>,
    source_bytes: u64,
    warnings: WarningCollector,
    locks: Vec<CrossProcessFileLock>,
    graph_nodes: usize,
}

#[cfg(unix)]
const SESSION_EXPORT_MAX_LOCKS: usize = 64;

#[cfg(unix)]
impl ExportManifest {
    fn charge_graph_node(&mut self) -> anyhow::Result<()> {
        self.graph_nodes = self.graph_nodes.saturating_add(1);
        if self.graph_nodes > SESSION_EXPORT_MAX_MEMBERS {
            anyhow::bail!(
                "session export graph limit exceeded: maximum {SESSION_EXPORT_MAX_MEMBERS} nodes"
            )
        }
        Ok(())
    }

    fn reserve_lock(&self, count: usize) -> anyhow::Result<()> {
        if self.locks.len().saturating_add(count) > SESSION_EXPORT_MAX_LOCKS {
            anyhow::bail!(
                "session export lock limit exceeded: maximum {SESSION_EXPORT_MAX_LOCKS} locks"
            )
        }
        Ok(())
    }

    fn lock_session(
        &mut self,
        path: &Path,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<()> {
        self.reserve_lock(2)?;
        validate_lock_target(path)?;
        let active = super::manager::active_lease_target(path);
        let deadline = std::time::Instant::now() + crate::persistence::LOCK_WAIT_TIMEOUT;
        self.locks
            .push(CrossProcessFileLock::acquire_until_cancellable(
                &active,
                deadline,
                || cancellation.is_canceled(),
            )?);
        cancellation.check()?;
        let deadline = std::time::Instant::now() + crate::persistence::LOCK_WAIT_TIMEOUT;
        self.locks
            .push(CrossProcessFileLock::acquire_until_cancellable(
                path,
                deadline,
                || cancellation.is_canceled(),
            )?);
        validate_lock_target(path)?;
        Ok(())
    }

    fn lock_jsonl(&mut self, path: &Path, cancellation: &AgentCancellation) -> anyhow::Result<()> {
        self.reserve_lock(1)?;
        validate_lock_target(path)?;
        let deadline = std::time::Instant::now() + crate::persistence::LOCK_WAIT_TIMEOUT;
        self.locks
            .push(CrossProcessFileLock::acquire_until_cancellable(
                path,
                deadline,
                || cancellation.is_canceled(),
            )?);
        validate_lock_target(path)?;
        Ok(())
    }
}

#[cfg(unix)]
fn validate_lock_target(path: &Path) -> anyhow::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
        anyhow::bail!("session export source is unsafe or not a regular file")
    }
    Ok(())
}

#[cfg(unix)]
struct SourceMember {
    archive_name: String,
    file: File,
    length: u64,
    sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[cfg(unix)]
struct ExportRelationship {
    #[serde(rename = "type")]
    relationship_type: &'static str,
    parent_session_id: String,
    child_session_id: String,
}

#[derive(Serialize)]
#[cfg(unix)]
struct ExportManifestDocument {
    schema: &'static str,
    schema_version: u8,
    root_session_id: String,
    member_count: usize,
    source_bytes: u64,
    members: Vec<ExportManifestMember>,
    relationships: Vec<ExportRelationship>,
    completeness: ExportCompleteness,
}

#[derive(Serialize)]
#[cfg(unix)]
struct ExportManifestMember {
    path: String,
    bytes: u64,
    sha256: String,
}

#[derive(Serialize)]
#[cfg(unix)]
struct ExportCompleteness {
    complete: bool,
    omissions: Vec<String>,
}

#[derive(Default, Clone)]
#[cfg(unix)]
struct WarningCollector {
    warnings: Vec<String>,
    omitted: usize,
}

#[cfg(unix)]
impl WarningCollector {
    fn push(&mut self, message: impl AsRef<str>) {
        let message = bounded_warning(message.as_ref());
        if self.warnings.len() < SESSION_EXPORT_MAX_WARNINGS {
            self.warnings.push(message);
        } else {
            self.omitted = self.omitted.saturating_add(1);
        }
    }

    fn finish(&mut self) -> Vec<String> {
        if self.omitted > 0 {
            let omitted = bounded_warning(&format!(
                "omitted {} additional session export warnings",
                self.omitted
            ));
            if self.warnings.len() == SESSION_EXPORT_MAX_WARNINGS {
                self.warnings.pop();
            }
            self.warnings.push(omitted);
            self.omitted = 0;
        }
        std::mem::take(&mut self.warnings)
    }
}

#[cfg(unix)]
fn bounded_warning(message: &str) -> String {
    let sanitized = sanitize_display_text(message);
    let mut chars = sanitized.chars();
    let mut bounded = chars
        .by_ref()
        .take(SESSION_EXPORT_MAX_WARNING_CHARS)
        .collect::<String>();
    if chars.next().is_some() {
        bounded.push('…');
    }
    bounded
}

/// Export one persisted session and its referenced child sessions without invoking a provider.
///
pub(crate) fn export_session(
    manager: &SessionManager,
    session: &Session,
    destination: &Path,
) -> anyhow::Result<SessionExportReport> {
    export_session_with_cancellation(manager, session, destination, &AgentCancellation::default())
}

pub(crate) fn export_session_with_cancellation(
    manager: &SessionManager,
    session: &Session,
    destination: &Path,
    cancellation: &AgentCancellation,
) -> anyhow::Result<SessionExportReport> {
    #[cfg(not(unix))]
    {
        let _ = (manager, session, destination, cancellation);
        anyhow::bail!(
            "session export is Unix-only because private permissions cannot be guaranteed"
        )
    }
    #[cfg(unix)]
    {
        cancellation.check()?;
        let root = &manager.root;
        validate_session_root(root)?;
        validate_session_id(session.id.clone())?;
        let expected_primary = primary_path(root, &session.id)?;
        if session.path != expected_primary {
            anyhow::bail!("session has an unexpected primary path")
        }
        let destination = validate_destination(destination)?;
        let mut manifest = ExportManifest {
            root_session_id: session.id.clone(),
            members: Vec::new(),
            relationships: BTreeSet::new(),
            source_bytes: 0,
            warnings: WarningCollector::default(),
            locks: Vec::new(),
            graph_nodes: 0,
        };
        session.ensure_active_lease()?;
        manifest.lock_jsonl(&expected_primary, cancellation)?;
        let primary = open_existing_primary(root, &session.id)?
            .ok_or_else(|| anyhow::anyhow!("session JSONL is missing"))?;
        super::format::ensure_supported_session_format(&primary, &session.id)?;
        let primary_length = checked_source_length(primary.metadata()?.len())?;
        let primary_children = discover_children(
            &primary,
            primary_length,
            root,
            &session.id,
            &mut manifest,
            cancellation,
        )?;
        add_member(
            &mut manifest,
            format!("{}.jsonl", session.id),
            primary,
            cancellation,
        )?;
        add_optional_member(
            &mut manifest,
            root,
            &format!("{}.metadata.json", session.id),
            format!("{}.metadata.json", session.id),
            true,
            cancellation,
        )?;
        let history_children = collect_history(
            &mut manifest,
            root,
            &session.id,
            ".history",
            true,
            cancellation,
        )?;
        let child_root = root.join("subagents");
        let mut pending = primary_children;
        pending.extend(history_children);
        let mut processed = BTreeSet::new();
        while let Some(child_id) = pending.pop_first() {
            cancellation.check()?;
            manifest.charge_graph_node()?;
            if !processed.insert(child_id.clone()) {
                continue;
            }
            let Some(child_children) =
                collect_child(&mut manifest, &child_root, root, &child_id, cancellation)?
            else {
                continue;
            };
            pending.extend(child_children);
        }
        cancellation.check()?;
        let member_count = manifest.members.len();
        let source_bytes = manifest.source_bytes;
        let mut warnings = manifest.warnings.finish();
        write_archive(
            &mut manifest,
            &warnings.clone(),
            &destination,
            cancellation,
            &mut warnings,
        )?;
        Ok(SessionExportReport {
            destination: destination.path,
            member_count,
            source_bytes,
            warnings,
        })
    }
}

pub(crate) fn export_destination(root: &Path, session_id: &str) -> anyhow::Result<PathBuf> {
    #[cfg(not(unix))]
    {
        let _ = (root, session_id);
        anyhow::bail!(
            "session export is Unix-only because private permissions cannot be guaranteed"
        )
    }
    #[cfg(unix)]
    {
        validate_session_id(session_id.to_string())?;
        let directory = prepare_export_directory(root)?;
        let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
        for suffix in 0..SESSION_EXPORT_TEMP_ATTEMPTS {
            let name = if suffix == 0 {
                format!("{session_id}-{stamp}.zip")
            } else {
                format!("{session_id}-{stamp}-{suffix}.zip")
            };
            let path = directory.join(name);
            if !path.exists() {
                return Ok(path);
            }
        }
        anyhow::bail!("could not allocate a unique session export destination")
    }
}

/// Prepare the private directory used for session exports.
///
/// The storage root may retain its existing non-writable-to-others mode (the
/// runtime historically creates it before the session store), but the export
/// directory itself is always owner-private. Existing unsafe directories are
/// rejected rather than repaired implicitly.
#[cfg(unix)]
pub(crate) fn prepare_export_directory(root: &Path) -> anyhow::Result<PathBuf> {
    ensure_export_root(root)?;
    let exports = root.join("exports");
    match fs::symlink_metadata(&exports) {
        Ok(_) => validate_export_directory(&exports)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700);
            builder.create(&exports)?;
            validate_export_directory(&exports)?;
        }
        Err(error) => return Err(error.into()),
    }
    Ok(exports)
}
#[cfg(unix)]
fn ensure_export_root(root: &Path) -> anyhow::Result<()> {
    match fs::symlink_metadata(root) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(root)?;
        }
        Err(error) => return Err(error.into()),
    }
    let metadata = fs::symlink_metadata(root)?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
        anyhow::bail!("session export storage root must be a non-symlink directory")
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no preconditions and only reads process identity.
        let user_id = unsafe { libc::geteuid() };
        if metadata.uid() != user_id {
            anyhow::bail!("session export storage root owner is not current user")
        }
        if metadata.mode() & 0o022 != 0 {
            anyhow::bail!("session export storage root is writable by group or other users")
        }
    }
    Ok(())
}

#[cfg(unix)]
fn validate_export_directory(path: &Path) -> anyhow::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
        anyhow::bail!("session export directory must be a non-symlink directory")
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no preconditions and only reads process identity.
        let user_id = unsafe { libc::geteuid() };
        if metadata.uid() != user_id {
            anyhow::bail!("session export directory owner is not current user")
        }
        if metadata.mode() & 0o077 != 0 {
            anyhow::bail!("session export directory permissions are not owner-private")
        }
    }
    Ok(())
}
#[cfg(unix)]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::{SessionManager, store::secure_test_session_root};
    use serde_json::json;
    use std::io::Read;
    use tempfile::TempDir;
    use zip::ZipArchive;

    fn session_fixture() -> (TempDir, SessionManager, Session, Vec<u8>) {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("sessions");
        let manager = SessionManager::new(root.clone());
        let session = manager.create().unwrap();
        let child_root = root.join("subagents");
        fs::create_dir_all(&child_root).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&child_root, fs::Permissions::from_mode(0o700)).unwrap();
        }
        (temp, manager, session, Vec::new())
    }

    const VERSIONED_RAW_PRIMARY: &[u8] = b"{\"format_version\":1,raw primary\n";

    /// Prefixes a raw fixture record with the current history format version.
    fn versioned_line(record: &serde_json::Value) -> String {
        let compact = record.to_string();
        format!(
            "{{\"format_version\":{},{}\n",
            crate::sessions::format::SESSION_FORMAT_VERSION,
            &compact[1..]
        )
    }

    fn write_private(path: &Path, bytes: &[u8]) {
        fs::write(path, bytes).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        }
    }

    fn archive_members(path: &Path) -> Vec<(String, Vec<u8>)> {
        let file = File::open(path).unwrap();
        let mut archive = ZipArchive::new(file).unwrap();
        let mut members = Vec::new();
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).unwrap();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            members.push((entry.name().to_string(), bytes));
        }
        members
    }

    #[test]
    fn export_preserves_raw_members_and_history_layout() {
        let (temp, manager, session, _) = session_fixture();
        let root = manager.root.clone();
        let child_path = root.join("subagents/child.jsonl");
        let child_output = json!({
            "summary": {"total": 1, "completed": 1, "failed": 0},
            "results": [{
                "id": "task-1", "status": "completed", "intent": "child task",
                "agent": null, "identity": null, "cwd": root, "session_id": "child",
                "session_path": child_path, "changed_files": [], "output": "ok",
                "output_truncated": false, "error": null
            }]
        });
        let primary = format!(
            "{{\"format_version\":1,not-json-but-raw\n{}\n",
            json!({
                "event_type": "tool_result",
                "payload": {
                    "result": {
                        "tool_name": "subagents",
                        "content": serde_json::to_string(&child_output).unwrap()
                    }
                }
            })
        )
        .into_bytes();
        write_private(session.path(), &primary);
        write_private(
            &root.join(format!("{}.metadata.json", session.id())),
            b"metadata with exact spacing\n",
        );
        write_private(&child_path, b"{\"format_version\":1,child\x00raw\n");
        write_private(
            &root.join("subagents/child.metadata.json"),
            b"child metadata\n",
        );

        let history = root.join(".history").join(session.id());
        fs::create_dir_all(&history).unwrap();
        let child_history = root.join("subagents/.history/child");
        fs::create_dir_all(&child_history).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(root.join(".history"), fs::Permissions::from_mode(0o700)).unwrap();
            fs::set_permissions(&history, fs::Permissions::from_mode(0o700)).unwrap();
            fs::set_permissions(
                root.join("subagents/.history"),
                fs::Permissions::from_mode(0o700),
            )
            .unwrap();
            fs::set_permissions(&child_history, fs::Permissions::from_mode(0o700)).unwrap();
        }
        write_private(
            &history.join("2.jsonl"),
            b"{\"format_version\":1,primary history 2\n",
        );
        write_private(
            &history.join("1.jsonl"),
            b"{\"format_version\":1,primary history 1\n",
        );
        write_private(
            &child_history.join("1.jsonl"),
            b"{\"format_version\":1,child history\n",
        );
        secure_test_session_root(&root);

        let destination = temp.path().join("export.zip");
        let report = export_session(&manager, &session, &destination).unwrap();
        let members = archive_members(&destination);
        assert_eq!(report.member_count, 7);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        let manifest_index = members
            .iter()
            .position(|(path, _)| path == "manifest.json")
            .unwrap();
        let manifest_bytes = members[manifest_index].1.clone();
        let manifest: Value = serde_json::from_slice(&manifest_bytes).unwrap();
        let mut source_members = members;
        source_members.remove(manifest_index);
        assert_eq!(manifest["schema"], "magi-code.session_export");
        assert_eq!(manifest["schema_version"], 1);
        assert_eq!(manifest["root_session_id"], session.id());
        assert_eq!(manifest["member_count"], report.member_count);
        assert_eq!(manifest["source_bytes"], report.source_bytes);
        assert_eq!(manifest["completeness"]["complete"], true);
        assert!(
            manifest["completeness"]["omissions"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            manifest["relationships"],
            json!([{
                "type": "child_session",
                "parent_session_id": session.id(),
                "child_session_id": "child"
            }])
        );
        for (path, bytes) in &source_members {
            let listed = manifest["members"]
                .as_array()
                .unwrap()
                .iter()
                .find(|member| member["path"] == *path)
                .unwrap();
            assert_eq!(listed["bytes"], bytes.len() as u64);
            assert_eq!(listed["sha256"], lower_hex(Sha256::digest(bytes)));
        }
        assert_eq!(
            report.source_bytes,
            source_members
                .iter()
                .map(|(_, bytes)| bytes.len() as u64)
                .sum::<u64>()
        );
        assert_eq!(
            source_members,
            vec![
                (
                    format!(".history/{}/1.jsonl", session.id()),
                    b"{\"format_version\":1,primary history 1\n".to_vec(),
                ),
                (
                    format!(".history/{}/2.jsonl", session.id()),
                    b"{\"format_version\":1,primary history 2\n".to_vec(),
                ),
                (format!("{}.jsonl", session.id()), primary),
                (
                    format!("{}.metadata.json", session.id()),
                    b"metadata with exact spacing\n".to_vec(),
                ),
                (
                    "subagents/.history/child/1.jsonl".to_string(),
                    b"{\"format_version\":1,child history\n".to_vec(),
                ),
                (
                    "subagents/child.jsonl".to_string(),
                    b"{\"format_version\":1,child\0raw\n".to_vec()
                ),
                (
                    "subagents/child.metadata.json".to_string(),
                    b"child metadata\n".to_vec(),
                ),
            ]
        );
    }

    #[test]
    fn missing_child_is_a_bounded_warning_and_does_not_abort_export() {
        let (_temp, manager, session, _) = session_fixture();
        let root = manager.root.clone();
        let missing_path = root.join("subagents/missing.jsonl");
        let child_output = json!({
            "summary": {"total": 1, "completed": 1, "failed": 0},
            "results": [{"id":"task-1","status":"completed","intent":"x","agent":null,"identity":null,"cwd":root,"session_id":"missing","session_path":missing_path,"changed_files":[],"output":"","output_truncated":false,"error":null}]
        });
        let primary = json!({
            "event_type": "tool_result",
            "payload": {
                "result": {
                    "tool_name": "subagents",
                    "content": serde_json::to_string(&child_output).unwrap()
                }
            }
        });
        write_private(session.path(), versioned_line(&primary).as_bytes());
        secure_test_session_root(&root);
        let destination = root.parent().unwrap().join("missing-child.zip");
        let report = export_session(&manager, &session, &destination).unwrap();
        assert_eq!(report.member_count, 1);
        assert_eq!(report.warnings, vec!["child session missing is missing"]);
        assert!(destination.exists());
    }

    #[cfg(unix)]
    #[test]
    fn unsafe_child_permissions_are_a_partial_omission() {
        use std::os::unix::fs::PermissionsExt;
        let (_temp, manager, session, _) = session_fixture();
        let root = manager.root.clone();
        let child_path = root.join("subagents/unsafe.jsonl");
        write_private(&child_path, b"child\n");
        fs::set_permissions(&child_path, fs::Permissions::from_mode(0o644)).unwrap();
        let child_output = json!({
            "summary": {"total": 1, "completed": 1, "failed": 0},
            "results": [{"id":"task-1","status":"completed","intent":"x","agent":null,"identity":null,"cwd":root,"session_id":"unsafe","session_path":child_path,"changed_files":[],"output":"","output_truncated":false,"error":null}]
        });
        let primary = json!({"event_type":"tool_result","payload":{"result":{"tool_name":"subagents","content":serde_json::to_string(&child_output).unwrap()}}});
        write_private(session.path(), versioned_line(&primary).as_bytes());
        secure_test_session_root(&root);
        let destination = root.parent().unwrap().join("unsafe-child.zip");
        let report = export_session(&manager, &session, &destination).unwrap();
        assert!(
            report
                .warnings
                .iter()
                .any(|warning| warning.contains("unsafe"))
        );
        assert_eq!(report.member_count, 1);
    }

    #[test]
    fn unsafe_primary_fails_before_creating_destination() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("sessions");
        let manager = SessionManager::new(root.clone());
        let session = manager.create().unwrap();
        let destination = temp.path().join("unsafe.zip");
        #[cfg(unix)]
        std::os::unix::fs::symlink(temp.path().join("outside"), session.path()).unwrap();
        #[cfg(not(unix))]
        write_private(session.path(), b"not present");
        let error = export_session(&manager, &session, &destination).unwrap_err();
        assert!(!destination.exists());
        assert!(!error.to_string().is_empty());
    }

    #[test]
    fn destination_is_not_overwritten() {
        let (temp, manager, session, _) = session_fixture();
        write_private(session.path(), VERSIONED_RAW_PRIMARY);
        secure_test_session_root(&manager.root);
        let destination = temp.path().join("existing.zip");
        write_private(&destination, b"keep me");
        let error = export_session(&manager, &session, &destination).unwrap_err();
        assert!(error.to_string().contains("already exists"));
        assert_eq!(fs::read(destination).unwrap(), b"keep me");
    }

    #[cfg(unix)]
    #[test]
    fn published_archive_is_owner_private() {
        use std::os::unix::fs::PermissionsExt;
        let (temp, manager, session, _) = session_fixture();
        write_private(session.path(), VERSIONED_RAW_PRIMARY);
        secure_test_session_root(&manager.root);
        let destination = temp.path().join("private.zip");
        export_session(&manager, &session, &destination).unwrap();
        assert_eq!(
            fs::metadata(destination).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn source_limit_is_checked_before_archive_creation() {
        let (temp, manager, session, _) = session_fixture();
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(session.path())
            .unwrap();
        std::io::Write::write_all(&mut file, VERSIONED_RAW_PRIMARY).unwrap();
        file.set_len(SESSION_EXPORT_MAX_SOURCE_BYTES + 1).unwrap();
        secure_test_session_root(&manager.root);
        let destination = temp.path().join("too-large.zip");
        let error = export_session(&manager, &session, &destination).unwrap_err();
        assert!(error.to_string().contains("source-byte limit"));
        assert!(!destination.exists());
    }

    #[test]
    fn export_zip_is_deterministic_for_unchanged_sources() {
        let (temp, manager, session, _) = session_fixture();
        write_private(session.path(), VERSIONED_RAW_PRIMARY);
        secure_test_session_root(&manager.root);
        let first = temp.path().join("first.zip");
        let second = temp.path().join("second.zip");
        export_session(&manager, &session, &first).unwrap();
        export_session(&manager, &session, &second).unwrap();
        assert_eq!(fs::read(first).unwrap(), fs::read(second).unwrap());
    }

    #[test]
    fn malformed_child_reference_requires_both_identity_fields() {
        let (_temp, manager, session, _) = session_fixture();
        let primary = json!({
            "event_type": "tool_result",
            "payload": {"result": {"tool_name": "subagents", "content": serde_json::to_string(&json!({
                "summary": {"total": 1, "completed": 1, "failed": 0},
                "results": [{"id":"task-1","status":"completed","intent":"x","agent":null,"identity":null,"cwd":".","session_id":"child","changed_files":[],"output":"","output_truncated":false,"error":null}]
            })).unwrap()}}
        });
        write_private(session.path(), versioned_line(&primary).as_bytes());
        secure_test_session_root(&manager.root);
        let destination = manager.root.parent().unwrap().join("malformed.zip");
        let report = export_session(&manager, &session, &destination).unwrap();
        assert_eq!(report.member_count, 1);
        assert_eq!(
            report.warnings,
            vec!["skipped child session reference without session_id or session_path"]
        );
    }

    #[test]
    fn warning_collector_caps_and_sanitizes_diagnostics() {
        let mut collector = WarningCollector::default();
        for _ in 0..(SESSION_EXPORT_MAX_WARNINGS + 10) {
            collector.push("token=secret\x1b[31m".to_string() + &"x".repeat(600));
        }
        let warnings = collector.finish();
        assert_eq!(warnings.len(), SESSION_EXPORT_MAX_WARNINGS);
        assert!(
            warnings
                .iter()
                .all(|warning| warning.len() <= SESSION_EXPORT_MAX_WARNING_CHARS + 3)
        );
        assert!(warnings.iter().all(|warning| !warning.contains("secret")));
    }
}
