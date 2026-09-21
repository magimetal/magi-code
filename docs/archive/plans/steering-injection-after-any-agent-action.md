# Implementation Plan: Steering Injection After Any Agent Action

## Objective

Change Mission Control steering so pending steering is injected after next agent action, whether action is tool lifecycle completion or text-only assistant response. Text-only response with pending steering must inject steering and continue same run loop. Turn ends only when provider returns no tool calls and no steering is pending.

## Observed Current State

- `src/agent/mod.rs` run loop breaks immediately after `complete_assistant_turn_without_tools(...)` when `stream_result.tool_calls.is_empty()`.
- `complete_assistant_turn_without_tools(...)` currently flushes chunks, emits `OutputEvent::AssistantComplete`, records `AssistantOutput`, runs `AfterAssistant` hooks, then clears pending steering and emits `Steering not injected; no continuation boundary`.
- `inject_steering_update_at_tool_boundary(...)` drains collapsed steering, persists it as `SessionEventKind::UserInput`, emits `OutputEvent::UserPrompt`, and appends `ChatMessage::user` to provider context.
- `src/context/replay.rs` uses `STEERING_HEADER` to keep steering `UserInput` records inside active replay turns only when no completed assistant/provider success marker has happened.
- `docs/prd/0062-real-time-message-steering-mission-control-tui.md` explicitly says final-assistant continuation is deferred and not-injected diagnostics are expected.

## Inferred Desired State

- Tool path remains same: inject after `run_tool_turn_and_maybe_emit_assistant_complete(...)`, before next provider request.
- Text-only path changes: complete assistant action first, then attempt steering injection, then `continue` if injected or `break` if not.
- Existing steering queue drain gives termination guarantee: once text-only steering is injected, queue is empty unless user adds new steering while continuation runs.
- `AssistantComplete` and `AfterAssistant` should still fire for text-only response before continuing because text response is a real assistant action visible to user/session/hooks. Suppressing it would make hook/event behavior inconsistent with emitted text.

## Implementation Tasks

### 1. Rename and reuse steering injection helper for all continuation boundaries

- **What:** Rename `inject_steering_update_at_tool_boundary(...)` to `inject_steering_update_at_continuation_boundary(...)` or `inject_steering_update_after_action(...)`; keep body unchanged.
- **Where:** `src/agent/mod.rs`, helper near lines 62-95 and existing tool-boundary call in main loop.
- **Why:** Helper no longer belongs only to tool boundary; shared name reduces future double-injection confusion.
- **Acceptance criteria:** One helper drains/persists/emits/appends steering. Existing tool path calls renamed helper once after tool lifecycle.
- **Guardrails:** Do not change `AgentSteering` cap, collapse format, `STEERING_HEADER`, or queue semantics.
- **Verification:** `cargo fmt --check`; focused compile via `cargo check`.

Before sketch:

```rust
inject_steering_update_at_tool_boundary(...)?;
```

After sketch:

```rust
inject_steering_update_at_continuation_boundary(...)?;
```

### 2. Change text-only branch to inject then continue when steering exists

- **What:** In main run loop, replace unconditional `break` after `complete_assistant_turn_without_tools(...)` with injected-state branch.
- **Where:** `src/agent/mod.rs`, run loop around current no-tools branch near lines 768-793.
- **Why:** Pending steering after text-only assistant response must become provider-visible input and trigger another provider request.
- **Acceptance criteria:** If no tools and steering helper returns `true`, loop calls `continue`; if helper returns `false`, loop calls `break`.
- **Guardrails:** Do not call steering helper before assistant completion/hooks. Do not inject twice in tool-call path.
- **Verification:** Add test showing provider receives second request after text-only first response plus queued steering.

Before sketch:

```rust
if stream_result.tool_calls.is_empty() {
    self.complete_assistant_turn_without_tools(
        &mut state,
        &mut run,
        steering.as_ref(),
        &cancellation,
    )?;
    break;
}
```

After sketch:

```rust
if stream_result.tool_calls.is_empty() {
    self.complete_assistant_turn_without_tools(
        &mut state,
        &mut run,
        &cancellation,
    )?;
    cancellation.check()?;
    if state.turn_state.finish_text_action_for_continuation() {
        if inject_steering_update_at_continuation_boundary(
            steering.as_ref(),
            &mut state.turn_state,
            &state.session_persistence,
            &mut run.output_sink,
        )? {
            continue;
        }
        state.turn_state.undo_text_action_continuation_boundary_if_needed();
    }
    state.herdr_turn.done();
    break;
}
```

