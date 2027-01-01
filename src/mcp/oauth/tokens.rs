use super::{
    challenge::parsed_scopes,
    discovery::{same_issuer, validate_discovered_endpoint},
    *,
};
use crate::support::http_body::{DEFAULT_BOUNDED_BODY_MAX_BYTES, read_bounded_response_text};
use tokio::sync::watch;

#[derive(Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub(crate) struct TokenResponse {
    pub(crate) access_token: String,
    #[serde(default)]
    pub(crate) token_type: String,
    #[serde(default)]
    pub(crate) expires_in: Option<u64>,
    #[serde(default)]
    pub(crate) refresh_token: Option<String>,
    #[serde(default)]
    pub(crate) scope: Option<Value>,
    #[serde(default, flatten)]
    pub(crate) extra: BTreeMap<String, Value>,
}

impl fmt::Debug for TokenResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenResponse").finish_non_exhaustive()
    }
}

#[derive(Debug, Deserialize)]
struct OAuthErrorResponse {
    error: Option<String>,
}

pub(super) fn token_error_message(
    status: reqwest::StatusCode,
    body: &str,
    refresh: bool,
) -> String {
    let parsed = serde_json::from_str::<OAuthErrorResponse>(body).ok();
    let code = parsed
        .as_ref()
        .and_then(|error| error.error.as_deref())
        .filter(|code| is_known_oauth_error_code(code))
        .unwrap_or_default();
    match (refresh, code) {
        (false, "invalid_grant") => {
            "authorization code invalid or expired; try mcp login again".to_string()
        }
        (false, "invalid_client") => "client_id rejected by server".to_string(),
        (_, "") if parsed.is_some() => "OAuth token exchange failed".to_string(),
        (_, "") => format!("MCP OAuth token endpoint returned HTTP {status}"),
        (_, code) => format!("MCP OAuth token endpoint returned OAuth error {code}"),
    }
}

fn is_known_oauth_error_code(code: &str) -> bool {
    matches!(
        code,
        "invalid_request"
            | "invalid_client"
            | "invalid_grant"
            | "unauthorized_client"
            | "unsupported_grant_type"
            | "invalid_scope"
            | "server_error"
            | "temporarily_unavailable"
    )
}
#[derive(Clone)]
pub(crate) struct TokenProvider {
    inner: Arc<Mutex<TokenProviderInner>>,
    refresh: Arc<watch::Sender<RefreshState>>,
}

#[derive(Default)]
struct RefreshState {
    closed: bool,
    started: Option<Instant>,
}

struct RefreshInFlight<'a>(&'a watch::Sender<RefreshState>);

impl<'a> RefreshInFlight<'a> {
    fn begin(state: &'a watch::Sender<RefreshState>, deadline: Instant) -> McpResult<Self> {
        let started = state.send_if_modified(|state| {
            let now = Instant::now();
            if state.closed || now >= deadline {
                return false;
            }
            state.started = Some(now);
            true
        });
        if !started {
            remaining_time(deadline)?;
            return Err(McpError::Transport(
                "MCP OAuth connection is closing".to_owned(),
            ));
        }
        Ok(Self(state))
    }
}

impl Drop for RefreshInFlight<'_> {
    fn drop(&mut self) {
        self.0.send_modify(|state| state.started = None);
    }
}

#[derive(Debug)]
struct TokenProviderInner {
    mc_home: PathBuf,
    server_name: String,
    server_url: String,
    oauth: McpOAuthConfig,
    client: reqwest::blocking::Client,
}

impl TokenProvider {
    pub(crate) fn new(
        mc_home: PathBuf,
        server_name: String,
        server_url: String,
        oauth: McpOAuthConfig,
        client: reqwest::blocking::Client,
    ) -> Self {
        Self {
            refresh: Arc::new(watch::Sender::new(RefreshState::default())),
            inner: Arc::new(Mutex::new(TokenProviderInner {
                mc_home,
                server_name,
                server_url,
                oauth,
                client,
            })),
        }
    }

    pub(crate) fn access_token(&self, force_refresh: bool, deadline: Instant) -> McpResult<String> {
        // Keep shared callers (including session DELETE) behind an in-flight refresh so
        // rotating refresh tokens are never submitted twice. Disk locks stay confined
        // to the read/write helpers; MCP requests run after this guard is released.
        let inner = self.inner.lock().map_err(|_| {
            McpError::Transport("MCP OAuth token provider lock poisoned".to_string())
        })?;
        inner.access_token(force_refresh, deadline, &self.refresh)
    }

