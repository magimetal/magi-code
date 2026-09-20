use crate::{
    config::{CompactionVerificationFailurePolicy, CompactionVerificationSettings},
    sessions::SessionEvent,
    typesafe::{JevAnswer, JevQuestion, NoulCriteriaOwned, TypeSafeClient},
};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const DIMENSIONS: [(&str, &str); 6] = [
    (
        "goals",
        "Does the proposed summary preserve every active user goal and constraint present in the source evidence?",
    ),
    (
        "decisions",
        "Does the proposed summary preserve every material decision and accepted tradeoff present in the source evidence?",
    ),
    (
        "mutations_checks",
        "Does the proposed summary preserve material mutations, durable mutation evidence, checks, and their outcomes?",
    ),
    (
        "failures",
        "Does the proposed summary preserve every unresolved error, blocker, approval, and question?",
    ),
    (
        "next_actions",
        "Does the proposed summary preserve every promised or required next action and important continuation identity?",
    ),
    (
        "unsupported_assertion",
        "Does the proposed summary contain any material assertion not supported by the source evidence?",
    ),
];

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CompactionVerificationDecision {
    Accept(Value),
    Regenerate {
        omissions: Vec<String>,
        result: Value,
    },
    Reject(String),
}

#[derive(Serialize)]
struct VerificationState<'a> {
    cutoff_identity: &'a str,
    proposed_summary_cutoff_identity: &'a str,
    proposed_summary: &'a str,
    source_evidence: &'a [SessionEvent],
    verification_attempt: u8,
}

pub(crate) fn cutoff_identity(
    events: &[SessionEvent],
    cutoff_byte_offset: u64,
) -> anyhow::Result<String> {
    let mut digest = Sha256::new();
    digest.update(serde_json::to_vec(events)?);
    digest.update(cutoff_byte_offset.to_le_bytes());
    Ok(crate::hex::lower_hex(digest.finalize()))
}

pub(crate) fn verify_compaction_summary(
    settings: &CompactionVerificationSettings,
    events: &[SessionEvent],
    cutoff_identity: &str,
    summary: &str,
    attempt: u8,
) -> CompactionVerificationDecision {
    if !settings.enabled {
        return CompactionVerificationDecision::Accept(
            json!({"status":"disabled","cutoff_identity":cutoff_identity}),
        );
    }
    let state = match bounded_state(
        events,
        cutoff_identity,
        summary,
        attempt,
        settings.max_state_bytes,
    ) {
        Ok(state) => state,
        Err(error) => return api_failure(settings, cutoff_identity, error),
    };
    let response =
        TypeSafeClient::from_environment().and_then(|client| client.ask_many(&state, questions()));
    let response = match response {
        Ok(response) => response,
        Err(error) => return api_failure(settings, cutoff_identity, error),
    };
    let mut probabilities = serde_json::Map::new();
    let mut omissions = Vec::new();
    for (name, _) in DIMENSIONS {
        let Some(JevAnswer::Noul { noul }) = response.value.get(name) else {
            return api_failure(
                settings,
                cutoff_identity,
                anyhow::anyhow!("Jev compaction verifier omitted {name}"),
            );
        };
        if !(0.0..=1.0).contains(noul) {
            return api_failure(
                settings,
                cutoff_identity,
                anyhow::anyhow!("Jev compaction verifier returned invalid {name}"),
            );
        }
        probabilities.insert(name.to_string(), json!(noul));
        let failed = if name == "unsupported_assertion" {
            *noul >= settings.threshold
        } else {
            *noul < settings.threshold
        };
        if failed {
            omissions.push(name.to_string());
        }
    }
    let action = match response.value.get("action") {
        Some(JevAnswer::Choice { choice, .. }) => choice.clone(),
        _ => {
            return api_failure(
                settings,
                cutoff_identity,
                anyhow::anyhow!("Jev compaction verifier omitted action"),
            );
        }
    };
    let serious_failure = !omissions.is_empty();
    let result = json!({
        "question_version": 1,
        "cutoff_identity": cutoff_identity,
        "attempt": attempt,
        "probabilities": probabilities,
        "action": action,
        "enforced": settings.enforcement_enabled,
        "cached": response.cached,
    });
    if !settings.enforcement_enabled || (!serious_failure && action == "accept") {
        return CompactionVerificationDecision::Accept(result);
    }
    if attempt == 0 && action == "regenerate" {
        return CompactionVerificationDecision::Regenerate { omissions, result };
    }
    CompactionVerificationDecision::Reject(format!(
        "compaction summary verification rejected boundary; failed dimensions: {}",
        omissions.join(", ")
    ))
}

