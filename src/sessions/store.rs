use std::{
    fs, io,
    path::{Path, PathBuf},
};

use super::read::validate_session_id;

pub(crate) const SESSION_ROOT_MODE: u32 = 0o700;
pub(crate) const SESSION_FILE_MODE: u32 = 0o600;

pub(crate) fn prepare_session_root(root: &Path) -> anyhow::Result<()> {
    if !root.exists() {
        fs::create_dir_all(root)?;
        set_mode(root, SESSION_ROOT_MODE)?;
    }
    validate_session_root(root)
}

pub(crate) fn validate_session_root(root: &Path) -> anyhow::Result<()> {
    let metadata = fs::symlink_metadata(root)?;
    validate_root_metadata(&metadata)
}

fn validate_root_metadata(metadata: &fs::Metadata) -> anyhow::Result<()> {
    if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
        anyhow::bail!("session root must be a non-symlink directory");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.uid() != unsafe { libc::geteuid() } {
            anyhow::bail!("session root owner is not current user");
        }
        if metadata.mode() & 0o077 != 0 {
            anyhow::bail!("session root permissions are not owner-private");
        }
    }
    Ok(())
}

pub(crate) fn primary_path(root: &Path, id: &str) -> anyhow::Result<PathBuf> {
    let id = validate_session_id(id.to_string())?;
    Ok(root.join(format!("{id}.jsonl")))
}

pub(crate) fn validate_existing_file(path: &Path) -> anyhow::Result<Option<fs::Metadata>> {
    let path_metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    validate_file_metadata(&path_metadata)?;
    Ok(Some(path_metadata))
}

fn validate_file_metadata(metadata: &fs::Metadata) -> anyhow::Result<()> {
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
        anyhow::bail!("session store object is not a regular file");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            anyhow::bail!("session store object has unexpected hard links");
        }
        if metadata.uid() != unsafe { libc::geteuid() } {
            anyhow::bail!("session store object owner is not current user");
        }
        if metadata.mode() & 0o077 != 0 {
            anyhow::bail!("session store object permissions are not owner-private");
        }
    }
    Ok(())
}

fn open_root(root: &Path) -> anyhow::Result<fs::File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut options = fs::OpenOptions::new();
        options
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW);
        let file = options.open(root)?;
        validate_root_metadata(&file.metadata()?)?;
        Ok(file)
    }
    #[cfg(not(unix))]
    {
        validate_session_root(root)?;
        Ok(fs::File::open(root)?)
    }
}

fn open_relative(root: &Path, name: &str, write: bool, create: bool) -> anyhow::Result<fs::File> {
    #[cfg(unix)]
    {
        use std::os::fd::{AsRawFd, FromRawFd};
        let root_file = open_root(root)?;
        let mut flags = if write {
            libc::O_WRONLY | libc::O_APPEND
        } else {
            libc::O_RDONLY
        };
        flags |= libc::O_CLOEXEC | libc::O_NOFOLLOW;
        if create {
            flags |= libc::O_CREAT;
        }
        let name = std::ffi::CString::new(name)
            .map_err(|_| anyhow::anyhow!("invalid session filename"))?;
        let fd = unsafe {
            libc::openat(
                root_file.as_raw_fd(),
                name.as_ptr(),
                flags,
                SESSION_FILE_MODE,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error().into());
        }
        let file = unsafe { fs::File::from_raw_fd(fd) };
        validate_file_metadata(&file.metadata()?)?;
        Ok(file)
    }
    #[cfg(not(unix))]
    {
        validate_session_root(root)?;
        let path = root.join(name);
        let mut options = fs::OpenOptions::new();
        options
            .read(!write)
            .write(write)
            .create(create)
            .append(write);
        let file = options.open(path)?;
        validate_file_metadata(&file.metadata()?)?;
        Ok(file)
    }
}

