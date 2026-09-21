# Plan: Persist Aborted Provider Turn State

## Objective
Fix session history loss when provider error or user cancellation aborts an in-flight turn. Next turn replay must reconstruct enough context from JSONL to preserve user objective, visible assistant text, completed reasoning summaries, safe recovery markers, and non-exact partial-progress summaries.

## Documentation Decisions
- PRD: skipped. Bug fix restores existing session-resume expectation; no new user-facing product surface.
- RFC: skipped. Root cause and fix direction known; one obvious narrow path.
- ADR: skipped. No new subsystem, dependency, persistence architecture, or runtime model. Adds/uses explicit JSONL recovery events inside existing session format.

## Observed Evidence
- `src/agent/session_persistence.rs:71-84`: `record_terminal_status` returns early when `assistant_text` is empty, so failed/cancelled reasoning-only turns write no durable marker.
- `src/agent/mod.rs:1102-1107`: `complete_assistant_turn_without_tools` checks cancellation before flushing `AssistantChunkBatch`, so pending assistant chunks can be discarded.
- `src/agent/provider_stream.rs:248-261`: stream error path flushes chunk batch and returns `ProviderStreamFailure` flags; no recovery detail for reasoning deltas or unsafe parser progress.
- `src/context/replay.rs`: replay already treats `turn_status` `cancelled|failed` with `assistant_text` as partial provider-visible history and has recovery-summary helpers for failed turns. Plan should extend this path, not replace it.
- `src/sessions/mod.rs`: `SessionEventKind` owns JSONL event type strings and local-only classification.

## Implementation Tasks

### 1. Make abort terminal status durable even without assistant text
- What: Change `SessionPersistence::record_terminal_status` to always record `turn_status` for `failed` and `cancelled`; include `assistant_text` only when non-empty or include empty string consistently if current tests prefer stable schema.
- Where: `src/agent/session_persistence.rs`, function `record_terminal_status`.
- Why: Empty assistant text currently means no JSONL marker, making failed/cancelled reasoning-only turns invisible to replay.
- Acceptance criteria:
  - `record_terminal_status("failed", "")` writes `turn_status` payload with `status="failed"`.
  - `record_terminal_status("cancelled", "")` writes `turn_status` payload with `status="cancelled"`.
  - Persistence failure still routes through `warn_once` and emits existing incomplete marker once.
- Guardrails:
  - Do not make `turn_status` provider-visible directly; replay owns provider-visible interpretation.
  - Do not change required `user_input` persistence semantics.
  - Do not add broad transaction machinery.
- Verification: focused unit test in `src/agent/session_persistence.rs` or nearest existing agent persistence test module using test session and JSONL readback.

### 2. Flush assistant chunks before post-stream cancellation abort
- What: Move `state.assistant_chunk_batch.flush()` before first `cancellation.check()` in `complete_assistant_turn_without_tools`; keep warning behavior via `SessionPersistence::warn_once`.
- Where: `src/agent/mod.rs`, function `complete_assistant_turn_without_tools`.
- Why: Cancellation after provider stream but before assistant completion currently drops pending assistant chunks despite text already accepted into output/turn state.
- Acceptance criteria:
  - Pending `assistant_chunk` events are persisted before cancellation error returns from this completion path.
  - Sink emission ordering remains valid: output sink acceptance still precedes internal state mutation for deltas, per `AGENTS_CUSTOM.MD`.
- Guardrails:
  - Do not record `AssistantOutput` before cancellation if existing semantics treat cancelled turn as incomplete.
  - Do not swallow cancellation; return `AgentRunCanceled` after flush.
- Verification: focused test with fake provider/sink or direct state helper exercising cancellation before assistant complete; assert JSONL contains assistant chunk and cancelled/failed marker as applicable.

### 3. Record cancelled terminal status on post-stream abort paths
- What: Ensure cancellation after provider stream also records `turn_status` before returning, not only cancellation raised from `collect_provider_turn`.
- Where:
  - `src/agent/mod.rs`, `complete_assistant_turn_without_tools`: after flush, if `cancellation.check()` fails, call `record_terminal_status("cancelled", &state.output.text, ...)` before returning cancellation.
  - `src/agent/mod.rs`, post-stream phases: inspect `run_reasoning_message_hooks`, post-tool `cancellation.check()`, and hook-policy cancellation paths; add narrow terminal-status recording where cancellation can abort after provider progress but before complete marker.
