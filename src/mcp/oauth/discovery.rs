use super::{
    challenge::{BearerChallenge, bearer_challenge},
    *,
};
use reqwest::{
    StatusCode, Url,
    header::{ACCEPT, HeaderValue},
};

#[derive(Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub(super) struct ProtectedResourceMetadata {
    pub(crate) resource: String,
    #[serde(default)]
    pub(crate) authorization_servers: Vec<String>,
    #[serde(default)]
    pub(crate) scopes_supported: Option<Vec<String>>,
    #[serde(default, flatten)]
    pub(crate) extra: BTreeMap<String, Value>,
}

impl fmt::Debug for ProtectedResourceMetadata {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProtectedResourceMetadata")
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub(crate) struct AuthorizationServerMetadata {
    pub(crate) issuer: String,
    pub(crate) authorization_endpoint: String,
    pub(crate) token_endpoint: String,
    #[serde(default)]
    pub(crate) registration_endpoint: Option<String>,
    #[serde(default)]
    pub(crate) scopes_supported: Option<Vec<String>>,
    #[serde(default)]
    pub(crate) response_types_supported: Option<Vec<String>>,
    #[serde(default)]
    pub(crate) grant_types_supported: Option<Vec<String>>,
    #[serde(default)]
    pub(crate) code_challenge_methods_supported: Option<Vec<String>>,
    #[serde(default, flatten)]
    pub(crate) extra: BTreeMap<String, Value>,
}

impl fmt::Debug for AuthorizationServerMetadata {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthorizationServerMetadata")
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub(super) struct RegistrationResponse {
    pub(crate) client_id: String,
    #[serde(default)]
    pub(crate) client_secret: Option<String>,
    #[serde(default, flatten)]
    pub(crate) extra: BTreeMap<String, Value>,
}

impl fmt::Debug for RegistrationResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegistrationResponse")
            .finish_non_exhaustive()
    }
}
pub(super) struct ProtectedDiscovery {
    pub(super) metadata: Option<ProtectedResourceMetadata>,
    pub(super) scopes: Vec<String>,
    pub(super) probe_failed: bool,
    pub(super) fallback_after_fault: bool,
}

pub(super) fn incomplete_challenge() -> McpError {
    McpError::Transport("OAuth challenge discovery did not finish; try again".to_owned())
}