fn open_relative_new_or_existing(root: &Path, name: &str) -> anyhow::Result<(fs::File, bool)> {
    #[cfg(unix)]
    {
        use std::os::fd::{AsRawFd, FromRawFd};
        let root_file = open_root(root)?;
        let name = std::ffi::CString::new(name)
            .map_err(|_| anyhow::anyhow!("invalid session filename"))?;
        let flags = libc::O_WRONLY
            | libc::O_APPEND
            | libc::O_CREAT
            | libc::O_EXCL
            | libc::O_CLOEXEC
            | libc::O_NOFOLLOW;
        let fd = unsafe {
            libc::openat(
                root_file.as_raw_fd(),
                name.as_ptr(),
                flags,
                SESSION_FILE_MODE,
            )
        };
        if fd >= 0 {
            let file = unsafe { fs::File::from_raw_fd(fd) };
            validate_file_metadata(&file.metadata()?)?;
            return Ok((file, true));
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::AlreadyExists {
            return Err(error.into());
        }
        let flags = libc::O_WRONLY | libc::O_APPEND | libc::O_CLOEXEC | libc::O_NOFOLLOW;
        let fd = unsafe { libc::openat(root_file.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return Err(io::Error::last_os_error().into());
        }
        let file = unsafe { fs::File::from_raw_fd(fd) };
        validate_file_metadata(&file.metadata()?)?;
        Ok((file, false))
    }
    #[cfg(not(unix))]
    {
        let path = root.join(name);
        let existed = path.try_exists()?;
        Ok((open_relative(root, name, true, true)?, !existed))
    }
}

pub(crate) fn open_primary(root: &Path, id: &str) -> anyhow::Result<(fs::File, bool)> {
    let id = validate_session_id(id.to_string())?;
    open_relative_new_or_existing(root, &format!("{id}.jsonl"))
}

pub(crate) fn open_existing_primary(root: &Path, id: &str) -> anyhow::Result<Option<fs::File>> {
    let id = validate_session_id(id.to_string())?;
    open_existing_named(root, &format!("{id}.jsonl"))
}

pub(crate) fn open_existing_named(root: &Path, name: &str) -> anyhow::Result<Option<fs::File>> {
    if Path::new(name).file_name().and_then(|value| value.to_str()) != Some(name) {
        anyhow::bail!("session store object has unexpected name");
    }
    match open_relative(root, name, false, false) {
        Ok(file) => Ok(Some(file)),
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn validate_path_file(
    root: &Path,
    id: &str,
    path: &Path,
) -> anyhow::Result<fs::Metadata> {
    let expected = primary_path(root, id)?;
    if path != expected {
        anyhow::bail!("session store object has unexpected path");
    }
    open_existing_primary(root, id)?
        .map(|file| file.metadata())
        .transpose()?
        .ok_or_else(|| anyhow::anyhow!("session store object is missing"))
}

fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    }
    let _ = (path, mode);
    Ok(())
}

#[cfg(test)]
pub(crate) fn secure_test_session_root(root: &Path) {
    fs::create_dir_all(root).unwrap();
    set_mode(root, SESSION_ROOT_MODE).unwrap();
    for entry in fs::read_dir(root).unwrap().flatten() {
        if entry
            .file_type()
            .map(|kind| kind.is_file())
            .unwrap_or(false)
        {
            set_mode(&entry.path(), SESSION_FILE_MODE).unwrap();
        }
    }
}

pub(crate) fn remove_primary(root: &Path, id: &str) -> io::Result<()> {
    let id = validate_session_id(id.to_string())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let name = format!("{id}.jsonl");
    #[cfg(unix)]
    {
        use std::os::fd::{AsRawFd, FromRawFd};
        let root_file = open_root(root).map_err(|error| io::Error::other(error.to_string()))?;
        let name_c = std::ffi::CString::new(name.clone()).expect("validated session filename");
        let fd = unsafe {
            libc::openat(
                root_file.as_raw_fd(),
                name_c.as_ptr(),
                libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let candidate = unsafe { fs::File::from_raw_fd(fd) };
        validate_file_metadata(&candidate.metadata()?)
            .map_err(|error| io::Error::other(error.to_string()))?;
        let result = unsafe { libc::unlinkat(root_file.as_raw_fd(), name_c.as_ptr(), 0) };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(unix))]
    {
        open_root(root).map_err(|error| io::Error::other(error.to_string()))?;
        fs::remove_file(root.join(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[cfg(unix)]
    #[test]
    fn primary_rejects_hard_links() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("sessions");
        prepare_session_root(&root).unwrap();
        let source = root.join("source");
        fs::write(&source, b"x").unwrap();
        fs::hard_link(&source, root.join("id.jsonl")).unwrap();
        assert!(open_primary(&root, "id").is_err());
        assert!(open_primary(temp.path(), "id").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn sidecar_rejects_hard_links_and_symlinks() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("sessions");
        prepare_session_root(&root).unwrap();
        let source = root.join("source");
        fs::write(&source, b"metadata").unwrap();
        fs::hard_link(&source, root.join("id.metadata.json")).unwrap();
        assert!(open_existing_named(&root, "id.metadata.json").is_err());
        fs::remove_file(root.join("id.metadata.json")).unwrap();
        std::os::unix::fs::symlink(&source, root.join("id.metadata.json")).unwrap();
        assert!(open_existing_named(&root, "id.metadata.json").is_err());
    }

    #[test]
    fn production_remove_uses_validated_relative_primary() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("sessions");
        prepare_session_root(&root).unwrap();
        fs::write(root.join("old.jsonl"), b"session").unwrap();
        set_mode(&root.join("old.jsonl"), SESSION_FILE_MODE).unwrap();
        remove_primary(&root, "old").unwrap();
        assert!(!root.join("old.jsonl").exists());
    }

    #[cfg(unix)]
    #[test]
    fn relative_open_stays_bound_to_original_root_descriptor() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("sessions");
        prepare_session_root(&root).unwrap();
        fs::write(root.join("id.jsonl"), b"original").unwrap();
        let root_file = open_root(&root).unwrap();
        let moved = temp.path().join("moved");
        fs::rename(&root, &moved).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(root.join("id.jsonl"), b"replacement").unwrap();
        use std::io::Read;
        use std::os::fd::{AsRawFd, FromRawFd};
        let name = std::ffi::CString::new("id.jsonl").unwrap();
        let fd = unsafe { libc::openat(root_file.as_raw_fd(), name.as_ptr(), libc::O_RDONLY) };
        assert!(fd >= 0);
        let mut file = unsafe { fs::File::from_raw_fd(fd) };
        let mut contents = String::new();
        file.read_to_string(&mut contents).unwrap();
        assert_eq!(contents, "original");
    }
}
