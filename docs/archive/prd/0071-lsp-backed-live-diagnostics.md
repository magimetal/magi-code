# PRD-0071: LSP-Backed Live Diagnostics

- **Status:** Superseded by PRD-0076
- **Date:** 2026-07-08
- **Author:** magimetal
- **Related:** [Issue #267](https://github.com/magimetal/magi-code/issues/267); [PR #356](https://github.com/magimetal/magi-code/pull/356); [ADR-0047](../adr/0047-embedded-blocking-lsp-client-runtime.md); [PRD-0076](0076-post-edit-lsp-diagnostic-injection.md); [ADR-0056](../adr/0056-narrow-embedded-lsp-to-post-edit-diagnostic-injection.md)
- **Supersedes:** —

## Problem Statement

Coding-agent edit loops currently discover many syntax, type, and compiler errors by running broad shell checks after editing. For Rust, TypeScript, Python, and Go projects, that often means slow full-workspace commands, noisy text output, extra provider turns, and misattributed fixes.

Language servers already compute file-scoped diagnostics and reference locations. magi-code needs an opt-in LSP-backed feedback loop where successful `write` and `hash_edit` edits can immediately return fresh diagnostics in the tool result before the provider decides what to do next. This gives the agent a fast edit → truth loop without requiring a full `cargo check` or equivalent after every small change.

The same LSP runtime should expose diagnostics and references tools so agents can inspect current errors and verify dead-code references with structured language-server data.

## User Stories

- As a coding-agent user, I want edit tool results to include fresh compiler/type diagnostics so the agent can fix broken edits in the next step without a separate build command.
- As a Rust/TypeScript/Python/Go maintainer, I want diagnostics scoped to changed files so provider context stays relevant and small.
- As a user on a slow or partially configured project, I want edits to keep succeeding even when the language server is disabled, missing, indexing, crashed, or slow.
- As a user handling sensitive code, I want diagnostics and query output redacted, capped, and free of raw server stdout/stderr.
- As an agent following dead-code cleanup rules, I want a references query that can verify symbol usage more reliably than grep matches in comments or strings.

## Scope

### In Scope

- Add opt-in LSP support controlled by `settings.json` with `lsp.enabled=false` by default.
- Add a self-contained blocking LSP runtime under `src/lsp/` per [ADR-0047](../adr/0047-embedded-blocking-lsp-client-runtime.md).
- Provide built-in language routes for Rust, TypeScript/JavaScript, Python, and Go with command/args overrides for those routes.
- Resolve language server by edited file path/extension and session workspace root.
- Lazily spawn matching servers on first relevant edit when LSP is enabled.
- Keep servers warm during a session and shut them down after `idle_shutdown_minutes` (default 10).
- Enforce at most two respawns per server per session; after that, disable that server for the session with one sanitized notice.
- After successful `write` and `hash_edit`, send full-document sync (`didOpen`/`didChange`) and wait up to `diagnostics_wait_ms` (default 2000) for fresh diagnostics.
- Append a `DIAGNOSTICS` block only when fresh diagnostics arrive within the wait window.
- Cap injected diagnostics to 20 entries per edit and about 2KB appended text, with deterministic truncation counts.
- Show errors first, then warnings; omit hints/info from injected edit blocks by default.
- Pass all diagnostics and reference output through `crate::output::redact_sensitive_text` before provider-visible emission.
- Add a `diagnostics` built-in tool for file-scoped diagnostics and bounded workspace summary.
- Add a `references` built-in tool for bounded LSP `textDocument/references` queries, with `include_declaration=false` by default.
- Validate diagnostics/references paths through existing cwd/root safety checks before any LSP query.
- Persist diagnostics blocks as normal tool result text in JSONL sessions with no new session event type.
- Reuse existing TUI/tool-output rendering; no Mission Control layout state required.
- Document settings, behavior, limits, degradation model, and server setup in README and a focused feature doc when implementation ships.

### Out of Scope

- Enabling LSP by default in the first release.
- Failing or rolling back edits because LSP is unavailable or reports errors.
- Code actions, quick fixes, automatic patch application, rename, formatting, hover, completion, semantic tokens, or workspace symbols.
- Multi-root workspaces; first release uses the session cwd root.
- Watching or syncing files changed by shell commands or external editors outside `write`/`hash_edit`.
- Raw language-server stdout/stderr exposure to provider context, sessions, hooks, or docs.
- New Cargo binary targets.
- Async runtime/Tokio adoption.
- TUI2-specific behavior.
- Arbitrary new language/extension routing in the first release unless implementation adds explicit route-mapping settings.

## Acceptance Criteria

- [ ] With `lsp.enabled=false`, `write` and `hash_edit` behavior remains equivalent to current behavior: no server spawn, no diagnostics block, and no new required setup.
- [ ] With `lsp.enabled=true` and a matching language server on `PATH`, a successful `write`/`hash_edit` that introduces a file-scoped error can return a `DIAGNOSTICS` block before the provider's next turn.
- [ ] Missing server binary, spawn failure, crash, stale diagnostics, indexing delay, or timeout never fails the edit; at most the configured wait is spent when enabled.
- [ ] `diagnostics_wait_ms` defaults to 2000 and controls the post-edit wait deadline.
- [ ] `idle_shutdown_minutes` defaults to 10 and idle servers are shut down without zombie processes.
- [ ] A server is respawned at most two times per session; later requests for that server degrade silently with one sanitized notice.
- [ ] Injected diagnostics are capped at 20 entries and about 2KB, ordered errors before warnings, and report truncation counts when truncated.
- [ ] All provider-visible diagnostics and reference output is redacted; raw LSP stdout/stderr never reaches provider payloads, sessions, hooks, logs, or tool results.
- [ ] The `diagnostics` tool returns latest diagnostics for a safe file path and a bounded workspace summary when no path is supplied.
- [ ] The `references` tool returns a bounded list of `path:line:column` reference sites and rejects paths outside cwd/root through existing safety checks.
- [ ] Diagnostics blocks persist and replay as existing tool result text with no new JSONL event type and no TUI-specific session state.
- [ ] LSP server child processes use filtered non-secret environment handling consistent with local child-process safety; server env does not include provider API keys or tokens.
- [ ] MCP behavior remains unchanged; any shared JSON-RPC structs are protocol-neutral and low risk.
- [ ] Automated verification includes `cargo fmt --check`, `cargo check`, `cargo test --quiet`, and `cargo clippy -- -D warnings`.

## Technical Surface

- **LSP runtime (`src/lsp/`):** New manager/client/stdio/sync/diagnostics/queries modules for blocking language-server lifecycle, document sync, diagnostics cache, and location queries.
- **Agent tool lifecycle (`src/agent/tool_lifecycle.rs` and write/hash_edit result flow):** Post-success edit injection point sends file content to LSP and appends diagnostics before result compression/persistence/provider continuation.
- **Built-in tools (`src/tools/`, `src/tools/runtime.rs`, `src/tool_display.rs`, `prompts/tools/`):** Register diagnostics and references tools, schemas, display metadata, path-safety validation, bounded output, and provider-visible prompt docs.
- **Settings/config (`src/config/settings.rs`, schema/example settings):** Add non-secret `lsp` section with enablement, injection toggle, wait/idle limits, server commands/args, and normalized keys.
- **Output/redaction (`src/output/`):** Use existing sensitive-text redaction for diagnostics and references before any provider-visible or session-visible output.
- **Sessions/replay (`src/sessions/`, ADR-0023 behavior):** Persist diagnostics as part of tool result text; no new session event type.
- **TUI (`src/tui/`):** Reuse existing tool result/activity rendering; no layout or persisted TUI state required for first release.
- **Docs/tests (`README.md`, `docs/features/lsp-diagnostics.md`, `docs/features/tools-and-safety.md`, focused Rust tests):** Document opt-in setup, tools, limits, degradation, privacy boundaries, and verification coverage.
- **Related ADRs:** [ADR-0047: Embedded Blocking LSP Client Runtime](../adr/0047-embedded-blocking-lsp-client-runtime.md) records the self-contained blocking runtime and MCP decoupling decision.

## UX Notes

Suggested injected block shape:

```text
DIAGNOSTICS (rust-analyzer, src/agent/runner.rs):
  ERROR [E0382] line 142: borrow of moved value: `session`
  WARNING [unused_imports] line 3: unused import: `std::fs`
  (2 shown, 0 truncated)
```

No diagnostics available before the deadline means no diagnostics block. Avoid empty placeholders and repeated nags. User-visible setup failures should be short, sanitized, and actionable when surfaced through diagnostics/tool output.

`diagnostics` and `references` output should be compact enough for provider use: relative paths where safe, 1-based line/column coordinates, stable ordering, and explicit truncation counts.

## Open Questions

- Which file-extension to language-id mapping should be built in beyond Rust, TypeScript/JavaScript, Python, and Go?
- Should definition queries ship as a separate tool, a `references` mode, or wait for a follow-up after first references usage proves schema needs?
- How much cold-start/indexing status should be visible to users versus silently skipping injection until diagnostics are fresh?
- Whether subagent runs should share an already-warm parent-session LSP manager only when cwd/workspace root matches, or keep a per-run manager for simpler isolation.

## Revision History

- 2026-07-08: Draft created
- 2026-07-08: Refined first-release route scope to built-in language routes with command/args overrides; arbitrary new route mapping deferred unless explicit settings are added.
- 2026-07-08: Activated for implementation handoff after issue #267 implementation plan readiness.
- 2026-07-08: Completed after implementation and automated verification; manual real-language-server smoke remains recommended follow-up.
- 2026-08-21: Superseded by [PRD-0076](0076-post-edit-lsp-diagnostic-injection.md), which retains post-edit injection while retiring provider-visible query tools and clarifying idle/crash lifecycle accounting.
