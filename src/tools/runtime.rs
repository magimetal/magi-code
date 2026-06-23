use crate::{
    output::ToolDispatchContext,
    skills::SkillDiscovery,
    tools::{ToolResult, browser, fff},
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Clone)]
pub struct ToolRuntime {
    pub(super) cwd: PathBuf,
    pub(super) cwd_canonical: PathBuf,
    pub(super) read_absolute_paths: bool,
    pub(super) view_image_absolute_paths: bool,
    pub(super) view_image_max_image_bytes: u64,
    pub(super) view_image_vision_model: Option<crate::config::ViewImageVisionModelSettings>,
    pub(super) view_image_custom_providers: BTreeMap<String, crate::config::CustomProviderConfig>,
    pub(super) view_image_paths: Option<crate::config::McPaths>,
    pub(super) edit_absolute_paths: bool,
    pub(super) write_absolute_paths: bool,
    pub(super) ffgrep_absolute_paths: bool,
    pub(super) fffind_absolute_paths: bool,
    pub(super) bash_absolute_paths: bool,
    pub(super) bash_shell_expansion: bool,
    pub(super) parallel_subagents_absolute_paths: bool,
    pub(super) parallel_subagents_max_depth: usize,
    pub(super) output_compression: crate::config::ToolOutputCompressionSettings,
    pub(super) subagent_depth: usize,
    pub(super) mutation_locks: Arc<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>>,
    pub(super) path_search: Arc<fff::FffSearchService>,
    pub(super) skills: Arc<BTreeMap<String, crate::skills::Skill>>,
    pub(super) parallel_subagents:
        Option<Arc<dyn Fn(Value, ToolDispatchContext) -> ToolResult + Send + Sync>>,
    pub(super) browser_state: Arc<Mutex<browser::BrowserRuntimeState>>,
    pub(super) browser_operation_lock: Arc<Mutex<()>>,
    pub(super) mcp: Option<Arc<Mutex<crate::mcp::manager::McpManager>>>,
}

impl std::fmt::Debug for ToolRuntime {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ToolRuntime")
            .field("cwd", &self.cwd)
            .field("cwd_canonical", &self.cwd_canonical)
            .field("read_absolute_paths", &self.read_absolute_paths)
            .field("view_image_absolute_paths", &self.view_image_absolute_paths)
            .field(
                "view_image_max_image_bytes",
                &self.view_image_max_image_bytes,
            )
            .field(
                "view_image_vision_model",
                &self
                    .view_image_vision_model
                    .as_ref()
                    .map(|_| "<configured>"),
            )
            .field(
                "view_image_custom_providers",
                &self.view_image_custom_providers.keys().collect::<Vec<_>>(),
            )
            .field("view_image_has_paths", &self.view_image_paths.is_some())
            .field("edit_absolute_paths", &self.edit_absolute_paths)
            .field("write_absolute_paths", &self.write_absolute_paths)
            .field("ffgrep_absolute_paths", &self.ffgrep_absolute_paths)
            .field("fffind_absolute_paths", &self.fffind_absolute_paths)
            .field("bash_absolute_paths", &self.bash_absolute_paths)
            .field("bash_shell_expansion", &self.bash_shell_expansion)
            .field(
                "parallel_subagents_absolute_paths",
                &self.parallel_subagents_absolute_paths,
            )
            .field(
                "parallel_subagents_max_depth",
                &self.parallel_subagents_max_depth,
            )
            .field("output_compression", &self.output_compression)
            .field("subagent_depth", &self.subagent_depth)
            .field("path_index_count", &self.path_search.index_count())
            .field("skills_count", &self.skills.len())
            .field("has_parallel_subagents", &self.parallel_subagents.is_some())
            .field("has_mcp", &self.mcp.is_some())
            .field("browser_state", &self.browser_state)
            .finish_non_exhaustive()
    }
}

impl ToolRuntime {
    // Retained for crate-internal tests and profiling harness callers that construct the default,
    // cwd-scoped built-in tool runtime directly; production paths use
    // `new_with_settings` so settings-root guards stay explicit.
    #[cfg(test)]
    pub fn new(cwd: impl Into<PathBuf>) -> anyhow::Result<Self> {
        Self::new_with_settings(cwd, crate::config::ToolSettings::default())
    }