Implementation may avoid `undo_*` by first checking `steering.as_ref().is_some_and(|s| s.pending_count() > 0)` before finalizing text action, then draining immediately. Preferred simpler shape: if steering pending, finalize text action, inject, continue; else mark done and break.

### 2a. Finalize text-only assistant action before appending steering

- **What:** Add a text-action boundary method to `AgentTurnState` that flushes pending assistant replay into provider-visible turn items, clears per-action assistant segment/replay state after completion persistence, sets separator for next assistant segment, and advances iteration if hook/message IDs use action boundaries.
- **Where:** `src/agent/turn_state.rs`; call from `src/agent/mod.rs` no-tools branch after `complete_assistant_turn_without_tools(...)` and before steering helper.
- **Why:** Steering user message must appear after completed assistant text in the next provider request. Without this, helper appends user steering while first assistant text may still be only buffered in `current_assistant_replay_pending`, producing wrong provider order or duplicated cumulative assistant text later.
- **Acceptance criteria:** Second provider request order is `user(initial)` -> `assistant(first text-only response)` -> `user(STEERING_HEADER...)`; later assistant completion/session output records only continuation response text, not duplicated `first + continuation` text.
- **Guardrails:** Keep `AgentRunOutput.text` final-return behavior intentional. If final API output should remain cumulative, reset only turn-state segment/replay, not returned output; if `complete_assistant_turn_without_tools` uses `state.output.text`, refactor it to use current action text from `turn_state.assistant_segment()` for session output/hooks.
- **Verification:** Add `AgentTurnState` unit test: `push_assistant_delta("first")`, finish text boundary, append steering/provider context item, assert items are assistant then user and segment/replay are reset with separator set.

Concrete method sketch:

```rust
pub(super) fn finish_text_action_for_continuation(&mut self) {
    self.flush_pending_assistant_replay();
    self.current_assistant_segment.clear();
    self.current_assistant_replay_pending.clear();
    self.pending_segment_separator = true;
    self.iteration += 1;
}
```

If caller checks steering pending before finishing, no undo method is needed:

```rust
let steering_pending = steering.as_ref().is_some_and(|s| s.pending_count() > 0);
if steering_pending {
    state.turn_state.finish_text_action_for_continuation();
    if inject_steering_update_at_continuation_boundary(...)? {
        continue;
    }
}
state.herdr_turn.done();
break;
```

### 3. Remove steering discard logic from text-only completion

- **What:** Remove `steering: Option<&AgentSteering>` parameter from `complete_assistant_turn_without_tools(...)`; delete `pending_count()/clear()` block and diagnostic emission.
- **Where:** `src/agent/mod.rs`, `complete_assistant_turn_without_tools(...)` near lines 1097-1160 and its only call site.
- **Why:** Steering is no longer discarded at final-looking text boundary; no-continuation diagnostic becomes false.
- **Acceptance criteria:** No code emits `Steering not injected; no continuation boundary`; pending steering is drained only by injection helper or existing cancellation/session reset paths.
- **Guardrails:** Keep `state.herdr_turn.done()` only when turn truly ends. Text-only branch that continues after injection must not mark herdr done prematurely.
- **Verification:** `grep "Steering not injected; no continuation boundary" src tests docs` returns only intentionally preserved revision-history text, or none in source/tests.

Important adjustment:

- Move `state.herdr_turn.done()` out of `complete_assistant_turn_without_tools(...)`.
- Caller marks done only in terminal break path after no steering was injected.
- Audit confirmed `HerdrTurnReporter::done()` emits idle and sets finished; keeping it inside continued text completion reports run done early.

### 4. Preserve AssistantComplete and AfterAssistant semantics on continued text boundary

- **What:** Keep `OutputEvent::AssistantComplete`, `SessionEventKind::AssistantOutput`, assistant chunk flush, and `AfterAssistant` hooks inside `complete_assistant_turn_without_tools(...)` before steering injection.
- **Where:** `src/agent/mod.rs`, same function.
- **Why:** Text-only response is already visible assistant output. Steering occurs after action, so action-complete events/hooks should fire before continuation.
- **Acceptance criteria:** Text-only response before steering appears in transcript/session and hooks still receive it once. Continuation response produces its own assistant completion later.
- **Guardrails:** Do not suppress AssistantComplete just because loop will continue; do not re-run AfterAssistant for same text.
- **Verification:** Add or update output-sink test asserting event order: assistant delta/chunk -> `AssistantComplete` -> `UserPrompt` steering -> next assistant output.

