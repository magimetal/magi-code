# MCP Phase 3 OAuth 2.1 Authentication Implementation Plan

## Objective

Add OAuth 2.1 authentication for remote MCP Streamable HTTP servers on top of the existing Phase 2 HTTP transport: protected-resource and authorization-server discovery, Authorization Code + PKCE, optional dynamic client registration, token storage under `MC_HOME`, proactive refresh, reactive 401 refresh/retry, and `magi-code mcp login/logout <server>` diagnostics. Implementation stays from-scratch, blocking/synchronous, no Tokio, no async runtime, no `rmcp`, and no new crate dependencies unless a later approved ADR changes that constraint.

## Evidence

- Observed: ADR-0045 already records from-scratch MCP, blocking runtime, no `rmcp`, no async/Tokio, and explicitly says future OAuth/auth follows that approach unless a later ADR changes it.
- Observed: Phase 2 HTTP exists in `src/mcp/http.rs` with `reqwest::blocking::Client`, POST/GET/DELETE, `Mcp-Session-Id`, `MCP-Protocol-Version`, SSE parsing, bounded HTTP error bodies, redacted header values, cancellation checks, and a background GET SSE thread.
- Observed: static header auth exists in `src/mcp/headers.rs`; sensitive header values must use `{env:VAR}` and are resolved only during HTTP connection construction.
- Observed: `McpClient` already wraps `McpConnection::{Stdio, Http}` in `src/mcp/client.rs`; Phase 3 can keep OAuth HTTP-only inside or adjacent to `HttpConnection` without affecting stdio.
- Observed: config shape is currently `McpServerConfig::{Stdio, Http}` and `McpHttpServerConfig { url, headers, enabled, timeout }` in `src/config/settings.rs`.
- Observed: `src/login.rs` already has reusable local patterns for PKCE S256 (`sha2` + `base64 URL_SAFE_NO_PAD`), CSRF state, percent encoding, callback parsing, loopback `TcpListener`, 5-minute wait timeout, bounded stream read timeout, manual-paste fallback, token refresh, redacted `Debug`, and auth persistence through atomic config helpers.
- Observed: `src/persistence.rs` provides `atomic_write_with_permissions(path, bytes, Some(0o600))` and `CrossProcessFileLock`, which are the right primitives for MCP token files.
- Observed: `Cargo.toml` already has `base64`, `sha2`, `uuid`, `chrono`, `reqwest` with blocking/form/json/rustls, `serde`, and `serde_json`; Phase 3 does not need new dependencies for PKCE, random state, form posts, or token timestamps.
- Observed: CLI currently supports `magi-code mcp list` and `magi-code mcp test <server>` in `src/cli/mod.rs` and `src/cli/mcp.rs`; subcommands are isolated from provider auth and sessions.

## Scope

### In Phase 3

- OAuth config under existing HTTP MCP server entries.
- Explicit OAuth trigger from config, plus optional discovery-on-401 diagnostic only; no automatic interactive auth during normal agent runs.
- MCP protected-resource metadata discovery from the MCP server origin.
- OAuth authorization-server metadata discovery from the selected auth server.
- Metadata cache per server token record or sidecar cache under `MC_HOME/mcp-oauth/` using atomic writes.
- Authorization Code + PKCE S256 using a localhost callback listener on a random ephemeral port.
- Browser-open attempt plus printed fallback URL and optional manual-paste fallback.
- Token exchange and refresh using blocking `reqwest` form posts.
- Token storage per configured MCP server under `MC_HOME/mcp-tokens/<server>.json` with 0600 permissions and cross-process lock.
- Optional dynamic client registration when `registration_endpoint` exists and no `client_id` is configured or stored.
- Bearer token injection into HTTP MCP requests after static Phase 2 headers are resolved.
- Proactive refresh before expiry and reactive refresh/retry once on HTTP 401.
- `magi-code mcp login <server>` and `magi-code mcp logout <server>`.
- `magi-code mcp list` auth status: unauthenticated/authenticated/expired/refreshable/login required.
- `magi-code mcp test <server>` works for OAuth-authenticated HTTP servers.
- Secret redaction tests for tokens, auth codes, client secrets, and bearer headers.

### Explicitly Deferred

- Client Credentials grant.
- Device Code grant.
- Legacy SSE transport.
- WebSocket transport.
- Resources, prompts, sampling, elicitation.
- `tools/list_changed` dynamic refresh.
- MCP server mode.
- Multi-tenant token management beyond one local user with multiple configured servers.
- Automatic browser-based login from background agent/tool execution.

## Design Decisions

