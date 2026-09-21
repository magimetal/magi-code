# MCP Phase 2 Streamable HTTP Implementation Plan

## Objective

Add MCP Streamable HTTP client transport beside the existing Phase 1 stdio transport: blocking `reqwest::blocking`, single-endpoint remote server support, session/header handling, SSE parsing, static header auth, and CLI diagnostics. No async runtime, no `rmcp`, no new crates.

## Evidence

- Observed: ADR-0045 already records from-scratch MCP, blocking runtime, no async/Tokio, no `rmcp`, and explicitly says future Streamable HTTP uses `reqwest::blocking`.
- Observed: Phase 1 exists in `src/mcp/` with transport-agnostic protocol types in `jsonrpc.rs` and `protocol.rs`, stdio transport in `stdio.rs`, stdio-coupled client logic in `client.rs`, and transport-agnostic manager/tool schema seams in `manager.rs` and `tool_schema.rs`.
- Observed: `McpServerConfig` in `src/config/settings.rs` is tagged by `type` and currently has only `Stdio`; Phase 1 left `// Phase 2: Http(McpHttpServerConfig)`.
- Observed: CLI diagnostics in `src/cli/mcp.rs` match on `McpServerConfig::Stdio` and use `McpClient::connect(config)`.
- Observed: existing MCP result bounding and provider-tool routing are already centralized through the manager/client/tool-schema architecture from Phase 1.

## Scope

### In Phase 2

- Streamable HTTP MCP client transport using `reqwest::blocking`.
- Single endpoint URL per server.
- POST JSON-RPC requests/notifications/responses.
- GET SSE stream for server-pushed notifications.
- DELETE session termination.
- `Mcp-Session-Id` capture and reuse.
- `MCP-Protocol-Version` header after initialize.
- Static headers for auth/custom APIs, with env-var indirection and redacted debug/errors.
- HTTP config variant in `mcp_servers`.
- SSE parser for `data:`, `id:`, `retry:`, comments, empty priming events, and JSON-RPC messages.
- CLI diagnostics `magi-code mcp list` / `magi-code mcp test <server>` for HTTP servers.
- Hermetic tests with parser units and local `TcpListener` mock HTTP MCP server.

### Explicitly Deferred

- OAuth 2.1 / dynamic client registration.
- Legacy pre-2025-03-26 SSE transport.
- WebSocket transport.
- MCP resources, prompts, sampling, elicitation.
- `tools/list_changed` dynamic refresh.
- MCP server mode.
- `Last-Event-Id` resume beyond storing last id for diagnostics; active resume is stretch.

## Design Decisions

1. **Transport enum, not trait object.** Use a crate-private `McpConnection`/`McpTransport` enum with `Stdio` and `Http` variants and common methods (`initialize`, `send_request`, `send_notification`, `list_tools`, `call_tool_cancellable`, `shutdown`). This fits the finite transport set and blocking model better than dynamic trait objects, keeps match exhaustiveness for security-sensitive shutdown, and avoids forcing stdio and HTTP into identical low-level receive semantics.
2. **HTTP gets synchronous request/response plus an optional background GET SSE thread.** POST remains the primary request path. For `200 application/json`, decode the response directly. For `200 text/event-stream`, parse the streamed response until the matching JSON-RPC response id arrives. Separately, open a GET SSE stream after initialize for server-pushed notifications; Phase 2 ignores/records notifications like Phase 1 unless they are needed to fail pending HTTP streamed responses.
3. **Header secrets use both env indirection and redaction.** Sensitive header names (`Authorization`, `Proxy-Authorization`, and names containing `token`, `secret`, or `api-key`, case-insensitive) must use `{env:NAME}`. Non-sensitive headers may use literals. All `Debug`, diagnostics, errors, manager status, session/provider-visible paths, and CLI output redact header values regardless.
4. **URL validation: HTTPS except localhost loopback HTTP.** Accept `https://...` universally. Accept `http://localhost`, `http://127.0.0.1`, and `http://[::1]` for local development. Reject other `http://` URLs and all non-HTTP schemes.
5. **Refactor existing `McpClient`; do not add a parallel public client type.** Keep one manager-facing `McpClient` API so `McpManager`, route table, provider tool definitions, and dispatch remain transport-agnostic. Move stdio-specific reader/pending/process state into a private `StdioMcpConnection` and add private `HttpMcpConnection`.
6. **ADR supplement is not required before implementation.** ADR-0045 already covers the key architecture decisions: from-scratch, blocking, no async, no rmcp, future HTTP via `reqwest::blocking`. Update ADR-0045 notes only if implementation changes one of those decisions. A PRD update or new Phase 2 PRD is warranted because remote HTTP MCP is a user-facing feature and adds credential-bearing config.

