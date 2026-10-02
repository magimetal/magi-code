use super::{
    HttpRequest, HttpTransport, PROVIDER_ERROR_BODY_READER_WORKER_LIMIT,
    PROVIDER_HEADER_WAIT_WORKER_LIMIT, provider_client, provider_client_is_cached,
    read_bounded_redacted_response_body_with_limit, redact_response_body,
    reserve_provider_worker_slot, run_provider_header_wait_with_idle_timeout,
    sanitize_provider_error_url, stream_reader_with_idle_timeout,
};
use crate::cancellation::{AgentCancellation, AgentCancellationHandle, is_run_canceled};
use std::{
    io::{self, Read},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

static HEADER_WAIT_TEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static STREAM_READER_TEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static ERROR_BODY_TEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn header_wait_test_lock() -> std::sync::MutexGuard<'static, ()> {
    HEADER_WAIT_TEST_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
fn error_body_test_lock() -> std::sync::MutexGuard<'static, ()> {
    ERROR_BODY_TEST_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
fn stream_reader_test_lock() -> std::sync::MutexGuard<'static, ()> {
    STREAM_READER_TEST_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[test]
fn provider_error_body_reader_worker_slots_are_hard_capped_and_released() {
    let workers = AtomicUsize::new(0);
    let mut slots = Vec::new();
    while let Some(slot) =
        reserve_provider_worker_slot(&workers, PROVIDER_ERROR_BODY_READER_WORKER_LIMIT)
    {
        slots.push(slot);
        assert!(slots.len() <= PROVIDER_ERROR_BODY_READER_WORKER_LIMIT);
    }
    assert!(
        reserve_provider_worker_slot(&workers, PROVIDER_ERROR_BODY_READER_WORKER_LIMIT).is_none()
    );
    drop(slots);
    assert!(
        reserve_provider_worker_slot(&workers, PROVIDER_ERROR_BODY_READER_WORKER_LIMIT).is_some()
    );
}

struct CooperativeReader {
    released: Arc<AtomicBool>,
    sent_chunk: bool,
}

impl Read for CooperativeReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.sent_chunk {
            self.sent_chunk = true;
            buf[0] = b'x';
            return Ok(1);
        }
        while !self.released.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(0)
    }
}

struct KeepaliveReader;

impl Read for KeepaliveReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        std::thread::sleep(Duration::from_millis(2));
        buf[0] = b'\n';
        Ok(1)
    }
}

#[test]
fn provider_client_reuses_static_client_without_headers() {
    let _first = provider_client().unwrap();
    assert!(provider_client_is_cached());
    let _second = provider_client().unwrap();
    assert!(provider_client_is_cached());
}

#[test]
fn http_request_debug_redacts_auth_sensitive_header_values() {
    let request = HttpRequest {
        method: "POST".to_string(),
        url: "https://provider.test/v1".to_string(),
        headers: std::collections::BTreeMap::from([
            (
                "Authorization".to_string(),
                "Bearer fake-token-FAKE".to_string(),
            ),
            ("X-Api-Key".to_string(), "sk-test-FAKE".to_string()),
            (
                "custom-token-header".to_string(),
                "token-secret-FAKE".to_string(),
            ),
            ("accept".to_string(), "application/json".to_string()),
        ]),
        body: Arc::new(serde_json::Value::Null),
    };

    let debug = format!("{request:?}");

    assert!(debug.contains("Authorization"));
    assert!(debug.contains("X-Api-Key"));
    assert!(debug.contains("custom-token-header"));
    assert!(debug.contains("application/json"));
    assert!(!debug.contains("Bearer fake-token-FAKE"));
    assert!(!debug.contains("sk-test-FAKE"));
    assert!(!debug.contains("token-secret-FAKE"));
}

