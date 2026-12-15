//! Launch-only tool enables from --enable-tool. Never persisted.

use std::collections::{BTreeSet, HashSet};

const CODE_MODE_PREFIX: &str = "codemode.";

/// Tools enabled for this launch by --enable-tool. Never persisted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LaunchToolEnables {
    /// Canonical names removed from the effective direct disabled set.
    pub(crate) direct: BTreeSet<String>,
    /// Canonical names removed from the effective Code Mode disabled set.
    pub(crate) code_mode: BTreeSet<String>,
}

impl LaunchToolEnables {
    pub(crate) fn parse(values: &[String]) -> anyhow::Result<Self> {
        let mut enables = Self::default();
        for value in values {
            let trimmed = value.trim();
            let (name, target) = match trimmed.strip_prefix(CODE_MODE_PREFIX) {
                Some(name) => (name.trim(), &mut enables.code_mode),
                None => (trimmed, &mut enables.direct),
            };
            let canonical = canonical_launch_tool_name(name).map_err(|reason| {
                anyhow::anyhow!(
                    "invalid --enable-tool value {value:?}: {reason}; valid built-in tools: {}; use codemode.<tool> for Code Mode or mcp__<server>__<tool> for MCP tools",
                    super::MVP_TOOL_CAPABILITIES
                        .iter()
                        .map(|tool| tool.canonical_name())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })?;
            target.insert(canonical);
        }
        Ok(enables)
    }

    pub(crate) fn apply_direct(&self, disabled: &mut HashSet<String>) {
        disabled.retain(|name| !names_enabled_tool(&self.direct, name));
    }

    pub(crate) fn apply_code_mode(&self, disabled: &mut Vec<String>) {
        disabled.retain(|name| !names_enabled_tool(&self.code_mode, name));
    }

    /// Names this override actually turns on under effective settings and launch capability ceilings.
    pub(crate) fn effective(&self, settings: &crate::config::Settings) -> Self {
        let code_mode = &settings.tools.code_mode;
        let turned_on = |enabled: &BTreeSet<String>,
                         disabled: &[String],
                         hidden_by_code_mode_only: bool|
         -> BTreeSet<String> {
            let disabled: BTreeSet<String> = disabled
                .iter()
                .filter_map(|name| super::names::canonical_disabled_key(name.trim()).ok())
                .collect();
            enabled
                .iter()
                .filter(|name| {
                    disabled.contains(*name)
                        || (hidden_by_code_mode_only
                            && !matches!(name.as_str(), "magi_control" | "session_history"))
                })
                .filter(|name| {
                    name.as_str() != super::contract::tool_name::SUBAGENTS
                        || !crate::config::subagents_disabled()
                })
                .cloned()
                .collect()
        };
        Self {
            // Code-mode Only hides direct tools; a direct enable shows the tool again.
            direct: turned_on(
                &self.direct,
                &settings.tools.disabled,
                code_mode.enabled && code_mode.code_mode_only,
            ),
            code_mode: if code_mode.enabled {
                turned_on(&self.code_mode, &code_mode.disabled, false)
            } else {
                BTreeSet::new()
            },
        }
    }

    /// Canonical --enable-tool values that recreate this override in a restarted process.
    pub(crate) fn restart_values(&self) -> impl Iterator<Item = String> + '_ {
        self.direct.iter().cloned().chain(
            self.code_mode
                .iter()
                .map(|name| format!("{CODE_MODE_PREFIX}{name}")),
        )
    }
}

fn canonical_launch_tool_name(name: &str) -> Result<String, &'static str> {
    if name.is_empty() {
        return Err("tool name is empty");
    }
    if name.starts_with(super::client::PREFIX) {
        return Err("client tools belong to the local-agent protocol");
    }
    super::names::canonical_disabled_key(name).map_err(|_| "unknown tool name")
}

fn names_enabled_tool(enabled: &BTreeSet<String>, disabled_name: &str) -> bool {
    super::names::canonical_disabled_key(disabled_name.trim())
        .is_ok_and(|key| enabled.contains(&key))
}
