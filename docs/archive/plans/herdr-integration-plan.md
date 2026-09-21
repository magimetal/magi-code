# Herdr Integration Implementation Plan

## Objective

Implement opt-in magi-code state reporting to a running Herdr pane over Herdr's Unix socket API. Integration is disabled by default, best-effort only, and must never affect provider requests, session replay, CLI/TUI output semantics, or agent execution success.

## Evidence Snapshot

- **Observed:** Herdr docs at `repos/herdr/website/src/content/docs/socket-api.mdx` define newline-delimited JSON over Unix domain sockets and `pane.report_agent` for agent state reporting.
- **Observed:** Herdr schema at `repos/herdr/src/api/schema/panes.rs::PaneReportAgentParams` accepts `pane_id`, `source`, `agent`, `state`, optional `message`, `custom_status`, `seq`, `agent_session_id`, and `agent_session_path`.
- **Observed:** magi-code settings live in `src/config/settings.rs::Settings`, with nested defaultable settings structs and preservation tests in `src/config/mod.rs`.
- **Observed:** agent lifecycle events already flow through `src/output.rs::OutputEvent` and `AgentOutputSink` implementations in `src/cli/mod.rs` and `src/tui/events/mod.rs`.
- **Observed:** Herdr runtime marker is `HERDR_ENV=1` per `repos/herdr/SKILL.md`.
- **Observed:** `src/agent/mod.rs::AgentRunRequest` carries runtime context for each prompt turn, including `invocation_mode`, `agent_id`, `session`, `cwd`, and output sink.
- **Observed:** shared agent run construction occurs in `src/agent/runner.rs::ProviderRunOptions` and `AgentRunRequest` assembly near the provider run call.

## Key Design Decisions

- Add new internal module `src/herdr.rs` for config resolution, state mapping, and one-shot socket writes. No Herdr crate dependency, subprocess, async runtime, or public API.
- Config is opt-in through `settings.herdr.enabled = true`; runtime env must also identify active Herdr context through `HERDR_ENV=1` and `HERDR_PANE_ID`. `HERDR_SOCKET_PATH` overrides socket path. Missing env disables reporting silently.
- Report only local lifecycle state to Herdr. Do not inject Herdr data into provider messages, sessions, prompts, tool results, or visible transcript output.
- Failure policy is best-effort: connection, serialization, invalid env, and write failures are swallowed or debug-only by existing diagnostics conventions; never fail an agent turn.
- macOS/Unix only for v1 via `std::os::unix::net::UnixStream`; non-Unix builds compile with inert no-op implementation if required by CI.

## State Mapping

| magi-code moment | Herdr `state` | `custom_status` | `message` |
| --- | --- | --- | --- |
| session/turn starts after prompt accepted | `working` | `thinking` | `magi-code: thinking` |
| tool call starts (`OutputEvent::ToolStarted`) | `working` | `tool` | `magi-code: running <tool>` |
| assistant completes normally (`OutputEvent::AssistantComplete` or final successful return) | `done` | `done` | `magi-code: done` |
| cancellation or recoverable turn error | `error` | `stopped` | `magi-code: stopped` or sanitized error category |
| fatal turn error before completion | `error` | `error` | `magi-code: error` |

Use `source: "custom:magi-code"` and `agent: "magi-code"`. Include monotonic `seq` per process/integration instance when easy with `AtomicU64`; otherwise omit until needed. Do not send model, provider, prompt, tool args, cwd, secrets, or full error text.

## Implementation Tasks

### 1. Add Herdr settings schema

- **What:** Add `HerdrSettings` to `src/config/settings.rs` and embed `pub herdr: HerdrSettings` in `Settings` with `#[serde(default, skip_serializing_if = "HerdrSettings::is_default")]`.
- **Where:** `src/config/settings.rs`, `src/config/mod.rs`, `config/example.settings.json`, `docs/features/configuration.md`, `README.md`.
- **Why:** Provides explicit opt-in and keeps disabled-by-default behavior auditable.
- **Acceptance criteria:**
  - Missing `herdr` deserializes to disabled default.
  - `{"herdr":{"enabled":true}}` deserializes and serializes predictably.
  - Unknown fields under `herdr` are preserved through settings updates via a flattened `extra` map, matching nearby settings patterns.
  - `HerdrSettings::default().is_default()` is true.
