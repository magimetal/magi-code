use super::{Session, SessionHeaders, Shared, WireRequest, media_type, recovery::ExpirySource};
use crate::mcp::{McpError, McpResult, jsonrpc::RequestId, sse::SseDecoder};
use reqwest::{Method, Response, StatusCode};
use serde_json::Value;
use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use tokio::time::Instant;

const MAX_FAILED_RECONNECTS: u8 = 3;
const MAX_LEGACY_BATCH: usize = 32;

#[derive(Default)]
struct StreamState {
    cursor: Option<String>,
    retry: u64,
    backoff: u8,
    failures: u8,
}

impl StreamState {
    fn delay(&self) -> Duration {
        Duration::from_millis(self.retry.max(250 << self.backoff.min(2)))
    }

    fn disconnected(&mut self, clean: bool, progress: bool) {
        if progress {
            self.backoff = 0;
        } else {
            self.backoff = self.backoff.saturating_add(1);
        }
        if clean || progress {
            self.failures = 0;
        } else {
            self.failures += 1;
        }
    }
}

enum StreamExit {
    Complete(Value),
    Disconnected { clean: bool, progress: bool },
}

impl Shared {
    pub(super) async fn read_post_stream(
        &self,
        generation: &Arc<Session>,
        mut response: Response,
        mut session: SessionHeaders,
        id: &RequestId,
        initialize: bool,
        deadline: std::time::Instant,
    ) -> McpResult<Option<Value>> {
        let legacy = !initialize && session.legacy();
        let mut stream = StreamState::default();
        let mut initial = true;
        loop {
            let clean = match self
                .read_stream(
                    generation,
                    &mut response,
                    &mut stream,
                    Some(id),
                    session.version(),
                )
                .await?
            {
                StreamExit::Complete(value) => return Ok(Some(value)),
                StreamExit::Disconnected { clean, progress } => {
                    stream.disconnected(clean, progress);
                    if initial {
                        stream.failures = 0;
                        initial = false;
                    }
                    clean
                }
            };
            let Some(cursor) = stream.cursor.as_deref() else {
                return if legacy && clean {
                    Ok(None)
                } else {
                    Err(interrupted())
                };
            };
            // The originating request owns the absolute deadline, including these waits.
            loop {
                if stream.failures >= MAX_FAILED_RECONNECTS {
                    return Err(interrupted());
                }
                tokio::time::sleep(stream.delay()).await;
                match self
                    .open_stream(generation, &session, Some(cursor), false, deadline)
                    .await
                {
                    Ok(next)
                        if next.status() == StatusCode::OK
                            && media_type(&next).eq_ignore_ascii_case("text/event-stream") =>
                    {
                        if initialize && session.id.is_none() {
                            generation.capture_candidate(next.headers())?;
                            session = generation.headers();
                        }
                        response = next;
                        break;
                    }
                    Ok(next) if !transient(next.status()) => {
                        return Err(match self.scope_guidance(&next) {
                            Some(guidance) => {
                                McpError::Transport(format!("{INTERRUPTED_MESSAGE}. {guidance}"))
                            }
                            None => interrupted(),
                        });
                    }
                    Err(error) if *generation.retired.borrow() => return Err(error),
                    _ => {
                        stream.failures += 1;
                        stream.backoff = stream.backoff.saturating_add(1);
                    }
                }
            }
        }
    }

    pub(super) async fn listen(self: Arc<Self>, generation: Arc<Session>) {
        let mut shutdown = self.shutdown.subscribe();
        let mut retired = generation.retired.subscribe();
        tokio::select! {
            biased;
            _ = shutdown.wait_for(|closed| *closed) => {},
            _ = retired.wait_for(|closed| *closed) => {},
            _ = self.listen_inner(&generation) => {
                generation.listener_unavailable.store(true, std::sync::atomic::Ordering::Release);
                if let Ok(mut pending) = generation.legacy_pending.lock() {
                    pending.clear();
                }
            }
        }
    }