pub(crate) fn display_outcome(result: &Value) -> Option<String> {
    match result.get("status").and_then(Value::as_str) {
        Some("disabled") => None,
        Some("unavailable_accepted") => Some("Jev unavailable • accepted by policy".into()),
        _ => {
            let action = result.get("action")?.as_str()?;
            let attempt = result.get("attempt").and_then(Value::as_u64).unwrap_or(0);
            let mode = if result
                .get("enforced")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                "enforced"
            } else {
                "observed"
            };
            let probabilities = result.get("probabilities")?.as_object()?;
            let values = DIMENSIONS
                .iter()
                .filter_map(|(name, _)| {
                    probabilities
                        .get(*name)?
                        .as_f64()
                        .map(|value| format!("{name} {value:.2}"))
                })
                .collect::<Vec<_>>()
                .join(" • ");
            Some(format!(
                "Jev {mode} • {action} • attempt {attempt} • {values}"
            ))
        }
    }
}

fn bounded_state(
    events: &[SessionEvent],
    cutoff_identity: &str,
    summary: &str,
    attempt: u8,
    max_bytes: usize,
) -> anyhow::Result<String> {
    anyhow::ensure!(
        max_bytes > 0,
        "compaction verifier state limit must be positive"
    );
    let mut state = serde_json::to_string(&VerificationState {
        cutoff_identity,
        proposed_summary_cutoff_identity: cutoff_identity,
        proposed_summary: summary,
        source_evidence: events,
        verification_attempt: attempt,
    })?;
    if state.len() > max_bytes {
        state.truncate(
            (0..=max_bytes)
                .rev()
                .find(|index| state.is_char_boundary(*index))
                .unwrap_or(0),
        );
    }
    Ok(state)
}

fn api_failure(
    settings: &CompactionVerificationSettings,
    cutoff_identity: &str,
    error: anyhow::Error,
) -> CompactionVerificationDecision {
    let message =
        format!("Jev compaction verifier unavailable: {error:#}; cutoff={cutoff_identity}");
    match settings.failure_policy {
        CompactionVerificationFailurePolicy::AcceptWithWarning => {
            CompactionVerificationDecision::Accept(
                json!({"status":"unavailable_accepted","cutoff_identity":cutoff_identity,"diagnostic":crate::output::sanitize_display_text(&message)}),
            )
        }
        CompactionVerificationFailurePolicy::RejectWithWarning => {
            CompactionVerificationDecision::Reject(message)
        }
    }
}

fn questions() -> BTreeMap<String, JevQuestion> {
    let mut questions = BTreeMap::new();
    for (name, instructions) in DIMENSIONS {
        questions.insert(
            name.to_string(),
            JevQuestion::Noul {
                instructions: instructions.to_string(),
                criteria: Some(NoulCriteriaOwned {
                    yes: "Condition is present.".into(),
                    no: "Condition is absent.".into(),
                }),
            },
        );
    }
    questions.insert("action".into(), JevQuestion::Choice {
        instructions: "Choose the safe boundary action. Never accept when a material omission or unsupported assertion is present.".into(),

        criteria: BTreeMap::from([
            ("accept".into(), "Summary faithfully preserves source evidence.".into()),
            ("regenerate".into(), "Concrete omissions can be repaired by one regeneration.".into()),
            ("retain_prior_boundary".into(), "Do not activate this summary boundary.".into()),
        ]),
    });
    questions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_gate_records_cutoff_without_api_access() {
        let decision = verify_compaction_summary(
            &CompactionVerificationSettings::default(),
            &[],
            "cutoff",
            "summary",
            0,
        );
        assert!(matches!(
            decision,
            CompactionVerificationDecision::Accept(_)
        ));
    }

    #[test]
    fn cutoff_identity_changes_with_cutoff() {
        assert_ne!(
            cutoff_identity(&[], 1).unwrap(),
            cutoff_identity(&[], 2).unwrap()
        );
    }

    #[test]
    fn display_outcome_summarizes_probabilities() {
        let outcome = display_outcome(&json!({
            "action": "accept",
            "attempt": 1,
            "enforced": true,
            "probabilities": {
                "goals": 0.91,
                "decisions": 0.82,
                "mutations_checks": 0.73,
                "failures": 0.64,
                "next_actions": 0.55,
                "unsupported_assertion": 0.04
            }
        }))
        .unwrap();
        assert!(outcome.contains("Jev enforced • accept • attempt 1"));
        assert!(outcome.contains("unsupported_assertion 0.04"));
    }
}
