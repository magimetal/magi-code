mod post;
mod stream;

use crate::{
    cancellation::AgentCancellation,
    config::{DEFAULT_MCP_TIMEOUT_SECONDS, McpHttpServerConfig},
    mcp::{
        McpError, McpResult,
        jsonrpc::{JsonRpcMessage, JsonRpcNotification, JsonRpcRequest, RequestId},
        oauth::{TokenProvider, parse_www_authenticate_resource_metadata},
        protocol::{
            METHOD_CANCELLED, METHOD_INITIALIZE, METHOD_INITIALIZED, SUPPORTED_PROTOCOL_VERSIONS,
            cancelled_params,
        },
        server_messages::ServerMessages,
    },
};
use post::{HttpEngine, SessionHeaders, WireRequest};
use reqwest::{
    Client, Method, Response, StatusCode,
    header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue, WWW_AUTHENTICATE},
};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::sync::{mpsc as async_mpsc, oneshot, watch};

const MAX_MCP_HTTP_RESPONSE_BYTES: usize = 10 * 1024 * 1024;
const HEADER_MCP_SESSION_ID: &str = "Mcp-Session-Id";
const HEADER_MCP_PROTOCOL_VERSION: &str = "MCP-Protocol-Version";
const ACCEPT_POST: &str = "application/json, text/event-stream";
const HTTP_SHUTDOWN_REQUEST_TIMEOUT: Duration = Duration::from_millis(500);
const MAX_PENDING: usize = 32;
const POLL_CANCEL: Duration = Duration::from_millis(25);

pub(crate) struct HttpConnection {
    shared: Arc<Shared>,
    runtime: tokio::runtime::Handle,
    worker: Mutex<Option<JoinHandle<()>>>,
    pub(crate) server_messages: Arc<ServerMessages>,
}

struct Session {
    headers: Mutex<SessionHeaders>,
    legacy_pending: Mutex<HashMap<RequestId, oneshot::Sender<McpResult<Value>>>>,
    listener_started: AtomicBool,
}

struct Shared {
    engine: HttpEngine,
    timeout: Duration,
    session: Arc<Session>,
    active: AtomicUsize,
    shutdown: watch::Sender<bool>,
    controls: async_mpsc::Sender<Value>,
    server_messages: Arc<ServerMessages>,
}

impl std::fmt::Debug for HttpConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpConnection")
            .field("url", &self.shared.engine.display_url)
            .field("timeout", &self.shared.timeout)
            .finish_non_exhaustive()
    }
}

impl HttpConnection {
    pub(crate) fn connect_named(
        server_name: Option<&str>,
        config: &McpHttpServerConfig,
        mc_home: Option<&std::path::Path>,
    ) -> McpResult<Self> {
        let mut headers = crate::mcp::headers::resolve_http_headers(&config.headers)?;
        if config.oauth.is_some()
            && (headers.contains_key(AUTHORIZATION) || headers.contains_key("Proxy-Authorization"))
        {
            return Err(McpError::Config("MCP HTTP OAuth cannot be combined with Authorization or Proxy-Authorization headers".to_owned()));
        }
        for name in [
            HEADER_MCP_SESSION_ID,
            HEADER_MCP_PROTOCOL_VERSION,
            "Last-Event-ID",
            "Accept",
            "Content-Type",
        ] {
            headers.remove(name);
        }
        for value in headers.values_mut() {
            value.set_sensitive(true);
        }
        let timeout = Duration::from_secs(config.timeout.unwrap_or(DEFAULT_MCP_TIMEOUT_SECONDS));
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(timeout)
            .build()
            .map_err(sanitize_reqwest_error)?;
        let token_provider = if let Some(oauth) = &config.oauth {
            let server_name = server_name
                .ok_or_else(|| McpError::Config("MCP OAuth requires server name".to_owned()))?;
            let mc_home =
                mc_home.ok_or_else(|| McpError::Config("MCP OAuth requires MC_HOME".to_owned()))?;
            let blocking = reqwest::blocking::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .timeout(timeout)
                .build()
                .map_err(sanitize_reqwest_error)?;
            Some(TokenProvider::new(
                mc_home.to_path_buf(),
                server_name.to_owned(),
                config.url.clone(),
                oauth.clone(),
                blocking,
            ))
        } else {
            None
        };
        let (shutdown, mut stop) = watch::channel(false);
        let (controls, control_rx) = async_mpsc::channel(32);
        let server_messages = Arc::new(ServerMessages::default());
        let shared = Arc::new(Shared {
            engine: HttpEngine {
                client,
                url: config.url.clone(),
                display_url: sanitize_url(&config.url),
                server_name: server_name.map(str::to_owned),
                headers,
                token_provider,
                last_bearer: Mutex::new(None),
            },
            timeout,
            session: Arc::new(Session {
                headers: Mutex::new(SessionHeaders::default()),
                legacy_pending: Mutex::new(HashMap::new()),
                listener_started: AtomicBool::new(false),
            }),
            active: AtomicUsize::new(0),
            shutdown,
            controls,
            server_messages: Arc::clone(&server_messages),
        });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(2)
            .build()
            .map_err(McpError::transport)?;
        let handle = runtime.handle().clone();
        let owner = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("mcp-http".to_owned())
            .spawn(move || {
                runtime.block_on(async {
                    let controls = tokio::spawn(Arc::clone(&owner).run_controls(control_rx));
                    let _ = stop.wait_for(|stopped| *stopped).await;
                    controls.abort();
                    owner.engine.delete_session(&owner.session.headers()).await;
                });
                // In-flight blocking auth may be uninterruptible; it cannot delay client shutdown.
                runtime.shutdown_timeout(Duration::from_millis(100));
            })
            .map_err(McpError::transport)?;
        Ok(Self {
            shared,
            runtime: handle,
            worker: Mutex::new(Some(worker)),
            server_messages,
        })
    }

