use crate::fast::{
    FastObservation, FastObservationOrder, FastOutcome, canonical_fast_observation_key,
    compare_fast_observation_order, display_service_tier,
};
use crate::output::{
    ActivityEvent, ActivitySender, CliRenderer, OutputEvent, OutputMode, OutputRenderer,
};
use anyhow::Result;
use std::{
    io::Write,
    sync::{Arc, Mutex},
};

const LOCAL_FAST_OBSERVATION_CAP: usize = 64;
const MAX_FAST_METADATA_BYTES: usize = 128;

#[derive(Debug)]
struct QueuedFastObservation {
    provider_id: String,
    model: String,
    observation: FastObservation,
    order: FastObservationOrder,
    arrival_sequence: u64,
}

#[derive(Debug, Default)]
struct LocalActivityCollector {
    observations: Vec<QueuedFastObservation>,
    next_arrival_sequence: u64,
}

impl LocalActivityCollector {
    fn record(
        &mut self,
        provider_id: String,
        model: String,
        requested_service_tier: String,
        outcome: FastOutcome,
        request_sequence: u64,
        run_order: Option<u64>,
    ) {
        // Assign this before normalizing metadata so the mutex defines the
        // parent-owned arrival order for concurrent child callbacks.
        self.next_arrival_sequence = self.next_arrival_sequence.saturating_add(1);
        let arrival_sequence = self.next_arrival_sequence;
        let provider_id = bounded_fast_metadata(&provider_id);
        let model = bounded_fast_metadata(&model);
        let (provider_id, model) = canonical_fast_observation_key(&provider_id, &model);
        let requested_service_tier = display_service_tier(&requested_service_tier);
        let outcome = match outcome {
            FastOutcome::Different(returned_service_tier) => {
                FastOutcome::Different(display_service_tier(&returned_service_tier))
            }
            outcome => outcome,
        };
        let observation = FastObservation {
            requested_service_tier,
            outcome,
            request_sequence,
            run_order,
        };
        let order = FastObservationOrder {
            run_order,
            accept_sequence: arrival_sequence,
        };

        if let Some(existing) = self
            .observations
            .iter_mut()
            .find(|existing| existing.provider_id == provider_id && existing.model == model)
        {
            // Child request sequences are local to each worker. The collector's
            // arrival sequence is the tie-breaker for parallel children.
            if compare_fast_observation_order(Some(existing.order), order)
                == std::cmp::Ordering::Greater
            {
                existing.observation = observation;
                existing.order = order;
                existing.arrival_sequence = arrival_sequence;
            }
            return;
        }

        let queued = QueuedFastObservation {
            provider_id,
            model,
            observation,
            order,
            arrival_sequence,
        };
        if self.observations.len() < LOCAL_FAST_OBSERVATION_CAP {
            self.observations.push(queued);
        } else if let Some((oldest_index, _)) = self
            .observations
            .iter()
            .enumerate()
            .min_by_key(|(_, observation)| observation.arrival_sequence)
        {
            self.observations[oldest_index] = queued;
        }
    }

    fn take_events(&mut self) -> Vec<ActivityEvent> {
        let mut observations = std::mem::take(&mut self.observations);
        observations.sort_unstable_by_key(|observation| observation.arrival_sequence);
        observations
            .into_iter()
            .map(|queued| ActivityEvent::FastObservation {
                provider_id: queued.provider_id,
                model: queued.model,
                requested_service_tier: queued.observation.requested_service_tier,
                outcome: queued.observation.outcome,
                request_sequence: queued.observation.request_sequence,
                run_order: queued.observation.run_order,
            })
            .collect()
    }
}

fn bounded_fast_metadata(value: &str) -> String {
    let sanitized = crate::output::sanitize_display_text(value);
    let mut bounded = String::new();
    for character in sanitized.trim().chars() {
        let character = if character.is_whitespace() {
            ' '
        } else {
            character
        };
        if bounded.len().saturating_add(character.len_utf8()) > MAX_FAST_METADATA_BYTES {
            break;
        }
        bounded.push(character);
    }
    bounded
}

