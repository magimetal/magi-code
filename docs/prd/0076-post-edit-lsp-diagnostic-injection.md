# PRD-0076: Post-Edit LSP Diagnostic Injection

- **Status:** Completed
- **Date:** 2026-08-22
- **Author:** Magi Metal
- **Related:** [PR #356](https://github.com/magimetal/magi-code/pull/356); [ADR-0056](../adr/0056-narrow-embedded-lsp-to-post-edit-diagnostic-injection.md); [PRD-0071](0071-lsp-backed-live-diagnostics.md); [ADR-0047](../adr/0047-embedded-blocking-lsp-client-runtime.md)
- **Supersedes:** PRD-0071 where it requires diagnostics/references query tools or leaves idle/crash restart accounting ambiguous

## Problem Statement

The embedded LSP feature currently combines immediate post-edit feedback with provider-visible diagnostics and references queries. The query tools add schemas, prompt guidance, settings, dispatch, display, and test surface beyond the core user benefit: telling the provider whether its latest edit introduced a language error.

Users need the opt-in post-edit feedback loop to remain fast, bounded, private, and non-fatal. They do not need LSP to remain a provider-selected general query surface. Server cleanup and recovery must also distinguish planned idle restarts from actual crashes.

## User Stories

- As a coding-agent user, I want fresh diagnostics attached to a successful edit so the next provider turn can fix it immediately.
- As a user who does not enable LSP, I want edit behavior and setup requirements unchanged.
- As a user with a missing, slow, stale, or crashing language server, I want the edit to remain successful.
- As a long-running session user, I want idle language servers actually stopped without losing crash recovery when later work restarts them.
- As a user managing provider context, I want no obsolete diagnostics/references tools advertised or callable.

## Scope

### In Scope

- Retain opt-in, default-disabled LSP diagnostic injection after successful `write` and `hash_edit` only. Only those successful edits may start a server, sync changed file contents, or collect diagnostics.
- After a successful edit, resolve the supported language route by safe changed path, lazily start its server when needed, full-sync file contents, and wait within the configured post-edit deadline for fresh file diagnostics.
- Append only non-empty fresh diagnostics before tool-result compression, session persistence, and provider continuation.
- Preserve deterministic severity ordering, 20-entry cap, approximately 2KB text cap, truncation count, and sensitive-text redaction.
- Preserve blocking `Content-Length` transport, filtered child environment, workspace-root boundary, cancellation, clean shutdown, and MCP isolation.
- Remove provider-visible `diagnostics` and `references` tools, query module, query-only settings, capability schemas, registrations, dispatch, display treatment, prompt guidance, and user documentation claims.
- Keep injection and server-lifecycle settings needed by the retained behavior.
- Stop idle servers through an autonomous watchdog after the configured interval, without requiring another edit to initiate cleanup. Drop/session cleanup also runs independently of edits.
- Permit a later successful edit to make a planned start after idle shutdown without charging crash recovery.
- Treat the initial process as outside the recovery count. Permit one recovery start after the first unexpected failure and one after the second; a third unexpected failure disables that server for the session.
- Retain deprecated Rust query-configuration symbols only when needed for SemVer compatibility, with no schema, registration, dispatch, or runtime effect.
- Add focused lifecycle, tool-surface, configuration, injection, redaction, and degradation tests.

### Out of Scope

- Provider-visible LSP diagnostics, references, definitions, hover, navigation, workspace summaries, or arbitrary request tools.
- Code actions, quick fixes, rename, formatting, completion, semantic tokens, or automatic patch application.
- Enabling LSP by default.
- Failing, rolling back, or changing edit success because of diagnostics or LSP failure.
- Watching shell/external-editor changes or supporting multi-root workspaces.
- Raw server stdout/stderr, protocol messages, or environment exposure.
- Async/Tokio conversion, MCP transport changes, or another binary.
- Immediate removal of deprecated public Rust compatibility symbols before an approved SemVer-breaking release.

## Acceptance Criteria

- [ ] Provider capability schemas, built-in tool definitions, prompts, registration, dispatch, display, and user documentation do not advertise or implement LSP `diagnostics` or `references` query tools.
- [ ] Query-only module/code and settings-file schema are removed; deprecated Rust compatibility symbols, if retained, cannot enable query behavior.
- [ ] With LSP disabled, `write` and `hash_edit` do not start a server, wait for diagnostics, or alter their result.
- [ ] With LSP enabled and a supported server available, only a successful `write`/`hash_edit` may start or sync a server and collect and append fresh diagnostics before the next provider turn.
- [ ] Failed edits never start or sync a server or collect diagnostics. Unsupported/outside-root paths, stale diagnostics, empty diagnostics, timeout, cancellation, missing binary, malformed response, or crash append nothing and do not change edit success.
- [ ] Injected output is redacted, errors-first, limited to 20 entries and about 2KB, and reports deterministic truncation.
- [ ] Injected text persists/replays as existing tool result content; no new session event, provider role, hook payload, or TUI state is introduced.
- [ ] An autonomous watchdog cleanly stops an idle server after its configured interval even when no later edit occurs.
- [ ] A successful edit after planned idle shutdown starts a new planned server process without consuming either crash recovery.
- [ ] The initial process does not consume recovery budget; the first and second unexpected failures can each recover once; a third unexpected failure disables that server for the session without failing edits.
- [ ] Drop/session shutdown independently leaves no child process; raw LSP streams and non-allowlisted environment values never enter provider/session-visible output.
- [ ] MCP behavior and blocking runtime architecture remain unchanged.
- [ ] Focused tests plus `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy --all-targets --all-features -- -D warnings`, and `git diff --check` pass.

## Technical Surface

- **LSP (`src/lsp/`):** Injection-only transport/client/sync/diagnostics/manager; autonomous idle watchdog; explicit initial process, two unexpected-failure recoveries, and disabling third failure; no query module.
- **Agent lifecycle (`src/agent/tool_lifecycle.rs`):** Successful-`write`/`hash_edit`-only start, sync, and diagnostic collection under a bounded shared deadline; cleanup remains independent.
- **Tools/provider surface (`src/tools/`, prompt/tool definitions, display):** Remove diagnostics/references capability and dispatch surfaces.
- **Configuration (`src/config/`):** Retained injection/server lifecycle settings, removed query-only settings, inert deprecated Rust compatibility API where required.
- **Output/session:** Existing result text, redaction, caps, compression, persistence, and replay paths only.
- **Related ADRs:** [ADR-0056](../adr/0056-narrow-embedded-lsp-to-post-edit-diagnostic-injection.md) is authoritative; [ADR-0047](../adr/0047-embedded-blocking-lsp-client-runtime.md) remains historical for retained blocking protocol isolation.

## UX Notes

Diagnostics appear only as a compact block attached to the edit that produced fresh results. No empty placeholder or repeated setup nag is emitted. On-demand diagnostics and references remain available through normal build, search, AST, and shell workflows rather than LSP-specific tools.

## Open Questions

- None for this scope. Any provider-visible LSP request surface requires separate product and architecture decisions.

## Revision History

- 2026-08-21: Active scope created for PR #356; supersedes PRD-0071 where it requires LSP query tools or leaves idle/crash lifecycle accounting ambiguous. Mark Completed only after merged implementation satisfies all acceptance criteria and verification.
