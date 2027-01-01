use super::challenge::{displayed_scopes, valid_scope};
use super::*;

#[derive(Clone)]
pub(crate) struct McpOAuthLoginOutcome {
    pub(crate) authorization_url: String,
    pub(crate) redirect_uri: String,
    pub(crate) state: String,
    pub(crate) verifier: String,
    pub(crate) client_id: String,
    pub(crate) client_secret: Option<String>,
    pub(crate) metadata: AuthorizationServerMetadata,
    pub(crate) resource: String,
    pub(crate) authorization_server: String,
    pub(crate) scopes: Vec<String>,
    pub(crate) configured_scopes_missing: Option<Vec<String>>,
    pub(crate) pkce_warning_host: Option<String>,
    pub(crate) fallback_after_fault: bool,
}

impl fmt::Debug for McpOAuthLoginOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("McpOAuthLoginOutcome")
            .finish_non_exhaustive()
    }
}
pub(super) fn generate_code_verifier() -> String {
    random_urlsafe(64)
}

pub(super) fn code_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

pub(super) fn generate_state() -> String {
    random_urlsafe(32)
}

fn authorization_url(
    authorization_endpoint: &str,
    client_id: &str,
    redirect_uri: &str,
    challenge: &str,
    state: &str,
    resource: &str,
    scopes: &[String],
) -> McpResult<String> {
    let mut url = reqwest::Url::parse(authorization_endpoint)
        .map_err(|_| McpError::Config("invalid OAuth authorization endpoint".to_owned()))?;
    let pairs = [
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("resource", resource),
    ];
    if url
        .query_pairs()
        .any(|(key, _)| key == "scope" || pairs.iter().any(|(reserved, _)| key == *reserved))
    {
        return Err(McpError::Config(
            "OAuth authorization endpoint contains a reserved query parameter".to_owned(),
        ));
    }
    url.query_pairs_mut().extend_pairs(pairs);
    if !scopes.is_empty() {
        url.query_pairs_mut()
            .append_pair("scope", &scopes.join(" "));
    }
    Ok(url.into())
}
pub(crate) fn prepare_login(
    server_url: &str,
    oauth: &McpOAuthConfig,
    redirect_uri: &str,
    client: &reqwest::blocking::Client,
    deadline: Instant,
) -> McpResult<McpOAuthLoginOutcome> {
    let configured = oauth.authorization_server.as_deref();
    let protected = discover_protected_resource(server_url, configured, client, deadline)?;
    let auth_server = select_authorization_server(configured, &protected, server_url)?;
    let (metadata, _) =
        discover_authorization_server(&auth_server, server_url, configured, client, deadline)?;
    if metadata
        .code_challenge_methods_supported
        .as_ref()
        .is_some_and(|methods| !methods.iter().any(|method| method == "S256"))
    {
        return Err(McpError::Config(
            "MCP OAuth authorization server does not support PKCE S256".to_owned(),
        ));
    }
    // D66: omission is a compatibility warning; the flow still uses S256.
    let pkce_warning_host = if metadata.code_challenge_methods_supported.is_none() {
        reqwest::Url::parse(&metadata.issuer)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
    } else {
        None
    };
    let configured_scopes: Vec<String> = oauth
        .scopes
        .iter()
        .flat_map(|entry| entry.split_whitespace())
        .map(str::to_owned)
        .collect();
    let mut configured_scopes_missing = None;
    let scopes = if !configured_scopes.is_empty() {
        let mut missing = protected
            .scopes
            .iter()
            .filter(|scope| !configured_scopes.contains(scope))
            .peekable();
        if missing.peek().is_some() {
            configured_scopes_missing = Some(displayed_scopes(missing));
        }
        configured_scopes
    } else if !protected.scopes.is_empty() {
        protected.scopes
    } else {
        protected
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.scopes_supported.as_ref())
            .into_iter()
            .flatten()
            .filter(|scope| valid_scope(scope))
            .cloned()
            .collect()
    };
    let registration = if oauth.client_id.is_none() {
        match metadata.registration_endpoint.as_deref() {
            Some(endpoint) => Some(register_client(
                endpoint,
                vec![redirect_uri.to_string()],
                client,
            )?),
            None => {
                return Err(McpError::Config(
                    "server does not support dynamic client registration; configure client_id"
                        .to_string(),
                ));
            }
        }
    } else {
        None
    };
    let client_id = oauth
        .client_id
        .clone()
        .or_else(|| registration.as_ref().map(|r| r.client_id.clone()))
        .ok_or_else(|| McpError::Config("MCP OAuth client_id missing".to_string()))?;
    let client_secret = registration.and_then(|r| r.client_secret);
    let verifier = generate_code_verifier();
    let challenge = code_challenge(&verifier);
    let state = generate_state();
    let resource = protected
        .metadata
        .as_ref()
        .map(|p| p.resource.clone())
        .unwrap_or_else(|| without_fragment(server_url).to_owned());
    let authorization_url = authorization_url(
        &metadata.authorization_endpoint,
        &client_id,
        redirect_uri,
        &challenge,
        &state,
        &resource,
        &scopes,
    )?;
    Ok(McpOAuthLoginOutcome {
        authorization_url,
        redirect_uri: redirect_uri.to_string(),
        state,
        verifier,
        client_id,
        client_secret,
        metadata,
        resource,
        authorization_server: auth_server,
        scopes,
        configured_scopes_missing,
        pkce_warning_host,
        fallback_after_fault: protected.fallback_after_fault,
    })
}
pub(crate) fn bind_callback_listener() -> McpResult<(TcpListener, String)> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| {
        McpError::Transport("could not bind MCP OAuth callback on 127.0.0.1".to_string())
    })?;
    listener
        .set_nonblocking(true)
        .map_err(McpError::transport)?;
    let addr = listener.local_addr().map_err(McpError::transport)?;
    Ok((listener, format!("http://{addr}{CALLBACK_PATH}")))
}

