use super::ToolRuntime;
use std::{collections::HashSet, path::PathBuf};

impl ToolRuntime {
    // Retained for crate-internal tests and profiling harness callers that construct the default,
    // cwd-scoped built-in tool runtime directly; production paths use the full settings-aware
    // constructor with the shared disabled-tool set.
    pub fn new(cwd: impl Into<PathBuf>) -> anyhow::Result<Self> {
        Self::new_with_settings(cwd, crate::config::ToolSettings::default())
    }

    pub(super) fn settings_disabled_tool_names(
        settings: &crate::config::ToolSettings,
    ) -> HashSet<String> {
        settings
            .disabled
            .iter()
            .map(|name| name.trim())
            .filter(|name| !name.is_empty())
            .map(ToString::to_string)
            .collect()
    }
}
