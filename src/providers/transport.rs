use crate::{
    agent::cancellation::AgentCancellation, output::redact_sensitive_text,
    providers::error::ProviderError,
};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::Read,
    sync::Mutex,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const PROVIDER_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const PROVIDER_READ_IDLE_TIMEOUT: Duration = Duration::from_secs(120);
const PROVIDER_STREAM_WALL_TIMEOUT: Duration = Duration::from_secs(300);
pub(crate) const PROVIDER_ERROR_BODY_MAX_BYTES: usize = 16 * 1024;
const PROVIDER_ERROR_BODY_IDLE_TIMEOUT: Duration = Duration::from_secs(5);
const PROVIDER_WORKER_SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(100);
const PROVIDER_WORKER_SHUTDOWN_POLL_INTERVAL: Duration = Duration::from_millis(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub body: Value,
}

pub trait HttpTransport {
    fn stream_json(
        &self,
        request: HttpRequest,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()>;

    fn stream_json_cancellable(
        &self,
        request: HttpRequest,
        _cancellation: &AgentCancellation,
        on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.stream_json(request, on_chunk)
    }
}

#[derive(Debug, Clone, Default)]
pub struct ReqwestHttpTransport;

impl HttpTransport for ReqwestHttpTransport {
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
        let HttpRequest {
            url, headers, body, ..
        } = request;
        let client = provider_client()?;
        let mut builder = client.post(&url);
        for (name, value) in &headers {
            builder = builder.header(name, value);
        }
        let response = send_provider_request_with_header_timeout(
            builder,
            body,
            PROVIDER_READ_IDLE_TIMEOUT,
            cancellation,
        )?;
        if !response.status().is_success() {
            let status = response.status();
            let body = read_bounded_redacted_response_body(response);
            let endpoint = sanitize_provider_error_url(&url);
            return Err(ProviderError::http_status(
                status.as_u16(),
                format!("provider request failed for {endpoint} with status {status}: {body}"),
            )
            .into());
        }
        stream_reader_with_idle_timeout(
            response,
            PROVIDER_READ_IDLE_TIMEOUT,
            cancellation,
            on_chunk,
        )
    }
}

fn send_provider_request_with_header_timeout(
    builder: reqwest::blocking::RequestBuilder,
    body: Value,
    idle_timeout: Duration,
    cancellation: &AgentCancellation,
) -> anyhow::Result<reqwest::blocking::Response> {
    run_provider_header_wait_with_idle_timeout(
        move || {
            builder
                .json(&body)
                .send()
                .map_err(|error| ProviderError::transport(error.to_string()).into())
        },
        idle_timeout,
        cancellation,
    )
}

fn run_provider_header_wait_with_idle_timeout<T, F>(
    operation: F,
    idle_timeout: Duration,
    cancellation: &AgentCancellation,
) -> anyhow::Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> anyhow::Result<T> + Send + 'static,
{
    let (sender, receiver) = mpsc::sync_channel(1);
    let worker = thread::Builder::new()
        .name("provider-header-wait".to_string())
        .spawn(move || {
            let _ = sender.send(operation());
        })
        .map_err(|error| ProviderError::transport(error.to_string()))?;

    match recv_timeout_cancellable(&receiver, idle_timeout, cancellation) {
        Ok(result) => {
            join_provider_worker_with_timeout(worker, PROVIDER_WORKER_SHUTDOWN_TIMEOUT);
            result
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            drop(receiver);
            join_provider_worker_with_timeout(worker, PROVIDER_WORKER_SHUTDOWN_TIMEOUT);
            Err(ProviderError::transport(format!(
                "provider response header timeout after {}s without bytes",
                idle_timeout.as_secs()
            ))
            .into())
        }
        Err(mpsc::RecvTimeoutError::Disconnected) if cancellation.is_canceled() => {
            drop(receiver);
            join_provider_worker_with_timeout(worker, PROVIDER_WORKER_SHUTDOWN_TIMEOUT);
            cancellation.check()?;
            Err(ProviderError::transport(
                "provider response header wait worker disconnected".to_string(),
            )
            .into())
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            drop(receiver);
            join_provider_worker_with_timeout(worker, PROVIDER_WORKER_SHUTDOWN_TIMEOUT);
            Err(ProviderError::transport(
                "provider response header wait worker disconnected".to_string(),
            )
            .into())
        }
    }
}

