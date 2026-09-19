use crate::{config::HumanizeProtectionSettings, typesafe::TypeSafeClient};

const CONTENT_INSTRUCTIONS: &str = "Does this proposed write or edit add or change code comments or documentation? Treat doc comments, README text, guides, reference prose, and user-facing explanatory documentation as documentation. Ignore code, configuration values, and string literals that are application data or interface copy.";
const HUMANIZED_INSTRUCTIONS: &str = "Do the proposed comments or documentation follow clear, natural human writing? Answer no when they contain AI slop, inflated claims, needless jargon, vague filler, repetitive structure, stock chatbot language, or awkwardly formal phrasing. Judge only comments and documentation, not code.";

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum HumanizeAssessment {
    NoProse,
    Humanized,
    NeedsHumanizing,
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
        let contains_prose = self.client.noul(proposed_change, CONTENT_INSTRUCTIONS)?;
        if contains_prose < self.settings.content_threshold {
            return Ok(HumanizeAssessment::NoProse);
        }
        let follows_rules = self.client.noul(proposed_change, HUMANIZED_INSTRUCTIONS)?;
        Ok(if follows_rules >= self.settings.humanized_threshold {
            HumanizeAssessment::Humanized
        } else {
            HumanizeAssessment::NeedsHumanizing
        })
    }
}
