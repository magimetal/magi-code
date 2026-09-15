use crate::{
    agent::ttsr::TtsrInterrupted,
    cancellation::{AgentCancellation, is_run_canceled},
    providers::{
        HttpRequest, HttpTransport, ProviderEvent,
        error::{ProviderError, provider_stream_trace_from_error, retryable_provider_error},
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

#[cfg(not(test))]
pub(super) const PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT: Duration = Duration::from_secs(60);
#[cfg(test)]
pub(super) const PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT: Duration = Duration::from_millis(10);

#[derive(Debug)]
pub(super) struct StreamAttemptError {
    pub(super) error: anyhow::Error,
    pub(super) made_semantic_progress: bool,
    pub(super) unsafe_recovery_progress: bool,
    pub(super) attempts_used: usize,
}

pub(super) trait ProviderStreamParser {
    fn push_chunk_outcome(
        &mut self,
        chunk: &str,
    ) -> anyhow::Result<crate::providers::stream::StreamParseOutcome>;

    fn finish(&mut self) -> anyhow::Result<Vec<ProviderEvent>>;

    fn response_model(&self) -> Option<String> {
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
    fn response_model(&self) -> Option<String> {
        crate::providers::stream::StreamParser::response_model(self)
    }
}

#[cfg(test)]
pub(super) fn stream_with_transport<T: HttpTransport>(
    transport: &T,
    http_request: HttpRequest,
    cancellation: &AgentCancellation,
    semantic_progress_timeout: Duration,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    stream_with_transport_parser(
        transport,
        http_request,
        cancellation,
        semantic_progress_timeout,
        crate::providers::stream::StreamParser::default,
        on_event,
    )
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

#[allow(clippy::too_many_arguments)]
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
                let Some(backoff) = provider_retry_backoff_for(&attempt_error.error, local_attempt)
                else {
                    let error = attempt_error.error;
                    let detail = error.to_string();
                    return Err(StreamAttemptError {
                        error: error.context(format!(
                            "provider request failed after {attempt} attempts: {detail}"
                        )),
                        made_semantic_progress: false,
                        unsafe_recovery_progress: false,
                        attempts_used: local_attempt,
                    });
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
            cancellation.check()?;
            Ok(())
        },
    );
    if let Err(error) = stream_result {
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
    let finish_events = match parser.finish() {
        Ok(events) => events,
        Err(error) => {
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

fn incomplete_stream_error(
    error: anyhow::Error,
    made_semantic_progress: bool,
    unsafe_recovery_progress: bool,
) -> anyhow::Error {
    if !made_semantic_progress
        || is_run_canceled(&error)
        || contains_actionable_provider_error(&error)
    {
        return error;
    }
    if error.chain().any(|cause| cause.is::<TtsrInterrupted>()) {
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
    wrapped.into()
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

fn provider_retry_backoff_for(error: &anyhow::Error, attempt: usize) -> Option<Duration> {
    if !retryable_provider_error(error) {
        return None;
    }
    if is_rate_limited(error) {
        return RATE_LIMIT_RETRY_BACKOFFS
            .get(attempt.checked_sub(1)?)
            .copied();
    }
    (attempt < PROVIDER_STREAM_MAX_ATTEMPTS).then(|| provider_retry_backoff(attempt))
}

fn is_rate_limited(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<ProviderError>()
        .and_then(ProviderError::http_status_code)
        == Some(429)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{
        error::{
            ProviderStreamTrace, ProviderStreamTracePendingTool, provider_stream_trace_from_error,
        },
        stream::StreamParseOutcome,
    };
    use serde_json::{Value, json};
    use std::{
        collections::{BTreeMap, VecDeque},
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, AtomicU64, Ordering},
        },
    };

    #[derive(Default)]
    struct ProgressParser;

    impl ProviderStreamParser for ProgressParser {
        fn push_chunk_outcome(&mut self, _chunk: &str) -> anyhow::Result<StreamParseOutcome> {
            Ok(StreamParseOutcome {
                events: vec![ProviderEvent::TextDelta("partial".to_string())],
                semantic_progress: true,
                unsafe_recovery_progress: false,
            })
        }

        fn finish(&mut self) -> anyhow::Result<Vec<ProviderEvent>> {
            Ok(Vec::new())
        }
    }

    struct ErrorAfterChunkTransport;

    impl HttpTransport for ErrorAfterChunkTransport {
        fn stream_json(
            &self,
            request: HttpRequest,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            // ponytail: test transport delegates cancellable path; cancellation ceiling is before scripted chunk.
            self.stream_json_cancellable(request, &AgentCancellation::default(), on_chunk)
        }

        fn stream_json_cancellable(
            &self,
            _request: HttpRequest,
            cancellation: &AgentCancellation,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            cancellation.check()?;
            on_chunk("data")?;
            Err(ProviderError::transport("connection reset").into())
        }
        fn stream_json_cancellable_with_semantic_deadline(
            &self,
            request: HttpRequest,
            cancellation: &AgentCancellation,
            _semantic_deadline: &std::sync::atomic::AtomicU64,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.stream_json_cancellable(request, cancellation, on_chunk)
        }
    }

    struct HttpStatusAfterChunkTransport;

    impl HttpTransport for HttpStatusAfterChunkTransport {
        fn stream_json(
            &self,
            request: HttpRequest,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            // ponytail: test transport delegates cancellable path; cancellation ceiling is before scripted chunk.
            self.stream_json_cancellable(request, &AgentCancellation::default(), on_chunk)
        }

        fn stream_json_cancellable(
            &self,
            _request: HttpRequest,
            cancellation: &AgentCancellation,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            cancellation.check()?;
            on_chunk("data")?;
            Err(ProviderError::http_status(
                401,
                format!(
                    "provider request failed for {} with status 401 Unauthorized: {}",
                    crate::providers::CODEX_RESPONSES_URL,
                    crate::providers::error::CODEX_SESSION_EXPIRED_MESSAGE
                ),
            )
            .into())
        }
        fn stream_json_cancellable_with_semantic_deadline(
            &self,
            request: HttpRequest,
            cancellation: &AgentCancellation,
            _semantic_deadline: &std::sync::atomic::AtomicU64,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.stream_json_cancellable(request, cancellation, on_chunk)
        }
    }

    #[derive(Default)]
    struct UnsafeProgressParser;

    impl ProviderStreamParser for UnsafeProgressParser {
        fn push_chunk_outcome(&mut self, _chunk: &str) -> anyhow::Result<StreamParseOutcome> {
            Ok(StreamParseOutcome {
                events: Vec::new(),
                semantic_progress: true,
                unsafe_recovery_progress: true,
            })
        }

        fn finish(&mut self) -> anyhow::Result<Vec<ProviderEvent>> {
            Ok(Vec::new())
        }
    }

    struct ErrorAfterUnsafeProgressTransport;

    impl HttpTransport for ErrorAfterUnsafeProgressTransport {
        fn stream_json(
            &self,
            request: HttpRequest,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.stream_json_cancellable(request, &AgentCancellation::default(), on_chunk)
        }

        fn stream_json_cancellable(
            &self,
            _request: HttpRequest,
            cancellation: &AgentCancellation,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            cancellation.check()?;
            on_chunk("data")?;
            Err(ProviderError::transport("connection reset").into())
        }
        fn stream_json_cancellable_with_semantic_deadline(
            &self,
            request: HttpRequest,
            cancellation: &AgentCancellation,
            _semantic_deadline: &std::sync::atomic::AtomicU64,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.stream_json_cancellable(request, cancellation, on_chunk)
        }
    }

    struct ImmediateErrorTransport;

    impl HttpTransport for ImmediateErrorTransport {
        fn stream_json(
            &self,
            request: HttpRequest,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            // ponytail: test transport delegates cancellable path; cancellation ceiling is before scripted error.
            self.stream_json_cancellable(request, &AgentCancellation::default(), on_chunk)
        }

        fn stream_json_cancellable(
            &self,
            _request: HttpRequest,
            cancellation: &AgentCancellation,
            _on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            cancellation.check()?;
            anyhow::bail!("connection reset")
        }
        fn stream_json_cancellable_with_semantic_deadline(
            &self,
            request: HttpRequest,
            cancellation: &AgentCancellation,
            _semantic_deadline: &std::sync::atomic::AtomicU64,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.stream_json_cancellable(request, cancellation, on_chunk)
        }
    }

    enum ScriptStep {
        RateLimit,
        TierThenRateLimit(&'static str),
        Done,
        TierAndDone(&'static str),
        Chunk(&'static str),
    }

    struct ScriptedTransport {
        steps: Mutex<VecDeque<ScriptStep>>,
        attempts: Arc<Mutex<usize>>,
        request_bodies: Arc<Mutex<Vec<String>>>,
    }

    impl ScriptedTransport {
        fn new(steps: Vec<ScriptStep>) -> Self {
            Self {
                steps: Mutex::new(steps.into()),
                attempts: Arc::new(Mutex::new(0)),
                request_bodies: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn attempts_handle(&self) -> Arc<Mutex<usize>> {
            Arc::clone(&self.attempts)
        }

        fn request_bodies_handle(&self) -> Arc<Mutex<Vec<String>>> {
            Arc::clone(&self.request_bodies)
        }
    }

    impl HttpTransport for ScriptedTransport {
        fn stream_json(
            &self,
            request: HttpRequest,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            // ponytail: test transport delegates cancellable path; cancellation ceiling is before scripted step.
            self.stream_json_cancellable(request, &AgentCancellation::default(), on_chunk)
        }

        fn stream_json_cancellable(
            &self,
            request: HttpRequest,
            cancellation: &AgentCancellation,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            cancellation.check()?;
            *self.attempts.lock().unwrap() += 1;
            self.request_bodies
                .lock()
                .unwrap()
                .push(serde_json::to_string(request.body.as_ref()).unwrap());
            match self.steps.lock().unwrap().pop_front().unwrap() {
                ScriptStep::RateLimit => Err(rate_limit_error()),
                ScriptStep::TierThenRateLimit(tier) => {
                    let chunk = format!("data: {{\"service_tier\":\"{tier}\"}}\n\n");
                    on_chunk(&chunk)?;
                    Err(rate_limit_error())
                }
                ScriptStep::Done => on_chunk("data: [DONE]\n\n"),
                ScriptStep::Chunk(chunk) => on_chunk(chunk),
                ScriptStep::TierAndDone(tier) => {
                    let chunk =
                        format!("data: {{\"service_tier\":\"{tier}\"}}\n\ndata: [DONE]\n\n");
                    on_chunk(&chunk)
                }
            }
        }
        fn stream_json_cancellable_with_semantic_deadline(
            &self,
            request: HttpRequest,
            cancellation: &AgentCancellation,
            _semantic_deadline: &std::sync::atomic::AtomicU64,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.stream_json_cancellable(request, cancellation, on_chunk)
        }
    }

    struct SingleChunkTransport;

    impl HttpTransport for SingleChunkTransport {
        fn stream_json(
            &self,
            request: HttpRequest,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.stream_json_cancellable(request, &AgentCancellation::default(), on_chunk)
        }

        fn stream_json_cancellable(
            &self,
            _request: HttpRequest,
            cancellation: &AgentCancellation,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            cancellation.check()?;
            on_chunk("data")
        }
        fn stream_json_cancellable_with_semantic_deadline(
            &self,
            request: HttpRequest,
            cancellation: &AgentCancellation,
            _semantic_deadline: &std::sync::atomic::AtomicU64,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.stream_json_cancellable(request, cancellation, on_chunk)
        }
    }

    struct SemanticProgressResetTransport;

    impl HttpTransport for SemanticProgressResetTransport {
        fn stream_json(
            &self,
            request: HttpRequest,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.stream_json_cancellable(request, &AgentCancellation::default(), on_chunk)
        }

        fn stream_json_cancellable(
            &self,
            request: HttpRequest,
            cancellation: &AgentCancellation,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            self.stream_json_cancellable_with_semantic_deadline(
                request,
                cancellation,
                &AtomicU64::new(0),
                on_chunk,
            )
        }

        fn stream_json_cancellable_with_semantic_deadline(
            &self,
            _request: HttpRequest,
            cancellation: &AgentCancellation,
            semantic_deadline: &AtomicU64,
            on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            cancellation.check()?;
            let original_deadline = semantic_deadline.load(Ordering::SeqCst);
            assert!(original_deadline > 0);

            let expired_deadline = expired_semantic_deadline();
            assert_expired_semantic_deadline(expired_deadline);
            semantic_deadline.store(expired_deadline, Ordering::SeqCst);
            on_chunk("first")?;
            let refreshed_deadline = semantic_deadline.load(Ordering::SeqCst);
            assert!(
                refreshed_deadline > expired_deadline,
                "semantic progress did not reset an expired deadline"
            );

            cancellation.check()?;
            let expired_deadline = expired_semantic_deadline();
            assert_expired_semantic_deadline(expired_deadline);
            semantic_deadline.store(expired_deadline, Ordering::SeqCst);
            on_chunk("second")?;
            let second_deadline = semantic_deadline.load(Ordering::SeqCst);
            assert!(
                second_deadline > expired_deadline,
                "second semantic progress did not reset an expired deadline"
            );

            let expired_deadline = expired_semantic_deadline();
            assert_expired_semantic_deadline(expired_deadline);
            semantic_deadline.store(expired_deadline, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(35));
            cancellation.check()?;
            on_chunk("third")
        }
    }

    fn expired_semantic_deadline() -> u64 {
        loop {
            let now = super::super::transport::provider_stream_deadline_after(Duration::ZERO);
            if now > 1 {
                let deadline = now - 1;
                assert_expired_semantic_deadline(deadline);
                return deadline;
            }
            std::thread::yield_now();
        }
    }

    fn assert_expired_semantic_deadline(deadline: u64) {
        assert!(deadline > 0, "synthetic deadline must be positive");
        assert!(
            deadline < super::super::transport::provider_stream_deadline_after(Duration::ZERO),
            "synthetic deadline must already be expired"
        );
    }

    #[derive(Default)]
    struct ExpiringProgressParser {
        chunks: usize,
    }

    impl ProviderStreamParser for ExpiringProgressParser {
        fn push_chunk_outcome(&mut self, _chunk: &str) -> anyhow::Result<StreamParseOutcome> {
            self.chunks += 1;
            Ok(StreamParseOutcome {
                events: vec![ProviderEvent::TextDelta("partial".to_string())],
                semantic_progress: self.chunks < 3,
                unsafe_recovery_progress: false,
            })
        }

        fn finish(&mut self) -> anyhow::Result<Vec<ProviderEvent>> {
            Ok(Vec::new())
        }
    }

    #[derive(Clone)]
    struct RecordingParser {
        used: Arc<AtomicBool>,
    }

    impl Default for RecordingParser {
        fn default() -> Self {
            Self {
                used: Arc::new(AtomicBool::new(false)),
            }
        }
    }

    impl ProviderStreamParser for RecordingParser {
        fn push_chunk_outcome(&mut self, _chunk: &str) -> anyhow::Result<StreamParseOutcome> {
            self.used.store(true, Ordering::SeqCst);
            Ok(StreamParseOutcome {
                events: vec![ProviderEvent::Done],
                semantic_progress: true,
                unsafe_recovery_progress: false,
            })
        }

        fn finish(&mut self) -> anyhow::Result<Vec<ProviderEvent>> {
            Ok(Vec::new())
        }
    }

    fn request() -> HttpRequest {
        HttpRequest {
            method: "POST".to_string(),
            url: "https://provider.test/v1/chat/completions".to_string(),
            headers: BTreeMap::new(),
            body: Arc::new(Value::Null),
        }
    }

    fn rate_limit_error() -> anyhow::Error {
        ProviderError::http_status(429, "rate limit").into()
    }

    fn status_error(status: u16) -> anyhow::Error {
        ProviderError::http_status(status, format!("http {status}")).into()
    }

    #[derive(Default)]
    struct TraceErrorParser;

    impl ProviderStreamParser for TraceErrorParser {
        fn push_chunk_outcome(&mut self, _chunk: &str) -> anyhow::Result<StreamParseOutcome> {
            Ok(StreamParseOutcome {
                events: vec![ProviderEvent::TextDelta("partial".to_string())],
                semantic_progress: true,
                unsafe_recovery_progress: true,
            })
        }

        fn finish(&mut self) -> anyhow::Result<Vec<ProviderEvent>> {
            Err(ProviderError::stream_terminal("traced terminal")
                .with_stream_trace(test_trace())
                .into())
        }
    }

    fn test_trace() -> ProviderStreamTrace {
        ProviderStreamTrace {
            schema_version: 1,
            provider: "anthropic".to_string(),
            failure_context: "message_stop".to_string(),
            message_delta_stop_reason: Some("tool_use".to_string()),
            recent_events: Vec::new(),
            pending_tool_count: 1,
            pending_tools_truncated: false,
            pending_tools: vec![ProviderStreamTracePendingTool {
                index: 1,
                id: "toolu_1".to_string(),
                name: "read".to_string(),
                argument_bytes: 13,
                argument_sha256: "a".repeat(64),
            }],
        }
    }

    #[test]
    fn incomplete_stream_error_preserves_provider_stream_trace() {
        let attempt_error = stream_with_transport_attempt_result_with_parser::<
            SingleChunkTransport,
            TraceErrorParser,
        >(
            &SingleChunkTransport,
            request(),
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            || TraceErrorParser,
            &mut |_| Ok(()),
        )
        .unwrap_err();

        assert!(attempt_error.made_semantic_progress);
        assert!(attempt_error.unsafe_recovery_progress);
        assert_eq!(
            provider_stream_trace_from_error(&attempt_error.error),
            Some(test_trace())
        );
        assert!(
            attempt_error
                .error
                .to_string()
                .contains("unsafe tool-call progress")
        );
    }

    #[test]
    fn rate_limit_retry_backoff_uses_progressive_schedule() {
        assert_eq!(
            provider_retry_backoff_for(&rate_limit_error(), 1),
            Some(Duration::from_secs(2))
        );
        assert_eq!(
            provider_retry_backoff_for(&rate_limit_error(), 2),
            Some(Duration::from_secs(10))
        );
        assert_eq!(
            provider_retry_backoff_for(&rate_limit_error(), 3),
            Some(Duration::from_secs(20))
        );
        assert_eq!(provider_retry_backoff_for(&rate_limit_error(), 4), None);
    }

    #[test]
    fn non_rate_limit_retry_backoff_preserves_existing_schedule() {
        for attempt in [1, 2] {
            let backoff = provider_retry_backoff_for(&status_error(503), attempt).unwrap();
            let range = if attempt == 1 {
                Duration::from_millis(200)..=Duration::from_millis(300)
            } else {
                Duration::from_millis(600)..=Duration::from_millis(900)
            };
            assert!(range.contains(&backoff), "{backoff:?}");
        }
        assert_eq!(provider_retry_backoff_for(&status_error(503), 3), None);
    }

    #[test]
    fn non_retryable_status_has_no_retry_backoff() {
        assert_eq!(provider_retry_backoff_for(&status_error(401), 1), None);
    }

    #[test]
    fn rate_limit_retries_three_times_with_progressive_backoff_before_success() {
        let transport = ScriptedTransport::new(vec![
            ScriptStep::RateLimit,
            ScriptStep::RateLimit,
            ScriptStep::RateLimit,
            ScriptStep::Done,
        ]);
        let attempts = transport.attempts_handle();
        let request_bodies = transport.request_bodies_handle();
        let body = json!({
            "model": "model-a",
            "messages": [{"role": "user", "content": "界".repeat(16_384)}],
            "stream": true
        });
        let expected_body = serde_json::to_string(&body).unwrap();
        let mut http_request = request();
        http_request.body = Arc::new(body);
        let mut sleeps = Vec::new();
        let mut events = Vec::new();

        stream_with_transport_attempt_result_with_parser_and_sleep::<
            ScriptedTransport,
            crate::providers::stream::StreamParser,
            _,
        >(
            &transport,
            http_request,
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            crate::providers::stream::StreamParser::default,
            0,
            &mut |event| {
                events.push(event);
                Ok(())
            },
            &mut |duration, _| {
                sleeps.push(duration);
                Ok(())
            },
        )
        .unwrap();

        assert_eq!(*attempts.lock().unwrap(), 4);
        assert_eq!(
            sleeps,
            vec![
                Duration::from_secs(2),
                Duration::from_secs(10),
                Duration::from_secs(20)
            ]
        );
        assert_eq!(events, vec![ProviderEvent::Done]);
        assert_eq!(
            request_bodies.lock().unwrap().as_slice(),
            [
                expected_body.clone(),
                expected_body.clone(),
                expected_body.clone(),
                expected_body,
            ]
        );
    }

    #[test]
    fn retry_preserves_configured_gemma_inline_tool_parser() {
        let transport = ScriptedTransport::new(vec![
            ScriptStep::TierThenRateLimit("priority"),
            ScriptStep::Chunk(concat!(
                r#"data: {"choices":[{"delta":{"content":"<|tool_call>call:find{query:<|\"|>smoke_test<|\"|>}<tool_call|>"}}]}"#,
                "\n\n",
                "data: [DONE]\n\n"
            )),
        ]);
        let attempts = transport.attempts_handle();
        let mut events = Vec::new();
        let mut sleeps = Vec::new();

        stream_with_transport_attempt_result_with_parser_and_sleep(
            &transport,
            request(),
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            || {
                crate::providers::stream::StreamParser::for_provider_model(
                    "foundry-vllm",
                    "nvidia/diffusiongemma-26B-A4B-it-NVFP4",
                )
            },
            0,
            &mut |event| {
                events.push(event);
                Ok(())
            },
            &mut |duration, _| {
                sleeps.push(duration);
                Ok(())
            },
        )
        .unwrap();

        assert_eq!(*attempts.lock().unwrap(), 2);
        assert_eq!(sleeps, vec![Duration::from_secs(2)]);
        let calls = events
            .iter()
            .filter_map(|event| match event {
                ProviderEvent::ToolCall(call) => Some(call),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(calls.len(), 1, "{events:?}");
        assert_eq!(calls[0].id, "gemma_inline_1");
        assert_eq!(calls[0].name, "find");
        assert_eq!(
            calls[0].arguments,
            serde_json::json!({"query": "smoke_test"})
        );
        assert!(matches!(events.last(), Some(ProviderEvent::Done)));
        assert!(!events.iter().any(|event| matches!(
            event,
            ProviderEvent::TextDelta(_) | ProviderEvent::ServiceTier(_)
        )));
    }

    #[test]
    fn retry_discards_service_tier_from_failed_attempt() {
        let transport = ScriptedTransport::new(vec![
            ScriptStep::TierThenRateLimit("priority"),
            ScriptStep::Done,
        ]);
        let mut events = Vec::new();

        stream_with_transport_attempt_result_with_parser_and_sleep::<
            ScriptedTransport,
            crate::providers::stream::StreamParser,
            _,
        >(
            &transport,
            request(),
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            crate::providers::stream::StreamParser::default,
            0,
            &mut |event| {
                events.push(event);
                Ok(())
            },
            &mut |_, _| Ok(()),
        )
        .unwrap();

        assert_eq!(events, vec![ProviderEvent::Done]);
        let returned_tier = events.iter().find_map(|event| match event {
            ProviderEvent::ServiceTier(tier) => Some(tier.as_str()),
            _ => None,
        });
        assert_eq!(
            crate::fast::fast_outcome(Some("priority"), returned_tier),
            crate::fast::FastOutcome::Unconfirmed
        );
    }

    #[test]
    fn retry_emits_only_the_successful_attempt_service_tier() {
        let transport = ScriptedTransport::new(vec![
            ScriptStep::TierThenRateLimit("priority"),
            ScriptStep::TierAndDone("default"),
        ]);
        let mut events = Vec::new();

        stream_with_transport_attempt_result_with_parser_and_sleep::<
            ScriptedTransport,
            crate::providers::stream::StreamParser,
            _,
        >(
            &transport,
            request(),
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            crate::providers::stream::StreamParser::default,
            0,
            &mut |event| {
                events.push(event);
                Ok(())
            },
            &mut |_, _| Ok(()),
        )
        .unwrap();

        assert_eq!(
            events,
            vec![
                ProviderEvent::ServiceTier("default".to_string()),
                ProviderEvent::Done,
            ]
        );
    }

    #[test]
    fn review_fix_rate_limit_failure_stops_after_three_retries() {
        let transport = ScriptedTransport::new(vec![
            ScriptStep::RateLimit,
            ScriptStep::RateLimit,
            ScriptStep::RateLimit,
            ScriptStep::RateLimit,
        ]);
        let attempts = transport.attempts_handle();
        let mut sleeps = Vec::new();

        let error = stream_with_transport_attempt_result_with_parser_and_sleep::<
            ScriptedTransport,
            crate::providers::stream::StreamParser,
            _,
        >(
            &transport,
            request(),
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            crate::providers::stream::StreamParser::default,
            0,
            &mut |_| Ok(()),
            &mut |duration, _| {
                sleeps.push(duration);
                Ok(())
            },
        )
        .unwrap_err()
        .error;

        assert_eq!(*attempts.lock().unwrap(), 4);
        assert_eq!(
            sleeps,
            vec![
                Duration::from_secs(2),
                Duration::from_secs(10),
                Duration::from_secs(20)
            ]
        );
        assert!(error.to_string().contains("after 4 attempts"), "{error}");
        assert!(retryable_provider_error(&error));
    }

    #[test]
    fn parser_factory_is_used_for_first_attempt() {
        let parser = RecordingParser::default();
        let used = Arc::clone(&parser.used);
        let mut events = Vec::new();

        stream_with_transport_parser(
            &SingleChunkTransport,
            request(),
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            || parser.clone(),
            &mut |event| {
                events.push(event);
                Ok(())
            },
        )
        .unwrap();

        assert!(used.load(Ordering::SeqCst));
        assert_eq!(events, vec![ProviderEvent::Done]);
    }

    #[test]
    fn semantic_progress_resets_deadline_after_byte_silence() {
        let mut events = Vec::new();
        let attempt_error = stream_with_transport_attempt_result_with_parser::<
            SemanticProgressResetTransport,
            ExpiringProgressParser,
        >(
            &SemanticProgressResetTransport,
            request(),
            &AgentCancellation::default(),
            Duration::from_millis(30),
            ExpiringProgressParser::default,
            &mut |event| {
                events.push(event);
                Ok(())
            },
        )
        .unwrap_err();

        let error = attempt_error.error.to_string();
        assert!(attempt_error.made_semantic_progress);
        assert_eq!(events.len(), 2);
        assert!(error.contains("no semantic progress"), "{error}");
    }

    #[test]
    fn retry_backoff_stays_within_bounded_jitter_range() {
        for _ in 0..128 {
            let first = provider_retry_backoff(1);
            assert!(
                (Duration::from_millis(200)..=Duration::from_millis(300)).contains(&first),
                "{first:?}"
            );
            let later = provider_retry_backoff(2);
            assert!(
                (Duration::from_millis(600)..=Duration::from_millis(900)).contains(&later),
                "{later:?}"
            );
        }
    }

    #[test]
    fn stream_error_after_partial_progress_reports_incomplete_response() {
        let mut events = Vec::new();
        let attempt_error = stream_with_transport_attempt_result_with_parser::<
            ErrorAfterChunkTransport,
            ProgressParser,
        >(
            &ErrorAfterChunkTransport,
            request(),
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            || ProgressParser,
            &mut |event| {
                events.push(event);
                Ok(())
            },
        )
        .unwrap_err();

        let error = attempt_error.error.to_string();
        assert!(attempt_error.made_semantic_progress);
        assert!(matches!(events.as_slice(), [ProviderEvent::TextDelta(text)] if text == "partial"));
        assert!(error.contains("partial response"), "{error}");
        assert!(error.contains("incomplete"), "{error}");
        assert!(error.contains("connection reset"), "{error}");
        assert!(
            attempt_error
                .error
                .downcast_ref::<ProviderError>()
                .is_some()
        );
    }

    #[test]
    fn ttsr_interrupted_preserves_typed_error_through_stream_pipeline() {
        let error = stream_with_transport_parser(
            &SingleChunkTransport,
            request(),
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            || ProgressParser,
            &mut |event| match event {
                ProviderEvent::TextDelta(_) => Err(TtsrInterrupted::test_instance().into()),
                _ => Ok(()),
            },
        )
        .unwrap_err();

        assert!(error.chain().any(|cause| cause.is::<TtsrInterrupted>()));
        assert!(error.downcast_ref::<ProviderError>().is_none());
    }

    #[test]
    fn stream_error_propagates_unsafe_recovery_progress_flag() {
        let attempt_error = stream_with_transport_attempt_result_with_parser::<
            ErrorAfterUnsafeProgressTransport,
            UnsafeProgressParser,
        >(
            &ErrorAfterUnsafeProgressTransport,
            request(),
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            || UnsafeProgressParser,
            &mut |_| Ok(()),
        )
        .unwrap_err();

        let error = attempt_error.error.to_string();
        assert!(attempt_error.made_semantic_progress);
        assert!(attempt_error.unsafe_recovery_progress);
        assert!(
            error.contains("unsafe tool-call progress observed"),
            "{error}"
        );
    }

    #[test]
    fn actionable_provider_error_after_partial_progress_keeps_original_identity() {
        let attempt_error = stream_with_transport_attempt_result_with_parser::<
            HttpStatusAfterChunkTransport,
            ProgressParser,
        >(
            &HttpStatusAfterChunkTransport,
            request(),
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            || ProgressParser,
            &mut |_| Ok(()),
        )
        .unwrap_err();

        let error = attempt_error.error.to_string();
        assert!(attempt_error.made_semantic_progress);
        assert!(!error.contains("partial response"), "{error}");
        assert!(
            attempt_error
                .error
                .downcast_ref::<ProviderError>()
                .is_some_and(ProviderError::is_codex_session_expired_401)
        );
    }

    #[test]
    fn stream_error_before_progress_keeps_clean_failure_diagnostic() {
        let attempt_error = stream_with_transport_attempt_result_with_parser::<
            ImmediateErrorTransport,
            ProgressParser,
        >(
            &ImmediateErrorTransport,
            request(),
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            || ProgressParser,
            &mut |_| Ok(()),
        )
        .unwrap_err();

        let error = attempt_error.error.to_string();
        assert!(!attempt_error.made_semantic_progress);
        assert_eq!(error, "connection reset");
    }
}
