use super::*;
use crate::{
    cancellation::AgentCancellation,
    config::McpServerConfig,
    mcp::{ContentBlock, McpClient},
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Copy)]
enum Mode {
    NormalJson,
    PostSse,
    GetUnsupported,
    StatusError,
    StatusBearerSecret,
    Unauthorized,
    UnauthorizedEchoAuthorization,
    SsePriming,
    Timeout,
    HangingPost,
    MalformedSse,
    SessionMismatch,
    OAuthRequireNewToken,
    OAuth401ThenOk,
    AsyncAcceptedGetClosed,
    AuthRequiredMetadata,
    HangingGetSse,
    HangingGetHeaders,
    OversizedJsonResponse,
}

#[derive(Default)]
struct Seen {
    session_on_list: bool,
    protocol_on_list: bool,
    deleted: bool,
    get_open: bool,
    get_peer_closed: bool,
    active_gets: usize,
    peer_closed_gets: usize,
    request_ids: Vec<Value>,
    post_started: bool,
    post_count: usize,
    authorization_headers: Vec<String>,
    delete_authorization_headers: Vec<String>,
}

struct MockServer {
    url: String,
    seen: Arc<Mutex<Seen>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockServer {
    fn start(mode: Mode) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Seen::default()));
        let thread_seen = Arc::clone(&seen);
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        listener.set_nonblocking(true).unwrap();
        let handle = thread::spawn(move || {
            while !thread_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => handle_request(&mut stream, mode, &thread_seen),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            url,
            seen,
            stop,
            handle: Some(handle),
        }
    }

    fn config(&self) -> McpServerConfig {
        self.config_with_headers(BTreeMap::new())
    }

    fn config_with_headers(&self, headers: BTreeMap<String, String>) -> McpServerConfig {
        McpServerConfig::Http(McpHttpServerConfig {
            url: self.url.clone(),
            headers,
            oauth: None,
            enabled: true,
            timeout: Some(1),
        })
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(
            self.url
                .strip_prefix("http://")
                .unwrap()
                .strip_suffix("/mcp")
                .unwrap(),
        );
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> String {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut bytes = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) && Instant::now() < deadline =>
            {
                continue;
            }
            Err(error) => panic!("read mock MCP request: {error}"),
        };
        bytes.extend_from_slice(&buf[..n]);
        let Some(header_end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&bytes[..header_end]).to_ascii_lowercase();
        let content_length = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        if bytes.len() >= header_end + 4 + content_length {
            break;
        }
    }
    String::from_utf8_lossy(&bytes).to_string()
}