    pub(crate) fn send_request(
        &self,
        id: RequestId,
        method: &str,
        params: Option<Value>,
        cancellation: Option<&AgentCancellation>,
    ) -> McpResult<Value> {
        if let Some(cancellation) = cancellation {
            cancellation.check().map_err(McpError::transport)?;
        }
        let shared = Arc::clone(&self.shared);
        let deadline = Instant::now() + shared.timeout;
        if *shared.shutdown.borrow() {
            return Err(closed_error());
        }
        shared
            .active
            .try_update(Ordering::AcqRel, Ordering::Acquire, |active| {
                (active < MAX_PENDING).then_some(active + 1)
            })
            .map_err(|_| McpError::Transport("too many concurrent MCP HTTP requests".to_owned()))?;
        let slot = Active(Arc::clone(&shared));
        let (abort, cancel_rx) = oneshot::channel::<Abort>();
        let (tx, rx) = mpsc::sync_channel(1);
        let method = method.to_owned();
        self.runtime.spawn(async move {
            let _slot = slot;
            let init = method == METHOD_INITIALIZE;
            let issued = AtomicBool::new(false);
            let mut stop = shared.shutdown.subscribe();
            let operation = shared.exchange(&id, &method, params, &issued);
            let mut cause = None;
            let result = tokio::select! {
                biased;
                _ = stop.wait_for(|closed| *closed) => Err(closed_error()),
                signal = cancel_rx => match signal {
                    Ok(Abort::User) => { cause = Some("Client canceled the request"); Err(McpError::Transport("prompt canceled".to_owned())) },
                    Ok(Abort::Deadline) => { cause = Some("Client request timed out"); Err(shared.timeout_error()) },
                    Err(_) => Err(closed_error()),
                },
                _ = tokio::time::sleep_until(deadline.into()) => { cause = Some("Client request timed out"); Err(shared.timeout_error()) },
                result = operation => result,
            };
            if let Ok(mut waits) = shared.session.legacy_pending.lock() { waits.remove(&id); }
            let _ = tx.try_send(result);
            if !init && issued.load(Ordering::Acquire) && let Some(reason) = cause {
                shared.queue_control(serde_json::json!({"jsonrpc":"2.0", "method":METHOD_CANCELLED, "params":cancelled_params(&id, reason)}));
            }
        });
        loop {
            if let Some(cancel) = cancellation
                && let Err(error) = cancel.check()
            {
                let _ = abort.send(Abort::User);
                return Err(McpError::transport(error));
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return rx.try_recv().unwrap_or_else(|_| {
                    let _ = abort.send(Abort::Deadline);
                    Err(self.shared.timeout_error())
                });
            }
            match rx.recv_timeout(remaining.min(POLL_CANCEL)) {
                Ok(result) => return result,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(closed_error()),
            }
        }
    }