## Settings Shape

```json
{
  "mcp_servers": {
    "remote_search": {
      "type": "http",
      "url": "https://mcp.example.com/mcp",
      "headers": {
        "Authorization": "{env:MCP_REMOTE_SEARCH_TOKEN}",
        "X-Team": "platform"
      },
      "enabled": true,
      "timeout": 30
    },
    "local_dev": {
      "type": "http",
      "url": "http://localhost:8787/mcp",
      "headers": {},
      "enabled": true,
      "timeout": 15
    }
  }
}
```

Rust shape:

```rust
#[serde(tag = "type", rename_all = "snake_case")]
pub enum McpServerConfig {
    Stdio(McpStdioServerConfig),
    Http(McpHttpServerConfig),
}

pub struct McpHttpServerConfig {
    pub url: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
}
```

Validation rules:

- `url` must parse as absolute `https://`, or `http://` only for localhost/loopback.
- `timeout` remains `1..=300`, default `30`.
- Header names must be non-empty visible ASCII without control chars or colon.
- Header values may be literal for non-sensitive header names or exactly `{env:VAR_NAME}`.
- Sensitive header names (`Authorization`, `Proxy-Authorization`, names containing `token`, `secret`, or `api-key`, case-insensitive) must use `{env:VAR_NAME}`.
- Env names must be `[A-Za-z_][A-Za-z0-9_]*`.
- Missing env vars fail that server during config/connect phase with a redacted diagnostic.
- URL username/password are rejected; diagnostics display only scheme + host + path, never query or fragment.
- Never print header values; `Debug` for `McpHttpServerConfig` prints only header names/count.

## Module Structure

```text
src/mcp/
├── mod.rs          # add http and transport facade exports crate-private only
├── client.rs       # refactor into transport-agnostic high-level MCP client
├── transport.rs    # optional enum/shared request/notification helpers, if client.rs gets too large
├── stdio.rs        # keep process/NDJSON details, maybe rename state to StdioMcpConnection internally
├── http.rs         # reqwest::blocking transport, session/header handling, POST/GET/DELETE
├── sse.rs          # small SSE parser units used by http.rs
├── jsonrpc.rs      # unchanged except helper decode/classify functions if useful
├── protocol.rs     # add header protocol version constant reuse if desired
├── manager.rs      # match HTTP status/type and call common McpClient API
└── tool_schema.rs  # unchanged unless tests reveal provider-schema issue
```

## Implementation Tasks

### 1. Resolve governance docs gate

**What:** Decide PRD/ADR handling before code work.

**Where:**
- Existing `docs/prd/0066-mcp-stdio-tools-client-support.md` or a new Phase 2 PRD under `docs/prd/`.
- Existing `docs/adr/0045-mcp-stdio-client-tools.md` only if decision changes.

**Why:** Remote MCP transport adds user-facing behavior and credential-bearing settings.

**Acceptance criteria:** PRD path is explicit: update/create Phase 2 PRD, or owner explicitly skips. ADR is marked covered by ADR-0045 unless implementation introduces new architecture/dependency decisions.

**Guardrails:** Do not create a new ADR just to restate `reqwest::blocking`; ADR-0045 already says that. Do not document literal bearer tokens.

**Verification:** Manual grep for `Streamable HTTP`, `McpHttpServerConfig`, and `ADR-0045` links in governance docs if updated.

### 2. Add HTTP settings config and validation

**What:** Add `McpServerConfig::Http(McpHttpServerConfig)` plus validation, schema, redacted debug, and helper methods.