fn handle_request(stream: &mut TcpStream, mode: Mode, seen: &Arc<Mutex<Seen>>) {
    if matches!(mode, Mode::Timeout) {
        thread::sleep(Duration::from_millis(1500));
        return;
    }
    let request = read_http_request(stream);
    if request.is_empty() {
        return;
    }
    let mut parts = request.split("\r\n\r\n");
    let head = parts.next().unwrap_or("");
    let body = parts.next().unwrap_or("");
    let request_line = head.lines().next().unwrap_or("");
    if matches!(mode, Mode::HangingPost) && request_line.starts_with("POST ") {
        seen.lock().unwrap().post_started = true;
        thread::sleep(Duration::from_millis(1500));
        return;
    }

    if request_line.starts_with("POST ") {
        let authorization = head
            .lines()
            .find(|line| line.to_ascii_lowercase().starts_with("authorization:"))
            .unwrap_or("")
            .to_string();
        let mut seen = seen.lock().unwrap();
        seen.post_count += 1;
        seen.authorization_headers.push(authorization.clone());
        if matches!(mode, Mode::OAuthRequireNewToken)
            && !authorization.contains("Bearer new-access-token")
        {
            drop(seen);
            write_response(stream, "401 Unauthorized", "text/plain", "unauthorized");
            return;
        }
        if matches!(mode, Mode::OAuth401ThenOk) {
            let count = seen.post_count;
            drop(seen);
            if count == 1 {
                write_response(stream, "401 Unauthorized", "text/plain", "unauthorized");
                return;
            }
            if !authorization.contains("Bearer new-access-token") {
                write_response(stream, "401 Unauthorized", "text/plain", "unauthorized");
                return;
            }
        }
    }

    if request_line.starts_with("GET ") {
        match mode {
            Mode::SsePriming => write_response(
                stream,
                "200 OK",
                "text/event-stream",
                "id: priming-1\nretry: 1000\ndata:\n\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\",\"params\":{}}\n\n",
            ),
            Mode::AsyncAcceptedGetClosed => {
                write_response(stream, "200 OK", "text/event-stream", "")
            }
            Mode::HangingGetSse | Mode::HangingGetHeaders => {
                let mut state = seen.lock().unwrap();
                state.get_open = true;
                state.active_gets += 1;
                drop(state);
                if matches!(mode, Mode::HangingGetSse) {
                    hold_sse_stream_open(stream, seen);
                } else {
                    hold_get_headers_open(stream, seen);
                }
            }
            _ => write_response(stream, "405 Method Not Allowed", "text/plain", "no"),
        }
        return;
    }
    if request_line.starts_with("DELETE ") {
        let authorization = head
            .lines()
            .find(|line| line.to_ascii_lowercase().starts_with("authorization:"))
            .unwrap_or("")
            .to_string();
        let mut seen = seen.lock().unwrap();
        seen.deleted = true;
        seen.delete_authorization_headers.push(authorization);
        drop(seen);
        write_response(stream, "204 No Content", "text/plain", "");
        return;
    }
    if matches!(mode, Mode::StatusError) {
        write_response(
            stream,
            "500 Internal Server Error",
            "text/plain",
            &"x".repeat(2048),
        );
        return;
    }
    if matches!(mode, Mode::StatusBearerSecret) {
        write_response(
            stream,
            "500 Internal Server Error",
            "text/plain",
            "upstream failed with Bearer sk-test-not-a-real-secret-token and key-test-not-real",
        );
        return;
    }
    if matches!(mode, Mode::UnauthorizedEchoAuthorization) {
        let authorization = head
            .lines()
            .find(|line| line.to_ascii_lowercase().starts_with("authorization:"))
            .unwrap_or("authorization: <missing>");
        write_response(stream, "401 Unauthorized", "text/html", authorization);
        return;
    }
    if matches!(mode, Mode::Unauthorized) {
        write_response(stream, "401 Unauthorized", "text/html", &"u".repeat(2048));
        return;
    }
    if matches!(mode, Mode::AuthRequiredMetadata) {
        write_response_with_headers(
            stream,
            "401 Unauthorized",
            "text/plain",
            "oauth required",
            &[
                "WWW-Authenticate: Bearer resource_metadata=\"http://127.0.0.1/.well-known/oauth-protected-resource\"",
            ],
        );
        return;
    }
    if matches!(mode, Mode::OversizedJsonResponse) {
        write_response(
            stream,
            "200 OK",
            "application/json",
            &"{".repeat(MAX_MCP_HTTP_RESPONSE_BYTES + 1),
        );
        return;
    }
    let value: Value = serde_json::from_str(body).unwrap_or_else(|_| json!({}));
    let method = value.get("method").and_then(Value::as_str).unwrap_or("");
    let id = value.get("id").cloned().unwrap_or(json!(1));
    if value.get("id").is_some() {
        seen.lock().unwrap().request_ids.push(id.clone());
    }
    if matches!(mode, Mode::SessionMismatch)
        && method != "initialize"
        && method != "notifications/initialized"
        && !head
            .to_ascii_lowercase()
            .contains("mcp-session-id: session-1")
    {
        write_response(stream, "404 Not Found", "text/plain", "missing session");
        return;
    }
    match method {
        "initialize" if matches!(mode, Mode::SessionMismatch) => write_response_with_headers(
            stream,
            "200 OK",
            "application/json",
            &format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"protocolVersion\":\"2025-03-26\",\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"mock-http\",\"version\":\"1\"}}}}}}"
            ),
            &["Mcp-Session-Id: session-1"],
        ),
        "initialize" if matches!(mode, Mode::AsyncAcceptedGetClosed) => {
            write_response_with_headers(
                stream,
                "200 OK",
                "application/json",
                &format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"protocolVersion\":\"2025-03-26\",\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"mock-http\",\"version\":\"1\"}}}}}}"
                ),
                &[],
            )
        }
        "initialize" => write_response_with_headers(
            stream,
            "200 OK",
            "application/json",
            &format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"protocolVersion\":\"2025-03-26\",\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"mock-http\",\"version\":\"1\"}}}}}}"
            ),
            &["Mcp-Session-Id: session-1"],
        ),
        "notifications/initialized" => write_response(stream, "204 No Content", "text/plain", ""),
        "tools/list" => {
            let lower = head.to_ascii_lowercase();
            let mut seen = seen.lock().unwrap();
            seen.session_on_list = lower.contains("mcp-session-id: session-1");
            seen.protocol_on_list = lower.contains("mcp-protocol-version: 2025-03-26");
            write_response(
                stream,
                "200 OK",
                "application/json",
                &format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"tools\":[{{\"name\":\"echo\",\"description\":\"Echo\",\"inputSchema\":{{\"type\":\"object\"}}}}]}}}}"
                ),
            );
        }
        "tools/call" if matches!(mode, Mode::AsyncAcceptedGetClosed) => {
            write_response(stream, "202 Accepted", "text/plain", "")
        }
        "tools/call" if matches!(mode, Mode::PostSse) => write_response(
            stream,
            "200 OK",
            "text/event-stream",
            &format!(
                "data: {{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"content\":[{{\"type\":\"text\",\"text\":\"ok-sse\"}}],\"isError\":false}}}}\n\n"
            ),
        ),
        "tools/call" if matches!(mode, Mode::MalformedSse) => write_response(
            stream,
            "200 OK",
            "text/event-stream",
            "data: {not json}\n\n",
        ),
        "tools/call" => write_response(
            stream,
            "200 OK",
            "application/json",
            &format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{{\"content\":[{{\"type\":\"text\",\"text\":\"ok\"}}],\"isError\":false}}}}"
            ),
        ),
        _ => write_response(stream, "404 Not Found", "text/plain", "missing"),
    }
}