- Why: Current error branch around `collect_provider_turn` records terminal status, but later cancellation paths can still bypass durable abort markers.
- Acceptance criteria:
  - Cancellation after accepted assistant delta writes both `assistant_chunk` and `turn_status status="cancelled"`.
  - Cancellation after provider stream but before assistant complete does not write `AssistantOutput`.
  - Cancellation after tool boundary keeps existing complete call/result pairs and records cancelled marker when current turn remains unfinished.
- Guardrails:
  - Avoid duplicate `turn_status` records on same abort path; local helper may centralize `record_cancelled_terminal_status` if it reduces duplication without broad refactor.
  - Do not convert hook policy failures into cancellations unless `is_run_canceled` confirms cancellation.
- Verification: focused test for post-stream cancellation after accepted assistant delta; assert JSONL ordering contains `assistant_chunk` before `turn_status=cancelled`.

### 4. Persist recovery summary for unsafe partial provider progress
- What: Add a local-only JSONL event for abort recovery details, e.g. `SessionEventKind::AbortRecovery` with `event_type="abort_recovery"`, or reuse `TurnStatus` with explicit `recovery` object if less invasive. Recommended: new event kind because payload is not terminal status.
- Where:
  - `src/sessions/mod.rs`: add `AbortRecovery` event kind, parse/as_str, and `is_local_only`.
  - `src/agent/provider_stream.rs`: extend `ProviderStreamFailure` with recovery facts: `observed_reasoning_delta`, `unsafe_tool_call_progress`, optional sanitized `reasoning_preview`, optional `partial_tool_call_summary`.
  - `src/providers/stream.rs` and `src/providers/openai_stream.rs`: expose unsafe progress already tracked by parser/attempt (`unsafe_recovery_progress`) to `ProviderStreamFailure` without serializing raw incomplete arguments.
  - `src/agent/mod.rs`: on non-auto-continued failure/cancel, record `abort_recovery` after `turn_status` when recovery facts exist.
- Why: Reasoning deltas and parser-buffer tool progress can exist only in memory. Exact replay is unsafe, but durable summary prevents silent loss and tells next turn what happened.
- Acceptance criteria:
  - Failed stream after reasoning deltas but before `ReasoningSummaryComplete` writes a recovery event with sanitized/truncated reasoning preview or explicit `reasoning_delta_seen=true`.
  - Stream failure after partial tool-call argument progress writes recovery event with `unsafe_tool_call_progress=true` and tool identifiers only when complete/safe; no raw malformed/incomplete JSON arguments.
  - Cancelled turn does not invent partial tool calls; it only records observed facts.
- Guardrails:
  - Never replay incomplete tool calls as structured `function_call` items.
  - Redact and truncate recovery text; use existing `redact_sensitive_text`/replay sanitizers where practical.
  - Do not serialize TUI state, parser internals, raw HTTP chunks, credentials, or raw provider error bodies.
  - Keep exact structured tool replay only for complete call/result pairs.
- Verification:
  - Provider stream/parser tests for unsafe progress propagation.
  - Agent/session test asserts recovery event payload contains safe booleans/summary and excludes raw incomplete args.

### 5. Replay abort markers and recovery summaries
- What: Extend `ConversationReplayBuilder::push_event` to consume `abort_recovery` and attach it to active `ReplayTurn`; extend `ReplayTurn` with recovery fields; extend `failed_turn_recovery_summary` to include recovery facts when exact replay is unsafe.
- Where: `src/context/replay.rs`.
- Why: JSONL marker alone is not enough; next request needs provider-visible user-level summary for failed/cancelled turns with non-exact partial progress.
- Acceptance criteria:
  - `turn_status status=failed|cancelled` with empty assistant text preserves prior user objective in replay, not dropped as uncommitted EOF activity.
  - `abort_recovery` produces provider-visible user recovery summary, not assistant/tool protocol items.
  - `user_input + abort_recovery + turn_status failed|cancelled` emits recovery summary even when no assistant chunks, provider response items, tool calls, or tool results exist.
  - Completed successful turns replay exactly as before.
  - Orphan `tool_call` without `tool_result` is downgraded into recovery summary, not structured tool replay.
