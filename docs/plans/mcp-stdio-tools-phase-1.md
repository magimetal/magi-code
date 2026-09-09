# MCP Stdio Tools Phase 1 Implementation Plan

> **Historical compression reference:** Production curated compression has been removed from the tool lifecycle. Its mention below is preserved as part of the original plan.

## Objective

Add Model Context Protocol (MCP) client support to magi-code as a Phase 1 stdio MVP: blocking/synchronous, tools-only, from-scratch JSON-RPC/MCP implementation, no `rmcp`, no Tokio, no async runtime.

## Evidence

- Observed: `docs/plans/` and `docs/adr/` exist; ADR rubric says ADR is required for new subsystem, config format change, runtime pipeline change, or external dependency decision (`docs/adr/README.md`).
- Observed: runtime is blocking/synchronous and source guidance forbids async runtime changes without ADR (`src/AGENTS.md`, root `AGENTS.md`).
- Observed: built-in tool definitions are static in `src/tools/capability.rs`: `MVP_TOOL_CAPABILITIES`, `ToolCapability::from_dispatch_name`, and `OnceLock<Value>` provider JSON builders.
- Observed: providers currently pull static tools via `mvp_tool_definitions_json_with_parallel_subagents` in `src/providers/openai/bodies.rs` and `src/providers/anthropic.rs`.
- Observed: tool dispatch currently routes names through `ToolCapability::from_dispatch_name` in `src/tools/dispatch.rs`; MCP needs qualified dynamic names (`mcp__<server>__<tool>`).
- Observed: `ToolRuntime::new_with_full_settings(options.cwd, config.paths.clone(), settings.clone())` is already used in `src/agent/runner.rs`, so loaded settings can seed MCP startup without re-reading settings per tool call.
- Observed: child process cleanup helper exists at `src/tools/process.rs::terminate_child_tree_and_wait`.

## Scope

### In Phase 1

- Stdio MCP transport only.
- MCP tools primitive only: `initialize`, `notifications/initialized`, `tools/list`, `tools/call`.
- From-scratch serde protocol types and blocking stdio transport.
- Best-effort startup: one server failure does not break the agent session.
- Dynamic provider tool schema merge: built-in tools + connected MCP tools.
- Tool namespace: `mcp__<server_name>__<tool_name>`.
- CLI diagnostics: `magi-code mcp list`, `magi-code mcp test <server>`.
- Filtered server environment: no full environment inheritance; pass configured env plus minimal `PATH` only.
- Bounded/sanitized MCP tool results.
- Cancellation-aware long-running `tools/call`.
- Process cleanup on shutdown.

### Explicitly Deferred

- Streamable HTTP transport.
- OAuth 2.1 auth.
- Legacy SSE / WebSocket transports.
- Resources, prompts, sampling, elicitation.
- `notifications/tools/list_changed` live refresh; Phase 1 records stale status or logs/ignores.
- Image/audio/resource content rendering; non-text content is redacted/summarized.
- MCP server mode exposing magi-code tools.

## Documentation Decisions

- PRD: warranted because MCP is a new user-facing feature surface with settings, CLI diagnostics, and model-visible tools. Create before implementation or explicitly skip by owner instruction.
- ADR: warranted because this adds a new subsystem, changes config format, changes tool/provider runtime architecture, and records the build-from-scratch/no-async/no-`rmcp` decision. Create `docs/adr/0045-mcp-stdio-client-tools.md` before implementation, index it in `docs/adr/README.md`, and cross-link the PRD if created.
- RFC: not required for Phase 1 because the architectural decision is already supplied by the user: build from scratch, stdio only, no async crate dependency. Use an RFC only if implementation uncovers unresolved alternatives that need approval.

## Settings Shape

Add top-level `mcp_servers` to `settings.json`.