- **Guardrails:**
  - Do not add CLI flags for v1.
  - Do not store socket path or pane id in settings for v1; use env only.
  - Do not add secrets or credential-shaped example values.
- **Verification:**
  - Add config tests in `src/config/mod.rs` or `src/config/settings.rs`.
  - Run `cargo test config`.

Suggested schema:

```json
{
  "herdr": {
    "enabled": true
  }
}
```

### 2. Implement internal Herdr client module

- **What:** Create `src/herdr.rs` with small types/functions:
  - `HerdrReporter::from_env(settings: &HerdrSettings) -> Option<HerdrReporter>`
  - `HerdrReporter::report(&self, state: HerdrAgentState, custom_status: &str, message: &str)`
  - request serialization for `pane.report_agent`
  - Unix socket one-line write/read response best-effort helper
- **Where:** `src/herdr.rs`, `src/lib.rs` or `src/main module declarations` as crate-private module.
- **Why:** Isolates Herdr protocol and prevents provider/session pollution.
- **Acceptance criteria:**
  - Disabled settings return `None`.
  - Missing `HERDR_ENV=1` or wrong value returns `None`.
  - Missing/blank `HERDR_PANE_ID` returns `None`.
  - `HERDR_SOCKET_PATH` supplies socket path; otherwise default to `~/.config/herdr/herdr.sock` only if existing path helper can resolve home safely.
  - JSON matches Herdr API: `{"id":"...","method":"pane.report_agent","params":{...}}\n`.
  - Socket errors do not propagate to agent execution.
- **Guardrails:**
  - No new dependency unless existing dependencies cannot serialize needed payloads; prefer existing `serde_json`.
  - No Herdr subprocess invocation.
  - No long-lived thread, async runtime, retry loop, or blocking response read.
  - Use `set_write_timeout(Some(Duration::from_millis(100)))` where supported.
  - Use `PathBuf`/`OsString` where path/env UTF-8 assumptions matter; only serialize socket path for local connect, not provider output.
- **Verification:**
  - Unit test request JSON shape.
  - Unit test env/config gating with isolated environment handling or injectable env map to avoid unsafe late env mutation.
  - Unit test invalid/missing values produce no reporter.
  - Run `cargo test herdr`.

### 3. Wire reporter creation into CLI runtime

- **What:** After config/settings load, create optional Herdr reporter and pass it through shared agent runner options into primary agent run paths.
- **Where:** `src/agent/runner.rs`, `src/cli/mod.rs`, print/interactive helpers under `src/cli/interactive.rs` and/or `src/cli/print.rs` only where `ProviderRunOptions` is assembled.
- **Why:** CLI has settings and env context; agent should receive already-resolved local reporter without reading global settings.
- **Acceptance criteria:**
  - Reporter is created once per process/session setup and carried through `ProviderRunOptions`.
  - Shared `src/agent/runner.rs` passes reporter into parent `AgentRunRequest` for classic, `--print`, and TUI callers.
- **Guardrails:**
  - Do not expose Herdr config to provider prompts or session JSONL.
  - Do not pass Herdr reporter into `src/subagents/mod.rs` child runs; parent pane lifecycle reporting only.
  - Do not change stdout/stderr output when Herdr is enabled.
  - Do not fail startup if Herdr env/socket is invalid.
- **Verification:**
  - Add focused unit coverage around resolver rather than brittle CLI process env tests if local patterns support it.
  - Run `cargo check`.

### 4. Emit state reports from agent lifecycle

- **What:** Extend `AgentRunRequest` with `herdr_reporter: Option<&HerdrReporter>` or equivalent crate-private reference, then report lifecycle transitions in `AgentSession::run` around provider/tool loop. Force `None` for `InvocationMode::Subagent` if any child path reaches the shared request type.
- **Where:** `src/agent/mod.rs`, `src/agent/tool_lifecycle.rs` only if tool-start state cannot be observed centrally through output events.
- **Why:** Agent lifecycle owns semantic turn state and can report without renderer-specific side effects.
- **Acceptance criteria:**
  - `working/thinking` report emits at turn start after cancellation state is initialized.
  - Tool starts emit `working/tool` with bounded sanitized tool name only.
  - Normal assistant completion emits `done/done` once per primary prompt turn.
  - `InvocationMode::Subagent` does not report to Herdr and cannot overwrite parent pane state.
  - Cancellation/error paths emit `error/stopped` or `error/error` best-effort where feasible without broad refactor.
  - Reporting failures are ignored and do not mask provider/tool errors.