1. **Config shape: add `oauth` to `McpHttpServerConfig`; do not add a new enum variant.** OAuth authenticates the existing Streamable HTTP transport; it does not create a third transport. This preserves Phase 2 static-header auth and keeps `McpServerConfig::Http` as the single remote transport shape.
2. **OAuth trigger is explicit config for behavior, with passive 401 discovery diagnostics.** If `oauth` is absent, Phase 2 static header auth remains unchanged. If a non-OAuth HTTP server returns 401 and `WWW-Authenticate` points at protected-resource metadata, diagnostics should say `server appears to require OAuth; add mcp_servers.<server>.oauth and run magi-code mcp login <server>`, but normal runtime must not start an interactive browser flow.
3. **Token key is server config name, not URL hash.** CLI commands address configured server names, names are already validated as ASCII namespace-safe, and server-name storage avoids orphaning tokens when an endpoint path changes intentionally. Store a copy/hash of the URL in the token file and reject/relogin if the configured URL no longer matches.
4. **Token storage path: `$MC_HOME/mcp-tokens/<server>.json`.** This keeps tokens out of `settings.json` and separate from provider auth records. Use `CrossProcessFileLock` on the token file and `atomic_write_with_permissions(..., Some(0o600))` for every write.
5. **Refresh strategy: proactive and reactive.** Before each OAuth-protected request, refresh if `expires_at <= now + 60s`. If an authenticated HTTP request receives 401, force refresh once and retry the same request once. Do not retry non-auth 4xx/5xx and do not retry twice.
6. **Dynamic client registration is in Phase 3, but only when metadata advertises `registration_endpoint`.** If no configured or stored `client_id` exists and no registration endpoint exists, fail login with an actionable diagnostic. Store returned `client_id`; store `client_secret` only if returned, redacted everywhere, 0600 token file only.
7. **Login is interactive CLI: print URL, attempt browser open best-effort, wait for localhost callback, allow manual paste fallback if callback fails.** Reuse `src/login.rs` patterns, but use an ephemeral loopback port instead of fixed `1455` to avoid collisions.
8. **Callback server binds loopback only.** Bind `127.0.0.1:0` for IPv4 first. Redirect URI is `http://127.0.0.1:<port>/mcp/oauth/callback`. Do not bind `0.0.0.0`.
9. **ADR supplement is warranted.** ADR-0045 covers from-scratch/blocking/no-`rmcp`; Phase 3 adds a new OAuth/token subsystem, persistent secret store, browser/callback interaction, dynamic registration, and HTTP auth middleware. Create ADR-0046 as a focused supplement that cross-links ADR-0045 and the Phase 3 PRD.
10. **PRD is warranted.** OAuth remote MCP is a user-facing feature with new config, CLI commands, token lifecycle, and security guarantees. Create PRD-0068 before implementation and move it Active when implementation begins.

## Settings Shape

Add optional `oauth` to HTTP MCP server config. Static `headers` remain supported for non-OAuth servers and for non-sensitive custom headers. Reject `Authorization` in `headers` when `oauth` is configured to avoid ambiguous double auth.

```json
{
  "mcp_servers": {
    "remote_search": {
      "type": "http",
      "url": "https://mcp.example.com/mcp",
      "headers": {
        "X-Team": "platform"
      },
      "oauth": {
        "client_id": "optional-public-client-id",
        "scopes": ["search", "offline_access"],
        "authorization_server": "https://auth.example.com"
      },
      "enabled": true,
      "timeout": 30
    }
  }
}
```

Rust shape:

```rust
pub struct McpHttpServerConfig {
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub oauth: Option<McpOAuthConfig>,
    pub enabled: bool,
    pub timeout: Option<u64>,
}

pub struct McpOAuthConfig {
    pub client_id: Option<String>,
    pub scopes: Vec<String>,
    pub authorization_server: Option<String>,
}
```

Validation rules:

- `oauth.client_id`, when present, must be non-empty after trim and must not look like a secret.
- `oauth.scopes` entries must be non-empty, ASCII, no control characters, no whitespace-only values; serialize as space-delimited OAuth `scope` during authorization/token requests.
- `oauth.authorization_server`, when present, must be absolute `https://`; allow localhost HTTP only for tests/local development using the same URL policy as MCP HTTP URLs.
- If `oauth` exists, `headers.Authorization` and `headers.Proxy-Authorization` are rejected because OAuth owns bearer injection.
- `settings.json` must not contain `access_token`, `refresh_token`, `client_secret`, authorization codes, or bearer values.

## Token Storage Format

Path: `$MC_HOME/mcp-tokens/<server>.json`, where `<server>` is the validated config key.

