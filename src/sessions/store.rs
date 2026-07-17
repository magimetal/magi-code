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
    let root_file = open_root(root)?;
    #[cfg(unix)]
    {
        use std::os::fd::{AsRawFd, FromRawFd};
        let mut flags = if write {
            libc::O_WRONLY | libc::O_APPEND
        } else {
            libc::O_RDONLY
        };
        flags |= libc::O_CLOEXEC | libc::O_NOFOLLOW;
        if create {
            flags |= libc::O_CREAT;
        }
        let mode = SESSION_FILE_MODE as libc::mode_t;
        let name = std::ffi::CString::new(name)
            .map_err(|_| anyhow::anyhow!("invalid session filename"))?;
        let fd = unsafe {
            libc::openat(
                root_file.as_raw_fd(),
                name.as_ptr(),
                flags,
                mode as libc::c_uint,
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

pub(crate) fn open_primary(root: &Path, id: &str) -> anyhow::Result<(fs::File, bool)> {
    let id = validate_session_id(id.to_string())?;
    let name = format!("{id}.jsonl");
    let existed = validate_existing_file(&root.join(&name))?.is_some();
    let file = open_relative(root, &name, true, true)?;
    Ok((file, !existed))
}

pub(crate) fn open_existing_primary(root: &Path, id: &str) -> anyhow::Result<Option<fs::File>> {
    let id = validate_session_id(id.to_string())?;
    let name = format!("{id}.jsonl");
    if validate_existing_file(&root.join(&name))?.is_none() {
        return Ok(None);
    }
    Ok(Some(open_relative(root, &name, false, false)?))
}

pub(crate) fn open_existing_named(root: &Path, name: &str) -> anyhow::Result<Option<fs::File>> {
    if validate_existing_file(&root.join(name))?.is_none() {
        return Ok(None);
    }
    Ok(Some(open_relative(root, name, false, false)?))
}

pub(crate) fn validate_path_file(
    root: &Path,
    id: &str,
    path: &Path,
) -> anyhow::Result<fs::Metadata> {
    validate_session_root(root)?;
    let expected = primary_path(root, id)?;
    if path != expected {
        anyhow::bail!("session store object has unexpected path");
    }
    validate_existing_file(path)?.ok_or_else(|| anyhow::anyhow!("session store object is missing"))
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
    let name = std::ffi::CString::new(format!("{id}.jsonl"))
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    #[cfg(unix)]
    let root_file = open_root(root).map_err(|error| io::Error::other(error.to_string()))?;
    #[cfg(not(unix))]
    let _ = open_root(root).map_err(|error| io::Error::other(error.to_string()))?;
    #[cfg(not(unix))]
    {
        fs::remove_file(root.join(name.to_string_lossy().as_ref()))
    }
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        if validate_existing_file(&root.join(name.to_string_lossy().as_ref()))
            .map_err(|error| io::Error::other(error.to_string()))?
            .is_none()
        {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        let result = unsafe { libc::unlinkat(root_file.as_raw_fd(), name.as_ptr(), 0) };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}
