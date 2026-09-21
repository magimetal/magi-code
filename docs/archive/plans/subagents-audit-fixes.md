# Plan: Subagents Audit Fixes F1-F5

## Objective

Fix verified `src/subagents` code-quality findings F1-F5 with focused regressions. Defer F6. Skip F7/F8 unless directly adjacent and trivial.

## Documentation Decision

- PRD: not needed. Internal correctness/safety fixes; no new user-facing feature or product scope.
- ADR: not needed. Uses existing blocking/threaded scheduler architecture; no new subsystem, dependency, persistence model, config format, or public contract.
- RFC: not needed. Findings are verified with direct fixes; no open design tradeoff needing approval.

## Observed References

- Scheduler cancellation/error paths: `src/subagents/scheduler.rs` around `SubagentScheduler::run`, `apply_worker_event`, `wait_for_worker_shutdown`, `cancel_unfinished_tasks`.
- JSON serialization path: `src/subagents/mod.rs::dispatch_parallel_subagents`; DTO path fields in `src/subagents/dto.rs`.
- Profile discovery root read: `src/subagents/profiles.rs::discover_subagent_profiles`.
- Truncation helper: `src/subagents/worker.rs::truncate_string_field`.
- Existing subagent tests and helpers: `src/subagents/tests.rs`.
- Changelog: `CHANGELOG.md` `## [Unreleased]`.

## Implementation Tasks

### Task 1: Add scheduler shutdown path for parent cancellation (F1)

**What**

When parent cancellation is observed in `SubagentScheduler::run`, preserve cancelled result but perform lifecycle cleanup first:

1. Call `cancel_unfinished_tasks()`.
2. Drain worker events and join finished workers with existing bounded grace.
3. Then return cancellation error via `self.config.cancellation.check()` or equivalent preserved cancellation error.

Recommended implementation shape:

- Add small helper in `src/subagents/scheduler.rs`, e.g. `cancel_and_drain_workers(&mut self, workers, receiver, results) -> anyhow::Result<()>`, called from the cancellation branch.
- Reuse `wait_for_worker_shutdown`; do not introduce async.
- Preserve typed cancellation errors: parent cancellation must still be returned through `self.config.cancellation.check()` or another typed cancellation path recognized by `is_run_canceled`, never by stringifying a worker cancellation error.
- If workers remain after grace, return cancellation error, not shutdown-pending success/failure output.
- Keep stall path behavior unchanged except for any shared helper reuse.

**Files touched**

- `src/subagents/scheduler.rs`
- `src/subagents/tests.rs`

**Why**

Current cancellation drops `JoinHandle`s immediately. Worker threads can continue detached until cooperative cancellation lands. Cleanup before returning prevents stray child activity after parent cancellation.

**Acceptance criteria**

- Parent cancellation still returns an error recognized by `crate::agent::cancellation::is_run_canceled`.
- Scheduler attempts bounded worker drain before returning cancellation.
- Worker event channel is drained enough to record completed task results during grace without panics or missing-result errors.
- No async runtime or unbounded join wait is introduced.

**Regression test**

Add/extend test near `parent_cancellation_reaches_child_agent_run`:

- Test provider must override `stream_cancellable`, not only `stream`, so it can observe the child `AgentCancellation` token.
- Use explicit two-phase handshake with atomics/channels: provider entered stream -> parent cancel set -> provider observes child token canceled -> provider is released/returns -> scheduler returns.
- Assert `run_parallel_subagents` does not return before provider observes child cancellation and cleanup path. Prefer deterministic atomics/channels plus short polling deadline over fixed sleep.
- Also assert request count remains `1` and error is cancellation via `is_run_canceled`.

Possible test name: `parent_cancellation_drains_worker_before_returning`.

**Risk**: Medium. Concurrency ordering can be flaky if test relies on sleep. Mitigate with atomics/deadlines and existing `SchedulerWaitConfig` if needed.

**Verification**

- `cargo test subagents::tests::parent_cancellation_drains_worker_before_returning`
- `cargo test subagents::tests::parent_cancellation_reaches_child_agent_run`

### Task 2: Cancel siblings on narrow worker failure path (F2)

**What**

On first `WorkerEvent::WorkerFailed`, cancel unfinished tasks and transition into same bounded drain/shutdown path before returning the first worker error.

Important nuance: this is for worker panic/setup-failure path only. Normal child provider/tool failures are `SubagentTaskResult::Failed` and must keep existing sibling-isolation behavior.