Permissions: create/write with mode `0600` on Unix via `atomic_write_with_permissions(path, bytes, Some(0o600))`. Lock path is derived by `CrossProcessFileLock::acquire(&token_file)` before read-modify-write and refresh.

```json
{
  "version": 1,
  "server_name": "remote_search",
  "server_url": "https://mcp.example.com/mcp",
  "resource": "https://mcp.example.com/mcp",
  "authorization_server": "https://auth.example.com",
  "issuer": "https://auth.example.com",
  "client_id": "public-or-registered-client-id",
  "client_secret": "optional-confidential-client-secret",
  "access_token": "...",
  "refresh_token": "...",
  "token_type": "bearer",
  "expires_at": 1790000000,
  "token_received_at": 1789996400,
  "granted_scopes": ["search", "offline_access"],
  "metadata": {
    "authorization_endpoint": "https://auth.example.com/oauth/authorize",
    "token_endpoint": "https://auth.example.com/oauth/token",
    "registration_endpoint": "https://auth.example.com/oauth/register"
  }
}
```

All token structs implement custom `Debug` that redacts `client_secret`, `access_token`, `refresh_token`, auth codes, PKCE verifier, and state.

## Module Structure

```text
src/mcp/
├── mod.rs          # add oauth module export crate-private
├── client.rs       # pass token store/auth context into HTTP connection construction if needed
├── http.rs         # call auth provider before request; 401 refresh/retry once
├── headers.rs      # keep static header resolution; reject Authorization+oauth in config validation
├── oauth.rs        # discovery, metadata structs, PKCE attempt, callback, token exchange/refresh, storage
├── oauth_cli.rs    # optional if CLI glue would make cli/mcp.rs too large
└── tests           # unit tests stay near modules; loopback auth fixture can live in oauth.rs tests
```

Prefer one `src/mcp/oauth.rs` first. Extract `oauth/storage.rs` only if the file becomes hard to navigate after tests; do not pre-split.

## Implementation Tasks

### 1. Create governance docs before code

**What:** Create Phase 3 PRD and ADR supplement.

**Where:**
- `docs/prd/0068-mcp-oauth-http-client-support.md`
- `docs/prd/README.md`
- `docs/adr/0046-mcp-oauth-token-authentication.md`
- `docs/adr/README.md`

**Why:** OAuth adds user-facing behavior, persistent token storage, browser/callback interaction, dynamic registration, and auth middleware; future maintainers need the security model and alternatives recorded.

**Acceptance criteria:** PRD is Active before implementation starts; ADR is Accepted and cross-links PRD-0068 and ADR-0045.

**Guardrails:** Do not put sample tokens, auth codes, client secrets, or bearer headers in docs. Use placeholders only.

**Verification:** `rg "0068|0046|OAuth|mcp oauth|mcp login" docs/prd docs/adr`.

### 2. Add OAuth config structs and validation

**What:** Add `McpOAuthConfig` under `McpHttpServerConfig` and validate it.

**Where:**
- `src/config/settings.rs`
- `config/example.settings.json` if MCP examples live there
- `state/settings.schema.json` generated by existing schema path

**Why:** OAuth must be opt-in without breaking Phase 2 static header auth.

**Acceptance criteria:**
- HTTP config without `oauth` deserializes exactly as Phase 2.
- HTTP config with `oauth` deserializes and appears in schema.
- `Authorization` header plus `oauth` is rejected.
- Invalid auth server URLs, blank client IDs, blank scopes, control chars, and whitespace-only scopes are rejected with actionable config-key diagnostics.

**Guardrails:** Do not add token fields to settings. Do not auto-map provider auth variables into MCP OAuth.

**Verification:** Focused settings tests in `src/config/settings.rs`; schema test asserts `McpOAuthConfig`, `client_id`, `scopes`, and `authorization_server` exist.

### 3. Add OAuth domain structs with redacted Debug

**What:** Model protected-resource metadata, authorization-server metadata, registration response, token response, stored token, and PKCE attempt.

**Where:** `src/mcp/oauth.rs`.

**Key types/functions:**
- `ProtectedResourceMetadata { resource, authorization_servers }`
- `AuthorizationServerMetadata { issuer, authorization_endpoint, token_endpoint, registration_endpoint, scopes_supported, response_types_supported, grant_types_supported, code_challenge_methods_supported }`
- `ClientRegistrationResponse { client_id, client_secret, ... }`
- `TokenResponse { access_token, refresh_token, token_type, expires_in, scope }`
- `StoredMcpOAuthToken { version, server_name, server_url, resource, authorization_server, issuer, client_id, client_secret, access_token, refresh_token, token_type, expires_at, token_received_at, granted_scopes, metadata }`
- `McpOAuthAttempt { verifier, state, challenge, redirect_uri }`