fn local_activity_sender(collector: Arc<Mutex<LocalActivityCollector>>) -> ActivitySender {
    Arc::new(move |event| {
        let ActivityEvent::FastObservation {
            provider_id,
            model,
            requested_service_tier,
            outcome,
            request_sequence,
            run_order,
        } = event
        else {
            // Child previews, tool details, and lifecycle events are owned by
            // the activity tree. Classic output only needs Fast telemetry here.
            return;
        };

        let mut collector = collector
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        collector.record(
            provider_id,
            model,
            requested_service_tier,
            outcome,
            request_sequence,
            run_order,
        );
    })
}

pub(super) struct CliOutputSink<'a, W: Write> {
    renderer: CliRenderer<'a, W>,
    suppress_session_header: bool,
    local_activity: Arc<Mutex<LocalActivityCollector>>,
}

impl<'a, W: Write> CliOutputSink<'a, W> {
    #[cfg(test)]
    pub(super) fn new(writer: &'a mut W) -> Self {
        Self::with_mode(writer, OutputMode::Plain)
    }

    pub(super) fn with_mode(writer: &'a mut W, mode: OutputMode) -> Self {
        Self {
            renderer: CliRenderer::new(writer, mode),
            suppress_session_header: false,
            local_activity: Arc::new(Mutex::new(LocalActivityCollector::default())),
        }
    }
    pub(super) fn with_appearance(
        writer: &'a mut W,
        appearance: &crate::appearance::RuntimeAppearance,
    ) -> Self {
        Self {
            renderer: CliRenderer::new_with_appearance(
                writer,
                appearance.output_mode(),
                appearance,
            ),
            suppress_session_header: false,
            local_activity: Arc::new(Mutex::new(LocalActivityCollector::default())),
        }
    }

    pub(super) fn suppress_session_header(mut self, suppress: bool) -> Self {
        self.suppress_session_header = suppress;
        self
    }

    fn reconcile_local_activity(&mut self) -> Result<()> {
        // Take the bounded batch before touching the renderer. No lock is held
        // while the shell thread writes, and the callback never borrows it.
        let events = {
            let mut local_activity = self
                .local_activity
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            local_activity.take_events()
        };
        for event in events {
            self.renderer.render_activity_event(&event)?;
        }
        Ok(())
    }

    pub(super) fn finish_line(&mut self) -> Result<()> {
        self.reconcile_local_activity()?;
        self.renderer.finish()
    }

    #[cfg(test)]
    pub(super) fn snapshot_fast_observations(
        &self,
    ) -> Vec<(String, String, crate::fast::FastObservation)> {
        self.renderer.snapshot_fast_observations()
    }

    pub(super) fn drain_fast_observations(
        &mut self,
    ) -> Vec<(String, String, crate::fast::FastObservation)> {
        self.renderer.drain_fast_observations()
    }
}