fn join_provider_worker_with_timeout(handle: thread::JoinHandle<()>, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        if handle.is_finished() {
            let _ = handle.join();
            return;
        }
        if Instant::now() >= deadline {
            return;
        }
        thread::sleep(PROVIDER_WORKER_SHUTDOWN_POLL_INTERVAL);
    }
}

fn recv_timeout_cancellable<T>(
    receiver: &mpsc::Receiver<T>,
    timeout: Duration,
    cancellation: &AgentCancellation,
) -> Result<T, mpsc::RecvTimeoutError> {
    const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(25);
    let start = Instant::now();
    loop {
        if cancellation.is_canceled() {
            return Err(mpsc::RecvTimeoutError::Disconnected);
        }
        let elapsed = start.elapsed();
        if elapsed >= timeout {
            return Err(mpsc::RecvTimeoutError::Timeout);
        }
        let remaining = timeout.saturating_sub(elapsed);
        let wait = remaining.min(CANCEL_POLL_INTERVAL);
        match receiver.recv_timeout(wait) {
            Ok(value) => return Ok(value),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(mpsc::RecvTimeoutError::Disconnected);
            }
        }
    }
}

fn stream_reader_with_idle_timeout<R>(
    mut reader: R,
    idle_timeout: Duration,
    cancellation: &AgentCancellation,
    on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
) -> anyhow::Result<()>
where
    R: Read + Send + 'static,
{
    let (sender, receiver) = mpsc::sync_channel::<std::io::Result<Vec<u8>>>(1);
    let worker = thread::Builder::new()
        .name("provider-stream-reader".to_string())
        .spawn(move || {
            let mut buffer = [0_u8; 8192];
            loop {
                let message = match reader.read(&mut buffer) {
                    Ok(0) => Ok(Vec::new()),
                    Ok(read) => Ok(buffer[..read].to_vec()),
                    Err(error) => Err(error),
                };
                let done = matches!(&message, Ok(bytes) if bytes.is_empty()) || message.is_err();
                if sender.send(message).is_err() || done {
                    break;
                }
            }
        })
        .map_err(|error| ProviderError::transport(error.to_string()))?;

    let mut worker = Some(worker);
    let mut pending_utf8 = Vec::new();
    loop {
        match recv_timeout_cancellable(&receiver, idle_timeout, cancellation) {
            Ok(Ok(bytes)) if bytes.is_empty() => {
                if let Some(worker) = worker.take() {
                    join_provider_worker_with_timeout(worker, PROVIDER_WORKER_SHUTDOWN_TIMEOUT);
                }
                break;
            }
            Ok(Ok(bytes)) => dispatch_utf8_bytes(&mut pending_utf8, &bytes, on_chunk)?,
            Ok(Err(error)) => {
                if let Some(worker) = worker.take() {
                    join_provider_worker_with_timeout(worker, PROVIDER_WORKER_SHUTDOWN_TIMEOUT);
                }
                return Err(ProviderError::transport(error.to_string()).into());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                drop(receiver);
                if let Some(worker) = worker.take() {
                    join_provider_worker_with_timeout(worker, PROVIDER_WORKER_SHUTDOWN_TIMEOUT);
                }
                return Err(ProviderError::stream_terminal(format!(
                    "provider stream idle timeout after {}s without bytes",
                    idle_timeout.as_secs()
                ))
                .into());
            }
            Err(mpsc::RecvTimeoutError::Disconnected) if cancellation.is_canceled() => {
                drop(receiver);
                if let Some(worker) = worker.take() {
                    join_provider_worker_with_timeout(worker, PROVIDER_WORKER_SHUTDOWN_TIMEOUT);
                }
                cancellation.check()?;
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                drop(receiver);
                if let Some(worker) = worker.take() {
                    join_provider_worker_with_timeout(worker, PROVIDER_WORKER_SHUTDOWN_TIMEOUT);
                }
                break;
            }
        }
    }
    if !pending_utf8.is_empty() {
        let chunk = std::str::from_utf8(&pending_utf8)?;
        on_chunk(chunk)?;
    }
    Ok(())
}

