# PRD-0045: Subagent Hook Inheritance

- **Status:** Completed
- **Date:** 2026-05-26
- **Author:** Magi Metal
- **Related:** [PRD-0032](0032-configurable-tool-call-bash-hooks.md); [PRD-0043](0043-tui-hook-visibility.md); [PRD-0044](0044-session-logged-hook-activity.md); [ADR-0021](../adr/0021-configurable-tool-call-bash-hooks.md); [ADR-0026](../adr/0026-session-persisted-hook-activity.md); [ADR-0027](../adr/0027-inherited-hooks-for-subagent-runs.md)
- **Supersedes:** N/A

## Problem Statement

Subagents currently run as isolated child agent sessions, but child tool calls do not inherit the parent hook runtime. Users who configure hooks for audit, policy, or local automation can observe the parent `parallel_subagents` tool call while child subagent work bypasses the same hook coverage. That creates an inconsistent safety and audit boundary: direct tool calls run hooks, parent delegation runs hooks, but delegated child tool calls do not.

Users need subagent tool calls to inherit the parent hook configuration and execute the same hook lifecycle locally inside each child session, while preserving provider isolation, sanitized diagnostics, local-only session records, and existing parent `parallel_subagents` hook behavior.

## User Stories

- As a hook user, I want child subagent tool calls to run my configured hooks so that delegated work follows the same local policy as direct tool use.
- As a subagent user, I want hook lifecycle records from child tool calls persisted in the child session log so that each child task has its own local audit trail.
- As a privacy-conscious user, I want child hook internals excluded from parent provider context so that hook labels, diagnostics, and lifecycle details do not leak across provider boundaries.
- As a maintainer, I want parent `parallel_subagents` hook behavior preserved so that inheritance adds child coverage without removing current parent-tool coverage.

## Scope

### In Scope

- Inherit the parent hook runtime/configuration into child subagent agent sessions created by `parallel_subagents`.
- Run inherited hooks for child subagent tool calls with the same matching, payload mode, timeout, and failure policy semantics used by parent tool calls.
- Persist child hook lifecycle and diagnostic records to the child session JSONL as local-only `hook_lifecycle` and `hook_diagnostic` records.
- Preserve existing parent hooks around the parent `parallel_subagents` tool call.
- Keep child hook internals out of parent provider payloads, parent tool results, parent context replay, and parent session provider-visible material.
- Document hook cwd/root/session/cancellation semantics for inherited child hooks.
- Document concurrency risks when multiple child subagents run inherited hooks in parallel.
- Add focused tests covering hook inheritance, child-session persistence, provider isolation, failure policies, cancellation behavior, and parent hook preservation.

### Out of Scope

- Adding new hook configuration UI, slash commands, profile fields, or per-subagent hook toggles.
- Changing hook schema, include/exclude matching, payload formats, redaction modes, timeout limits, or command execution semantics.
- Persisting raw hook payloads, stdout, stderr, command bodies, environment variables, or secret-bearing diagnostics.
- Sending child hook lifecycle or diagnostic internals to the parent provider or child provider.
- Streaming full child hook activity into the parent transcript beyond existing sanitized `parallel_subagents` aggregate output.
- Redesigning subagent orchestration, concurrency limits, identity profiles, or child session storage outside the inheritance path.

## Acceptance Criteria

