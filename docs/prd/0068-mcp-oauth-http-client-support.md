# PRD-0068: MCP OAuth HTTP Client Support

- **Status:** Completed
- **Date:** 2026-06-21
- **Author:** Magi Metal
- **Related:** [Implementation plan](../plans/mcp-oauth-http-phase-3.md), [PRD-0066](0066-mcp-stdio-tools-client-support.md), [PRD-0067](0067-mcp-streamable-http-client-support.md), [PRD-0077](0077-mission-control-interactive-startup-and-queued-prompts.md), [ADR-0045](../adr/0045-mcp-stdio-client-tools.md), [ADR-0046](../adr/0046-mcp-oauth-token-authentication.md)
- **Supersedes:** N/A

## Problem Statement

Phase 2 added Streamable HTTP MCP server support with static header authentication, but many production MCP servers require OAuth 2.1 authentication. Cloud-hosted MCP providers, enterprise tool servers, and user-consent-gated endpoints often cannot be accessed with a static local header alone.

Without OAuth support, magi-code users cannot connect to these protected MCP servers unless they manually obtain, store, rotate, and inject bearer tokens. That workaround is fragile and insecure: it pushes token lifecycle handling into `settings.json`, shell history, ad hoc environment variables, logs, or copied command output instead of a purpose-built auth flow.

Phase 3 adds explicit OAuth authentication for remote HTTP MCP servers while preserving Phase 1 stdio support and Phase 2 static-header HTTP behavior.

## User Stories

- As a magi-code user, I want to run `magi-code mcp login <server>` for an OAuth-protected MCP server so that its tools can appear beside built-in, stdio MCP, and static-header HTTP MCP tools.
- As a developer using a cloud-hosted MCP provider, I want magi-code to perform Authorization Code + PKCE login so that I do not manually copy bearer tokens into local config.
- As an enterprise user, I want OAuth user-consent flows for internal MCP endpoints so that access follows existing identity-provider policy.
- As a user with expiring OAuth tokens, I want magi-code to refresh tokens automatically so that normal tool calls keep working after login.
- As a security-conscious user, I want tokens stored outside `settings.json` with restrictive file permissions, locking, and redaction from all output.
- As an existing Phase 1 or Phase 2 user, I want stdio MCP and static-header HTTP MCP behavior to remain unchanged unless I opt into OAuth for a server.

## Scope

### In Scope

- OAuth 2.1 Authorization Code + PKCE flow for HTTP MCP servers.
- Mandatory PKCE S256 code challenge method.
- OAuth protected-resource metadata discovery via `.well-known/oauth-protected-resource`.
- OAuth authorization-server metadata discovery via `.well-known/oauth-authorization-server`.
- Passive 401 discovery diagnostics for non-OAuth-configured HTTP servers when resource metadata is advertised.
- Optional dynamic client registration when the authorization server advertises a registration endpoint and no configured or stored client id exists.
- Token storage under `$MC_HOME/mcp-tokens/<server>.json`.
- Token file writes with `0600` permissions and atomic persistence.
- Cross-process token file locking for read/write/refresh paths.
- Proactive token refresh before expiry.
- Reactive refresh on HTTP 401 with exactly one retry of the failed MCP request.
- Bearer token injection into OAuth-configured HTTP MCP requests.
- CLI login command:
  - `magi-code mcp login <server>` validates the configured server, performs OAuth discovery, opens or prints the authorization URL, handles a localhost callback/manual fallback, exchanges the code, and stores tokens.
- CLI logout command:
  - `magi-code mcp logout <server>` deletes locally stored MCP OAuth tokens for that server without changing settings.
- CLI list auth status:
  - `magi-code mcp list` shows OAuth status such as authenticated, expired, refreshable, or login required.
- CLI test compatibility:
  - `magi-code mcp test <server>` works against OAuth-authenticated HTTP MCP servers and reports login-required diagnostics when needed.
- Optional HTTP server config field:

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

- Mutual exclusivity between OAuth bearer injection and static `Authorization` / `Proxy-Authorization` headers when `oauth` is configured.
- Bounded, actionable diagnostics for OAuth setup, token expiry, refresh failure, metadata discovery failure, and 401 responses.
- No token material in settings, provider payloads, tool results, Debug output, logs, errors, CLI output, or session JSONL.

### Out of Scope