pub(crate) fn capture_loopback_or_manual_code(
    listener: Option<TcpListener>,
    expected_state: &str,
    redirect_uri: &str,
    timeout: Duration,
    cancel: &AtomicBool,
    manual_rx: Option<&Receiver<String>>,
) -> McpResult<String> {
    let deadline = Instant::now() + timeout;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(McpError::Transport(
                "MCP OAuth login cancelled; token unchanged".to_string(),
            ));
        }
        if let Some(rx) = manual_rx {
            match rx.try_recv() {
                Ok(input) => {
                    return parse_manual_fallback_input(&input, expected_state, redirect_uri);
                }
                Err(std::sync::mpsc::TryRecvError::Empty)
                | Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
            }
        }
        if let Some(listener) = &listener {
            match listener.accept() {
                Ok((mut stream, _)) => return handle_callback_stream(&mut stream, expected_state),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => {
                    return Err(McpError::Transport(format!(
                        "MCP OAuth callback failed: {error}"
                    )));
                }
            }
        }
        if Instant::now() >= deadline {
            return Err(McpError::Transport(
                "OAuth login timed out (no callback received within 5 minutes)".to_string(),
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn handle_callback_stream(stream: &mut TcpStream, expected_state: &str) -> McpResult<String> {
    // Accepted sockets can inherit nonblocking mode from the listener.
    stream.set_nonblocking(false).map_err(McpError::transport)?;
    stream
        .set_write_timeout(Some(CALLBACK_STREAM_TIMEOUT))
        .map_err(McpError::transport)?;
    let mut buf = [0_u8; 4096];
    let deadline = Instant::now() + CALLBACK_STREAM_TIMEOUT;
    let mut n = 0;
    let result = loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || n == buf.len() {
            break Err(McpError::Transport(
                "MCP OAuth callback request line did not complete within limits".to_owned(),
            ));
        }
        stream
            .set_read_timeout(Some(remaining))
            .map_err(McpError::transport)?;
        match stream.read(&mut buf[n..]) {
            Ok(count) if count > 0 => {
                n += count;
                if let Some(end) = buf[..n].windows(2).position(|bytes| bytes == b"\r\n") {
                    let line = std::str::from_utf8(&buf[..end]).map_err(|_| {
                        McpError::Transport(
                            "MCP OAuth callback request line is not UTF-8".to_owned(),
                        )
                    });
                    break line.and_then(|line| parse_callback_request_line(line, expected_state));
                }
            }
            _ => {
                break Err(McpError::Transport(
                    "MCP OAuth callback request line could not be read".to_owned(),
                ));
            }
        }
    };
    let (status, body) = if result.is_ok() {
        (
            "200 OK",
            "MCP OAuth login complete. You can close this tab.",
        )
    } else {
        (
            "400 Bad Request",
            "MCP OAuth login failed. Return to your terminal.",
        )
    };
    let response = format!(
        "HTTP/1.1 {status}\r\ncontent-type: text/html\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.shutdown(std::net::Shutdown::Write);
    // Discard already queued headers so closing the socket does not reset the reply.
    if stream.set_nonblocking(true).is_ok() {
        for _ in 0..16 {
            if !matches!(stream.read(&mut buf), Ok(n) if n > 0) {
                break;
            }
        }
    }
    result
}

pub(super) fn parse_callback_request_line(line: &str, expected_state: &str) -> McpResult<String> {
    let Some(target) = line
        .strip_prefix("GET ")
        .and_then(|rest| rest.split_whitespace().next())
    else {
        return Err(McpError::Transport(
            "MCP OAuth callback was malformed".to_string(),
        ));
    };
    parse_redirect_target(target, expected_state)
}

fn parse_manual_fallback_input(
    input: &str,
    expected_state: &str,
    redirect_uri: &str,
) -> McpResult<String> {
    let malformed = || {
        McpError::Transport(
            "paste the complete loopback callback address, including its query".to_owned(),
        )
    };
    let trimmed = input.trim();
    if trimmed.len() > 4096 || trimmed.chars().any(char::is_control) {
        return Err(malformed());
    }
    let (base, query) = trimmed.split_once('?').ok_or_else(malformed)?;
    if base != redirect_uri || query.contains('#') {
        return Err(malformed());
    }
    parse_redirect_query(query, expected_state)
}

fn parse_redirect_target(target: &str, expected_state: &str) -> McpResult<String> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != CALLBACK_PATH {
        return Err(McpError::Transport(
            "MCP OAuth callback used an unexpected path".to_string(),
        ));
    }
    parse_redirect_query(query, expected_state)
}

fn parse_redirect_query(query: &str, expected_state: &str) -> McpResult<String> {
    if query.contains('#') {
        return Err(McpError::Transport(
            "MCP OAuth callback contains a fragment".to_owned(),
        ));
    }
    let params = parse_query(query)?;
    for field in ["code", "state"] {
        if params.iter().filter(|(key, _)| key == field).count() > 1 {
            return Err(McpError::Transport(
                "MCP OAuth callback contains duplicate code or state".to_owned(),
            ));
        }
    }
    if params.iter().any(|(key, _)| key == "error") {
        return Err(McpError::Transport(
            "MCP OAuth provider rejected login".to_string(),
        ));
    }
    let state = params
        .iter()
        .find(|(key, _)| key == "state")
        .map(|(_, value)| value.as_str())
        .unwrap_or_default();
    if state != expected_state {
        return Err(McpError::Transport(
            "OAuth state mismatch — possible CSRF attack or stale login attempt".to_string(),
        ));
    }
    params
        .into_iter()
        .find(|(key, value)| key == "code" && !value.is_empty())
        .map(|(_, value)| value)
        .ok_or_else(|| {
            McpError::Transport("OAuth callback received without authorization code".to_string())
        })
}

pub(super) fn parse_query(query: &str) -> McpResult<Vec<(String, String)>> {
    query
        .split('&')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (k, v) = part.split_once('=').unwrap_or((part, ""));
            Ok((decode_pct(k)?, decode_pct(v)?))
        })
        .collect()
}

fn decode_pct(input: &str) -> McpResult<String> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(McpError::Transport(
                    "MCP OAuth callback query contains malformed percent escape".to_string(),
                ));
            }
            let high = hex_digit(bytes[i + 1]).ok_or_else(|| {
                McpError::Transport(
                    "MCP OAuth callback query contains malformed percent escape".to_string(),
                )
            })?;
            let low = hex_digit(bytes[i + 2]).ok_or_else(|| {
                McpError::Transport(
                    "MCP OAuth callback query contains malformed percent escape".to_string(),
                )
            })?;
            out.push((high << 4) | low);
            i += 3;
        } else {
            out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| {
        McpError::Transport("MCP OAuth callback query contains invalid UTF-8".to_string())
    })
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn random_urlsafe(bytes: usize) -> String {
    let mut out = Vec::new();
    while out.len() < bytes {
        out.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    }
    out.truncate(bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(out)
}
