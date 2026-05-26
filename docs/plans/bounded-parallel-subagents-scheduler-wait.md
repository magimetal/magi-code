# Bounded `parallel_subagents` Scheduler Wait Bugfix Plan

## Objective
Prevent one stalled child subagent provider continuation from blocking the parent `parallel_subagents` tool result forever. Keep the synchronous/blocking runtime, preserve child tool/session writes, and return normal `ParallelSubagentsOutput` JSON with `summary.failed > 0` for stalled tasks.

## Context Read
- `AGENTS.md`: blocking/synchronous runtime; avoid widening tool/cwd/session safety; focused module tests preferred.
- `src/AGENTS.md`: preserve stream -> tool call -> continuation ordering; do not bypass shared runtime; no async runtime.
- `AGENTS_CUSTOM.MD`: absent.
- `src/subagents/mod.rs`: current `SubagentScheduler::run` spawns worker threads and blocks on `JoinHandle::join()`. A worker stalled inside `run_one_subagent` can prevent the scheduler from producing parent output.
- `rust-dev` skill loaded from packaged skill docs: use boring Rust, no unsafe unless necessary, message passing preferred for threaded failure modes, targeted tests first.

## Key Assumptions
- The scheduler may safely detach an unresponsive worker by dropping its `JoinHandle`; no unsafe thread killing will be attempted.
- Stalled workers can continue to own their provider/tool/session state; the parent must stop waiting after a bounded no-progress window.
- Default production stall threshold should be conservative enough to avoid false positives on slow providers/tools; tests should use a small private threshold via test-only/internal helper, not production constants.
- Activity events from a subagent are the best existing progress signal; a tool result written to the child session and surfaced through `SubagentActivitySink::output_event` should refresh task activity.

## Implementation Tasks

### Task 1 — Introduce scheduler wait/progress primitives
**What**
- In `src/subagents/mod.rs`, replace join-only completion with `std::sync::mpsc` worker events and `recv_timeout` polling.
- Add a small internal wait configuration, for example:
  - `SchedulerWaitConfig { poll_interval: Duration, stall_after: Duration }`
  - production default constants in `src/subagents/mod.rs`
  - test-only/internal entry point that can pass shorter durations.
- Add worker event types scoped to the module, for example:
  - `TaskStarted { index, id, task, cwd }`
  - `TaskSession { index, session_id, session_path }`
  - `TaskProgress { index, at }`
  - `TaskFinished { index, result }`
  - `WorkerFailed(anyhow::Error)` for non-task worker failures/panics that can be observed without joining.

**References**
- `src/subagents/mod.rs::SubagentScheduler::run`
- `src/subagents/mod.rs::spawn_worker`
- `src/subagents/mod.rs::run_worker`
- `src/subagents/mod.rs::run_one_subagent`

**Acceptance criteria**
- `SubagentScheduler::run` no longer waits indefinitely on `JoinHandle::join()` before returning results.
- Scheduler uses `recv_timeout`, checks cancellation between waits, and terminates once every task has either a real or synthetic result.
- No async runtime, no new dependency, no unsafe code.

**Guardrails**
- Do not widen `ToolRuntime` cwd/root/subagent-depth behavior.
- Do not change `ParallelSubagentsArgs` validation or concurrency limits.
- Do not make provider/tool execution asynchronous.

**Verification**
- `cargo test subagents::tests::scheduler_preserves_order_and_isolates_failures`
- `cargo test subagents::tests::parent_cancellation_reaches_child_agent_run`

### Task 2 — Track task progress through `SubagentActivitySink` heartbeats
**What**
- Extend `SubagentActivitySink` with a task progress reporter, likely `Option<Arc<dyn Fn() + Send + Sync>>` or an `mpsc::Sender<WorkerEvent>` plus task index.
- On every forwarded child activity/output event, emit a lightweight task progress heartbeat before or after forwarding the existing activity event.
- Initialize task last-progress time when the worker starts the task and again when child session creation succeeds.

**References**
- `src/subagents/mod.rs::SubagentActivitySink`
- `src/subagents/mod.rs::AgentOutputSink for SubagentActivitySink`
- `src/subagents/mod.rs::run_one_subagent`

**Acceptance criteria**
- Tool result activity from a child refreshes scheduler progress.
- A child that emits a bash tool call, writes the bash tool result, then stalls waiting for provider continuation is considered active until the tool-result heartbeat, then failed only after the stall window elapses.
- Existing activity sink tests still pass.

**Guardrails**
- Do not change provider request/session replay ordering.
- Do not emit extra user-visible tool output blocks.

**Verification**
- `cargo test subagents::tests::subagent_activity_sink_tool_result_final_preview`
- `cargo test subagents::tests::subagent_activity_sink_edit_tool_result_final_preview_includes_diff`

### Task 3 — Synthesize structured failed results for stalled tasks
**What**
- Maintain scheduler-owned task state per index: task metadata, cwd, optional child `session_id`/`session_path`, last progress `Instant`, completion flag, and whether the task activity has been finished.
- When `now - last_progress >= stall_after`, record a `SubagentTaskResult` with:
  - same `id`, `intent`, `agent`, `identity`, and `cwd`
  - `status: SubagentStatus::Failed`
  - preserved `session_id`/`session_path` when already known
  - empty `changed_files` unless a real completed output exists
  - clear error text such as `subagent stalled with no activity for <duration>`.
- Add or adapt a helper (`failed_result_with_session`) instead of overloading unrelated error paths.
- Return `Ok(output_from_results(results))`; do not convert task stalls into top-level scheduler `Err` unless global cancellation or scheduler infrastructure itself fails.