```json
{
  "mcp_servers": {
    "filesystem": {
      "type": "stdio",
      "command": "node",
      "args": ["/path/to/server.js"],
      "env": {
        "MCP_ROOT": "/tmp/mcp-root"
      },
      "enabled": true,
      "timeout": 30
    }
  }
}
```

Rust shape:

```rust
pub type McpServersSettings = BTreeMap<String, McpServerConfig>;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum McpServerConfig {
    Stdio(McpStdioServerConfig),
    // Phase 2: Http(McpHttpServerConfig)
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct McpStdioServerConfig {
    pub command: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>
}
```

Validation rules:

- Server key must be non-empty and namespace-safe for `mcp__<server>__<tool>`: ASCII `[A-Za-z0-9_-]+`; normalize or reject names containing `__` to avoid ambiguous parsing.
- Server key plus MCP tool name must produce a provider-safe qualified name no longer than the strictest supported provider function-name limit. Phase 1 cap: 64 bytes for the full `mcp__{server}__{tool}` name; reject longer names during route registration before provider body construction.
- `command` must be non-empty after trim.
- `args` are passed exactly; no shell expansion.
- `env` values are non-secret by convention because `settings.json` is non-secret.
- Spawn environment must be empty except explicit config env plus minimal inherited `PATH` if present.
- `timeout` default: 30 seconds; reject `0`; cap at 300 seconds.

## Recommended Module Layout

Use a dedicated `src/mcp/` module, not `src/tools/mcp.rs`, because MCP owns protocol, transport, lifecycle, diagnostics, and future HTTP/OAuth seams.

```text
src/mcp/
├── mod.rs          # public crate-internal facade: manager/status/tool registry
├── config.rs       # validation helpers over settings structs if not kept in config/settings.rs
├── jsonrpc.rs      # JSON-RPC 2.0 ids, requests, notifications, responses, errors
├── protocol.rs     # MCP initialize/tools/list/tools/call serde types
├── stdio.rs        # Command spawn, NDJSON read/write, reader thread
├── client.rs       # initialize, list_tools, call_tool, request id correlation
├── manager.rs      # best-effort multi-server startup, route table, shutdown
├── tool_schema.rs  # MCP tool -> provider tool definition conversion
└── tests.rs        # unit tests with mock stdio server helpers
```

`src/lib.rs` should keep `mcp` crate-private unless tests prove public surface need.

## Implementation Tasks

### 1. Add governance docs gate

**What:** Before production code, create PRD/ADR or get explicit skip. ADR must record: from-scratch MCP, stdio Phase 1, blocking threads/channels, no `rmcp`, no async runtime, filtered env, tools-only scope.

**Where:**
- `docs/prd/` if PRD is created.
- `docs/adr/0045-mcp-stdio-client-tools.md`.
- `docs/adr/README.md` index.

**Why:** Future maintainers will ask why MCP was not built on the official async SDK and why tool definitions became dynamic.

**Acceptance criteria:** ADR accepted and indexed, or implementation ticket explicitly states docs skipped by owner.

**Guardrails:** Do not create RFC unless the decision reopens.

**Verification:** Manual doc review plus `rg "MCP|Model Context Protocol|0045" docs/adr docs/prd`.

### 2. Add settings structs and schema

**What:** Add `Settings.mcp_servers: BTreeMap<String, McpServerConfig>` and serde/schemars structs for stdio config.

**Where:**
- `src/config/settings.rs`: `Settings`, `SettingsWire`, `Default`, config structs, validation helpers.
- `src/config/mod.rs`: re-export settings types if local pattern requires it.
- `state/settings.schema.json`: regenerated by existing schema path.

**Why:** MCP servers are non-secret runtime configuration loaded before tool startup.

**Acceptance criteria:**
- Missing `mcp_servers` deserializes to empty.
- Valid stdio server config deserializes and appears in generated schema.
- Unknown top-level settings are still preserved.
- Invalid server names, blank command, `timeout=0`, and `timeout>300` fail with actionable diagnostics.

