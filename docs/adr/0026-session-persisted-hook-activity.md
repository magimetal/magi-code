# ADR-0026: Session-Persisted Hook Activity

- **Status:** Accepted
- **Date:** 2026-05-26
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0044](../prd/0044-session-logged-hook-activity.md); [ADR-0021](0021-configurable-tool-call-bash-hooks.md); [ADR-0023](0023-use-full-structured-conversation-replay-for-session-continuity.md); [ADR-0025](0025-config-controlled-tui-hook-visibility.md); [`src/hooks/mod.rs`](../../src/hooks/mod.rs); [`src/sessions/mod.rs`](../../src/sessions/mod.rs); [`src/subagents/mod.rs`](../../src/subagents/mod.rs)
- **Supersedes:** ADR-0025

## Context

`magi-code` persists local sessions as append-only JSONL and replays only provider-visible conversation records for continuity. Hooks are local automation around tool dispatch. ADR-0021 established configurable hook execution, ADR-0023 established structured session replay with local-only event filtering, and ADR-0025 made successful hook lifecycle visibility a TUI-only/local-only display concern that was not session-persisted.

Users now need hook activity to be visible after a run, not only during live Mission Control display. This changes the persistence boundary: sanitized hook lifecycle records should become durable local session facts, while still remaining excluded from provider replay and never becoming tool output.

Subagents already create isolated child session JSONL files under the configured sessions root when available. Current behavior is parent-only for hooks: parent hooks can wrap the parent `parallel_subagents` tool call, while child subagent tool calls do not inherit or execute parent hooks. If explicit child hook support is added later, lifecycle metadata must use the same local persistence and provider-isolation rules in the child session, without leaking child hook internals into parent provider context.

## Decision Drivers

- Make hook execution auditable in local session history after the run completes.
- Preserve provider isolation: hook lifecycle metadata must not enter provider requests, provider replay, tool results, or parent subagent summaries.
- Keep append-only JSONL session semantics and structured replay filtering from ADR-0023.
- Avoid rerunning hooks during session replay; replay is display/history reconstruction only.
- Keep hook records sanitized and small: lifecycle state, phase, label, target tool, status, policy/category, timing, and related tool/activity identifiers where available.
- Preserve blocking/synchronous runtime and avoid new external dependencies.
- Apply same rules to main-agent and subagent sessions while keeping subagent session files isolated.

## Options Considered

### Option A: Keep hook lifecycle visibility TUI-only

- Pros: Preserves ADR-0025 persistence boundary; no new session event type or replay display work.
- Cons: Successful hook runs disappear after the live TUI session; users cannot audit whether hooks ran in past sessions; subagent hook behavior remains hard to inspect after completion.

### Option B: Persist sanitized local-only hook lifecycle records in session JSONL

- Pros: Gives durable local hook history; reuses append-only session logs; keeps provider replay filtering explicit; supports main and subagent sessions with same event rules; does not require rerunning hooks.
- Cons: Adds session schema surface, redaction tests, replay-display behavior, and retention risk for local metadata.

### Option C: Persist full hook payloads and outputs for complete auditability

- Pros: Maximum local debugging detail.
- Cons: Retains high-risk data such as command text, stdin JSON, stdout/stderr bodies, tool arguments/results, and credential-like values; conflicts with existing redaction posture and provider/tool-output isolation.

### Option D: Send hook lifecycle records through provider-visible conversation replay

- Pros: Provider could reason about hook automation history.
- Cons: Breaks hook/provider isolation, pollutes conversation replay with local automation, risks leaking sensitive operational metadata, and makes hooks part of model-visible behavior instead of local execution policy.

## Decision

Chosen: **Persist sanitized local-only hook lifecycle records in session JSONL**.

Add a local-only hook lifecycle session event for hook start and terminal status. The exact event name may be finalized during implementation, but it should be distinct from existing warning/error diagnostics, for example `hook_lifecycle`. Existing `hook_diagnostic` records may remain for sanitized warning/failure diagnostics; lifecycle records cover normal start/success/failure state.

Hook lifecycle session records must be sanitized before persistence. Allowed fields are intentionally narrow: phase (`before_tool` or `after_tool`), hook label, target tool name, lifecycle status (`started`, `success`, `failed`, `blocked`, `ignored`, or equivalent), failure policy/category when relevant, elapsed duration if already available or cheaply measured, related tool call/activity id where available, and a redacted bounded summary for failures. Records must not contain hook command text, stdin payload JSON, stdout/stderr bodies, full tool arguments/results, provider messages, credential-like values, account ids, bearer headers, auth codes, or secrets.

