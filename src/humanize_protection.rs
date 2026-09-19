use crate::{
    bash_protection::{BashProtection, BashRiskAssessment, RISK_INSTRUCTIONS, RISK_LEVELS},
    config::HumanizeProtectionSettings,
    typesafe::{JevAnswer, JevQuestion, TypeSafeClient},
};
use std::collections::BTreeMap;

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
        self.assess_with_bash_risk(proposed_change, None)
            .map(|(assessment, _)| assessment)
    }

    pub(crate) fn assess_with_bash_risk(
        &self,
        proposed_change: &str,
        bash_protection: Option<&BashProtection>,
    ) -> anyhow::Result<(HumanizeAssessment, Option<BashRiskAssessment>)> {
        let criteria = |yes: &str, no: &str| crate::typesafe::NoulCriteriaOwned {
            yes: yes.to_string(),
            no: no.to_string(),
        };
        let mut questions = BTreeMap::from([
            (
                "contains_prose".to_string(),
                JevQuestion::Noul {
                    instructions: CONTENT_INSTRUCTIONS.to_string(),
                    criteria: Some(criteria(CONTENT_YES_CRITERIA, CONTENT_NO_CRITERIA)),
                },
            ),
            (
                "humanized".to_string(),
                JevQuestion::Noul {
                    instructions: HUMANIZED_INSTRUCTIONS.to_string(),
                    criteria: Some(criteria(HUMANIZED_YES_CRITERIA, HUMANIZED_NO_CRITERIA)),
                },
            ),
        ]);
        if bash_protection.is_some() {
            questions.insert(
                "bash_risk".to_string(),
                JevQuestion::Score {
                    instructions: RISK_INSTRUCTIONS.to_string(),
                    criteria: RISK_LEVELS
                        .iter()
                        .map(|level| (*level).to_string())
                        .collect(),
                },
            );
        }
        let mut result = self.client.ask_many(proposed_change, questions)?;
        let noul = |answer: Option<JevAnswer>, name: &str| -> anyhow::Result<f64> {
            match answer {
                Some(JevAnswer::Noul { noul }) if (0.0..=1.0).contains(&noul) => Ok(noul),
                Some(_) => anyhow::bail!("TypeSafe returned non-noul {name} answer"),
                None => anyhow::bail!("TypeSafe response omitted {name} answer"),
            }
        };
        let content_probability = noul(result.value.remove("contains_prose"), "contains_prose")?;
        let humanized_probability = noul(result.value.remove("humanized"), "humanized")?;
        let decision = if content_probability < self.settings.content_threshold {
            HumanizeDecision::NoProse
        } else if humanized_probability >= self.settings.humanized_threshold {
            HumanizeDecision::Humanized
        } else {
            HumanizeDecision::NeedsHumanizing
        };
        let assessment = HumanizeAssessment {
            content_probability,
            humanized_probability: (decision != HumanizeDecision::NoProse)
                .then_some(humanized_probability),
            decision,
            cached: result.cached,
        };
        let bash_assessment = bash_protection
            .map(|protection| {
                let answer = result
                    .value
                    .remove("bash_risk")
                    .ok_or_else(|| anyhow::anyhow!("TypeSafe response omitted bash_risk answer"))?;
                protection.assessment_from_answer(answer, result.cached)
            })
            .transpose()?;
        Ok((assessment, bash_assessment))
    }
}
