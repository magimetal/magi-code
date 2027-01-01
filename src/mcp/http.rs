mod post;
mod recovery;
mod stream;

use crate::{
    cancellation::AgentCancellation,
    config::{DEFAULT_MCP_TIMEOUT_SECONDS, McpHttpServerConfig},
    mcp::{
        McpError, McpResult, Tool,
        catalog::ToolCatalog,
        jsonrpc::{JsonRpcMessage, JsonRpcNotification, JsonRpcRequest, RequestId},
        oauth::{TokenProvider, has_bearer_challenge, insufficient_scope},
        protocol::{
            InitializeResult, METHOD_CANCELLED, METHOD_INITIALIZE, METHOD_INITIALIZED,
            SUPPORTED_PROTOCOL_VERSIONS, cancelled_params,
        },
        server_messages::ServerMessages,
    },
};
use post::{BeforeSend, HttpEngine, SessionHeaders, WireRequest};
use recovery::ExpirySource;
use reqwest::{
    Client, Method, Response, StatusCode,
    header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue},
};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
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
const MAX_DISCOVERY_GENERATIONS: usize = 3;
const POLL_CANCEL: Duration = Duration::from_millis(25);

pub(crate) struct HttpConnection {
    shared: Arc<Shared>,
    runtime: tokio::runtime::Handle,
    worker: Mutex<Option<JoinHandle<()>>>,
    pub(crate) server_messages: Arc<ServerMessages>,
}

struct Session {
    generation: u64,
    ready: watch::Sender<SessionState>,
    retired: watch::Sender<bool>,
    headers: Mutex<SessionHeaders>,
    init: Mutex<Option<crate::mcp::protocol::InitializeResult>>,
    legacy_pending: Mutex<HashMap<RequestId, oneshot::Sender<McpResult<Value>>>>,
    listener_started: AtomicBool,
    listener_opened: AtomicBool,
    caller_succeeded: AtomicBool,
    listener_unavailable: AtomicBool,
    first_catalog: AtomicBool,
    recovery_list_epoch: AtomicU64,
}

#[derive(Clone)]
enum SessionState {
    Initial,
    Recovering,
    Recovered(Arc<ToolCatalog>),
    Failed,
}