- Client Credentials grant.
- Device Code grant.
- Legacy SSE transport.
- WebSocket transport.
- MCP resources, prompts, sampling, and elicitation.
- `tools/list_changed` dynamic tool refresh.
- MCP server mode.
- Automatic browser-based login during normal agent runs; login is an explicit CLI action only.
- GET SSE token expiry reconnection loops.
- Multi-tenant token management beyond one local user token record per configured MCP server.
- Changes to Phase 1 stdio MCP behavior.
- Changes to Phase 2 static-header HTTP behavior when `oauth` is absent.

## Acceptance Criteria

- [x] A user can run `magi-code mcp login <server>` to authenticate with an OAuth-protected HTTP MCP server.
- [x] Login uses Authorization Code + PKCE with S256 and validates the OAuth `state` parameter before accepting the callback.
- [x] The callback listener binds only to `127.0.0.1` and never `0.0.0.0`.
- [x] OAuth protected-resource and authorization-server metadata discovery works for configured OAuth MCP servers.
- [x] Optional dynamic client registration works when supported by server metadata and is skipped when `client_id` is configured or already stored.
- [x] After login, OAuth-authenticated MCP tools appear and work alongside built-in tools, stdio MCP tools, and static-header HTTP MCP tools.
- [x] Access tokens are injected as bearer tokens only for OAuth-configured HTTP MCP requests.
- [x] Tokens are stored under `$MC_HOME/mcp-tokens/<server>.json` with `0600` permissions and atomic writes.
- [x] Token read/write/refresh paths use a cross-process file lock.
- [x] Tokens refresh proactively before expiry when a refresh token is available.
- [x] On HTTP 401, magi-code refreshes reactively and retries the failed MCP request exactly once.
- [x] `magi-code mcp logout <server>` removes stored local tokens and leaves `settings.json` unchanged.
- [x] `magi-code mcp list` shows auth status for OAuth-configured servers.
- [x] `magi-code mcp test <server>` works with OAuth-authenticated servers and gives a login-required diagnostic when no usable token exists.
- [x] Static `Authorization` and `Proxy-Authorization` headers are rejected when `oauth` is configured.
- [x] A non-OAuth-configured HTTP MCP server returning 401 with protected-resource metadata produces a diagnostic suggesting `oauth` config and `magi-code mcp login <server>`.
- [x] Tokens, auth codes, PKCE verifier values, client secrets, and bearer header values never appear in Debug output, logs, errors, CLI output, provider payloads, tool results, session JSONL, or documentation examples.
- [x] Existing stdio and static-header HTTP MCP support remains backward-compatible.
- [x] Full implementation verification passes: `cargo fmt --check`, `cargo check`, `cargo clippy -- -D warnings`, and `cargo test`.

## Technical Surface

- **Settings/config (`src/config/`, `config/example.settings.json`, `state/settings.schema.json`):** Add optional OAuth config to HTTP MCP servers, validate `client_id`, scopes, authorization-server override, and static auth header mutual exclusivity. Keep token fields out of settings.
- **MCP OAuth subsystem (`src/mcp/oauth.rs` expected):** Implement discovery metadata types, PKCE helpers, authorization URL construction, callback parsing, optional dynamic registration, token exchange, refresh, stored-token normalization, redacted Debug behavior, and token file helpers.
- **MCP HTTP transport (`src/mcp/http.rs`):** Inject bearer tokens for OAuth-configured servers, refresh proactively, refresh/react once on 401, and keep OAuth absent behavior equivalent to Phase 2 static HTTP.
- **MCP client/manager (`src/mcp/client.rs`, `src/mcp/manager.rs`):** Pass server name and `MC_HOME` paths into OAuth-capable HTTP connection setup while preserving stdio/static HTTP route behavior.
- **CLI diagnostics (`src/cli/mcp.rs`, `src/cli/mod.rs`):** Add `mcp login`, `mcp logout`, OAuth-aware `mcp list` statuses, and OAuth-aware `mcp test` diagnostics without requiring provider auth or sessions.
- **Persistence/security primitives (`src/persistence.rs`):** Use `atomic_write_with_permissions(..., Some(0o600))` and `CrossProcessFileLock` for MCP token files.
- **Documentation (`README.md`, `docs/features/` as needed):** Document OAuth config, login/logout/list/test behavior, token storage location, explicit login model, and unsupported grants.
- **Tests:** Cover config validation, schema output, PKCE, callback validation, discovery order, registration, token exchange/refresh, token storage permissions/locking, Authorization injection, 401 retry-once behavior, CLI login/logout/list/test states, no-OAuth regressions, and secret redaction.
- **Related ADRs:** [ADR-0045: MCP Stdio Client Tools](../adr/0045-mcp-stdio-client-tools.md) records the from-scratch blocking MCP client architecture. [ADR-0046: MCP OAuth Token Authentication](../adr/0046-mcp-oauth-token-authentication.md) is the Phase 3 OAuth/token-storage supplement.
- **Related PRDs:** [PRD-0066: MCP Stdio Tools Client Support](0066-mcp-stdio-tools-client-support.md) delivered Phase 1. [PRD-0067: MCP Streamable HTTP Client Support](0067-mcp-streamable-http-client-support.md) delivered Phase 2.
- **Related plan:** [MCP Phase 3 OAuth 2.1 Authentication Implementation Plan](../plans/mcp-oauth-http-phase-3.md).

