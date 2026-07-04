use std::{
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) fn resolve_session_scope_path(cwd: &Path) -> PathBuf {
    if is_inside_git_worktree(cwd)
        && let Some(path) = primary_worktree_path(cwd)
    {
        return canonicalize_or_original(path);
    }
    cwd.to_path_buf()
}

fn is_inside_git_worktree(cwd: &Path) -> bool {
    let output = Command::new("git")
        .args(["-C"])
        .arg(cwd)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output();
    let Ok(output) = output else {
        return false;
    };
    output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "true"
}

fn primary_worktree_path(cwd: &Path) -> Option<PathBuf> {
    let output = Command::new("git")
        .args(["-C"])
        .arg(cwd)
        .args(["worktree", "list", "--porcelain"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("worktree ").map(PathBuf::from))
}

fn canonicalize_or_original(path: PathBuf) -> PathBuf {
    path.canonicalize().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn non_git_directory_returns_literal_cwd() {
        let temp = TempDir::new().unwrap();
        let cwd = temp.path().join("plain");
        std::fs::create_dir(&cwd).unwrap();

        assert_eq!(resolve_session_scope_path(&cwd), cwd);
    }

    #[test]
    fn git_command_failure_returns_cwd() {
        let temp = TempDir::new().unwrap();
        let cwd = temp.path().join("missing");

        assert_eq!(resolve_session_scope_path(&cwd), cwd);
    }

    #[test]
    fn git_worktrees_resolve_to_primary_worktree() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let temp = TempDir::new().unwrap();
        let repo = temp.path().join("repo");
        let linked = temp.path().join("linked");
        std::fs::create_dir(&repo).unwrap();
        let init = Command::new("git").arg("init").arg(&repo).output().unwrap();
        if !init.status.success() {
            return;
        }
        assert!(
            Command::new("git")
                .args(["-C"])
                .arg(&repo)
                .args(["config", "user.email", "test@example.invalid"])
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("git")
                .args(["-C"])
                .arg(&repo)
                .args(["config", "user.name", "Test User"])
                .status()
                .unwrap()
                .success()
        );
        std::fs::write(repo.join("file.txt"), "hello").unwrap();
        assert!(
            Command::new("git")
                .args(["-C"])
                .arg(&repo)
                .args(["add", "."])
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("git")
                .args(["-C"])
                .arg(&repo)
                .args(["commit", "-m", "init"])
                .status()
                .unwrap()
                .success()
        );
        let worktree = Command::new("git")
            .args(["-C"])
            .arg(&repo)
            .args(["worktree", "add", "-b", "linked-branch"])
            .arg(&linked)
            .output()
            .unwrap();
        if !worktree.status.success() {
            return;
        }

        let primary = repo.canonicalize().unwrap();
        assert_eq!(resolve_session_scope_path(&repo), primary);
        assert_eq!(resolve_session_scope_path(&linked), primary);
    }
}
