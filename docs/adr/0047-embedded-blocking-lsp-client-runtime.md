# ADR-0047: Embedded Blocking LSP Client Runtime

- **Status:** Superseded by ADR-0056
- **Date:** 2026-07-08
- **Decision Maker:** magimetal
- **Related:** [Issue #267](https://github.com/magimetal/magi-code/issues/267); [PR #356](https://github.com/magimetal/magi-code/pull/356); [PRD-0071](../prd/0071-lsp-backed-live-diagnostics.md); [PRD-0076](../prd/0076-post-edit-lsp-diagnostic-injection.md); [ADR-0056](0056-narrow-embedded-lsp-to-post-edit-diagnostic-injection.md); planned `src/lsp/`; [`src/mcp/`](../../src/mcp/); [`src/agent/tool_lifecycle.rs`](../../src/agent/tool_lifecycle.rs); [`src/config/settings.rs`](../../src/config/settings.rs)
- **Supersedes:** None

## Context

Issue #267 adds LSP-backed live diagnostics to the Rust CLI agent runtime. After successful `write` and `hash_edit` edits, magi-code should sync changed file contents to a language server, wait briefly for file-scoped diagnostics, and append a capped redacted diagnostics block to the tool result before the provider's next turn. The feature also adds diagnostics and references query tools so the agent can inspect current errors and verify dead-code references without relying only on grep-style heuristics.

The nearest existing subsystem is MCP: `src/mcp/` already has useful protocol-adjacent operational patterns for child-process lifecycle, filtered environment handling, bounded I/O, kill-on-drop cleanup, pending request maps, and route validation. Observed MCP stdio framing is newline-delimited JSON, not LSP `Content-Length`; LSP therefore needs its own `Content-Length` codec while keeping lifecycle, document sync, diagnostics cache, and query semantics separate from MCP tool routing.

The project runtime remains blocking/synchronous: `reqwest::blocking`, threads, bounded channels, local child processes, and JSONL sessions. Adding LSP must not introduce Tokio, async transport, another Cargo binary, or provider-visible raw server streams.

## Decision Drivers

- Preserve magi-code's blocking/synchronous runtime model.
- Keep LSP failures non-fatal: edits must not fail because a language server is disabled, missing, slow, crashed, or stale.
- Protect provider/session boundaries: only parsed, capped, redacted diagnostics or query results may reach provider-visible tool output.
- Keep MCP stable while adding a separate LSP lifecycle and state model.
- Avoid speculative shared abstractions unless sharing is obviously protocol-neutral and low risk.
- Support opt-in rollout with explicit settings, bounded latency, idle shutdown, and respawn caps.

## Options Considered

### Option A: Reuse MCP manager/client/stdio directly for LSP

- Pros: Reuses existing child-process lifecycle, bounded I/O, pending request map, kill-on-drop, filtered-env, and route-validation patterns.
- Cons: Rejected because MCP and LSP have different framing and lifecycle contracts: MCP stdio uses newline-delimited JSON and initializes tool lists/routes tool calls, while LSP uses `Content-Length`, document versions, publishDiagnostics subscriptions, text sync, and location queries. Direct reuse would couple LSP failures and state churn to MCP internals.

### Option B: Extract a shared transport crate/module before implementing LSP

- Pros: Could centralize protocol-neutral child-process, bounded I/O, and pending-request helpers after both protocols prove stable.
- Cons: Rejected as the default first step because MCP and LSP use different stdio framing and transport extraction risks regressions in shipped MCP behavior. It also expands scope before LSP behavior is proven.

### Option C: Implement LSP as a self-contained `src/lsp` runtime and duplicate small framing code

- Pros: Keeps LSP lifecycle, sync state, diagnostics cache, query helpers, restart policy, and safety caps isolated; preserves MCP stability; fits current blocking runtime; makes feature easier to disable or remove.
- Cons: Duplicates a small amount of LSP-specific `Content-Length` framing and JSON-RPC I/O code until a later proven extraction exists.

### Option D: Use an external LSP client crate

- Pros: May reduce protocol-type implementation and provide broader LSP coverage.
- Cons: Rejected for first release because it may pull async runtime assumptions, broader dependency surface, or behavior outside magi-code's safety and redaction boundaries.

## Decision

Chosen: **Option C: implement LSP as a self-contained `src/lsp` runtime and duplicate small framing code.**

LSP transport, manager, document sync, diagnostics collection, and query helpers live under `src/lsp/`. The module may reuse protocol-neutral JSON-RPC structs from existing code only when doing so is low-risk, crate-private, and does not force MCP to adopt LSP-specific behavior. `Content-Length` framing may be duplicated inside `src/lsp/stdio.rs` for the first release instead of extracting MCP transport code.

The runtime remains blocking/synchronous. LSP servers are opt-in through settings with `lsp.enabled=false` by default. When enabled, language servers spawn lazily per matching language, keep a warm pool for the session, shut down after configurable idle time, and stop respawning after at most two crashes per server per session.

No raw LSP server stdout or stderr may be forwarded to providers, session JSONL, hooks, or user-visible tool results. Provider-visible output is limited to parsed diagnostics and query results that pass existing redaction and hard caps.

## Consequences

- **Positive:** LSP can ship without destabilizing MCP stdio/HTTP/OAuth behavior.
- **Positive:** LSP owns document-version tracking, diagnostics cache, debounce/wait logic, idle shutdown, and respawn policy without leaking those concepts into MCP.
- **Positive:** Blocking runtime and single-binary packaging stay intact.
- **Positive:** Opt-in settings allow soak testing before any default-on decision.
- **Positive:** Provider-visible diagnostics stay structured, capped, and redacted.
- **Negative:** Some LSP-specific JSON-RPC `Content-Length` framing code is duplicated initially.
- **Negative:** Later transport unification requires proving both MCP and LSP behavior with regression tests.
- **Negative:** Language server behavior varies by implementation; first release must degrade silently when diagnostics are late or unavailable.
- **Follow-on constraints:** Do not introduce Tokio, async transport, a new Cargo binary, raw server stream exposure, or MCP/LSP manager coupling without a superseding ADR.
- **Follow-on constraints:** Keep `write`/`hash_edit` success independent from LSP availability; LSP may add bounded output, never change edit result success.

## Implementation Impact

- **LSP runtime (`src/lsp/`):** Add manager, client, stdio transport, document sync, diagnostics store, and query helpers. Keep APIs crate-private unless tests prove public surface need.
- **Tool lifecycle (`src/agent/tool_lifecycle.rs` and write/hash_edit plumbing):** After successful `write`/`hash_edit`, notify LSP with full file contents, wait up to `diagnostics_wait_ms`, append capped diagnostics if fresh results arrive, then continue existing compression/session flow.
- **Tools (`src/tools/`, `prompts/tools/`, `src/tool_display.rs`):** Add diagnostics and references provider-visible tools with existing cwd/root path validation and bounded outputs.
- **Settings (`src/config/settings.rs`, schema/example settings):** Add non-secret `lsp` section with `enabled=false`, `inject_diagnostics_on_edit=true`, `diagnostics_wait_ms=2000`, `idle_shutdown_minutes=10`, server command/args config, filtered environment, and normalized settings keys.
- **Output/session boundaries (`src/output/`, `src/sessions/`):** Diagnostics blocks are tool result text; no new session event type or TUI state. All diagnostic and query text passes through `redact_sensitive_text` before provider/session exposure.
- **MCP (`src/mcp/`):** No behavior change. Reuse only protocol-neutral structs if low risk; do not extract or modify MCP transport merely to support LSP.
- **Migration/ops:** Existing users see no behavior change because LSP is disabled by default. Missing language-server binaries produce at most one sanitized notice per server/session and never fail edits.

## Verification

- **Automated:** Unit tests for `Content-Length` parse/write, initialize/initialized handshake, shutdown/exit, kill-on-drop, and child spawn failure using fake LSP servers.
- **Automated:** Manager tests for language routing, lazy spawn, warm reuse, idle shutdown, crash handling, max two respawns per server per session, and session disable after cap.
- **Automated:** Document sync and diagnostics tests for full-sync didOpen/didChange, version matching, latest-wins diagnostics store, timeout skip, stale diagnostic skip, severity ordering, 20-diagnostic cap, ~2KB output cap, and redaction.
- **Automated:** Tool lifecycle tests proving successful `write`/`hash_edit` append diagnostics when fresh and remain equivalent when LSP is disabled, missing, crashed, or timed out.
- **Automated:** diagnostics and references tool tests for cwd/root rejection, file-scoped output, workspace summary, reference caps, truncation counts, and redaction.
- **Automated:** Session/replay tests proving diagnostics persist as tool result text with no new JSONL event type and no raw stdout/stderr capture.
- **Automated:** Regression tests proving MCP stdio behavior remains unchanged by LSP implementation.
- **Manual:** With isolated `MC_HOME` and `lsp.enabled=true`, run against rust-analyzer on a sample repo, introduce a type error, confirm a `DIAGNOSTICS` block appears within the configured wait, then fix it and confirm updated diagnostics.

## Notes

First release intentionally excludes code actions, quick fixes, rename, formatting, hover, completion, semantic tokens, multi-root workspaces, default-on behavior, and watching files changed outside magi-code edit tools.

If a later change extracts shared JSON-RPC transport helpers, it must be crate-private, protocol-neutral, and covered by both MCP and LSP regression tests. Extraction should not widen cwd/root access, child-process env handling, provider output, or session persistence boundaries.

## Status History

- 2026-07-08: Accepted
- 2026-08-21: Superseded by [ADR-0056](0056-narrow-embedded-lsp-to-post-edit-diagnostic-injection.md), which retains post-edit injection while retiring provider-visible query tools and clarifying idle/crash lifecycle accounting.