**Guardrails:**
- Do not add credential fields beyond explicit env map.
- Do not route provider API keys, OAuth tokens, or `MC_API_KEY` into server env.
- Do not mutate process env.

**Verification:**
- Config parsing tests in `src/config/settings.rs` or existing settings tests.
- Schema test asserting `mcp_servers` exists and stdio variant includes `command`, `args`, `env`, `enabled`, `timeout`.

### 3. Implement JSON-RPC and MCP protocol types

**What:** Add serde models for JSON-RPC messages and MCP initialize/tools messages.

**Where:**
- `src/mcp/jsonrpc.rs`
- `src/mcp/protocol.rs`

**Key types/functions:**
- `JsonRpcId::{Number(u64), String(String)}`.
- `JsonRpcRequest { jsonrpc, id, method, params }`.
- `JsonRpcNotification { jsonrpc, method, params }`.
- `JsonRpcResponse { jsonrpc, id, result }`.
- `JsonRpcErrorResponse { jsonrpc, id, error }`.
- `JsonRpcError { code, message, data }`.
- `InitializeParams`, `InitializeResult`, `ClientInfo`, `ServerInfo`, `ServerCapabilities`.
- `ListToolsParams`, `ListToolsResult`, `McpTool`, `ToolAnnotations`.
- `CallToolParams`, `CallToolResult`, `ContentBlock`.

**Why:** Keep protocol parsing separate from process transport and provider schema conversion.

**Acceptance criteria:**
- Serializes initialize exactly with `protocolVersion: "2025-03-26"`, `capabilities: {}`, `clientInfo.name: "magi-code"`, package version.
- Deserializes request/notification/response/error wire shapes.
- Request IDs generated by `AtomicU64`.

**Guardrails:**
- No external MCP crate.
- Do not model unsupported primitives beyond opaque serde fields needed to ignore them.

**Verification:** Unit tests with exact JSON fixtures for initialize, notifications/initialized, tools/list, tools/call, error response, and string/number IDs.

### 4. Implement stdio NDJSON transport

**What:** Spawn MCP server process with piped stdin/stdout/stderr, NDJSON writer, stdout reader thread, bounded stderr capture.

**Where:**
- `src/mcp/stdio.rs`
- reuse `src/tools/process.rs::terminate_child_tree_and_wait`.

**Key types/functions:**
- `StdioTransport::spawn(server_name, McpStdioServerConfig) -> Result<Self>`.
- `send_json(&self, Value) -> Result<()>`: serialize + `\n` + flush under writer mutex.
- `reader_loop`: `BufRead::read_until(b'\n')`, strip `\n`, strip `\r`, skip empty, deserialize.
- `shutdown(&mut self)`: terminate child tree and join threads best-effort.

**Why:** MCP stdio framing is NDJSON and must be blocking/cancellation-compatible.

**Acceptance criteria:**
- Child starts with `stdin`, `stdout`, `stderr` piped.
- On Unix, `Command` uses `std::os::unix::process::CommandExt::process_group(0)` before `spawn()` so `terminate_child_tree_and_wait` can kill descendants by process group.
- No shell invocation; command/args passed directly.
- Child env is `env_clear()`, explicit env, then inherited `PATH` only if available and not overridden.
- Empty lines skipped; CRLF tolerated.
- NDJSON frame size is capped by a named constant, e.g. `MAX_MCP_FRAME_BYTES = 1_048_576`; oversized frames fail that server with a bounded diagnostic instead of growing memory unbounded.
- Malformed JSON produces server failure status with bounded context.
- Shutdown kills child process tree.

**Guardrails:**
- Do not inherit full environment.
- Do not log env values, command output bodies beyond caps, or request payloads with arguments.
- Do not use Tokio/async.
- Do not use `read_until` without enforcing the max frame cap while accumulating bytes.

**Verification:** Unit tests for NDJSON line parsing/serialization; oversized frame rejection; integration-style test with a tiny mock stdio server process; Unix descendant-process cleanup test proving manager shutdown/cancellation prevents a grandchild from surviving and writing a late marker.