    pub(crate) fn close_refreshes(&self) {
        self.refresh.send_if_modified(|state| {
            if state.closed {
                return false;
            }
            state.closed = true;
            true
        });
    }

    pub(crate) async fn wait_for_refresh(&self, request_timeout: Duration) {
        let mut refresh = self.refresh.subscribe();
        let started = refresh.borrow().started;
        if let Some(started) = started {
            let deadline = started + request_timeout + crate::persistence::LOCK_WAIT_TIMEOUT;
            let _ = tokio::time::timeout_at(
                deadline.into(),
                refresh.wait_for(|state| state.started.is_none()),
            )
            .await;
        }
    }
}

impl std::fmt::Debug for TokenProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenProvider").finish_non_exhaustive()
    }
}

impl TokenProviderInner {
    fn access_token(
        &self,
        force_refresh: bool,
        deadline: Instant,
        refresh: &watch::Sender<RefreshState>,
    ) -> McpResult<String> {
        loop {
            remaining_time(deadline)?;
            let token = read_token_locked(&self.mc_home, &self.server_name)?.ok_or_else(|| {
                McpError::Config(format!(
                    "not authenticated; run magi-code mcp login {}",
                    self.server_name
                ))
            })?;
            self.validate_stored_token_metadata(&token, deadline)?;
            if !force_refresh && !token_needs_refresh(&token) {
                if token.access_token.trim().is_empty() {
                    return Err(McpError::Config(format!(
                        "not authenticated; run magi-code mcp login {}",
                        self.server_name
                    )));
                }
                return Ok(token.access_token);
            }
            let (refreshed, _in_flight) = self.refresh_stored_token(&token, deadline, refresh)?;
            if write_token_if_unchanged(&self.mc_home, &self.server_name, &token, &refreshed)? {
                return Ok(refreshed.access_token);
            }
        }
    }

    fn validate_stored_token_metadata(
        &self,
        token: &StoredToken,
        deadline: Instant,
    ) -> McpResult<()> {
        if !validate_token_url(token, &self.server_url) {
            return Err(self.relogin_error("server URL changed since last login"));
        }

        if let Some(endpoint) = token
            .token_endpoint
            .as_deref()
            .filter(|value| !value.is_empty())
        {
            validate_discovered_endpoint(
                "stored token_endpoint",
                endpoint,
                &self.server_url,
                self.oauth.authorization_server.as_deref(),
            )?;
        }
        if token.resource.is_none()
            && token.authorization_server.is_none()
            && token.issuer.is_none()
        {
            return Ok(());
        }
        let configured = self.oauth.authorization_server.as_deref();
        let protected =
            discover_protected_resource(&self.server_url, configured, &self.client, deadline)?;
        let identity_changed = |reason, discovery_incomplete| {
            if protected.fallback_after_fault || discovery_incomplete {
                McpError::Transport(format!(
                    "OAuth discovery did not finish; try again. If this continues after the server recovers, run magi-code mcp login {}",
                    self.server_name
                ))
            } else {
                self.relogin_error(reason)
            }
        };
        let current_resource = protected
            .metadata
            .as_ref()
            .map(|metadata| metadata.resource.as_str())
            .unwrap_or_else(|| without_fragment(&self.server_url));
        if token
            .resource
            .as_deref()
            .is_some_and(|stored| !same_url(without_fragment(stored), current_resource))
        {
            return Err(identity_changed(
                "OAuth resource changed since last login",
                protected.metadata.is_none() && protected.probe_failed,
            ));
        }
        let auth_server = select_authorization_server(configured, &protected, &self.server_url)?;
        if token
            .authorization_server
            .as_deref()
            .is_some_and(|stored| !same_issuer(stored, &auth_server))
        {
            return Err(identity_changed(
                "OAuth authorization server changed since last login",
                false,
            ));
        }
        let (metadata, authorization_fallback_after_fault) = discover_authorization_server(
            &auth_server,
            &self.server_url,
            configured,
            &self.client,
            deadline,
        )?;
        if token
            .issuer
            .as_deref()
            .is_some_and(|stored| !same_issuer(stored, &metadata.issuer))
        {
            return Err(identity_changed(
                "OAuth issuer changed since last login",
                authorization_fallback_after_fault,
            ));
        }
        if token
            .token_endpoint
            .as_deref()
            .is_some_and(|stored| !same_url(stored, &metadata.token_endpoint))
        {
            return Err(identity_changed(
                "OAuth token endpoint changed since last login",
                authorization_fallback_after_fault,
            ));
        }
        Ok(())
    }