- [x] Child subagent tool calls run inherited parent hooks when those hooks match the child tool name and phase.
- [x] Parent hooks still wrap the parent `parallel_subagents` tool call exactly as before inheritance.
- [x] Inherited child hooks use the same safety constraints as parent hooks: cwd/root bounds, payload sanitization mode, timeout, output bounds, and `ignore`/`warn`/`block`/`fail` policies.
- [x] Child hook start/success/failure lifecycle records persist to the child session JSONL as local-only `hook_lifecycle` records.
- [x] Child hook warning/block/fail diagnostics persist to the child session JSONL as local-only `hook_diagnostic` records when existing policy semantics require diagnostics.
- [x] Child hook lifecycle and diagnostic records are excluded from child provider replay, child context cache material, parent provider payloads, parent tool results, and parent session provider-visible replay.
- [x] Parent provider output for `parallel_subagents` remains sanitized aggregate child results and never includes child hook labels, commands, payloads, stdout, stderr, or diagnostic internals.
- [x] Child hook cwd/root/session semantics are documented: inherited hooks execute relative to the child task cwd/root constraints and write records only to that child session log.
- [x] Child hook cancellation semantics are documented and tested: cancelling a parent turn cancels running child work and prevents orphaned inherited hook execution where the existing hook runtime supports cancellation boundaries.
- [x] Concurrent child subagents can run inherited hooks without mixing correlation IDs, session writes, lifecycle ordering, or diagnostic records across child sessions.
- [x] Failure policy tests prove inherited `ignore`, `warn`, `block`, and `fail` behavior matches parent hook policy semantics for target-tool execution and provider-result handling.
- [x] Documentation explains inheritance, parent `parallel_subagents` coverage, local-only session records, provider isolation, concurrency risks, and absence of new hook config UI.

## Technical Surface

- **Hook runtime (`src/hooks/mod.rs`):** Reuse existing hook matching, payload construction, sanitization, timeout, output bounds, and failure policy behavior for inherited child execution.
- **Agent runtime (`src/agent/mod.rs`, `src/agent/runner.rs`, `src/agent/tool_lifecycle.rs`, `src/agent/session_persistence.rs`):** Pass hook runtime into child agent tool lifecycle without changing provider-visible tool result contracts.
- **Subagents (`src/subagents/`, `src/tools/mod.rs`):** Thread inherited hook context through `parallel_subagents` child session creation while keeping parent aggregate output sanitized.
- **Sessions/context (`src/sessions/`, `src/context/mod.rs`, `src/persistence.rs`):** Persist child hook records in child JSONL only and keep local-only filtering for provider replay and context cache material.
- **Cancellation/concurrency (`src/agent/runner.rs`, `src/tools/mod.rs`, `src/subagents/`):** Preserve existing parent cancellation propagation and bounded child concurrency while preventing cross-child hook record mixing.
- **Documentation (`README.md`, `docs/features/tool-call-hooks.md`, `docs/features/mission-control-tui.md` as applicable):** Describe inheritance behavior, safety boundaries, local-only logs, and no new hook config surface.
- **Related ADRs:** [ADR-0021](../adr/0021-configurable-tool-call-bash-hooks.md) governs hook runtime safety; [ADR-0026](../adr/0026-session-persisted-hook-activity.md) governs local-only session hook records; [ADR-0027](../adr/0027-inherited-hooks-for-subagent-runs.md) governs inherited local hook policy for subagent runs.

## UX Notes

- User-visible behavior should be simple: hooks configured once at the parent run for parent tools and inherited child subagent tools.
- Child hook history belongs with child task history. Parent transcript should show only existing sanitized subagent aggregate output.
- Documentation should state that inheritance is automatic and does not require new hook config.
- Privacy copy should be explicit: child hook metadata is local child JSONL; provider replay ignores it; parent provider never receives child hook internals.
- Concurrency copy should warn that parallel child hooks can execute at the same time, so user hook commands must be safe for their own shared external resources.

## Open Questions

- Whether inherited hook lifecycle should be visible in parent Mission Control aggregate UI beyond current sanitized child-task summaries.
- Whether child hook cancellation can interrupt already-started external hook commands on all supported platforms, or only prevent subsequent lifecycle work after cancellation is observed.
- Whether a future explicit opt-out is needed for users who want parent hooks around `parallel_subagents` but no inherited child hook execution.

## Revision History

- 2026-05-26: Completed after implementation review PASS; delivered inherited child tool hooks, child-local hook lifecycle/diagnostic logs, cwd/session isolation, provider/result isolation, parent `parallel_subagents` hook preservation, documentation, and tests.
- 2026-05-26: Moved to Active before implementation and linked ADR-0027.
- 2026-05-26: Draft created.
