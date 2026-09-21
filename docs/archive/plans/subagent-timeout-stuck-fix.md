# Subagent Timeout Stuck Fix Implementation Plan

## Objective

Prevent `parallel_subagents` from hanging indefinitely when a child subagent completes a tool call, persists/emits its tool result, then stalls while waiting for provider continuation. Preserve existing child session/tool-result persistence and return a structured `parallel_subagents` tool result with the stalled child marked failed.

## Evidence Snapshot

- **Observed:** Parent session `/Users/magimetal/.mc/sessions/b0b187a7-7931-4806-852e-583ae7227ccf.jsonl` contains a second `parallel_subagents` `tool_call` (`call_HZYRA6WU2XdE83UeqOMV4ekw`) with no matching parent `tool_result` after dispatch.
- **Observed:** Child session `/Users/magimetal/.mc/sessions/subagents/c2989d6a-56e5-45ec-8f4a-440d71e9404a.jsonl` contains successful `bash` `tool_result` records with `timed_out:false`, including `call_95BfGDI3U7LgRMoyVnzKo9Ef` for `mkdir -p .agents/skills/ratatui-tachyonfx-tui-effects`, before later provider continuation stalled.
- **Observed:** `src/subagents/mod.rs::SubagentScheduler::run` spawns worker threads and then blocks on `JoinHandle::join()` for every worker. If one worker is stuck inside `run_one_subagent`, parent `dispatch_parallel_subagents` never returns a `ToolResult`.
- **Observed:** `src/subagents/mod.rs::run_one_subagent` calls `AgentSession::run_print_with_tools_streaming_output_cancellable`, so a child can persist a tool result through `src/agent/tool_lifecycle.rs` and then block on the next provider request in `src/agent.rs` loop.
- **Observed:** Project runtime is blocking/synchronous. Existing provider and shell code already use recv/idle timeout patterns instead of unsafe thread killing.

## Scope

In scope:
- Internal subagent scheduler watchdog/timeout handling.
- Cooperative cancellation for timed-out child runs.
- Regression tests using mocked providers and real in-process tool lifecycle.
- Minimal supporting changes in `src/cancellation.rs` only if needed to create linked local cancellation for subagents.

Out of scope:
- Async runtime introduction.
- Killing Rust threads or OS processes for provider stalls.
- Widening tool/cwd safety, subagent nesting, or concurrency limits.
- Changing `bash` timeout semantics.
- PRD/ADR work.
- Broad provider transport redesign.

## Implementation Tasks

### 1. Add deterministic regression coverage for a stalled child after a completed bash tool result

- **What:** Add a focused test that reproduces the hang without real network by using a mock provider: first child provider request emits a `bash` tool call and `Done`; second request sees the tool result in `ProviderRequest::tool_results()` and then stalls longer than the subagent watchdog without producing events.
- **References:** `src/subagents/mod.rs` test module; `src/agent.rs::run_print_with_tools_streaming_output_inner`; `src/agent/tool_lifecycle.rs::run_tool_lifecycle`; existing test helpers `config(...)`, `CountingProvider`, `WritingProvider`.
- **Acceptance criteria:**
  - Test would hang/fail against current `JoinHandle::join()` scheduler behavior unless guarded by a short test timeout/watchdog.
  - After implementation, `run_parallel_subagents(...)` returns instead of hanging.
  - Returned `ParallelSubagentsOutput` has `summary.total == 1`, `summary.failed == 1`, `results[0].status == Failed`, and error text containing a stable phrase such as `subagent stalled` or `subagent idle timeout`.
  - Child session file still contains the `bash` `tool_result` with `success:true` and `timed_out:false`, proving tool result persistence survived the timeout path.
  - Parent-level dispatch test, if added through `dispatch_parallel_subagents`, returns `ToolResult { success:false, content:<structured JSON> }`, not an unstructured scheduler error.
- **Guardrails:**
  - Do not use real provider credentials, network, or wall-clock sleeps longer than needed for test determinism.
  - Do not assert on encrypted provider internals or hidden reasoning.
  - Do not make test depend on exact UUID/session filename beyond checking returned/known session path exists when available.
- **Verification:**
  - Targeted first: `cargo test subagent_stalled_after_bash_tool_result_returns_failed_result`
  - Related: `cargo test subagents::tests::`

### 2. Replace blocking worker joins with parent-owned receive loop and per-task completion events