    fn relogin_error(&self, reason: &str) -> McpError {
        McpError::Config(format!(
            "{reason}; run magi-code mcp login {}",
            self.server_name
        ))
    }

    fn refresh_stored_token<'a>(
        &self,
        stored: &StoredToken,
        deadline: Instant,
        state: &'a watch::Sender<RefreshState>,
    ) -> McpResult<(StoredToken, RefreshInFlight<'a>)> {
        let refresh = stored
            .refresh_token
            .as_deref()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                McpError::Config(format!(
                    "token expired; run magi-code mcp login {}",
                    self.server_name
                ))
            })?;
        let token_endpoint = stored
            .token_endpoint
            .as_deref()
            .filter(|endpoint| !endpoint.is_empty())
            .ok_or_else(|| self.relogin_error("stored OAuth login has no bound token endpoint"))?;
        // Once sent, give the token exchange the client's own timeout. Dropping
        // an async waiter must not discard a newly rotated refresh token.
        let in_flight = RefreshInFlight::begin(state, deadline)?;
        let response = refresh_token(
            token_endpoint,
            refresh,
            &stored.client_id,
            without_fragment(stored.resource.as_deref().unwrap_or(&self.server_url)),
            stored.client_secret.as_deref(),
            &self.client,
        )
        .map_err(|error| match error {
            McpError::Config(reason) => self.relogin_error(&reason),
            error => error,
        })?;
        let mut next = stored_token_from_response(
            response,
            &stored.client_id,
            stored.client_secret.clone(),
            &self.server_url,
            stored.authorization_server.clone(),
            stored.issuer.clone(),
            Some(token_endpoint.to_owned()),
            stored.resource.clone(),
            &stored.granted_scopes,
        )?;
        if next.refresh_token.is_none() {
            next.refresh_token = stored.refresh_token.clone();
        }
        Ok((next, in_flight))
    }
}

pub(super) fn token_needs_refresh(token: &StoredToken) -> bool {
    token
        .expires_at
        .is_some_and(|expires| expires <= Timestamp::now().as_second() + REFRESH_SKEW_SECONDS)
}

pub(crate) fn auth_status(
    mc_home: &Path,
    server_name: &str,
    server_url: &str,
) -> McpResult<&'static str> {
    match read_token(mc_home, server_name)? {
        None => Ok("not authenticated"),
        Some(token) if !validate_token_url(&token, server_url) => Ok("invalid (needs login)"),
        Some(token)
            if token_needs_refresh(&token)
                && token
                    .refresh_token
                    .as_ref()
                    .is_some_and(|value| !value.is_empty())
                && token
                    .token_endpoint
                    .as_ref()
                    .is_some_and(|value| !value.is_empty()) =>
        {
            Ok("expired (refreshable)")
        }
        Some(token) if token_needs_refresh(&token) => Ok("expired (needs login)"),
        Some(_) => Ok("authenticated"),
    }
}
#[expect(clippy::too_many_arguments)]
pub(crate) fn exchange_code(
    token_endpoint: &str,
    code: &str,
    redirect_uri: &str,
    client_id: &str,
    code_verifier: &str,
    resource: &str,
    client_secret: Option<&str>,
    client: &reqwest::blocking::Client,
) -> McpResult<TokenResponse> {
    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("client_id", client_id),
        ("code_verifier", code_verifier),
        ("resource", resource),
    ];
    if let Some(secret) = client_secret.filter(|value| !value.is_empty()) {
        form.push(("client_secret", secret));
    }
    post_token_form(token_endpoint, &form, client)
}

pub(super) fn refresh_token(
    token_endpoint: &str,
    refresh_token_value: &str,
    client_id: &str,
    resource: &str,
    client_secret: Option<&str>,
    client: &reqwest::blocking::Client,
) -> McpResult<TokenResponse> {
    let mut form = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token_value),
        ("client_id", client_id),
        ("resource", resource),
    ];
    if let Some(secret) = client_secret.filter(|value| !value.is_empty()) {
        form.push(("client_secret", secret));
    }
    post_token_form(token_endpoint, &form, client)
}

