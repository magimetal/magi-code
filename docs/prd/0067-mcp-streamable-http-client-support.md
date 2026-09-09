# PRD-0067: MCP Streamable HTTP Client Support

- **Status:** Completed
- **Date:** 2026-06-21
- **Author:** Magi Metal
- **Related:** [Implementation plan](../plans/mcp-streamable-http-phase-2.md), [PRD-0066](0066-mcp-stdio-tools-client-support.md), [PRD-0077](0077-mission-control-interactive-startup-and-queued-prompts.md), [ADR-0045](../adr/0045-mcp-stdio-client-tools.md)
- **Supersedes:** N/A

> **Historical lifecycle note:** Production curated output compression was later removed. The lifecycle reference below records the completed scope at the time; MCP tool routing remains centralized.

## Problem Statement

Phase 1 added stdio MCP server support, but many production MCP servers are remote HTTP endpoints. Developers using magi-code need to connect to remote MCP servers that expose tools over the Streamable HTTP transport: cloud-hosted tool providers, internal HTTP-based tool servers, and team-shared MCP endpoints.

Without Streamable HTTP support, magi-code can only use local stdio MCP servers. That limits real-world MCP adoption and blocks teams from centralizing MCP tool access behind production HTTP services.

Phase 2 needs a narrow remote MCP slice: Streamable HTTP transport, tools-only continuity with Phase 1, session-aware blocking HTTP, SSE response parsing, static header authentication through environment indirection, and safe diagnostics that never turn `settings.json`, logs, errors, CLI output, or session JSONL into secret stores.

## User Stories

- As a magi-code user, I want to configure a remote HTTP MCP server so that its tools appear beside built-in and stdio MCP tools during a normal agent session.
- As a developer using cloud-hosted or team-shared MCP servers, I want the model to call remote MCP tools and receive text results without running local stdio bridge processes.
- As a team platform owner, I want to distribute one HTTP MCP endpoint with static header configuration so that developers can connect through local environment variables instead of copying secrets into `settings.json`.
- As a user debugging remote MCP setup, I want `magi-code mcp list` and `magi-code mcp test <server>` to validate HTTP servers with bounded, redacted diagnostics and no provider credentials.
- As a security-conscious user, I want bearer tokens, API keys, URL credentials, response bodies, and header values kept out of Debug output, errors, CLI diagnostics, logs, session JSONL, and provider-visible content.
- As an existing Phase 1 user, I want stdio MCP behavior to remain unchanged when no HTTP servers are configured.

## Scope

### In Scope

