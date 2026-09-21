# PRD-0066: MCP Stdio Tools Client Support

- **Status:** Completed
- **Date:** 2026-06-21
- **Author:** Magi Metal
- **Related:** [Implementation plan](../plans/mcp-stdio-tools-phase-1.md), [PRD-0077](0077-mission-control-interactive-startup-and-queued-prompts.md), [ADR-0045](../adr/0045-mcp-stdio-client-tools.md)
- **Supersedes:** N/A

## Problem Statement

magi-code users cannot connect external tool servers through the Model Context Protocol (MCP). MCP is becoming the standard way for AI agents to access external capabilities such as databases, APIs, file systems, and custom domain-specific tools. Without MCP client support, magi-code users must rely solely on built-in tools or manually bridge external capabilities outside the agent runtime.

Phase 1 needs a narrow, useful MCP client slice: stdio transport, tools only, safe local process handling, provider-visible dynamic tool definitions, and credential-free diagnostics.

## User Stories

- As a magi-code user, I want to configure a local stdio MCP server so that external tools can appear beside built-in magi-code tools.
- As a developer using filesystem, database, API, or domain-specific MCP servers, I want the model to call those tools and receive text results during a normal agent session.
- As a user debugging MCP setup, I want CLI diagnostics that do not require provider credentials so that I can validate server startup and tool discovery before running an agent prompt.
- As a maintainer, I want one broken MCP server config to degrade independently so that a failed child process does not prevent the agent session from starting.
- As a security-conscious user, I want MCP child processes to receive only explicitly configured environment values plus minimal PATH so that API keys and local secrets are not leaked through environment inheritance.

## Scope

### In Scope

- Stdio transport: spawn configured MCP servers as child processes communicating over stdin/stdout with newline-delimited JSON-RPC.
- MCP tools primitive only: `initialize`, `notifications/initialized`, `tools/list`, and `tools/call`.
- `settings.json` configuration through top-level `mcp_servers` with stdio server entries containing `command`, `args`, `env`, `enabled`, and `timeout`.
- Tool namespacing as `mcp__<server>__<tool>` to prevent collisions with built-in tools and keep dispatch deterministic.
- Dynamic provider tool definitions: MCP-discovered tools are merged into provider payloads alongside built-in tools.
- CLI diagnostics:
  - `magi-code mcp list` shows configured servers, enabled/disabled or connected/failed status, and tool counts.
  - `magi-code mcp test <server>` connects to one configured server, runs handshake and `tools/list`, reports server info and tools, then shuts down.
- Best-effort startup: one server failure is reported but does not break the whole agent session.
- Security controls: filtered child-process environment, bounded and sanitized tool results, and no secrets in config, logs, errors, debug output, or session records.
- Process lifecycle handling: spawn, request id correlation, timeout handling, cancellation-aware calls, and process-group cleanup on shutdown.
- Text MCP tool results are provider-visible after bounding and sanitization. Non-text content blocks are stored or summarized opaquely rather than rendered as rich media.

### Out of Scope

- Streamable HTTP transport; deferred to a later phase.
- OAuth 2.1 authentication; deferred to a later phase.
- Legacy SSE or WebSocket transports.
- MCP resources and prompts primitives.
- MCP sampling and elicitation.
- `tools/list_changed` live tool-list refresh during a session.
- Image, audio, and resource content block rendering; non-text content remains opaque or redacted in Phase 1.
- MCP server mode exposing magi-code's built-in tools as an MCP server.
- A new local tool plugin system. MCP is a protocol/transport integration layer, not a separate plugin architecture.

## Acceptance Criteria

- [x] A user can add an enabled stdio server under `mcp_servers` in `settings.json` and have that server's tools appear alongside built-in tools in provider payloads.
- [x] The model can call an MCP tool through the `mcp__<server>__<tool>` name and receive bounded text results through the existing tool-result lifecycle.
- [x] A broken MCP server config is reported with a bounded diagnostic and does not prevent the agent session from starting.
- [x] `magi-code mcp list` reports configured servers, enabled/disabled or connected/failed status, and tool counts without requiring provider credentials.
- [x] `magi-code mcp test <server>` starts only the selected server, runs initialize and `tools/list`, prints useful diagnostics, exits non-zero on selected-server failure, and does not require provider credentials.
- [x] Child MCP server processes do not inherit the parent process environment; only explicitly configured environment values plus minimal PATH are passed.
- [x] `settings.json` remains non-secret; examples and docs do not imply storing API keys, OAuth tokens, or bearer credentials in MCP config.
- [x] MCP tool results are bounded and sanitized before provider visibility, session persistence, logs, hook payloads, or user-visible diagnostics.
- [x] Debug output, error messages, diagnostics, and session logs do not include secrets, full inherited environments, raw credential-like values, or unbounded server output.
- [x] Process cleanup terminates child process groups on shutdown, timeout, cancellation, and failed startup paths so long-running stdio servers do not leave zombies.
- [x] With no MCP servers configured, existing built-in tool definitions and provider request behavior remain unchanged.
- [x] Dynamic MCP tool definitions are deterministic and namespaced; built-in tool names cannot collide with MCP tool names.
- [x] Full implementation verification passes: `cargo fmt --check`, `cargo check`, `cargo clippy -- -D warnings`, and `cargo test`.