### 5. Implement MCP client request correlation

**What:** Add blocking client over stdio transport with id→oneshot map, initialize handshake, list tools, call tool.

**Where:**
- `src/mcp/client.rs`

**Key types/functions:**
- `McpClient::connect_stdio(name, config, cancellation) -> Result<Self>`.
- `initialize(&self) -> Result<InitializeResult>`.
- `send_initialized(&self) -> Result<()>`.
- `list_tools(&self) -> Result<Vec<McpTool>>` with cursor loop.
- `call_tool(&self, raw_name, arguments, cancellation) -> Result<CallToolResult>`.
- Internal `pending: Arc<Mutex<HashMap<JsonRpcId, Sender<Result<Value, JsonRpcError>>>>>`.

**Why:** Provider tool calls need synchronous `tools/call` behavior while reader thread handles responses and notifications.

**Acceptance criteria:**
- Connect performs initialize → initialized notification → tools/list.
- Per-request timeout uses server `timeout` default/cap.
- Cancellation breaks waiting call and triggers cleanup or returns clean cancellation error.
- JSON-RPC protocol errors become failed tool results with sanitized message.
- Tool-level `isError=true` becomes `ToolResult.success=false` but is not treated as transport failure.

**Guardrails:**
- Do not block forever on missing response.
- Do not hold locks while writing to child stdin or waiting on response channel.
- Do not expose raw `arguments` in diagnostics by default.

**Verification:** Mock server tests: happy path, protocol error, tool-level error, timeout/no response, notification ignored, multi-request id correlation.

### 6. Add MCP manager and route table

**What:** Startup all enabled servers best-effort and expose connected tools to the agent runtime.

**Where:**
- `src/mcp/manager.rs`
- `src/mcp/mod.rs`
- `src/tools/runtime.rs`
- `src/agent/runner.rs`

**Key types/functions:**
- `McpManager::start(settings.mcp_servers, cancellation) -> McpManager`.
- `McpServerStatus { name, state: Connected|Failed, detail }`.
- `McpToolRoute { qualified_name, server_name, raw_name, schema }`.
- `McpManager::tool_definitions() -> Vec<ProviderToolDefinition>`.
- `McpManager::call(qualified_name, arguments, cancellation) -> ToolResult`.
- `Drop for McpManager` shuts down clients.
- `ToolRuntime { mcp: Option<Arc<McpManager>> }`.

**Why:** MCP lifecycle belongs to the per-agent runtime and must degrade when one server fails.

**Acceptance criteria:**
- Enabled servers start independently.
- Disabled servers are skipped with status `disabled`, not failed.
- Failed server status includes phase: spawn, initialize, list_tools, protocol, timeout.
- Only connected servers contribute tool schemas.
- Route table maps `mcp__server__tool` to raw `tools/call`.
- `ToolRuntime::clone_for_cwd_with_subagent_depth` shares same manager `Arc` so subagents do not duplicate server processes unless intentionally rebuilt by their own run path.

**Guardrails:**
- Do not let MCP startup failure fail the whole session.
- Do not include stderr or JSON payloads unbounded in status.
- Do not start MCP for `--dump-prompt` unless dump mode explicitly uses loaded settings and needs schema preview; prefer separate CLI diagnostics for connection behavior.

**Verification:** Unit test manager starts two mock servers where one fails; connected server tools remain available and failed status is reported.

### 7. Refactor static tool capability into built-in + dynamic definitions

**Riskiest change. Safe incremental approach:** First introduce a provider-tool-definition abstraction while preserving existing built-in output byte-for-byte. Then add MCP dynamic append.

**What:** Split built-in tool identity/dispatch from provider-visible dynamic tool definitions.

