use crate::{
    cancellation::{AgentCancellation, is_run_canceled},
    providers::{
        HttpRequest, HttpTransport, ProviderEvent,
        error::{
            ProviderError, ToolArgumentWhitespaceRunaway, invalid_response_error,
            provider_stream_trace_from_error, refused_error, retryable_provider_error,
        },
        transport::provider_stream_deadline_after,
    },
};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

const PROVIDER_STREAM_MAX_ATTEMPTS: usize = 3;
const RATE_LIMIT_RETRY_BACKOFFS: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(10),
    Duration::from_secs(20),
];
const RATE_LIMIT_MAX_ATTEMPTS: usize = RATE_LIMIT_RETRY_BACKOFFS.len() + 1;
// Never sleep longer than one minute automatically; larger server waits fail fast.
const PROVIDER_RETRY_MAX_WAIT: Duration = Duration::from_secs(60);

pub(super) const PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub(super) struct StreamAttemptError {
    pub(super) error: anyhow::Error,
    pub(super) made_semantic_progress: bool,
    pub(super) unsafe_recovery_progress: bool,
    pub(super) attempts_used: usize,
}

/// What the provider decided about the response before its stream failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TerminalDecision {
    /// The response was cut off. None of its calls runs, and no automatic request follows.
    Cutoff,
    /// The provider refused the request. Holds the diagnostic.
    Refused(String),
}

pub(super) trait ProviderStreamParser {
    fn push_chunk_outcome(
        &mut self,
        chunk: &str,
    ) -> anyhow::Result<crate::providers::stream::StreamParseOutcome>;

    fn finish(&mut self) -> anyhow::Result<Vec<ProviderEvent>>;

    fn take_pending_error(&mut self) -> Option<anyhow::Error> {
        None
    }

    /// Text that is still held back when the response ends early.
    fn take_held_text(&mut self) -> Vec<ProviderEvent> {
        Vec::new()
    }

    fn response_model(&self) -> Option<String> {
        None
    }

    /// A cut or a refusal that the provider sent. It outlives a later stream failure.
    fn terminal_decision(&self) -> Option<TerminalDecision> {
        None
    }
}

impl ProviderStreamParser for crate::providers::stream::StreamParser {
    fn push_chunk_outcome(
        &mut self,
        chunk: &str,
    ) -> anyhow::Result<crate::providers::stream::StreamParseOutcome> {
        self.push_chunk_outcome(chunk)
    }

    fn finish(&mut self) -> anyhow::Result<Vec<ProviderEvent>> {
        self.finish()
    }

    fn take_pending_error(&mut self) -> Option<anyhow::Error> {
        self.take_pending_error()
    }

    fn take_held_text(&mut self) -> Vec<ProviderEvent> {
        self.take_held_text()
    }

    fn response_model(&self) -> Option<String> {
        crate::providers::stream::StreamParser::response_model(self)
    }

    fn terminal_decision(&self) -> Option<TerminalDecision> {
        self.is_cut_off().then_some(TerminalDecision::Cutoff)
    }
}

pub(super) fn stream_with_transport_parser<T: HttpTransport, P: ProviderStreamParser>(
    transport: &T,
    http_request: HttpRequest,
    cancellation: &AgentCancellation,
    semantic_progress_timeout: Duration,
    parser_factory: impl FnMut() -> P,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    stream_with_transport_attempt_result_with_parser::<T, P>(
        transport,
        http_request,
        cancellation,
        semantic_progress_timeout,
        parser_factory,
        on_event,
    )
    .map_err(|attempt_error| attempt_error.error)
}

