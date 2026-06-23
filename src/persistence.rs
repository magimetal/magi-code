use std::{
    collections::HashMap,
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, Weak},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const LOCK_WAIT_TIMEOUT: Duration = Duration::from_secs(30);
const LOCK_POLL_INTERVAL: Duration = Duration::from_millis(10);
#[cfg(unix)]
const STALE_LOCK_MAX_AGE: Duration = Duration::from_secs(5);

/// Best-effort cross-process file lock using atomic lock-file creation.
///
/// This keeps read-modify-write state updates and JSONL appends single-writer across magi-code
/// processes without adding dependencies. Lock files record the owner PID so a killed Unix process
/// can be detected and recovered before the bounded timeout backstop.
pub(crate) struct CrossProcessFileLock {
    path: PathBuf,
}

impl CrossProcessFileLock {
    pub(crate) fn acquire(target: &Path) -> anyhow::Result<Self> {
        let parent = target.parent().ok_or_else(|| {
            anyhow::anyhow!("lock target path has no parent: {}", target.display())
        })?;
        fs::create_dir_all(parent)?;
        let path = lock_path(target);
        let start = Instant::now();
        loop {
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    writeln!(file, "pid={}", std::process::id())?;
                    file.flush()?;
                    return Ok(Self { path });
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    if recover_stale_lock(&path)? {
                        continue;
                    }
                    if start.elapsed() >= LOCK_WAIT_TIMEOUT {
                        anyhow::bail!(
                            "timed out waiting for file lock {} for {}",
                            path.display(),
                            target.display()
                        );
                    }
                    thread::sleep(LOCK_POLL_INTERVAL);
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
}

#[cfg(unix)]
fn recover_stale_lock(path: &Path) -> anyhow::Result<bool> {
    match read_lock_pid(path) {
        LockPid::Alive => Ok(false),
        LockPid::Dead => remove_lock_file(path),
        LockPid::MissingOrCorrupt => steal_lock_if_old_enough(path),
    }
}

#[cfg(not(unix))]
fn recover_stale_lock(_path: &Path) -> anyhow::Result<bool> {
    Ok(false)
}

#[cfg(unix)]
fn steal_lock_if_old_enough(path: &Path) -> anyhow::Result<bool> {
    if !lock_is_older_than(path, STALE_LOCK_MAX_AGE) {
        return Ok(false);
    }
    remove_lock_file(path)
}

#[cfg(unix)]
fn remove_lock_file(path: &Path) -> anyhow::Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error.into()),
    }
}

#[cfg(unix)]
fn lock_is_older_than(path: &Path, max_age: Duration) -> bool {
    path.metadata()
        .and_then(|metadata| metadata.modified())
        .and_then(|modified| modified.elapsed().map_err(std::io::Error::other))
        .is_ok_and(|age| age >= max_age)
}

#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LockPid {
    Alive,
    Dead,
    MissingOrCorrupt,
}

#[cfg(unix)]
fn read_lock_pid(path: &Path) -> LockPid {
    let Ok(contents) = fs::read_to_string(path) else {
        return LockPid::MissingOrCorrupt;
    };
    let Some(pid) = contents.lines().find_map(parse_lock_pid) else {
        return LockPid::MissingOrCorrupt;
    };
    pid_liveness(pid)
}

#[cfg(unix)]
fn parse_lock_pid(line: &str) -> Option<u32> {
    line.strip_prefix("pid=")?.trim().parse().ok()
}

#[cfg(unix)]
fn pid_liveness(pid: u32) -> LockPid {
    let Ok(pid) = i32::try_from(pid) else {
        return LockPid::MissingOrCorrupt;
    };
    if pid <= 0 {
        return LockPid::MissingOrCorrupt;
    }
    // SAFETY: `kill(pid, 0)` sends no signal; it only asks the OS whether `pid` exists and whether
    // this process may signal it. `pid` is validated positive and converted to platform `c_int`.
    let result = unsafe { kill(pid, 0) };
    if result == 0 {
        return LockPid::Alive;
    }
    match std::io::Error::last_os_error().raw_os_error() {
        Some(ESRCH) => LockPid::Dead,
        Some(EPERM) => LockPid::Alive,
        _ => LockPid::Alive,
    }
}

