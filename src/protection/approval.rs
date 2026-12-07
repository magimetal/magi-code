//! Requests that need an explicit user decision before work continues.

use super::bash::BashRiskAssessment;
use std::collections::BTreeMap;

/// What the user is asked to approve.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ApprovalKind {
    /// Host bash command flagged by Jev bash protection.
    BashRisk {
        score: f64,
        confidence: f64,
        probabilities: BTreeMap<String, f64>,
    },
    /// Permission a native agent (for example Antigravity) asks for its own tool.
    NativeAgentPermission { title: String },
}

/// User approval request; `command` holds the command or the permission details.
#[derive(Debug, Clone)]
pub(crate) struct UserApprovalRequest {
    pub(crate) command: String,
    pub(crate) kind: ApprovalKind,
}

impl UserApprovalRequest {
    pub(crate) fn from_assessment(command: String, assessment: BashRiskAssessment) -> Self {
        Self {
            command,
            kind: ApprovalKind::BashRisk {
                score: assessment.answer.score,
                confidence: assessment.answer.confidence,
                probabilities: assessment.answer.probabilities,
            },
        }
    }

    pub(crate) fn native_agent_permission(title: String, details: String) -> Self {
        Self {
            command: details,
            kind: ApprovalKind::NativeAgentPermission { title },
        }
    }

    pub(crate) fn is_native_agent_permission(&self) -> bool {
        matches!(self.kind, ApprovalKind::NativeAgentPermission { .. })
    }
}
