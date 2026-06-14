use std::{env, fs, path::PathBuf};

const MC_HOME_ENV: &str = "MC_HOME";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McPaths {
    pub root: PathBuf,
    pub cache: PathBuf,
    pub state: PathBuf,
    pub sessions: PathBuf,
    pub skills: PathBuf,
    pub prompts: PathBuf,
    pub subagents: PathBuf,
    pub primary_agents: PathBuf,
    pub user_agents: PathBuf,
    pub settings_file: PathBuf,
    pub auth_file: PathBuf,
}

impl McPaths {
    pub fn resolve() -> anyhow::Result<Self> {
        let root = match env::var_os(MC_HOME_ENV) {
            Some(value) => {
                if value.is_empty() {
                    anyhow::bail!("{MC_HOME_ENV} must be an absolute directory path, not empty");
                }
                let root = PathBuf::from(value);
                if !root.is_absolute() {
                    anyhow::bail!(
                        "{MC_HOME_ENV} must be an absolute directory path: {}",
                        root.display()
                    );
                }
                if root.exists() && !root.is_dir() {
                    anyhow::bail!(
                        "{MC_HOME_ENV} must point to a directory, not a file: {}",
                        root.display()
                    );
                }
                root
            }
            None => dirs::home_dir()
                .ok_or_else(|| anyhow::anyhow!("could not resolve home directory for ~/.mc"))?
                .join(".mc"),
        };
        Ok(Self::from_root(root))
    }

    pub fn from_root(root: PathBuf) -> Self {
        Self {
            cache: root.join("cache"),
            state: root.join("state"),
            sessions: root.join("sessions"),
            skills: root.join("skills"),
            prompts: root.join("prompts"),
            subagents: root.join("subagents"),
            primary_agents: root.join("primary-agents"),
            user_agents: root.join("AGENTS.md"),
            settings_file: root.join("settings.json"),
            auth_file: root.join("auth.json"),
            root,
        }
    }

    pub fn ensure_runtime_dirs(&self) -> anyhow::Result<()> {
        fs::create_dir_all(&self.cache)?;
        fs::create_dir_all(&self.state)?;
        fs::create_dir_all(&self.sessions)?;
        Ok(())
    }
}