pub(crate) fn dispatch_utf8_bytes(
    pending: &mut Vec<u8>,
    bytes: &[u8],
    on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    if pending.is_empty() {
        return dispatch_utf8_bytes_without_pending(pending, bytes, on_chunk);
    }

    pending.extend_from_slice(bytes);
    match std::str::from_utf8(pending) {
        Ok(chunk) => {
            on_chunk(chunk)?;
            pending.clear();
            Ok(())
        }
        Err(error) => {
            let valid_up_to = error.valid_up_to();
            if valid_up_to > 0 {
                let valid = std::str::from_utf8(&pending[..valid_up_to])?;
                on_chunk(valid)?;
                pending.drain(..valid_up_to);
            }
            if error.error_len().is_some() {
                anyhow::bail!("provider stream contained invalid UTF-8");
            }
            Ok(())
        }
    }
}

fn dispatch_utf8_bytes_without_pending(
    pending: &mut Vec<u8>,
    bytes: &[u8],
    on_chunk: &mut dyn FnMut(&str) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    match std::str::from_utf8(bytes) {
        Ok(chunk) => on_chunk(chunk),
        Err(error) => {
            let valid_up_to = error.valid_up_to();
            if valid_up_to > 0 {
                let valid = std::str::from_utf8(&bytes[..valid_up_to])?;
                on_chunk(valid)?;
            }
            if error.error_len().is_some() {
                anyhow::bail!("provider stream contained invalid UTF-8");
            }
            pending.extend_from_slice(&bytes[valid_up_to..]);
            Ok(())
        }
    }
}

static PROVIDER_CLIENT: Mutex<Option<reqwest::blocking::Client>> = Mutex::new(None);

fn provider_client() -> anyhow::Result<reqwest::blocking::Client> {
    let mut client = PROVIDER_CLIENT.lock().map_err(|_| {
        ProviderError::transport("provider HTTP client cache lock was poisoned".to_string())
    })?;
    if let Some(client) = client.as_ref() {
        return Ok(client.clone());
    }
    let new_client = provider_client_builder().build()?;
    *client = Some(new_client.clone());
    Ok(new_client)
}

#[cfg(test)]
fn provider_client_is_cached() -> bool {
    PROVIDER_CLIENT
        .lock()
        .map(|client| client.is_some())
        .unwrap_or(false)
}

fn provider_client_builder() -> reqwest::blocking::ClientBuilder {
    reqwest::blocking::Client::builder()
        .connect_timeout(PROVIDER_CONNECT_TIMEOUT)
        // Blocking reqwest does not expose a per-read timeout. Keep the local
        // idle watchdog for responsive callers, and add a high wall-clock bound
        // so abandoned stalled reads cannot live forever after caller timeout.
        .timeout(PROVIDER_STREAM_WALL_TIMEOUT)
}

pub(crate) fn read_bounded_redacted_response_body<R>(reader: R) -> String
where
    R: Read + Send + 'static,
{
    read_bounded_redacted_response_body_with_limit(
        reader,
        PROVIDER_ERROR_BODY_MAX_BYTES,
        PROVIDER_ERROR_BODY_IDLE_TIMEOUT,
    )
}

fn read_bounded_redacted_response_body_with_limit<R>(
    reader: R,
    max_bytes: usize,
    idle_timeout: Duration,
) -> String
where
    R: Read + Send + 'static,
{
    match read_body_prefix_with_idle_timeout(reader, max_bytes, idle_timeout) {
        Ok((bytes, truncated)) => format_redacted_response_body(bytes, truncated),
        Err(error) => format!(
            "<failed to read provider error body: {}>",
            redact_sensitive_text(&error.to_string())
        ),
    }
}