fn hold_get_headers_open(stream: &mut TcpStream, seen: &Arc<Mutex<Seen>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let mut byte = [0u8; 1];
    if matches!(stream.read(&mut byte), Ok(0) | Err(_)) {
        let mut seen = seen.lock().unwrap();
        seen.get_peer_closed = true;
        seen.active_gets = seen.active_gets.saturating_sub(1);
        seen.peer_closed_gets += 1;
    }
}

fn hold_sse_stream_open(stream: &mut TcpStream, seen: &Arc<Mutex<Seen>>) {
    let response =
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: keep-alive\r\n\r\n";
    stream.write_all(response.as_bytes()).unwrap();
    stream.flush().unwrap();
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let mut byte = [0u8; 1];
    if matches!(stream.read(&mut byte), Ok(0) | Err(_)) {
        let mut seen = seen.lock().unwrap();
        seen.get_peer_closed = true;
        seen.active_gets = seen.active_gets.saturating_sub(1);
        seen.peer_closed_gets += 1;
    }
}

fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    write_response_with_headers(stream, status, content_type, body, &[]);
}

fn write_response_with_headers(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &str,
    extra: &[&str],
) {
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for header in extra {
        response.push_str(header);
        response.push_str("\r\n");
    }
    response.push_str("\r\n");
    response.push_str(body);
    let _ = stream.write_all(response.as_bytes());
}

#[test]
fn http_initializes_lists_calls_and_deletes_session() {
    let server = MockServer::start(Mode::NormalJson);
    let mut client = McpClient::connect(&server.config()).unwrap();
    let init = client.initialize().unwrap();
    assert_eq!(init.server_info.name, "mock-http");
    let tools = client.list_tools().unwrap();
    assert_eq!(tools[0].name, "echo");
    let result = client
        .call_tool("echo", Some(json!({"text":"hi"})))
        .unwrap();
    assert!(matches!(&result.content[0], ContentBlock::Text { text } if text == "ok"));
    client.shutdown();
    let seen = server.seen.lock().unwrap();
    assert!(seen.session_on_list);
    assert!(seen.protocol_on_list);
    assert!(seen.deleted);
}

#[test]
fn http_parses_post_sse_response() {
    let server = MockServer::start(Mode::PostSse);
    let mut client = McpClient::connect(&server.config()).unwrap();
    client.initialize().unwrap();
    let result = client.call_tool("echo", None).unwrap();
    assert!(matches!(&result.content[0], ContentBlock::Text { text } if text == "ok-sse"));
    client.shutdown();
}

#[test]
fn http_get_sse_unsupported_does_not_break_post_flow() {
    let server = MockServer::start(Mode::GetUnsupported);
    let mut client = McpClient::connect(&server.config()).unwrap();
    client.initialize().unwrap();
    assert_eq!(client.list_tools().unwrap().len(), 1);
    client.shutdown();
}

#[test]
fn http_status_error_body_is_capped() {
    let server = MockServer::start(Mode::StatusError);
    let client = McpClient::connect(&server.config()).unwrap();
    let error = client.initialize().unwrap_err().to_string();
    assert!(error.contains("500"), "{error}");
    assert!(error.len() < 1200, "{}", error.len());
}

#[test]
fn http_success_json_body_is_capped() {
    let server = MockServer::start(Mode::OversizedJsonResponse);
    let client = McpClient::connect(&server.config()).unwrap();
    let error = client.initialize().unwrap_err().to_string();
    assert!(error.contains("response body"), "{error}");
    assert!(error.contains("exceeded"), "{error}");
}

#[test]
fn http_get_sse_priming_does_not_break_post_flow() {
    let server = MockServer::start(Mode::SsePriming);
    let mut client = McpClient::connect(&server.config()).unwrap();
    client.initialize().unwrap();
    assert_eq!(client.list_tools().unwrap().len(), 1);
    client.shutdown();
}

#[test]
fn http_pending_async_response_fails_when_get_sse_closes() {
    let server = MockServer::start(Mode::AsyncAcceptedGetClosed);
    let mut client = McpClient::connect(&server.config()).unwrap();
    client.initialize().unwrap();

    let started = std::time::Instant::now();
    let error = client.call_tool("echo", None).unwrap_err().to_string();

    assert!(error.contains("GET SSE unavailable"), "{error}");
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "elapsed: {:?}",
        started.elapsed()
    );
    client.shutdown();
}

