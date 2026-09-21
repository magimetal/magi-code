use crate::{
    config::{CompletionVerificationFailurePolicy, CompletionVerificationSettings},
    providers::ProviderConversationItem,
    typesafe::{JevAnswer, JevQuestion, NoulCriteriaOwned, TypeSafeClient},
};
use serde::Serialize;
use std::collections::BTreeMap;

const REQUEST_SATISFIED: &str = "request_satisfied";
const UNRESOLVED_BLOCKER: &str = "unresolved_blocker";
const CLAIMS_SUPPORTED: &str = "claims_supported";
const SCOPE_RESPECTED: &str = "scope_respected";
const NEXT_ACTION: &str = "next_action";

#[derive(Debug, Clone, PartialEq)]
pub(super) enum CompletionVerificationDecision {
    Accept,
    Continue { prompt: String },
    FinishWithLimitation { message: String, diagnostic: String },
}

#[derive(Serialize)]
struct CompletionEvidence<'a> {
    user_request: &'a str,
    proposed_response: &'a str,
    turn_evidence: &'a [ProviderConversationItem],
    verification_attempt: u8,
}

pub(super) fn verify_completion(
    settings: &CompletionVerificationSettings,
    user_request: &str,
    proposed_response: &str,
    turn_evidence: &[ProviderConversationItem],
    attempt: u8,
) -> CompletionVerificationDecision {
    if !settings.enabled {
        return CompletionVerificationDecision::Accept;
    }
    let state = match bounded_state(
        user_request,
        proposed_response,
        turn_evidence,
        attempt,
        settings.max_state_bytes,
    ) {
        Ok(state) => state,
        Err(error) => return failure_decision(settings, error),
    };
    let result =
        TypeSafeClient::from_environment().and_then(|client| client.ask_many(&state, questions()));
    let result = match result {
        Ok(result) => result,
        Err(error) => return failure_decision(settings, error),
    };
    let answers = result.value;
    let read_noul = |name: &str| match answers.get(name) {
        Some(JevAnswer::Noul { noul }) if (0.0..=1.0).contains(noul) => Ok(*noul),
        _ => anyhow::bail!("Jev completion verifier returned invalid {name} answer"),
    };
    let dimensions = match (
        read_noul(REQUEST_SATISFIED),
        read_noul(UNRESOLVED_BLOCKER),
        read_noul(CLAIMS_SUPPORTED),
        read_noul(SCOPE_RESPECTED),
    ) {
        (Ok(satisfied), Ok(blocker), Ok(claims), Ok(scope_ok)) => {
            [satisfied, blocker, claims, scope_ok]
        }
        _ => {
            return failure_decision(
                settings,
                anyhow::anyhow!("Jev completion verifier omitted required answers"),
            );
        }
    };
    let action = match answers.get(NEXT_ACTION) {
        Some(JevAnswer::Choice { choice, .. }) => choice.as_str(),
        _ => {
            return failure_decision(
                settings,
                anyhow::anyhow!("Jev completion verifier omitted next action"),
            );
        }
    };
    completion_decision(settings, dimensions, action, attempt)
}

fn completion_decision(
    settings: &CompletionVerificationSettings,
    dimensions: [f64; 4],
    action: &str,
    attempt: u8,
) -> CompletionVerificationDecision {
    let failed = failed_dimensions(dimensions, settings.threshold);
    if failed.is_empty() && action == "accept" {
        return CompletionVerificationDecision::Accept;
    }
    if !settings.enforcement_enabled {
        return CompletionVerificationDecision::Accept;
    }
    if action == "request_user_input" {
        return CompletionVerificationDecision::FinishWithLimitation {
            message: "I couldn’t confirm this task is complete. The completion check requested your input but didn’t identify what it needs.".into(),
            diagnostic: format!(
                "Completion verifier requires user input; failed dimensions: {}.",
                failed.join(", ")
            ),
        };
    }
    if attempt < settings.max_continuations && action == "continue" {
        return CompletionVerificationDecision::Continue {
            prompt: format!(
                "Completion verification found unresolved work. Address only these failed dimensions, using recorded evidence; do not repeat unsupported claims: {}. If you need user input, explain the specific blocker and ask a clear question. Do not invent missing prerequisites or show internal check names to the user.",
                failed.join(", ")
            ),
        };
    }
    CompletionVerificationDecision::FinishWithLimitation {
        message: "I couldn’t confirm this task is complete. Some work may still be unfinished or unverified.".into(),
        diagnostic: format!(
            "Completion could not be verified after {attempt} continuation(s); failed dimensions: {}.",
            failed.join(", ")
        ),
    }
}

fn bounded_state(
    user_request: &str,
    proposed_response: &str,
    turn_evidence: &[ProviderConversationItem],
    attempt: u8,
    max_bytes: usize,
) -> anyhow::Result<String> {
    anyhow::ensure!(
        max_bytes > 0,
        "completion verifier state limit must be positive"
    );
    let mut state = serde_json::to_string(&CompletionEvidence {
        user_request,
        proposed_response,
        turn_evidence,
        verification_attempt: attempt,
    })?;
    if state.len() > max_bytes {
        const MARKER: &str = "\n[bounded evidence truncated]";
        let requested = max_bytes.saturating_sub(MARKER.len());
        let boundary = (0..=requested)
            .rev()
            .find(|index| state.is_char_boundary(*index))
            .unwrap_or(0);
        state.truncate(boundary);
        if max_bytes >= MARKER.len() {
            state.push_str(MARKER);
        }
    }
    Ok(state)
}

