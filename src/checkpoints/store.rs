use super::{
    capture::{CHECKPOINT_SCHEMA_VERSION, LedgerRead, SnapshotBlobRef, SnapshotLedgerRecord},
    sanitized_diagnostic,
};
use crate::{
    config::McPaths,
    persistence::{CrossProcessFileLock, atomic_write},
};
use sha2::{Digest, Sha256};
use std::{fs, io::ErrorKind, path::PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckpointStore {
    pub(super) root: PathBuf,
}

impl CheckpointStore {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub(crate) fn from_paths(paths: &McPaths) -> Self {
        Self::new(paths.checkpoints.clone())
    }

    pub(super) fn blobs_dir(&self) -> PathBuf {
        self.root.join("blobs")
    }

    pub(super) fn ledgers_dir(&self) -> PathBuf {
        self.root.join("ledgers")
    }

    pub(super) fn ledger_path(&self, session_id: &str) -> PathBuf {
        self.ledgers_dir().join(format!("{session_id}.jsonl"))
    }

    pub(super) fn blob_path(&self, sha256: &str) -> PathBuf {
        self.blobs_dir().join(sha256)
    }

    fn mutation_lock_target(&self) -> PathBuf {
        self.root.with_file_name("checkpoint-store")
    }

    pub(super) fn lock_mutations(&self) -> anyhow::Result<CrossProcessFileLock> {
        CrossProcessFileLock::acquire(&self.mutation_lock_target())
    }

    pub(super) fn write_blob(&self, bytes: &[u8]) -> anyhow::Result<SnapshotBlobRef> {
        let sha256 = sha256_hex(bytes);
        let path = self.blob_path(&sha256);
        if path.exists() {
            return Ok(SnapshotBlobRef {
                sha256,
                bytes: bytes.len() as u64,
            });
        }
        atomic_write(&path, bytes)?;
        Ok(SnapshotBlobRef {
            sha256,
            bytes: bytes.len() as u64,
        })
    }

    pub(super) fn read_blob(&self, blob: &SnapshotBlobRef) -> anyhow::Result<Vec<u8>> {
        let bytes = fs::read(self.blob_path(&blob.sha256))?;
        if sha256_hex(&bytes) != blob.sha256 {
            anyhow::bail!("checkpoint blob hash mismatch");
        }
        Ok(bytes)
    }

    pub(super) fn append_record(&self, record: &SnapshotLedgerRecord) -> anyhow::Result<()> {
        let ledger = self.ledger_path(&record.event.session_id);
        if let Some(parent) = ledger.parent() {
            fs::create_dir_all(parent)?;
        }
        let _lock = CrossProcessFileLock::acquire(&ledger)?;
        let mut bytes = match fs::read(&ledger) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        if !bytes.is_empty() && !bytes.ends_with(b"\n") {
            bytes.push(b'\n');
        }
        bytes.extend_from_slice(&serde_json::to_vec(record)?);
        bytes.push(b'\n');
        atomic_write(&ledger, &bytes)
    }

    pub(crate) fn read_records(&self, session_id: &str) -> LedgerRead {
        let ledger = self.ledger_path(session_id);
        let mut read = LedgerRead::default();
        let text = match fs::read_to_string(&ledger) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return read,
            Err(error) => {
                read.diagnostics.push(sanitized_diagnostic(format!(
                    "checkpoint ledger read failed: {error}"
                )));
                return read;
            }
        };
        for (index, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<SnapshotLedgerRecord>(line) {
                Ok(record) if record.schema_version == CHECKPOINT_SCHEMA_VERSION => {
                    read.records.push(record);
                }
                Ok(_) => read.diagnostics.push(format!(
                    "ignored checkpoint ledger line {}: unsupported_schema_version",
                    index + 1
                )),
                Err(_) => read.diagnostics.push(format!(
                    "ignored checkpoint ledger line {}: malformed_json",
                    index + 1
                )),
            }
        }
        read
    }

    pub(crate) fn prune_session(&self, session_id: &str) -> anyhow::Result<()> {
        if !self.validate_deletion_directories()? {
            return Ok(());
        }
        let _mutation_lock = self.lock_mutations()?;
        if !self.validate_deletion_directories()? {
            return Ok(());
        }
        let ledger = self.ledger_path(session_id);
        if ledger.exists() {
            fs::remove_file(&ledger)?;
        }
        self.prune_unreferenced_blobs_locked()
    }

    pub(crate) fn prune_unreferenced_blobs(&self) -> anyhow::Result<()> {
        if !self.validate_deletion_directories()? {
            return Ok(());
        }
        let _mutation_lock = self.lock_mutations()?;
        if !self.validate_deletion_directories()? {
            return Ok(());
        }
        self.prune_unreferenced_blobs_locked()
    }

    fn validate_deletion_directories(&self) -> anyhow::Result<bool> {
        if !validate_owned_directory(&self.root)? {
            return Ok(false);
        }
        for path in [self.ledgers_dir(), self.blobs_dir()] {
            match fs::symlink_metadata(&path) {
                Ok(_) => {
                    if !validate_owned_directory(&path)? {
                        anyhow::bail!("unsafe checkpoint directory: {}", path.display());
                    }
                }
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(true)
    }

    fn prune_unreferenced_blobs_locked(&self) -> anyhow::Result<()> {
        let mut referenced = std::collections::BTreeSet::new();
        let ledgers = self.ledgers_dir();
        if ledgers.exists() {
            for entry in fs::read_dir(&ledgers)? {
                let entry = entry?;
                let file_type = entry.file_type()?;
                if file_type.is_symlink() {
                    anyhow::bail!("unsafe checkpoint ledger entry");
                }
                if !file_type.is_file() {
                    continue;
                }
                let file_name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("checkpoint ledger name is not UTF-8"))?;
                let Some(session_id) = file_name.strip_suffix(".jsonl") else {
                    continue;
                };
                crate::sessions::validate_session_id(session_id.to_string())?;
                let read = self.read_records(session_id);
                if !read.diagnostics.is_empty() {
                    anyhow::bail!("checkpoint ledger could not be read completely");
                }
                for record in read.records {
                    if let Some(blob) = record.event.pre {
                        referenced.insert(blob.sha256);
                    }
                    if let Some(blob) = record.event.post {
                        referenced.insert(blob.sha256);
                    }
                }
            }
        }
        let blobs = self.blobs_dir();
        if !blobs.exists() {
            return Ok(());
        }
        for entry in fs::read_dir(&blobs)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !referenced.contains(&name) {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
}

fn validate_owned_directory(path: &std::path::Path) -> anyhow::Result<bool> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
        anyhow::bail!("unsafe checkpoint directory: {}", path.display());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.uid() != unsafe { libc::geteuid() } {
            anyhow::bail!("checkpoint directory is not owned by the current user");
        }
    }
    Ok(true)
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    crate::hex::lower_hex(digest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkpoints::{
        FileSnapshotEvent, SnapshotCaptureStatus, SnapshotContext, SnapshotExclusionReason,
        SnapshotLedgerRecord, SnapshotTool, capture::capture_file_snapshot_with_hook,
    };
    use std::{sync::mpsc, thread, time::Duration};
    use tempfile::TempDir;

    fn store(temp: &TempDir) -> CheckpointStore {
        CheckpointStore::new(temp.path().join("mc/checkpoints"))
    }

    fn context(temp: &TempDir) -> SnapshotContext {
        let paths = McPaths::from_root(temp.path().join("mc"));
        SnapshotContext {
            store: CheckpointStore::from_paths(&paths),
            paths,
            session_id: "session".to_string(),
            user_turn: 1,
        }
    }

    #[test]
    fn blob_store_round_trips_by_hash() {
        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        let blob = store.write_blob(b"hello").unwrap();
        assert_eq!(store.read_blob(&blob).unwrap(), b"hello");
        assert_eq!(blob.sha256, sha256_hex(b"hello"));
    }

    #[test]
    fn blob_write_is_idempotent() {
        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        let first = store.write_blob(b"same").unwrap();
        let second = store.write_blob(b"same").unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn checkpoint_gc_waits_for_blob_publication() {
        let temp = TempDir::new().unwrap();
        let context = context(&temp);
        let old_record = SnapshotLedgerRecord::new(FileSnapshotEvent {
            session_id: "old-session".to_string(),
            user_turn: 1,
            tool: SnapshotTool::Edit,
            cwd: temp.path().to_path_buf(),
            relative_path: PathBuf::from("old.txt"),
            pre: None,
            post: None,
            status: SnapshotCaptureStatus::Excluded {
                reason: SnapshotExclusionReason::NotFile,
            },
        });
        context.store.append_record(&old_record).unwrap();
        let target = temp.path().join("new.txt");
        fs::write(&target, "new").unwrap();
        let (published_tx, published_rx) = mpsc::sync_channel(0);
        let (release_tx, release_rx) = mpsc::sync_channel(0);
        let capture_context = context.clone();
        let capture_root = temp.path().to_path_buf();
        let capture_target = target.clone();
        let capture = thread::spawn(move || {
            capture_file_snapshot_with_hook(
                &capture_context,
                &capture_root,
                SnapshotTool::WriteFile,
                &capture_target,
                None,
                Some(b"new"),
                || {
                    published_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                },
            )
        });
        published_rx.recv().unwrap();
        let prune_store = context.store.clone();
        let (started_tx, started_rx) = mpsc::sync_channel(0);
        let (pruned_tx, pruned_rx) = mpsc::sync_channel(0);
        let prune = thread::spawn(move || {
            started_tx.send(()).unwrap();
            pruned_tx
                .send(prune_store.prune_session("old-session"))
                .unwrap();
        });
        started_rx.recv().unwrap();
        assert!(matches!(
            pruned_rx.recv_timeout(Duration::from_millis(100)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));

        release_tx.send(()).unwrap();
        capture.join().unwrap().unwrap();
        pruned_rx.recv().unwrap().unwrap();
        prune.join().unwrap();

        let record = context.store.read_records("session").records.pop().unwrap();
        let post = record.event.post.unwrap();
        assert_eq!(context.store.read_blob(&post).unwrap(), b"new");

        let orphan = context.store.blobs_dir().join("orphan-after-failed-gc");
        fs::write(&orphan, "orphan").unwrap();
        context.store.prune_unreferenced_blobs().unwrap();
        assert!(!orphan.exists());
    }

    #[cfg(unix)]
    #[test]
    fn checkpoint_gc_rejects_symlinked_blob_directory() {
        use std::os::unix::fs::symlink;

        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        fs::create_dir_all(&store.root).unwrap();
        let outside = temp.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        let retained = outside.join("retained");
        fs::write(&retained, "keep").unwrap();
        symlink(&outside, store.blobs_dir()).unwrap();

        assert!(store.prune_unreferenced_blobs().is_err());
        assert_eq!(fs::read_to_string(retained).unwrap(), "keep");
    }

    #[test]
    fn retention_safety_preserves_blobs_for_malformed_retained_ledger() {
        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        fs::create_dir_all(store.blobs_dir()).unwrap();
        fs::create_dir_all(store.ledgers_dir()).unwrap();
        let retained = store.blobs_dir().join("retained");
        fs::write(&retained, "checkpoint").unwrap();
        fs::write(store.ledger_path("live-session"), "{malformed\n").unwrap();

        assert!(store.prune_unreferenced_blobs().is_err());
        assert_eq!(fs::read_to_string(retained).unwrap(), "checkpoint");
    }

    #[test]
    fn ledger_skips_malformed_lines() {
        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        let ledger = store.ledger_path("session");
        fs::create_dir_all(ledger.parent().unwrap()).unwrap();
        fs::write(&ledger, "not json\n").unwrap();
        let read = store.read_records("session");
        assert!(read.records.is_empty());
        assert_eq!(read.diagnostics.len(), 1);
    }

    #[test]
    fn ledger_append_recovers_after_truncated_line() {
        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        let ledger = store.ledger_path("session");
        fs::create_dir_all(ledger.parent().unwrap()).unwrap();
        fs::write(&ledger, "truncated").unwrap();
        let event = FileSnapshotEvent {
            session_id: "session".to_string(),
            user_turn: 1,
            tool: SnapshotTool::WriteFile,
            cwd: temp.path().to_path_buf(),
            relative_path: PathBuf::from("file.txt"),
            pre: None,
            post: None,
            status: SnapshotCaptureStatus::Excluded {
                reason: SnapshotExclusionReason::SecretPath,
            },
        };
        store
            .append_record(&SnapshotLedgerRecord::new(event))
            .unwrap();
        let read = store.read_records("session");
        assert_eq!(read.records.len(), 1);
        assert_eq!(read.diagnostics.len(), 1);
    }
}