#[test]
fn http_shutdown_is_bounded_when_get_sse_read_stalls() {
    let server = MockServer::start(Mode::HangingGetSse);
    let mut client = McpClient::connect(&server.config()).unwrap();
    client.initialize().unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    while !server.seen.lock().unwrap().get_open && std::time::Instant::now() < deadline {
        thread::yield_now();
    }
    let started = std::time::Instant::now();
    client.shutdown();

    assert!(started.elapsed() < Duration::from_millis(1500));
    let seen = server.seen.lock().unwrap();
    assert!(seen.get_open);
    assert!(seen.get_peer_closed);
    assert!(seen.deleted);
    drop(seen);
    client.shutdown();
}

#[test]
fn http_timeout_is_bounded() {
    let server = MockServer::start(Mode::Timeout);
    let client = McpClient::connect(&server.config()).unwrap();
    let error = client.initialize().unwrap_err().to_string();
    assert!(error.contains("timed out"), "{error}");
    assert!(!error.contains(&server.url), "{error}");
    let error = client.initialize().unwrap_err().to_string();
    assert!(error.contains("closed"), "{error}");
}

#[test]
fn http_malformed_sse_returns_bounded_error() {
    let server = MockServer::start(Mode::MalformedSse);
    let mut client = McpClient::connect(&server.config()).unwrap();
    client.initialize().unwrap();
    let error = client.call_tool("echo", None).unwrap_err().to_string();
    assert!(error.contains("SSE JSON parse failed"), "{error}");
    assert!(!error.contains("{not json}"), "{error}");
    client.shutdown();
}

#[test]
fn http_session_tracking_and_multiple_request_ids_work() {
    let server = MockServer::start(Mode::SessionMismatch);
    let mut client = McpClient::connect(&server.config()).unwrap();
    client.initialize().unwrap();
    client.list_tools().unwrap();
    client.call_tool("echo", None).unwrap();
    client.shutdown();
    let seen = server.seen.lock().unwrap();
    assert!(seen.session_on_list);
    assert!(seen.protocol_on_list);
    assert!(seen.request_ids.windows(2).all(|pair| pair[0] != pair[1]));
}

#[test]
fn http_401_error_body_is_capped() {
    let server = MockServer::start(Mode::Unauthorized);
    let client = McpClient::connect(&server.config()).unwrap();
    let error = client.initialize().unwrap_err().to_string();
    assert!(error.contains("401"), "{error}");
    assert!(error.len() < 1200, "{}", error.len());
}

#[test]
fn http_401_error_omits_body_echoing_resolved_header_secret() {
    let server = MockServer::start(Mode::UnauthorizedEchoAuthorization);
    let mut headers = BTreeMap::new();
    headers.insert(
        "Authorization".to_string(),
        "test-token-from-env-123".to_string(),
    );
    let client = McpClient::connect(&server.config_with_headers(headers)).unwrap();

    let error = client.initialize().unwrap_err().to_string();

    assert!(error.contains("401"), "{error}");
    assert!(!error.contains("test-token-from-env-123"), "{error}");
    assert!(!error.contains("authorization:"), "{error}");
}

#[test]
fn http_500_error_redacts_common_secret_patterns() {
    let server = MockServer::start(Mode::StatusBearerSecret);
    let client = McpClient::connect(&server.config()).unwrap();

    let error = client.initialize().unwrap_err().to_string();

    assert!(error.contains("500"), "{error}");
    assert!(error.contains("[REDACTED]"), "{error}");
    assert!(
        !error.contains("sk-test-not-a-real-secret-token"),
        "{error}"
    );
    assert!(!error.contains("key-test-not-real"), "{error}");
}

#[test]
fn http_manager_status_does_not_leak_401_echoed_header_secret() {
    let server = MockServer::start(Mode::UnauthorizedEchoAuthorization);
    let mut headers = BTreeMap::new();
    headers.insert(
        "Authorization".to_string(),
        "manager-token-from-env-123".to_string(),
    );
    let mut settings = crate::config::McpServersSettings::new();
    settings.insert(
        "remote".to_string(),
        match server.config_with_headers(headers) {
            McpServerConfig::Http(config) => McpServerConfig::Http(config),
            McpServerConfig::Stdio(_) => unreachable!(),
        },
    );

    let manager = crate::mcp::manager::McpManager::from_settings(&settings);
    let Some(crate::mcp::manager::McpServerStatus::Failed { error, .. }) =
        manager.statuses().get("remote")
    else {
        panic!("expected failed MCP status")
    };

    assert!(error.contains("401"), "{error}");
    assert!(!error.contains("manager-token-from-env-123"), "{error}");
}

