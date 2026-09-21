# ADR-0045: MCP Stdio Client Tools

- **Status:** Accepted
- **Date:** 2026-06-21
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0066](../prd/0066-mcp-stdio-tools-client-support.md); [PRD-0067](../prd/0067-mcp-streamable-http-client-support.md); [MCP Stdio Tools Phase 1 implementation plan](../plans/mcp-stdio-tools-phase-1.md); [MCP Phase 2 Streamable HTTP implementation plan](../plans/mcp-streamable-http-phase-2.md); [`AGENTS.md`](../../AGENTS.md); [`src/AGENTS.md`](../../src/AGENTS.md); [`src/tools/capability.rs`](../../src/tools/capability.rs); [`src/providers/`](../../src/providers/); [`src/tools/process.rs`](../../src/tools/process.rs)
- **Supersedes:** None

> **Historical lifecycle note:** Production curated output compression was later removed. Its mention below is historical; the decision to keep MCP calls in the shared tool lifecycle remains in effect.

## Context

magi-code is adding Model Context Protocol (MCP) client support. MCP is a JSON-RPC 2.0 protocol for connecting external tool servers to AI agents. The official Rust SDK (`rmcp` / `rust-sdk`) exists and is protocol-complete.

Phase 1 adds stdio MCP tools only: initialize a server, list tools, expose those tools to providers, and route `tools/call` through the existing tool lifecycle. Streamable HTTP and OAuth are deferred to later phases, but they remain part of the same architectural direction.

This crosses two load-bearing project boundaries:

1. Runtime architecture. magi-code is explicitly blocking/synchronous: `reqwest::blocking`, OS threads, and bounded channels. Root project guidance calls this out as an architectural constraint, and `src/AGENTS.md` says runtime stays blocking/synchronous unless an ADR changes the architecture.
2. Provider tool definitions. Built-in tools are currently static Rust capabilities with cached provider JSON. MCP tools are discovered at runtime per configured server and must be merged into provider payloads alongside built-ins.

The owner explicitly confirmed the direction for MCP: build it ourselves, including Streamable HTTP and auth, instead of adopting an async SDK.

## Decision Drivers

- Preserve magi-code's blocking/synchronous runtime model.
- Avoid adding Tokio, async runtime nesting, async cancellation semantics, and async dependency surface for one client subsystem.
- Keep MCP process lifecycle, pipe handling, timeout, cancellation, and provider-result shaping under magi-code control.
- Reuse existing infrastructure: `std::process`, process-group cleanup, bounded pipe readers, bounded channels, and `reqwest::blocking` for future HTTP.
- Keep protocol code crate-private, small, auditable, and shaped for the supported MCP feature set.
- Support runtime-discovered tool schemas without turning static built-in tool JSON caches into global dynamic state.

## Options Considered

### Option A: Use `rmcp` as a dependency

- Pros: Protocol-complete SDK; less MCP protocol code to write locally; free upstream updates when the SDK tracks spec changes.
- Cons: Rejected because Tokio/async is core to the SDK dependency stack, including `tokio`, `futures`, `async-trait`, `tokio-util`, and `pin-project-lite`. That violates magi-code's blocking-runtime constraint.

### Option B: Use `rmcp` behind a private Tokio bridge thread

- Pros: Keeps SDK protocol coverage while containing async work inside one dedicated OS thread and private runtime.
- Cons: Rejected for Phase 1 because it adds runtime nesting, bridge channels, extra shutdown semantics, and failure modes for a protocol that maps cleanly to blocking I/O.

### Option C: Use `rmcp` for serde types only and implement blocking transport locally

- Pros: Reduces local serde model work while avoiding the SDK transport path.
- Cons: Rejected because it creates a partial dependency on an async SDK and effectively forks the type-layer maintenance problem. magi-code would still need local compatibility code around SDK-owned types.

### Option D: Build a pure from-scratch blocking implementation

- Pros: No MCP crate dependency; no Tokio; direct fit with current process, pipe, timeout, cancellation, and provider-tool architecture; smallest runtime model change.
- Cons: Requires maintaining local JSON-RPC/MCP serde types and tracking MCP spec revisions manually.

## Decision

Chosen: **Option D: build a pure from-scratch blocking MCP client implementation.**

magi-code will implement MCP client support using local serde protocol types plus blocking transports:

- JSON-RPC 2.0 envelopes and MCP initialize/tools/call types are implemented in crate-private source.
- Phase 1 stdio transport uses `std::process::Command`, piped stdin/stdout/stderr, newline-delimited JSON, `BufRead`, OS threads, bounded channels, explicit frame caps, and existing process-tree cleanup.
- Future Streamable HTTP uses `reqwest::blocking`, not async HTTP.
- Future OAuth/auth work follows the same from-scratch approach and must not introduce an async runtime by default.
- No dependency on `rmcp`, `rust-sdk`, or any async MCP crate is added.

This ADR is also the explicit ADR-level review for the async-runtime question. The decision is **no Tokio and no async MCP dependency**.

Secondary structural decision: provider tool definitions become runtime-supplied. Built-in tool definitions remain available in their current deterministic order, but the agent request path must be able to append runtime-discovered MCP tool schemas. Global `OnceLock` caches must not contain MCP tools because MCP availability depends on loaded settings, server startup result, and session/runtime state.

## Consequences

