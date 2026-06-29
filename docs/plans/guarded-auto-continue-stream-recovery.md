# Guarded Auto-Continue Stream Recovery

## Objective
Plan one-time automatic `Continue` recovery when provider stream times out after partial assistant output, without hiding failure or replaying unsafe tool state.

## Documentation
- PRD: skipped. Bugfix/reliability behavior for existing stream/continue flow; no new user-facing surface beyond visible diagnostic/user transcript entry.
- ADR: skipped. Uses existing blocking provider loop, session JSONL, replay, and output events; no architecture or dependency change.
- RFC: skipped. One obvious guarded implementation path; no API/protocol commitment beyond existing session event tolerance.

## Observed Code Paths
- `src/providers/openai_stream.rs`: semantic-progress timeout emits `ProviderError::stream_terminal("provider stream no semantic progress before timeout")`; after prior semantic progress `incomplete_stream_error` wraps as `stream_failed_incomplete(...)`.
- `src/agent/provider_stream.rs`: collects streamed deltas/tool calls and currently records failed/cancelled `TurnStatus` inside stream error path.
- `src/agent/mod.rs`: main turn loop builds request from `base_conversation + turn_state.request_items_slice()`; manual continuation already works by appending user-like provider-visible items.
- `src/agent/turn_state.rs`: has pending assistant replay buffer and flushes before response items; needs explicit method for auto `Continue` insertion.
- `src/context/replay.rs` and `src/context/tests/replay.rs`: replay already preserves user messages and partial failed assistant text via `TurnStatus` when persisted.

## Implementation Tasks

### 1. Add typed stream recovery eligibility signal
- What: expose narrow helper(s) and stream attempt metadata for detecting only text-visible incomplete semantic-progress timeout with no hidden tool progress.
- Where: `src/providers/error.rs`, `src/providers/stream.rs`, `src/providers/openai_stream.rs`, maybe provider stream tests.
- Why: recovery must not key off arbitrary retryable/transport failures or blindly continue over uncommitted tool-call argument progress.
- Acceptance criteria:
  - Agent can ask whether error is `StreamFailedIncomplete` caused by `provider stream no semantic progress before timeout`.
  - Stream parsing/attempt result exposes whether any tool-call progress occurred, including pending Chat Completions `delta.tool_calls` / argument deltas that have not yet emitted `ToolCall` or function-call `ResponseItem`.
  - Non-timeout incomplete EOF/transport failures stay ineligible.
- Guardrails:
  - Do not add dependency.
  - Do not make provider abstraction async or broad.
  - Keep provider-specific message detection behind provider error helper, not scattered call-site text scans.
  - Prefer a small boolean such as `saw_tool_progress`/`unsafe_recovery_progress`; do not expose parser internals upward.
- Verification: `cargo test stream` covers eligible text timeout vs ineligible partial reset/HTTP status/hidden tool-call argument progress.

### 2. Return recoverable stream failure without immediately committing final failure
- What: refactor `collect_provider_events` to return enough failure state for caller to decide recovery before terminal `failed` persistence.
- Where: `src/agent/provider_stream.rs`, call site in `src/agent/mod.rs`.
- Why: current error path flushes partial chunks then records `TurnStatus status=failed`; auto recovery must flush partial assistant replay but avoid persisting failed turn before retry.
- Acceptance criteria:
  - On stream error, assistant chunk batch is flushed before return.
  - Failure object includes: source error, partial assistant text exists, any emitted `ToolCall` observed, any function-call `ResponseItem` observed, any hidden parser tool progress observed, cancelled flag.
  - Terminal status `failed|cancelled` is recorded only by caller after recovery decision; if retry succeeds no `failed` status exists for first failed stream.
- Guardrails:
  - Preserve cancellation status behavior: cancellations do not auto-continue and still persist `cancelled` when assistant text exists.
  - Preserve session persistence warning behavior for failed assistant chunk flush.
  - Do not change successful stream result shape beyond needed internal signatures.
- Verification: focused unit/integration test with fake provider proving first eligible failure does not append `TurnStatus failed` when retry succeeds.

### 3. Add `AgentTurnState` synthetic user continuation method
- What: add a method that flushes pending assistant replay, appends `ChatMessage::user("Continue")`, and marks enough state for next provider request.
- Where: `src/agent/turn_state.rs`.
- Why: retry request must include partial assistant text followed by visible/provider-visible user `Continue` in correct order.
- Acceptance criteria:
  - `request_items_slice()` after method contains assistant partial message before user `Continue`.
  - Existing manual Continue behavior unchanged.
  - No function-call/tool result state fabricated.
- Guardrails:
  - Keep text exactly `Continue` unless product owner asks otherwise.
  - Method must not clear `current_assistant_segment`; final output should include both partial and continuation output.
  - Do not touch tool duplicate suppression except via existing state.
- Verification: add `turn_state` unit test for ordering.

