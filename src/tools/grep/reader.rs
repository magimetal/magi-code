use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

pub(super) const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug)]
pub(super) enum ReadOutcome {
    Bytes {
        bytes: Vec<u8>,
        bytes_scanned: u64,
        /// The file exceeded the per-file prefix cap. This is separate from
        /// exhaustion of the invocation-wide scan-byte budget.
        truncated: bool,
        scan_byte_limit_reached: bool,
    },
    /// The path was not a regular file (for example, a FIFO or directory).
    Skipped,
    /// The path disappeared or became unreadable after traversal found it.
    ReadErrorSkipped,
    /// No invocation-wide scan bytes remained for this file.
    ScanByteLimitReached,
}

pub(super) fn read_file_bytes(path: &Path, remaining_bytes: u64) -> io::Result<ReadOutcome> {
    if remaining_bytes == 0 {
        return Ok(ReadOutcome::ScanByteLimitReached);
    }

    let metadata = match path.symlink_metadata() {
        Ok(metadata) => metadata,
        Err(error) if is_recoverable(&error) => return Ok(ReadOutcome::ReadErrorSkipped),
        Err(error) => return Err(error),
    };
    if !metadata.file_type().is_file() {
        return Ok(ReadOutcome::Skipped);
    }
    let size = metadata.len();
    if size == 0 {
        return Ok(ReadOutcome::Bytes {
            bytes: Vec::new(),
            bytes_scanned: 0,
            truncated: false,
            scan_byte_limit_reached: false,
        });
    }

    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if is_recoverable(&error) => return Ok(ReadOutcome::ReadErrorSkipped),
        Err(error) => return Err(error),
    };

    read_opened_file(file, size, remaining_bytes)
}

/// Reads the searchable prefix of an opened file. `size` comes from metadata
/// read before opening, so the file may have grown, shrunk, or been replaced
/// at its path since then.
fn read_opened_file(file: impl Read, size: u64, remaining_bytes: u64) -> io::Result<ReadOutcome> {
    // A one-byte probe detects a file that grew after metadata was read, but
    // only when the probe cannot consume the last byte of the total budget.
    // The returned byte count deliberately covers searchable bytes, not the
    // discarded probe byte.
    let read_limit = MAX_FILE_BYTES.min(remaining_bytes).min(size);
    let probe = size <= MAX_FILE_BYTES && read_limit < remaining_bytes;
    let read_request = read_limit.saturating_add(u64::from(probe));
    let mut bytes = Vec::with_capacity(read_request as usize);
    if let Err(error) = file.take(read_request).read_to_end(&mut bytes) {
        if is_recoverable(&error) {
            return Ok(ReadOutcome::ReadErrorSkipped);
        }
        return Err(error);
    }

    let grew = bytes.len() as u64 > read_limit;
    bytes.truncate(read_limit as usize);
    let file_prefix_truncated = size > MAX_FILE_BYTES || grew;
    let scan_byte_limit_reached = size > remaining_bytes && remaining_bytes < MAX_FILE_BYTES;

    Ok(ReadOutcome::Bytes {
        bytes_scanned: bytes.len() as u64,
        bytes,
        truncated: file_prefix_truncated,
        scan_byte_limit_reached,
    })
}