Recommended implementation shape:

- In `SubagentScheduler::run`, when `apply_worker_event` returns `Err(error)` from `WorkerFailed` and `worker_error` is empty:
  - first classify/preserve cancellation separately; if parent cancellation is active, use F1 cancellation cleanup and return typed cancellation, not string-erased worker error;
  - otherwise store first worker error;
  - call `cancel_unfinished_tasks()`;
  - continue only into bounded drain/shutdown, then return first worker error.
- Do not wait for `remaining == 0` after worker infrastructure failure; once unfinished work is canceled, perform bounded drain and return first error.
- Avoid marking normal failed task results as worker errors.
- Preserve first non-cancellation worker error returned after cleanup.

**Files touched**

- `src/subagents/scheduler.rs`
- `src/subagents/tests.rs`

**Why**

Worker panic/setup failure means scheduler infrastructure failed. Sibling tasks should not continue executing after scheduler can no longer trust worker lifecycle.

**Acceptance criteria**

- First non-cancellation `WorkerFailed` returns `Err` after bounded cleanup.
- If `WorkerFailed` is caused by cooperative cancellation, scheduler returns typed cancellation recognized by `is_run_canceled`, not a string-erased worker failure.
- Unfinished sibling child cancellation handles are signaled.
- Existing `scheduler_preserves_order_and_isolates_failures` still passes, proving normal child failures do not cancel siblings.
- Error message still contains original non-cancellation worker failure text.

**Regression test**

Add a scheduler-level unit test, avoiding fragile real panics if possible:

- Prefer exposing a `#[cfg(test)]` helper that applies `WorkerEvent::WorkerFailed` to a scheduler state and asserts unfinished `PreparedSubagentTask` child cancellation tokens are canceled.
- Or construct a worker setup failure by poisoning `SharedTaskQueue` while another task is running, then assert sibling cancellation provider observes cancellation.
- Add/keep assertion that cancellation-origin worker shutdown still returns `is_run_canceled`.
- Keep test local to `src/subagents/tests.rs`; no new test topology.

Possible test name: `worker_failure_cancels_unfinished_siblings_without_changing_child_failures`.

**Risk**: Low-medium. Main risk is accidentally canceling siblings for normal child `Failed` results. Mitigate by keeping logic tied only to `WorkerEvent::WorkerFailed` and preserving existing isolation test.

**Verification**

- `cargo test subagents::tests::worker_failure_cancels_unfinished_siblings_without_changing_child_failures`
- `cargo test subagents::tests::scheduler_preserves_order_and_isolates_failures`

### Task 3: Make subagent DTO JSON serialization UTF-8-safe for display paths (F3)

**What**

Avoid `serde_json::to_string_pretty(&output).unwrap_or_else(|_| "{}".to_string())` silently producing successful `{}` on path serialization failure.

Preferred design: convert provider-facing DTO path fields to display/lossy strings before serialization, because these paths are display-only in tool output.

Minimal implementation options:

1. Change `SubagentTaskResult` provider-output path fields from `PathBuf` to `String` / `Option<String>` / `Vec<String>`, converting at construction boundaries with `path.to_string_lossy().into_owned()`.
2. If internal tests/helpers rely heavily on `PathBuf`, add a separate serializable output view inside `dispatch_parallel_subagents` and leave internal DTO unchanged.

Preferred option: separate serializable view if it reduces churn and preserves internal typed paths. However, if DTO is already provider-bound only, direct field conversion is acceptable after checking call sites.

Also replace the fallback with explicit failure if serialization still fails:

- `match serde_json::to_string_pretty(&serializable_output)`
- On `Err(error)`, return `ToolResult { success: false, content: format!("parallel_subagents output serialization failed: {error}"), metadata: json!({}), ... }`.

**Files touched**

- `src/subagents/mod.rs`
- `src/subagents/dto.rs` if direct DTO conversion is chosen
- `src/subagents/worker.rs` / `src/subagents/scheduler.rs` only if construction helpers need lossy conversion
- `src/subagents/tests.rs`

**Why**

Current code can report tool success with `{}` content. Non-UTF-8 Unix paths in `cwd`, `session_path`, or `changed_files` can trigger path serialization errors.

**Acceptance criteria**