#[test]
fn http_401_with_resource_metadata_suggests_oauth_without_leaking_header() {
    let server = MockServer::start(Mode::AuthRequiredMetadata);
    let mut settings = crate::config::McpServersSettings::new();
    settings.insert(
        "remote".to_string(),
        match server.config() {
            McpServerConfig::Http(config) => McpServerConfig::Http(config),
            McpServerConfig::Stdio(_) => unreachable!(),
        },
    );

    let manager = crate::mcp::manager::McpManager::from_settings(&settings);
    let Some(crate::mcp::manager::McpServerStatus::Failed { error, .. }) =
        manager.statuses().get("remote")
    else {
        panic!("expected failed MCP status")
    };

    assert!(error.contains("server appears to require OAuth"), "{error}");
    assert!(
        error.contains("mcpServers.remote.oauth to .mcp.json"),
        "{error}"
    );
    assert!(error.contains("magi-code mcp login remote"), "{error}");
    assert!(!error.contains("resource_metadata"), "{error}");
}

#[test]
fn http_precanceled_request_returns_without_posting() {
    let server = MockServer::start(Mode::NormalJson);
    let client = McpClient::connect(&server.config()).unwrap();
    let cancel_flag = Arc::new(AtomicBool::new(true));
    let cancellation = AgentCancellation::new(cancel_flag);

    let error = client
        .send_request_cancellable("tools/list", None, &cancellation)
        .unwrap_err()
        .to_string();

    assert!(error.contains("prompt canceled"), "{error}");
    assert!(server.seen.lock().unwrap().request_ids.is_empty());
}

#[test]
fn http_cancellation_after_post_starts_waits_for_configured_timeout() {
    let server = MockServer::start(Mode::HangingPost);
    let http_config = match server.config() {
        McpServerConfig::Http(config) => config,
        McpServerConfig::Stdio(_) => unreachable!(),
    };
    let connection = Arc::new(HttpConnection::connect(&http_config).unwrap());
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let cancellation = AgentCancellation::new(Arc::clone(&cancel_flag));
    let request_connection = Arc::clone(&connection);
    let request = thread::spawn(move || {
        request_connection
            .send_request(
                RequestId::Number(1),
                METHOD_INITIALIZE,
                None,
                Some(&cancellation),
            )
            .unwrap_err()
            .to_string()
    });

    let deadline = Instant::now() + Duration::from_millis(500);
    while !server.seen.lock().unwrap().post_started && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    let post_started = server.seen.lock().unwrap().post_started;
    let canceled_at = Instant::now();
    cancel_flag.store(true, Ordering::SeqCst);
    let error = request.join().unwrap();
    let elapsed = canceled_at.elapsed();

    assert!(
        post_started,
        "mock server did not observe the in-flight POST"
    );
    assert!(
        elapsed >= Duration::from_millis(700),
        "cancellation interrupted blocking POST unexpectedly: {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "request exceeded timeout bound: {elapsed:?}"
    );
    assert_eq!(error, "MCP request timed out after 1s");
    assert!(!error.contains(&server.url), "{error}");
    let error = connection
        .send_request(RequestId::Number(2), METHOD_INITIALIZE, None, None)
        .unwrap_err()
        .to_string();
    assert!(error.contains("closed"), "{error}");
}

#[test]
fn http_get_sse_redirect_does_not_contact_second_origin() {
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    target.set_nonblocking(true).unwrap();
    let target_url = format!("http://{}/mcp", target.local_addr().unwrap());
    let origin = TcpListener::bind("127.0.0.1:0").unwrap();
    origin.set_nonblocking(true).unwrap();
    let config = McpHttpServerConfig {
        url: format!("http://{}/mcp", origin.local_addr().unwrap()),
        headers: BTreeMap::from([(
            "X-Api-Key".to_string(),
            "get-redirect-test-secret".to_string(),
        )]),
        oauth: None,
        enabled: true,
        timeout: Some(1),
    };
    let client = HttpConnection::connect(&config).unwrap();
    *client.session_id.lock().unwrap() = Some("get-redirect-test-session".to_string());
    client.start_notification_stream();

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut stream = loop {
        match origin.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "GET origin received no request");
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("GET origin accept failed: {error}"),
        }
    };
    let request = read_http_request(&mut stream).to_ascii_lowercase();
    assert!(request.starts_with("get /mcp http/1.1\r\n"));
    assert!(request.contains("accept: text/event-stream, application/json\r\n"));
    assert!(request.contains("x-api-key: get-redirect-test-secret\r\n"));
    assert!(request.contains("mcp-session-id: get-redirect-test-session\r\n"));
    write_response_with_headers(
        &mut stream,
        "307 Temporary Redirect",
        "text/plain",
        "redirect",
        &[&format!("Location: {target_url}")],
    );
    drop(stream);

    let get_thread = client.get_thread.lock().unwrap();
    let get_thread = get_thread.as_ref().unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !get_thread.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        matches!(target.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock),
        "GET/SSE redirect contacted the second origin"
    );
    assert!(get_thread.is_finished());
    let unavailable = client.notification_stream_unavailable.lock().unwrap();
    assert!(unavailable.as_ref().unwrap().contains("status 307"));
}