- Guardrails:
  - Keep `SessionEventKind::AbortRecovery` local-only.
  - Preserve existing `pending_user_and_assistant_items` behavior for cancelled/failed turns with assistant text.
  - Respect existing char limits: `UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT`, `FAILED_TURN_RECOVERY_SUMMARY_CHAR_LIMIT`, field/tool-output limits.
- Verification: add replay unit tests in `src/context/replay.rs` using synthetic `SessionEvent`s.

### 6. Focused regression tests
- What: Add minimal tests covering bug paths.
- Where:
  - `src/agent/session_persistence.rs` or existing `src/agent/*` test module for terminal status write.
  - `src/agent/mod.rs` tests for flush-before-cancel behavior if current test harness can build fake provider/run cheaply; otherwise extract tiny helper for flush/check order and test that helper.
  - `src/context/replay.rs` tests for failed/cancelled markers and abort recovery summary.
  - `src/providers/openai_stream.rs` / `src/providers/stream.rs` tests for unsafe progress flag propagation.
- Why: Prevent regression in durable replay format and cancellation ordering.
- Required cases:
  1. Failed turn with empty assistant text writes `turn_status` and replay retains user objective/recovery context.
  2. Cancelled turn after accepted assistant chunks flushes chunks before returning cancellation.
  3. Replay handles `failed`/`cancelled` markers plus recovery event without breaking successful-turn replay.
  4. Partial tool-call parser progress is summarized only, never structured-replayed.
  5. `SessionEventKind::AbortRecovery` preserves `abort_recovery` event string, parses correctly, and remains local-only.
  6. `user_input + abort_recovery + turn_status failed|cancelled` replays provider-visible recovery summary even without assistant/provider/tool items.
  7. Post-stream cancellation after accepted assistant delta writes `assistant_chunk` before `turn_status=cancelled`.
- Guardrails:
  - Keep tests hermetic; temp session dirs only.
  - No network, credentials, TUI state, timing-dependent sleeps, or broad fixtures.
- Verification: targeted tests first, then full commands below.

## Sequencing
1. Add/adjust tests for existing failing behavior where practical: terminal status empty assistant text and replay empty failed marker.
2. Implement unconditional `turn_status` write with chosen stable schema: always include `status` and `assistant_text`, where `assistant_text` may be `""`.
3. Move flush before cancellation in `complete_assistant_turn_without_tools`; record cancelled terminal status before returning post-stream cancellation.
4. Audit other post-provider cancellation checks and add narrow terminal-status recording where current turn can abort unfinished.
5. Add abort recovery event kind and provider failure fields.
6. Wire provider/parser unsafe progress and reasoning-delta observation into recovery persistence.
7. Extend replay builder and recovery summary output, including recovery-only turns with no provider-visible assistant/tool items.
8. Run targeted tests, then full verification.

## Risks / Mitigations
- Risk: New JSONL event type changes session format. Mitigation: add parse/as_str/is_local_only tests in `src/sessions/mod.rs`; replay unknown legacy events remains tolerant.
- Risk: Provider sees unsafe partial tool protocol. Mitigation: recovery event becomes user summary only; structured replay remains complete call/result pairs only.
- Risk: Duplicate assistant text from both chunks and `turn_status.assistant_text`. Mitigation: replay only uses `assistant_text` fallback when no assistant chunks are pending/current.
- Risk: Persistence failure during abort still loses marker. Mitigation: retain `warn_once` incomplete marker behavior and diagnostics.
- Risk: Overlarge recovery summaries bloat context. Mitigation: reuse existing replay recovery char limits and truncation/redaction helpers.

## Verification Commands
```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```

## Implementation Readiness
Ready after plan review. Scope is surgical: session persistence, provider failure metadata, replay handling, focused tests only.
