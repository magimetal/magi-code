use crate::{
    agent::cancellation::{AgentCancellation, is_run_canceled},
    providers::{
        HttpRequest, HttpTransport, ProviderEvent,
        error::{ProviderError, retryable_provider_error},
    },
};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

const PROVIDER_STREAM_MAX_ATTEMPTS: usize = 3;

#[cfg(not(test))]
pub(super) const PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT: Duration = Duration::from_secs(60);
#[cfg(test)]
pub(super) const PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT: Duration = Duration::from_millis(10);

pub(super) struct StreamAttemptError {
    pub(super) error: anyhow::Error,
    pub(super) made_semantic_progress: bool,
}

pub(super) trait ProviderStreamParser {
    fn push_chunk_outcome(
        &mut self,
        chunk: &str,
    ) -> anyhow::Result<crate::providers::stream::StreamParseOutcome>;

    fn finish(&mut self) -> anyhow::Result<Vec<ProviderEvent>>;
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
}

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
        crate::providers::stream::StreamParser::default(),
        on_event,
    )
}

pub(super) fn stream_with_transport_parser<T: HttpTransport, P: ProviderStreamParser + Default>(
    transport: &T,
    http_request: HttpRequest,
    cancellation: &AgentCancellation,
    semantic_progress_timeout: Duration,
    parser: P,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    stream_with_transport_attempt_result_with_parser::<T, P>(
        transport,
        http_request,
        cancellation,
        semantic_progress_timeout,
        parser,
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
    stream_with_transport_attempt_result_with_parser::<T, crate::providers::stream::StreamParser>(
        transport,
        http_request,
        cancellation,
        semantic_progress_timeout,
        crate::providers::stream::StreamParser::default(),
        on_event,
    )
}

fn stream_with_transport_attempt_result_with_parser<
    T: HttpTransport,
    P: ProviderStreamParser + Default,
>(
    transport: &T,
    http_request: HttpRequest,
    cancellation: &AgentCancellation,
    semantic_progress_timeout: Duration,
    parser: P,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> Result<(), StreamAttemptError> {
    let mut last_retryable_error = None;
    let mut first_attempt_parser = Some(parser);
    for attempt in 1..=PROVIDER_STREAM_MAX_ATTEMPTS {
        if let Err(error) = cancellation.check() {
            return Err(StreamAttemptError {
                error,
                made_semantic_progress: false,
            });
        }
        let mut parser = first_attempt_parser.take().unwrap_or_default();
        match stream_attempt(
            transport,
            http_request.clone(),
            cancellation,
            semantic_progress_timeout,
            &mut parser,
            on_event,
        ) {
            Ok(()) => return Ok(()),
            Err(attempt_error)
                if !attempt_error.made_semantic_progress
                    && retryable_provider_error(&attempt_error.error)
                    && attempt < PROVIDER_STREAM_MAX_ATTEMPTS =>
            {
                last_retryable_error = Some(attempt_error.error);
                if let Err(error) = sleep_cancellable(provider_retry_backoff(attempt), cancellation)
                {
                    return Err(StreamAttemptError {
                        error,
                        made_semantic_progress: false,
                    });
                }
            }
            Err(attempt_error)
                if !attempt_error.made_semantic_progress
                    && retryable_provider_error(&attempt_error.error) =>
            {
                let error = attempt_error.error;
                return Err(StreamAttemptError {
                    error: anyhow::anyhow!(
                        "provider request failed after {PROVIDER_STREAM_MAX_ATTEMPTS} attempts: {error}"
                    ),
                    made_semantic_progress: false,
                });
            }
            Err(attempt_error) => return Err(attempt_error),
        }
    }
    let error = last_retryable_error
        .map(|error| error.to_string())
        .unwrap_or_else(|| "unknown provider retry failure".to_string());
    Err(StreamAttemptError {
        error: anyhow::anyhow!(
            "provider request failed after {PROVIDER_STREAM_MAX_ATTEMPTS} attempts: {error}"
        ),
        made_semantic_progress: false,
    })
}

fn stream_attempt<T: HttpTransport, P: ProviderStreamParser>(
    transport: &T,
    http_request: HttpRequest,
    cancellation: &AgentCancellation,
    semantic_progress_timeout: Duration,
    parser: &mut P,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> Result<(), StreamAttemptError> {
    let mut made_semantic_progress = false;
    let mut last_semantic_progress = Instant::now();
    let stream_result =
        transport.stream_json_cancellable(http_request, cancellation, &mut |chunk| {
            cancellation.check()?;
            let outcome = parser.push_chunk_outcome(chunk)?;
            if outcome.semantic_progress {
                made_semantic_progress = true;
                last_semantic_progress = Instant::now();
            } else if last_semantic_progress.elapsed() >= semantic_progress_timeout {
                return Err(crate::providers::error::ProviderError::stream_terminal(
                    "provider stream no semantic progress before timeout",
                )
                .into());
            }
            cancellation.check()?;
            for event in outcome.events {
                on_event(event)?;
                cancellation.check()?;
            }
            cancellation.check()?;
            Ok(())
        });
    if let Err(error) = stream_result {
        return Err(StreamAttemptError {
            error: incomplete_stream_error(error, made_semantic_progress),
            made_semantic_progress,
        });
    }
    let finish_events = match parser.finish() {
        Ok(events) => events,
        Err(error) => {
            return Err(StreamAttemptError {
                error: incomplete_stream_error(error, made_semantic_progress),
                made_semantic_progress,
            });
        }
    };
    if !finish_events.is_empty() {
        made_semantic_progress = true;
    }
    for event in finish_events {
        if let Err(error) = on_event(event) {
            return Err(StreamAttemptError {
                error,
                made_semantic_progress,
            });
        }
        if let Err(error) = cancellation.check() {
            return Err(StreamAttemptError {
                error,
                made_semantic_progress,
            });
        }
    }
    Ok(())
}

fn incomplete_stream_error(error: anyhow::Error, made_semantic_progress: bool) -> anyhow::Error {
    if !made_semantic_progress
        || is_run_canceled(&error)
        || contains_actionable_provider_error(&error)
    {
        return error;
    }
    ProviderError::stream_failed_incomplete(format!(
        "provider stream ended prematurely after partial response; response is incomplete: {error}"
    ))
    .into()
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
    use crate::providers::stream::StreamParseOutcome;
    use serde_json::Value;
    use std::{
        collections::BTreeMap,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };

    #[derive(Default)]
    struct ProgressParser;

    impl ProviderStreamParser for ProgressParser {
        fn push_chunk_outcome(&mut self, _chunk: &str) -> anyhow::Result<StreamParseOutcome> {
            Ok(StreamParseOutcome {
                events: vec![ProviderEvent::TextDelta("partial".to_string())],
                semantic_progress: true,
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
            body: Value::Null,
        }
    }

    #[test]
    fn supplied_parser_is_used_for_first_attempt() {
        let parser = RecordingParser::default();
        let used = Arc::clone(&parser.used);
        let mut events = Vec::new();

        stream_with_transport_parser(
            &SingleChunkTransport,
            request(),
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            parser,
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
            ProgressParser,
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
    fn actionable_provider_error_after_partial_progress_keeps_original_identity() {
        let attempt_error = stream_with_transport_attempt_result_with_parser::<
            HttpStatusAfterChunkTransport,
            ProgressParser,
        >(
            &HttpStatusAfterChunkTransport,
            request(),
            &AgentCancellation::default(),
            PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT,
            ProgressParser,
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
            ProgressParser,
            &mut |_| Ok(()),
        )
        .unwrap_err();

        let error = attempt_error.error.to_string();
        assert!(!attempt_error.made_semantic_progress);
        assert_eq!(error, "connection reset");
    }
}