fn post_token_form(
    token_endpoint: &str,
    form: &[(&str, &str)],
    client: &reqwest::blocking::Client,
) -> McpResult<TokenResponse> {
    validate_oauth_endpoint("token_endpoint", token_endpoint)?;
    let refresh = form
        .iter()
        .any(|(key, value)| *key == "grant_type" && *value == "refresh_token");
    let response = client.post(token_endpoint).form(form).send().map_err(|_| {
        McpError::Transport(format!(
            "network error during OAuth token request to {}; try again",
            sanitize_url(token_endpoint)
        ))
    })?;
    let status = response.status();
    if status.is_server_error() {
        return Err(McpError::Transport(format!(
            "OAuth token endpoint returned HTTP {status}; try again"
        )));
    }
    if !status.is_success() {
        let permanent_status = refresh && matches!(status.as_u16(), 400 | 401 | 403);
        let refused = || McpError::Config(format!("OAuth refresh was refused (HTTP {status})"));
        let body = read_oauth_success_text(response, "MCP OAuth token error")
            .map_err(|error| if permanent_status { refused() } else { error })?;
        let code = serde_json::from_str::<OAuthErrorResponse>(&body)
            .ok()
            .and_then(|response| response.error);
        match code.as_deref() {
            Some("temporarily_unavailable" | "server_error") => {
                return Err(McpError::Transport(
                    "OAuth token endpoint is temporarily unavailable; try again".to_owned(),
                ));
            }
            Some(code) if refresh && is_known_oauth_error_code(code) => {
                return Err(McpError::Config(format!(
                    "OAuth refresh was refused ({code})"
                )));
            }
            _ if permanent_status => return Err(refused()),
            _ => {}
        }
        return Err(McpError::Transport(token_error_message(
            status, &body, refresh,
        )));
    }
    let text = read_oauth_success_text(response, "MCP OAuth token")?;
    let token: TokenResponse = serde_json::from_str(&text).map_err(|_| McpError::Protocol {
        code: -32700,
        message: "MCP OAuth token response is malformed JSON".to_string(),
    })?;
    validate_token_response(&token)?;
    Ok(token)
}

pub(super) fn read_oauth_success_text(
    response: reqwest::blocking::Response,
    response_label: &str,
) -> McpResult<String> {
    read_bounded_response_text(response, DEFAULT_BOUNDED_BODY_MAX_BYTES).map_err(|error| {
        let error = error.to_string();
        if error.contains("response exceeded") {
            McpError::Protocol {
                code: -32602,
                message: format!(
                    "{response_label} response exceeded {DEFAULT_BOUNDED_BODY_MAX_BYTES} bytes"
                ),
            }
        } else {
            McpError::Transport(format!("{response_label} response read failed; try again"))
        }
    })
}

#[expect(clippy::too_many_arguments)]
pub(crate) fn stored_token_from_response(
    response: TokenResponse,
    client_id: &str,
    client_secret: Option<String>,
    server_url: &str,
    authorization_server: Option<String>,
    issuer: Option<String>,
    token_endpoint: Option<String>,
    resource: Option<String>,
    fallback_scopes: &[String],
) -> McpResult<StoredToken> {
    validate_token_response(&response)?;
    let now = Timestamp::now().as_second();
    let mut scopes = response
        .scope
        .as_ref()
        .and_then(Value::as_str)
        .map(parsed_scopes)
        .unwrap_or_default();
    if scopes.is_empty() {
        scopes = fallback_scopes.to_vec();
    }
    let expires_at = response
        .expires_in
        .map(|seconds| {
            let seconds = i64::try_from(seconds).map_err(|_| McpError::Protocol {
                code: -32602,
                message: "MCP OAuth token response expires_in is too large".to_string(),
            })?;
            now.checked_add(seconds).ok_or_else(|| McpError::Protocol {
                code: -32602,
                message: "MCP OAuth token response expires_in is too large".to_string(),
            })
        })
        .transpose()?;
    Ok(StoredToken {
        client_id: client_id.to_string(),
        access_token: response.access_token,
        refresh_token: response.refresh_token.filter(|value| !value.is_empty()),
        expires_at,
        granted_scopes: scopes,
        client_secret,
        authorization_server,
        issuer,
        token_endpoint,
        resource,
        server_url: server_url.to_string(),
        token_received_at: now,
    })
}

fn validate_token_response(response: &TokenResponse) -> McpResult<()> {
    if response.access_token.trim().is_empty() {
        return Err(McpError::Protocol {
            code: -32602,
            message: "MCP OAuth token response missing access_token".to_string(),
        });
    }
    if !response.token_type.is_empty() && !response.token_type.eq_ignore_ascii_case("bearer") {
        return Err(McpError::Protocol {
            code: -32602,
            message: "MCP OAuth token response token_type is not bearer".to_string(),
        });
    }
    Ok(())
}
fn same_url(left: &str, right: &str) -> bool {
    reqwest::Url::parse(left)
        .ok()
        .zip(reqwest::Url::parse(right).ok())
        .is_some_and(|(left, right)| left == right)
}