pub(super) fn stream_with_transport_attempt_result<T: HttpTransport>(
    transport: &T,
    http_request: HttpRequest,
    cancellation: &AgentCancellation,
    semantic_progress_timeout: Duration,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> Result<(), StreamAttemptError> {
    stream_with_transport_attempt_result_with_attempt_offset(
        transport,
        http_request,
        cancellation,
        semantic_progress_timeout,
        0,
        on_event,
    )
}

pub(super) fn stream_with_transport_attempt_result_with_attempt_offset<T: HttpTransport>(
    transport: &T,
    http_request: HttpRequest,
    cancellation: &AgentCancellation,
    semantic_progress_timeout: Duration,
    attempt_offset: usize,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> Result<(), StreamAttemptError> {
    stream_with_transport_attempt_result_with_parser_and_sleep::<
        T,
        crate::providers::stream::StreamParser,
        _,
    >(
        transport,
        http_request,
        cancellation,
        semantic_progress_timeout,
        crate::providers::stream::StreamParser::default,
        attempt_offset,
        on_event,
        &mut sleep_cancellable,
    )
}

fn stream_with_transport_attempt_result_with_parser<T: HttpTransport, P: ProviderStreamParser>(
    transport: &T,
    http_request: HttpRequest,
    cancellation: &AgentCancellation,
    semantic_progress_timeout: Duration,
    parser_factory: impl FnMut() -> P,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> Result<(), StreamAttemptError> {
    let mut sleep = sleep_cancellable;
    stream_with_transport_attempt_result_with_parser_and_sleep::<T, P, _>(
        transport,
        http_request,
        cancellation,
        semantic_progress_timeout,
        parser_factory,
        0,
        on_event,
        &mut sleep,
    )
}

#[expect(clippy::too_many_arguments)]
fn stream_with_transport_attempt_result_with_parser_and_sleep<
    T: HttpTransport,
    P: ProviderStreamParser,
    S: FnMut(Duration, &AgentCancellation) -> anyhow::Result<()>,
>(
    transport: &T,
    http_request: HttpRequest,
    cancellation: &AgentCancellation,
    semantic_progress_timeout: Duration,
    mut parser_factory: impl FnMut() -> P,
    attempt_offset: usize,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    sleep: &mut S,
) -> Result<(), StreamAttemptError> {
    let mut last_retryable_error = None;
    for local_attempt in 1..=RATE_LIMIT_MAX_ATTEMPTS {
        let attempt = attempt_offset + local_attempt;
        if let Err(error) = cancellation.check() {
            return Err(StreamAttemptError {
                error,
                made_semantic_progress: false,
                unsafe_recovery_progress: false,
                attempts_used: local_attempt,
            });
        }
        let mut parser = parser_factory();
        match stream_attempt(
            transport,
            http_request.clone(),
            cancellation,
            semantic_progress_timeout,
            &mut parser,
            on_event,
            attempt,
        ) {
            Ok(()) => return Ok(()),
            Err(attempt_error)
                if !attempt_error.made_semantic_progress
                    && retryable_provider_error(&attempt_error.error) =>
            {
                let backoff = provider_retry_backoff_for(&attempt_error.error, local_attempt);
                let backoff = match backoff {
                    Ok(Some(backoff)) => backoff,
                    result => {
                        let error = match result {
                            Err(limit_error) => attempt_error.error.context(limit_error),
                            _ => attempt_error.error,
                        };
                        let detail = error.to_string();
                        return Err(StreamAttemptError {
                            error: error.context(format!(
                                "provider request failed after {attempt} attempts: {detail}"
                            )),
                            made_semantic_progress: false,
                            unsafe_recovery_progress: false,
                            attempts_used: local_attempt,
                        });
                    }
                };
                last_retryable_error = Some(attempt_error.error);
                if let Err(error) = sleep(backoff, cancellation) {
                    return Err(StreamAttemptError {
                        error,
                        made_semantic_progress: false,
                        unsafe_recovery_progress: false,
                        attempts_used: local_attempt,
                    });
                }
            }
            Err(mut attempt_error) => {
                attempt_error.attempts_used = local_attempt;
                return Err(attempt_error);
            }
        }
    }
    let error =
        last_retryable_error.unwrap_or_else(|| anyhow::anyhow!("unknown provider retry failure"));
    let detail = error.to_string();
    Err(StreamAttemptError {
        error: error.context(format!(
            "provider request failed after {attempt_offset} + {RATE_LIMIT_MAX_ATTEMPTS} attempts: {detail}"
        )),
        made_semantic_progress: false,
        unsafe_recovery_progress: false,
        attempts_used: RATE_LIMIT_MAX_ATTEMPTS,
    })
}

fn stream_attempt<T: HttpTransport, P: ProviderStreamParser>(
    transport: &T,
    http_request: HttpRequest,
    cancellation: &AgentCancellation,
    semantic_progress_timeout: Duration,
    parser: &mut P,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    attempt: usize,
) -> Result<(), StreamAttemptError> {
    let mut made_semantic_progress = false;
    let mut last_semantic_progress = Instant::now();
    let mut unsafe_recovery_progress = false;
    let semantic_deadline =
        AtomicU64::new(provider_stream_deadline_after(semantic_progress_timeout));
    let is_responses = http_request.url.contains("/responses");
    let requested_model = http_request
        .body
        .get("model")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("unknown")
        .to_string();
    let provider = if http_request.url.contains("chatgpt.com") {
        "openai-codex"
    } else {
        "openai-compatible"
    };
    let mut request_id = None;
    let mut attempt_events = AttemptEventBuffer::default();
    let stream_result = transport.stream_json_cancellable_with_response_metadata(
        http_request,
        cancellation,
        &semantic_deadline,
        &mut |metadata| request_id = metadata.request_id,
        &mut |chunk| {
            cancellation.check()?;
            let outcome = parser.push_chunk_outcome(chunk)?;
            unsafe_recovery_progress |= outcome.unsafe_recovery_progress;
            if outcome.semantic_progress {
                made_semantic_progress = true;
                last_semantic_progress = Instant::now();
                semantic_deadline.store(
                    provider_stream_deadline_after(semantic_progress_timeout),
                    Ordering::SeqCst,
                );
            } else if last_semantic_progress.elapsed() >= semantic_progress_timeout {
                return Err(ProviderError::stream_terminal(
                    "provider stream no semantic progress before timeout",
                )
                .into());
            }
            for event in outcome.events {
                attempt_events.forward(event, on_event)?;
                cancellation.check()?;
            }
            if let Some(error) = parser.take_pending_error() {
                return Err(error);
            }
            cancellation.check()?;
            Ok(())
        },
    );
    let finished = match stream_result {
        Ok(()) => parser.finish(),
        Err(error) => {
            // A parser can reject the first chunk before returning its progress flags.
            // The detector itself proves partial tool arguments, never a safe transport retry.
            if error
                .downcast_ref::<ToolArgumentWhitespaceRunaway>()
                .is_some()
            {
                made_semantic_progress = true;
                unsafe_recovery_progress = true;
            }
            Err(error)
        }
    };
    let finish_events = match finished {
        Ok(events) => events,
        // The cut ends the response as it would have: its text is shown, and none of its calls
        // runs.
        Err(error) if decided_end(parser, &error) == Some(TerminalDecision::Cutoff) => {
            let mut events = parser.take_held_text();
            events.push(ProviderEvent::Cutoff);
            if attempt_events.pending_done_count == 0 {
                events.push(ProviderEvent::Done);
            }
            events
        }
        Err(error) => {
            // A refusal replaces the late failure: its cause must not make the attempt retried.
            let error = match decided_end(parser, &error) {
                Some(TerminalDecision::Refused(diagnostic)) => {
                    ProviderError::refused(format!("{diagnostic}; the stream then failed: {error}"))
                        .into()
                }
                _ => error,
            };
            forward_held_text(
                parser,
                &mut attempt_events,
                on_event,
                made_semantic_progress,
                unsafe_recovery_progress,
            )?;
            let error =
                incomplete_stream_error(error, made_semantic_progress, unsafe_recovery_progress);
            attempt_events.discard();
            if is_responses {
                emit_response_identity(
                    on_event,
                    response_identity(
                        provider,
                        attempt,
                        &requested_model,
                        parser.response_model(),
                        request_id,
                        "error",
                    ),
                    made_semantic_progress,
                    unsafe_recovery_progress,
                )?;
            }
            return Err(StreamAttemptError {
                error,
                made_semantic_progress,
                unsafe_recovery_progress,
                attempts_used: 1,
            });
        }
    };
    made_semantic_progress |= finish_events
        .iter()
        .any(crate::providers::stream::is_semantic_progress_event);
    for event in finish_events {
        attempt_events
            .forward(event, on_event)
            .map_err(|error| StreamAttemptError {
                error,
                made_semantic_progress,
                unsafe_recovery_progress,
                attempts_used: 1,
            })?;
    }
    if let Err(error) = cancellation.check() {
        attempt_events.discard();
        return Err(StreamAttemptError {
            error,
            made_semantic_progress,
            unsafe_recovery_progress,
            attempts_used: 1,
        });
    }
    attempt_events
        .emit_success(on_event, cancellation)
        .map_err(|error| StreamAttemptError {
            error,
            made_semantic_progress,
            unsafe_recovery_progress,
            attempts_used: 1,
        })?;
    if is_responses {
        emit_response_identity(
            on_event,
            response_identity(
                provider,
                attempt,
                &requested_model,
                parser.response_model(),
                request_id,
                "success",
            ),
            made_semantic_progress,
            unsafe_recovery_progress,
        )?;
    }
    Ok(())
}

#[derive(Default)]
struct AttemptEventBuffer {
    service_tier: Option<String>,
    pending_done_count: usize,
}

impl AttemptEventBuffer {
    fn forward(
        &mut self,
        event: ProviderEvent,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        match event {
            ProviderEvent::ServiceTier(tier) => {
                self.service_tier = Some(tier);
                Ok(())
            }
            ProviderEvent::Done => {
                self.pending_done_count = self.pending_done_count.saturating_add(1);
                Ok(())
            }
            event => on_event(event),
        }
    }

    fn emit_success(
        &mut self,
        on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<()> {
        if let Some(tier) = self.service_tier.take() {
            on_event(ProviderEvent::ServiceTier(tier))?;
            cancellation.check()?;
        }
        let pending_done_count = std::mem::take(&mut self.pending_done_count);
        for _ in 0..pending_done_count {
            on_event(ProviderEvent::Done)?;
            cancellation.check()?;
        }
        Ok(())
    }

    fn discard(&mut self) {
        self.service_tier = None;
        self.pending_done_count = 0;
    }
}

fn response_identity(
    provider: &str,
    attempt: usize,
    requested_model: &str,
    provider_response_model: Option<String>,
    request_id: Option<String>,
    outcome: &str,
) -> crate::providers::error::ResponseAttemptIdentity {
    crate::providers::error::ResponseAttemptIdentity {
        schema_version: 1,
        provider: provider.to_string(),
        attempt,
        requested_model: crate::providers::error::bounded_response_identity_string(requested_model),
        provider_response_model: provider_response_model
            .map(|value| crate::providers::error::bounded_response_identity_string(&value)),
        request_id: request_id
            .map(|value| crate::providers::error::bounded_response_identity_string(&value)),
        outcome: crate::providers::error::bounded_response_identity_string(outcome),
        cache: None,
    }
}

fn emit_response_identity(
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    identity: crate::providers::error::ResponseAttemptIdentity,
    made_semantic_progress: bool,
    unsafe_recovery_progress: bool,
) -> Result<(), StreamAttemptError> {
    on_event(ProviderEvent::ResponseIdentity(identity)).map_err(|error| StreamAttemptError {
        error,
        made_semantic_progress,
        unsafe_recovery_progress,
        attempts_used: 1,
    })
}

/// Text that waited for the end of a possible reasoning part was parsed. A response that ends early
/// shows it as partial output, as its end would have. Calls in it are never released. Without
/// progress the attempt can be retried, so the text is dropped with it and never shown twice.
fn forward_held_text<P: ProviderStreamParser>(
    parser: &mut P,
    attempt_events: &mut AttemptEventBuffer,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
    made_semantic_progress: bool,
    unsafe_recovery_progress: bool,
) -> Result<(), StreamAttemptError> {
    if !made_semantic_progress {
        let _ = parser.take_held_text();
        return Ok(());
    }
    for event in parser.take_held_text() {
        attempt_events
            .forward(event, on_event)
            .map_err(|error| StreamAttemptError {
                error,
                made_semantic_progress,
                unsafe_recovery_progress,
                attempts_used: 1,
            })?;
    }
    Ok(())
}

/// A cut or a refusal that the provider sent before its stream failed decides the response. A
/// later read or parse failure cannot make it a broken stream that is continued. A cancellation
/// and an invalid answer still fail it.
fn decided_end<P: ProviderStreamParser>(
    parser: &P,
    error: &anyhow::Error,
) -> Option<TerminalDecision> {
    if is_run_canceled(error) || invalid_response_error(error) || refused_error(error) {
        return None;
    }
    parser.terminal_decision()
}

fn incomplete_stream_error(
    error: anyhow::Error,
    made_semantic_progress: bool,
    unsafe_recovery_progress: bool,
) -> anyhow::Error {
    // A refusal and an invalid answer are the provider's own answer, not a broken stream.
    if !made_semantic_progress
        || is_run_canceled(&error)
        || contains_actionable_provider_error(&error)
        || invalid_response_error(&error)
        || refused_error(&error)
    {
        return error;
    }
    let stream_trace = provider_stream_trace_from_error(&error);
    let unsafe_suffix = if unsafe_recovery_progress {
        "; unsafe tool-call progress observed"
    } else {
        ""
    };
    let mut wrapped = ProviderError::stream_failed_incomplete(format!(
        "provider stream ended prematurely after partial response; response is incomplete: {error}{unsafe_suffix}"
    ));
    if let Some(trace) = stream_trace {
        wrapped = wrapped.with_stream_trace(trace);
    }
    error.context(wrapped)
}

fn contains_actionable_provider_error(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<ProviderError>()
        .and_then(ProviderError::http_status_code)
        .is_some()
}

pub(super) fn sleep_cancellable(
    duration: Duration,
    cancellation: &AgentCancellation,
) -> anyhow::Result<()> {
    const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(25);
    let start = Instant::now();
    loop {
        cancellation.check()?;
        let elapsed = start.elapsed();
        if elapsed >= duration {
            return Ok(());
        }
        std::thread::sleep(duration.saturating_sub(elapsed).min(CANCEL_POLL_INTERVAL));
    }
}

fn provider_retry_backoff_for(
    error: &anyhow::Error,
    attempt: usize,
) -> anyhow::Result<Option<Duration>> {
    if !retryable_provider_error(error) {
        return Ok(None);
    }
    let provider_error = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<ProviderError>());
    let server_wait = provider_error.and_then(ProviderError::retry_after);
    if let Some(wait) = server_wait
        && wait > PROVIDER_RETRY_MAX_WAIT
    {
        anyhow::bail!(
            "provider asked to retry after {}s; exceeds {}s automatic retry limit",
            wait.as_secs_f64(),
            PROVIDER_RETRY_MAX_WAIT.as_secs()
        );
    }
    let scheduled = if provider_error.is_some_and(ProviderError::is_rate_limited_or_overloaded) {
        attempt
            .checked_sub(1)
            .and_then(|index| RATE_LIMIT_RETRY_BACKOFFS.get(index))
            .copied()
    } else {
        (attempt < PROVIDER_STREAM_MAX_ATTEMPTS).then(|| provider_retry_backoff(attempt))
    };
    Ok(scheduled.map(|wait| server_wait.unwrap_or(wait)))
}

static RETRY_JITTER_COUNTER: AtomicU64 = AtomicU64::new(0);

fn provider_retry_backoff(attempt: usize) -> Duration {
    let base_ms: u64 = match attempt {
        1 => 250,
        _ => 750,
    };
    let bound_ms = base_ms / 5;
    let span = bound_ms.saturating_mul(2).saturating_add(1);
    let offset =
        (RETRY_JITTER_COUNTER.fetch_add(1, Ordering::Relaxed) % span) as i64 - bound_ms as i64;
    Duration::from_millis((base_ms as i64 + offset).max(1) as u64)
}