#[test]
fn http_redirect_does_not_send_headers_to_second_origin() {
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    target.set_nonblocking(true).unwrap();
    let target_url = format!("http://{}/mcp", target.local_addr().unwrap());
    let origin = TcpListener::bind("127.0.0.1:0").unwrap();
    origin.set_nonblocking(true).unwrap();
    let origin_url = format!("http://{}/mcp", origin.local_addr().unwrap());
    let origin_thread = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match origin.accept() {
                Ok((mut stream, _)) => {
                    let request = read_http_request(&mut stream).to_ascii_lowercase();
                    assert!(request.contains("x-team: platform"), "{request}");
                    assert!(
                        request.contains("authorization: bearer redirect-test-token"),
                        "{request}"
                    );
                    write_response_with_headers(
                        &mut stream,
                        "302 Found",
                        "text/plain",
                        "redirect",
                        &[&format!("Location: {target_url}")],
                    );
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        panic!("redirect origin received no request");
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("redirect origin accept failed: {error}"),
            }
        }
    });
    let mut headers = BTreeMap::new();
    headers.insert("X-Team".to_string(), "platform".to_string());
    headers.insert(
        "Authorization".to_string(),
        "Bearer redirect-test-token".to_string(),
    );
    let config = McpHttpServerConfig {
        url: origin_url,
        headers,
        oauth: None,
        enabled: true,
        timeout: Some(1),
    };
    let client = HttpConnection::connect(&config).unwrap();
    let error = client
        .send_request(RequestId::Number(1), METHOD_INITIALIZE, None, None)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("status 302") || error.contains("unexpected status"),
        "{error}"
    );
    origin_thread.join().unwrap();
    thread::sleep(Duration::from_millis(100));
    assert!(
        matches!(target.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    );
}

#[test]
fn http_debug_output_redacts_header_values() {
    let mut headers = BTreeMap::new();
    headers.insert("X-Team".to_string(), "literal-secret-value".to_string());
    let config = McpHttpServerConfig {
        url: "http://localhost/mcp?token=url-secret#frag".to_string(),
        headers,
        oauth: None,
        enabled: true,
        timeout: Some(1),
    };
    let connection = HttpConnection::connect(&config).unwrap();
    let debug = format!("{connection:?}");
    assert!(debug.contains("http://localhost/mcp"), "{debug}");
    assert!(!debug.contains("literal-secret-value"), "{debug}");
    assert!(!debug.contains("url-secret"), "{debug}");
    assert!(!debug.contains("token="), "{debug}");
}

#[test]
fn http_error_strips_url_query_and_header_values() {
    let server = MockServer::start(Mode::StatusError);
    let mut headers = BTreeMap::new();
    headers.insert("X-Team".to_string(), "literal-secret-value".to_string());
    let config = McpHttpServerConfig {
        url: format!("{}?token=url-secret#frag", server.url),
        headers,
        oauth: None,
        enabled: true,
        timeout: Some(1),
    };
    let client = McpClient::connect(&McpServerConfig::Http(config)).unwrap();
    let error = client.initialize().unwrap_err().to_string();
    assert!(error.contains("500"), "{error}");
    assert!(!error.contains("literal-secret-value"), "{error}");
    assert!(!error.contains("url-secret"), "{error}");
    assert!(!error.contains("token="), "{error}");
}

#[test]
fn oauth_runtime_rejects_static_authorization_with_oauth() {
    let temp = tempfile::TempDir::new().unwrap();
    let server = MockServer::start(Mode::NormalJson);
    let mut config = match oauth_config(&server.url) {
        McpServerConfig::Http(config) => config,
        McpServerConfig::Stdio(_) => unreachable!(),
    };
    config.headers.insert(
        "Authorization".to_string(),
        "Bearer static-token".to_string(),
    );

    let error = HttpConnection::connect_named(Some("remote"), &config, Some(temp.path()))
        .unwrap_err()
        .to_string();

    assert!(
        error.contains("cannot be combined") || error.contains("Authorization"),
        "{error}"
    );
}

#[test]
fn oauth_http_injects_authorization_header() {
    let temp = tempfile::TempDir::new().unwrap();
    let server = MockServer::start(Mode::OAuthRequireNewToken);
    write_oauth_token(
        temp.path(),
        "remote",
        &server.url,
        "new-access-token",
        None,
        3600,
    );
    let config = oauth_config(&server.url);

    let mut client = McpClient::connect_named(Some("remote"), &config, Some(temp.path())).unwrap();
    client.initialize().unwrap();
    client.shutdown();

    let seen = server.seen.lock().unwrap();
    assert!(
        seen.authorization_headers
            .iter()
            .any(|h| h.contains("Bearer new-access-token"))
    );
    assert!(!format!("{:?}", seen.authorization_headers).contains("refresh-token"));
}

