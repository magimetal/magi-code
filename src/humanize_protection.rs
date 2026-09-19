use crate::{config::HumanizeProtectionSettings, typesafe::TypeSafeClient};

const CONTENT_INSTRUCTIONS: &str = "Does the proposed change add, remove, or rewrite code comments or documentation prose? Evaluate the named target files and proposed content together. Patch markers and JSON wrapping describe the edit; they do not make prose into code.";
const CONTENT_YES_CRITERIA: &str = "The change touches prose in documentation files or sections, including Markdown, README, CHANGELOG, guides, reference material, doc comments, or ordinary code comments. Replacing existing prose counts even when both removed and added lines are shown.";
const CONTENT_NO_CRITERIA: &str = "The change contains only executable code, data, configuration, generated content, or user-interface strings, with no documentation prose or code comments added, removed, or rewritten.";
const HUMANIZED_INSTRUCTIONS: &str = "Do the comments or documentation changed by this proposed edit follow clear, natural human writing? Apply a strict quality standard to the changed prose, using both removed and added lines to understand the rewrite. Concise technical prose is acceptable when its terms are precise and useful to the intended reader; do not treat necessary technical terms as jargon.";
const HUMANIZED_YES_CRITERIA: &str = "The changed prose is direct, specific, natural, and free of needless jargon, vague filler, inflated claims, repetitive structure, stock chatbot language, and awkwardly formal phrasing. Concise technical prose passes when each technical term communicates necessary, precise meaning.";
const HUMANIZED_NO_CRITERIA: &str = "The changed prose contains AI slop, needless or unexplained jargon, vague filler, inflated claims, repetitive structure, stock chatbot language, or awkwardly formal phrasing. Technical wording fails only when it obscures meaning, adds no useful precision, or is unsuitable for the intended reader.";

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct HumanizeAssessment {
    pub(crate) content_probability: f64,
    pub(crate) humanized_probability: Option<f64>,
    pub(crate) decision: HumanizeDecision,
    pub(crate) cached: bool,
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
            "cached": self.cached,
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
        let content_result = self.client.noul(
            proposed_change,
            CONTENT_INSTRUCTIONS,
            CONTENT_YES_CRITERIA,
            CONTENT_NO_CRITERIA,
        )?;
        let content_probability = content_result.value;
        if content_probability < self.settings.content_threshold {
            return Ok(HumanizeAssessment {
                content_probability,
                humanized_probability: None,
                decision: HumanizeDecision::NoProse,
                cached: content_result.cached,
            });
        }
        let humanized_result = self.client.noul(
            proposed_change,
            HUMANIZED_INSTRUCTIONS,
            HUMANIZED_YES_CRITERIA,
            HUMANIZED_NO_CRITERIA,
        )?;
        let humanized_probability = humanized_result.value;
        Ok(HumanizeAssessment {
            content_probability,
            humanized_probability: Some(humanized_probability),
            decision: if humanized_probability >= self.settings.humanized_threshold {
                HumanizeDecision::Humanized
            } else {
                HumanizeDecision::NeedsHumanizing
            },
            cached: content_result.cached && humanized_result.cached,
        })
    }
}
