mod cli;
mod plain;
mod rich;

pub(crate) use cli::{
    CliRenderer, format_pending_tool_block, pending_activity_status, pending_tool_display_summary,
    tool_display_summary, tool_status_label,
};
pub(crate) use plain::{OutputRenderer, PlainOutputRenderer};
pub(crate) use rich::RichTranscriptRenderer;

use crate::fast::{
    FastObservation, FastObservationOrder, FastOutcome, FastWarningKey,
    canonical_fast_observation_key, canonical_fast_warning_key, compare_fast_observation_order,
    fast_observation_warning,
};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Default)]
pub(super) struct FastObservationRenderState {
    observations: HashMap<(String, String), (FastObservation, FastObservationOrder)>,
    pending_observations: Vec<(String, String, FastObservation)>,
    warning_keys: HashSet<FastWarningKey>,
    fast_observation_accept_sequence: u64,
}

impl FastObservationRenderState {
    pub(super) fn warning_for(
        &mut self,
        provider_id: &str,
        model: &str,
        requested_service_tier: &str,
        outcome: &FastOutcome,
        request_sequence: u64,
        run_order: Option<u64>,
    ) -> Option<String> {
        self.fast_observation_accept_sequence =
            self.fast_observation_accept_sequence.saturating_add(1);
        let accept_sequence = self.fast_observation_accept_sequence;
        let key = canonical_fast_observation_key(provider_id, model);
        let candidate_order = FastObservationOrder {
            run_order,
            accept_sequence,
        };
        let current_order = self.observations.get(&key).map(|(_, order)| *order);
        if compare_fast_observation_order(current_order, candidate_order)
            != std::cmp::Ordering::Greater
        {
            return None;
        }

        let observation = FastObservation {
            requested_service_tier: requested_service_tier.to_string(),
            outcome: outcome.clone(),
            request_sequence,
            run_order,
        };
        self.observations
            .insert(key.clone(), (observation.clone(), candidate_order));
        if let Some(pending) = self
            .pending_observations
            .iter_mut()
            .find(|(provider, model, _)| provider == &key.0 && model == &key.1)
        {
            pending.2 = observation.clone();
        } else {
            self.pending_observations
                .push((key.0.clone(), key.1.clone(), observation.clone()));
        }

        let warning = fast_observation_warning(&key.0, &key.1, &observation)?;
        let warning_key = canonical_fast_warning_key(&key.0, &key.1, &observation);
        self.warning_keys.insert(warning_key).then_some(warning)
    }

    #[cfg(test)]
    pub(super) fn snapshot_observations(&self) -> Vec<(String, String, FastObservation)> {
        let mut observations = self
            .observations
            .iter()
            .map(|((provider_id, model), (observation, _))| {
                (provider_id.clone(), model.clone(), observation.clone())
            })
            .collect::<Vec<_>>();
        observations.sort_unstable_by(|left, right| {
            left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1))
        });
        observations
    }

    pub(super) fn drain_observations(&mut self) -> Vec<(String, String, FastObservation)> {
        std::mem::take(&mut self.pending_observations)
    }
}

use super::ToolStatus;

const ASSISTANT_FLUSH_BYTE_THRESHOLD: usize = 1024;
const THINKING_FLUSH_BYTE_THRESHOLD: usize = ASSISTANT_FLUSH_BYTE_THRESHOLD;

fn unicode_mark(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Running | ToolStatus::Writing => "⟳",
        ToolStatus::Success => "✓",
        ToolStatus::Failure => "✗",
    }
}

fn ascii_mark(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Running => "RUNNING",
        ToolStatus::Writing => "WRITING",
        ToolStatus::Success => "OK",
        ToolStatus::Failure => "FAIL",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_warning_state_ignores_stale_and_repeated_observations() {
        let mut state = FastObservationRenderState::default();
        let warning = state.warning_for(
            "provider",
            "model",
            "priority",
            &FastOutcome::Different("default".to_string()),
            1,
            Some(2),
        );
        assert!(warning.is_some());
        assert!(
            state
                .warning_for(
                    "provider",
                    "model",
                    "priority",
                    &FastOutcome::Unconfirmed,
                    u64::MAX,
                    Some(1),
                )
                .is_none()
        );
        assert!(
            state
                .warning_for(
                    "provider",
                    "model",
                    "priority",
                    &FastOutcome::Different("default".to_string()),
                    1,
                    Some(2),
                )
                .is_none()
        );
        assert!(
            state
                .warning_for(
                    "provider",
                    "model",
                    "priority",
                    &FastOutcome::Confirmed,
                    2,
                    Some(2),
                )
                .is_none()
        );
        let snapshot = state.snapshot_observations();
        assert_eq!(snapshot.len(), 1);
        assert_eq!(snapshot[0].0, "provider");
        assert_eq!(snapshot[0].1, "model");
        assert_eq!(snapshot[0].2.outcome, FastOutcome::Confirmed);
        assert_eq!(snapshot[0].2.request_sequence, 2);
        assert_eq!(snapshot[0].2.run_order, Some(2));
    }

    #[test]
    fn fast_warning_state_dedupes_tier_and_outcome_transitions() {
        let mut state = FastObservationRenderState::default();
        assert!(
            state
                .warning_for(
                    "provider",
                    "model",
                    "priority",
                    &FastOutcome::Different("default".to_string()),
                    1,
                    Some(1),
                )
                .is_some()
        );
        assert!(
            state
                .warning_for(
                    "provider",
                    "model",
                    "priority",
                    &FastOutcome::Unconfirmed,
                    2,
                    Some(2),
                )
                .is_some()
        );
        assert!(
            state
                .warning_for(
                    "provider",
                    "model",
                    "standard",
                    &FastOutcome::Different("default".to_string()),
                    3,
                    Some(3),
                )
                .is_some()
        );
        assert!(
            state
                .warning_for(
                    "provider",
                    "model",
                    "priority",
                    &FastOutcome::Different("default".to_string()),
                    4,
                    Some(4),
                )
                .is_none()
        );
    }

    #[test]
    fn fast_renderer_uses_arrival_order_for_equal_child_sequences() {
        let mut state = FastObservationRenderState::default();
        assert!(
            state
                .warning_for(
                    "provider",
                    "model",
                    "priority",
                    &FastOutcome::Confirmed,
                    7,
                    Some(4),
                )
                .is_none()
        );
        assert!(
            state
                .warning_for(
                    "provider",
                    "model",
                    "priority",
                    &FastOutcome::Different("later".to_string()),
                    7,
                    Some(4),
                )
                .is_some()
        );

        let snapshot = state.snapshot_observations();
        assert_eq!(snapshot.len(), 1);
        assert_eq!(
            snapshot[0].2.outcome,
            FastOutcome::Different("later".to_string())
        );
        let drained = state.drain_observations();
        assert_eq!(drained.len(), 1);
        assert_eq!(
            drained[0].2.outcome,
            FastOutcome::Different("later".to_string())
        );
    }
}