**Why:** Keep OAuth state typed and auditable; redaction must be enforceable at struct boundaries.

**Acceptance criteria:**
- Serde handles optional fields from real OAuth metadata.
- `Debug` for all secret-bearing structs redacts secret fields.
- Token normalization requires non-empty `access_token` and bearer token type when token type is present.
- `expires_at = Utc::now().timestamp() + expires_in` when `expires_in` exists.

**Guardrails:** Do not store raw `WWW-Authenticate` headers or token response bodies unbounded in errors.

**Verification:** Unit tests for deserialization, token normalization, missing required fields, and `Debug` redaction.

### 4. Implement PKCE/state helpers by reusing `src/login.rs` patterns

**What:** Implement PKCE S256 challenge, CSRF state, percent encoding, query parsing, and callback validation for MCP OAuth.

**Where:** `src/mcp/oauth.rs`; copy/adapt small helpers from `src/login.rs` if they are private and provider-specific.

**Why:** Existing project pattern already uses approved dependencies (`uuid`, `base64`, `sha2`) and redaction behavior.

**Acceptance criteria:**
- `code_verifier` length is 43-128 URL-safe chars.
- `code_challenge = BASE64URL_NO_PAD(SHA256(code_verifier))`.
- `state` is cryptographically random enough for local CSRF protection using existing UUID-v4 entropy aggregation.
- Authorization URL contains `response_type=code`, `client_id`, `redirect_uri`, `code_challenge`, `code_challenge_method=S256`, `state`, `resource`, and optional `scope`.
- Callback parser requires path `/mcp/oauth/callback`, matching state, and non-empty code.

**Guardrails:** Never include code, state, verifier, or challenge in error messages except redacted placeholders.

**Verification:** Unit tests for challenge vectors, URL encoding, callback success, state mismatch redaction, malformed percent escape redaction, and error callback redaction.

### 5. Implement OAuth metadata discovery

**What:** Discover MCP protected resource and authorization server metadata.

**Where:** `src/mcp/oauth.rs`.

**Key functions:**
- `discover_protected_resource(client, mcp_url) -> McpResult<ProtectedResourceMetadata>`
- `discover_authorization_server(client, auth_server_url) -> McpResult<AuthorizationServerMetadata>`
- `select_authorization_server(configured, protected_metadata) -> McpResult<String>`

**Discovery rules:**
- If a 401 response includes `WWW-Authenticate` with a valid `resource_metadata` URL, use that metadata URL for OAuth discovery when OAuth is configured; for non-OAuth-configured HTTP servers, parse it only for passive diagnostics.
- If no usable `resource_metadata` URL is available, try endpoint-path protected-resource metadata first at `<origin>/.well-known/oauth-protected-resource/<mcp_endpoint_path>`.
- If endpoint-path metadata is unavailable, fall back to root protected-resource metadata at `<origin>/.well-known/oauth-protected-resource` as given in the supplied Phase 3 protocol reference.
- Authorization server metadata primary URL follows the supplied reference: `<auth_server>/.well-known/oauth-authorization-server`.
- Compatibility fallback when the auth-server issuer has a path or exposes OIDC metadata: try RFC 8414 path-insertion and OIDC forms before failing, bounded to same-origin HTTPS/localhost URLs.
- If `oauth.authorization_server` is configured, prefer it and verify it appears in protected metadata when metadata exists.
- Require metadata to support `authorization_code` or omit `grant_types_supported`; require `S256` in `code_challenge_methods_supported` if the field exists.
- Cache discovered metadata inside the token record after successful login; use it as a fallback if discovery endpoint temporarily fails during refresh.

**Why:** OAuth endpoints are not necessarily the MCP server URL; metadata keeps server-specific auth correct.

**Acceptance criteria:**
- 404 protected resource is reported as OAuth discovery unavailable, not as a token failure.
- Malformed metadata yields bounded errors naming the missing field, not raw bodies.
- Auth server URL diagnostics strip query/fragment and credentials.
- Tests assert discovery order: `WWW-Authenticate resource_metadata` wins when OAuth is configured; otherwise endpoint-path protected-resource metadata is tried before root metadata; root fallback occurs only after endpoint-path fails. Tests also cover authorization-server path/OIDC fallback and unsupported metadata diagnostics.

**Guardrails:** No network calls in tests except loopback. Do not echo metadata response bodies in errors.