- Streamable HTTP transport implemented with `reqwest::blocking`, preserving magi-code's blocking/synchronous runtime model.
- Single-endpoint HTTP server model using POST for JSON-RPC requests/notifications/responses, GET for server-pushed SSE notifications, and DELETE for session termination.
- Session management through the `Mcp-Session-Id` response/request header.
- `MCP-Protocol-Version` header on requests after successful initialize.
- SSE response parsing for `text/event-stream` JSON-RPC responses, including streamed POST responses.
- Background GET SSE stream for server-pushed notifications, with unsupported GET stream behavior degrading without breaking POST list/call paths.
- Static header authentication with environment variable indirection using `{env:VAR_NAME}` syntax for secrets.
- HTTP config variant in `mcp_servers`:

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
      }
    }
  }
  ```

- URL validation: HTTPS is required except for localhost loopback HTTP development endpoints.
- URL credentials (`user:pass@host`) rejected during config validation.
- Header redaction across Debug, logs, errors, CLI output, diagnostics, manager status, session JSONL, and provider-visible paths.
- Sensitive headers (`Authorization`, `Proxy-Authorization`, and names containing `token`, `secret`, or `api-key`, case-insensitive) must use `{env:VAR_NAME}`; literal values are rejected.
- Non-sensitive headers may use literal values, but all header values are redacted in output.
- Error response bodies are capped and sanitized; raw HTML or unbounded remote server bodies are not dumped into logs or diagnostics.
- CLI diagnostics updates so `magi-code mcp list` and `magi-code mcp test <server>` work with HTTP servers.
- Transport refactor so the manager-facing MCP client abstracts stdio and HTTP through a connection enum while preserving existing stdio behavior.
- HTTP server failures degrade independently: a broken HTTP server config is reported but does not prevent the agent session from starting.

### Out of Scope

- OAuth 2.1 authentication; deferred to Phase 3.
- Dynamic client registration.
- Legacy pre-2025-03-26 SSE transport.
- WebSocket transport.
- MCP resources, prompts, sampling, and elicitation.
- `tools/list_changed` dynamic route refresh during a session.
- MCP server mode exposing magi-code tools through MCP.
- Active `Last-Event-Id` SSE resume after stream loss; storing last event id for diagnostics is acceptable stretch behavior, but active resume is deferred.
- New tool primitives beyond `tools/list` and `tools/call`.
- Changes to Phase 1 stdio MCP behavior.

## Acceptance Criteria

- [x] A user can configure an enabled HTTP MCP server in `settings.json` and have that server's tools appear alongside built-in and stdio MCP tools in provider payloads.
- [x] The model can call an HTTP MCP tool through the existing namespaced MCP tool flow and receive bounded text results.
- [x] HTTP session lifecycle works: initialize captures session id, subsequent list/call requests include the session id and protocol version header, and shutdown sends best-effort DELETE when a session exists.
- [x] SSE-streamed POST responses are parsed correctly and resolved to the matching JSON-RPC request id.
- [x] Background GET SSE stream starts after initialize when supported, handles priming/server notification events, and shuts down without panics or blocking process exit.
- [x] Unsupported or failed GET SSE notification streams degrade without breaking initialize, list tools, or call tools over POST.
- [x] HTTPS URLs are accepted; non-localhost HTTP URLs and non-HTTP schemes are rejected.
- [x] Localhost loopback HTTP URLs are accepted for local development.
- [x] URL credentials are rejected during config validation.
- [x] Header secrets using `{env:VAR}` are resolved at runtime and never appear in Debug output, logs, errors, diagnostics, CLI output, session JSONL, or provider-visible content.
- [x] Sensitive header names require `{env:VAR}` indirection; literal sensitive header values are rejected.
- [x] Non-sensitive literal headers are accepted but still redacted in all output.
- [x] HTTP error response bodies are capped and sanitized before diagnostics or logs.
- [x] `magi-code mcp list` reports HTTP servers with type, enabled/disabled or connected/failed status, and tool counts without exposing URLs with query/fragment or header values.
- [x] `magi-code mcp test <server>` works for HTTP servers, runs initialize and `tools/list`, prints redacted diagnostics, exits non-zero for selected-server failure, and sends DELETE on shutdown when applicable.
- [x] A broken HTTP server config is reported with bounded diagnostics but does not prevent the agent session from starting.
- [x] Existing stdio MCP support remains backward-compatible with no behavior change when only stdio servers are configured.
- [x] Transport refactor keeps `McpClient` manager-facing behavior transport-agnostic and isolates stdio and HTTP connection internals.
- [x] Full implementation verification passes: `cargo fmt --check`, `cargo check`, `cargo clippy -- -D warnings`, and `cargo test`.

## Technical Surface

- **Settings/config (`src/config/`, `config/example.settings.json`, `state/settings.schema.json`):** Add `McpServerConfig::Http`, `McpHttpServerConfig`, URL/header/env validation, redacted Debug behavior, default fields, schema generation, and secret-free examples.
- **MCP client subsystem (`src/mcp/` expected):** Refactor `McpClient` around a private stdio/HTTP connection enum; add blocking HTTP transport, session/header handling, SSE parser, POST/GET/DELETE behavior, timeout handling, bounded errors, and best-effort shutdown.
- **MCP manager/status (`src/mcp/manager.rs`):** Start enabled stdio and HTTP servers through the same manager-facing client API, keep route table deterministic, report per-server failures without aborting the whole agent runtime, and ensure transport diagnostics are redacted.
- **Tool runtime and dispatch (`src/tools/`, `src/agent/runner.rs`):** Route HTTP MCP tool calls through the existing MCP namespacing and tool-result lifecycle so hooks, sessions, cancellation, output compression, and provider continuations remain centralized.
- **Provider request construction (`src/providers/`):** Preserve built-in-first deterministic tool definitions while appending runtime-discovered MCP tools from stdio and HTTP servers.
- **CLI diagnostics (`src/cli/mcp.rs`):** Update `magi-code mcp list` and `magi-code mcp test <server>` to cover HTTP servers without exposing header values, URL credentials, query strings, fragments, raw response bodies, or provider credentials.
- **Documentation (`README.md`, `docs/features/` as needed):** Document HTTP `mcp_servers` config, `{env:VAR}` header syntax, HTTPS-only except localhost, diagnostics commands, redaction guarantees, and deferred OAuth/resources/prompts behavior.
- **Tests:** Cover config validation, schema shape, header env resolution and redaction, SSE parser behavior, local loopback mock HTTP MCP server flows, session headers, POST JSON response, POST SSE response, GET SSE notification stream, DELETE shutdown, error body caps, CLI diagnostics, and stdio regression.
- **Related ADRs:** [ADR-0045: MCP Stdio Client Tools](../adr/0045-mcp-stdio-client-tools.md) records the blocking, from-scratch MCP client architecture and explicitly names future Streamable HTTP through `reqwest::blocking`.
- **Related PRDs:** [PRD-0066: MCP Stdio Tools Client Support](0066-mcp-stdio-tools-client-support.md) delivered Phase 1 stdio, tools-only MCP support.
- **Related plan:** [MCP Phase 2 Streamable HTTP Implementation Plan](../plans/mcp-streamable-http-phase-2.md).

## Security Requirements

- `settings.json` remains non-secret. Sensitive header values must be referenced with `{env:VAR_NAME}` and resolved only at runtime.
- Sensitive headers are `Authorization`, `Proxy-Authorization`, and any header name containing `token`, `secret`, or `api-key`, case-insensitive.
- Sensitive header names with literal configured values are rejected during validation or server setup.
- Header values are always redacted in Debug output, logs, errors, diagnostics, CLI output, manager status, session JSONL, and provider-visible content, even when the header is classified as non-sensitive.
- URL username/password credentials are rejected.
- Diagnostics display sanitized URLs only; query strings and fragments are not printed.
- Reqwest and HTTP status errors are converted through bounded sanitizers before becoming user-visible or session-visible MCP errors.
- HTTP response body previews are capped and sanitized; raw HTML, request bodies, tool arguments, bearer tokens, and unbounded server output are not dumped to logs or diagnostics.
- HTTPS is required for remote servers; plaintext HTTP is allowed only for localhost loopback development endpoints.
- Provider auth variables are never routed into MCP HTTP headers automatically.

## UX Notes

- HTTP MCP tools should appear to the model the same way stdio MCP tools do: namespaced, deterministic, and alongside built-in tools.
- Users should not need to understand transport differences once a server is configured; HTTP and stdio servers should share the same `mcp list`, `mcp test`, and tool-call lifecycle.
- Diagnostics should be plain and actionable: server configured, disabled, connected, failed phase, tool count, sanitized URL identity, and bounded error reason.
- Security copy should be direct: put secrets in environment variables, not `settings.json`; magi-code redacts header values everywhere.
- Unsupported capabilities should be explicit. Phase 2 does not imply OAuth, resources, prompts, sampling, elicitation, WebSocket, legacy SSE, server mode, or dynamic route refresh support.

### Mission Control startup integration

The Phase 2 best-effort HTTP-server failure behavior remains authoritative for classic/print agent execution and standalone MCP diagnostics. [PRD-0077](0077-mission-control-interactive-startup-and-queued-prompts.md) permits a stricter Mission Control gate: every configured enabled HTTP or stdio MCP server must connect, initialize, and discover tools before a startup-queued prompt can execute. A critical failure restores the terminal before bounded worker cleanup, exits nonzero, and does not run the queue. HTTP blocking POST/body operations, including `notifications/initialized`, cannot be interrupted once in flight and can keep the underlying critical worker until the configured request timeout (30 s default, 300 s maximum); pre-request cancellation and stdio/pending-response paths remain responsive. Classic/print and standalone diagnostics retain their best-effort behavior; this forward integration note does not revise Phase 2's completed transport or acceptance history.

## Open Questions

- Real-world server compatibility may require small JSON Schema normalization refinements after testing against cloud-hosted MCP providers.
- Active `Last-Event-Id` resume remains deferred unless implementation proves it is cheap and safe without changing Phase 2 risk.
- Exact diagnostics wording may be refined during implementation to preserve bounded errors while still identifying config, header, connect, initialize, stream, route, and shutdown phases.

## Revision History

- 2026-06-21: Marked Completed after Phase 2 implementation landed; acceptance criteria satisfied with 1833 tests passing.
- 2026-06-21: Active PRD created for MCP Phase 2 Streamable HTTP client support.
- 2026-08-23: Added the forward Mission Control startup link and clarified its interface-specific strict MCP gate without changing Phase 2 history.
