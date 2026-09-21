# Agent Quality Audit Fixes Plan

## Objective

Repair two verified `src/agent/` Rust quality findings while preserving provider/session/tool ordering invariants and passing full Rust verification.

- C1 high severity: bound Print-mode session-title join so title generation network I/O cannot hang turn completion or guard drop.
- W2 medium severity: reduce `run_print_with_tools_streaming_output_inner` complexity by extracting focused private helpers without behavior change.

## Evidence Snapshot

- **Observed:** `src/agent/mod.rs::finish_title_generation_for_mode` currently calls `handle.join()` unconditionally for `InvocationMode::Print`.
- **Observed:** Same function already avoids blocking for `Shell`, `MissionControl`, and `Subagent` by joining only when `JoinHandle::is_finished()` is true.
- **Observed:** `TitleGenerationGuard::finish()` uses `finish_title_generation_for_mode`; `Drop` calls `finish()` unless cancellation is already set.
- **Observed:** `run_print_with_tools_streaming_output_inner` owns prompt expansion, replay, persistence, title guard setup/finish, hook phases, provider stream collection, tool lifecycle, steering injection, cancellation, context usage, and completion.
- **Observed:** Required repo guidance read: `AGENTS_CUSTOM.MD`, `src/AGENTS.md`, `src/agent/AGENTS.md`, `docs/AGENTS.md`.
- **Inferred:** C1 is liveness/correctness. Repair first so later refactor keeps fixed behavior.
- **Inferred:** W2 is pure maintainability. Helpers must preserve exact sequence around persistence, stream collection, assistant flushing, tool lifecycle, hooks, steering, cancellation, and title guard lifetime.

## Documentation Decisions

- PRD: skipped. Findings are bugfix/refactor restoring/internalizing existing behavior, no new user-facing feature.
- RFC: skipped. One obvious path: adopt existing `is_finished()` bounded-title pattern and extract private helpers.
- ADR: skipped. No new subsystem, dependency, persistence schema, public API, async runtime, provider contract, or architecture boundary.

## Critical Ordering Invariants

Implementation must preserve:

1. Persist user input before provider run.
2. Provider item order: system/replay/user, assistant/function_call, function_result, continuation.
3. Assistant delta flush before tool lifecycle output.
4. Persist tool call before tool result.
5. Cancellation checks before stream, between tool calls, before continuation, before completion.
6. Stream delta sink acceptance before internal/session state advancement, per `AGENTS_CUSTOM.MD`.
7. Session replay remains structured; malformed diagnostics report shape, never corrupted content.
8. Provider-visible payload excludes display metadata, hook internals, hidden reasoning, previews, and TUI state.

## Ordered Repair Tasks

### Task 1 — Preflight exact code/test surface

- **What:** Re-read current `src/agent/` code around title generation, turn loop, helper modules, and agent tests before editing.
- **Where:**
  - `src/agent/mod.rs`
  - `src/agent/provider_stream.rs`
  - `src/agent/tool_lifecycle.rs`
  - `src/agent/turn_state.rs`
  - `src/agent/session_persistence.rs`
  - `src/agent/tests/`
- **Why:** Establish current sequencing before refactor so C1 fix and W2 extraction do not reorder provider-visible or persisted events.
- **Acceptance criteria:**
  - Implementer identifies current title-join function and all `TitleGenerationGuard::finish()` call sites.
  - Implementer identifies loop phases: preflight setup, context usage, provider stream collection, reasoning hooks, final assistant completion, tool turn preparation, tool lifecycle, steering injection.
  - No production code edited before this read.
- **Guardrails:**
  - Do not edit generated `AGENTS.md` files.
  - Do not change public types: `AgentSession`, `AgentRunOutput`, `AgentOutputSink`.
  - Do not introduce async or new dependency.
- **Verification:**
  - `grep`/search evidence or implementation notes for: `finish_title_generation_for_mode`, `TitleGenerationGuard`, `run_print_with_tools_streaming_output_inner`, `collect_provider_events`, `run_tool_lifecycle`, `inject_steering_update_at_tool_boundary`.

### Task 2 — Fix C1 with existing bounded join pattern

- **What:** Make Print-mode title completion non-blocking unless title thread has already finished. Prefer a tiny private helper such as `join_title_if_finished(&mut Option<JoinHandle<()>>) -> bool` used by all modes, or update Print branch to mirror existing `is_finished()` guard exactly.
- **Where:**
  - `src/agent/mod.rs::finish_title_generation_for_mode`
  - `src/agent/mod.rs::TitleGenerationGuard`
- **Why:** Prevent normal success path and guard drop from hanging forever on `sessions::titles` provider network I/O.
- **Acceptance criteria:**
  - Print mode never calls `JoinHandle::join()` unless `handle.is_finished()` is true.
  - Shell, MissionControl, and Subagent behavior remains semantically unchanged.
  - Completed title thread is still joined and cleaned up.
  - Print mode unfinished title thread is detached without blocking.
  - Shell, MissionControl, and Subagent unfinished-handle behavior remains semantically unchanged: return promptly and keep the handle for possible later finished join.