**Verification:** Loopback mock tests for happy discovery, 404, malformed JSON, unsupported PKCE methods, multiple auth servers, and configured auth-server override.

### 6. Implement optional dynamic client registration

**What:** Register a public/confidential client when no configured/stored `client_id` exists and metadata has `registration_endpoint`.

**Where:** `src/mcp/oauth.rs`.

**Registration request:**

```json
{
  "client_name": "magi-code MCP",
  "redirect_uris": ["http://127.0.0.1:<port>/mcp/oauth/callback"],
  "grant_types": ["authorization_code", "refresh_token"],
  "response_types": ["code"],
  "token_endpoint_auth_method": "none"
}
```

If server returns `client_secret`, store it in the token file and include it in token requests only when required by server behavior; default public-client PKCE path omits it.

**Why:** Some MCP OAuth servers need dynamic clients; static client IDs are not always known to users.

**Acceptance criteria:**
- If `client_id` exists in config, registration is skipped.
- If stored token has `client_id`, registration is skipped unless user runs login after deleting token.
- If no `client_id` and no `registration_endpoint`, login fails with `OAuth client_id missing; configure mcp_servers.<server>.oauth.client_id or use an authorization server with dynamic registration`.
- Registration errors are bounded and do not echo client_secret.

**Guardrails:** Do not add dynamic registration for normal runtime request paths; only CLI login may register.

**Verification:** Mock auth server tests for configured client, registration success, no endpoint failure, registration error body cap, and client_secret redaction.

### 7. Implement token file read/write/lock helpers

**What:** Store, load, delete, and refresh tokens safely.

**Where:** `src/mcp/oauth.rs` or minimal `src/mcp/oauth_storage.rs` only if warranted.

**Key functions:**
- `token_path(paths: &McPaths, server_name: &str) -> PathBuf`
- `read_token(paths, server_name) -> McpResult<Option<StoredMcpOAuthToken>>`
- `write_token_locked(paths, server_name, token) -> McpResult<()>`
- `delete_token(paths, server_name) -> McpResult<bool>`
- `with_token_lock(paths, server_name, f)`

**Why:** Token storage is the highest security-risk persistent state in Phase 3.

**Acceptance criteria:**
- Token directory created under `MC_HOME/mcp-tokens`.
- Token writes are atomic and mode 0600 on Unix.
- Lock acquired before read-modify-write and refresh.
- Invalid/corrupt token JSON returns login-required diagnostic, not panic.
- Mismatch between stored token `server_url`, `resource`, `authorization_server`, or `issuer` and current config/discovery causes login-required diagnostic.
- Logout deletes token file and leaves settings unchanged.

**Guardrails:** Do not use `settings.json` or `auth.json` for MCP server tokens. Do not serialize tokens into sessions or provider payloads.

**Verification:** Temp `MC_HOME` tests for write mode, atomic readback, delete, corrupt file, URL/resource/authorization-server/issuer mismatch, concurrent refresh lock behavior, and debug/error redaction.

### 8. Implement CLI login flow

**Dependency:** Implement Task 12 token exchange/refresh before wiring this CLI command, even if code lands in the same patch.

**What:** Add `magi-code mcp login <server>` that performs discovery, optional registration, PKCE authorization, callback capture/manual fallback, token exchange, and token storage.

**Where:**
- `src/cli/mod.rs`: add `McpCommand::Login { server: String }`
- `src/cli/mcp.rs`: CLI glue and stdout/stderr behavior
- `src/mcp/oauth.rs`: reusable login operation

**CLI contract:**

```text
magi-code mcp login <server>
```

Behavior:
- Validates server exists, enabled, HTTP, and has `oauth` config.
- Prints authorization URL to stderr, attempts browser open best-effort, waits up to 5 minutes.
- If browser open fails, still prints URL and waits for manual paste/callback.
- Stores token on success and prints `MCP server '<server>' authenticated` without token details.

**Browser opening decision:**
- `src/login.rs` currently prints URL but does not open a browser.
- With no new dependencies, implement best-effort platform command in one small helper: macOS `open`, Windows `cmd /C start`, Linux `xdg-open`; ignore failure and keep printed URL as the supported fallback.
- Do not require browser open success for login success.

**Acceptance criteria:**
- Login success writes token file 0600.
- State mismatch fails without modifying existing token.
- Token exchange failure leaves existing token unchanged.
- Browser-open failure does not fail login if user completes callback/manual paste.

**Guardrails:** Do not print auth code, state, verifier, access token, refresh token, or client secret. Do not attach to sessions or require provider credentials.

