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

#[cfg(unix)]
fn create_quarantine(
    root_file: &std::fs::File,
    name: &str,
) -> io::Result<(String, std::os::fd::RawFd)> {
    use std::os::fd::AsRawFd;

    for _ in 0..16 {
        let quarantine_name = format!(
            ".{name}.prune-{}",
            NEXT_QUARANTINE.fetch_add(1, Ordering::Relaxed)
        );
        let quarantine_c =
            std::ffi::CString::new(quarantine_name.as_str()).expect("generated quarantine name");
        let mkdir_result = unsafe {
            libc::mkdirat(
                root_file.as_raw_fd(),
                quarantine_c.as_ptr(),
                SESSION_ROOT_MODE as libc::mode_t,
            )
        };
        if mkdir_result == 0 {
            let quarantine_fd = unsafe {
                libc::openat(
                    root_file.as_raw_fd(),
                    quarantine_c.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
                )
            };
            if quarantine_fd >= 0 {
                return Ok((quarantine_name, quarantine_fd));
            }
            let error = io::Error::last_os_error();
            unsafe {
                libc::unlinkat(
                    root_file.as_raw_fd(),
                    quarantine_c.as_ptr(),
                    libc::AT_REMOVEDIR,
                );
            }
            return Err(error);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::AlreadyExists {
            return Err(error);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "unable to allocate session removal quarantine",
    ))
}

#[cfg(unix)]
fn stat_relative(
    directory_fd: &std::os::fd::RawFd,
    name: &std::ffi::CStr,
) -> io::Result<(u64, u64, bool)> {
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    let result = unsafe {
        libc::fstatat(
            *directory_fd,
            name.as_ptr(),
            stat.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    let stat = unsafe { stat.assume_init() };
    Ok((
        stat.st_dev as u64,
        stat.st_ino,
        stat.st_mode & libc::S_IFMT == libc::S_IFDIR,
    ))
}

#[cfg(target_os = "linux")]
fn rename_noreplace(
    source_dir: std::os::fd::RawFd,
    source: &std::ffi::CStr,
    target_dir: std::os::fd::RawFd,
    target: &std::ffi::CStr,
) -> io::Result<()> {
    let result = unsafe {
        libc::renameat2(
            source_dir,
            source.as_ptr(),
            target_dir,
            target.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(target_os = "macos")]
fn rename_noreplace(
    source_dir: std::os::fd::RawFd,
    source: &std::ffi::CStr,
    target_dir: std::os::fd::RawFd,
    target: &std::ffi::CStr,
) -> io::Result<()> {
    let result = unsafe {
        libc::renameatx_np(
            source_dir,
            source.as_ptr(),
            target_dir,
            target.as_ptr(),
            libc::RENAME_EXCL,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub(crate) fn remove_primary(root: &Path, id: &str) -> io::Result<()> {
    let id = validate_session_id(id.to_string())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let name = format!("{id}.jsonl");
    #[cfg(unix)]
    {
        use std::os::fd::{AsRawFd, FromRawFd};
        use std::os::unix::fs::MetadataExt;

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
        let candidate_metadata = candidate.metadata()?;
        validate_file_metadata(&candidate_metadata)
            .map_err(|error| io::Error::other(error.to_string()))?;

        #[cfg(test)]
        replace_primary_after_validation(root, &name)?;

        // POSIX has no conditional unlink-by-identity. Move pathname into a private,
        // newly-created directory, then inspect moved object. On mismatch, rename it
        // back with no-overwrite semantics; this preserves every entry type.
        let (quarantine_name, quarantine_fd) = create_quarantine(&root_file, &name)?;
        let quarantine_c =
            std::ffi::CString::new(quarantine_name.as_str()).expect("generated quarantine name");
        let entry_c = std::ffi::CString::new("entry").unwrap();
        let moved = unsafe {
            libc::renameat(
                root_file.as_raw_fd(),
                name_c.as_ptr(),
                quarantine_fd,
                entry_c.as_ptr(),
            )
        };
        if moved != 0 {
            let error = io::Error::last_os_error();
            unsafe {
                libc::close(quarantine_fd);
                libc::unlinkat(
                    root_file.as_raw_fd(),
                    quarantine_c.as_ptr(),
                    libc::AT_REMOVEDIR,
                );
            }
            return Err(error);
        }

        let (moved_dev, moved_ino, moved_is_dir) = match stat_relative(&quarantine_fd, &entry_c) {
            Ok(stat) => stat,
            Err(error) => {
                let restored =
                    rename_noreplace(quarantine_fd, &entry_c, root_file.as_raw_fd(), &name_c);
                unsafe { libc::close(quarantine_fd) };
                if restored.is_ok() {
                    unsafe {
                        libc::unlinkat(
                            root_file.as_raw_fd(),
                            quarantine_c.as_ptr(),
                            libc::AT_REMOVEDIR,
                        );
                    }
                    return Err(error);
                }
                return Err(io::Error::other(
                    "session store removal could not inspect or restore moved object",
                ));
            }
        };
        let same_object =
            candidate_metadata.dev() == moved_dev && candidate_metadata.ino() == moved_ino;

        if same_object {
            let result = unsafe {
                libc::unlinkat(
                    quarantine_fd,
                    entry_c.as_ptr(),
                    if moved_is_dir { libc::AT_REMOVEDIR } else { 0 },
                )
            };
            if result != 0 {
                let error = io::Error::last_os_error();
                unsafe { libc::close(quarantine_fd) };
                return Err(error);
            }
            unsafe { libc::close(quarantine_fd) };
            let result = unsafe {
                libc::unlinkat(
                    root_file.as_raw_fd(),
                    quarantine_c.as_ptr(),
                    libc::AT_REMOVEDIR,
                )
            };
            return if result == 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            };
        }

        let restored = rename_noreplace(quarantine_fd, &entry_c, root_file.as_raw_fd(), &name_c);
        unsafe { libc::close(quarantine_fd) };
        if let Err(error) = restored {
            if error.kind() == io::ErrorKind::AlreadyExists {
                return Err(io::Error::other(
                    "session store object changed during removal; original path occupied",
                ));
            }
            return Err(error);
        }
        let result = unsafe {
            libc::unlinkat(
                root_file.as_raw_fd(),
                quarantine_c.as_ptr(),
                libc::AT_REMOVEDIR,
            )
        };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
        Err(io::Error::other(
            "session store object changed during removal",
        ))
    }
    #[cfg(not(unix))]
    {
        open_root(root).map_err(|error| io::Error::other(error.to_string()))?;
        fs::remove_file(root.join(name))
    }
}

#[cfg(unix)]
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(unix)]
static NEXT_QUARANTINE: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
#[cfg(unix)]
fn replace_primary_after_validation(root: &Path, name: &str) -> io::Result<()> {
    let replacement = REPLACE_PRIMARY_AFTER_VALIDATION.swap(0, Ordering::Relaxed);
    if replacement == 0 {
        return Ok(());
    }
    let original = root.join(name);
    let saved = root.join(format!("{name}.validated-object"));
    fs::rename(&original, saved)?;
    match replacement {
        1 => {
            fs::write(&original, b"replacement")?;
            set_mode(&original, SESSION_FILE_MODE).map_err(io::Error::from)
        }
        2 => {
            let target = root.join("replacement-target");
            fs::write(&target, b"symlink replacement")?;
            std::os::unix::fs::symlink("replacement-target", original)
        }
        3 => {
            fs::create_dir(&original)?;
            fs::write(original.join("contents"), b"directory replacement")
        }
        _ => unreachable!(),
    }
}

#[cfg(test)]
#[cfg(unix)]
static REPLACE_PRIMARY_AFTER_VALIDATION: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(0);

#[cfg(test)]
#[cfg(unix)]
static TEST_REPLACEMENT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
#[cfg(unix)]
fn arm_primary_replacement() {
    REPLACE_PRIMARY_AFTER_VALIDATION.store(1, Ordering::Relaxed);
}

#[cfg(test)]
#[cfg(unix)]
fn arm_symlink_replacement() {
    REPLACE_PRIMARY_AFTER_VALIDATION.store(2, Ordering::Relaxed);
}

#[cfg(test)]
#[cfg(unix)]
fn arm_directory_replacement() {
    REPLACE_PRIMARY_AFTER_VALIDATION.store(3, Ordering::Relaxed);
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
        #[cfg(unix)]
        let _test_guard = TEST_REPLACEMENT_LOCK.lock().unwrap();
        remove_primary(&root, "old").unwrap();
        assert!(!root.join("old.jsonl").exists());
    }

    #[cfg(unix)]
    #[test]
    fn production_remove_retains_replacement_after_validation_race() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("sessions");
        prepare_session_root(&root).unwrap();
        let path = root.join("raced.jsonl");
        fs::write(&path, b"validated").unwrap();
        set_mode(&path, SESSION_FILE_MODE).unwrap();

        let _test_guard = TEST_REPLACEMENT_LOCK.lock().unwrap();
        arm_primary_replacement();
        let error = remove_primary(&root, "raced").unwrap_err();

        assert!(error.to_string().contains("changed during removal"));
        assert_eq!(fs::read(&path).unwrap(), b"replacement");
        assert_eq!(
            fs::read(root.join("raced.jsonl.validated-object")).unwrap(),
            b"validated"
        );
    }

    #[cfg(unix)]
    #[test]
    fn production_remove_retains_symlink_replacement_after_validation_race() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("sessions");
        prepare_session_root(&root).unwrap();
        let path = root.join("raced-symlink.jsonl");
        fs::write(&path, b"validated").unwrap();
        set_mode(&path, SESSION_FILE_MODE).unwrap();

        let _test_guard = TEST_REPLACEMENT_LOCK.lock().unwrap();
        arm_symlink_replacement();
        let error = remove_primary(&root, "raced-symlink").unwrap_err();

        assert!(error.to_string().contains("changed during removal"));
        assert!(
            fs::symlink_metadata(&path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read(&path).unwrap(), b"symlink replacement");
        assert_eq!(
            fs::read(root.join("raced-symlink.jsonl.validated-object")).unwrap(),
            b"validated"
        );
    }

    #[cfg(unix)]
    #[test]
    fn production_remove_retains_directory_replacement_after_validation_race() {
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("sessions");
        prepare_session_root(&root).unwrap();
        let path = root.join("raced-directory.jsonl");
        fs::write(&path, b"validated").unwrap();
        set_mode(&path, SESSION_FILE_MODE).unwrap();

        let _test_guard = TEST_REPLACEMENT_LOCK.lock().unwrap();
        arm_directory_replacement();
        let error = remove_primary(&root, "raced-directory").unwrap_err();

        assert!(error.to_string().contains("changed during removal"));
        assert!(fs::symlink_metadata(&path).unwrap().file_type().is_dir());
        assert_eq!(
            fs::read(path.join("contents")).unwrap(),
            b"directory replacement"
        );
        assert_eq!(
            fs::read(root.join("raced-directory.jsonl.validated-object")).unwrap(),
            b"validated"
        );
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