fn is_recoverable(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::io::{Seek, SeekFrom, Write};

    #[test]
    fn empty_file_reads_no_bytes() {
        let temp = tempfile::TempDir::new().unwrap();
        let path = temp.path().join("empty.txt");
        File::create(&path).unwrap();

        let ReadOutcome::Bytes {
            bytes,
            bytes_scanned,
            truncated,
            scan_byte_limit_reached,
        } = read_file_bytes(&path, MAX_FILE_BYTES).unwrap()
        else {
            panic!("expected bytes");
        };

        assert!(bytes.is_empty());
        assert_eq!(bytes_scanned, 0);
        assert!(!truncated);
        assert!(!scan_byte_limit_reached);
    }

    #[test]
    fn small_file_reads_all_bytes() {
        let temp = tempfile::TempDir::new().unwrap();
        let path = temp.path().join("small.txt");
        fs::write(&path, "needle").unwrap();

        let ReadOutcome::Bytes {
            bytes,
            bytes_scanned,
            truncated,
            scan_byte_limit_reached,
            ..
        } = read_file_bytes(&path, MAX_FILE_BYTES).unwrap()
        else {
            panic!("expected bytes");
        };

        assert_eq!(bytes, b"needle");
        assert_eq!(bytes_scanned, 6);
        assert!(!truncated);
        assert!(!scan_byte_limit_reached);
    }

    #[test]
    fn large_file_below_cap_reads_all_bytes() {
        let temp = tempfile::TempDir::new().unwrap();
        let path = temp.path().join("large.txt");
        let len = 128 * 1024 + 1;
        fs::write(&path, vec![b'a'; len]).unwrap();

        let ReadOutcome::Bytes {
            bytes,
            bytes_scanned,
            truncated,
            scan_byte_limit_reached,
        } = read_file_bytes(&path, MAX_FILE_BYTES).unwrap()
        else {
            panic!("expected bytes");
        };

        assert_eq!(bytes.len(), len);
        assert_eq!(bytes_scanned, len as u64);
        assert!(!truncated);
        assert!(!scan_byte_limit_reached);
    }

    #[test]
    fn oversized_file_reads_prefix_only() {
        let temp = tempfile::TempDir::new().unwrap();
        let path = temp.path().join("huge.txt");
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&path)
            .unwrap();
        file.seek(SeekFrom::Start(MAX_FILE_BYTES + 9)).unwrap();
        file.write_all(b"x").unwrap();

        let ReadOutcome::Bytes {
            bytes,
            bytes_scanned,
            truncated,
            scan_byte_limit_reached,
        } = read_file_bytes(&path, MAX_FILE_BYTES).unwrap()
        else {
            panic!("expected bytes");
        };

        assert_eq!(bytes.len(), MAX_FILE_BYTES as usize);
        assert_eq!(bytes_scanned, bytes.len() as u64);
        assert!(truncated);
        assert!(!scan_byte_limit_reached);
    }

    #[test]
    fn remaining_budget_caps_read_and_reports_scan_limit_separately() {
        let temp = tempfile::TempDir::new().unwrap();
        let path = temp.path().join("budget.txt");
        fs::write(&path, b"abcdef").unwrap();

        let ReadOutcome::Bytes {
            bytes,
            bytes_scanned,
            truncated,
            scan_byte_limit_reached,
            ..
        } = read_file_bytes(&path, 3).unwrap()
        else {
            panic!("expected bytes");
        };

        assert_eq!(bytes, b"abc");
        assert_eq!(bytes_scanned, 3);
        assert!(!truncated);
        assert!(scan_byte_limit_reached);
    }

    #[test]
    fn exact_remaining_file_is_not_scan_limited() {
        let temp = tempfile::TempDir::new().unwrap();
        let path = temp.path().join("exact.txt");
        fs::write(&path, b"abc").unwrap();

        let ReadOutcome::Bytes {
            bytes,
            scan_byte_limit_reached,
            ..
        } = read_file_bytes(&path, 3).unwrap()
        else {
            panic!("expected bytes");
        };

        assert_eq!(bytes, b"abc");
        assert!(!scan_byte_limit_reached);
    }

    fn read_opened_bytes(file: File, size: u64) -> (Vec<u8>, u64, bool, bool) {
        let ReadOutcome::Bytes {
            bytes,
            bytes_scanned,
            truncated,
            scan_byte_limit_reached,
        } = read_opened_file(file, size, MAX_FILE_BYTES).unwrap()
        else {
            panic!("expected bytes");
        };
        (bytes, bytes_scanned, truncated, scan_byte_limit_reached)
    }

    #[test]
    fn growth_after_metadata_reads_old_size_and_marks_truncated() {
        let temp = tempfile::TempDir::new().unwrap();
        let path = temp.path().join("grew.txt");
        fs::write(&path, b"abc").unwrap();
        let file = File::open(&path).unwrap();
        OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"def")
            .unwrap();

        let (bytes, bytes_scanned, truncated, scan_byte_limit_reached) = read_opened_bytes(file, 3);

        assert_eq!(bytes, b"abc");
        assert_eq!(bytes_scanned, 3);
        assert!(truncated);
        assert!(!scan_byte_limit_reached);
    }

    #[test]
    fn truncation_after_metadata_reads_no_stale_bytes() {
        let temp = tempfile::TempDir::new().unwrap();
        let path = temp.path().join("truncated.txt");
        fs::write(&path, b"abcdef").unwrap();
        let file = File::open(&path).unwrap();
        OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(0)
            .unwrap();

        let (bytes, bytes_scanned, truncated, scan_byte_limit_reached) = read_opened_bytes(file, 6);

        assert!(bytes.is_empty());
        assert_eq!(bytes_scanned, 0);
        assert!(!truncated);
        assert!(!scan_byte_limit_reached);
    }

    #[cfg(unix)]
    #[test]
    fn path_replacement_after_open_reads_opened_file() {
        let temp = tempfile::TempDir::new().unwrap();
        let path = temp.path().join("replaced.txt");
        fs::write(&path, b"original").unwrap();
        let file = File::open(&path).unwrap();
        let replacement = temp.path().join("replacement.txt");
        fs::write(&replacement, b"replacement contents").unwrap();
        fs::rename(&replacement, &path).unwrap();

        let (bytes, bytes_scanned, truncated, scan_byte_limit_reached) = read_opened_bytes(file, 8);

        assert_eq!(bytes, b"original");
        assert_eq!(bytes_scanned, 8);
        assert!(!truncated);
        assert!(!scan_byte_limit_reached);
    }

    #[cfg(unix)]
    #[test]
    fn fifo_is_skipped_before_open() {
        use std::process::Command;
        let temp = tempfile::TempDir::new().unwrap();
        let path = temp.path().join("pipe");
        let status = Command::new("mkfifo").arg(&path).status().unwrap();
        assert!(status.success());

        assert!(matches!(
            read_file_bytes(&path, MAX_FILE_BYTES).unwrap(),
            ReadOutcome::Skipped
        ));
    }
}