**Verification:** Loopback mock OAuth server test with callback request; test manual paste parser; test browser opener as injectable no-op/failure; CLI test with temp `MC_HOME` and mock server.

### 9. Implement CLI logout and list auth status

**What:** Add logout and auth status display.

**Where:**
- `src/cli/mod.rs`: add `McpCommand::Logout { server: String }`
- `src/cli/mcp.rs`
- `src/mcp/oauth.rs`

**CLI contract:**

```text
magi-code mcp logout <server>
magi-code mcp list
```

List output extension:
- No OAuth config: omit auth marker or show `auth: none`.
- OAuth configured + no token: `auth: login required`.
- Token valid: `auth: authenticated`.
- Token expired + refresh token exists: `auth: refreshable`.
- Token expired + no refresh token: `auth: expired; login required`.
- Token corrupt/URL mismatch: stderr diagnostic, auth marker `invalid; login required`.

**Why:** Users need local token lifecycle controls without editing files manually.

**Acceptance criteria:**
- Logout deletes token file and prints whether credentials were removed or absent.
- List never prints token file path by default if path could reveal user-sensitive directories; if included, only under verbose mode if one exists later.
- `mcp test <server>` tells unauthenticated users to run `magi-code mcp login <server>`.

**Guardrails:** Do not revoke remote tokens in Phase 3 unless metadata later proves a revocation endpoint and user explicitly asks; local logout only.

**Verification:** CLI tests for list states, logout absent/present, unauthenticated test diagnostic, and no secret leakage.

### 10. Integrate token provider into HTTP transport

**Dependency:** Requires Tasks 7 and 12: token storage plus token exchange/refresh must exist before HTTP request auth is enabled.

**What:** Make OAuth-authenticated HTTP connections inject bearer tokens and refresh when needed.

**Where:**
- `src/mcp/http.rs`
- `src/mcp/client.rs`
- `src/mcp/manager.rs` if connect needs `McPaths`
- `src/tools/runtime.rs` / `src/agent/runner.rs` if manager construction needs paths
- `src/cli/mcp.rs` for test path

**Design:**
- Add an optional `McpOAuthRuntime` or `McpOAuthTokenProvider` to `HttpConnection` when config has `oauth`.
- Provider owns `McPaths`, server name, URL/resource, config scopes, discovered metadata cache, and token file locking.
- Before building each POST/GET/DELETE request, call `access_token_for_request(force_refresh=false)` and add `Authorization: Bearer <token>` after static headers.
- If POST returns 401 and OAuth is configured, call `access_token_for_request(force_refresh=true)` and retry the exact request once.
- GET SSE background stream should use the current token at open time; if it gets 401, record stream unavailable/auth required without spawning browser.

**Why:** Auth belongs below `McpClient` so list/call/test paths share it and stdio remains untouched.

**Acceptance criteria:**
- OAuth absent: request behavior byte-for-byte equivalent to Phase 2 tests.
- OAuth present + valid token: Authorization header is injected and static non-sensitive headers remain.
- OAuth present + missing token: connect/list/test fails with login-required diagnostic.
- Expired token + refresh token: refreshes before request and writes replacement token.
- 401 on request: refreshes and retries once; second 401 returns login-required/auth-failed diagnostic.
- Refresh response with new refresh token replaces old one; response without refresh token preserves old refresh token.

**Guardrails:** Do not refresh while holding unrelated HTTP connection locks. Do not hold token-file lock while waiting on long MCP request after token is obtained. Do not retry `tools/call` more than once.

**Verification:** HTTP mock tests asserting Authorization injection, proactive refresh, reactive 401 refresh/retry once, refresh token replacement/preservation, missing-token diagnostic, and no-OAuth regression.

### 11. Adjust manager construction to pass server name and paths

**What:** OAuth token storage needs `MC_HOME` paths and server name. Current `McpManager::from_settings(&settings.mcp_servers)` lacks paths.

**Where:**
- `src/mcp/manager.rs`
- Call sites in `src/tools/runtime.rs`, `src/cli/mcp.rs`, and tests.

**Minimal shape:**

```rust
McpManager::from_settings(&settings.mcp_servers, Some(&paths))
McpClient::connect_named(server_name, config, Option<&McPaths>)
```

Keep an internal/test helper for configs without OAuth if needed.

**Why:** Token file paths are under `MC_HOME`, and token records are keyed by server name.

**Acceptance criteria:**
- Existing stdio and static HTTP tests pass with minimal call-site changes.
- OAuth HTTP connect requires paths and server name; if absent in tests, returns config/test error only for OAuth configs.
- Subagent/cloned tool runtimes continue sharing the same `Arc<McpManager>`; token refresh does not spawn duplicate managers.