## Security Requirements

- `settings.json` remains non-secret. It must not contain access tokens, refresh tokens, client secrets, authorization codes, PKCE verifiers, or bearer values.
- Token files live under `$MC_HOME/mcp-tokens/<server>.json`, not `settings.json` or provider auth records.
- Token files are written atomically with `0600` permissions on Unix.
- Token read/write/refresh operations use `CrossProcessFileLock`.
- PKCE S256 is mandatory; weaker challenge methods are not accepted.
- The OAuth callback server binds `127.0.0.1` only.
- The callback parser validates path and `state` before accepting an authorization code.
- Browser opening is best-effort and non-fatal; printed URL/manual fallback remains supported.
- Normal agent runs never open a browser or start interactive OAuth login.
- HTTP 401 refresh retries exactly once and cannot loop indefinitely.
- Static `Authorization` and `Proxy-Authorization` headers are rejected when OAuth is configured.
- OAuth/token endpoint errors are bounded and redacted before becoming visible to CLI, logs, sessions, manager status, or provider-visible tool output.
- URL diagnostics strip credentials, query strings, and fragments.
- Provider auth variables are never routed into MCP OAuth automatically.

## UX Notes

- OAuth setup should be explicit: configure `oauth`, run `magi-code mcp login <server>`, then use the server normally.
- `mcp login` should print a clear authorization URL and attempt browser opening as convenience, not as a dependency.
- Successful login output should be short and non-secret, for example: `MCP server '<server>' authenticated`.
- Login-required diagnostics should include the exact next command: `magi-code mcp login <server>`.
- `mcp list` should keep auth status human-readable without exposing token paths or token values.
- `mcp logout` is local credential deletion only; remote token revocation is deferred unless a later scope adds it.
- Unsupported OAuth grants should be named directly so users do not infer Client Credentials or Device Code support from OAuth 2.1 support.

### Mission Control startup integration

OAuth login remains explicit and normal runs never start a browser login. Once an enabled OAuth HTTP server is configured and authenticated, [PRD-0077](../prd/0077-mission-control-interactive-startup-and-queued-prompts.md) permits Mission Control to require that server, along with every other configured enabled MCP server, to connect, initialize, and discover tools before a startup-queued prompt can execute. A critical failure restores the terminal before bounded worker cleanup, exits nonzero, and does not run the queue. OAuth HTTP uses the same blocking POST/body limitation as other HTTP MCP servers, including `notifications/initialized`: an in-flight request can keep the underlying critical worker until the configured request timeout (30 s default, 300 s maximum), while pre-request cancellation and stdio/pending-response paths remain responsive. Classic/print execution and standalone MCP diagnostics retain their best-effort per-server behavior; this note does not revise Phase 3's completed OAuth history.

## Open Questions

- Real-world OAuth MCP providers may vary in protected-resource metadata and authorization-server metadata strictness; implementation should start strict on security fields and tolerant on optional RFC fields where safe.
- Dynamic registration may require provider-specific client metadata beyond the minimal request; Phase 3 should provide bounded failure diagnostics and allow configured `client_id` fallback.
- Remote terminal workflows may have callback/firewall limits; manual paste fallback should cover the first version without adding Device Code grant.
- Long-lived GET SSE streams may see token expiry; Phase 3 defers reconnection loops and keeps POST request refresh reliable.

## Revision History

- 2026-06-21: Completed Phase 3 after OAuth 2.1 login/logout/list/test CLI, metadata discovery, dynamic registration, locked token storage/refresh, redaction, HTTP 401 retry, documentation, and full verification passed.
- 2026-06-21: Phase 3 Batch 3 completed OAuth diagnostics, loopback OAuth/MCP fixture coverage, and user-facing documentation updates.
- 2026-06-21: Active PRD created for MCP Phase 3 OAuth 2.1 authentication for remote HTTP MCP servers.
- 2026-08-23: Added the forward Mission Control startup link and clarified the interface-specific strict MCP gate without changing Phase 3 history.