#[test]
fn reqwest_transport_rejects_invalid_http_method() {
    let request = HttpRequest {
        method: "bad method".to_string(),
        url: "https://provider.test/v1".to_string(),
        headers: std::collections::BTreeMap::new(),
        body: Arc::new(serde_json::Value::Null),
    };

    let error = super::ReqwestHttpTransport
        .stream_json(request, &mut |_| Ok(()))
        .unwrap_err()
        .to_string();

    assert!(error.contains("invalid provider HTTP method"), "{error}");
}

#[test]
fn reqwest_transport_honors_http_request_method() {
    let _lock = header_wait_test_lock();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://127.0.0.1:{}/v1/models",
        listener.local_addr().unwrap().port()
    );
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request_bytes = [0_u8; 1024];
        let read = stream.read(&mut request_bytes).unwrap();
        let request = String::from_utf8_lossy(&request_bytes[..read]).to_string();
        let response = "HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
        std::io::Write::write_all(&mut stream, response.as_bytes()).unwrap();
        request
    });
    let request = HttpRequest {
        method: "GET".to_string(),
        url,
        headers: std::collections::BTreeMap::new(),
        body: Arc::new(serde_json::Value::Null),
    };

    super::ReqwestHttpTransport
        .stream_json_cancellable(request, &AgentCancellation::default(), &mut |_| Ok(()))
        .unwrap();
    let raw_request = server.join().unwrap();

    assert!(
        raw_request.starts_with("GET /v1/models HTTP/1.1"),
        "{raw_request}"
    );
}

struct StalledReader;

impl Read for StalledReader {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        std::thread::sleep(Duration::from_secs(5));
        Ok(0)
    }
}

#[test]
fn reqwest_transport_send_error_sanitizes_credential_url() {
    let _lock = header_wait_test_lock();
    let secret = "sk-test-FAKE";
    let request = HttpRequest {
        method: "POST".to_string(),
        url: format!("http://user:password@127.0.0.1:9/v1/responses?api_key={secret}#frag"),
        headers: std::collections::BTreeMap::new(),
        body: Arc::new(serde_json::Value::Null),
    };

    let error = super::ReqwestHttpTransport
        .stream_json_cancellable(request, &AgentCancellation::default(), &mut |_| Ok(()))
        .unwrap_err()
        .to_string();

    assert!(error.contains("provider request send failed"), "{error}");
    assert!(error.contains("http://127.0.0.1:9/v1/responses"), "{error}");
    assert!(!error.contains(secret), "{error}");
    assert!(!error.contains("user"), "{error}");
    assert!(!error.contains("password"), "{error}");
    assert!(!error.contains("api_key"), "{error}");
    assert!(!error.contains("frag"), "{error}");
}

#[test]
fn provider_error_body_timeout_returns_placeholder_promptly() {
    let _lock = error_body_test_lock();
    let started = Instant::now();

    let body = read_bounded_redacted_response_body_with_limit(
        StalledReader,
        1024,
        Duration::from_millis(100),
    );

    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(
        body.contains("<failed to read provider error body"),
        "{body}"
    );
    assert!(body.contains("idle timeout"), "{body}");
}

#[test]
fn provider_error_body_normal_read_still_returns_text() {
    let _lock = error_body_test_lock();
    let body = read_bounded_redacted_response_body_with_limit(
        std::io::Cursor::new(b"plain failure body".to_vec()),
        1024,
        Duration::from_secs(1),
    );

    assert_eq!(body, "plain failure body");
}

#[test]
fn provider_header_worker_capacity_is_hard_capped_and_released() {
    let workers = AtomicUsize::new(0);
    let mut slots = Vec::new();
    while let Some(slot) = reserve_provider_worker_slot(&workers, PROVIDER_HEADER_WAIT_WORKER_LIMIT)
    {
        slots.push(slot);
        assert!(slots.len() <= PROVIDER_HEADER_WAIT_WORKER_LIMIT);
    }
    assert_eq!(slots.len(), PROVIDER_HEADER_WAIT_WORKER_LIMIT);
    assert!(reserve_provider_worker_slot(&workers, PROVIDER_HEADER_WAIT_WORKER_LIMIT).is_none());
    drop(slots);
    assert!(reserve_provider_worker_slot(&workers, PROVIDER_HEADER_WAIT_WORKER_LIMIT).is_some());
}

