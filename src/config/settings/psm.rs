use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Opt-in, passive session maintenance. It does not change conversation context.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(default)]
pub struct ProgressiveSessionMaintenanceSettings {
    pub enabled: bool,
    #[schemars(range(min = 1, max = 1000))]
    pub event_threshold: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<crate::thinking::ThinkingLevel>,
}

impl Default for ProgressiveSessionMaintenanceSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            event_threshold: 20,
            provider: None,
            model: None,
            reasoning: None,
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
        anyhow::ensure!(
            self.provider.is_some() == self.model.is_some(),
            "sessions.psm.provider and sessions.psm.model must both be set or both omitted"
        );
        for (field, value) in [("provider", &self.provider), ("model", &self.model)] {
            if let Some(value) = value {
                super::tools::validate_model_identifier(&format!("sessions.psm.{field}"), value)?;
            }
        }
        Ok(())
    }
}