    pub(crate) fn send_notification(&self, method: &str, params: Option<Value>) -> McpResult<()> {
        if *self.shared.shutdown.borrow() {
            return Err(closed_error());
        }
        let message = serde_json::to_value(JsonRpcNotification::new(method, params))
            .map_err(McpError::transport)?;
        let initialized = method == METHOD_INITIALIZED;
        let (tx, rx) = mpsc::sync_channel(1);
        let shared = Arc::clone(&self.shared);
        let deadline = Instant::now() + shared.timeout;
        self.runtime.spawn(async move {
            let mut stop = shared.shutdown.subscribe();
            let result = tokio::select! {
                biased;
                _ = stop.wait_for(|closed| *closed) => Err(closed_error()),
                result = tokio::time::timeout_at(deadline.into(), shared.control(&message)) => result.unwrap_or_else(|_| Err(shared.timeout_error())),
            };
            if initialized && result.is_ok() && !shared.session.listener_started.swap(true, Ordering::AcqRel) {
                tokio::spawn(Arc::clone(&shared).listen());
            }
            let _ = tx.try_send(result);
        });
        rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|_| Err(self.shared.timeout_error()))
    }

    pub(crate) fn request_shutdown(&self) {
        self.shared.shutdown.send_replace(true);
    }

    pub(crate) fn shutdown(&self) {
        self.request_shutdown();
        if let Ok(mut worker) = self.worker.lock()
            && let Some(worker) = worker.take()
        {
            let _ = worker.join();
        }
    }
}

impl Drop for HttpConnection {
    fn drop(&mut self) {
        self.shutdown();
    }
}

enum Abort {
    User,
    Deadline,
}

struct Active(Arc<Shared>);
impl Drop for Active {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::Release);
    }
}

impl Session {
    fn headers(&self) -> SessionHeaders {
        self.headers
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn capture_candidate(&self, headers: &HeaderMap) -> McpResult<()> {
        if let Some(value) = headers.get(HEADER_MCP_SESSION_ID) {
            if value.as_bytes().is_empty()
                || value.as_bytes().len() > 1024
                || !value
                    .as_bytes()
                    .iter()
                    .all(|byte| (0x21..=0x7e).contains(byte))
                || headers.get_all(HEADER_MCP_SESSION_ID).iter().count() != 1
            {
                return Err(McpError::Transport("invalid MCP session ID".to_owned()));
            }
            let mut value = value.clone();
            value.set_sensitive(true);
            self.headers
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .id = Some(value);
        }
        Ok(())
    }

    fn capture_version(&self, value: &Value) {
        if let Some(version) = value.get("protocolVersion").and_then(Value::as_str)
            && SUPPORTED_PROTOCOL_VERSIONS.contains(&version)
            && let Ok(version) = HeaderValue::from_str(version)
        {
            self.headers
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .version = Some(version);
        }
    }
}

impl Shared {
    fn timeout_error(&self) -> McpError {
        McpError::Timeout {
            seconds: self.timeout.as_secs(),
        }
    }

    fn queue_control(&self, value: Value) {
        let _ = self.controls.try_send(value);
    }

    async fn run_controls(self: Arc<Self>, mut rx: async_mpsc::Receiver<Value>) {
        while let Some(value) = rx.recv().await {
            if *self.shutdown.borrow() {
                return;
            }
            let _ = tokio::time::timeout(
                self.timeout.min(Duration::from_secs(1)),
                self.control(&value),
            )
            .await;
        }
    }

    async fn control(&self, value: &Value) -> McpResult<()> {
        let session = self.session.headers();
        let response = self
            .engine
            .send(WireRequest {
                method: Method::POST,
                session: &session,
                body: Some(value),
                cursor: None,
                issued: None,
            })
            .await?;
        match response.status() {
            StatusCode::ACCEPTED => Ok(()),
            StatusCode::NO_CONTENT if session.legacy() => Ok(()),
            _ => Err(self.status_error(&response)),
        }
    }

    async fn exchange(
        &self,
        id: &RequestId,
        method: &str,
        params: Option<Value>,
        issued: &AtomicBool,
    ) -> McpResult<Value> {
        let initialize = method == METHOD_INITIALIZE;
        let mut session = if initialize {
            SessionHeaders::default()
        } else {
            self.session.headers()
        };
        let legacy = !initialize && session.legacy();
        let (early, fallback) = oneshot::channel();
        if legacy && let Ok(mut pending) = self.session.legacy_pending.lock() {
            pending.insert(id.clone(), early);
        }
        let message = serde_json::to_value(JsonRpcRequest::new(id.clone(), method, params))
            .map_err(McpError::transport)?;
        let mut response = self
            .engine
            .send(WireRequest {
                method: Method::POST,
                session: &session,
                body: Some(&message),
                cursor: None,
                issued: Some(issued),
            })
            .await?;
        let result = match response.status() {
            StatusCode::OK => {
                if initialize {
                    self.session.capture_candidate(response.headers())?;
                    session = self.session.headers();
                }
                match media_type(&response) {
                    kind if kind.eq_ignore_ascii_case("text/event-stream") => match self
                        .read_post_stream(response, &session, id, legacy)
                        .await?
                    {
                        Some(result) => result,
                        None => fallback.await.unwrap_or_else(|_| Err(closed_error()))?,
                    },
                    kind if kind.eq_ignore_ascii_case("application/json") => {
                        self.read_json(&mut response, id).await?
                    }
                    "" if session.legacy() => self.read_json(&mut response, id).await?,
                    _ => {
                        return Err(McpError::Transport(
                            "unexpected MCP HTTP response media type".to_owned(),
                        ));
                    }
                }
            }
            StatusCode::ACCEPTED | StatusCode::NO_CONTENT if legacy => {
                fallback.await.unwrap_or_else(|_| Err(closed_error()))?
            }
            _ => return Err(self.status_error(&response)),
        };
        if initialize {
            self.session.capture_version(&result);
        }
        Ok(result)
    }

