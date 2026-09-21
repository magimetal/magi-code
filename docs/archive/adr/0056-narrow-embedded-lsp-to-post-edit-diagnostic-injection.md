# ADR-0056: Narrow Embedded LSP to Post-Edit Diagnostic Injection

- **Status:** Accepted
- **Date:** 2026-08-21
- **Decision Maker:** Magi Metal
- **Related:** [PR #356](https://github.com/magimetal/magi-code/pull/356); [PRD-0076](../prd/0076-post-edit-lsp-diagnostic-injection.md); [ADR-0047](0047-embedded-blocking-lsp-client-runtime.md); [PRD-0071](../prd/0071-lsp-backed-live-diagnostics.md)
- **Supersedes:** ADR-0047 where it requires provider-visible diagnostics/references query tools or leaves idle/crash restart accounting ambiguous

## Context

ADR-0047 and PRD-0071 shipped a self-contained blocking LSP runtime with two product surfaces: automatic diagnostics appended after successful edits and provider-visible diagnostics/references query tools. PR #356 removes the query tools while retaining the faster edit-to-diagnostic loop.

The query surface duplicates broader inspection tools, expands schemas/prompts/settings, and exposes LSP lifecycle as an agent-selected capability. Post-edit injection needs only document sync plus fresh `publishDiagnostics`; it does not need provider-callable queries or a general query module.

## Decision Drivers

- Keep high-value diagnostics adjacent to the edit that caused them.
- Reduce provider-visible tools and duplicated inspection contracts.
- Preserve the blocking/synchronous runtime and MCP isolation.
- Keep edit success independent from language-server availability.
- Make idle cleanup real and keep planned idle restarts outside crash-recovery accounting.
- Preserve Rust API compatibility without preserving retired behavior.

## Options Considered

### Option A: Retain both query tools and post-edit injection

- Pros: Maximum direct LSP access for providers.
- Cons: Keeps redundant tool, schema, prompt, settings, dispatch, and safety surfaces.

### Option B: Remove embedded LSP entirely

- Pros: Smallest runtime and process-lifecycle surface.
- Cons: Loses immediate, file-scoped feedback after `write` and `hash_edit`.

### Option C: Retain only opt-in post-edit diagnostic injection

- Pros: Preserves the edit feedback loop while removing provider-selected query behavior.
- Cons: Providers cannot request cached diagnostics or references directly.

## Decision

Chosen: **Option C: retain only opt-in post-edit diagnostic injection.**

The embedded LSP runtime remains crate-private, self-contained, and blocking. It retains LSP `Content-Length` framing, lazy per-language process startup, full-document `didOpen`/`didChange` sync, fresh `publishDiagnostics` collection, bounded waiting, clean shutdown, filtered child environment, and MCP separation.

Only successful `write` and `hash_edit` operations may trigger edit-driven LSP work: starting a server, syncing the changed file, or collecting diagnostics. The autonomous idle watchdog and drop/session cleanup may run independently without an edit. When enabled after a successful edit, the lifecycle waits within the shared edit deadline and appends a non-empty fresh diagnostics block to the existing tool result before compression, persistence, and provider continuation. LSP remains disabled by default and degradation never changes edit success.

The provider-visible `diagnostics` and `references` tools are removed from capability schemas, prompt/tool documentation, runtime registration, dispatch, display metadata, and user settings. Their query module and query-only configuration are removed. No replacement LSP query tool is introduced.

An autonomous watchdog must stop an unused server after its configured idle interval without waiting for another edit. A later successful edit may start a new planned process; planned idle shutdown and later planned start do not consume crash-recovery allowance. The initial process is not a recovery. The first and second unexpected process failures may each be followed by one recovery start on a later successful edit. A third unexpected process failure disables that server for the session. Drop/session shutdown independently cleans up all children.

Provider/session-visible LSP text is limited to parsed, capped, redacted injected diagnostics. Raw language-server stdout/stderr, protocol messages, environment, and paths outside the workspace boundary are not exposed. Timeout, missing binary, malformed output, stale diagnostics, cancellation, crash, or shutdown failure degrades to the unchanged successful edit result.

Deprecated public Rust configuration symbols associated only with the removed query tools may remain until a planned SemVer-breaking release. They are compatibility shells only: they do not register tools, affect capability schemas, enable dispatch, or restore query behavior. This exception does not retain query-tool settings in `settings.json`.

## Consequences

- **Positive:** The provider tool surface is smaller and matches active behavior.
- **Positive:** Post-edit diagnostics retain bounded, redacted, replay-safe feedback.
- **Positive:** Planned idle lifecycle no longer exhausts crash recovery.
- **Positive:** Blocking runtime, one-binary packaging, and MCP isolation remain intact.
- **Negative:** Providers must use normal build/search tools when they need diagnostics on demand or reference discovery.
- **Negative:** Retained deprecated Rust symbols create temporary API residue without runtime behavior.
- **Follow-on constraints:** Adding any provider-visible LSP query, code action, navigation, or general request API requires a new PRD and superseding ADR.

## Implementation Impact

- **LSP runtime (`src/lsp/`):** Keep transport, client, sync, diagnostics, and manager paths needed by injection; remove query behavior; run an autonomous idle watchdog; track the initial process, two unexpected-failure recoveries, and the disabling third failure separately from planned idle starts.
- **Tool lifecycle (`src/agent/tool_lifecycle.rs`):** Only a successful `write`/`hash_edit` may start or sync a server and collect diagnostics under one bounded edit deadline; cleanup does not require an edit.
- **Tool contracts (`src/tools/`, provider prompt/tool surfaces):** Remove diagnostics/references definitions, registration, dispatch, display, and provider guidance.
- **Configuration (`src/config/`):** Keep opt-in injection/server lifecycle settings; remove query-only settings and schema; retain deprecated Rust-only compatibility shells only where SemVer requires.
- **Output/session boundaries:** Continue redaction and hard caps; persist injected text as existing tool result content; add no session event or TUI state.
- **Migration/ops:** Existing query-tool calls become unavailable. Existing default-disabled injection configuration remains non-secret and opt-in.

## Verification

- **Automated:** Prove provider capability/tool-definition output and runtime dispatch contain no diagnostics/references LSP query tools.
- **Automated:** Prove successful `write`/`hash_edit` can append fresh capped redacted diagnostics and remain unchanged when disabled, unsupported, stale, slow, missing, cancelled, or crashed.
- **Automated:** Prove the autonomous watchdog stops idle servers without a subsequent edit; later successful-edit use starts a planned process without consuming crash recovery; the first and second unexpected failures can each recover; and a third unexpected failure disables the server for the session.
- **Automated:** Prove deprecated query configuration symbols, if retained, have no schema, registration, or dispatch effect.
- **Automated:** Run `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy --all-targets --all-features -- -D warnings`, and `git diff --check`.
- **Manual:** With isolated `MC_HOME`, enable LSP against a real language server, introduce and fix an error through edit tools, verify injected diagnostics, then leave the server idle and confirm cleanup/restart behavior.

## Notes

This ADR retains ADR-0047's protocol isolation, blocking transport, safety, redaction, and non-fatal edit contract. It supersedes ADR-0047 only where that record requires query helpers, provider-visible diagnostics/references tools, query settings, or ambiguous respawn accounting.

## Status History

- 2026-08-21: Accepted for PR #356; narrowed embedded LSP to post-edit diagnostic injection and superseded ADR-0047 where query-tool scope or idle/crash lifecycle accounting conflicts.