- `dispatch_parallel_subagents` never returns `success: true` with fallback `{}` after serialization failure.
- Non-UTF-8 Unix display paths serialize as lossy strings containing replacement characters, not serialization errors.
- Provider-visible JSON shape remains same field names; only path value type becomes JSON string reliably.
- Metadata summary remains valid.

**Regression tests**

Add `#[cfg(unix)]` test in `src/subagents/tests.rs`:

- Use `std::os::unix::ffi::OsStringExt` to create non-UTF-8 path segment.
- Build an output/result or dispatch scenario with non-UTF-8 `cwd`, `session_path`, and `changed_files` and assert JSON serialization succeeds and is not `{}`.
- Assert JSON has expected `summary` and `results[0].cwd`, `results[0].session_path`, and `results[0].changed_files[0]` strings.

Add non-Unix test if fallback branch is introduced:

- If using serializable view, test ordinary output still has same field names.

Possible test names:

- `parallel_subagents_output_serializes_non_utf8_paths_lossily`
- `dispatch_parallel_subagents_does_not_hide_serialization_errors`

**Risk**: Low. Main compatibility risk is path field representation if changing Rust DTO types. Mitigate by using serializable provider-output view to avoid wider internal type churn.

**Verification**

- `cargo test subagents::tests::parallel_subagents_output_serializes_non_utf8_paths_lossily`
- `cargo test subagents::tests::run_parallel_subagents_caps_large_child_output_in_result`

### Task 4: Reject symlinked profile discovery roots while preserving NotFound empty result (F4)

**What**

In `discover_subagent_profiles(root)` before `fs::read_dir(root)`:

1. Call `fs::symlink_metadata(root)` in production code on all platforms; only symlink creation tests are platform-gated.
2. If `NotFound`, return default empty discovery.
3. If metadata error, push diagnostic matching current read-dir error style and return.
4. If file type is symlink, push diagnostic and return.
5. If not directory, push diagnostic and return.
6. Only then call `fs::read_dir(root)`.

Keep existing file symlink rejection in `load_subagent_profile`.

**Files touched**

- `src/subagents/profiles.rs`
- `src/subagents/tests.rs`

**Why**

`read_dir(root)` follows symlinked directories. Current code rejects symlink profile files but not symlinked root directories.

**Acceptance criteria**

- Missing root returns empty `SubagentProfileDiscovery` with no diagnostics.
- Symlink root returns no profiles and one diagnostic mentioning symlink/root directory.
- Regular non-directory root returns no profiles and diagnostic.
- Real directory behavior unchanged.
- Profile file symlink rejection still works.

**Regression tests**

Add tests near profile tests in `src/subagents/tests.rs`:

- `#[cfg(unix)] discover_subagent_profiles_rejects_symlinked_root`: create real dir with valid `.md`, symlink root to it, assert empty profiles and diagnostic.
- `discover_subagent_profiles_missing_root_is_empty`: assert empty and no diagnostics.
- Optionally `discover_subagent_profiles_rejects_file_root`: assert diagnostic.

**Risk**: Low. Behavior tightens unsafe symlink traversal. Potential diagnostic wording assertions should be loose (`contains("symlink")`) to avoid brittle text.

**Verification**

- `cargo test subagents::tests::discover_subagent_profiles_rejects_symlinked_root`
- `cargo test subagents::tests::discover_subagent_profiles_missing_root_is_empty`

### Task 5: Bound truncation marker within tiny char limits (F5)

**What**

Update `truncate_string_field` so final string never exceeds `char_limit`, including when `SUBAGENT_TRUNCATION_MARKER` plus metadata is longer than limit.

Recommended implementation:

- Build marker as today.
- If `marker.chars().count() >= char_limit`, set output to `marker.chars().take(char_limit).collect()`.
- Else keep `char_limit - marker_len` original chars and append marker.
- For `char_limit == 0`, output becomes empty and returns `true`.

Add a short comment only if needed. If adding comment, make it `ponytail:` and state ceiling: tiny limits may show partial marker; upgrade would use structured truncation metadata.

**Files touched**

- `src/subagents/worker.rs`
- `src/subagents/tests.rs`

**Why**

Current `saturating_sub` can produce marker-only output longer than tiny limits. Production limits are safe, but helper contract should be correct.

**Acceptance criteria**

- For tiny `char_limit`, final `value.chars().count() <= char_limit`.
- Existing production truncation test still passes and still includes marker for normal limits.
- `char_limit == 0` does not panic and results in empty string.

**Regression tests**