    async fn read_json(&self, response: &mut Response, id: &RequestId) -> McpResult<Value> {
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(sanitize_reqwest_error)? {
            if bytes.len().saturating_add(chunk.len()) > MAX_MCP_HTTP_RESPONSE_BYTES {
                return Err(McpError::Transport(
                    "MCP JSON response exceeded byte limit".to_owned(),
                ));
            }
            bytes.extend_from_slice(&chunk);
        }
        let message = serde_json::from_slice(&bytes)
            .map_err(|_| McpError::Transport("malformed MCP JSON response".to_owned()))?;
        self.stream_message(message, Some(id), false)?
            .ok_or_else(|| {
                McpError::Transport("MCP HTTP response did not match the request".to_owned())
            })
    }

    fn stream_message(
        &self,
        message: JsonRpcMessage,
        owner: Option<&RequestId>,
        legacy_get: bool,
    ) -> McpResult<Option<Value>> {
        let (id, result) = match message {
            JsonRpcMessage::Response(response) => (response.id, Ok(response.result)),
            JsonRpcMessage::Error(error) => {
                let Some(id) = error.id else {
                    return Ok(None);
                };
                (
                    id,
                    Err(McpError::Protocol {
                        code: error.error.code,
                        message: crate::output::redact_sensitive_text(&error.error.message),
                    }),
                )
            }
            JsonRpcMessage::Notification(notification) => {
                self.server_messages.notification(&notification);
                return Ok(None);
            }
            JsonRpcMessage::Request(request) => {
                if let Some(reply) = self.server_messages.reply(request) {
                    self.queue_control(reply);
                }
                return Ok(None);
            }
            JsonRpcMessage::IgnoredRequest => return Ok(None),
        };
        if owner.is_some_and(|owner| *owner == id) {
            return result.map(Some);
        }
        if legacy_get
            && let Ok(mut waits) = self.session.legacy_pending.lock()
            && let Some(wait) = waits.remove(&id)
        {
            let _ = wait.send(result);
        }
        Ok(None)
    }

    fn status_error(&self, response: &Response) -> McpError {
        let status = response.status();
        let server = self.engine.server_name.as_deref().unwrap_or("<server>");
        if status == StatusCode::UNAUTHORIZED {
            if self.engine.token_provider.is_some() {
                return McpError::Config(format!(
                    "authentication failed after token refresh; run magi-code mcp login {server}"
                ));
            }
            if response
                .headers()
                .get_all(WWW_AUTHENTICATE)
                .iter()
                .filter_map(|value| value.to_str().ok())
                .any(|value| parse_www_authenticate_resource_metadata(value).is_some())
            {
                return McpError::Config(format!(
                    "server appears to require OAuth; configure OAuth and run magi-code mcp login {server}"
                ));
            }
        }
        McpError::Transport(format!(
            "MCP HTTP status {status} from {}",
            self.engine.display_url
        ))
    }
}

fn media_type(response: &Response) -> &str {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.split(';').next().unwrap_or_default().trim())
        .unwrap_or_default()
}

fn closed_error() -> McpError {
    McpError::Transport("MCP HTTP server is closed".to_owned())
}

fn sanitize_reqwest_error(error: reqwest::Error) -> McpError {
    let kind = if error.is_timeout() {
        "request timed out"
    } else if error.is_connect() {
        "connection failed"
    } else if error.is_body() {
        "body read failed"
    } else {
        "request failed"
    };
    McpError::Transport(format!("MCP HTTP {kind}"))
}

fn sanitize_url(url: &str) -> String {
    reqwest::Url::parse(url).map_or_else(
        |_| "<invalid-url>".to_owned(),
        |mut url| {
            let _ = url.set_username("");
            let _ = url.set_password(None);
            url.set_query(None);
            url.set_fragment(None);
            url.to_string()
        },
    )
}
