use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstructionSourceKind {
    User,
    Repository,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstructionFile {
    pub kind: InstructionSourceKind,
    pub path: PathBuf,
    pub content: String,
}

/// Discover instruction files in PRD-defined order:
/// 1. user instructions at `~/.mc/AGENTS.md`
/// 2. project instructions at the explicit repository/current root `AGENTS.md`
///
/// This intentionally does not scan arbitrary ancestors and does not load
/// `CLAUDE.md`. In repositories where a VCS root is unavailable, callers should
/// pass the active cwd as the project root until explicit root detection exists.
pub fn discover_agents(
    user_agents: &Path,
    project_root: &Path,
) -> anyhow::Result<Vec<InstructionFile>> {
    let mut files = Vec::new();
    if user_agents.exists() {
        files.push(InstructionFile {
            kind: InstructionSourceKind::User,
            path: user_agents.to_path_buf(),
            content: fs::read_to_string(user_agents)?,
        });
    }

    let repo_agents = project_root.join("AGENTS.md");
    if repo_agents.exists() {
        files.push(InstructionFile {
            kind: InstructionSourceKind::Repository,
            path: repo_agents.clone(),
            content: fs::read_to_string(repo_agents)?,
        });
    }

    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn agents_discovery_loads_only_user_and_explicit_project_root() {
        let temp = TempDir::new().unwrap();
        let mc = temp.path().join("mc");
        let repo = temp.path().join("repo");
        let nested = repo.join("a/b");
        fs::create_dir_all(&mc).unwrap();
        fs::create_dir_all(&nested).unwrap();
        fs::write(mc.join("AGENTS.md"), "user").unwrap();
        fs::write(repo.join("AGENTS.md"), "repo agents").unwrap();
        fs::write(repo.join("CLAUDE.md"), "repo claude").unwrap();
        fs::write(repo.join("a").join("AGENTS.md"), "nested agents").unwrap();

        let files = discover_agents(&mc.join("AGENTS.md"), &repo).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].kind, InstructionSourceKind::User);
        assert_eq!(files[0].content, "user");
        assert_eq!(files[1].kind, InstructionSourceKind::Repository);
        assert_eq!(files[1].content, "repo agents");
        assert!(!files.iter().any(|file| file.content == "repo claude"));
        assert!(!files.iter().any(|file| file.content == "nested agents"));
    }
}
