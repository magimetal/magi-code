use crate::{config::HumanizeProtectionSettings, typesafe::TypeSafeClient};

const CONTENT_INSTRUCTIONS: &str = "Does this proposed write or edit add or change code comments or documentation? Treat doc comments, README text, guides, reference prose, and user-facing explanatory documentation as documentation. Ignore code, configuration values, and string literals that are application data or interface copy.";
const HUMANIZED_INSTRUCTIONS: &str = "Do the proposed comments or documentation follow clear, natural human writing? Answer no when they contain AI slop, inflated claims, needless jargon, vague filler, repetitive structure, stock chatbot language, or awkwardly formal phrasing. Judge only comments and documentation, not code.";

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct HumanizeAssessment {
    pub(crate) content_probability: f64,
    pub(crate) humanized_probability: Option<f64>,
    pub(crate) decision: HumanizeDecision,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HumanizeDecision {
    NoProse,
    Humanized,
    NeedsHumanizing,
}

impl HumanizeAssessment {
    pub(crate) fn metadata(self) -> serde_json::Value {
        let decision = match self.decision {
            HumanizeDecision::NoProse => "no comments or documentation",
            HumanizeDecision::Humanized => "allowed",
            HumanizeDecision::NeedsHumanizing => "denied; needs humanizing",
        };
        serde_json::json!({
            "content_probability": self.content_probability,
            "humanized_probability": self.humanized_probability,
            "decision": decision,
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct HumanizeProtection {
    client: TypeSafeClient,
    settings: HumanizeProtectionSettings,
}

impl HumanizeProtection {
    pub(crate) fn from_settings(settings: HumanizeProtectionSettings) -> anyhow::Result<Self> {
        Ok(Self {
            client: TypeSafeClient::from_environment()?,
            settings,
        })
    }

    pub(crate) fn failure_policy(&self) -> crate::config::HumanizeProtectionFailurePolicy {
        self.settings.failure_policy
    }

    pub(crate) fn assess(&self, proposed_change: &str) -> anyhow::Result<HumanizeAssessment> {
        let content_probability = self.client.noul(proposed_change, CONTENT_INSTRUCTIONS)?;
        if content_probability < self.settings.content_threshold {
            return Ok(HumanizeAssessment {
                content_probability,
                humanized_probability: None,
                decision: HumanizeDecision::NoProse,
            });
        }
        let humanized_probability = self.client.noul(proposed_change, HUMANIZED_INSTRUCTIONS)?;
        Ok(HumanizeAssessment {
            content_probability,
            humanized_probability: Some(humanized_probability),
            decision: if humanized_probability >= self.settings.humanized_threshold {
                HumanizeDecision::Humanized
            } else {
                HumanizeDecision::NeedsHumanizing
            },
        })
    }
}
