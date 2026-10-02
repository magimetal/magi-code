use crate::{
    config::{EffectiveConfig, Settings},
    instructions::InstructionFile,
    skills::SkillDiscovery,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Debug, Clone)]
pub(crate) struct LoadedRuntime {
    pub(crate) config: EffectiveConfig,
    pub(crate) settings: Settings,
    pub(crate) cwd: PathBuf,
    pub(crate) instructions: Vec<InstructionFile>,
    pub(crate) discovered_skills: SkillDiscovery,
    pub(crate) skills: SkillDiscovery,
    pub(crate) mcp: Option<Arc<Mutex<crate::mcp::manager::McpManager>>>,
}

impl LoadedRuntime {
    pub(crate) fn load(
        base: &EffectiveConfig,
        history: &str,
        cwd: PathBuf,
        cancellation: &crate::cancellation::AgentCancellation,
    ) -> anyhow::Result<Self> {
        cancellation.check()?;
        let store = crate::workspaces::WorkspaceStore::for_config_root(&base.paths.root);
        let (paths, cwd) = if let Some(context) = store.context_for_history(history)? {
            let cwd = context.cwd.clone();
            (base.paths.clone().with_instance(context), cwd)
        } else {
            (
                crate::config::McPaths::from_root_and_project_dir(
                    base.paths.root.clone(),
                    cwd.clone(),
                ),
                cwd,
            )
        };
        let settings = crate::config::read_settings(&paths)?;
        let config = if paths == base.paths {
            base.clone()
        } else {
            EffectiveConfig::from_loaded_settings(paths, Default::default(), settings.clone())?
        };
        let instructions = crate::instructions::discover_for_runtime(
            &config.paths,
            &cwd,
            &settings.instructions.additional_markdown_paths,
        )?;
        let discovered_skills = crate::skills::discover_for_runtime(
            &config.paths,
            &cwd,
            &settings.skills.additional_paths,
        );
        let skills = crate::skills::filter_enabled_skills(
            &discovered_skills,
            &crate::config::disabled_skill_names_from_settings(&settings),
        );
        let mcp = if settings.mcp_servers.values().any(|server| server.enabled()) {
            Some(Arc::new(Mutex::new(
                crate::mcp::manager::McpManager::from_settings_strict_cancellable(
                    &settings.mcp_servers,
                    Some(&config.paths.root),
                    cancellation,
                )?,
            )))
        } else {
            None
        };
        cancellation.check()?;
        Ok(Self {
            config,
            settings,
            cwd,
            instructions,
            discovered_skills,
            skills,
            mcp,
        })
    }
}