**Where:**
- `src/config/settings.rs`: enum variant, struct, `Debug`, `enabled`, `validate_mcp_servers_settings`, helper validators.
- `config/example.settings.json` if MCP examples live there.
- `state/settings.schema.json` via schema generation path.

**Why:** HTTP servers must be configured without making `settings.json` a secret store.

**Acceptance criteria:**
- Valid HTTP config deserializes and serializes with `type: "http"`.
- Missing `headers`, `enabled`, and `timeout` use defaults.
- Invalid URL schemes, remote plain HTTP, bad header names, bad env reference syntax, and timeout out of range fail with actionable messages.
- `Debug` for HTTP config redacts all header values.

**Guardrails:** Do not store resolved env secret values in `Settings`; resolve them only during HTTP transport construction. Do not route provider auth vars into MCP automatically.

**Verification:** Focused config tests in `src/config/settings.rs`; schema test asserts HTTP variant fields exist.

### 3. Add header resolution and redaction helpers

**What:** Implement small helpers to convert configured headers into `reqwest::header::HeaderMap` with env resolution and redacted diagnostics.

**Where:**
- Prefer `src/mcp/http.rs` unless shared config helper is needed.
- Tests can live in `src/mcp/http.rs`.

**Key functions/types:**
- `resolve_http_headers(config: &McpHttpServerConfig) -> McpResult<HeaderMap>`.
- `parse_env_header_ref(value: &str) -> Option<&str>`.
- `redacted_header_names(headers: &BTreeMap<String, String>) -> Vec<String>`.

**Why:** Static auth must be usable without leaking bearer/API keys.

**Acceptance criteria:**
- `{env:MCP_TOKEN}` resolves to the environment value at connect time.
- Missing env var fails the server with a bounded redacted error naming only the env var name and header name.
- Sensitive header names (`Authorization`, `Proxy-Authorization`, names containing `token`, `secret`, or `api-key`, case-insensitive) reject literal values and require `{env:VAR}`.
- Non-sensitive literal headers are accepted, but debug/errors redact values.
- Header map always adds transport-required headers separately from user headers.

**Guardrails:** Never include header values in `McpError`, `Debug`, stderr diagnostics, session JSONL, or provider-visible output.

**Verification:** Unit tests with temp env lock for env resolution, missing env, redacted debug, and invalid header names.

### 4. Implement SSE parser

**What:** Add a tiny spec-compatible parser for event-stream frames used by HTTP responses and GET streams.

**Where:**
- `src/mcp/sse.rs`.

**Key types/functions:**
- `SseEvent { id: Option<String>, event: Option<String>, retry: Option<u64>, data: String }`.
- `SseParser::push_line(&mut self, line: &str) -> Option<SseEvent>`.
- `read_sse_event(reader: &mut impl BufRead, max_bytes: usize) -> McpResult<Option<SseEvent>>`.
- `jsonrpc_messages_from_event(event) -> McpResult<Vec<JsonRpcMessage>>` or one-message parser if Phase 2 supports one JSON object per event.

**Why:** Streamable HTTP can return JSON-RPC messages as SSE `data:` events and can send priming events with empty data/id/retry.

**Acceptance criteria:**
- Handles `data:` lines, multiple data lines joined with `\n`, comments beginning with `:`, blank-line dispatch, `id:`, `event:`, `retry:`.
- Empty data events are treated as priming/keepalive and ignored, not errors.
- Oversized event data is rejected with a bounded diagnostic.
- JSON parse errors identify SSE JSON parse failure without echoing full data.

**Guardrails:** No dependency additions. Do not allocate unbounded buffers. Do not expose raw event data in errors.

**Verification:** Unit tests for single/multi-line data, priming event, id/retry capture, comments, oversized data, malformed JSON.

### 5. Refactor `McpClient` around transport-specific internals

**What:** Preserve the manager-facing `McpClient` API while moving stdio-specific state out of the top-level client and adding HTTP variant support.

**Where:**
- `src/mcp/client.rs`.
- Optional `src/mcp/transport.rs` if cleaner.
- `src/mcp/stdio.rs` only for naming/API adjustments.

**Key shape:**