Import or call `truncate_string_field` in `src/subagents/tests.rs` and add:

- `truncate_string_field_caps_tiny_limits`
- Assert limits `0`, `1`, and a value smaller than marker length.

**Risk**: Low. Only affects extreme helper input; production constants unchanged.

**Verification**

- `cargo test subagents::tests::truncate_string_field_caps_tiny_limits`
- `cargo test subagents::tests::run_parallel_subagents_caps_large_child_output_in_result`

### Task 6: Optional adjacent cleanup (F7 only if touched)

**What**

If Task 1 edits `TaskActivityFinisher::finish`, consider downgrading `AtomicOrdering::SeqCst` to `AcqRel` for `swap`, with a concise comment if local style allows.

**Files touched**

- `src/subagents/scheduler.rs` only

**Acceptance criteria**

- Only done if Task 1 already touches this exact code.
- No behavior change; tests pass.

**Risk**: Low but not necessary. Skip if it causes reviewer distraction.

**Verification**

- Covered by full subagent tests and clippy.

### Task 7: Changelog entry

**What**

Add one `Fixed` bullet under `CHANGELOG.md` `## [Unreleased]`:

```md
### Fixed

- Fixed `parallel_subagents` reliability and safety edge cases: parent cancellation and worker setup failures now cancel and drain child workers before returning, provider-visible subagent output serializes display paths lossily instead of hiding serialization failures, profile discovery rejects symlinked roots, and truncation respects tiny character limits.
```

If `Unreleased` already has `### Fixed` by implementation time, append bullet there instead of creating duplicate heading.

**Files touched**

- `CHANGELOG.md`

**Acceptance criteria**

- Changelog entry is under `Unreleased`.
- Entry does not claim user-facing feature addition.
- Entry does not mention F6/F7/F8 unless implemented.

**Risk**: Low.

**Verification**

- Manual diff inspection.

## Out of Scope

- F6 oversized `src/subagents/tests.rs`: deferred. Maintainability-only, no correctness impact; should be separate test-file refactor.
- F7 `SeqCst` ordering: optional only if directly touching `TaskActivityFinisher`; otherwise skip to keep correctness fix surgical.
- F8 activity sink allocation: skip. Pedantic performance cleanup, no correctness impact, not adjacent to required fixes.
- No async conversion, no dependency additions, no public API widening, no CLI/config/output-format changes beyond reliable path string serialization for the existing tool JSON.

## Verification Plan

Run focused tests first, then full checks:

```sh
cargo test subagents::tests::parent_cancellation_drains_worker_before_returning
cargo test subagents::tests::worker_failure_cancels_unfinished_siblings_without_changing_child_failures
cargo test subagents::tests::parallel_subagents_output_serializes_non_utf8_paths_lossily
cargo test subagents::tests::discover_subagent_profiles_rejects_symlinked_root
cargo test subagents::tests::truncate_string_field_caps_tiny_limits
cargo test subagents::tests::scheduler_preserves_order_and_isolates_failures
cargo test subagents::tests::run_parallel_subagents_caps_large_child_output_in_result
cargo fmt --check
cargo check
cargo clippy --no-deps --all-targets --all-features -- -D warnings
cargo test --quiet
```

User requested full `cargo test`; repo local note says `cargo test --quiet` avoids bounded-output broken pipe. If strict orchestration requires exact command, run `cargo test` after focused tests; if harness output breaks, rerun `cargo test --quiet` and report both outcomes.

## Risks and Controls

- **F1 concurrency flake risk**: avoid sleep-only tests; use atomics/channels, deadlines, controlled provider unblock, and `stream_cancellable` override.
- **F1/F2 error identity risk**: preserve typed cancellation through cancellation paths; do not return stringified cancellation from `WorkerFailed`.
- **F2 scope creep risk**: only non-cancellation `WorkerFailed` cancels siblings as worker failure; normal `SubagentTaskResult::Failed` keeps isolation.
- **F3 shape risk**: prefer serializable output view to avoid changing internal `PathBuf` DTO fields unless call-site review shows DTO is provider-only.
- **F4 platform risk**: symlink test must be `#[cfg(unix)]`; missing-root test is cross-platform.
- **F5 tiny limit semantics**: partial marker is acceptable for tiny limits because hard cap is primary contract.

## Ready Criteria

Implementation ready when all tasks have focused tests, changelog bullet is added, and verification commands above pass or failures are reported with exact command/output and cause.