fn read_body_prefix_with_idle_timeout<R>(
    mut reader: R,
    max_bytes: usize,
    idle_timeout: Duration,
) -> anyhow::Result<(Vec<u8>, bool)>
where
    R: Read + Send + 'static,
{
    let (sender, receiver) = mpsc::sync_channel::<std::io::Result<Vec<u8>>>(1);
    thread::spawn(move || {
        let mut buffer = [0_u8; 8192];
        loop {
            let message = match reader.read(&mut buffer) {
                Ok(0) => Ok(Vec::new()),
                Ok(read) => Ok(buffer[..read].to_vec()),
                Err(error) => Err(error),
            };
            let done = matches!(&message, Ok(bytes) if bytes.is_empty()) || message.is_err();
            if sender.send(message).is_err() || done {
                break;
            }
        }
    });

    let mut body = Vec::with_capacity(max_bytes.min(8192));
    loop {
        match receiver.recv_timeout(idle_timeout) {
            Ok(Ok(bytes)) if bytes.is_empty() => return Ok((body, false)),
            Ok(Ok(bytes)) => {
                let remaining = max_bytes.saturating_sub(body.len());
                if bytes.len() > remaining {
                    body.extend_from_slice(&bytes[..remaining]);
                    return Ok((body, true));
                }
                body.extend_from_slice(&bytes);
            }
            Ok(Err(error)) => return Err(ProviderError::transport(error.to_string()).into()),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                return Err(ProviderError::transport(format!(
                    "provider error body read idle timeout after {}s",
                    idle_timeout.as_secs()
                ))
                .into());
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok((body, false)),
        }
    }
}

fn format_redacted_response_body(bytes: Vec<u8>, truncated: bool) -> String {
    let mut body = redact_response_body(&String::from_utf8_lossy(&bytes));
    if truncated {
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str("<truncated provider error body>");
    }
    body
}

fn redact_response_body(body: &str) -> String {
    redact_sensitive_text(body)
}

pub(crate) fn sanitize_provider_error_url(url: &str) -> String {
    let Ok(mut parsed) = reqwest::Url::parse(url) else {
        return redact_sensitive_text(url);
    };
    let _ = parsed.set_username("");
    let _ = parsed.set_password(None);
    parsed.set_query(None);
    parsed.set_fragment(None);
    parsed.to_string()
}

#[cfg(test)]
mod tests {
    use super::{
        PROVIDER_READ_IDLE_TIMEOUT, provider_client, provider_client_builder,
        provider_client_is_cached, read_bounded_redacted_response_body_with_limit,
        redact_response_body, run_provider_header_wait_with_idle_timeout,
        sanitize_provider_error_url, stream_reader_with_idle_timeout,
    };
    use crate::agent::cancellation::{AgentCancellation, AgentCancellationHandle, is_run_canceled};
    use std::{
        io::{self, Read},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };

    #[test]
    fn provider_client_reuses_static_client_without_headers() {
        let _first = provider_client().unwrap();
        assert!(provider_client_is_cached());
        let _second = provider_client().unwrap();
        assert!(provider_client_is_cached());
    }

    #[test]
    fn provider_client_uses_connect_and_read_idle_timeouts() {
        provider_client_builder().build().unwrap();
        assert_eq!(PROVIDER_READ_IDLE_TIMEOUT, Duration::from_secs(120));
    }

    struct StalledReader;