```rust
enum McpConnection {
    Stdio(StdioConnection),
    Http(HttpConnection),
}

impl McpConnection {
    fn send_request(&self, method: &str, params: Option<Value>, cancellation: Option<&AgentCancellation>) -> McpResult<Value>;
    fn send_notification(&self, method: &str, params: Option<Value>) -> McpResult<()>;
    fn shutdown(&mut self);
}
```

**Why:** The existing client has shared MCP operations but stdio-specific process/reader/pending fields. HTTP should not duplicate `initialize`, cursor pagination, result decoding, and tool-call logic.

**Acceptance criteria:**
- Existing stdio tests still pass with behavior unchanged.
- `McpClient::connect(config)` matches `Stdio` and `Http`.
- `initialize`, `send_initialized`, `list_tools`, and `call_tool_cancellable` are shared high-level methods.
- Stdio pending request correlation remains isolated inside `StdioConnection`.
- HTTP request/response logic is isolated inside `HttpConnection`.

**Guardrails:** Do not change provider/tool/manager public behavior while refactoring. Do not hold locks while waiting on network/process I/O.

**Verification:** Existing `cargo test mcp::client mcp::stdio mcp::manager` remains green before adding HTTP behavior.

### 6. Implement HTTP transport session lifecycle

**What:** Add blocking Streamable HTTP transport with POST, GET SSE, DELETE, session id, protocol header, and timeout handling.

**Where:**
- `src/mcp/http.rs`.
- `src/mcp/mod.rs` add module.

**Key types/functions:**
- `HttpConnection::connect(config: &McpHttpServerConfig) -> McpResult<Self>`.
- `post_jsonrpc(&self, msg: Value, expect_response: bool, cancellation) -> McpResult<Option<Value>>`.
- `start_notification_stream_after_initialize(&self)` or `open_sse_stream()`.
- `delete_session(&self)` called from `shutdown`/`Drop` if session id exists.
- Shared constants for `Mcp-Session-Id`, `MCP-Protocol-Version`, `Content-Type`, `Accept`.

**HTTP behavior:**
- Initial POST initialize sends `Content-Type: application/json` and `Accept: application/json, text/event-stream`.
- Capture `Mcp-Session-Id` from the first response that includes it; include on all subsequent POST/GET/DELETE requests.
- After initialize succeeds, include `MCP-Protocol-Version: 2025-03-26` on subsequent requests.
- Notifications accept `202` or `204` with no body.
- Request POST accepts:
  - `200` + `application/json`: decode JSON-RPC response.
  - `200` + `text/event-stream`: read SSE events until matching response id or timeout.
  - HTTP `4xx/5xx`: fail with status and bounded redacted body preview.
- GET opens SSE with `Accept: text/event-stream`; parses and ignores/logically records server notifications without changing route table in Phase 2.
- If GET SSE returns `404`, `405`, `501`, or another bounded non-success response, disable only the background notification stream, record bounded diagnostic status, and keep initialize/list/call usable. GET SSE support is optional; POST request/response is the required path.
- DELETE sends session termination best-effort on shutdown when a session id exists.

**Why:** This is the core Phase 2 transport.

**Acceptance criteria:**
- HTTP initialize/list/call works against a local mock server.
- Session id returned by initialize response is included in list/call/DELETE.
- Protocol version header appears after initialize, not before.
- Request notification handles `202`/`204` without waiting for body.
- SSE-streamed POST response resolves the matching JSON-RPC id.
- Connection/DNS/TLS/status errors become bounded `McpError` values.

**Guardrails:** Do not use async. Do not add crates. Do not expose request bodies, tool arguments, headers, or response bodies unbounded in errors. Do not retry non-idempotent `tools/call` automatically.

**Verification:** Unit/integration tests with local `TcpListener` mock server covering headers, session id, POST JSON response, POST SSE response, notification 202, DELETE, status errors, and timeout.

### 7. Add GET SSE notification stream handling

**What:** Start and own a background blocking GET SSE reader for server-pushed notifications after initialize when the server allows it.

**Where:**
- `src/mcp/http.rs`.