## Technical Surface

- **Settings/config (`src/config/`, `config/example.settings.json`, `state/settings.schema.json`):** Add `mcp_servers` stdio configuration, validation, schema generation, and no-secret examples.
- **MCP client subsystem (`src/mcp/` expected):** Implement blocking JSON-RPC protocol types, stdio NDJSON transport, initialize/list/call client behavior, request correlation, timeout handling, server status, and process cleanup.
- **Tool runtime and dispatch (`src/tools/`, `src/agent/runner.rs`):** Start enabled MCP servers per agent runtime, share server manager across cloned tool runtimes where appropriate, route `mcp__<server>__<tool>` calls, and keep MCP results inside existing tool lifecycle, hooks, persistence, and cancellation behavior.
- **Provider request construction (`src/providers/`):** Refactor static built-in tool definition flow enough to append deterministic runtime-discovered MCP tool definitions without changing no-MCP provider payloads.
- **CLI diagnostics (`src/cli/`):** Add `magi-code mcp list` and `magi-code mcp test <server>` as credential-free setup diagnostics with bounded output and non-secret errors.
- **Documentation (`README.md`, `docs/features/` as needed):** Document `mcp_servers`, stdio-only Phase 1 scope, namespacing, diagnostics commands, environment filtering, and deferred HTTP/OAuth/resources/prompts behavior.
- **Tests:** Cover config validation, schema shape, JSON-RPC fixtures, stdio transport framing, manager best-effort startup, dynamic provider tool payloads, dispatch/result sanitization, CLI diagnostics, timeout/cancellation, and process cleanup.
- **Related ADRs:** [ADR-0045: MCP Stdio Client Tools](../adr/0045-mcp-stdio-client-tools.md) records the architecture decision for stdio-only, tools-only, blocking from-scratch MCP client support.
- **Related plan:** [MCP Stdio Tools Phase 1 Implementation Plan](../plans/mcp-stdio-tools-phase-1.md).

## UX Notes

- MCP tools should appear to the model as normal tool definitions with explicit `mcp__<server>__<tool>` names. Users should not need to understand provider-specific function schema internals.
- Diagnostics should be plain, local, and actionable: server configured, skipped, connected, failed phase, and tool count.
- Failure copy must be bounded and specific enough to fix common setup errors such as missing command, spawn failure, timeout, malformed JSON-RPC, or no tools.
- Security messaging should be direct: MCP servers are external processes; magi-code does not pass full environment variables and users should not put secrets directly in `settings.json`.
- Phase 1 should make unsupported MCP capabilities explicit rather than silently implying resources, prompts, HTTP, OAuth, or server mode are available.

### Mission Control startup integration

The Phase 1 best-effort startup requirement remains the behavior for classic/print agent execution and standalone MCP diagnostics. [PRD-0077](0077-mission-control-interactive-startup-and-queued-prompts.md) defines a stricter Mission Control gate: all configured enabled MCP servers must connect, initialize, and discover tools before a startup-queued prompt can execute. A critical failure restores the terminal, exits nonzero, and does not run the queue. Strict cleanup coverage includes a first configured stdio server completing before a second server is canceled, with started processes stopped. This forward integration note does not change Phase 1's completed status, acceptance criteria, or best-effort interfaces.

## Open Questions

- Follow-up real-server compatibility may refine provider-specific JSON Schema normalization beyond Phase 1 defaults.
- Future MCP phases may revisit stricter per-tool schema rejection versus degraded individual-tool warnings after broader server testing.

## Revision History

- 2026-06-21: Draft created for MCP Phase 1 stdio, tools-only client support.
- 2026-06-21: Marked Completed after Phase 1 implementation and execution-review fixes passed automated verification.
- 2026-08-23: Added the forward Mission Control startup link and clarified that its strict MCP gate is separate from Phase 1 best-effort behavior; Phase 1 status and acceptance history were not changed.
