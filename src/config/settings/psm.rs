use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Passive, rule-based session summaries, on by default. They do not change conversation context.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(default)]
pub struct ProgressiveSessionMaintenanceSettings {
    pub enabled: bool,
    #[schemars(range(min = 1, max = 1000))]
    pub event_threshold: usize,
}

impl Default for ProgressiveSessionMaintenanceSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            event_threshold: 20,
        }
    }
}

impl ProgressiveSessionMaintenanceSettings {
    pub(crate) fn is_default(&self) -> bool {
        self == &Self::default()
    }

    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            (1..=1000).contains(&self.event_threshold),
            "sessions.psm.event_threshold must be between 1 and 1000"
        );
        Ok(())
    }
}