**Key behavior:**
- Spawn one OS thread per connected HTTP server for GET SSE.
- Use the same timeout/cancellation shutdown flag pattern as stdio reader threads.
- Parse events with `sse.rs` and classify JSON-RPC notifications/requests/responses.
- Ignore `notifications/tools/list_changed` in Phase 2 or record a stale-tools status flag if trivial.
- Store last event id internally for diagnostics/stretch resume; do not implement resume loops unless explicitly scoped.

**Why:** Streamable HTTP supports server-pushed notifications independently from POST responses.

**Acceptance criteria:**
- Background GET starts after initialize when supported and stops on shutdown.
- If GET returns `404`/`405`/`501` or otherwise fails before an event stream is established, the connection remains usable for POST initialize/list/call and the notification stream is marked unavailable with bounded status.
- Priming events do not fail the server.
- Stream drop records bounded status/debug information and does not panic.
- Shutdown joins the thread best-effort and then sends DELETE.

**Guardrails:** Do not let dropped GET SSE connection fail active tool calls unless the POST path itself fails. Do not refresh route table dynamically.

**Verification:** Mock server sends priming event and `notifications/tools/list_changed`; test client remains usable and shutdown is clean.

### 8. Update manager/status/CLI for HTTP

**What:** Make manager and diagnostics display HTTP servers without transport-specific assumptions.

**Where:**
- `src/mcp/manager.rs`.
- `src/cli/mcp.rs`.
- CLI tests where current match only handles stdio.

**Why:** Users need the same diagnostics for local and remote MCP servers.

**Acceptance criteria:**
- `McpManager::from_settings` connects both stdio and HTTP using `McpClient::connect`.
- `magi-code mcp list` prints `http` server type, status, and tool count.
- `magi-code mcp test <server>` for HTTP runs initialize, list tools, prints server info/tools, then sends DELETE on shutdown.
- Disabled HTTP servers show disabled, not failed.
- HTTP errors identify phase: config/header, connect, initialize, list_tools, stream, route.

**Guardrails:** CLI must not print URL query secrets, header values, JSON request/response bodies, or bearer tokens. Consider redacting URL userinfo/query in diagnostics if URL validation permits them; simplest path: reject URL userinfo and avoid query echoing in errors.

**Verification:** CLI tests with temp `MC_HOME` and local mock HTTP server.

### 9. Harden URL/body/error redaction

**What:** Ensure all HTTP errors are bounded before user/session/provider visibility.

**Where:**
- `src/mcp/http.rs`.
- `src/mcp/manager.rs::bounded_error` if caps need adjustment.

**Key behavior:**
- Response body previews capped to a small constant, e.g. `MAX_MCP_HTTP_ERROR_BODY_BYTES = 1024`.
- URL displayed as scheme + host + path only; reject/strip username/password and avoid query display.
- Reqwest errors are converted through a sanitizer that removes full URL if necessary.
- Header values always `[REDACTED]`.

**Why:** HTTP configs commonly carry bearer tokens and custom API keys.

**Acceptance criteria:**
- Response body previews are capped to a small constant, e.g. `MAX_MCP_HTTP_ERROR_BODY_BYTES = 1024`.
- URL username/password are rejected during config validation.
- Diagnostics display only scheme + host + path; never query or fragment.
- Reqwest errors are converted through a sanitizer that removes full URL if necessary.
- Header values always `[REDACTED]`.
- Tests assert configured literal/env secret values are absent from `Debug`, `McpError`, CLI stdout/stderr, manager status, and session/provider-visible output.
- HTTP `401/403/500` diagnostics are actionable but bounded.
- Session JSONL/tool results never include transport headers or raw HTTP bodies.

**Guardrails:** Do not trust `reqwest::Error` display if it contains URLs with query; sanitize before wrapping in `McpError`.

**Verification:** Unit tests assert secret strings do not appear in debug/error output.

### 10. Add mock HTTP MCP server test fixture

**What:** Build hermetic local HTTP fixture using only `std::net::TcpListener` and test threads.

**Where:**
- Prefer test module helper in `src/mcp/http.rs`.
- If shared, add `tests/fixtures/mcp/` helper only if no production API needs it.