    async fn listen_inner(&self, generation: &Arc<Session>) {
        let session = generation.headers();
        let mut stream = StreamState::default();
        let mut remaining = self.timeout;
        let mut opened_once = false;
        loop {
            let since = Instant::now();
            let next = tokio::time::timeout(
                remaining,
                self.open_stream(
                    generation,
                    &session,
                    stream.cursor.as_deref(),
                    true,
                    (since + remaining).into_std(),
                ),
            )
            .await;
            remaining = remaining.saturating_sub(since.elapsed());
            let mut clean_close = false;
            match next {
                Ok(Ok(mut response))
                    if response.status() == StatusCode::OK
                        && media_type(&response).eq_ignore_ascii_case("text/event-stream") =>
                {
                    let first_open = !std::mem::replace(&mut opened_once, true);
                    generation.listener_opened.store(true, Ordering::Release);
                    self.listener_ever_opened.store(true, Ordering::Release);
                    let opened = Instant::now();
                    match self
                        .read_stream(
                            generation,
                            &mut response,
                            &mut stream,
                            None,
                            session.version(),
                        )
                        .await
                    {
                        Ok(StreamExit::Disconnected { clean, progress }) => {
                            stream.disconnected(clean, progress);
                            clean_close = clean;
                            if first_open
                                || clean
                                || progress
                                || opened.elapsed() >= Duration::from_secs(5)
                            {
                                stream.failures = 0;
                                remaining = self.timeout;
                            }
                        }
                        _ => return,
                    }
                }
                Ok(Ok(response)) if !transient(response.status()) => return,
                Ok(Err(_)) if *generation.retired.borrow() => return,
                _ => {
                    stream.failures += 1;
                    stream.backoff = stream.backoff.saturating_add(1);
                }
            }
            let delay = stream.delay();
            let local_delay = if clean_close {
                Duration::ZERO
            } else {
                delay.saturating_sub(Duration::from_millis(stream.retry))
            };
            if stream.failures >= MAX_FAILED_RECONNECTS || local_delay >= remaining {
                return;
            }
            remaining -= local_delay;
            tokio::time::sleep(delay).await;
        }
    }

    async fn open_stream(
        &self,
        generation: &Arc<Session>,
        session: &SessionHeaders,
        cursor: Option<&str>,
        listener: bool,
        deadline: std::time::Instant,
    ) -> McpResult<Response> {
        generation.check_live()?;
        let before_send = || generation.check_live();
        let response = self
            .engine
            .send(WireRequest {
                method: Method::GET,
                session,
                body: None,
                cursor,
                deadline,
                issued: None,
                before_send: Some(&before_send),
            })
            .await?;
        let source = if listener {
            ExpirySource::Listener
        } else {
            ExpirySource::Request
        };
        self.check_session_response(generation, session, &response, source)?;
        Ok(response)
    }

    async fn read_stream(
        &self,
        generation: &Arc<Session>,
        response: &mut Response,
        stream: &mut StreamState,
        owner: Option<&RequestId>,
        version: Option<&str>,
    ) -> McpResult<StreamExit> {
        let mut decoder = SseDecoder::default();
        let mut progress = false;
        let clean = loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    for event in decoder.push_chunk(&chunk)? {
                        let repeated_id = event
                            .id
                            .as_deref()
                            .is_some_and(|id| stream.cursor.as_deref() == Some(id));
                        if let Some(cursor) = event.id {
                            progress |= !cursor.is_empty() && !repeated_id;
                            stream.cursor = (!cursor.is_empty()).then_some(cursor);
                        }
                        if event.data.trim().is_empty() {
                            continue;
                        }
                        let raw: Value = serde_json::from_str(&event.data).map_err(|_| {
                            McpError::Transport("malformed MCP SSE payload".to_owned())
                        })?;
                        progress |= !repeated_id;
                        let legacy_get = owner.is_none() && version != Some("2025-11-25");
                        if version == Some("2025-03-26")
                            && let Some(batch) = raw.as_array()
                        {
                            if batch.is_empty() || batch.len() > MAX_LEGACY_BATCH {
                                return Err(McpError::Transport(
                                    "invalid MCP SSE batch size".to_owned(),
                                ));
                            }
                            let mut completed = None;
                            for part in batch {
                                let message =
                                    serde_json::from_value(part.clone()).map_err(|_| {
                                        McpError::Transport("malformed MCP SSE message".to_owned())
                                    })?;
                                if let Some(result) =
                                    self.stream_message(generation, message, owner, legacy_get)?
                                {
                                    completed.get_or_insert(result);
                                }
                            }
                            if let Some(result) = completed {
                                return Ok(StreamExit::Complete(result));
                            }
                        } else {
                            let message = serde_json::from_value(raw).map_err(|_| {
                                McpError::Transport("malformed MCP SSE message".to_owned())
                            })?;
                            if let Some(result) =
                                self.stream_message(generation, message, owner, legacy_get)?
                            {
                                return Ok(StreamExit::Complete(result));
                            }
                        }
                    }
                }
                Ok(None) => {
                    decoder.finish();
                    break true;
                }
                Err(_) => break false,
            }
        };
        if let Some(delay) = decoder.retry {
            stream.retry = delay;
        }
        Ok(StreamExit::Disconnected { clean, progress })
    }
}

fn transient(status: StatusCode) -> bool {
    status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS
}

const INTERRUPTED_MESSAGE: &str =
    "MCP response stream ended before the reply; the operation may have run and was not retried";

pub(super) fn interrupted() -> McpError {
    McpError::Transport(INTERRUPTED_MESSAGE.to_owned())
}