**Where:**
- `src/tools/capability.rs`
- `src/tools/mod.rs`
- `src/providers/request.rs`
- `src/providers/openai/bodies.rs`
- `src/providers/anthropic.rs`
- tests under `src/providers/openai/tests.rs`, `src/providers/*`, `src/tools/*`.

**Key types/functions:**
- `ProviderToolDefinition { name: String, description: String, parameters: Value }` or `Value` wrapper if fewer changes.
- `builtin_tool_definitions_json(include_parallel_subagents: bool) -> Value` retains current behavior and tests.
- `ToolRuntime::provider_tool_definitions_json(include_parallel_subagents: bool) -> Value` returns built-ins plus `mcp.tool_definitions()`.
- `ProviderRequest` gains `tool_definitions: Option<Arc<[ProviderToolDefinition]>>` or `Option<Value>`.
- `ProviderRequest::with_tool_definitions(...)` called from `AgentSession::request_from_*` using `tools`.

**Why:** Providers currently cannot see runtime-discovered MCP schemas because they call global static functions.

**Acceptance criteria:**
- With no MCP configured, provider request JSON is unchanged from existing tests.
- With MCP configured, provider request `tools` contains built-ins in existing order followed by MCP tools sorted deterministically by qualified name.
- Parallel subagents depth gating still removes only the built-in `parallel_subagents`, not MCP tools.
- Provider-visible payload contains only function name, description, parameters; no status, display metadata, server stderr, hook internals, TUI state, or hidden reasoning.

**Guardrails:**
- Do not remove built-in aliases from dispatch.
- Do not rebuild connected MCP processes per request.
- Do not make global `OnceLock` cache include dynamic MCP tools.

**Verification:**
- Existing provider body tests pass with no MCP.
- New provider body test injects fake dynamic definitions and asserts OpenAI Responses, OpenAI chat-completions, and Anthropic shapes include MCP tools.
- Test deterministic ordering.

### 8. Convert MCP tool schemas to provider function definitions

**What:** Convert MCP `McpTool` to namespaced provider tool definitions.

**Where:**
- `src/mcp/tool_schema.rs`

**Rules:**
- Qualified name: `mcp__{server_name}__{tool_name}`.
- Server and tool names with characters outside provider-safe function names are sanitized or rejected at route creation. Prefer reject raw tool names containing `__` or non `[A-Za-z0-9_-]` for Phase 1 to avoid ambiguous dispatch.
- Reject qualified names over 64 bytes before they reach provider body construction.
- Description uses MCP `description`, falling back to `title`, then `"MCP tool from server <server>"`.
- `inputSchema` must be an object. If absent or non-object, use `{ "type":"object", "properties":{}, "additionalProperties": true }` and record warning status.
- Preserve JSON schema fields as much as providers tolerate. If a provider rejects unsupported schema keywords later, narrow in provider-specific builder tests.

**Why:** Models need valid tool schemas while dispatch keeps raw MCP tool names.

**Acceptance criteria:**
- Tool name collision with built-ins impossible due to `mcp__` prefix.
- Duplicate qualified names fail that server's registration with bounded diagnostic.
- Tool definitions are deterministic.

**Guardrails:**
- Do not expose `outputSchema`, annotations, or server instructions unless intentionally used later.
- Do not add provider-specific metadata keys to MCP schemas.

**Verification:** Unit tests for valid schema, missing description, invalid name, duplicate route, missing inputSchema fallback.

### 9. Route `mcp__server__tool` through tool dispatch

**What:** Extend dispatch to detect MCP qualified names before built-in `ToolCapability` lookup or after built-in miss.

**Where:**
- `src/tools/dispatch.rs`
- `src/tools/runtime.rs`
- `src/agent/tool_lifecycle.rs` only if result shaping needs explicit adjustments.

