use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Command,
    sync::{LazyLock, Mutex, PoisonError},
};

// Worktree topology is treated as stable for process lifetime; a new process rediscovers it.
static SCOPE_CACHE: LazyLock<Mutex<HashMap<PathBuf, PathBuf>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn resolve_session_scope_path(cwd: &Path) -> PathBuf {
    resolve_session_scope_path_with_cache(cwd, &SCOPE_CACHE, &mut run_git_command)
}

// The lock is released while `git` runs so a slow repository cannot stall other threads.
fn resolve_session_scope_path_with_cache(
    cwd: &Path,
    cache: &Mutex<HashMap<PathBuf, PathBuf>>,
    run_git: &mut impl FnMut(&Path, &[&str]) -> Option<GitCommandResult>,
) -> PathBuf {
    let lock_cache = || cache.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(path) = lock_cache().get(cwd) {
        return path.clone();
    }

    let path = discover_session_scope_path(cwd, run_git);
    lock_cache()
        .entry(cwd.to_path_buf())
        .or_insert(path)
        .clone()
}

fn discover_session_scope_path(
    cwd: &Path,
    run_git: &mut impl FnMut(&Path, &[&str]) -> Option<GitCommandResult>,
) -> PathBuf {
    if is_inside_git_worktree(cwd, run_git)
        && let Some(path) = primary_worktree_path(cwd, run_git)
    {
        return canonicalize_or_original(path);
    }
    cwd.to_path_buf()
}

fn run_git_command(cwd: &Path, args: &[&str]) -> Option<GitCommandResult> {
    let output = Command::new("git")
        .args(["-C"])
        .arg(cwd)
        .args(args)
        .output()
        .ok()?;
    Some(GitCommandResult {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
    })
}

struct GitCommandResult {
    success: bool,
    stdout: String,
}

fn is_inside_git_worktree(
    cwd: &Path,
    run_git: &mut impl FnMut(&Path, &[&str]) -> Option<GitCommandResult>,
) -> bool {
    let Some(output) = run_git(cwd, &["rev-parse", "--is-inside-work-tree"]) else {
        return false;
    };
    output.success && output.stdout.trim() == "true"
}

fn primary_worktree_path(
    cwd: &Path,
    run_git: &mut impl FnMut(&Path, &[&str]) -> Option<GitCommandResult>,
) -> Option<PathBuf> {
    let output = run_git(cwd, &["worktree", "list", "--porcelain"])?;
    if !output.success {
        return None;
    }
    output
        .stdout
        .lines()
        .find_map(|line| line.strip_prefix("worktree ").map(PathBuf::from))
}