**References**
- `src/subagents/mod.rs::SubagentTaskResult`
- `src/subagents/mod.rs::failed_result`
- `src/subagents/mod.rs::finish_failed_subagent`
- `src/subagents/mod.rs::output_from_results`

**Acceptance criteria**
- Parent `dispatch_parallel_subagents` returns a normal JSON `ParallelSubagentsOutput` body.
- `ToolResult.success` remains `false` when any task failed because current behavior sets success from `output.summary.failed == 0`.
- `summary.failed > 0` and completed tasks, if any, remain represented in original input order.

**Guardrails**
- Do not discard successful sibling task results.
- Do not make missing task result slots a panic path.

**Verification**
- New regression test from Task 5.
- Existing order/concurrency tests in `src/subagents/mod.rs`.

### Task 4 — Ensure exactly one task finish activity
**What**
- Introduce a shared per-task finish guard used by both normal worker completion and scheduler stall handling, for example `TaskActivityFinisher` backed by `Arc<Mutex<BTreeSet<String>>>` or per-task `Arc<AtomicBool>`.
- Route `finish_failed_subagent`/successful task finish through the guard so the first finisher emits the `ActivityEvent::Finished` and later late-worker completion does not emit a duplicate finish.
- Keep assistant finish behavior unchanged where possible; the required single-finish invariant is for the subagent task activity.

**References**
- `src/subagents/mod.rs::run_one_subagent`
- `src/subagents/mod.rs::finish_failed_subagent`
- `src/subagents/mod.rs::emit_activity`
- `src/output.rs` activity types if needed for compile context only.

**Acceptance criteria**
- A stalled task gets one failed `ActivityEvent::Finished` from the scheduler.
- If the detached worker later returns, it cannot emit a second task finish activity or overwrite the scheduler result.
- Synthetic batch finish still reports failed when any task is stalled.

**Guardrails**
- Do not suppress tool final-preview events already emitted before the stall.
- Do not introduce lock ordering that can deadlock activity callbacks.

**Verification**
- Regression captures activity events and asserts exactly one failed finish for the stalled task activity id.

### Task 5 — Add stalled child regression test
**What**
- Add a focused unit test in `src/subagents/mod.rs` tests.
- Create a mock provider that:
  1. On initial child request, emits a `bash` tool call and `ProviderEvent::Done`.
  2. On continuation request containing the bash tool result, records the request and then stalls indefinitely or until a test-controlled blocker is released after assertions.
- Configure a temp `sessions_root` so child session files are written.
- Use an internal/test helper with a short stall threshold to avoid slow tests.
- Run one `parallel_subagents` task with `concurrency: Some(1)`.
- Assert:
  - `run_parallel_subagents...` returns instead of hanging.
  - `output.summary.total == 1`, `completed == 0`, `failed == 1`.
  - result status is `Failed`, error mentions stalled/no activity, and `session_path` is present.
  - provider observed the continuation request with the bash tool result.
  - child session file still contains the bash tool call/result record, including the call id and successful bash output.
  - exactly one failed finish event was emitted for the task activity.

**References**
- `src/subagents/mod.rs` existing test providers: `WritingProvider`, `NestedSubagentsProvider`, `config(...)` helper.
- `src/agent/tests.rs` provider continuation patterns around `PostToolContinuationFailingProvider`.
- `src/sessions/` only as needed to understand JSONL assertions.

**Acceptance criteria**
- Test fails/hangs on the current join-only scheduler if run without the fix.
- Test passes with bounded scheduler wait.
- Test does not require network, credentials, or long sleeps.

**Guardrails**
- Avoid broad integration test topology for this single regression.
- Do not assert brittle full JSONL snapshots; assert stable substrings or parsed event fields if convenient.
- Ensure any test-controlled blocker is released at test end if the mock supports release.

**Verification**
- `cargo test subagents::tests::parallel_subagents_stalled_child_returns_failed_result_and_preserves_child_tool_result -- --nocapture`

### Task 6 — Re-run focused and broad Rust checks
**What**
- After implementation, re-read modified files and run targeted tests first, then standard Rust checks.

**References**
- `src/subagents/mod.rs`
- `Cargo.toml` only if compile/test command names require confirmation; no dependency change expected.

**Acceptance criteria**
- Formatting, compile, and relevant tests pass without suppressed warnings/errors.

**Guardrails**
- Do not use `as any` equivalent patterns, `#[allow]` band-aids, or ignored tests to hide failures.
- Do not add dependencies for timing/channel behavior; use standard library.

**Verification commands**
```bash
cargo test subagents::tests::parallel_subagents_stalled_child_returns_failed_result_and_preserves_child_tool_result -- --nocapture
cargo test subagents::tests::scheduler_preserves_order_and_isolates_failures
cargo test subagents::tests::parent_cancellation_reaches_child_agent_run
cargo test subagents::tests::nested_parallel_subagents_tool_call_is_rejected
cargo test subagents::tests::multiple_child_sessions_are_unique
cargo fmt --check
cargo check
cargo test
```

## Open Risks / Unknowns
- **Observed:** Current scheduler joins worker handles, so a stalled worker can block scheduler completion.
- **Inferred:** Dropping `JoinHandle`s for stalled workers is acceptable because Rust detaches the thread and no safe thread-kill primitive exists.
- **Unknown:** Best production stall duration is not specified. Use a conservative internal default and a short test-only configuration.
- **Unknown:** Exact JSONL session event shape should be confirmed during implementation before choosing parsed vs substring assertions.
- **Risk:** A very slow but legitimate provider continuation could be marked stalled. Mitigate with heartbeat-based progress and conservative production threshold.