#[test]
fn provider_header_timeout_returns_before_blocking_send_finishes() {
    let _lock = header_wait_test_lock();
    let finished = Arc::new(AtomicBool::new(false));
    let operation_finished = Arc::clone(&finished);
    let (release_tx, release_rx) = mpsc::channel();
    let started = Instant::now();

    let error = run_provider_header_wait_with_idle_timeout(
        move || {
            release_rx.recv().unwrap();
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
    assert!(error.contains("detached"), "{error}");
    assert!(
        error.contains("occupies capacity until it exits"),
        "{error}"
    );
    assert!(!finished.load(Ordering::SeqCst));
    release_tx.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    while !finished.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline, "header worker did not exit");
        thread::yield_now();
    }
}

#[test]
fn provider_stream_idle_timeout_returns_error_with_stalled_reader() {
    let _lock = stream_reader_test_lock();
    let started = Instant::now();
    let mut chunks = Vec::new();
    let error = stream_reader_with_idle_timeout(
        StalledReader,
        Duration::from_millis(100),
        &AgentCancellation::default(),
        None,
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
fn provider_stream_callback_error_cleans_up_and_releases_reader() {
    let _lock = stream_reader_test_lock();
    let baseline = super::PROVIDER_STREAM_READER_WORKERS.load(Ordering::SeqCst);
    let released = Arc::new(AtomicBool::new(false));
    let reader = CooperativeReader {
        released: Arc::clone(&released),
        sent_chunk: false,
    };
    let started = Instant::now();
    let error = stream_reader_with_idle_timeout(
        reader,
        Duration::from_secs(5),
        &AgentCancellation::default(),
        None,
        &mut |_| anyhow::bail!("sink failed"),
    )
    .unwrap_err()
    .to_string();

    assert!(error.contains("sink failed"), "{error}");
    assert!(error.contains("cleanup incomplete"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(1));
    released.store(true, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(1);
    while super::PROVIDER_STREAM_READER_WORKERS.load(Ordering::SeqCst) > baseline {
        assert!(Instant::now() < deadline, "reader worker did not drain");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn provider_stream_reader_callback_failures_are_hard_capped() {
    let _lock = stream_reader_test_lock();
    let baseline = super::PROVIDER_STREAM_READER_WORKERS.load(Ordering::SeqCst);
    let mut callback_failures = 0;

    for _ in 0..=(super::PROVIDER_STREAM_READER_WORKER_LIMIT * 2) {
        let error = stream_reader_with_idle_timeout(
            std::io::Cursor::new(b"chunk".to_vec()),
            Duration::from_secs(5),
            &AgentCancellation::default(),
            None,
            &mut |_| {
                callback_failures += 1;
                anyhow::bail!("sink failed")
            },
        )
        .unwrap_err()
        .to_string();

        assert_eq!(error, "sink failed");
    }

    assert_eq!(
        callback_failures,
        super::PROVIDER_STREAM_READER_WORKER_LIMIT * 2 + 1
    );
    let deadline = Instant::now() + Duration::from_secs(1);
    while super::PROVIDER_STREAM_READER_WORKERS.load(Ordering::SeqCst) > baseline {
        assert!(Instant::now() < deadline, "reader workers did not drain");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn provider_stream_semantic_deadline_beats_byte_idle_timeout() {
    let _lock = stream_reader_test_lock();
    let deadline = std::sync::atomic::AtomicU64::new(super::provider_stream_deadline_after(
        Duration::from_millis(50),
    ));
    let error = stream_reader_with_idle_timeout(
        KeepaliveReader,
        Duration::from_secs(1),
        &AgentCancellation::default(),
        Some(&deadline),
        &mut |_| Ok(()),
    )
    .unwrap_err()
    .to_string();

    assert!(error.contains("no semantic progress"), "{error}");
    assert!(!error.contains("idle timeout"), "{error}");
}

#[test]
fn provider_header_wait_observes_cancellation_before_idle_timeout() {
    let _lock = header_wait_test_lock();
    let (cancellation, handle): (AgentCancellation, AgentCancellationHandle) =
        AgentCancellation::default().child_token();
    let (release_tx, release_rx) = mpsc::channel();
    let started = Instant::now();
    let canceler = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        handle.cancel();
    });

    let error = run_provider_header_wait_with_idle_timeout(
        move || {
            release_rx.recv().unwrap();
            Ok(())
        },
        Duration::from_secs(5),
        &cancellation,
    )
    .unwrap_err();
    canceler.join().unwrap();
    assert!(is_run_canceled(&error));
    assert!(started.elapsed() < Duration::from_secs(1));
    release_tx.send(()).unwrap();
}

#[test]
fn provider_header_completion_wins_cancellation_race() {
    let (cancellation, handle) = AgentCancellation::default().child_token();
    let (sender, receiver) = mpsc::sync_channel(1);
    sender.send("completed").unwrap();
    handle.cancel();

    let result =
        super::recv_timeout_cancellable(&receiver, Duration::from_secs(1), &cancellation).unwrap();
    assert_eq!(result, "completed");
}

struct CompletionRaceReader {
    started: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
    completed: Option<mpsc::Sender<()>>,
}

impl Read for CompletionRaceReader {
    fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
        self.started.send(()).unwrap();
        self.release.recv().unwrap();
        Ok(0)
    }
}

impl Drop for CompletionRaceReader {
    fn drop(&mut self) {
        self.completed.take().unwrap().send(()).unwrap();
    }
}
#[test]
fn provider_stream_completion_wins_cancellation_race() {
    let _lock = stream_reader_test_lock();
    let (cancellation, handle) = AgentCancellation::default().child_token();
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (completed_tx, completed_rx) = mpsc::channel();
    let (result_tx, result_rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        let result = stream_reader_with_idle_timeout(
            CompletionRaceReader {
                started: started_tx,
                release: release_rx,
                completed: Some(completed_tx),
            },
            Duration::from_secs(1),
            &cancellation,
            None,
            &mut |_| Ok(()),
        );
        result_tx.send(result).unwrap();
    });
    started_rx.recv().unwrap();
    release_tx.send(()).unwrap();
    completed_rx.recv().unwrap();
    handle.cancel();
    result_rx
        .recv_timeout(Duration::from_secs(1))
        .unwrap()
        .unwrap();
    worker.join().unwrap();
}

#[test]
fn provider_stream_idle_wait_observes_cancellation_before_idle_timeout() {
    let _lock = stream_reader_test_lock();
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
        None,
        &mut |_| Ok(()),
    )
    .unwrap_err();
    canceler.join().unwrap();

    assert!(is_run_canceled(&error));
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn provider_header_cancellation_does_not_stop_blocked_worker() {
    let _lock = header_wait_test_lock();
    let baseline = super::PROVIDER_HEADER_WAIT_WORKERS.load(Ordering::SeqCst);
    let (cancellation, cancel_handle) = AgentCancellation::default().child_token();
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let finished = Arc::new(AtomicBool::new(false));
    let operation_finished = Arc::clone(&finished);
    let caller = thread::spawn(move || {
        run_provider_header_wait_with_idle_timeout(
            move || {
                started_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                operation_finished.store(true, Ordering::SeqCst);
                Ok::<_, anyhow::Error>(())
            },
            Duration::from_secs(5),
            &cancellation,
        )
    });

    started_rx.recv().unwrap();
    cancel_handle.cancel();
    let error = caller.join().unwrap().unwrap_err();
    assert!(is_run_canceled(&error), "unexpected error: {error}");
    assert!(!finished.load(Ordering::SeqCst));

    release_tx.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    while !finished.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline, "header worker did not exit");
        thread::yield_now();
    }
    while super::PROVIDER_HEADER_WAIT_WORKERS.load(Ordering::SeqCst) > baseline {
        assert!(
            Instant::now() < deadline,
            "header worker slot did not release"
        );
        thread::yield_now();
    }
}

struct ControlledStreamReader {
    started: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
    finished: Arc<AtomicBool>,
}

impl Read for ControlledStreamReader {
    fn read(&mut self, _buffer: &mut [u8]) -> io::Result<usize> {
        self.started.send(()).unwrap();
        self.release.recv().unwrap();
        self.finished.store(true, Ordering::SeqCst);
        Ok(0)
    }
}

#[test]
fn provider_stream_cancellation_does_not_stop_blocked_reader() {
    let _lock = stream_reader_test_lock();
    let baseline = super::PROVIDER_STREAM_READER_WORKERS.load(Ordering::SeqCst);
    let (cancellation, cancel_handle) = AgentCancellation::default().child_token();
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let finished = Arc::new(AtomicBool::new(false));
    let reader_finished = Arc::clone(&finished);
    let caller = thread::spawn(move || {
        stream_reader_with_idle_timeout(
            ControlledStreamReader {
                started: started_tx,
                release: release_rx,
                finished: reader_finished,
            },
            Duration::from_secs(5),
            &cancellation,
            None,
            &mut |_| Ok(()),
        )
    });

    started_rx.recv().unwrap();
    cancel_handle.cancel();
    let error = caller.join().unwrap().unwrap_err();
    assert!(is_run_canceled(&error), "unexpected error: {error}");
    assert!(!finished.load(Ordering::SeqCst));

    release_tx.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    while !finished.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline, "stream reader did not exit");
        thread::yield_now();
    }
    while super::PROVIDER_STREAM_READER_WORKERS.load(Ordering::SeqCst) > baseline {
        assert!(
            Instant::now() < deadline,
            "stream worker slot did not release"
        );
        thread::yield_now();
    }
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
fn provider_error_body_redacts_secret_split_at_display_limit() {
    let _lock = error_body_test_lock();
    let secret = format!("sk-{}", "x".repeat(24));
    let body = format!("{} {secret}", "x".repeat(29));
    let redacted = read_bounded_redacted_response_body_with_limit(
        std::io::Cursor::new(body.into_bytes()),
        33,
        Duration::from_secs(1),
    );

    assert!(
        redacted.contains("<truncated provider error body>"),
        "{redacted}"
    );
    assert!(!redacted.contains(&secret), "{redacted}");
    assert!(!redacted.contains("sk-"));
}

#[test]
fn non_success_body_read_is_bounded_and_redacted() {
    let _lock = error_body_test_lock();
    let secret = format!("sk-{}", "x".repeat(24));
    let body = format!("{}{}", "x".repeat(32), secret);
    let redacted = read_bounded_redacted_response_body_with_limit(
        std::io::Cursor::new(body.into_bytes()),
        32,
        Duration::from_secs(1),
    );

    assert!(redacted.contains("<truncated provider error body>"));
    assert!(!redacted.contains(&secret));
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
    let api_key = format!("sk-{}", "x".repeat(24));
    let jwt = format!(
        "eyJ{}.eyJ{}.{}",
        "x".repeat(8),
        "x".repeat(8),
        "x".repeat(8)
    );
    let bearer = format!("Bearer {}", "x".repeat(24));
    let account_id = format!("acct-{}", "x".repeat(12));
    let access_token = format!("plain-access-{}", "x".repeat(12));
    let api_key_json = format!("plain-api-{}", "x".repeat(12));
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
    assert!(!redacted.contains(&api_key));
    assert!(!redacted.contains(&bearer));
    assert!(!redacted.contains(&jwt));
    assert!(!redacted.contains(&account_id));
    assert!(!redacted.contains(&access_token));
    assert!(!redacted.contains(&api_key_json));
    assert!(!redacted.contains("sk-"));
    assert!(!redacted.contains("eyJ"));
}