**Key behavior:**
- If `name.starts_with("mcp__")`, call `self.dispatch_mcp(name, arguments, &context.cancellation)`.
- `dispatch_mcp` uses manager route table and calls raw `tools/call` with original JSON arguments.
- Define hard caps in one place, e.g. `MAX_MCP_FRAME_BYTES = 1_048_576`, `MAX_MCP_TOOL_TEXT_BYTES = 65_536`, and `MAX_MCP_STRUCTURED_JSON_BYTES = 16_384`.
- All MCP `tools/call` response blocks pass through one sanitizer/result-shaper before `ToolResult.content` is built.
- Convert text content blocks to `ToolResult.content`; truncate oversized text at UTF-8 boundary with an explicit marker.
- For image/audio/resource/base64-like blocks: append bounded placeholder like `[mcp content block redacted: image image/png]` or `[mcp content block redacted: resource]`.
- Include `structuredContent` only as bounded JSON text when under cap; otherwise summarize as truncated. Prefer Phase 1 text-only content and store non-text opaquely/redacted.

**Why:** Tool lifecycle, hooks, persistence, compression, and provider-visible result continuation should remain centralized.

**Acceptance criteria:**
- MCP calls pass through existing tool lifecycle: start/finish events, hooks, session persistence, output compression, cancellation.
- Unknown MCP route returns failed `ToolResult` rather than panic.
- `isError=true` response returns `success=false` and bounded content.
- Large text/structured content is bounded before provider visibility with exact cap tests.
- Oversized NDJSON frames fail before deserialization and do not allocate unbounded memory.

**Guardrails:**
- Do not bypass `ToolDispatchContext` or cancellation.
- Do not persist raw base64/resource data.
- Do not create alternate MCP result paths; the sanitizer/result-shaper is the only path into `ToolResult.content`.
- Do not let MCP tools widen cwd/root access or shell behavior inside magi-code. External server is its own process, but magi-code must not pass extra env/secrets.

**Verification:** Integration test fake MCP server exposes echo tool; model-style dispatch `mcp__mock__echo` returns bounded result through `ToolRuntime::dispatch_with_context`; oversized text/structured results are truncated/redacted before provider result and session-visible `ToolResult.content`; oversized NDJSON frames fail server startup/call with bounded diagnostic.

### 10. Add CLI diagnostics commands

**What:** Add `magi-code mcp list` and `magi-code mcp test <server>`.

**Where:**
- `src/cli/mod.rs`: convert current flag-only parser to include optional subcommands, or add minimal `#[command(subcommand)] pub command: Option<CliCommand>` while preserving existing modes.
- New `src/cli/mcp.rs` or `src/mcp/diagnostics.rs`.

**CLI contract:**

```text
magi-code mcp list
magi-code mcp test <server>
```

Output:
- Human plain stdout for status list.
- Diagnostics/errors to stderr.
- Exit code `0` if command ran; `test <server>` exits non-zero if selected server cannot spawn/initialize/list tools.

**Why:** Users need to debug server config without burning provider calls.

**Acceptance criteria:**
- `mcp list` reads settings after `MC_HOME` resolution and prints configured servers with enabled/disabled/connected/failed and tool count.
- `mcp test <server>` starts only that server, runs initialize/list_tools, prints server info and tools, then shuts down.
- Existing modes reject invalid combinations with `mcp` subcommands where needed (`--print`, `--tui`, `--dump-prompt`, trailing prompt).

**Guardrails:**
- No provider auth required for MCP diagnostics.
- Do not create/attach sessions for diagnostics.
- Do not print env values or server request/response bodies.

**Verification:** CLI tests using temp `MC_HOME` and mock server script; help text/debug assert test updated.

### 11. Add mock MCP stdio server test fixture

**What:** Add hermetic mock server used by client/manager/CLI tests.

**Where:**
- Prefer Rust test helper that spawns current test binary with an env flag if existing patterns allow.
- Otherwise add tiny fixture script under `tests/fixtures/mcp/mock_stdio_server.py` or `.sh` and invoke with `python3`/shell only in tests.

