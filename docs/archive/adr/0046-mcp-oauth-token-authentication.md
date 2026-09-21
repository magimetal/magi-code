# ADR-0046: MCP OAuth Token Authentication

- **Status:** Accepted
- **Date:** 2026-06-21
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0068](../prd/0068-mcp-oauth-http-client-support.md); [ADR-0045](0045-mcp-stdio-client-tools.md); [MCP Phase 3 OAuth 2.1 Authentication implementation plan](../plans/mcp-oauth-http-phase-3.md); [`src/login.rs`](../../src/login.rs); [`src/mcp/`](../../src/mcp/); [`src/config/settings.rs`](../../src/config/settings.rs); [`src/persistence.rs`](../../src/persistence.rs)
- **Supersedes:** None
- **Supplements:** [ADR-0045](0045-mcp-stdio-client-tools.md)

## Context

ADR-0045 accepted a from-scratch, blocking MCP client implementation: local protocol types, stdio first, Streamable HTTP next, future OAuth/auth without Tokio, `rmcp`, `rust-sdk`, or async MCP dependencies.

Phase 2 added Streamable HTTP MCP transport with static header authentication through configured headers such as `{env:VAR}`. That is enough for servers that accept pre-existing bearer/API tokens, but many production remote MCP servers require OAuth 2.1 Authorization Code with PKCE. Phase 3 adds OAuth so users can authenticate `magi-code` with remote MCP servers that require browser authorization, token exchange, refresh, and bearer-token injection.

This is a supplement to ADR-0045, not a replacement. The MCP runtime remains blocking/synchronous. OAuth authenticates the existing HTTP transport; it does not change stdio behavior.

The codebase already has relevant local patterns in `src/login.rs`: PKCE S256 challenge construction, CSRF state, loopback callback handling, token refresh, redacted `Debug`, and atomic credential persistence. The required low-level dependencies already exist: `base64`, `sha2`, `uuid`, `chrono`, and `reqwest` with blocking HTTP support.

## Decision Drivers

- Preserve ADR-0045's from-scratch MCP direction: no `rmcp`, no async runtime, no Tokio bridge, no async MCP/auth dependency.
- Support production remote MCP servers that require OAuth 2.1 Authorization Code + PKCE instead of static headers.
- Keep OAuth tokens out of `settings.json`, provider payloads, logs, errors, sessions, and CLI output.
- Reuse existing project primitives for PKCE, loopback callbacks, refresh-before-use, redaction, atomic writes, and cross-process file locking.
- Keep normal agent runs non-interactive: no browser launch or login prompt during tool execution.
- Maintain a small dependency tree; do not add a generic OAuth crate for a flow that maps directly to blocking HTTP requests.

## Options Considered

### Option A: Use the `oauth2` crate

- Pros: Mature OAuth client helpers; reduces local code for authorization URL, token exchange, and refresh forms.
- Cons: Rejected because it adds a heavier auth dependency surface and async/url integration patterns that do not fit the MCP blocking-runtime constraint. It also makes token storage, redaction, dynamic registration, and CLI diagnostics less directly owned by `magi-code`.

### Option B: Use `rmcp` auth support

- Pros: Keeps MCP authentication closer to an MCP SDK and could track upstream MCP auth behavior.
- Cons: Rejected for the same reason as ADR-0045 rejected `rmcp`: its Rust SDK path is async/Tokio-centered and would violate the no-async MCP dependency decision.

### Option C: Only support static header auth

- Pros: Minimal implementation; Phase 2 behavior remains enough for servers that expose long-lived API tokens or custom headers.
- Cons: Rejected because production MCP servers increasingly require OAuth 2.1, protected-resource metadata, dynamic registration, and refreshable bearer tokens. Static headers alone would make those servers unusable from `magi-code`.

### Option D: Implement OAuth 2.1 from scratch using existing dependencies and `reqwest::blocking`

- Pros: Fits ADR-0045; no new crate dependency; no async runtime; full control over token storage, redaction, refresh, retries, dynamic registration, and diagnostics; can reuse `src/login.rs` and `src/persistence.rs` patterns.
- Cons: Requires maintaining OAuth protocol code locally and tracking OAuth 2.1 / MCP auth profile changes manually.