**Guardrails:** Do not make `McPaths` global mutable state. Do not re-read settings inside HTTP transport.

**Verification:** Manager tests for mixed stdio/static HTTP/OAuth configs and path-required behavior.

### 12. Implement OAuth token exchange and refresh

**What:** POST token forms for authorization_code and refresh_token grants.

**Where:** `src/mcp/oauth.rs`.

**Authorization code form:**
- `grant_type=authorization_code`
- `code`
- `redirect_uri`
- `client_id`
- `code_verifier`
- `resource`
- optional `client_secret` if registered/stored and server requires it

**Refresh form:**
- `grant_type=refresh_token`
- `refresh_token`
- `client_id`
- `resource`
- optional `scope`
- optional `client_secret`

**Why:** Token exchange is reusable by login and HTTP runtime refresh.

**Acceptance criteria:**
- Non-2xx token responses return bounded errors without body echoing secrets.
- JSON decode errors do not print raw token response.
- `token_type` absent or bearer is accepted; non-bearer is rejected.
- Refresh failure marks token unusable for that request and reports `run magi-code mcp login <server>`.

**Guardrails:** Do not log form bodies. Do not expose `client_secret` or `refresh_token` through reqwest errors.

**Verification:** Mock token endpoint tests for code exchange, refresh, non-bearer rejection, 400 body redaction, refresh-token preservation, and missing access token.

### 13. Add OAuth-aware MCP HTTP error diagnostics

**What:** Convert OAuth-specific failures to actionable, bounded messages.

**Where:**
- `src/mcp/http.rs`
- `src/mcp/oauth.rs`
- `src/mcp/manager.rs::bounded_error`
- `src/cli/mcp.rs`

**Message examples:**
- `MCP OAuth login required for server 'remote_search'; run magi-code mcp login remote_search`
- `MCP OAuth token expired and no refresh token is available; run magi-code mcp login remote_search`
- `MCP OAuth refresh failed; run magi-code mcp login remote_search`
- `MCP HTTP 401 from https://mcp.example.com/mcp; server may require OAuth; configure mcp_servers.remote_search.oauth and run magi-code mcp login remote_search`

**Why:** OAuth failures are common setup states, not mystery transport errors.

**Acceptance criteria:**
- 401 bodies are still omitted/capped as Phase 2 requires.
- Diagnostics include server name and next command where available.
- Diagnostics never include token endpoint query, auth code, bearer token, refresh token, client secret, or full response bodies.

**Guardrails:** Do not include `WWW-Authenticate` raw values if they can carry parameters with secrets; parse only known metadata/resource hints.

**Verification:** Tests assert secret strings are absent from errors, CLI stdout/stderr, manager status, and tool results.

### 14. Add loopback OAuth test fixture

**What:** Add hermetic auth/resource/MCP fixture using `std::net::TcpListener` and threads.

**Where:** Prefer test helpers in `src/mcp/oauth.rs` and `src/mcp/http.rs`; no new dev dependencies.

**Fixture capabilities:**
- `/.well-known/oauth-protected-resource`
- endpoint-path protected-resource metadata fallback
- `WWW-Authenticate: resource_metadata=...` parsing
- `/.well-known/oauth-authorization-server`
- path/OIDC metadata fallback
- optional `/register`
- `/authorize` that redirects to provided `redirect_uri` with code/state
- `/token` for code and refresh grants
- `/mcp` MCP initialize/list/call requiring `Authorization: Bearer <current-token>`
- modes for expired token, 401 then refresh, bad state, no registration endpoint, malformed metadata, and token errors

**Why:** OAuth must be tested without live providers or external services.

**Acceptance criteria:** Tests run under `cargo test` without credentials, external network, browser, or new crates.

**Guardrails:** Fixture tokens are obvious fake strings; never resemble real credentials beyond test placeholders.

**Verification:** `cargo test mcp::oauth mcp::http`.

### 15. Update docs/examples after implementation

**What:** Document OAuth MCP config, login/logout, token storage location, and security rules.

**Where:**
- `README.md` if MCP settings are documented there
- `docs/features/` MCP feature doc if present or create/update one
- PRD-0068 revision history after completion

**Why:** CLI commands and settings are user-facing contracts.

**Acceptance criteria:**
- Docs show OAuth config with placeholders only.
- Docs state `settings.json` is non-secret and tokens live under `MC_HOME/mcp-tokens` with 0600 permissions.
- Docs state run `magi-code mcp login <server>` before using OAuth servers.
- Docs state static header auth still works when `oauth` is absent.
- Docs state unsupported grants: Client Credentials and Device Code.