    pub fn new_with_settings(
        cwd: impl Into<PathBuf>,
        settings: crate::config::ToolSettings,
    ) -> anyhow::Result<Self> {
        let cwd = cwd.into();
        let cwd_canonical = cwd.canonicalize()?;
        Ok(Self {
            cwd: cwd_canonical.clone(),
            cwd_canonical,
            read_absolute_paths: settings.read.absolute_paths,
            view_image_absolute_paths: settings.view_image.absolute_paths,
            view_image_max_image_bytes: settings.view_image.max_image_bytes,
            view_image_vision_model: settings.view_image.vision_model.clone(),
            view_image_custom_providers: BTreeMap::new(),
            view_image_paths: None,
            edit_absolute_paths: settings.edit.absolute_paths,
            write_absolute_paths: settings.write.absolute_paths,
            ffgrep_absolute_paths: settings.ffgrep.absolute_paths,
            fffind_absolute_paths: settings.fffind.absolute_paths,
            bash_absolute_paths: settings.bash.absolute_paths,
            bash_shell_expansion: settings.bash.shell_expansion,
            parallel_subagents_absolute_paths: settings.parallel_subagents.absolute_paths,
            parallel_subagents_max_depth: crate::config::clamp_parallel_subagent_max_depth(
                settings.parallel_subagents.max_depth,
            ),
            output_compression: settings.output_compression,
            subagent_depth: 0,
            mutation_locks: Arc::new(Mutex::new(HashMap::new())),
            path_search: Arc::new(fff::FffSearchService),
            skills: Arc::new(BTreeMap::new()),
            parallel_subagents: None,
            browser_state: Arc::new(Mutex::new(browser::BrowserRuntimeState::new())),
            browser_operation_lock: Arc::new(Mutex::new(())),
            mcp: None,
        })
    }

    pub fn new_with_full_settings(
        cwd: impl Into<PathBuf>,
        paths: crate::config::McPaths,
        settings: crate::config::Settings,
    ) -> anyhow::Result<Self> {
        let mcp_servers = settings.mcp_servers.clone();
        let custom_providers = settings.custom_providers.clone();
        let mut runtime = Self::new_with_settings(cwd, settings.tools)?;
        if !mcp_servers.is_empty() {
            runtime.mcp = Some(Arc::new(Mutex::new(
                crate::mcp::manager::McpManager::from_settings_with_paths(
                    &mcp_servers,
                    Some(&paths.root),
                ),
            )));
        }
        runtime.view_image_custom_providers = custom_providers;
        runtime.view_image_paths = Some(paths);
        Ok(runtime)
    }

    pub fn with_skills(mut self, skills: &SkillDiscovery) -> Self {
        self.skills = Arc::new(
            skills
                .skills
                .iter()
                .map(|(name, skill)| (name.clone(), skill.metadata_only()))
                .collect(),
        );
        self
    }

    pub fn with_parallel_subagents(
        mut self,
        runner: impl Fn(Value, ToolDispatchContext) -> ToolResult + Send + Sync + 'static,
    ) -> Self {
        self.parallel_subagents = Some(Arc::new(runner));
        self
    }

    pub fn clone_for_cwd_with_subagent_depth(
        &self,
        cwd: &Path,
        depth: usize,
    ) -> anyhow::Result<Self> {
        let cwd_canonical = cwd.canonicalize()?;
        Ok(Self {
            cwd: cwd_canonical.clone(),
            cwd_canonical,
            read_absolute_paths: self.read_absolute_paths,
            view_image_absolute_paths: self.view_image_absolute_paths,
            view_image_max_image_bytes: self.view_image_max_image_bytes,
            view_image_vision_model: self.view_image_vision_model.clone(),
            view_image_custom_providers: self.view_image_custom_providers.clone(),
            view_image_paths: self.view_image_paths.clone(),
            edit_absolute_paths: self.edit_absolute_paths,
            write_absolute_paths: self.write_absolute_paths,
            ffgrep_absolute_paths: self.ffgrep_absolute_paths,
            fffind_absolute_paths: self.fffind_absolute_paths,
            bash_absolute_paths: self.bash_absolute_paths,
            bash_shell_expansion: self.bash_shell_expansion,
            parallel_subagents_absolute_paths: self.parallel_subagents_absolute_paths,
            parallel_subagents_max_depth: self.parallel_subagents_max_depth,
            output_compression: self.output_compression.clone(),
            subagent_depth: depth,
            mutation_locks: Arc::clone(&self.mutation_locks),
            path_search: Arc::clone(&self.path_search),
            skills: Arc::clone(&self.skills),
            parallel_subagents: None,
            browser_state: Arc::clone(&self.browser_state),
            browser_operation_lock: Arc::clone(&self.browser_operation_lock),
            mcp: self.mcp.clone(),
        })
    }

    pub(crate) fn parallel_subagents_absolute_paths(&self) -> bool {
        self.parallel_subagents_absolute_paths
    }

    pub(crate) fn parallel_subagents_max_depth(&self) -> usize {
        self.parallel_subagents_max_depth
    }

    pub(crate) fn parallel_subagents_schema_enabled(&self) -> bool {
        self.subagent_depth < self.parallel_subagents_max_depth
    }

    pub(crate) fn output_compression_settings(
        &self,
    ) -> &crate::config::ToolOutputCompressionSettings {
        &self.output_compression
    }

    pub(crate) fn dynamic_provider_tool_definitions(&self) -> Vec<Value> {
        self.mcp
            .as_ref()
            .and_then(|manager| {
                manager
                    .lock()
                    .ok()
                    .map(|manager| manager.provider_tool_definitions())
            })
            .unwrap_or_default()
    }
}