- **What:** Refactor `SubagentScheduler` so parent does not wait indefinitely on `JoinHandle::join()`. Spawn at most one bounded thread per active task, have each thread send a completion event over a bounded channel, and let the parent scheduler wait with `recv_timeout` while tracking active task progress.
- **References:** `src/subagents/mod.rs::SubagentScheduler::run`; `spawn_worker`; `run_worker`; `PreparedSubagentTask`; `SharedTaskQueue`; `SharedTaskResults`.
- **Acceptance criteria:**
  - Scheduler still respects `concurrency` (`1..=4`) and preserves output ordering by task index.
  - A completed task stores exactly one `SubagentTaskResult` in its original slot.
  - Panic in a task thread becomes a failed task result or scheduler error with `subagent worker panicked`; no indefinite join.
  - Parent loop uses a timeout-capable receive primitive (`std::sync::mpsc::Receiver::recv_timeout` or existing equivalent pattern), not blocking `join()`.
  - Dropping a timed-out task handle does not allow that stalled worker to dequeue additional tasks.
- **Guardrails:**
  - Keep maximum spawned work bounded by existing `MAX_SUBAGENT_TASKS` and requested concurrency.
  - Do not introduce async/Tokio.
  - Do not use unsafe thread cancellation.
  - Do not change task id format (`g1`, `g2`, ...), result JSON shape, concurrency validation, cwd validation, identity profile behavior, or nesting cap.
- **Verification:**
  - Existing order/concurrency tests still pass: `cargo test scheduler_preserves_order_and_isolates_failures`
  - Existing cancellation and nesting tests still pass: `cargo test parent_cancellation_reaches_child_agent_run nested_parallel_subagents_tool_call_is_rejected`

### 3. Add child progress heartbeats and stall detection

- **What:** Introduce a small private scheduler event path for child progress. Send progress when a task starts, when its child session is created, and whenever `SubagentActivitySink` observes assistant delta or tool-result output. Parent scheduler treats no progress/completion for a bounded internal duration as a stalled child and records a failed result.
- **References:** `src/subagents/mod.rs::run_one_subagent`; `SubagentActivitySink::assistant_delta`; `SubagentActivitySink::output_event`; `finish_failed_subagent`; `failed_result`.
- **Acceptance criteria:**
  - Internal production watchdog duration is long enough for normal provider/tool turns but finite. Use a private constant such as `SUBAGENT_STALL_TIMEOUT`; use `#[cfg(test)]` shorter value for deterministic tests.
  - Stall timer resets after visible child progress, including the bash `ToolResult` event. This specifically catches the failure mode: child completed bash result, then no provider continuation.
  - Timed-out child result includes stable error text and, when known, child `session_id`/`session_path` so the user can inspect persisted child artifacts.
  - Parent batch continues to collect other already-running/completing tasks when safe, but does not let a timed-out worker take more queued tasks.
  - Activity events finish the timed-out subagent task as `Failed` once; no duplicate finish events.
- **Guardrails:**
  - Do not classify high-volume assistant deltas as parent-visible transcript output beyond existing sink behavior; heartbeat is internal control data.
  - Do not serialize heartbeat events into sessions/provider payloads.
  - Do not expose secrets from child session or provider errors in timeout text.
  - Avoid a user-facing settings/CLI knob unless implementation review proves default constant is unsafe.
- **Verification:**
  - New regression test checks elapsed runtime is bounded well below the mock provider stall duration.
  - Activity-focused test checks a timed-out task emits one failed `ActivityEvent::Finished` for the subagent task id.

### 4. Add cooperative local cancellation for timed-out child runs

- **What:** Give each task a local cancellation flag linked with existing parent cancellation. When parent scheduler declares a task stalled, set the local flag so provider/tool code that checks cancellation can unwind if it resumes.
- **References:** `src/cancellation.rs::AgentCancellation`; `src/subagents/mod.rs::run_one_subagent`; `src/agent/provider_stream.rs::collect_provider_events`; `src/agent/tool_lifecycle.rs::run_tool_lifecycle`.
- **Acceptance criteria:**
  - Parent cancellation still cancels child runs as before.
  - Local timeout cancellation only affects the timed-out child task, not the parent prompt or unrelated sibling tasks.
  - If a detached child provider later resumes, its next cancellation check returns `prompt canceled` and it does not continue to execute more tools.
  - No public API or prompt/tool schema changes are required.
- **Guardrails:**
  - Do not break `AgentCancellation::default()` semantics for non-cancelable direct runs.
  - Do not introduce global cancellation state shared across sessions.
  - Do not rely on cancellation to interrupt an already-blocked OS read; watchdog return path must not wait for cancellation to be observed.
