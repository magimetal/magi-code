use super::{
    LegacyReply, RequestTiming, Session, SessionHeaders, SessionState, Shared, WireRequest,
    closed_error, session_lost,
};
use crate::mcp::{
    McpError, McpResult,
    catalog::{ToolCatalog, ToolPages},
    jsonrpc::RequestId,
    protocol::{
        InitializeRequestParams, InitializeResult, ListToolsParams, METHOD_CANCELLED,
        METHOD_INITIALIZE, METHOD_INITIALIZED, METHOD_TOOLS_LIST, SUPPORTED_PROTOCOL_VERSIONS,
        cancelled_params,
    },
};
use reqwest::{Method, Response, StatusCode};
use serde_json::json;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ExpirySource {
    Request,
    Listener,
    ServerReply,
}

impl Shared {
    pub(super) fn session(&self) -> Arc<Session> {
        self.session
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub(super) fn check_session_response(
        &self,
        generation: &Arc<Session>,
        sent: &SessionHeaders,
        response: &Response,
        source: ExpirySource,
    ) -> McpResult<()> {
        if response.status() != StatusCode::NOT_FOUND || sent.id.is_none() {
            return Ok(());
        }
        let current = generation.headers();
        if current.id != sent.id {
            return Ok(());
        }
        self.replace(generation, false, source);
        Err(session_lost(true))
    }

    pub(super) fn restart_failed(&self, generation: &Arc<Session>) -> Arc<Session> {
        self.replace(generation, true, ExpirySource::Request)
    }

    fn replace(
        &self,
        generation: &Arc<Session>,
        manual: bool,
        source: ExpirySource,
    ) -> Arc<Session> {
        let mut current = self
            .session
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if *self.shutdown.borrow() || !Arc::ptr_eq(&current, generation) {
            return Arc::clone(&current);
        }
        let recovering = matches!(*generation.ready.borrow(), SessionState::Recovering);
        if manual && !matches!(*generation.ready.borrow(), SessionState::Failed) {
            return Arc::clone(&current);
        }
        if !manual && *generation.retired.borrow() {
            return Arc::clone(&current);
        }
        let listener = source == ExpirySource::Listener;
        let reply_can_replace = source != ExpirySource::ServerReply
            || generation.generation == 0
            || generation.caller_succeeded.load(Ordering::Acquire);
        generation.retired.send_replace(true);
        if let Some(next) = generation.generation.checked_add(1)
            && (!recovering || manual || listener)
            && reply_can_replace
        {
            let open_listener = if listener {
                !recovering
                    && generation.listener_opened.load(Ordering::Acquire)
                    && generation.caller_succeeded.load(Ordering::Acquire)
            } else {
                self.listener_ever_opened.load(Ordering::Acquire)
            };
            let pending = Arc::new(Session::new(next, open_listener));
            *current = Arc::clone(&pending);
            if self.recoveries.try_send(Arc::clone(&pending)).is_err() {
                pending.ready.send_replace(SessionState::Failed);
                self.server_messages.mark_tools_stale();
            }
        } else {
            // Defer another recovery until discovery on the next user turn.
            generation.ready.send_replace(SessionState::Failed);
            self.server_messages.mark_tools_stale();
        }
        Arc::clone(&current)
    }

    pub(super) fn start_listener(self: &Arc<Self>, generation: &Arc<Session>) {
        if !generation.listener_unavailable.load(Ordering::Acquire)
            && !generation.listener_started.swap(true, Ordering::AcqRel)
        {
            tokio::spawn(Arc::clone(self).listen(Arc::clone(generation)));
        }
    }

    pub(super) async fn run_recovery(self: Arc<Self>, mut rx: mpsc::Receiver<Arc<Session>>) {
        let mut shutdown = self.shutdown.subscribe();
        loop {
            let session = tokio::select! {
                biased;
                _ = shutdown.wait_for(|closed| *closed) => return,
                session = rx.recv() => match session {
                    Some(session) => session,
                    None => return,
                },
            };
            let mut retired = session.retired.subscribe();
            let mut timed_out = None;
            let result = tokio::select! {
                biased;
                _ = shutdown.wait_for(|closed| *closed) => return,
                _ = retired.wait_for(|retired| *retired) => continue,
                result = self.recover(&session, &mut timed_out) => result,
            };
            if *self.shutdown.borrow() {
                return;
            }
            if *session.retired.borrow() {
                continue;
            }
            match result {
                Ok((init, catalog)) => {
                    *session
                        .init
                        .lock()
                        .unwrap_or_else(|error| error.into_inner()) = Some(init);
                    session
                        .ready
                        .send_replace(SessionState::Recovered(Arc::new(catalog)));
                    self.server_messages.mark_tools_stale();
                }
                _ => {
                    // Do not leave a listener or a partially initialized connection admitting work.
                    let headers = session.headers();
                    session.retired.send_replace(true);
                    session.ready.send_replace(SessionState::Failed);
                    self.server_messages.mark_tools_stale();
                    if let Some(id) = timed_out {
                        tokio::select! {
                            biased;
                            _ = shutdown.wait_for(|closed| *closed) => {},
                            _ = self.cancel_recovery_page(&headers, &id) => {},
                        }
                    }
                    self.engine.delete_session(&headers).await;
                }
            }
        }
    }

    fn check_recovery_live(&self, session: &Session) -> McpResult<()> {
        if *self.shutdown.borrow() {
            return Err(closed_error());
        }
        session.check_live()
    }

    async fn cancel_recovery_page(&self, session: &SessionHeaders, id: &RequestId) {
        let value = json!({"jsonrpc":"2.0", "method":METHOD_CANCELLED, "params":cancelled_params(id, "Client request timed out")});
        let before_send = || {
            if *self.shutdown.borrow() {
                Err(closed_error())
            } else {
                Ok(())
            }
        };
        // Locally retired, but still addressable on the wire until DELETE.
        let deadline = Instant::now() + self.timeout.min(Duration::from_secs(1));
        let _ = tokio::time::timeout_at(
            deadline.into(),
            self.engine.send_once(
                &WireRequest {
                    method: Method::POST,
                    session,
                    body: Some(&value),
                    cursor: None,
                    deadline,
                    issued: None,
                    before_send: Some(&before_send),
                },
                false,
            ),
        )
        .await;
    }

    async fn recover_handshake(
        self: &Arc<Self>,
        session: &Arc<Session>,
        deadline: Instant,
    ) -> McpResult<InitializeResult> {
        let init_params = serde_json::to_value(InitializeRequestParams::default())
            .map_err(McpError::transport)?;
        let init = self
            .exchange(
                session,
                &RequestId::String("mcp-recovery-init".to_owned()),
                METHOD_INITIALIZE,
                Some(init_params),
                RequestTiming::recovery(deadline),
                &mut LegacyReply::default(),
            )
            .await?;
        let init: InitializeResult = serde_json::from_value(init).map_err(McpError::transport)?;
        if !SUPPORTED_PROTOCOL_VERSIONS.contains(&init.protocol_version.as_str()) {
            return Err(McpError::Transport(
                "unsupported MCP protocol after recovery".to_owned(),
            ));
        }
        let tools = init.capabilities.tools.as_ref();
        self.server_messages
            .enable_list_changed(tools.is_some_and(|tools| tools.list_changed == Some(true)));
        self.control(
            session,
            &json!({"jsonrpc":"2.0", "method":METHOD_INITIALIZED}),
            deadline,
        )
        .await?;
        Ok(init)
    }

    async fn recover(
        self: &Arc<Self>,
        session: &Arc<Session>,
        timed_out: &mut Option<RequestId>,
    ) -> McpResult<(InitializeResult, ToolCatalog)> {
        let deadline = Instant::now() + self.timeout;
        let init =
            tokio::time::timeout_at(deadline.into(), self.recover_handshake(session, deadline))
                .await
                .map_err(|_| self.timeout_error())??;
        self.check_recovery_live(session)?;
        self.start_listener(session);
        let legacy = init.protocol_version != "2025-11-25";
        session
            .recovery_list_epoch
            .store(self.server_messages.list_change_epoch(), Ordering::Release);
        let mut pages = ToolPages::default();
        if legacy || init.capabilities.tools.is_some() {
            let mut cursor = None;
            for sequence in 0u32.. {
                self.check_recovery_live(session)?;
                let params = serde_json::to_value(ListToolsParams { cursor })
                    .map_err(McpError::transport)?;
                let id = RequestId::String(format!("mcp-recovery-list-{sequence}"));
                let issued = AtomicBool::new(false);
                let before_send = || self.check_recovery_live(session);
                let mut reply = LegacyReply::default();
                let deadline = Instant::now() + self.timeout;
                let result = tokio::time::timeout_at(
                    deadline.into(),
                    self.exchange(
                        session,
                        &id,
                        METHOD_TOOLS_LIST,
                        Some(params),
                        RequestTiming {
                            deadline,
                            before_send: Some((&issued, &before_send)),
                        },
                        &mut reply,
                    ),
                )
                .await;
                if let Ok(mut pending) = session.legacy_pending.lock() {
                    pending.remove(&id);
                }
                let page = match result {
                    Ok(page) => page?,
                    Err(_) => {
                        if issued.load(Ordering::Acquire) {
                            *timed_out = Some(id);
                        }
                        return Err(self.timeout_error());
                    }
                };
                cursor = pages.add(page)?;
                if cursor.is_none() {
                    break;
                }
            }
        }
        self.check_recovery_live(session)?;
        let server = self
            .engine
            .server_name
            .clone()
            .unwrap_or_else(|| "http".to_owned());
        let tasks = init.capabilities.tasks_tools_call();
        let catalog =
            tokio::task::spawn_blocking(move || pages.into_catalog(&server, tasks, legacy, None))
                .await
                .map_err(|_| McpError::Transport("MCP catalog worker failed".to_owned()))??;
        Ok((init, catalog))
    }
}
