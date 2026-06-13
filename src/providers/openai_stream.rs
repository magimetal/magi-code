use crate::{
    agent::cancellation::AgentCancellation,
    providers::{HttpRequest, HttpTransport, ProviderEvent, error::retryable_provider_error},
};
use std::time::{Duration, Instant};

const PROVIDER_STREAM_MAX_ATTEMPTS: usize = 3;

#[cfg(not(test))]
pub(super) const PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT: Duration = Duration::from_secs(30);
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
    _parser: P,
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    stream_with_transport_attempt_result_with_parser::<T, P>(
        transport,
        http_request,
        cancellation,
        semantic_progress_timeout,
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
    on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
) -> Result<(), StreamAttemptError> {
    let mut last_retryable_error = None;
    for attempt in 1..=PROVIDER_STREAM_MAX_ATTEMPTS {
        if let Err(error) = cancellation.check() {
            return Err(StreamAttemptError {
                error,
                made_semantic_progress: false,
            });
        }
        let mut parser = P::default();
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
            error,
            made_semantic_progress,
        });
    }
    let finish_events = match parser.finish() {
        Ok(events) => events,
        Err(error) => {
            return Err(StreamAttemptError {
                error,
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

#[cfg(not(test))]
fn provider_retry_backoff(attempt: usize) -> Duration {
    match attempt {
        1 => Duration::from_millis(250),
        _ => Duration::from_millis(750),
    }
}

#[cfg(test)]
fn provider_retry_backoff(_attempt: usize) -> Duration {
    Duration::from_millis(100)
}