#[cfg(unix)]
const ESRCH: i32 = 3;
#[cfg(unix)]
const EPERM: i32 = 1;

#[cfg(unix)]
unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

impl Drop for CrossProcessFileLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn lock_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("state");
    path.with_file_name(format!(".{name}.lock"))
}

static IN_PROCESS_FILE_LOCKS: OnceLock<Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>> = OnceLock::new();

pub(crate) fn in_process_file_lock(
    path: &Path,
    registry_label: &'static str,
) -> anyhow::Result<Arc<Mutex<()>>> {
    let key = normalize_lock_path(path);
    let registry = IN_PROCESS_FILE_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut locks = registry
        .lock()
        .map_err(|_| anyhow::anyhow!("{registry_label} lock registry was poisoned"))?;
    if let Some(lock) = locks.get(&key).and_then(Weak::upgrade) {
        return Ok(lock);
    }
    locks.retain(|_, lock| lock.strong_count() > 0);
    let lock = Arc::new(Mutex::new(()));
    locks.insert(key, Arc::downgrade(&lock));
    Ok(lock)
}

fn normalize_lock_path(path: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    if let (Some(parent), Some(file_name)) = (path.parent(), path.file_name())
        && let Ok(parent) = parent.canonicalize()
    {
        return parent.join(file_name);
    }
    path.to_path_buf()
}

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    atomic_write_with_permissions(path, bytes, None)
}

pub(crate) fn atomic_write_with_permissions(
    path: &Path,
    bytes: &[u8],
    #[allow(unused_variables)] unix_mode: Option<u32>,
) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("target path has no parent: {}", path.display()))?;
    fs::create_dir_all(parent)?;
    let temp = temp_path(path);
    let result = (|| -> anyhow::Result<()> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(unix_mode.unwrap_or(0o666));
        }
        let mut file = options.open(&temp)?;
        file.write_all(bytes)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        #[cfg(unix)]
        if let Some(mode) = unix_mode {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temp, fs::Permissions::from_mode(mode))?;
        }
        fs::rename(&temp, path)?;
        sync_parent_dir(parent);
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn temp_path(path: &Path) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pid = std::process::id();
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("atomic");
    path.with_file_name(format!(".{name}.{pid}.{stamp}.tmp"))
}

fn sync_parent_dir(parent: &Path) {
    #[cfg(unix)]
    {
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn parse_lock_pid_accepts_pid_line() {
        assert_eq!(parse_lock_pid("pid=1234"), Some(1234));
        assert_eq!(parse_lock_pid("pid= 1234"), Some(1234));
        assert_eq!(parse_lock_pid("owner=1234"), None);
        assert_eq!(parse_lock_pid("pid=not-a-pid"), None);
    }

    #[cfg(unix)]
    #[test]
    fn read_lock_pid_treats_corrupt_content_as_missing_or_corrupt() {
        let dir = tempfile::tempdir().expect("tempdir");
        let lock = dir.path().join("state.lock");
        fs::write(&lock, "not a lock").expect("write lock");

        assert_eq!(read_lock_pid(&lock), LockPid::MissingOrCorrupt);
    }

    #[cfg(unix)]
    #[test]
    fn recover_stale_lock_removes_dead_pid_lock() {
        let dir = tempfile::tempdir().expect("tempdir");
        let lock = dir.path().join("state.lock");
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg("exit 0")
            .spawn()
            .expect("spawn child");
        let pid = child.id();
        child.wait().expect("wait child");
        fs::write(&lock, format!("pid={pid}\n")).expect("write lock");

        assert!(recover_stale_lock(&lock).expect("recover lock"));
        assert!(!lock.exists());
    }

    #[cfg(unix)]
    #[test]
    fn recover_stale_lock_keeps_live_pid_lock() {
        let dir = tempfile::tempdir().expect("tempdir");
        let lock = dir.path().join("state.lock");
        fs::write(&lock, format!("pid={}\n", std::process::id())).expect("write lock");

        assert!(!recover_stale_lock(&lock).expect("recover lock"));
        assert!(lock.exists());
    }
}