fn canonicalize_or_original(path: PathBuf) -> PathBuf {
    path.canonicalize().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, sync::mpsc, thread, time::Duration};
    use tempfile::TempDir;

    fn result(success: bool, stdout: &str) -> GitCommandResult {
        GitCommandResult {
            success,
            stdout: stdout.to_owned(),
        }
    }

    #[test]
    fn non_git_directory_returns_literal_cwd() {
        let temp = TempDir::new().unwrap();
        let cwd = temp.path().join("plain");
        std::fs::create_dir(&cwd).unwrap();
        let cache = Mutex::new(HashMap::new());
        let mut run_git = |_: &Path, _: &[&str]| None;

        assert_eq!(
            resolve_session_scope_path_with_cache(&cwd, &cache, &mut run_git),
            cwd
        );
    }

    #[test]
    fn git_command_failure_returns_cwd() {
        let temp = TempDir::new().unwrap();
        let cwd = temp.path().join("missing");
        let cache = Mutex::new(HashMap::new());
        let mut run_git = |_: &Path, _: &[&str]| Some(result(false, ""));

        assert_eq!(
            resolve_session_scope_path_with_cache(&cwd, &cache, &mut run_git),
            cwd
        );
    }

    #[test]
    fn primary_worktree_is_canonicalized() {
        let temp = TempDir::new().unwrap();
        let cwd = temp.path().join("linked");
        let primary = temp.path().join("repo");
        std::fs::create_dir(&cwd).unwrap();
        std::fs::create_dir(&primary).unwrap();
        let cache = Mutex::new(HashMap::new());
        let mut run_git = |_: &Path, args: &[&str]| {
            Some(if args[0] == "rev-parse" {
                result(true, "true\n")
            } else {
                result(true, &format!("worktree {}\n", primary.display()))
            })
        };

        assert_eq!(
            resolve_session_scope_path_with_cache(&cwd, &cache, &mut run_git),
            primary.canonicalize().unwrap()
        );
    }

    #[test]
    fn linked_worktree_fixture_preserves_primary_path() {
        let temp = TempDir::new().unwrap();
        let cwd = temp.path().join("linked");
        let primary = temp.path().join("repo");
        std::fs::create_dir(&cwd).unwrap();
        let cache = Mutex::new(HashMap::new());
        let mut run_git = |_: &Path, args: &[&str]| {
            Some(if args[0] == "rev-parse" {
                result(true, "true\n")
            } else {
                result(
                    true,
                    &format!(
                        "worktree {}\nworktree {}\n",
                        primary.display(),
                        cwd.display()
                    ),
                )
            })
        };

        assert_eq!(
            resolve_session_scope_path_with_cache(&cwd, &cache, &mut run_git),
            primary
        );
    }

    #[test]
    fn missing_primary_path_uses_literal_path() {
        let temp = TempDir::new().unwrap();
        let cwd = temp.path().join("linked");
        let primary = temp.path().join("missing-primary");
        let cache = Mutex::new(HashMap::new());
        let mut run_git = |_: &Path, args: &[&str]| {
            Some(if args[0] == "rev-parse" {
                result(true, "true")
            } else {
                result(true, &format!("worktree {}\n", primary.display()))
            })
        };

        assert_eq!(
            resolve_session_scope_path_with_cache(&cwd, &cache, &mut run_git),
            primary
        );
    }

    #[test]
    fn repeated_resolution_uses_cached_result() {
        let temp = TempDir::new().unwrap();
        let cwd = temp.path().join("repo");
        let primary = temp.path().join("primary");
        let calls = Cell::new(0);
        let cache = Mutex::new(HashMap::new());
        let mut run_git = |_: &Path, args: &[&str]| {
            calls.set(calls.get() + 1);
            Some(if args[0] == "rev-parse" {
                result(true, "true")
            } else {
                result(true, &format!("worktree {}\n", primary.display()))
            })
        };

        let first = resolve_session_scope_path_with_cache(&cwd, &cache, &mut run_git);
        let second = resolve_session_scope_path_with_cache(&cwd, &cache, &mut run_git);

        assert_eq!(first, second);
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn slow_git_in_one_directory_does_not_block_another_directory() {
        let cache = Mutex::new(HashMap::new());
        let slow_cwd = PathBuf::from("/slow-repo");
        let fast_cwd = PathBuf::from("/fast-repo");
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();

        thread::scope(|scope| {
            let (cache, slow_cwd, fast_cwd) = (&cache, &slow_cwd, &fast_cwd);
            let slow = scope.spawn(move || {
                let mut run_git = |_: &Path, _: &[&str]| {
                    started_tx.send(()).unwrap();
                    let _ = release_rx.recv_timeout(Duration::from_secs(5));
                    None
                };
                resolve_session_scope_path_with_cache(slow_cwd, cache, &mut run_git)
            });
            started_rx.recv().unwrap();

            let (fast_done_tx, fast_done_rx) = mpsc::channel();
            scope.spawn(move || {
                let mut run_git = |_: &Path, _: &[&str]| None;
                let path = resolve_session_scope_path_with_cache(fast_cwd, cache, &mut run_git);
                fast_done_tx.send(path).unwrap();
            });
            let fast_path = fast_done_rx.recv_timeout(Duration::from_secs(2));
            release_tx.send(()).unwrap();

            assert_eq!(fast_path.ok().as_ref(), Some(fast_cwd));
            assert_eq!(&slow.join().unwrap(), slow_cwd);
        });
    }
}