**Guardrails:** Do not include real endpoints with credential-looking strings, bearer tokens, auth codes, refresh tokens, or client secrets.

**Verification:** `rg "mcp login|mcp logout|oauth|mcp-tokens|Bearer" README.md docs -n` with manual secret review.

## End-to-End Verification Plan

Run in this order:

1. Config/schema tests:
   - `cargo test settings mcp_oauth`
   - assert schema includes `McpOAuthConfig`, `client_id`, `scopes`, `authorization_server`.
2. OAuth pure logic tests:
   - `cargo test mcp::oauth pkce`
   - callback parsing, URL encoding, state mismatch redaction, token normalization, redacted Debug.
3. Token storage tests:
   - `cargo test mcp::oauth token_storage`
   - 0600 mode, atomic readback, corrupt file, URL mismatch, logout delete, concurrent lock.
4. Metadata/registration/token endpoint tests:
   - `cargo test mcp::oauth discovery registration token_refresh`
   - include discovery-order assertions for `WWW-Authenticate` `resource_metadata`, endpoint-path-before-root protected-resource metadata, authorization-server path/OIDC fallback, and issuer/resource mismatch rejection
5. HTTP integration tests:
   - `cargo test mcp::http oauth`
   - valid token injection, missing token, proactive refresh, 401 refresh/retry once, refresh failure, no-OAuth Phase 2 regression.
6. Manager/CLI tests:
   - `cargo test mcp::manager cli::mcp oauth`
   - `mcp login`, `mcp logout`, `mcp list` auth status, `mcp test` with OAuth.
7. Secret leakage tests:
   - focused assertions that fake `access_token`, `refresh_token`, `client_secret`, auth code, state, and bearer header values are absent from `Debug`, `McpError`, CLI stdout/stderr, manager status, tool results, and session JSONL fixtures.
8. Full required checks:
   - `cargo fmt --check`
   - `cargo check`
   - `cargo clippy -- -D warnings`
   - `cargo test`

## Security Review Checklist

- [ ] No token/client_secret/code/state/verifier in `settings.json`, docs examples, Debug, errors, logs, CLI output, manager status, tool results, provider payloads, or session JSONL.
- [ ] Token file writes use `atomic_write_with_permissions(..., Some(0o600))`.
- [ ] Token read-modify-write and refresh use `CrossProcessFileLock`.
- [ ] Callback listener binds `127.0.0.1`, never `0.0.0.0`.
- [ ] Redirect URI is localhost only and includes an ephemeral port.
- [ ] Callback parser validates state and path before accepting code.
- [ ] PKCE uses S256 only.
- [ ] OAuth is opt-in; normal agent runs never open browsers.
- [ ] 401 refresh retries once, not indefinitely.
- [ ] Static `Authorization` header is rejected when `oauth` is configured.
- [ ] URL diagnostics strip query, fragment, and userinfo.
- [ ] HTTP/token error bodies are capped and redacted.
- [ ] No new async runtime, no `rmcp`, no new crate dependency.

## Risks / Unknowns

- **Riskiest change:** OAuth token lifecycle inside blocking HTTP transport. Bad locking or retry behavior could leak tokens, race refreshes, or duplicate non-idempotent calls. Mitigation: isolate token provider, lock only token file operations, inject token before request, retry exactly once only on 401, and test concurrent refresh.
- **Discovery compatibility:** Real MCP OAuth providers may vary in metadata strictness. Mitigation: implement spec-required fields strictly but tolerate optional metadata absence where RFC 8414 allows it; keep diagnostics precise.
- **Dynamic registration variance:** Some servers may require client metadata beyond the minimal request. Mitigation: support advertised `registration_endpoint` minimally in Phase 3; expose bounded registration failure diagnostics; users can configure `client_id` if needed.
- **Browser opening portability:** Existing login flow only prints URL. Mitigation: browser opening is best-effort and non-fatal; printed URL/manual paste remains the stable path.
- **Callback port/firewall issues:** Ephemeral localhost callback can fail in remote terminal setups. Mitigation: manual paste fallback adapted from `src/login.rs`.
- **GET SSE token expiry:** Long-lived background GET streams may expire. Mitigation: if GET gets 401 or drops, mark stream unavailable; POST request path still refreshes tokens. Do not implement GET SSE reconnect loops in Phase 3.

## Implementation Readiness

NO until PRD-0068 is Active and ADR-0046 is Accepted, or the owner explicitly skips governance docs. After that, TARS-Code-Writing-Execution can implement this plan directly.