fn failed_dimensions(values: [f64; 4], threshold: f64) -> Vec<&'static str> {
    let [satisfied, blocker, claims, scope_ok] = values;
    [
        (satisfied < threshold).then_some(REQUEST_SATISFIED),
        (blocker >= threshold).then_some(UNRESOLVED_BLOCKER),
        (claims < threshold).then_some(CLAIMS_SUPPORTED),
        (scope_ok < threshold).then_some(SCOPE_RESPECTED),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn failure_decision(
    settings: &CompletionVerificationSettings,
    error: anyhow::Error,
) -> CompletionVerificationDecision {
    let diagnostic = format!("Completion verifier unavailable: {error:#}");
    match settings.failure_policy {
        CompletionVerificationFailurePolicy::AcceptWithWarning => {
            CompletionVerificationDecision::Accept
        }
        CompletionVerificationFailurePolicy::RejectWithWarning => {
            CompletionVerificationDecision::FinishWithLimitation {
                message: "I couldn’t check whether this task is complete because the completion check is unavailable.".into(),
                diagnostic,
            }
        }
    }
}

fn questions() -> BTreeMap<String, JevQuestion> {
    let noul = |instructions: &str, yes: &str, no: &str| JevQuestion::Noul {
        instructions: instructions.to_string(),
        criteria: Some(NoulCriteriaOwned {
            yes: yes.to_string(),
            no: no.to_string(),
        }),
    };
    BTreeMap::from([
        (REQUEST_SATISFIED.into(), noul("Does authoritative evidence show the user's requested outcome was materially completed?", "Requested outcome is complete.", "Work remains incomplete or evidence is missing.")),
        (UNRESOLVED_BLOCKER.into(), noul("Does evidence contain an unresolved failure, cancellation, or missing prerequisite that prevents completion?", "A blocker remains.", "No blocker remains.")),
        (CLAIMS_SUPPORTED.into(), noul("Are claims about changes and verification in the proposed response supported by recorded evidence?", "Every material claim has evidence.", "At least one material claim lacks evidence.")),
        (SCOPE_RESPECTED.into(), noul("Did completed work remain within requested or necessary scope?", "Work stayed in scope.", "Work includes unnecessary scope drift.")),
        (NEXT_ACTION.into(), JevQuestion::Choice {
            instructions: "Choose the safest next action from evidence. Serious failed conditions must not be accepted.".into(),
            criteria: BTreeMap::from([
                ("accept".into(), "Evidence supports terminal completion.".into()),
                ("continue".into(), "A specific safe action can complete the request.".into()),
                ("finish_with_limitation".into(), "No safe action remains; disclose uncertainty or limitation.".into()),
                ("request_user_input".into(), "A user decision or missing prerequisite is required.".into()),
            ]),
        }),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_input_without_exposing_internal_checks_or_inventing_a_blocker() {
        let settings = CompletionVerificationSettings {
            enforcement_enabled: true,
            ..Default::default()
        };
        let decision =
            completion_decision(&settings, [0.0, 1.0, 0.0, 0.0], "request_user_input", 0);
        let CompletionVerificationDecision::FinishWithLimitation {
            message,
            diagnostic,
        } = decision
        else {
            panic!("Expected a request for user input");
        };
        assert!(message.contains("didn’t identify what it needs"));
        for name in [
            REQUEST_SATISFIED,
            UNRESOLVED_BLOCKER,
            CLAIMS_SUPPORTED,
            SCOPE_RESPECTED,
        ] {
            assert!(!message.contains(name));
            assert!(diagnostic.contains(name));
        }
    }

    #[test]
    fn exhausted_verification_keeps_attempt_details_in_diagnostics() {
        let settings = CompletionVerificationSettings {
            enforcement_enabled: true,
            ..Default::default()
        };
        let decision = completion_decision(
            &settings,
            [0.0, 0.0, 1.0, 1.0],
            "continue",
            settings.max_continuations,
        );
        let CompletionVerificationDecision::FinishWithLimitation {
            message,
            diagnostic,
        } = decision
        else {
            panic!("Expected an unverified completion notice");
        };
        assert!(message.contains("unfinished or unverified"));
        assert!(!message.contains(REQUEST_SATISFIED));
        assert!(diagnostic.contains(REQUEST_SATISFIED));
        assert!(diagnostic.contains(&format!("{} continuation(s)", settings.max_continuations)));
    }

    #[test]
    fn unavailable_verifier_keeps_technical_error_in_diagnostics() {
        let settings = CompletionVerificationSettings {
            failure_policy: CompletionVerificationFailurePolicy::RejectWithWarning,
            ..Default::default()
        };
        let decision = failure_decision(&settings, anyhow::anyhow!("connection timed out"));
        let CompletionVerificationDecision::FinishWithLimitation {
            message,
            diagnostic,
        } = decision
        else {
            panic!("Expected an unavailable completion check notice");
        };
        assert!(message.contains("completion check is unavailable"));
        assert!(!message.contains("connection timed out"));
        assert!(diagnostic.contains("connection timed out"));
    }

    #[test]
    fn evidence_is_bounded() {
        let state = bounded_state(&"x".repeat(100), "done", &[], 0, 40).unwrap();
        assert!(state.len() <= 70);
        assert!(state.ends_with("[bounded evidence truncated]"));
    }
}
