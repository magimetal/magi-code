use super::{
    AgentOutputSink, AgentRunOutput, session_persistence::SessionPersistence,
    turn_state::AgentTurnState, util::AssistantChunkBatch,
};
use crate::{
    agent::cancellation::{AgentCancellation, AgentRunCanceled},
    context::usage_input_tokens,
    output::OutputEvent,
    providers::{Provider, ProviderEvent, ProviderRequest, ToolCall},
    sessions::SessionEventKind,
};
use serde_json::json;

pub(super) struct ProviderEventCollector<'a, 'sink, 'run> {
    pub(super) cancellation: &'a AgentCancellation,
    pub(super) output_sink: &'a mut Option<&'sink mut dyn AgentOutputSink>,
    pub(super) output: &'a mut AgentRunOutput,
    pub(super) turn_state: &'a mut AgentTurnState,
    pub(super) assistant_chunk_batch: &'a mut AssistantChunkBatch<'run>,
    pub(super) session_persistence: &'a mut SessionPersistence<'run>,
    pub(super) context_budget_max_tokens: usize,
}

pub(super) fn collect_provider_events<P: Provider + ?Sized>(
    provider: &P,
    request: ProviderRequest,
    collector: ProviderEventCollector<'_, '_, '_>,
) -> anyhow::Result<Vec<ToolCall>> {
    let mut tool_calls = Vec::new();
    let stream_result =
        provider.stream_cancellable(request, collector.cancellation, &mut |event| {
            if collector.cancellation.is_canceled() {
                return Err(AgentRunCanceled.into());
            }
            match event {
                ProviderEvent::TextDelta(delta) => {
                    collector.output.text.push_str(&delta);
                    collector.turn_state.push_assistant_delta(&delta);
                    collector.assistant_chunk_batch.push(&delta);
                    if let Some(sink) = collector.output_sink.as_deref_mut()
                        && let Err(error) = sink.output_event(OutputEvent::AssistantDelta {
                            text: delta.clone(),
                        })
                    {
                        if let Err(persistence_error) = collector.assistant_chunk_batch.flush() {
                            collector
                                .session_persistence
                                .warn_once(collector.output_sink, &persistence_error)?;
                        }
                        return Err(error);
                    }
                    if let Err(error) = collector.assistant_chunk_batch.flush_if_full() {
                        collector
                            .session_persistence
                            .warn_once(collector.output_sink, &error)?;
                    }
                }
                ProviderEvent::Usage(usage) => {
                    if let Some(sink) = collector.output_sink.as_deref_mut()
                        && let Err(error) = sink.output_event(OutputEvent::ContextUsage {
                            current_tokens: usage_input_tokens(&usage),
                            max_tokens: collector.context_budget_max_tokens,
                            reasoning_tokens: usage
                                .reasoning_tokens
                                .and_then(|tokens| usize::try_from(tokens).ok()),
                        })
                    {
                        if let Err(persistence_error) = collector.assistant_chunk_batch.flush() {
                            collector
                                .session_persistence
                                .warn_once(collector.output_sink, &persistence_error)?;
                        }
                        return Err(error);
                    }
                    collector.output.usage = Some(usage);
                }
                ProviderEvent::ReasoningSummaryDelta(text) => {
                    if let Err(error) = collector.assistant_chunk_batch.flush() {
                        collector
                            .session_persistence
                            .warn_once(collector.output_sink, &error)?;
                    }
                    if let Some(sink) = collector.output_sink.as_deref_mut()
                        && let Err(error) = sink
                            .output_event(OutputEvent::ThinkingSummaryDelta { text: text.clone() })
                    {
                        return Err(error);
                    }
                }
                ProviderEvent::ReasoningSummaryComplete(text) => {
                    if let Err(error) = collector.assistant_chunk_batch.flush() {
                        collector
                            .session_persistence
                            .warn_once(collector.output_sink, &error)?;
                    }
                    if let Some(sink) = collector.output_sink.as_deref_mut()
                        && let Err(error) =
                            sink.output_event(OutputEvent::ThinkingSummaryComplete {
                                text: text.clone(),
                            })
                    {
                        return Err(error);
                    }
                    collector.session_persistence.try_record(
                        SessionEventKind::ReasoningSummary,
                        json!({"text": text}),
                        collector.output_sink,
                    )?;
                }
                ProviderEvent::ToolCall(call) => {
                    // Intentional ordering: flush text before tool processing; do not simplify unless equally ordered and faster.
                    if let Err(error) = collector.assistant_chunk_batch.flush() {
                        collector
                            .session_persistence
                            .warn_once(collector.output_sink, &error)?;
                    }
                    tool_calls.push(call);
                }
                ProviderEvent::ResponseItem(item) => {
                    collector.turn_state.push_response_item(item.clone());
                    if let Err(error) = collector.assistant_chunk_batch.flush() {
                        collector
                            .session_persistence
                            .warn_once(collector.output_sink, &error)?;
                    }
                    collector.session_persistence.try_record(
                        SessionEventKind::ProviderResponseItem,
                        json!({"item": item}),
                        collector.output_sink,
                    )?;
                }
                ProviderEvent::Done => {}
            }
            collector.cancellation.check()
        });
    collector.cancellation.check()?;
    if let Err(error) = stream_result {
        if let Err(persistence_error) = collector.assistant_chunk_batch.flush() {
            collector
                .session_persistence
                .warn_once(collector.output_sink, &persistence_error)?;
        }
        return Err(error);
    }
    Ok(tool_calls)
}