Session replay must treat hook lifecycle records as local-only. Provider request assembly and structured conversation replay must exclude them exactly like other local diagnostics and metadata. Human-facing session inspection/replay may display the historical hook lifecycle rows, but must not execute hooks again. Replaying a session reconstructs history; it never replays local automation side effects.

Subagent sessions follow the same local-only schema if explicit child hook runtime support is added later. In the current implementation, parent hooks can match the parent `parallel_subagents` dispatch, but child subagent tool calls run with `hooks: None` and do not inherit parent hooks. Future child-hook records must stay in the child session JSONL; parent session/tool output may reference the child session artifact through existing subagent result metadata, but must not inline child hook lifecycle details into provider-visible parent messages or summaries.

This decision supersedes ADR-0025. The useful part of ADR-0025 remains: live TUI hook visibility is still local-only, config-controlled, and separate from hook execution. The superseded part is its prohibition on session persistence for hook lifecycle visibility. Hook lifecycle is now durable local session metadata, not TUI state serialization and not provider-visible content.

## Consequences

- **Positive:** Users can inspect whether hooks started, succeeded, failed, blocked, or were ignored in past sessions.
- **Positive:** Hook persistence aligns with append-only JSONL session logs without changing provider conversation continuity.
- **Positive:** Subagent hook activity becomes auditable in child session artifacts while preserving child/parent isolation.
- **Positive:** Session replay can display hook history without rerunning hooks or repeating side effects.
- **Negative:** Local session logs retain more operational metadata, so redaction and field allowlisting become mandatory.
- **Negative:** Implementers must add tests around event filtering, local replay display, and subagent session isolation.
- **Follow-on constraints:** Hook lifecycle records remain local-only. They must not become provider-visible, mutate tool results, alter hook failure policy, or serialize full TUI reducer/render state.
- **Follow-on constraints:** Any future need for full hook audit payload capture, hook output retention, or provider-visible hook reasoning requires a separate ADR.

## Implementation Impact

- **Session persistence:** Add a local-only hook lifecycle event kind and append sanitized records around hook execution. Preserve append-only JSONL and existing read behavior for older sessions.
- **Structured replay/provider boundary:** Exclude hook lifecycle records from provider replay and provider request construction. Add filtering tests alongside existing local-only diagnostics, cache, title, and hook diagnostic exclusions.
- **Hook runtime:** Emit lifecycle persistence records from the same blocking hook execution path used for before/after hooks. Persistence failure should be bounded local diagnostic behavior, not a provider/tool-result mutation.
- **Session display/replay:** When session history is rendered for humans, show hook lifecycle rows from persisted metadata. Do not invoke hook runtime while reading or replaying session logs.
- **Subagents:** Parent hooks may wrap the top-level `parallel_subagents` dispatch. Child subagent tool calls currently pass no hook runtime by default; if child hook support is added later, child session records must remain isolated under `sessions/subagents`.
- **TUI/output:** Live TUI hook visibility can continue to use activity/display events from ADR-0025, but durable hook lifecycle persistence is a session event concern, not serialized TUI focus/layout/render state.
- **Documentation:** Update README/session or hook documentation during implementation to state that hook lifecycle metadata is local session history and provider replay excludes it.

## Verification

- **Automated:** Session event tests proving `hook_lifecycle` (or final chosen name) serializes/deserializes as append-only JSONL and is classified local-only.
- **Automated:** Redaction/allowlist tests proving persisted hook lifecycle records omit command text, stdin payload JSON, stdout/stderr bodies, full tool arguments/results, API keys, OAuth tokens, bearer headers, auth codes, account ids, and provider messages.
- **Automated:** Hook runtime tests proving start and terminal lifecycle records are appended for before/after hooks without changing hook failure policy or tool results.
- **Automated:** Structured replay/provider tests proving hook lifecycle records are excluded from provider request construction and resumed conversation replay.
- **Automated:** Session display tests proving persisted hook lifecycle rows render as historical local activity and do not rerun hooks.
- **Automated:** Subagent tests proving parent hooks can record lifecycle around `parallel_subagents`, child subagent tool calls do not inherit parent hooks by default, and parent provider-visible summaries do not include child hook internals.
- **Manual:** Run with isolated `MC_HOME`, configured harmless before/after hooks, and session persistence enabled; inspect main and subagent JSONL files for sanitized hook lifecycle records; resume or display session history and confirm provider-visible replay excludes those records and hooks do not rerun.

## Notes

This ADR is about durable local lifecycle metadata only. It does not create full hook audit logging, command capture, hook output retention, provider-visible hook memory, or new hook failure policies.

Useful rule: if a field helps a human know whether local automation ran, it may be eligible after redaction; if it helps reconstruct what the hook executed or what secret-bearing payload it saw, it is out.

## Status History

- 2026-05-26: Accepted
