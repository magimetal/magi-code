use memmap2::Mmap;
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

pub(super) const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
pub(super) const SMALL_FILE_READ_BYTES: u64 = 128 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReadKind {
    Empty,
    Small,
    Mmap,
    Prefix,
}

#[derive(Debug)]
pub(super) enum ReadOutcome {
    Bytes {
        bytes: Vec<u8>,
        bytes_scanned: u64,
        truncated: bool,
        #[cfg_attr(not(test), allow(dead_code))]
        kind: ReadKind,
    },
    Skipped,
}

pub(super) fn read_file_bytes(path: &Path) -> io::Result<ReadOutcome> {
    let metadata = match path.symlink_metadata() {
        Ok(metadata) => metadata,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
            ) =>
        {
            return Ok(ReadOutcome::Skipped);
        }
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
            kind: ReadKind::Empty,
        });
    }

    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
            ) =>
        {
            return Ok(ReadOutcome::Skipped);
        }
        Err(error) => return Err(error),
    };

    if size <= SMALL_FILE_READ_BYTES {
        let mut bytes = Vec::with_capacity(size as usize);
        file.read_to_end(&mut bytes)?;
        return Ok(ReadOutcome::Bytes {
            bytes,
            bytes_scanned: size,
            truncated: false,
            kind: ReadKind::Small,
        });
    }

    if size <= MAX_FILE_BYTES {
        if let Ok(mmap) = mmap_file(&file) {
            return Ok(ReadOutcome::Bytes {
                bytes: mmap[..].to_vec(),
                bytes_scanned: size,
                truncated: false,
                kind: ReadKind::Mmap,
            });
        }
        let mut bytes = Vec::with_capacity(size as usize);
        file.read_to_end(&mut bytes)?;
        return Ok(ReadOutcome::Bytes {
            bytes,
            bytes_scanned: size,
            truncated: false,
            kind: ReadKind::Mmap,
        });
    }

    let prefix_len = MAX_FILE_BYTES as usize;
    if let Ok(mmap) = mmap_file(&file) {
        return Ok(ReadOutcome::Bytes {
            bytes: mmap[..prefix_len].to_vec(),
            bytes_scanned: MAX_FILE_BYTES,
            truncated: true,
            kind: ReadKind::Prefix,
        });
    }
    let mut bytes = vec![0; prefix_len];
    file.read_exact(&mut bytes)?;
    Ok(ReadOutcome::Bytes {
        bytes,
        bytes_scanned: MAX_FILE_BYTES,
        truncated: true,
        kind: ReadKind::Prefix,
    })
}

fn mmap_file(file: &File) -> io::Result<Mmap> {
    // SAFETY: file is opened read-only, metadata proved regular file before open,
    // returned mmap is copied into owned bytes before file is dropped/mutated here.
    unsafe { Mmap::map(file) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::io::{Seek, SeekFrom, Write};

    #[test]
    fn small_file_uses_vec_branch() {
        let temp = tempfile::TempDir::new().unwrap();
        let path = temp.path().join("small.txt");
        fs::write(&path, "needle").unwrap();

        let ReadOutcome::Bytes {
            bytes,
            kind,
            truncated,
            ..
        } = read_file_bytes(&path).unwrap()
        else {
            panic!("expected bytes");
        };

        assert_eq!(bytes, b"needle");
        assert_eq!(kind, ReadKind::Small);
        assert!(!truncated);
    }

    #[test]
    fn large_file_uses_mmap_policy_branch() {
        let temp = tempfile::TempDir::new().unwrap();
        let path = temp.path().join("large.txt");
        let mut file = File::create(&path).unwrap();
        file.write_all(&vec![b'a'; SMALL_FILE_READ_BYTES as usize + 1])
            .unwrap();

        let ReadOutcome::Bytes {
            bytes,
            kind,
            truncated,
            ..
        } = read_file_bytes(&path).unwrap()
        else {
            panic!("expected bytes");
        };

        assert_eq!(bytes.len(), SMALL_FILE_READ_BYTES as usize + 1);
        assert_eq!(kind, ReadKind::Mmap);
        assert!(!truncated);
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
            kind,
            truncated,
        } = read_file_bytes(&path).unwrap()
        else {
            panic!("expected bytes");
        };

        assert_eq!(bytes.len(), MAX_FILE_BYTES as usize);
        assert_eq!(bytes_scanned, MAX_FILE_BYTES);
        assert_eq!(kind, ReadKind::Prefix);
        assert!(truncated);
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
            read_file_bytes(&path).unwrap(),
            ReadOutcome::Skipped
        ));
    }
}