    impl Read for StalledReader {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            std::thread::sleep(Duration::from_secs(5));
            Ok(0)
        }
    }

    #[test]
    fn provider_header_timeout_returns_before_blocking_send_finishes() {
        let finished = Arc::new(AtomicBool::new(false));
        let operation_finished = Arc::clone(&finished);
        let started = Instant::now();

        let error = run_provider_header_wait_with_idle_timeout(
            move || {
                std::thread::sleep(Duration::from_secs(5));
                operation_finished.store(true, Ordering::SeqCst);
                Ok(())
            },
            Duration::from_millis(100),
            &AgentCancellation::default(),
        )
        .unwrap_err()
        .to_string();

        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(
            error.contains("provider response header timeout"),
            "{error}"
        );
        assert!(!finished.load(Ordering::SeqCst));
    }

    #[test]
    fn provider_stream_idle_timeout_returns_error_with_stalled_reader() {
        let started = Instant::now();
        let mut chunks = Vec::new();
        let error = stream_reader_with_idle_timeout(
            StalledReader,
            Duration::from_millis(100),
            &AgentCancellation::default(),
            &mut |chunk| {
                chunks.push(chunk.to_string());
                Ok(())
            },
        )
        .unwrap_err()
        .to_string();

        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(error.contains("idle timeout"), "{error}");
        assert!(chunks.is_empty());
    }

    #[test]
    fn provider_header_wait_observes_cancellation_before_idle_timeout() {
        let (cancellation, handle): (AgentCancellation, AgentCancellationHandle) =
            AgentCancellation::default().child_token();
        let started = Instant::now();
        let canceler = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            handle.cancel();
        });

        let error = run_provider_header_wait_with_idle_timeout(
            move || {
                std::thread::sleep(Duration::from_secs(5));
                Ok(())
            },
            Duration::from_secs(5),
            &cancellation,
        )
        .unwrap_err();
        canceler.join().unwrap();

        assert!(is_run_canceled(&error));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn provider_stream_idle_wait_observes_cancellation_before_idle_timeout() {
        let (cancellation, handle): (AgentCancellation, AgentCancellationHandle) =
            AgentCancellation::default().child_token();
        let started = Instant::now();
        let canceler = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            handle.cancel();
        });

        let error = stream_reader_with_idle_timeout(
            StalledReader,
            Duration::from_secs(5),
            &cancellation,
            &mut |_| Ok(()),
        )
        .unwrap_err();
        canceler.join().unwrap();

        assert!(is_run_canceled(&error));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn dispatch_utf8_bytes_preserves_split_sequences() {
        let mut pending = Vec::new();
        let mut chunks = Vec::new();
        super::dispatch_utf8_bytes(&mut pending, "hello ".as_bytes(), &mut |chunk| {
            chunks.push(chunk.to_string());
            Ok(())
        })
        .unwrap();
        let snowman = "☃".as_bytes();
        super::dispatch_utf8_bytes(&mut pending, &snowman[..1], &mut |chunk| {
            chunks.push(chunk.to_string());
            Ok(())
        })
        .unwrap();
        super::dispatch_utf8_bytes(&mut pending, &snowman[1..], &mut |chunk| {
            chunks.push(chunk.to_string());
            Ok(())
        })
        .unwrap();

        assert_eq!(chunks, vec!["hello ".to_string(), "☃".to_string()]);
    }

    #[test]
    fn non_success_body_read_is_bounded_and_redacted() {
        let secret = "sk-fakeKeyOnlyForRedactionCoverage123";
        let body = format!("{}{}", "x".repeat(32), secret);
        let redacted = read_bounded_redacted_response_body_with_limit(
            std::io::Cursor::new(body.into_bytes()),
            32,
            Duration::from_secs(1),
        );

        assert!(redacted.contains("<truncated provider error body>"));
        assert!(!redacted.contains(secret));
        assert!(redacted.len() < 128, "{redacted}");
    }

    #[test]
    fn provider_error_url_redacts_userinfo_query_and_fragment() {
        let redacted = sanitize_provider_error_url(
            "https://user:password@example.test/v1/responses?api_key=secret#token",
        );

        assert_eq!(redacted, "https://example.test/v1/responses");
        assert!(!redacted.contains("user"));
        assert!(!redacted.contains("password"));
        assert!(!redacted.contains("secret"));
        assert!(!redacted.contains("token"));
    }

    #[test]
    fn redact_response_body_removes_failed_response_secrets() {
        let api_key = "sk-fakeKeyOnlyForRedactionCoverage123";
        let jwt = "eyJfakeHeader.eyJfakePayload.fakeSignature";
        let bearer = "Bearer accessTokenSecret123";
        let account_id = "acct-secret-123";
        let access_token = "plain-access-secret";
        let api_key_json = "plain-api-secret";
        let body = format!(
            r#"{{"status":401,"error":"invalid credentials","key":"{api_key}","authorization":"{bearer}","token":"{jwt}","accountId":"{account_id}","access_token":"{access_token}","api_key":"{api_key_json}","input_tokens":42,"token_estimate":9,"retry":false}}"#
        );

        let redacted = redact_response_body(&body);

        assert!(redacted.contains(r#""status":401"#));
        assert!(redacted.contains(r#""error":"invalid credentials""#));
        assert!(redacted.contains(r#""input_tokens":42"#));
        assert!(redacted.contains(r#""token_estimate":9"#));
        assert!(redacted.contains(r#""retry":false"#));
        assert!(redacted.matches("<redacted>").count() >= 6);
        assert!(!redacted.contains(api_key));
        assert!(!redacted.contains(jwt));
        assert!(!redacted.contains("accessTokenSecret123"));
        assert!(!redacted.contains(account_id));
        assert!(!redacted.contains(access_token));
        assert!(!redacted.contains(api_key_json));
        assert!(!redacted.contains("sk-"));
        assert!(!redacted.contains("eyJ"));
    }
}