- **Guardrails:**
  - Do not add Herdr events as `OutputEvent` unless lifecycle wiring proves agent-level insertion impossible.
  - Do not alter existing `OutputEvent` rendering, TUI activity IDs, or session persistence.
  - Do not include assistant text, user prompt, tool args/results, cwd, provider id, model, or raw errors in Herdr payload.
- **Verification:**
  - Unit test state mapping and deduping if helper tracks completion.
  - Add agent-level test with fake reporter/sink proving states are attempted in order for success and tool-start path.

### 5. Add docs and examples

- **What:** Document opt-in settings and env contract.
- **Where:** `docs/features/configuration.md`, README configuration section, `config/example.settings.json`.
- **Why:** Users need explicit setup and default-off safety semantics.
- **Acceptance criteria:**
  - Docs state disabled by default.
  - Docs list `settings.herdr.enabled`, `HERDR_ENV=1`, `HERDR_PANE_ID`, and `HERDR_SOCKET_PATH`.
  - Docs state failures are best-effort and never affect agent execution.
  - Docs state integration uses existing Herdr server/socket and does not launch Herdr.
- **Guardrails:**
  - Do not document unsupported non-Unix/Windows behavior.
  - Do not imply Herdr is required for magi-code.
- **Verification:**
  - `python3 -m json.tool config/example.settings.json >/dev/null`.

### 6. Remove dead code and verify scope

- **What:** After implementation, remove unused imports/helpers/tests and confirm no public API expansion.
- **Where:** All touched files.
- **Why:** Keeps integration surgical and avoids dormant Herdr surface.
- **Acceptance criteria:**
  - No unused imports, dead helper functions, or unused exports remain.
  - `src/lib.rs` public exports unchanged unless tests prove need.
  - `Cargo.toml` unchanged unless absolutely required.
- **Guardrails:**
  - Do not broaden tool cwd/root access, provider loops, session schema, or TUI persistence.
  - Do not add feature flags for v1 unless compilation requires Unix gating.
- **Verification:**
  - `cargo fmt --check`
  - `cargo test herdr`
  - `cargo test config`
  - `cargo check`

## Test Plan

- **Config tests:** default disabled, explicit enabled, serialization skip/default, settings update preservation for flattened `extra` fields.
- **Protocol tests:** `pane.report_agent` JSON shape, newline framing, source/agent constants, bounded sanitized message, no forbidden fields.
- **Resolver tests:** disabled setting, missing `HERDR_ENV`, wrong value, `HERDR_ENV=1`, missing `HERDR_PANE_ID`, explicit `HERDR_SOCKET_PATH`.
- **Lifecycle tests:** primary success sequence `working/thinking` → optional `working/tool` → `done/done`; error/cancel sequence reports error state best-effort; subagent invocation reports nothing.
- **Isolation tests:** no Herdr strings in provider request construction, session JSONL events, or rendered CLI output beyond isolated code/tests/docs; after implementation run `rg -n "custom:magi-code|HERDR|herdr" src/providers src/sessions prompts` and confirm no provider/session/prompt additions.

## Risks / Unknowns

- **Unknown:** Error/cancel reporting insertion point may require small outer-boundary hook in `src/agent/runner.rs` if `AgentSession::run` cannot observe every failure without broad refactor.
- **Risk:** Blocking Unix socket connect/write could delay agent UI. Mitigate with `set_write_timeout(Some(Duration::from_millis(100)))` where supported, no response wait, and one-shot best-effort write.
- **Risk:** Agent error paths are spread across call sites. Mitigate by reporting success centrally and adding minimal error reporting at outer CLI/agent boundary if needed.
- **Risk:** Process env mutation in tests is unsafe under Rust 2024 concurrency. Mitigate with injectable env map/resolver tests instead of global `set_var`.

## Implementation Readiness

Ready for implementation. Resolver must require `settings.herdr.enabled && HERDR_ENV == "1" && non-blank HERDR_PANE_ID`; otherwise it returns `None` and magi-code behaves unchanged.