struct Shared {
    engine: HttpEngine,
    timeout: Duration,
    session: Mutex<Arc<Session>>,
    active: AtomicUsize,
    listener_ever_opened: AtomicBool,
    shutdown: watch::Sender<bool>,
    controls: async_mpsc::Sender<(Arc<Session>, Value)>,
    recoveries: async_mpsc::Sender<Arc<Session>>,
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
        let (recoveries, recovery_rx) = async_mpsc::channel(1);
        let server_messages = Arc::new(ServerMessages::default());
        let shared = Arc::new(Shared {
            engine: HttpEngine {
                client,
                url: config.url.clone(),
                display_url: sanitize_url(&config.url),
                server_name: server_name.map(str::to_owned),
                headers,
                token_provider,
                last_bearer: Arc::new(Mutex::new(None)),
                auth_slots: Arc::new(tokio::sync::Semaphore::new(1)),
            },
            timeout,
            session: Mutex::new(Arc::new(Session::new(0, true))),
            active: AtomicUsize::new(0),
            listener_ever_opened: AtomicBool::new(false),
            shutdown,
            controls,
            recoveries,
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
                    let recovery = tokio::spawn(Arc::clone(&owner).run_recovery(recovery_rx));
                    let _ = stop.wait_for(|stopped| *stopped).await;
                    controls.abort();
                    // Recovery observes shutdown while listing and skips any pending
                    // cancellation notice, but owns cleanup for a session it retired.
                    let _ = recovery.await;
                    let session = owner.session();
                    if !*session.retired.borrow() {
                        owner.engine.delete_session(&session.headers()).await;
                    }
                    if let Some(provider) = &owner.engine.token_provider {
                        provider.wait_for_refresh(owner.timeout).await;
                    }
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
        self.send_request_scoped(id, method, params, cancellation, RequestScope::default())
    }

    pub(crate) fn send_request_scoped(
        &self,
        id: RequestId,
        method: &str,
        params: Option<Value>,
        cancellation: Option<&AgentCancellation>,
        scope: RequestScope,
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
        let session = shared.session();
        if scope
            .generation
            .is_some_and(|generation| generation != session.generation)
        {
            return Err(session_lost(false));
        }
        let send_cancellation = cancellation.cloned();
        self.runtime.spawn(async move {
            let _slot = slot;
            let init = method == METHOD_INITIALIZE;
            let issued = AtomicBool::new(false);
            let mut stop = shared.shutdown.subscribe();
            let mut retired = session.retired.subscribe();
            let before_send = || {
                if *shared.shutdown.borrow() { return Err(closed_error()); }
                if *session.retired.borrow() { return Err(session_lost(false)); }
                if let Some(cancel) = &send_cancellation { cancel.check().map_err(McpError::transport)?; }
                if Instant::now() >= deadline { return Err(shared.timeout_error()); }
                if !init { session.check_admission(&session.ready.borrow(), scope.expected.as_ref(), scope.tool_call)?; }
                Ok(())
            };
            let mut legacy_reply = LegacyReply::default();
            let operation = async {
                if !init {
                    session.admit(scope.expected.as_ref(), scope.tool_call).await?;
                }
                shared.exchange(&session, &id, &method, params, RequestTiming { deadline, before_send: Some((&issued, &before_send)) }, &mut legacy_reply).await
            };
            let mut cause = None;
            let mut retired_first = false;
            let result = tokio::select! {
                biased;
                _ = stop.wait_for(|closed| *closed) => Err(closed_error()),
                _ = retired.wait_for(|retired| *retired) => { retired_first = true; Err(session_lost(issued.load(Ordering::Acquire))) },
                result = operation => result,
                signal = cancel_rx => match signal {
                    Ok(Abort::User) => { cause = Some("Client canceled the request"); Err(McpError::Transport("prompt canceled".to_owned())) },
                    Ok(Abort::Deadline) => { cause = Some("Client request timed out"); Err(shared.timeout_error()) },
                    Err(_) => Err(closed_error()),
                },
                _ = tokio::time::sleep_until(deadline.into()) => { cause = Some("Client request timed out"); Err(shared.timeout_error()) },
            };
            if let Ok(mut waits) = session.legacy_pending.lock() { waits.remove(&id); }
            let result = if retired_first { legacy_reply.take_ready().unwrap_or(result) } else { result };
            if result.is_ok() && !init && method != crate::mcp::protocol::METHOD_TOOLS_LIST {
                session.caller_succeeded.store(true, Ordering::Release);
            }
            let _ = tx.try_send(result);
            if !init && issued.load(Ordering::Acquire) && let Some(reason) = cause {
                shared.queue_control(&session, serde_json::json!({"jsonrpc":"2.0", "method":METHOD_CANCELLED, "params":cancelled_params(&id, reason)}));
            }
        });
        loop {
            if let Ok(result) = rx.try_recv() {
                return result;
            }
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

    pub(crate) fn current_generation(&self) -> u64 {
        self.shared.session().generation
    }

    pub(crate) fn send_initialized(
        &self,
        generation: u64,
        list_changed: bool,
        cancellation: Option<&AgentCancellation>,
    ) -> McpResult<()> {
        if *self.shared.shutdown.borrow() {
            return Err(closed_error());
        }
        if let Some(cancellation) = cancellation {
            cancellation.check().map_err(McpError::transport)?;
        }
        let message = serde_json::to_value(JsonRpcNotification::new(METHOD_INITIALIZED, None))
            .map_err(McpError::transport)?;
        let (tx, rx) = mpsc::sync_channel(1);
        let (abort, abort_rx) = oneshot::channel::<()>();
        let shared = Arc::clone(&self.shared);
        let deadline = Instant::now() + shared.timeout;
        let session = shared.session();
        if session.generation != generation {
            return Err(session_lost(false));
        }
        self.runtime.spawn(async move {
            let mut stop = shared.shutdown.subscribe();
            let mut retired = session.retired.subscribe();
            let result = tokio::select! {
                biased;
                _ = stop.wait_for(|closed| *closed) => Err(closed_error()),
                _ = abort_rx => Err(McpError::Transport("prompt canceled".to_owned())),
                _ = retired.wait_for(|retired| *retired) => Err(session_lost(false)),
                result = tokio::time::timeout_at(deadline.into(), async {
                    shared.server_messages.enable_list_changed(list_changed);
                    shared.control(&session, &message, deadline).await
                }) => result.unwrap_or_else(|_| Err(shared.timeout_error())),
            };
            if result.is_ok() {
                shared.start_listener(&session);
            }
            let _ = tx.try_send(result);
        });
        loop {
            if let Some(cancel) = cancellation
                && let Err(error) = cancel.check()
            {
                let _ = abort.send(());
                return Err(McpError::transport(error));
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return rx
                    .try_recv()
                    .unwrap_or_else(|_| Err(self.shared.timeout_error()));
            }
            match rx.recv_timeout(remaining.min(POLL_CANCEL)) {
                Ok(result) => return result,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(closed_error()),
            }
        }
    }

    pub(crate) fn discovery_wait(&self) -> DiscoveryWait {
        DiscoveryWait {
            deadline: Instant::now() + self.shared.timeout,
            generation: None,
            remaining: MAX_DISCOVERY_GENERATIONS,
        }
    }

    pub(crate) fn discovery(
        &self,
        wait: &mut DiscoveryWait,
        cancellation: Option<&AgentCancellation>,
    ) -> McpResult<Discovery> {
        let mut session = self.shared.session();
        let state = loop {
            // Only a new list operation may restart a Failed session. A paging retry
            // may follow a replacement already in progress, but cannot start one.
            if wait.generation.is_none() && matches!(*session.ready.borrow(), SessionState::Failed)
            {
                session = self.shared.restart_failed(&session);
            }
            if wait.generation != Some(session.generation) {
                wait.remaining = wait
                    .remaining
                    .checked_sub(1)
                    .ok_or_else(|| session_lost(false))?;
                wait.generation = Some(session.generation);
            }
            match self.wait_for_session(&session, cancellation, wait.deadline) {
                Err(McpError::SessionExpired { .. }) if wait.remaining > 0 => {
                    let current = self.shared.session();
                    if Arc::ptr_eq(&current, &session) {
                        return Err(session_lost(false));
                    }
                    session = current;
                }
                result => break result?,
            }
        };
        Ok(Discovery {
            generation: session.generation,
            init: session
                .init
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone(),
            catalog: match state {
                SessionState::Recovered(catalog)
                    if session.first_catalog.swap(false, Ordering::AcqRel)
                        && session.recovery_list_epoch.load(Ordering::Acquire)
                            == self.shared.server_messages.list_change_epoch() =>
                {
                    Some(catalog)
                }
                _ => None,
            },
        })
    }

    pub(crate) fn recovered_initialize(
        &self,
        cancellation: Option<&AgentCancellation>,
    ) -> McpResult<InitializeResult> {
        let session = self.shared.session();
        self.wait_for_session(&session, cancellation, Instant::now() + self.shared.timeout)?;
        let init = session
            .init
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        init.ok_or_else(|| session_lost(false))
    }

    fn wait_for_session(
        &self,
        session: &Session,
        cancellation: Option<&AgentCancellation>,
        deadline: Instant,
    ) -> McpResult<SessionState> {
        loop {
            if let Some(cancellation) = cancellation {
                cancellation.check().map_err(McpError::transport)?;
            }
            if *self.shared.shutdown.borrow() {
                return Err(closed_error());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(self.shared.timeout_error());
            }
            let state = session.ready.borrow().clone();
            if matches!(state, SessionState::Failed) {
                return Err(recovery_failed());
            }
            if *session.retired.borrow() {
                return Err(session_lost(false));
            }
            if !matches!(state, SessionState::Recovering) {
                return Ok(state);
            }
            thread::sleep(remaining.min(POLL_CANCEL));
        }
    }

    pub(crate) fn publish_catalog(&self, generation: u64, catalog: &ToolCatalog) -> McpResult<()> {
        let current = self
            .shared
            .session
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if current.generation != generation || *current.retired.borrow() {
            return Err(session_lost(false));
        }
        current.first_catalog.store(false, Ordering::Release);
        current
            .ready
            .send_replace(SessionState::Recovered(Arc::new(catalog.clone())));
        Ok(())
    }

    pub(crate) fn request_shutdown(&self) {
        if let Some(provider) = &self.shared.engine.token_provider {
            provider.close_refreshes();
        }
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

pub(crate) struct DiscoveryWait {
    deadline: Instant,
    generation: Option<u64>,
    remaining: usize,
}

pub(crate) struct Discovery {
    pub(crate) generation: u64,
    pub(crate) init: Option<InitializeResult>,
    pub(crate) catalog: Option<Arc<ToolCatalog>>,
}

#[derive(Default)]
pub(crate) struct RequestScope {
    pub(crate) generation: Option<u64>,
    pub(crate) tool_call: bool,
    pub(crate) expected: Option<Tool>,
}

// An early legacy GET reply is not eligible until the POST elects GET delivery.
#[derive(Default)]
struct LegacyReply {
    receiver: Option<oneshot::Receiver<McpResult<Value>>>,
    eligible: bool,
}

impl LegacyReply {
    fn take_ready(&mut self) -> Option<McpResult<Value>> {
        if !self.eligible {
            return None;
        }
        self.receiver.as_mut()?.try_recv().ok()
    }

    async fn wait(&mut self, session: &Session) -> McpResult<Value> {
        self.eligible = true;
        if let Some(result) = self.take_ready() {
            return result;
        }
        if session.listener_unavailable.load(Ordering::Acquire) {
            return Err(stream::interrupted());
        }
        let rx = self.receiver.as_mut().ok_or_else(stream::interrupted)?;
        rx.await.unwrap_or_else(|_| Err(stream::interrupted()))
    }
}

struct RequestTiming<'a> {
    deadline: Instant,
    before_send: Option<(&'a AtomicBool, &'a BeforeSend<'a>)>,
}

impl RequestTiming<'_> {
    fn recovery(deadline: Instant) -> Self {
        Self {
            deadline,
            before_send: None,
        }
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
    fn new(generation: u64, open_listener: bool) -> Self {
        Self {
            generation,
            ready: watch::channel(if generation == 0 {
                SessionState::Initial
            } else {
                SessionState::Recovering
            })
            .0,
            retired: watch::channel(false).0,
            headers: Mutex::new(SessionHeaders::default()),
            init: Mutex::new(None),
            legacy_pending: Mutex::new(HashMap::new()),
            listener_started: AtomicBool::new(false),
            listener_opened: AtomicBool::new(false),
            caller_succeeded: AtomicBool::new(false),
            listener_unavailable: AtomicBool::new(!open_listener),
            first_catalog: AtomicBool::new(true),
            recovery_list_epoch: AtomicU64::new(0),
        }
    }

    async fn admit(&self, expected: Option<&Tool>, tool_call: bool) -> McpResult<()> {
        let mut ready = self.ready.subscribe();
        let state = ready
            .wait_for(|state| !matches!(state, SessionState::Recovering))
            .await
            .map_err(|_| closed_error())?;
        self.check_admission(&state, expected, tool_call)
    }

    fn check_admission(
        &self,
        state: &SessionState,
        expected: Option<&Tool>,
        tool_call: bool,
    ) -> McpResult<()> {
        match state {
            SessionState::Failed => Err(recovery_failed()),
            SessionState::Recovered(catalog) if tool_call => {
                let Some(expected) = expected else {
                    return Err(stale_tool());
                };
                if catalog.tools.values().any(|tool| tool == expected) {
                    Ok(())
                } else {
                    Err(stale_tool())
                }
            }
            _ => Ok(()),
        }
    }

    fn check_live(&self) -> McpResult<()> {
        if *self.retired.borrow() {
            Err(session_lost(false))
        } else {
            Ok(())
        }
    }

    fn headers(&self) -> SessionHeaders {
        self.headers
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn capture_candidate(&self, headers: &HeaderMap) -> McpResult<()> {
        if let Some(value) = headers.get(HEADER_MCP_SESSION_ID) {
            if value.as_bytes().is_empty()
                || value.as_bytes().len() > 8 * 1024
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

    fn queue_control(&self, session: &Arc<Session>, value: Value) {
        let _ = self.controls.try_send((Arc::clone(session), value));
    }

    async fn run_controls(self: Arc<Self>, mut rx: async_mpsc::Receiver<(Arc<Session>, Value)>) {
        while let Some((session, value)) = rx.recv().await {
            if *self.shutdown.borrow() {
                return;
            }
            let mut retired = session.retired.subscribe();
            let deadline = Instant::now() + self.timeout.min(Duration::from_secs(1));
            tokio::select! {
                biased;
                _ = retired.wait_for(|retired| *retired) => {},
                _ = tokio::time::timeout_at(deadline.into(), self.control(&session, &value, deadline)) => {},
            }
        }
    }

    async fn control(
        &self,
        generation: &Arc<Session>,
        value: &Value,
        deadline: Instant,
    ) -> McpResult<()> {
        generation.check_live()?;
        let before_send = || generation.check_live();
        let session = generation.headers();
        let response = self
            .engine
            .send(WireRequest {
                method: Method::POST,
                session: &session,
                body: Some(value),
                cursor: None,
                deadline,
                issued: None,
                before_send: Some(&before_send),
            })
            .await?;
        let source = if value.get("method").is_none() {
            ExpirySource::ServerReply
        } else {
            ExpirySource::Request
        };
        self.check_session_response(generation, &session, &response, source)?;
        match response.status() {
            StatusCode::ACCEPTED => Ok(()),
            StatusCode::NO_CONTENT if session.legacy() => Ok(()),
            _ => Err(self.status_error(&response)),
        }
    }

    async fn exchange(
        &self,
        generation: &Arc<Session>,
        id: &RequestId,
        method: &str,
        params: Option<Value>,
        timing: RequestTiming<'_>,
        legacy_reply: &mut LegacyReply,
    ) -> McpResult<Value> {
        generation.check_live()?;
        let check_live = || generation.check_live();
        let initialize = method == METHOD_INITIALIZE;
        let mut session = if initialize {
            SessionHeaders::default()
        } else {
            generation.headers()
        };
        let legacy = !initialize && session.legacy();
        if legacy && let Ok(mut pending) = generation.legacy_pending.lock() {
            let (early, receiver) = oneshot::channel();
            pending.insert(id.clone(), early);
            legacy_reply.receiver = Some(receiver);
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
                deadline: timing.deadline,
                issued: timing.before_send.map(|(issued, _)| issued),
                before_send: Some(timing.before_send.map_or(&check_live, |(_, check)| check)),
            })
            .await?;
        self.check_session_response(generation, &session, &response, ExpirySource::Request)?;
        let result = match response.status() {
            StatusCode::OK => {
                if initialize {
                    generation.capture_candidate(response.headers())?;
                    session = generation.headers();
                }
                match media_type(&response) {
                    kind if kind.eq_ignore_ascii_case("text/event-stream") => match self
                        .read_post_stream(
                            generation,
                            response,
                            session,
                            id,
                            initialize,
                            timing.deadline,
                        )
                        .await?
                    {
                        Some(result) => result,
                        None => legacy_reply.wait(generation).await?,
                    },
                    kind if kind.eq_ignore_ascii_case("application/json") => {
                        self.read_json(generation, &mut response, id).await?
                    }
                    "" if session.legacy() => self.read_json(generation, &mut response, id).await?,
                    _ => {
                        return Err(McpError::Transport(
                            "unexpected MCP HTTP response media type".to_owned(),
                        ));
                    }
                }
            }
            StatusCode::ACCEPTED | StatusCode::NO_CONTENT if legacy => {
                legacy_reply.wait(generation).await?
            }
            _ => return Err(self.status_error(&response)),
        };
        if initialize {
            generation.capture_version(&result);
        }
        Ok(result)
    }

    async fn read_json(
        &self,
        generation: &Arc<Session>,
        response: &mut Response,
        id: &RequestId,
    ) -> McpResult<Value> {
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
        self.stream_message(generation, message, Some(id), false)?
            .ok_or_else(|| {
                McpError::Transport("MCP HTTP response did not match the request".to_owned())
            })
    }

    fn stream_message(
        &self,
        generation: &Arc<Session>,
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
                    self.queue_control(generation, reply);
                }
                return Ok(None);
            }
            JsonRpcMessage::IgnoredRequest => return Ok(None),
        };
        if owner.is_some_and(|owner| *owner == id) {
            return result.map(Some);
        }
        if legacy_get
            && let Ok(mut waits) = generation.legacy_pending.lock()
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
            if !self.engine.headers.contains_key(AUTHORIZATION)
                && has_bearer_challenge(response.headers())
            {
                return McpError::Config(format!(
                    "server appears to require OAuth; configure OAuth and run magi-code mcp login {server}"
                ));
            }
        }
        if let Some(guidance) = self.scope_guidance(response) {
            return McpError::Config(format!("{guidance} The request was not retried."));
        }
        McpError::Transport(format!(
            "MCP HTTP status {status} from {}",
            self.engine.display_url
        ))
    }

    fn scope_guidance(&self, response: &Response) -> Option<String> {
        if self.engine.token_provider.is_none() || response.status() != StatusCode::FORBIDDEN {
            return None;
        }
        let scopes = insufficient_scope(response.headers())?;
        let server = self.engine.server_name.as_deref().unwrap_or("<server>");
        let required = if scopes.is_empty() {
            String::new()
        } else {
            format!(
                " Required scopes: {}.",
                crate::output::sanitize_display_text(&scopes.join(" "))
            )
        };
        Some(format!(
            "MCP OAuth token has insufficient scope.{required} Set oauth.scopes, approve the changed definition in /mcp, then run magi-code mcp login {server}."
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

fn session_lost(issued: bool) -> McpError {
    McpError::SessionExpired { issued }
}

fn recovery_failed() -> McpError {
    McpError::Transport("MCP HTTP session recovery failed; request was not sent".to_owned())
}

fn stale_tool() -> McpError {
    McpError::Config("MCP tool changed after session recovery; request was not sent. Try again on a new user turn.".to_owned())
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