### 5. Add focused agent-loop tests for text-only steering continuation

- **What:** Add tests using existing fake/provider harness in `src/agent` tests.
- **Where:** Existing `src/agent` test module/files that cover steering/tool continuation; if none exists, add narrowly in current test module for `AgentSession`.
- **Why:** Behavior change is loop-level and easy to regress.
- **Acceptance criteria:** Tests cover:
  1. Text-only first provider response plus queued steering causes second provider request.
  2. Second request exact item order is `user(initial)` -> `assistant(first text-only response)` -> `user(STEERING_HEADER...)`.
  3. Queue is drained once; no duplicate steering appears in third/final request.
  4. If no steering is pending after text-only response, loop terminates normally.
  5. No `Diagnostic` with old no-continuation message is emitted.
  6. `AssistantComplete`/`AfterAssistant` text for continuation is not duplicated with first response text.
- **Guardrails:** Do not require real provider credentials or TTY. Keep tests synchronous.
- **Verification:** `cargo test --quiet agent::` or exact focused test path, then full `cargo test --quiet` per repo note.

### 6. Update replay tests and replay logic if needed

- **What:** Add replay test for sequence: initial user -> assistant text output -> steering `UserInput` -> continuation assistant output. Verify replay preserves provider-visible order.
- **Where:** `src/context/tests/replay.rs`; maybe `src/context/replay.rs` `user_input_continues_active_turn(...)`.
- **Why:** New injection point creates steering `UserInput` after `AssistantOutput`, which current replay continuation predicate likely treats as new turn because `saw_completed_assistant` is true.
- **Acceptance criteria:** Replay emits ordered items matching provider view:

```text
user("initial request")
assistant("first text-only answer")
user("Steering update ...")
assistant("continuation answer")
```

- **Guardrails:** Do not make arbitrary normal user input continue completed turns. Only `STEERING_HEADER` user input should get continuation behavior.
- **Verification:** Focused `cargo test --quiet context::tests::replay::text_only_steering...`.

Likely replay adjustment:

- Current `user_input_continues_active_turn(...)` rejects continuation when `turn.saw_completed_assistant` is true.
- For steering-prefixed input only, allow continuation after completed assistant **if** active turn has provider activity and no provider failure/cancel/incomplete/turn-complete marker.
- Normal user input must still finalize prior turn.
- Ensure committed completed assistant remains replayed before steering; if existing active-turn commit handling would drop/commit too early, adjust minimally with test evidence.

### 7. Update TUI diagnostic expectations

- **What:** Remove or revise UI state/tests that expect not-injected final-boundary diagnostic.
- **Where:**
  - `src/tui/controller/drain.rs`: `DrainResult::steering_not_injected`, `is_steering_not_injected_diagnostic(...)`, and special handling inside `apply_output_event_to_state(...)`.
  - `src/tui/controller/pacing.rs`: `DrainResult::merge(...)` merge of `steering_not_injected`.
  - `src/tui/tests.rs`: diagnostic tests around old message near lines 1775-1790 and related merge tests around the next diagnostic block.
  - Any state/render helpers found by `grep "steering_not_injected\|Steering not injected" src/tui`.
- **Why:** Steering should inject at text boundary now, so old diagnostic no longer represents normal behavior.
- **Acceptance criteria:** No source code has special-case producer/consumer for `Steering not injected; no continuation boundary`. Generic diagnostics still render normally.
- **Guardrails:** Do not remove active-run steering queue UI. Do not widen steering beyond Mission Control.
- **Verification:** `grep "steering_not_injected\|Steering not injected" src/tui src/agent` returns no live code references.

Dead-code check:

- After diagnostic removal, search `steering_not_injected`. If no runtime producer remains and no historical compatibility requirement exists, remove unused fields/render branches/tests.

### 8. Update PRD-0062 and shipped feature docs

- **What:** Update steering docs to remove final-boundary deferral and not-injected guarantee.
- **Where:**
  - `docs/prd/0062-real-time-message-steering-mission-control-tui.md`.
  - `docs/features/mission-control-tui.md` paragraph describing steering injection after completed tool lifecycle and `Steering not injected; no continuation boundary`.
  - `CHANGELOG.md` entry if current release notes still say queued steering reports when it cannot be injected before final completion.
