# PRD-0044: Session Logged Hook Activity

- **Status:** Completed
- **Date:** 2026-05-26
- **Author:** Magi Metal
- **Related:** [PRD-0032](0032-configurable-tool-call-bash-hooks.md); [PRD-0041](0041-full-structured-conversation-history-replay.md); [PRD-0043](0043-tui-hook-visibility.md); [ADR-0021](../adr/0021-configurable-tool-call-bash-hooks.md); [ADR-0025](../adr/0025-config-controlled-tui-hook-visibility.md); [ADR-0026](../adr/0026-session-persisted-hook-activity.md)
- **Supersedes:** N/A

## Problem Statement

Hook users can now opt into Mission Control hook visibility, but successful hook lifecycle activity is not durably captured in session JSONL. After a session is resumed or inspected later, users cannot confirm which configured hooks started, succeeded, or failed unless existing warning/block/fail diagnostics were emitted.

Users need a local-only session history for hook lifecycle events so hook activity can be audited and replayed without rerunning hooks or leaking hook data into provider context. Users also need clear documentation for subagent behavior: whether parent hooks apply to the `parallel_subagents` tool call, whether child subagent tool calls run hooks, and what the default privacy boundary is.

## User Stories

- As a hook user, I want hook start, success, and failure lifecycle events recorded in my local session log so that I can audit what ran after the turn finishes.
- As a Mission Control user, I want resumed session replay to show prior hook history without executing hooks again so that historical activity is visible and safe.
- As a privacy-conscious user, I want hook session records to stay local-only and excluded from provider replay so that hook labels, policies, and diagnostics do not become assistant context.
- As a subagent user, I want documentation and tests explaining hook behavior for parent `parallel_subagents` calls and child subagent tool calls so that I can configure hooks intentionally.

## Scope

### In Scope

- Record sanitized hook lifecycle events for configured matching hooks in session JSONL: start/running, success, and failure.
- Keep hook lifecycle records local-only, excluded from provider conversation replay, recent-context reconstruction, and context cache material.
- Preserve existing `hook_diagnostic` or equivalent failure visibility needed for warn/block/fail behavior while adding positive lifecycle history.
- Make session replay or Mission Control session load capable of showing historical hook activity without rerunning hooks.
- Document default hook behavior for subagents, including parent `parallel_subagents` tool-call hook coverage and child subagent tool-call behavior.
- Add focused tests for hook lifecycle persistence, local-only replay filtering, historical display/replay behavior, and subagent hook behavior documentation claims.

### Out of Scope

- Redesigning hook configuration, include/exclude matching, payload modes, failure policies, command execution, or timeout/output limits.
- Persisting raw hook payloads, stdout, stderr, full command strings, environment variables, or secret-bearing diagnostics.
- Sending successful hook activity, hook lifecycle records, or child subagent hook history to providers.
- Changing `hooks.show_in_tui` default behavior except where historical replay needs to read existing local-only session records.
- Adding a hook editor, slash-command hook controls, remote hooks, webhooks, plugin APIs, or long-running hook daemons.
- Broad subagent orchestration redesign beyond making hook behavior explicit, tested, and documented.

## Acceptance Criteria

- [x] When hooks are enabled and a configured hook matches a tool call, hook start/running is recorded in the active session log with sanitized phase, label, target tool, policy, status, and correlation to the target tool call.
- [x] When a matching hook succeeds, hook success is recorded in the active session log without raw payload, stdout, stderr, command body, environment, or secret values.
- [x] When a matching hook fails, hook failure is recorded in the active session log with sanitized phase, label, target tool, policy, category, target-ran flag, and message already safe for local display.
- [x] Hook lifecycle records are local-only and are not included in provider-visible conversation replay, recent session context, context cache input material, or assistant prompt/tool result content.
- [x] Resuming or replaying a session can show historical hook lifecycle activity from session JSONL without rerunning hooks.
- [x] Historical hook activity display preserves ordering relative to the associated tool call when enough correlation data exists; otherwise it degrades to a safe timestamp/order-based display.
- [x] Existing failure behavior is unchanged: `ignore`, `warn`, `block`, and `fail` policies retain current target-tool execution and provider-result semantics.
- [x] The default behavior and privacy implications are documented, including what is recorded locally, what is excluded from provider context, and why raw payload/output is not persisted.
- [x] Subagent hook behavior is documented and tested: parent hooks can match the parent `parallel_subagents` tool call; default child subagent tool calls do not inherit or run parent hooks unless explicitly implemented and documented otherwise.
- [x] Tests cover hook start/success/failure session persistence, local-only provider replay filtering, no hook rerun during replay, and documented subagent behavior.

## Technical Surface

- **Hook runtime (`src/hooks/mod.rs`):** Emit or return sanitized lifecycle events for start, success, and failure without changing matching, payload construction, command execution, or failure policies.
- **Agent tool lifecycle (`src/agent/tool_lifecycle.rs`, `src/agent/session_persistence.rs`):** Persist lifecycle records best-effort to the active session and keep existing diagnostic/blocking semantics intact.
- **Sessions and replay (`src/sessions/`, `src/context/mod.rs`, `src/persistence.rs`):** Add or extend local-only hook event handling so records are readable for UI/history but excluded from provider replay and context cache material.
- **Mission Control replay/display (`src/tui/`, `src/output.rs`, `src/tool_display.rs` as applicable):** Render historical hook lifecycle records from session state without dispatching hooks again.
- **Subagents (`src/subagents/`, `src/agent/runner.rs`):** Preserve or explicitly define hook boundaries for the parent `parallel_subagents` dispatch versus child subagent tool execution, with tests proving behavior.
- **Documentation (`README.md`, `docs/features/tool-call-hooks.md`, `docs/features/mission-control-tui.md` as applicable):** Document session logging, local-only privacy guarantees, replay behavior, and subagent hook defaults.
- **Related ADRs:** [ADR-0021](../adr/0021-configurable-tool-call-bash-hooks.md) governs hook runtime safety; [ADR-0025](../adr/0025-config-controlled-tui-hook-visibility.md) governs TUI hook visibility; [ADR-0026](../adr/0026-session-persisted-hook-activity.md) governs session-persisted local-only hook activity.

## UX Notes

- Session log history should answer: which hook, which phase, which tool, what status, and what safe failure category.
- Historical display should be concise and visually close to the associated tool activity when possible.
- Replay must never execute hooks. Session history is evidence, not a trigger.
- Privacy copy should be explicit: hook lifecycle metadata is local JSONL; provider replay ignores it; raw hook payload/output is not stored.
- Subagent docs should use direct language: parent hooks see `parallel_subagents` as a parent tool call; child subagent tool-call hooks are off by default unless a future explicit setting says otherwise.

## Open Questions

- Introduce a distinct `hook_lifecycle` session event type rather than overloading `hook_diagnostic`.
- Historical hook activity display does not require `hooks.show_in_tui`; that setting controls live TUI rows only.
- Correlation uses persisted hook `activity_id` for hook rows and `tool_call_id` to attach under the related tool when available; otherwise history degrades to a root hook row.

## Revision History

- 2026-05-26: Completed after verification (`cargo fmt --check`, `cargo check`, targeted hook tests, full `cargo test`, `cargo clippy -- -D warnings`, JSON validation, and `git diff --check`).
- 2026-05-26: Implemented with distinct local-only `hook_lifecycle` records, provider replay exclusion, historical Mission Control hydration, and parent-only default subagent hook documentation/tests.
- 2026-05-26: Activated for implementation; linked ADR-0026 session-persisted hook activity decision.
- 2026-05-26: Draft created.
