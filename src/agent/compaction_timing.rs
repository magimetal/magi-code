use crate::{
    config::CompactionTimingSettings,
    providers::ProviderConversationItem,
    typesafe::{JevAnswer, JevQuestion, NoulCriteriaOwned, TypeSafeClient},
};
use std::collections::BTreeMap;

const UNRELATED_WORK: &str = "starts_unrelated_work";
const RECENT_ITEMS: usize = 12;
const MAX_RECENT_CONTEXT_BYTES: usize = 16 * 1024;

/// Token count at which an early, Jev-gated compaction may happen.
pub(crate) fn soft_threshold_tokens(
    settings: &CompactionTimingSettings,
    max_tokens: usize,
) -> usize {
    max_tokens.saturating_mul(usize::from(settings.soft_threshold_percent)) / 100
}

/// Probability that `prompt` starts work unrelated to the recent conversation.
pub(crate) fn unrelated_work_probability(
    prompt: &str,
    conversation: &[&ProviderConversationItem],
) -> anyhow::Result<f64> {
    let state = serde_json::json!({
        "recent_conversation": recent_context(conversation)?,
        "new_request": prompt,
    })
    .to_string();
    let questions = BTreeMap::from([(
        UNRELATED_WORK.to_string(),
        JevQuestion::Noul {
            instructions: "Does `new_request` start a new task unrelated to the work in `recent_conversation`, so earlier details are no longer needed to do it?".into(),
            criteria: Some(NoulCriteriaOwned {
                yes: "New request is a separate task; prior work details are not needed.".into(),
                no: "New request continues, refines, or depends on the recent work.".into(),
            }),
        },
    )]);
    let mut result = TypeSafeClient::from_environment()?.ask_many(&state, questions)?;
    match result.value.remove(UNRELATED_WORK) {
        Some(JevAnswer::Noul { noul }) if (0.0..=1.0).contains(&noul) => Ok(noul),
        _ => anyhow::bail!("Jev compaction timing returned invalid {UNRELATED_WORK} answer"),
    }
}

fn recent_context(conversation: &[&ProviderConversationItem]) -> anyhow::Result<String> {
    let start = conversation.len().saturating_sub(RECENT_ITEMS);
    let text = serde_json::to_string(&conversation[start..])?;
    if text.len() <= MAX_RECENT_CONTEXT_BYTES {
        return Ok(text);
    }
    let cut = (text.len() - MAX_RECENT_CONTEXT_BYTES..text.len())
        .find(|index| text.is_char_boundary(*index))
        .unwrap_or(text.len());
    Ok(format!("[earlier context truncated]{}", &text[cut..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_threshold_is_percent_of_model_context() {
        let settings = CompactionTimingSettings::default();
        assert_eq!(soft_threshold_tokens(&settings, 200_000), 120_000);
    }
}