- **Why:** Existing completed PRD and feature doc directly contradict desired behavior.
- **Acceptance criteria:** PRD scope/acceptance/UX/implementation/completion notes and feature docs say steering injects after tool lifecycle or text-only assistant action; no guaranteed final-assistant deferral text remains except revision-history note.
- **Guardrails:** Keep out-of-scope constraints: classic CLI, `--print`, non-TTY, shell, subagents. Do not change PRD status without governance decision.
- **Verification:** `grep "Final-assistant continuation is deferred\|no continuation boundary\|not injected" docs/prd/0062-real-time-message-steering-mission-control-tui.md docs/features/mission-control-tui.md CHANGELOG.md` returns only revision-history/historical mentions if intentionally preserved.

### 9. Full verification

- **What:** Run standard checks.
- **Where:** Repo root.
- **Why:** Behavior crosses agent loop, replay, TUI tests, docs.
- **Acceptance criteria:** All pass:

```bash
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test --quiet
```

- **Guardrails:** Use `cargo test --quiet` for full suite to avoid bounded-output broken pipe noted in `AGENTS_CUSTOM.MD`.
- **Verification:** Command outputs recorded in implementation handoff.

## Termination Guarantee

- Injection helper uses `AgentSteering::drain_collapsed()`, which atomically empties queue.
- Text-only branch continues only when helper returns `true`.
- Next text-only response with no newly queued steering makes helper return `false`, then loop breaks.
- Infinite continuation can only happen if user keeps adding steering between provider responses; that is intended active steering, not loop bug.

## Double-Injection Controls

- Keep exactly one helper call in tool-call path after tool lifecycle.
- Add exactly one helper call in no-tools path after assistant completion.
- Since branches are mutually exclusive on `stream_result.tool_calls.is_empty()`, same provider response cannot hit both injection points.
- Helper drains queue atomically, so repeated calls without new steering return `false`.

## AssistantComplete Decision

Keep `AssistantComplete` and `AfterAssistant` firing before text-boundary steering injection.

Reason: user asked injection after next action. Text-only assistant message is completed action. Events, session persistence, and hooks should reflect that action before steering user input is appended. Suppression would hide real output from hooks/TUI and create inconsistent lifecycle semantics versus tool-call assistant completion.

## Replay Safety Analysis

- Injected steering remains persisted as normal `UserInput` with same `STEERING_HEADER`; provider context receives same `ChatMessage::user` immediately.
- New text-boundary sequence adds completed assistant before steering. Replay must preserve assistant -> steering -> continuation order.
- Current replay predicate likely blocks steering continuation after `AssistantOutput` because `saw_completed_assistant` is true. Implementation must add test first, then minimally adjust predicate for steering-prefixed input only.
- Normal user input after completed assistant must still start new replay turn; existing test `normal_user_input_after_completed_tool_turn_still_starts_new_replay_turn` should remain green.

## Documentation Decision

- PRD: update needed. Existing PRD-0062 says final-assistant continuation deferred and no-boundary diagnostic expected; desired behavior supersedes those statements.
- ADR: skipped. Change stays inside existing TUI steering and agent continuation architecture; no new subsystem, dependency, persistence format, or cross-package contract.
- RFC: skipped. One clear implementation path; no unresolved design alternatives.

## Risks / Mitigations

- **Risk:** `herdr_turn.done()` fires before continued provider request. **Mitigation:** move terminal marking to caller after no steering injected, or verify idempotent semantics before retaining.
- **Risk:** Replay splits text-boundary steering into separate turns. **Mitigation:** add failing replay test and adjust only steering-prefixed continuation predicate.
- **Risk:** Hooks enqueue steering during `AfterAssistant`, causing immediate continuation. **Mitigation:** this is desirable if same `AgentSteering` is pending; document event order and test queue drain after hooks.
- **Risk:** TUI dead state remains for not-injected diagnostic. **Mitigation:** grep and remove unused fields/render branches after diagnostic producer deletion.
- **Risk:** Provider sees repeated assistant accumulated text or misses first assistant message. **Mitigation:** add text-action boundary in `AgentTurnState`; test exact second request order and non-duplicated completion/hook text.

## Out Of Scope

- Subagent steering.
- Classic CLI, `--print`, non-TTY, or `src/shell/` behavior.
- Queue cap or collapsed message format changes.
- Async/runtime architecture changes.
- Rewriting running tool arguments/results or already-sent provider requests.