pub(super) fn discover_protected_resource(
    origin: &str,
    configured_issuer: Option<&str>,
    client: &reqwest::blocking::Client,
    deadline: Instant,
) -> McpResult<ProtectedDiscovery> {
    let origin = without_fragment(origin);
    let (challenge, probe_failed) = probe_challenge(origin, client, deadline)?;
    let (metadata, fallback_after_fault) = if let Some(url) = &challenge.metadata {
        let url =
            validate_discovered_endpoint("resource_metadata", url, origin, configured_issuer)?;
        let metadata = fetch_protected_metadata(client, url, deadline)?.ok_or_else(|| {
            McpError::Config("OAuth challenge resource metadata was not found".to_owned())
        })?;
        (Some(metadata), false)
    } else {
        let mut found = None;
        let mut first_error = None;
        let mut temporary_error = None;
        for url in protected_resource_metadata_urls(origin)? {
            match fetch_protected_metadata(client, url, deadline) {
                Ok(Some(metadata)) => {
                    found = Some(metadata);
                    break;
                }
                Ok(None) => {}
                Err(error @ McpError::Transport(_)) => {
                    temporary_error.get_or_insert(error);
                }
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
        if found.is_none() {
            if let Some(error) = temporary_error.or(first_error) {
                return Err(error);
            }
            (None, false)
        } else {
            (found, probe_failed || temporary_error.is_some())
        }
    };
    if let Some(metadata) = &metadata {
        validate_resource_identity(origin, &metadata.resource)?;
        if metadata.authorization_servers.is_empty() && configured_issuer.is_none() {
            if fallback_after_fault {
                return Err(incomplete_challenge());
            }
            return Err(McpError::Config(
                "OAuth protected-resource metadata has no authorization servers".to_owned(),
            ));
        }
    }
    Ok(ProtectedDiscovery {
        metadata,
        scopes: challenge.scopes,
        probe_failed,
        fallback_after_fault,
    })
}

fn fetch_protected_metadata(
    client: &reqwest::blocking::Client,
    url: Url,
    deadline: Instant,
) -> McpResult<Option<ProtectedResourceMetadata>> {
    let response = client
        .get(url)
        .timeout(probe_timeout(deadline)?)
        .send()
        .map_err(|_| {
            McpError::Transport(
                "network error during OAuth protected-resource discovery; try again".to_owned(),
            )
        })?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let status = response.status();
    if temporary_status(status) {
        return Err(McpError::Transport(format!(
            "OAuth protected-resource discovery returned HTTP {status}; try again"
        )));
    }
    if !status.is_success() {
        return Err(McpError::Config(format!(
            "OAuth protected-resource discovery returned HTTP {status}"
        )));
    }
    let text = read_oauth_success_text(response, "OAuth protected-resource metadata")?;
    let metadata = serde_json::from_str(&text).map_err(|_| McpError::Protocol {
        code: -32700,
        message: "OAuth protected-resource metadata is malformed".to_owned(),
    })?;
    Ok(Some(metadata))
}

fn temporary_status(status: StatusCode) -> bool {
    status.is_server_error()
        || matches!(
            status,
            StatusCode::REQUEST_TIMEOUT | StatusCode::TOO_MANY_REQUESTS
        )
}

fn probe_timeout(deadline: Instant) -> McpResult<Duration> {
    Ok((remaining_time(deadline)? / 4)
        .max(Duration::from_nanos(1))
        .min(Duration::from_secs(5)))
}

fn probe_challenge(
    origin: &str,
    client: &reqwest::blocking::Client,
    deadline: Instant,
) -> McpResult<(BearerChallenge, bool)> {
    let mut probe_failed = false;
    match client
        .get(origin)
        .header(ACCEPT, "text/event-stream")
        .timeout(probe_timeout(deadline)?)
        .send()
    {
        Ok(response) if response.status() == StatusCode::UNAUTHORIZED => {
            if let Some(challenge) = bearer_challenge(response.headers())?
                && (challenge.metadata.is_some() || !challenge.scopes.is_empty())
            {
                return Ok((challenge, false));
            }
        }
        Ok(response) => probe_failed = temporary_status(response.status()),
        Err(_) => probe_failed = true,
    }
    let probe = serde_json::json!({
        "jsonrpc":"2.0", "id":"mcp-oauth-probe", "method":"initialize",
        "params":crate::mcp::protocol::InitializeRequestParams::default(),
    });
    let Ok(response) = client
        .post(origin)
        .header(ACCEPT, "application/json, text/event-stream")
        .json(&probe)
        .timeout(probe_timeout(deadline)?)
        .send()
    else {
        return Ok((BearerChallenge::default(), true));
    };
    let result = if response.status() == StatusCode::UNAUTHORIZED {
        bearer_challenge(response.headers()).map(Option::unwrap_or_default)
    } else {
        Ok(BearerChallenge::default())
    };
    probe_failed |= temporary_status(response.status());
    let id = response
        .headers()
        .get("Mcp-Session-Id")
        .filter(|id| valid_probe_id(id))
        .cloned();
    drop(response);
    if let Some(mut id) = id {
        id.set_sensitive(true);
        if let Ok(timeout) = probe_timeout(deadline) {
            let _ = client
                .delete(origin)
                .header("Mcp-Session-Id", id)
                .header(
                    "MCP-Protocol-Version",
                    crate::mcp::protocol::PROTOCOL_VERSION,
                )
                .timeout(timeout.min(Duration::from_millis(500)))
                .send();
        }
    }
    result.map(|challenge| (challenge, probe_failed))
}

fn valid_probe_id(id: &HeaderValue) -> bool {
    (1..=8 * 1024).contains(&id.as_bytes().len())
        && id.as_bytes().iter().all(|b| (0x21..=0x7e).contains(b))
}

pub(super) fn discover_authorization_server(
    issuer: &str,
    origin: &str,
    configured_issuer: Option<&str>,
    client: &reqwest::blocking::Client,
    deadline: Instant,
) -> McpResult<(AuthorizationServerMetadata, bool)> {
    validate_discovered_endpoint("authorization_server", issuer, origin, configured_issuer)?;
    let mut temporary_error = false;
    for url in authorization_server_metadata_urls(issuer)? {
        let Ok(response) = client.get(url).timeout(probe_timeout(deadline)?).send() else {
            temporary_error = true;
            continue;
        };
        if !response.status().is_success() {
            temporary_error |= temporary_status(response.status());
            continue;
        }
        let text = match read_oauth_success_text(response, "OAuth authorization-server metadata") {
            Ok(text) => text,
            Err(error) => {
                temporary_error |= matches!(error, McpError::Transport(_));
                continue;
            }
        };
        let Ok(metadata) = serde_json::from_str::<AuthorizationServerMetadata>(&text) else {
            continue;
        };
        if !same_issuer(&metadata.issuer, issuer) {
            continue;
        }
        validate_metadata_endpoints(&metadata, origin, configured_issuer)?;
        return Ok((metadata, temporary_error));
    }
    if temporary_error {
        return Err(McpError::Transport(
            "OAuth authorization-server discovery did not finish; try again".to_owned(),
        ));
    }
    Err(McpError::Config(format!(
        "could not discover matching OAuth authorization server metadata at {}",
        sanitize_url(issuer)
    )))
}

pub(super) fn same_issuer(left: &str, right: &str) -> bool {
    fn identity(issuer: &str) -> Option<&str> {
        let url = endpoint_url("issuer", issuer).ok()?;
        if url.query().is_some() {
            return None;
        }
        Some(if url.path() == "/" {
            issuer.strip_suffix('/').unwrap_or(issuer)
        } else {
            issuer
        })
    }
    identity(left)
        .zip(identity(right))
        .is_some_and(|(left, right)| left == right)
}

pub(super) fn select_authorization_server(
    configured: Option<&str>,
    discovery: &ProtectedDiscovery,
    origin: &str,
) -> McpResult<String> {
    let protected = discovery.metadata.as_ref();
    if configured.is_none() && protected.is_none() && discovery.probe_failed {
        return Err(incomplete_challenge());
    }
    if let Some(configured) = configured {
        validate_issuer_url(configured)?;
        if let Some(protected) = protected
            && !protected.authorization_servers.is_empty()
            && !protected
                .authorization_servers
                .iter()
                .any(|issuer| same_issuer(issuer, configured))
        {
            if discovery.fallback_after_fault {
                return Err(incomplete_challenge());
            }
            return Err(McpError::Config("configured OAuth authorization_server is not listed in protected-resource metadata".to_owned()));
        }
        return Ok(configured.to_owned());
    }
    let mut first_error = None;
    for issuer in protected
        .into_iter()
        .flat_map(|metadata| &metadata.authorization_servers)
    {
        match validate_discovered_endpoint("authorization_server", issuer, origin, None)
            .and_then(|_| validate_issuer_url(issuer))
        {
            Ok(_) => return Ok(issuer.clone()),
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    Err(first_error.unwrap_or_else(|| {
        McpError::Config("MCP OAuth metadata has no usable authorization server".to_owned())
    }))
}

fn validate_issuer_url(issuer: &str) -> McpResult<()> {
    let url = endpoint_url("authorization_server", issuer)?;
    if url.query().is_some() {
        return Err(McpError::Config(
            "OAuth issuer URL must not contain a query".to_owned(),
        ));
    }
    Ok(())
}

pub(super) fn register_client(
    registration_endpoint: &str,
    redirect_uris: Vec<String>,
    client: &reqwest::blocking::Client,
) -> McpResult<RegistrationResponse> {
    validate_oauth_endpoint("registration_endpoint", registration_endpoint)?;
    let body = serde_json::json!({
        "redirect_uris": redirect_uris,
        "client_name": HTTP_CLIENT_NAME,
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
        "code_challenge_method": "S256"
    });
    let response = client
        .post(registration_endpoint)
        .json(&body)
        .send()
        .map_err(|_| {
            McpError::Transport("MCP OAuth dynamic client registration failed".to_string())
        })?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(McpError::Config(
            "server does not support dynamic client registration; configure client_id".to_string(),
        ));
    }
    if !response.status().is_success() {
        return Err(McpError::Transport(format!(
            "MCP OAuth dynamic client registration was rejected with HTTP {}",
            response.status()
        )));
    }
    let text = read_oauth_success_text(response, "MCP OAuth dynamic client registration")?;
    let registered: RegistrationResponse =
        serde_json::from_str(&text).map_err(|_| McpError::Protocol {
            code: -32700,
            message: "MCP OAuth dynamic client registration response is malformed JSON".to_string(),
        })?;
    if registered.client_id.trim().is_empty() {
        return Err(McpError::Protocol {
            code: -32602,
            message: "MCP OAuth dynamic client registration response missing client_id".to_string(),
        });
    }
    Ok(registered)
}
fn protected_resource_metadata_urls(origin: &str) -> McpResult<Vec<Url>> {
    let parsed = endpoint_url("server URL", origin)?;
    let root = "/.well-known/oauth-protected-resource";
    let mut urls = Vec::new();
    if parsed.path() != "/" {
        urls.push(well_known(&parsed, &format!("{root}{}", parsed.path())));
    }
    urls.push(well_known(&parsed, root));
    Ok(urls)
}

fn authorization_server_metadata_urls(issuer: &str) -> McpResult<Vec<Url>> {
    let parsed = endpoint_url("authorization_server", issuer)?;
    let path = parsed.path().strip_suffix('/').unwrap_or(parsed.path());
    let mut urls = vec![
        well_known(
            &parsed,
            &format!("/.well-known/oauth-authorization-server{path}"),
        ),
        well_known(&parsed, &format!("/.well-known/openid-configuration{path}")),
    ];
    if !path.is_empty() {
        urls.push(well_known(
            &parsed,
            &format!("{path}/.well-known/openid-configuration"),
        ));
    }
    Ok(urls)
}

fn well_known(url: &Url, path: &str) -> Url {
    let mut url = url.clone();
    url.set_path(path);
    url.set_query(None);
    url.set_fragment(None);
    url
}

// D67: accept a same-origin resource at the MCP endpoint or a segment parent.
fn validate_resource_identity(endpoint: &str, resource: &str) -> McpResult<()> {
    let mismatch = || {
        McpError::Config(
            "OAuth protected-resource identity does not match the MCP endpoint".to_owned(),
        )
    };
    validate_oauth_endpoint("resource", resource)?;
    let endpoint = reqwest::Url::parse(endpoint).map_err(|_| mismatch())?;
    let resource = reqwest::Url::parse(resource).map_err(|_| mismatch())?;
    let parent = resource.path();
    let path_matches = endpoint.path() == parent
        || endpoint
            .path()
            .strip_prefix(parent)
            .is_some_and(|suffix| parent.ends_with('/') || suffix.starts_with('/'));
    if resource.fragment().is_some() || endpoint.origin() != resource.origin() || !path_matches {
        return Err(mismatch());
    }
    Ok(())
}

fn validate_metadata_endpoints(
    metadata: &AuthorizationServerMetadata,
    origin: &str,
    configured_issuer: Option<&str>,
) -> McpResult<()> {
    for (field, endpoint) in [
        (
            "authorization_endpoint",
            Some(metadata.authorization_endpoint.as_str()),
        ),
        ("token_endpoint", Some(metadata.token_endpoint.as_str())),
        (
            "registration_endpoint",
            metadata.registration_endpoint.as_deref(),
        ),
    ] {
        if let Some(endpoint) = endpoint {
            validate_discovered_endpoint(field, endpoint, origin, configured_issuer)?;
        }
    }
    Ok(())
}

pub(super) fn validate_oauth_endpoint(field: &str, endpoint: &str) -> McpResult<()> {
    endpoint_url(field, endpoint).map(|_| ())
}

fn endpoint_url(field: &str, endpoint: &str) -> McpResult<Url> {
    let invalid = || {
        McpError::Config(format!(
            "MCP OAuth {field} must be an allowed absolute URL without credentials or a fragment"
        ))
    };
    if endpoint.chars().any(char::is_control) || endpoint.trim() != endpoint {
        return Err(invalid());
    }
    crate::config::validate_mcp_http_url_field("oauth", field, endpoint).map_err(|_| invalid())?;
    let url = Url::parse(endpoint).map_err(|_| invalid())?;
    if url.fragment().is_some() {
        return Err(invalid());
    }
    Ok(url)
}

pub(super) fn validate_discovered_endpoint(
    field: &str,
    endpoint: &str,
    origin: &str,
    configured_issuer: Option<&str>,
) -> McpResult<Url> {
    let url =
        Url::parse(endpoint).map_err(|_| McpError::Config(format!("invalid OAuth {field} URL")))?;
    let approved_origin = [Some(origin), configured_issuer]
        .into_iter()
        .flatten()
        .any(|approved| {
            Url::parse(approved).is_ok_and(|approved| approved.origin() == url.origin())
        });
    let host = url.host_str().unwrap_or_default().trim_end_matches('.');
    let local_ip = host
        .trim_matches(['[', ']'])
        .parse::<std::net::IpAddr>()
        .ok()
        .is_some_and(|ip| match ip.to_canonical() {
            std::net::IpAddr::V4(ip) => {
                ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
            }
            std::net::IpAddr::V6(ip) => {
                ip.is_loopback()
                    || ip.is_unique_local()
                    || ip.is_unicast_link_local()
                    || ip.is_unspecified()
            }
        });
    if !approved_origin && (local_ip || host == "localhost" || host.ends_with(".localhost")) {
        return Err(McpError::Config(format!(
            "MCP OAuth {field} points to a local or private origin. Set oauth.authorization_server to the trusted issuer if this is expected."
        )));
    }
    endpoint_url(field, endpoint)
}

pub(super) fn sanitize_url(url: &str) -> String {
    Url::parse(url).map_or_else(
        |_| "<invalid-url>".to_owned(),
        |url| url.origin().ascii_serialization(),
    )
}
