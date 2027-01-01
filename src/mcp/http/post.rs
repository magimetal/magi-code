use super::{ACCEPT_POST, HEADER_MCP_PROTOCOL_VERSION, HEADER_MCP_SESSION_ID};
use crate::mcp::{McpError, McpResult, oauth::TokenProvider};
use reqwest::{
    Client, Method, Response, StatusCode,
    header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue},
};
use serde_json::Value;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

#[derive(Clone, Default)]
pub(super) struct SessionHeaders {
    pub(super) id: Option<HeaderValue>,
    pub(super) version: Option<HeaderValue>,
}

impl SessionHeaders {
    pub(super) fn version(&self) -> Option<&str> {
        self.version.as_ref().and_then(|value| value.to_str().ok())
    }

    pub(super) fn legacy(&self) -> bool {
        !matches!(self.version(), Some("2025-11-25"))
    }
}

pub(super) struct HttpEngine {
    pub(super) client: Client,
    pub(super) url: String,
    pub(super) display_url: String,
    pub(super) server_name: Option<String>,
    pub(super) headers: HeaderMap,
    pub(super) token_provider: Option<TokenProvider>,
    pub(super) last_bearer: Arc<Mutex<Option<HeaderValue>>>,
    pub(super) auth_slots: Arc<tokio::sync::Semaphore>,
}

impl HttpEngine {
    pub(super) async fn send(&self, request: WireRequest<'_>) -> McpResult<Response> {
        let response = self.send_once(&request, false).await?;
        if response.status() == StatusCode::UNAUTHORIZED && self.token_provider.is_some() {
            if let Some(issued) = request.issued {
                issued.store(false, Ordering::Release);
            }
            return self.send_once(&request, true).await;
        }
        Ok(response)
    }

    async fn send_once(
        &self,
        request: &WireRequest<'_>,
        force_refresh: bool,
    ) -> McpResult<Response> {
        let mut builder = self.builder(request.method.clone(), request.session);
        if let Some(provider) = &self.token_provider {
            let provider = provider.clone();
            let slot = Arc::clone(&self.auth_slots)
                .acquire_owned()
                .await
                .map_err(|_| super::closed_error())?;
            let deadline = request.deadline;
            let last_bearer = Arc::clone(&self.last_bearer);
            let bearer = tokio::task::spawn_blocking(move || {
                let _slot = slot;
                let bearer = provider
                    .access_token(force_refresh, deadline)
                    .and_then(|token| {
                        let mut header = HeaderValue::from_str(&format!("Bearer {token}"))
                            .map_err(|_| McpError::Config("invalid MCP bearer token".to_owned()))?;
                        header.set_sensitive(true);
                        Ok(header)
                    });
                // Update cleanup credentials before releasing the slot, even if
                // the original request is no longer waiting on this worker.
                if let Ok(mut last) = last_bearer.lock() {
                    *last = bearer.as_ref().ok().cloned();
                }
                bearer
            })
            .await
            .map_err(|_| McpError::Transport("MCP OAuth worker failed".to_owned()))??;
            builder = builder.header(AUTHORIZATION, bearer);
        }
        if request.method == Method::POST {
            builder = builder
                .header(ACCEPT, ACCEPT_POST)
                .header(CONTENT_TYPE, "application/json");
        } else if request.method == Method::GET {
            builder = builder.header(ACCEPT, "text/event-stream");
        }
        if let Some(id) = request.cursor {
            let mut cursor = HeaderValue::from_str(id)
                .map_err(|_| McpError::Transport("invalid MCP event cursor".to_owned()))?;
            cursor.set_sensitive(true);
            builder = builder.header("Last-Event-ID", cursor);
        }
        if let Some(body) = request.body {
            builder = builder.json(body);
        }
        if let Some(check) = request.before_send {
            check()?;
        }
        if let Some(issued) = request.issued {
            issued.store(true, Ordering::Release);
        }
        builder.send().await.map_err(super::sanitize_reqwest_error)
    }

    fn builder(&self, method: Method, session: &SessionHeaders) -> reqwest::RequestBuilder {
        let mut builder = self
            .client
            .request(method, &self.url)
            .headers(self.headers.clone());
        if let Some(id) = &session.id {
            builder = builder.header(HEADER_MCP_SESSION_ID, id.clone());
        }
        if let Some(version) = &session.version {
            builder = builder.header(HEADER_MCP_PROTOCOL_VERSION, version.clone());
        }
        builder
    }

    pub(super) fn cached_request(
        &self,
        method: Method,
        session: &SessionHeaders,
    ) -> Option<reqwest::RequestBuilder> {
        let builder = self.builder(method, session);
        if self.token_provider.is_none() {
            return Some(builder);
        }
        let bearer = self.last_bearer.lock().ok()?.clone()?;
        Some(builder.header(AUTHORIZATION, bearer))
    }

    pub(super) async fn delete_session(&self, session: &SessionHeaders) {
        if session.id.is_none() {
            return;
        }
        let Some(builder) = self.cached_request(Method::DELETE, session) else {
            return;
        };
        let _ = builder
            .timeout(super::HTTP_SHUTDOWN_REQUEST_TIMEOUT)
            .send()
            .await;
    }
}

pub(super) type BeforeSend<'a> = dyn Fn() -> McpResult<()> + Sync + 'a;

pub(super) struct WireRequest<'a> {
    pub(super) method: Method,
    pub(super) session: &'a SessionHeaders,
    pub(super) body: Option<&'a Value>,
    pub(super) cursor: Option<&'a str>,
    pub(super) deadline: Instant,
    pub(super) issued: Option<&'a AtomicBool>,
    pub(super) before_send: Option<&'a BeforeSend<'a>>,
}