#[test]
fn oauth_http_injects_authorization_header_on_delete() {
    let _env = crate::test_support::env::env_lock();
    let temp = tempfile::TempDir::new().unwrap();
    let server = MockServer::start(Mode::OAuthRequireNewToken);
    write_oauth_token(
        temp.path(),
        "remote",
        &server.url,
        "new-access-token",
        None,
        3600,
    );
    let config = oauth_config(&server.url);

    let mut client = McpClient::connect_named(Some("remote"), &config, Some(temp.path())).unwrap();
    client.initialize().unwrap();
    client.shutdown();

    let seen = server.seen.lock().unwrap();
    assert!(seen.deleted);
    assert!(
        seen.delete_authorization_headers
            .iter()
            .any(|h| h.contains("Bearer new-access-token")),
        "{:?}",
        seen.delete_authorization_headers
    );
}

#[test]
fn oauth_http_proactively_refreshes_expired_token() {
    let temp = tempfile::TempDir::new().unwrap();
    let server = MockServer::start(Mode::OAuthRequireNewToken);
    let token_endpoint = serve_token_endpoint("new-access-token", None);
    write_oauth_token(
        temp.path(),
        "remote",
        &server.url,
        "old-access-token",
        Some(&token_endpoint),
        -60,
    );
    let config = oauth_config(&server.url);

    let mut client = McpClient::connect_named(Some("remote"), &config, Some(temp.path())).unwrap();
    client.initialize().unwrap();
    client.shutdown();

    let stored = crate::mcp::oauth::read_token(temp.path(), "remote")
        .unwrap()
        .unwrap();
    assert_eq!(stored.access_token, "new-access-token");
}

#[test]
fn oauth_http_retries_401_once_after_refresh() {
    let temp = tempfile::TempDir::new().unwrap();
    let server = MockServer::start(Mode::OAuth401ThenOk);
    let token_endpoint = serve_token_endpoint("new-access-token", None);
    write_oauth_token(
        temp.path(),
        "remote",
        &server.url,
        "old-access-token",
        Some(&token_endpoint),
        3600,
    );
    let config = oauth_config(&server.url);

    let mut client = McpClient::connect_named(Some("remote"), &config, Some(temp.path())).unwrap();
    client.initialize().unwrap();
    client.shutdown();

    assert!(server.seen.lock().unwrap().post_count >= 2);
}

#[test]
fn oauth_get_worker_discovers_refreshes_and_delivers_authorization() {
    check_oauth_get_worker(false);
}

#[test]
fn oauth_get_worker_refresh_failure_is_redacted_and_best_effort() {
    check_oauth_get_worker(true);
}

fn check_oauth_get_worker(reject_refresh: bool) {
    let temp = tempfile::TempDir::new().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let url = format!("{base}/mcp");
    let mut responses = vec![
            (
                "GET /.well-known/oauth-protected-resource ",
                "200 OK",
                json!({"resource": url, "authorization_servers": [base]}).to_string(),
            ),
            (
                "GET /.well-known/oauth-authorization-server ",
                "200 OK",
                json!({
                    "issuer": base,
                    "authorization_endpoint": format!("{base}/authorize"),
                    "token_endpoint": format!("{base}/token"),
                    "code_challenge_methods_supported": ["S256"]
                }).to_string(),
            ),
            (
                "POST /token ",
                if reject_refresh { "400 Bad Request" } else { "200 OK" },
                if reject_refresh {
                    json!({"error": "invalid_grant", "error_description": "refresh-token"})
                } else {
                    json!({"access_token": "new-access-token", "token_type": "Bearer", "expires_in": 3600})
                }.to_string(),
            ),
        ];
    if !reject_refresh {
        responses.push(("GET /mcp ", "405 Method Not Allowed", String::new()));
    }
    let server = thread::spawn(move || {
        for (expected_request, status, body) in responses {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(Instant::now() < deadline, "OAuth GET request missing");
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("accept OAuth GET request: {error}"),
                }
            };
            let request = read_http_request(&mut stream);
            assert!(request.starts_with(expected_request));
            if expected_request == "POST /token " {
                assert!(request.contains("grant_type=refresh_token"));
            } else if expected_request == "GET /mcp " {
                assert!(request.lines().any(|line| {
                    line.eq_ignore_ascii_case("authorization: Bearer new-access-token")
                }));
            }
            write_response(&mut stream, status, "application/json", &body);
        }
    });
    write_oauth_token(temp.path(), "remote", &url, "old-access-token", None, -60);
    let McpServerConfig::Http(config) = oauth_config(&url) else {
        unreachable!();
    };
    let mut connection =
        HttpConnection::connect_named(Some("remote"), &config, Some(temp.path())).unwrap();
    // Start GET directly so POST cannot refresh the token before the worker does.
    connection.start_notification_stream();
    // Release the connection's provider reference while GET is running.
    connection.token_provider.take();
    let worker = connection.get_thread.lock().unwrap().take().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !worker.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(worker.is_finished(), "OAuth GET worker did not finish");
    worker.join().expect("OAuth GET worker panicked");
    server.join().expect("OAuth mock server panicked");
    assert!(!connection.closed.load(Ordering::SeqCst));
    let unavailable = connection.notification_stream_unavailable.lock().unwrap();
    let error = unavailable
        .as_ref()
        .expect("GET failure should be recorded");
    if reject_refresh {
        assert!(error.contains("run magi-code mcp login remote"));
    } else {
        assert!(error.contains("405"));
        let stored = crate::mcp::oauth::read_token(temp.path(), "remote")
            .unwrap()
            .unwrap();
        assert_eq!(stored.access_token, "new-access-token");
    }
    for secret in ["old-access-token", "new-access-token", "refresh-token"] {
        assert!(!error.contains(secret));
    }
}