**Behavior modes:**
- `normal_json`: initialize/list/call via JSON POST responses.
- `post_sse`: call response returned as `text/event-stream`.
- `notification_accepted`: `notifications/initialized` returns `202` or `204`.
- `session_required`: fails if `Mcp-Session-Id` missing after initialize.
- `status_error`: returns `401`/`500` with bounded body.
- `sse_priming`: GET SSE sends id/retry/empty data then notification.
- `get_unsupported`: GET SSE returns `405`; client records notification stream unavailable and still initializes/lists/calls successfully.
- `timeout/drop`: simulate stream drop or no response.

**Why:** HTTP transport must be tested without network credentials or third-party mock crates.

**Acceptance criteria:** Tests can inspect received requests and headers deterministically and run under `cargo test` without external services.

**Guardrails:** No new dev-dependencies. No real network except loopback. No secrets in fixtures.

**Verification:** `cargo test mcp::http mcp::sse`.

### 11. Update docs and examples after implementation

**What:** Document HTTP MCP config, diagnostics, secrets policy, and deferred OAuth.

**Where:**
- `README.md` if settings/tools are documented there.
- `docs/features/` MCP feature doc if present or create one if needed.
- PRD if governance decision in Task 1 requires it.

**Why:** Users need the exact config shape and security expectations.

**Acceptance criteria:**
- Docs show `{env:VAR}` header examples, not literal tokens.
- Docs state HTTPS required except localhost HTTP.
- Docs state OAuth is not supported yet.
- Docs state `magi-code mcp test <server>` sends initialize/list and then session DELETE.

**Guardrails:** Do not imply resources/prompts/OAuth/legacy SSE/WebSocket are supported.

**Verification:** Manual grep for `type": "http"`, `{env:`, `OAuth`, and `mcp test`.

## End-to-End Verification Plan

Run in this order:

1. Config/schema:
   - `cargo test settings mcp_servers`
   - assert generated schema contains `McpHttpServerConfig` / `url` / `headers`.
2. SSE/parser:
   - `cargo test mcp::sse`
3. HTTP transport:
   - `cargo test mcp::http`
   - include JSON POST, SSE POST, GET SSE priming/notification, session id, protocol header, DELETE, status errors, timeout.
4. Existing stdio regression:
   - `cargo test mcp::stdio mcp::client mcp::manager`
5. CLI diagnostics:
   - focused CLI tests for `mcp list` and `mcp test` with HTTP fixture.
6. Full required checks:
   - `cargo fmt --check`
   - `cargo check`
   - `cargo clippy -- -D warnings`
   - `cargo test`

## Risks / Unknowns

- **Riskiest change:** `McpClient` transport refactor. Mitigation: first move stdio internals behind an enum without behavior changes, prove existing stdio tests pass, then add HTTP variant.
- **SSE semantics:** servers may differ in whether they return direct JSON or SSE for request responses. Mitigation: support both `application/json` and `text/event-stream` on POST in Phase 2.
- **Background GET lifecycle:** blocking SSE threads can hang on shutdown. Mitigation: reqwest timeout, shutdown flag, drop response by ending client/session, best-effort join, DELETE session.
- **Header secrets:** literal headers are easy to leak accidentally. Mitigation: env refs in examples, secret-looking validation, redacted Debug, sanitized errors, tests asserting secrets absent.
- **HTTP body diagnostics:** error bodies can contain secrets or huge HTML. Mitigation: cap and sanitize body preview; never show request body/tool arguments.
- **Remote plain HTTP:** convenient but unsafe. Mitigation: HTTPS-only except localhost loopback.

## Stretch / Follow-up

- Active SSE resume with `Last-Event-Id` after connection drop.
- OAuth 2.1 / protected resource metadata in Phase 3.
- Dynamic `tools/list_changed` route refresh.
- Better JSON Schema normalization if real HTTP MCP servers expose provider-incompatible schemas.

## Implementation Readiness

NO until a Phase 2 PRD exists at a new `docs/prd/<next>-mcp-streamable-http-client-support.md` path and is Active, or the owner explicitly skips PRD creation. ADR-0045 covers the blocking/from-scratch/no-rmcp/no-new-MCP-dependency decision; no ADR supplement is required unless implementation departs from that decision.
