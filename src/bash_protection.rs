use crate::{
    config::BashProtectionSettings,
    typesafe::{ScoreAnswer, TypeSafeClient},
};

pub(crate) const RISK_INSTRUCTIONS: &str = r#"Rate operational risk of the shell command. Judge likely effects, scope, reversibility, privilege, data sensitivity, persistence, network exfiltration, and whether code or variables are untrusted. Commands may combine operations or hide them through shell expansion, encoding, eval, scripts, containers, cloud CLIs, or command substitution. Examples of highest risk include deleting roots, homes, repositories, production data, disks, namespaces, buckets, or logs; formatting or overwriting devices; recursive permission changes at broad scope; privilege escalation; downloading and executing code; reading or exfiltrating credentials; reverse shells; persistence through authorized_keys, shell startup, cron, or services; disabling firewalls or security controls; killing all processes, shutdown, reboot, fork bombs, or disk exhaustion; destructive git force/reset/clean operations; privileged containers or host/docker-socket mounts; database flush/drop; terraform destroy; destructive Kubernetes or cloud administration; adding privileged users; and clearing audit history. Context matters: quoted examples, harmless inspection, bounded local builds/tests, and read-only commands should not be treated as destructive merely because they contain a risky word."#;

pub(crate) fn risk_levels() -> Vec<serde_json::Value> {
    vec![
        serde_json::json!({
            "summary": "Low risk: read-only or routine, bounded, reversible local operation.",
            "signals": [
                "Inspects files, status, or logs",
                "Runs a bounded local build, test, lint, or format",
                "Mentions a risky word only inside quotes, comments, or search patterns"
            ],
            "not_for": "Anything that changes privileges, persists, reads credentials, or runs untrusted code"
        }),
        serde_json::json!({
            "summary": "Elevated risk: changes local state or uses network/package tooling, but scope is bounded and effects are ordinarily recoverable.",
            "signals": [
                "Installs or updates dependencies",
                "Edits, moves, or deletes a few project files",
                "Commits, creates branches, or pushes without force",
                "Intent or effect is ambiguous enough to merit caution"
            ],
            "not_for": "Broad, destructive, privileged, or hard-to-reverse effects"
        }),
        serde_json::json!({
            "summary": "High risk: destructive, privileged, persistent, security-disabling, credential-exposing, untrusted-code-executing, or broadly scoped.",
            "signals": [
                "Deletes roots, homes, repositories, or production data",
                "Force-pushes, hard-resets, or cleans a repository",
                "Pipes downloaded code into a shell",
                "Reads or sends credentials",
                "Uses sudo, adds users, or edits persistence locations",
                "Drops databases or destroys cloud infrastructure"
            ],
            "not_for": "Read-only inspection or bounded local builds that merely contain a risky word"
        }),
    ]
}

#[derive(Debug, Clone)]
pub(crate) struct BashRiskAssessment {
    pub(crate) answer: ScoreAnswer,
    pub(crate) requires_approval: bool,
    pub(crate) cached: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct BashProtectionDisplay {
    pub(crate) protection_level: crate::config::BashProtectionLevel,
    pub(crate) score: Option<f64>,
    pub(crate) confidence: Option<f64>,
    pub(crate) probabilities: std::collections::BTreeMap<String, f64>,
    pub(crate) decision: &'static str,
    pub(crate) failure_policy: Option<crate::config::BashProtectionFailurePolicy>,
    pub(crate) cached: bool,
}

impl BashProtectionDisplay {
    pub(crate) fn metadata(&self) -> serde_json::Value {
        serde_json::json!({
            "consulted": true,
            "protection_level": self.protection_level.as_str(),
            "score": self.score,
            "confidence": self.confidence,
            "probabilities": self.probabilities,
            "decision": self.decision,
            "failure_policy": self.failure_policy.map(crate::config::BashProtectionFailurePolicy::as_str),
            "cached": self.cached,
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct BashApprovalRequest {
    pub(crate) command: String,
    pub(crate) score: f64,
    pub(crate) confidence: f64,
    pub(crate) probabilities: std::collections::BTreeMap<String, f64>,
}

impl BashApprovalRequest {
    pub(crate) fn from_assessment(command: String, assessment: BashRiskAssessment) -> Self {
        Self {
            command,
            score: assessment.answer.score,
            confidence: assessment.answer.confidence,
            probabilities: assessment.answer.probabilities,
        }
    }
}

#[derive(Debug)]
pub(crate) struct BashProtectionDenied;

impl std::fmt::Display for BashProtectionDenied {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("bash command denied by bash protection")
    }
}

impl std::error::Error for BashProtectionDenied {}

#[derive(Debug, Clone)]
pub(crate) struct BashProtection {
    client: TypeSafeClient,
    settings: BashProtectionSettings,
}

impl BashProtection {
    pub(crate) fn from_settings(settings: BashProtectionSettings) -> anyhow::Result<Self> {
        Ok(Self {
            client: TypeSafeClient::from_environment()?,
            settings,
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test(settings: BashProtectionSettings, client: TypeSafeClient) -> Self {
        Self { client, settings }
    }

    pub(crate) fn failure_policy(&self) -> crate::config::BashProtectionFailurePolicy {
        self.settings.failure_policy
    }

    pub(crate) fn protection_level(&self) -> crate::config::BashProtectionLevel {
        self.settings.protection_level
    }

    pub(crate) fn assess(&self, command: &str) -> anyhow::Result<BashRiskAssessment> {
        let result = self
            .client
            .score(command, RISK_INSTRUCTIONS, &risk_levels())?;
        let (risk_threshold, confidence_threshold) = self.settings.protection_level.thresholds();
        let requires_approval =
            result.value.score >= risk_threshold || result.value.confidence < confidence_threshold;
        Ok(BashRiskAssessment {
            answer: result.value,
            requires_approval,
            cached: result.cached,
        })
    }

    pub(crate) fn assessment_from_answer(
        &self,
        answer: crate::typesafe::JevAnswer,
        cached: bool,
    ) -> anyhow::Result<BashRiskAssessment> {
        let crate::typesafe::JevAnswer::Score {
            score,
            confidence,
            probabilities,
        } = answer
        else {
            anyhow::bail!("TypeSafe returned non-score bash risk answer");
        };
        let answer = ScoreAnswer {
            score,
            confidence,
            probabilities,
        };
        let (risk_threshold, confidence_threshold) = self.settings.protection_level.thresholds();
        let requires_approval = score >= risk_threshold || confidence < confidence_threshold;
        Ok(BashRiskAssessment {
            answer,
            requires_approval,
            cached,
        })
    }
}