- **Guardrails:**
  - No busy waiting, sleeps, polling loops, channels, async runtime, or timeout thread.
  - No provider/session title API changes unless tests prove unavoidable.
  - Do not change title prompt generation semantics.
- **Verification:**
  - Add focused unit tests in `src/agent/mod.rs` test area or `src/agent/tests/`:
    - Print mode with already-finished handle joins and clears handle.
    - Print mode with unfinished handle returns promptly and clears/detaches handle.
    - Shell/MissionControl/Subagent with unfinished handle still return promptly and preserve current handle-retention behavior.
  - Targeted command: `cargo test title_generation -- --nocapture` or exact test filter chosen during implementation.

### Task 3 — Add C1 regression test for guard finish/drop liveness

- **What:** Cover both explicit `finish()` and `Drop` paths with a blocked background thread controlled by a test channel.
- **Where:**
  - `src/agent/mod.rs` test module or `src/agent/tests/*`
- **Why:** C1 exists because both normal success path (`title_guard.finish()`) and non-canceled drop can call the same unbounded join.
- **Acceptance criteria:**
  - Test proves explicit `TitleGenerationGuard::finish()` in Print mode returns within a small local bound while thread is blocked.
  - Test proves dropping non-canceled `TitleGenerationGuard` in Print mode returns within a small local bound while thread is blocked.
  - Test releases blocked thread after assertion so test process does not leak long-lived work.
- **Guardrails:**
  - Keep timing bound generous enough for CI noise but tight enough to catch unbounded join, e.g. assert elapsed `< 200ms` around code that should be O(1).
  - Do not require network or provider credentials.
  - Do not use sleeps to make correctness depend on scheduler timing except optional short readiness synchronization before measuring.
- **Verification:**
  - Targeted command: exact new test names with `cargo test <name> -- --nocapture`.

### Task 4 — Establish W2 refactor safety net before extraction

- **What:** Run existing targeted agent tests before structural extraction and identify tests that cover ordering invariants.
- **Where:**
  - `src/agent/tests/`
  - inline tests under `src/agent/*.rs`
- **Why:** W2 is pure refactor; behavior must be pinned before moving code.
- **Acceptance criteria:**
  - Implementer records targeted tests for cancellation, replay/order, tool lifecycle, hooks, steering, and title generation.
  - Any missing critical invariant gets one focused regression test before extraction.
  - Existing tests are not modified to fit refactor.
- **Guardrails:**
  - Do not rewrite tests broadly.
  - Do not snapshot unstable timing/output.
  - Do not weaken assertions around ordering or persistence.
- **Verification:**
  - Run focused filters discovered during implementation, plus at minimum: `cargo test agent -- --nocapture` if output remains manageable; otherwise exact narrower filters.

### Task 5 — Extract setup helpers without changing provider-visible input

- **What:** Move pre-loop setup blocks into private helpers while preserving exact side-effect order.
- **Where:**
  - `src/agent/mod.rs::run_print_with_tools_streaming_output_inner`
  - private helper functions/structs in `src/agent/mod.rs` only unless extraction clearly belongs in existing `session_persistence`, `provider_stream`, or `turn_state` modules.
- **Why:** Reduce main method to orchestration and isolate setup responsibilities.
- **Suggested extractions:**
  - `effective_prompt_for_run(...)` for prompt context expansion decision.
  - `prepare_initial_request_context(...)` for initial conversation, base conversation, prompt cache key, initial request, projection cache.
  - `record_initial_user_input_and_cache(...)` for context cache warning + required user input persistence.
  - `start_title_generation_guard(...)` for metadata check, job prompt override, spawn, guard creation.
  - `emit_initial_user_prompt_and_replay_diagnostics(...)` for sink user prompt and replay diagnostics.
  - `build_hook_context(...)` for `HookContextMetadata` construction.
- **Acceptance criteria:**
  - Required user input persistence still happens after effective prompt is known and before provider stream.
  - Initial context cache behavior and warning path unchanged.
  - Title guard is created after user input persistence and before initial user prompt/replay diagnostics, matching current lifetime.
  - Output sink still receives raw `run.prompt` for `OutputEvent::UserPrompt`, not expanded provider prompt.
  - Helper names describe one responsibility each.
- **Guardrails:**
  - Keep helpers private.
  - Avoid new generic abstraction or trait.
  - Do not move provider request construction into CLI or runner.
  - Do not change context cache key/session-id behavior.
- **Verification:**
  - Focused tests from Task 4 still pass after this extraction.

### Task 6 — Extract loop-phase helpers preserving cancellation and ordering

- **What:** Split the `loop` body into focused private helpers that each represent one phase and return enough state for the orchestrator to decide continue/break.
- **Where:**
  - `src/agent/mod.rs::run_print_with_tools_streaming_output_inner`
  - existing `src/agent/provider_stream.rs`, `tool_lifecycle.rs`, `turn_state.rs` only if moving code to existing owner reduces arguments without changing contracts.