- **Verification:**
  - Existing `parent_cancellation_reaches_child_agent_run` still passes.
  - Add/adjust a focused unit test for linked local cancellation if `src/cancellation.rs` changes.

### 5. Preserve session/tool-result behavior and parent tool-result contract

- **What:** Ensure timeout path returns normal `ParallelSubagentsOutput` JSON through `dispatch_parallel_subagents` instead of leaving parent without a `tool_result`. Preserve child session writes already performed by `AgentSession` and `tool_lifecycle`.
- **References:** `src/subagents/mod.rs::dispatch_parallel_subagents`; `output_from_results`; `SubagentTaskResult`; `src/agent/tool_lifecycle.rs::execute_tool_call` session persistence; `src/agent/tool_lifecycle.rs::run_tool_lifecycle` continuation append.
- **Acceptance criteria:**
  - A timed-out child produces a failed `SubagentTaskResult` in JSON with `id`, original `intent`/`agent`/`identity`, `cwd`, error text, and child session path when known.
  - `ParallelSubagentsSummary.failed` increments; `dispatch_parallel_subagents` sets `ToolResult.success == false` because at least one child failed.
  - Parent session records a `tool_result` for the `parallel_subagents` call containing that structured JSON.
  - Child session still contains completed child tool results before timeout; no duplicate or malformed tool-result records are added by scheduler timeout handling.
- **Guardrails:**
  - Do not synthesize provider `ProviderToolResult` entries for child internals outside the parent `parallel_subagents` result.
  - Do not modify `bash` metadata (`timed_out`, `exit_code`, stdout/stderr bounds).
  - Do not leak full child context or provider request bodies into timeout errors.
- **Verification:**
  - New dispatch-level regression test verifies `ToolResult.content` parses as `ParallelSubagentsOutput` JSON and contains failed child result.
  - Existing tests `subagent_result_references_child_session_artifact` and `subagent_result_includes_changed_files_from_child_write` still pass.

### 6. Clean up dead scheduler helpers after refactor

- **What:** Remove or simplify obsolete worker-pool helpers after the scheduler refactor.
- **References:** `src/subagents/mod.rs::SharedTaskQueue`; `SharedTaskResults`; `spawn_worker`; `run_worker`; `next_task`; `record_result`; `finish_results`.
- **Acceptance criteria:**
  - No unused imports, aliases, helper functions, or test-only structs remain.
  - Mutex-poisoning tests are removed or rewritten only if the mutex queue/results no longer exist.
  - Result ordering and missing-result safety remain covered by replacement tests.
- **Guardrails:**
  - Do not keep dead code solely to preserve old tests.
  - Do not remove safety coverage without replacing it with coverage for the new event-loop scheduler.
- **Verification:**
  - `cargo check` catches unused code.
  - `cargo clippy -- -D warnings` catches dead/unused patterns.

## Final Verification Commands

Run after implementation, in this order:

```sh
cargo fmt --check
cargo test subagent_stalled_after_bash_tool_result_returns_failed_result
cargo test subagents::tests::
cargo test agent::tests::
cargo test
cargo clippy -- -D warnings
```

## Expected Behavior Under Stalled Child Provider Continuation

1. Child receives provider tool call for `bash`.
2. `bash` executes and returns `success:true`, `metadata.timed_out:false`.
3. `src/agent/tool_lifecycle.rs` records child `tool_result` in the child session and appends provider continuation state.
4. Child starts next provider request and stalls with no semantic/event progress.
5. Parent subagent scheduler detects no child progress before internal watchdog deadline.
6. Scheduler marks `gN` failed with timeout/stall error, sets local child cancellation, emits failed activity finish, and returns `ParallelSubagentsOutput`.
7. Parent `parallel_subagents` tool call receives and persists a `tool_result` with `success:false` and structured JSON, so parent agent can continue instead of hanging.

## Risks and Open Questions

- **Observed:** Existing provider transport has idle read timeouts, but `SubagentScheduler::join()` still makes a blocked child capable of blocking the parent forever when a provider/mock/custom transport does not return.
- **Inferred:** A private internal timeout is the smallest bugfix. A user-configurable timeout would be a new feature and should not be part of this fix.
- **Inferred:** Dropping a `JoinHandle` detaches the timed-out worker; cooperative cancellation reduces follow-on work but cannot interrupt a currently blocked provider call.
- **Unknown:** Best production stall duration. Start conservative, document only in code comments/tests, and tune if real usage shows false positives.
