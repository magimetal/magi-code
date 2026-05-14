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