- **Why:** Main turn loop should read as orchestration: check cancellation, build request/emit context usage, collect stream, run hooks, complete or run tools, inject steering, repeat.
- **Suggested extractions:**
  - `build_turn_request_and_emit_context_usage(...)`
  - `collect_provider_turn(...)` thin wrapper around `collect_provider_events` if it reduces argument noise.
  - `run_reasoning_message_hooks(...)`
  - `complete_assistant_turn_without_tools(...) -> anyhow::Result<TurnCompletion>`
  - `prepare_tool_turn_assistant_complete(...) -> Option<String>`
  - `run_tool_turn_and_maybe_emit_assistant_complete(...)`
  - Keep existing `inject_steering_update_at_tool_boundary(...)` as continuation-boundary injection.
- **Acceptance criteria:**
  - Main method is reduced to orchestration only: setup, loop phase calls, title finish, return output.
  - Cancellation checks remain before provider stream, after reasoning hooks, before final completion, after tool lifecycle, and before continuation/steering injection.
  - Assistant chunk flush still occurs before tool lifecycle output for tool turns.
  - Final assistant completion still flushes assistant chunk batch before `OutputEvent::AssistantComplete` and `AssistantOutput` persistence.
  - Hook policy failure still returns `HookPolicyError` immediately after recording hook context items.
  - Steering diagnostic still emits only when no continuation boundary exists.
  - `herdr_turn.done()` still happens only on successful no-tool completion before loop break.
- **Guardrails:**
  - Do not alter `ProviderEventCollector` delta ordering.
  - Do not append provider context items outside sanctioned `turn_state`/tool lifecycle path.
  - Do not persist tool results outside `tool_lifecycle`.
  - Do not add public API or module exports for helper visibility.
- **Verification:**
  - Run focused ordering/hook/tool/cancellation tests from Task 4 after each coherent extraction chunk.

### Task 7 — Re-read changed files and remove dead code

- **What:** Re-read all touched files, then remove unused imports, unused helpers, duplicated branches, or dead code created by extraction.
- **Where:**
  - `src/agent/mod.rs`
  - any touched `src/agent/tests/*`
- **Why:** Project rules require no dead imports/exports/props before completion; refactors often leave local dead code.
- **Acceptance criteria:**
  - No unused imports/functions/helpers remain.
  - Helper visibility is narrowest possible.
  - No `#[allow(dead_code)]` or broad clippy allows added.
  - No unrelated cleanup outside `src/agent/`.
- **Guardrails:**
  - Do not chase unrelated warnings outside touched scope unless build fails due to this change.
  - Do not edit generated docs.
- **Verification:**
  - `cargo check`
  - `cargo clippy -- -D warnings`

### Task 8 — Full verification and final evidence

- **What:** Run required focused and full verification after C1 and W2 are complete.
- **Where:** repo root.
- **Why:** Acceptance requires full suite and lint success with ordering invariants preserved.
- **Acceptance criteria:**
  - Formatting, check, full tests, and clippy pass.
  - New C1 tests pass.
  - Existing agent tests pass without modification for refactor convenience.
  - Worktree contains only intended code/test changes plus this plan if plan remains in implementation branch.
- **Guardrails:**
  - Use `cargo test --quiet` for full suite per `AGENTS_CUSTOM.MD` to avoid bounded-output broken pipe.
  - Do not hide failed or skipped commands.
  - Do not commit/push unless separately requested.
- **Verification commands:**
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test <new_title_generation_test_filter> -- --nocapture`
  - `cargo test agent -- --nocapture` or exact focused agent filters if broad filter is too noisy
  - `cargo test --quiet`
  - `cargo clippy -- -D warnings`
  - `git diff --check`
  - `git status --short --branch`

## Risk Assessment

- **C1 detached thread risk:** Unfinished title thread may continue briefly after turn completion. This already matches Shell/MissionControl/Subagent bounded behavior; acceptable because title generation is best-effort background work.
- **C1 test timing risk:** Wall-clock assertion can be flaky if too tight. Use generous bound and channel synchronization so measured section contains only `finish()`/drop.
- **W2 reordering risk:** Highest risk is moving flush/persistence/hook/cancellation calls across boundaries. Mitigate by extracting one phase at a time and running focused tests between chunks.
- **W2 argument-bloat risk:** Helper extraction may create many parameters. Use one small private state struct only if it reduces noise without hiding ordering; do not create public abstractions.
- **Provider payload risk:** Setup extraction can accidentally persist/display raw vs expanded prompt differently. Preserve current semantics exactly.
- **Cancellation risk:** Helper returns must not skip checks before stream, between hooks/tool work, before continuation, or before completion.

## Completion Checklist

- C1 Print-mode join bounded by `is_finished()`; no unconditional Print `join()` remains.
- C1 explicit finish/drop liveness tests added and passing.
- Shell/MissionControl/Subagent title behavior unchanged.
- `run_print_with_tools_streaming_output_inner` reads as orchestration with focused private helpers.
- Ordering invariants listed above preserved by code and tests.
- No public API changes.
- No async runtime or dependency added.
- No dead imports, unused helpers, or broad allow attributes.
- `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings` pass.