## Decision

Chosen: **Option D: implement OAuth 2.1 from scratch using existing dependencies and `reqwest::blocking`.**

MCP OAuth support will be an optional authentication layer on `McpHttpServerConfig`, not a new MCP transport variant. OAuth authenticates the existing Streamable HTTP transport. Stdio servers do not use OAuth.

Key design decisions:

1. **Config shape:** add optional `oauth` under HTTP MCP server config. Do not add a new `McpServerConfig` transport variant.
2. **Mutual exclusivity:** reject static `Authorization` or `Proxy-Authorization` headers when `oauth` is configured. OAuth owns bearer injection for that server.
3. **Token key:** use the validated server config name as the token key, not a URL hash, so CLI commands address the same name users configured.
4. **Token storage:** store tokens at `$MC_HOME/mcp-tokens/<server>.json`, protected by `CrossProcessFileLock` and written with `atomic_write_with_permissions(..., Some(0o600))`.
5. **Interactive login boundary:** login is CLI-only through `magi-code mcp login <server>`. Normal agent runs, tool calls, manager startup, and background HTTP requests must never open browsers.
6. **PKCE:** require Authorization Code + PKCE S256. Plain PKCE is not accepted.
7. **Callback binding:** bind the callback server to `127.0.0.1` only, never `0.0.0.0`.
8. **Refresh strategy:** proactively refresh before expiry and reactively refresh once on HTTP 401, then retry the failed request exactly once.
9. **Dynamic registration:** support dynamic client registration when authorization-server metadata advertises `registration_endpoint`; otherwise require configured or stored `client_id`.
10. **Secret boundary:** tokens, client secrets, auth codes, PKCE verifiers, state values, and bearer headers must not appear in `settings.json`, `Debug`, logs, errors, CLI output, session JSONL, hooks, provider payloads, or documentation examples.

The OAuth implementation may copy or adapt small private helpers from `src/login.rs` when those helpers are provider-specific. It should stay local to the MCP subsystem unless a second non-MCP OAuth caller proves a shared abstraction is worth extracting.

## Consequences

- **Positive:** Remote MCP servers that require OAuth 2.1 become usable from `magi-code`.
- **Positive:** MCP remains inside the blocking/synchronous runtime model accepted by ADR-0045.
- **Positive:** No new async runtime, no `rmcp`, no `rust-sdk`, and no new OAuth crate dependency enter the dependency tree.
- **Positive:** Token handling, storage, refresh, retry, redaction, and CLI diagnostics stay under direct project control.
- **Positive:** Existing `src/login.rs` patterns reduce implementation uncertainty for PKCE, callback validation, refresh, and redaction.
- **Positive:** Token files are isolated from non-secret settings and written with owner-only permissions through existing atomic persistence primitives.
- **Negative:** `magi-code` must maintain OAuth flow code itself: protected-resource discovery, authorization-server discovery, PKCE, token exchange, refresh, dynamic registration, and error diagnostics.
- **Negative:** Future OAuth 2.1 or MCP auth profile changes must be tracked manually.
- **Negative:** More security-sensitive test coverage is required because token lifecycle code is local.
- **Neutral:** OAuth is HTTP-only. Stdio MCP servers remain unaffected.
- **Neutral:** Token lifecycle is isolated to the HTTP transport path and CLI auth commands.
- **Follow-on constraints:** Do not add Tokio, `rmcp`, `rust-sdk`, `oauth2`, `openidconnect`, or another async/heavy auth dependency for MCP OAuth without a new ADR that supersedes or amends this one.
- **Follow-on constraints:** Do not start interactive login from normal agent execution. Missing/expired auth must produce an actionable diagnostic telling the user to run `magi-code mcp login <server>`.

## Implementation Impact