**Behavior:**
- Reads NDJSON stdin.
- Responds to `initialize`, `tools/list`, and `tools/call`.
- Supports modes: normal, protocol_error, tool_error, hang, malformed_json, list_changed_notification.

**Why:** Verification must not depend on external MCP servers.

**Acceptance criteria:** Tests prove end-to-end initialize/list/call without network or third-party MCP packages.

**Guardrails:** Keep fixture secret-free and bounded; do not depend on npm/node packages.

**Verification:** `cargo test mcp` runs all MCP tests locally.

### 12. Update docs/user-facing references after implementation

**What:** Document settings shape, CLI diagnostics, namespacing, and Phase 1 limitations.

**Where:**
- Root `README.md` if it documents settings/tools.
- `docs/features/` new or existing feature doc.
- PRD/ADR links if created.

**Why:** New config keys and CLI commands are user-facing contracts.

**Acceptance criteria:** Docs include exact config example, env-filter warning, no-secrets guidance, and deferred features.

**Guardrails:** Do not document unsupported HTTP/OAuth/resources/prompts as available.

**Verification:** Manual grep for `mcp_servers`, `magi-code mcp list`, `mcp__`.

## End-to-End Verification Plan

Run in this order:

1. Focused config/schema tests:
   - `cargo test settings mcp`
   - Assert `state/settings.schema.json` includes `mcp_servers`.
2. Focused protocol/transport tests:
   - `cargo test mcp::jsonrpc mcp::protocol mcp::stdio mcp::client`
3. Tool/provider shape tests:
   - `cargo test tool_definitions mcp`
   - OpenAI Responses body includes MCP tools.
   - OpenAI chat-completions body includes MCP tools.
   - Anthropic body includes MCP tools.
4. Dispatch/lifecycle tests:
   - Fake server `mcp__mock__echo` dispatch returns expected text.
   - `isError=true`, protocol error, timeout, and cancellation are bounded failures.
5. CLI tests:
   - `magi-code mcp list` with no servers.
   - `magi-code mcp list` with one good and one bad server.
   - `magi-code mcp test mock` success/failure.
6. Full required checks:
   - `cargo fmt --check`
   - `cargo check`
   - `cargo clippy -- -D warnings`
   - `cargo test`
   - `cargo test --test foundation` if still present as integration test target.

## Risks / Unknowns

- Riskiest change: static `ToolCapability`/`OnceLock` provider definitions to runtime dynamic definitions. Mitigation: preserve built-in static functions and existing tests first; pass dynamic definitions through `ProviderRequest` as an additive optional field.
- Provider schema tolerance for arbitrary MCP JSON Schema may differ by provider. Mitigation: initially require object schemas, preserve simple fields, and add provider-body tests; defer complex schema normalization unless tests fail.
- Stdio child lifecycle can leak if reader/writer threads block. Mitigation: centralize shutdown in `Drop`, close stdin, terminate process tree, join threads best-effort, test cancellation/hang.
- Secret exfiltration via inherited env is the major security risk. Mitigation: `env_clear()`, configured env only, minimal `PATH`, no env dumps in Debug/errors/tests.
- Dynamic `tools/list_changed` ignored means tools can go stale during a session. Mitigation: record as Phase 2 and include diagnostic/status flag if notification received.

## Phase 2/3 Extension Seams

- `McpServerConfig` is tagged by `type`, so HTTP can add `Http { url, headers, enabled, timeout }` without changing stdio shape.
- `McpManager` owns server handles by transport-independent `McpClient`; add a transport trait only when HTTP is implemented, not in Phase 1 if it adds noise.
- OAuth belongs in future HTTP config/auth path, not stdio env inheritance.
- `notifications/tools/list_changed` can refresh manager route table later; Phase 1 should isolate route table update logic enough to replace all tools for one server atomically.

## Implementation Readiness

Ready after PRD/ADR decision is resolved. If documentation is explicitly skipped, TARS-Code-Writing-Execution can implement from this plan directly.