- **Positive:** No async/Tokio dependency enters the runtime for MCP.
- **Positive:** No async runtime nesting, bridge thread protocol, or mixed blocking/async cancellation model.
- **Positive:** Process lifecycle, timeouts, cancellation, environment filtering, stderr capture, and cleanup stay under existing magi-code control.
- **Positive:** Existing blocking infrastructure covers the hard transport parts: process-group cleanup, bounded pipe readers, OS threads, bounded channels, and `reqwest::blocking`.
- **Positive:** Dependency tree stays smaller and protocol code stays crate-private and auditable.
- **Positive:** Dynamic MCP tools can be merged into provider payloads without making built-in tools mutable global state.
- **Negative:** magi-code must maintain serde protocol types for JSON-RPC envelopes, MCP initialize, tool listing, and tool calls.
- **Negative:** MCP spec revisions must be tracked manually; there are no free protocol upgrades from the SDK.
- **Negative:** More upfront implementation work than importing `rmcp`.
- **Neutral:** JSON-RPC 2.0 is frozen, and Phase 1 MCP tool primitives are small structs. Protocol churn risk is acceptable for stdio/tools scope.
- **Follow-on constraints:** Do not add Tokio, `rmcp`, `rust-sdk`, or an async MCP crate for MCP client support without a new ADR that supersedes or amends this one.
- **Follow-on constraints:** Keep MCP protocol and manager APIs crate-private unless tests prove an external public surface is needed.
- **Follow-on constraints:** Keep MCP tool results inside the existing tool lifecycle so hooks, sessions, cancellation, output compression, and provider continuations remain centralized.

## Implementation Impact

- **MCP subsystem (`src/mcp/`):** Add crate-private JSON-RPC types, MCP protocol types, stdio transport, client handshake/list/call logic, manager/status tracking, and tool-schema conversion.
- **Settings (`src/config/`):** Add non-secret `mcp_servers` configuration for enabled stdio servers, command/args/env, timeout, and validation. Server env must be filtered; do not inherit the full process environment.
- **Tool runtime (`src/tools/`):** Add MCP manager ownership to the per-agent tool runtime. Route namespaced tool calls like `mcp__<server>__<tool>` through the existing dispatch lifecycle.
- **Provider request path (`src/providers/`, `src/agent/`):** Replace provider-local static tool JSON lookup with request/runtime-supplied tool definitions: built-ins first, MCP tools appended deterministically.
- **Built-in tool capability model (`src/tools/capability.rs`):** Preserve static built-in identity and dispatch behavior, but separate it from provider-visible dynamic tool definition assembly.
- **CLI diagnostics (`src/cli/`):** Add MCP diagnostics commands such as `magi-code mcp list` and `magi-code mcp test <server>` without requiring provider auth or session creation.
- **Documentation:** User-facing docs must explain `mcp_servers`, stdio-only Phase 1 behavior, `mcp__server__tool` naming, filtered environment rules, and deferred HTTP/OAuth/resources/prompts support.
- **Migration/ops:** Existing settings files deserialize with no MCP servers configured. No session migration is required. Adding MCP servers is opt-in configuration.

## Verification

- **Automated:** Config/schema tests prove `mcp_servers` defaults to empty, accepts valid stdio config, rejects invalid names/commands/timeouts, and does not introduce secret fields.
- **Automated:** JSON-RPC/MCP protocol tests cover initialize, `notifications/initialized`, `tools/list`, `tools/call`, error responses, and string/number ids.
- **Automated:** Stdio transport tests cover NDJSON read/write, CRLF, empty lines, oversized frames, malformed JSON, process shutdown, and no shell invocation.
- **Automated:** Client/manager tests cover happy path, protocol error, tool-level error, timeout, cancellation, notification ignore, multi-request id correlation, one failed server plus one connected server, and deterministic route table output.
- **Automated:** Provider body tests prove no-MCP payloads preserve existing built-in tool output and MCP-enabled payloads append dynamic tool definitions for OpenAI Responses, OpenAI-compatible Chat Completions, and Anthropic.
- **Automated:** Dispatch/lifecycle tests prove `mcp__server__tool` calls produce bounded `ToolResult` content through the existing tool lifecycle and redact/truncate non-text or oversized MCP content.
- **Automated:** CLI tests cover `magi-code mcp list` and `magi-code mcp test <server>` with mock stdio servers and no provider credentials.
- **Manual:** Review `Cargo.toml` / `Cargo.lock` for absence of `rmcp`, `rust-sdk`, Tokio introduced for MCP, or any async MCP crate.

## Notes

Phase 1 is stdio-only and tools-only. Streamable HTTP and OAuth are deferred, but the decision remains from-scratch and blocking for those phases unless a later ADR changes it.

The static-to-dynamic provider tool definition change is part of this ADR, not an incidental refactor. MCP tools are discovered at runtime, so provider payload construction must accept runtime tool definitions while keeping built-ins deterministic and preserving current behavior when no MCP servers are configured.

The security-sensitive transport rule is environment filtering: MCP servers are external processes, but magi-code must not pass provider credentials, OAuth tokens, shell-expanded arguments, full inherited environment, raw request bodies, or unbounded stderr/stdout diagnostics into MCP process setup, logs, sessions, hooks, or provider-visible results.

## Status History

- 2026-06-21: Accepted