- **MCP config (`src/config/settings.rs`):** Add optional `McpOAuthConfig` to `McpHttpServerConfig`; validate scopes, client id, authorization server URL, and static authorization-header conflict.
- **MCP OAuth module (`src/mcp/`):** Add protected-resource discovery, authorization-server metadata discovery, PKCE/state helpers, dynamic registration, token exchange, refresh, token storage, redacted `Debug`, and bounded diagnostics.
- **MCP HTTP transport (`src/mcp/http.rs`):** Inject bearer tokens for OAuth-configured HTTP servers, proactively refresh near expiry, reactively refresh on 401, and retry exactly once.
- **MCP manager/client wiring (`src/mcp/client.rs`, `src/mcp/manager.rs`):** Pass server name and `MC_HOME` paths to OAuth HTTP connections so token files can be addressed by config name.
- **CLI (`src/cli/mcp.rs`, `src/cli/mod.rs`):** Add `magi-code mcp login <server>` and `magi-code mcp logout <server>`; extend `mcp list` / `mcp test` diagnostics with OAuth auth status.
- **Persistence (`src/persistence.rs`):** Reuse `CrossProcessFileLock` and `atomic_write_with_permissions(..., Some(0o600))` for token read-modify-write and refresh persistence.
- **Documentation:** Document OAuth config, login/logout, `$MC_HOME/mcp-tokens`, static-header mutual exclusivity, unsupported grants, and the no-secret-in-settings rule when the feature ships.
- **Migration/ops:** Existing settings without `oauth` keep Phase 2 behavior. Existing static header auth remains valid unless `oauth` is configured on the same server with an authorization header.

## Verification

- **Automated:** Config/schema tests prove `oauth` is optional, valid OAuth config deserializes, invalid scopes/client IDs/auth server URLs are rejected, and `Authorization` headers are rejected when OAuth is configured.
- **Automated:** PKCE tests prove S256 challenge construction, URL-safe verifier shape, authorization URL construction, state validation, callback path validation, and secret redaction.
- **Automated:** Token storage tests prove `$MC_HOME/mcp-tokens/<server>.json` writes use mode `0600`, writes are atomic, locks are used for refresh, corrupt tokens fail safely, logout deletes only local token files, and URL/server mismatches require re-login.
- **Automated:** Metadata and dynamic-registration tests cover protected-resource discovery, authorization-server discovery, registration success/failure, unsupported PKCE methods, missing client id with no registration endpoint, bounded errors, and no raw body/secret leakage.
- **Automated:** Token exchange and refresh tests cover authorization-code exchange, refresh-token exchange, non-bearer rejection, refresh-token preservation/replacement, non-2xx redaction, and malformed token response redaction.
- **Automated:** HTTP integration tests prove bearer injection, missing-token diagnostics, proactive refresh, reactive 401 refresh/retry exactly once, second-401 failure, and no-OAuth Phase 2 regression.
- **Automated:** CLI tests cover login, logout, list auth states, test unauthenticated diagnostics, browser-open failure fallback, and no provider credentials/session creation requirement.
- **Automated:** Secret leakage tests assert fake access tokens, refresh tokens, client secrets, auth codes, PKCE verifiers, state values, and bearer header values are absent from `Debug`, errors, CLI stdout/stderr, manager status, tool results, hooks, provider payloads, and session JSONL.
- **Manual:** In an isolated `MC_HOME`, authenticate against a loopback/mock OAuth MCP server with `magi-code mcp login <server>`, verify the token file exists with private permissions, run `mcp test`, force expiry/401, and confirm refresh/retry behavior without printed secrets.

## Notes

This ADR intentionally does not add Client Credentials, Device Code, WebSocket, legacy SSE, resources, prompts, sampling, elicitation, server mode, token revocation, or automatic background login. Those are separate product and architecture decisions if needed later.

Keep all OAuth examples placeholder-only. Do not include real access tokens, refresh tokens, client secrets, authorization codes, bearer headers, full callback URLs with query strings, raw token responses, or credential-bearing `WWW-Authenticate` values in docs, fixtures, snapshots, logs, transcripts, or test output.

The revisit trigger is a material change to one of these constraints: async runtime policy, dependency policy, token storage location, interactive login boundary, PKCE requirement, or OAuth grant support.

## Status History

- 2026-06-21: Accepted
