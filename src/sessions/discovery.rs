//! Read-only, bounded inventory of primary durable session files.
use super::{Session, SessionManager};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;

pub(crate) fn discovery_signature(path: &std::path::Path) -> Result<[u8; 32], &'static str> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| "stale_revision")?;
    let lock = path
        .extension()
        .is_some_and(|extension| extension == "lock");
    let mut digest = Sha256::new();
    digest.update(
        path.file_name()
            .ok_or("discovery_unavailable")?
            .as_encoded_bytes(),
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            GetFileInformationByHandle,
        };
        // Query identity without following reparse points or taking a data access lock.
        let file = std::fs::File::options()
            .access_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
            .map_err(|_| "stale_revision")?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file owns the handle throughout the call; info is writable.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err("stale_revision");
        }
        for value in [
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
            info.nNumberOfLinks,
            metadata.file_attributes(),
        ] {
            digest.update(value.to_le_bytes());
        }
        digest.update(metadata.creation_time().to_le_bytes());
        if !lock {
            digest.update(metadata.file_size().to_le_bytes());
            digest.update(metadata.last_write_time().to_le_bytes());
        }
    }
    #[cfg(unix)]
    for value in [
        metadata.dev(),
        metadata.ino(),
        metadata.mode() as u64,
        metadata.uid() as u64,
        metadata.nlink(),
        if lock { 0 } else { metadata.len() },
        if lock { 0 } else { metadata.mtime() as u64 },
        if lock {
            0
        } else {
            metadata.mtime_nsec() as u64
        },
        if lock { 0 } else { metadata.ctime() as u64 },
        if lock {
            0
        } else {
            metadata.ctime_nsec() as u64
        },
    ] {
        digest.update(value.to_le_bytes());
    }
    Ok(digest.finalize().into())
}

impl SessionManager {
    pub(crate) fn validate_discovery_root(&self) -> Result<(), &'static str> {
        super::store::validate_session_root(&self.root).map_err(|_| "discovery_unavailable")
    }
    /// No leases, metadata repair, retention sweep or permission changes.
    pub(crate) fn discovery_inventory(
        &self,
        cancellation: &crate::cancellation::AgentCancellation,
        deadline: std::time::Instant,
    ) -> Result<(Vec<Session>, [u8; 32]), &'static str> {
        super::store::validate_session_root(&self.root).map_err(|_| "discovery_unavailable")?;
        let mut files = BTreeMap::new();
        for (index, entry) in std::fs::read_dir(&self.root)
            .map_err(|_| "discovery_unavailable")?
            .enumerate()
        {
            cancellation.check().map_err(|_| "operation_cancelled")?;
            if std::time::Instant::now() >= deadline {
                return Err("discovery_limit");
            }
            if index == 4096 {
                return Err("discovery_limit");
            }
            let entry = entry.map_err(|_| "discovery_unavailable")?;
            // Hidden work contexts must not change or invalidate conversation discovery.
            if entry.file_name() == super::SERVICE_SESSIONS_DIR {
                continue;
            }
            files.insert(entry.file_name(), discovery_signature(&entry.path())?);
        }
        let mut digest = Sha256::new();
        let mut sessions = Vec::new();
        for (name, signature) in files {
            digest.update(signature);
            let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".jsonl")) else {
                continue;
            };
            if id.len() > 64 || super::validate_session_id(id.to_owned()).is_err() {
                return Err("discovery_unavailable");
            }
            if sessions.len() == 256 {
                return Err("discovery_limit");
            }
            sessions.push(self.open(id).map_err(|_| "discovery_unavailable")?);
        }
        Ok((sessions, digest.finalize().into()))
    }
}