impl<W: Write> crate::agent::AgentOutputSink for CliOutputSink<'_, W> {
    fn assistant_delta(&mut self, text: &str) -> Result<()> {
        self.renderer.render_assistant_delta(text)
    }

    fn output_event(&mut self, event: OutputEvent) -> Result<()> {
        if self.suppress_session_header && matches!(&event, OutputEvent::SessionHeader { .. }) {
            return Ok(());
        }
        if matches!(&event, OutputEvent::FastObservation { .. }) {
            // Child observations arrive through the bounded collector. Reconcile
            // them before a direct primary observation can update the same key.
            self.reconcile_local_activity()?;
        }
        self.renderer.render(&event)
    }
    fn activity_event(&mut self, event: ActivityEvent) -> Result<()> {
        self.renderer.render_activity_event(&event)
    }

    fn activity_sender(&self) -> Option<ActivitySender> {
        Some(local_activity_sender(Arc::clone(&self.local_activity)))
    }

    fn tool_block(&mut self, block: &str) -> Result<()> {
        self.renderer.render_tool_block(block)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{agent::AgentOutputSink, fast::FastOutcome};

    #[test]
    fn activity_fast_observation_is_forwarded_to_the_cli_renderer() {
        let mut output = Vec::new();
        let mut sink = CliOutputSink::new(&mut output);

        sink.activity_event(ActivityEvent::FastObservation {
            provider_id: "provider".to_string(),
            model: "model".to_string(),
            requested_service_tier: "priority".to_string(),
            outcome: FastOutcome::Different("default".to_string()),
            request_sequence: 1,
            run_order: None,
        })
        .unwrap();
        let observations = sink.snapshot_fast_observations();
        assert_eq!(observations.len(), 1);
        assert_eq!(observations[0].0, "provider");
        assert_eq!(observations[0].1, "model");
        assert_eq!(observations[0].2.requested_service_tier, "priority");
        assert_eq!(observations[0].2.request_sequence, 1);
        assert_eq!(observations[0].2.run_order, None);

        sink.finish_line().unwrap();

        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("--- FAST WARNING ---"), "{text}");
        assert!(text.contains("reported tier \"default\""), "{text}");
    }

    #[test]
    fn activity_sender_reconciles_colliding_child_fast_observations() {
        let mut output = Vec::new();
        let mut sink = CliOutputSink::new(&mut output);
        let sender = sink
            .activity_sender()
            .expect("classic sink activity sender");

        sender(ActivityEvent::FastObservation {
            provider_id: "provider".to_string(),
            model: "model".to_string(),
            requested_service_tier: "priority".to_string(),
            outcome: FastOutcome::Confirmed,
            request_sequence: 7,
            run_order: None,
        });
        sender(ActivityEvent::FastObservation {
            provider_id: "provider".to_string(),
            model: "model".to_string(),
            requested_service_tier: "priority".to_string(),
            outcome: FastOutcome::Different("default".to_string()),
            request_sequence: 7,
            run_order: None,
        });

        sink.finish_line().unwrap();
        let observations = sink.drain_fast_observations();
        assert_eq!(observations.len(), 1);
        assert_eq!(observations[0].0, "provider");
        assert_eq!(observations[0].1, "model");
        assert_eq!(observations[0].2.request_sequence, 7);
        assert_eq!(
            observations[0].2.outcome,
            FastOutcome::Different("default".to_string())
        );

        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.matches("--- FAST WARNING ---").count(), 1, "{text}");
        assert!(text.contains("reported tier \"default\""), "{text}");
    }
    #[test]
    fn queued_child_observation_is_reconciled_before_direct_primary_observation() {
        let mut output = Vec::new();
        let mut sink = CliOutputSink::new(&mut output);
        let sender = sink
            .activity_sender()
            .expect("classic sink activity sender");

        sender(ActivityEvent::FastObservation {
            provider_id: "provider".to_string(),
            model: "model".to_string(),
            requested_service_tier: "priority".to_string(),
            outcome: FastOutcome::Different("default".to_string()),
            request_sequence: 1,
            run_order: None,
        });
        sink.output_event(OutputEvent::FastObservation {
            provider_id: "provider".to_string(),
            model: "model".to_string(),
            requested_service_tier: "priority".to_string(),
            outcome: FastOutcome::Confirmed,
            request_sequence: 2,
            run_order: None,
        })
        .unwrap();

        sink.finish_line().unwrap();
        let observations = sink.drain_fast_observations();
        assert_eq!(observations.len(), 1);
        assert_eq!(observations[0].0, "provider");
        assert_eq!(observations[0].1, "model");
        assert_eq!(observations[0].2.request_sequence, 2);
        assert_eq!(observations[0].2.outcome, FastOutcome::Confirmed);

        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.matches("--- FAST WARNING ---").count(), 1, "{text}");
    }
}