### 4. Insert guarded one-time recovery in main turn loop
- What: in `run_print_with_tools_streaming_output_inner`, catch stream failure; if eligible and `auto_continue_used == false`, append synthetic continuation and continue loop.
- Where: `src/agent/mod.rs` around `collect_provider_turn(...)`.
- Why: retry must rebuild provider request from updated turn state using existing request construction and blocking stream path.
- Eligibility checks:
  - Error helper says incomplete semantic-progress timeout.
  - Partial assistant text exists (`state.output.text.trim()` or failure flag).
  - No observed `ToolCall`, no function-call `ResponseItem`, and no hidden parser tool-call progress in failed stream.
  - Not cancelled.
  - `auto_continue_used == false` for this user turn.
- Recovery actions, in order:
  1. Flush assistant chunk batch.
  2. Flush pending assistant replay via `AgentTurnState` method.
  3. Persist synthetic `SessionEventKind::UserInput` with payload `{"text":"Continue","auto_recovery":true,"reason":"incomplete_semantic_progress_timeout"}`.
  4. Emit `OutputEvent::UserPrompt { text: "Continue" }` and `OutputEvent::Diagnostic { level:"info", message:"Provider stream timed out after partial response; auto-continuing once." }`.
  5. Set `auto_continue_used = true`.
  6. `continue` loop, letting existing request builder send base + turn items.
- Retry failure behavior:
  - If retry is ineligible or fails after auto-continue, record one final `TurnStatus status=failed` with current assistant text, then return original/current error as appropriate.
- Guardrails:
  - Do not recover after any tool call/function-call evidence, including provider parser tool-call progress that has not emitted a completed tool call yet.
  - Do not recover more than once per user turn, including after tool iterations.
  - Do not call hooks for partial failed assistant before recovery; call normal assistant hooks only after final completion.
  - Do not alter manual steering or manual Continue paths.
- Verification: fake provider integration tests without network.

### 5. Preserve transcript/replay visibility
- What: ensure synthetic `Continue` is visible in live output and session replay.
- Where: `src/context/replay.rs`, `src/context/tests/replay.rs`; `src/output.rs` only if existing `OutputEvent::UserPrompt` display is insufficient for rich/TUI.
- Why: users must see auto recovery happened; future replay must include actual provider-visible `Continue` inside same active turn instead of splitting/dropping partial state.
- Acceptance criteria:
  - Session JSONL contains initial user, assistant chunks, synthetic user `Continue` with metadata, final assistant output or one final failed status.
  - `ConversationReplayBuilder::user_input_continues_active_turn` treats `payload.auto_recovery == true` with reason `incomplete_semantic_progress_timeout` as active-turn continuation, similar to steering continuation but not requiring `STEERING_HEADER`.
  - Replay yields user prompt, assistant partial, user `Continue`, then recovered assistant continuation for successful case.
  - Plain CLI shows diagnostic at minimum; rich/TUI transcript shows user `Continue` where supported.
- Guardrails:
  - Do not treat arbitrary `UserInput` metadata as continuation; require exact bool + reason guard and active provider activity checks.
  - Do not make replay provider-visible metadata; only `text` becomes provider message.
  - Redaction stays existing event append behavior.
- Verification: add replay test constructing events with `auto_recovery` metadata; assert same active-turn order and no dropped/split partial turn diagnostics.

### 6. Tests
- What: add smallest credential-free tests.
- Where:
  - `src/providers/openai_stream.rs` or `src/providers/error.rs`: semantic timeout eligibility helper tests.
  - `src/agent/turn_state.rs`: partial assistant then auto `Continue` ordering.
  - `src/agent/mod.rs` tests: scripted provider fails once with eligible partial timeout then succeeds; no tool-call recovery; one-retry cap.
  - `src/context/tests/replay.rs`: synthetic `Continue` metadata replays as user message in order.
- Why: feature crosses provider error typing, turn state, session persistence, and replay.
- Acceptance criteria:
  - Eligible test: first stream emits partial text then timeout error; second request includes assistant partial + user `Continue`; output completes; session has no failed status before retry.
  - Tool guard test: same error after emitted `ToolCall`, function-call `ResponseItem`, or hidden Chat Completions tool-call argument progress does not auto-continue and records one failed status.
  - Retry cap test: second eligible failure records one final failed status and stops.
  - Replay test: `auto_recovery=true` + exact reason continues active turn and preserves `user -> assistant partial -> user Continue -> assistant final` order; arbitrary metadata or normal `Continue` does not bypass existing turn rules.
- Guardrails:
  - Use fake providers/transports; no credentials/network.
  - No new test framework.
  - Keep tests names containing `stream` / `replay` so requested commands select them.
- Verification commands:
  - `cargo fmt --check`
  - `cargo test stream`
  - `cargo test replay`
  - `cargo check`

## Risks / Unknowns
- Observed: `collect_provider_events` currently records terminal failed status too early for recovery. Must move terminal status responsibility to caller or add defer knob.
- Inferred: `StreamParseOutcome.semantic_progress` includes non-text progress; implementation must distinguish text-visible progress from tool-call progress before auto-continue.
- Inferred: `OutputEvent::UserPrompt` may not render in plain mode by design; diagnostic covers visible CLI status, while session/replay carries user role.

- Unknown: TUI may attach metadata/display differently; avoid schema expansion unless existing state supports it cleanly.

## Ready For Implementation
YES