fn oauth_config(url: &str) -> McpServerConfig {
    McpServerConfig::Http(McpHttpServerConfig {
        url: url.to_string(),
        headers: BTreeMap::new(),
        oauth: Some(crate::config::McpOAuthConfig {
            client_id: Some("client-1".to_string()),
            scopes: Vec::new(),
            authorization_server: None,
        }),
        enabled: true,
        timeout: Some(2),
    })
}

fn write_oauth_token(
    mc_home: &std::path::Path,
    server_name: &str,
    server_url: &str,
    access_token: &str,
    token_endpoint: Option<&str>,
    expires_offset_seconds: i64,
) {
    crate::mcp::oauth::write_token(
        mc_home,
        server_name,
        &crate::mcp::oauth::StoredToken {
            client_id: "client-1".to_string(),
            access_token: access_token.to_string(),
            refresh_token: Some("refresh-token".to_string()),
            expires_at: Some(chrono::Utc::now().timestamp() + expires_offset_seconds),
            granted_scopes: Vec::new(),
            client_secret: None,
            authorization_server: None,
            issuer: None,
            token_endpoint: token_endpoint.map(ToString::to_string),
            resource: None,
            server_url: server_url.to_string(),
            token_received_at: chrono::Utc::now().timestamp(),
        },
    )
    .unwrap();
}

fn serve_token_endpoint(access_token: &'static str, refresh_token: Option<&'static str>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).unwrap();
        let request = String::from_utf8_lossy(&buf[..n]);
        assert!(request.contains("grant_type=refresh_token"), "{request}");
        assert!(!request.contains("new-access-token"), "{request}");
        let refresh = refresh_token
            .map(|token| format!(",\"refresh_token\":\"{token}\""))
            .unwrap_or_default();
        let body = format!(
            "{{\"access_token\":\"{access_token}\",\"token_type\":\"Bearer\",\"expires_in\":3600{refresh}}}"
        );
        write_response(&mut stream, "200 OK", "application/json", &body);
    });
    format!("http://{addr}/token")
}

#[test]
fn http_shutdown_cancels_get_before_headers() {
    let server = MockServer::start(Mode::HangingGetHeaders);
    let mut client = McpClient::connect(&server.config()).unwrap();
    client.initialize().unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    while !server.seen.lock().unwrap().get_open && Instant::now() < deadline {
        thread::yield_now();
    }
    client.shutdown();
    let seen = server.seen.lock().unwrap();
    assert_eq!(seen.active_gets, 0);
    assert_eq!(seen.peer_closed_gets, 1);
}

#[test]
fn http_repeated_shutdown_lifecycles_close_every_get_peer() {
    let server = MockServer::start(Mode::HangingGetSse);
    for cycle in 0..3 {
        let mut client = McpClient::connect(&server.config()).unwrap();
        client.initialize().unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        while server.seen.lock().unwrap().active_gets == 0 && Instant::now() < deadline {
            thread::yield_now();
        }
        client.shutdown();
        let seen = server.seen.lock().unwrap();
        assert_eq!(seen.active_gets, 0, "cycle {cycle}");
        assert_eq!(seen.peer_closed_gets, cycle + 1, "cycle {cycle}");
    }
}

#[test]
fn http_pending_tools_call_gets_one_closed_result_across_repeated_shutdown() {
    let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
    let (sender, receiver) = mpsc::sync_channel(1);
    pending.lock().unwrap().insert(RequestId::Number(1), sender);
    fail_pending(
        &pending,
        McpError::Transport("MCP HTTP server closed".to_string()),
    );
    fail_pending(
        &pending,
        McpError::Transport("MCP HTTP server closed".to_string()),
    );
    assert_eq!(
        receiver.recv().unwrap().unwrap_err().to_string(),
        "MCP transport error: MCP HTTP server closed",
    );
    assert!(receiver.try_recv().is_err());
    assert!(pending.lock().unwrap().is_empty());
}

#[test]
fn bound_text_truncates_at_utf8_char_boundary() {
    assert_eq!(bound_text("éx", 1), "...");
    assert_eq!(bound_text("éx", 2), "é...");
}

#[test]
fn sanitize_url_strips_query_and_fragment() {
    assert_eq!(
        sanitize_url("https://example.test/mcp?token=secret#frag"),
        "https://example.test/mcp"
    );
}
