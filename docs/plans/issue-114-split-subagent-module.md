# Issue 114 — Split subagent module by DTOs, scheduler, workers, and cwd safety

## Status
Planning only. Issue #114 is open. Current branch is `issue-114`. Working tree was clean before this plan file was created.

## Issue summary
Observed from `gh issue view 114`:
- Title: Split subagent module by DTOs, scheduler, workers, and cwd safety
- Objective: refactor `src/subagents/mod.rs` by responsibility without behavior change.
- Scope: `src/subagents/mod.rs`, new `src/subagents/*` modules, subagent scheduler tests.
- Acceptance: `mod.rs` becomes facade/orchestrator; scheduler, worker, DTO, and cwd safety code live in distinct files; existing behavior unchanged; cwd/root access not widened.

## Documentation lifecycle decision
- PRD: skipped. This is internal refactor only, no new user-facing feature or behavior contract.
- RFC: skipped. Requested approach is clear: split existing monolith by responsibility without behavior change.
- ADR: skipped. No new subsystem boundary, external dependency, persistence format, or runtime architecture change; this only moves established subagent internals.
- README/feature docs: skipped unless implementation accidentally touches user-visible behavior. If any behavior text changes become necessary, treat that as scope risk and stop for review.
- CHANGELOG: required by git-issue-fix workflow before commit; add one concise bullet under `[Unreleased]` → `### Changed`, matching current changelog structure.

## Observed current code shape
- `src/subagents/mod.rs` is ~4104 lines and contains DTOs, runtime config, tool dispatch, scheduler/worker lifecycle, child agent execution, activity sink, result helpers, cwd safety, and all tests.
- `src/subagents/profiles.rs` already exists and must remain focused on profile discovery/validation/rendering.
- External references depend on `crate::subagents::{...}` names from `agent/runner.rs`, `agent/tests.rs`, `config/settings.rs`, `tools/args.rs`, `tools/dispatch.rs`, and output/tool rendering tests. Keep those imports valid via `pub use` re-exports from `src/subagents/mod.rs`.
- Existing subagent behavior includes bounded tasks/concurrency/depth, cwd containment, session creation failure reporting, deterministic `changed_files`, safe aggregate display, inherited hooks, and nested tool schema hiding. Preserve all.

## Implementation tasks

### Task 1 — Create DTO module and facade re-exports
What: Move public data contracts/constants from `src/subagents/mod.rs` into `src/subagents/dto.rs`.

Where:
- New: `src/subagents/dto.rs`
- Edit: `src/subagents/mod.rs`
- Symbols: `MAX_SUBAGENT_TASKS`, `DEFAULT_SUBAGENT_CONCURRENCY`, `MAX_SUBAGENT_CONCURRENCY`, `DEFAULT_SUBAGENT_MAX_DEPTH`, `MAX_SUBAGENT_MAX_DEPTH`, `SubagentTask`, `ParallelSubagentsArgs`, `SubagentTaskResult`, `SubagentStatus`, `ParallelSubagentsSummary`, `ParallelSubagentsOutput`

Why: DTO/result contracts become isolated from scheduling and worker execution; callers can keep using `crate::subagents::*` through facade re-exports.

Acceptance criteria:
- `src/subagents/dto.rs` owns serializable request/result/summary types and validation methods.
- `src/subagents/mod.rs` re-exports same public names so existing call sites do not change unless rustfmt/import cleanup requires it.
- `ParallelSubagentsArgs::validated_concurrency()` behavior and error strings remain unchanged.

Guardrails:
- Do not make crate-private internals public beyond current visibility.
- Do not change serde field names, `deny_unknown_fields`, result JSON shape, constants, or validation bounds.
- Do not move profile validation out of `profiles.rs`; `dto.rs` may call `profiles::validate_subagent_identity_id`.

Verification:
- `cargo test subagents::tests::validates_min_one_and_max_ten_tasks`
- `cargo test subagents::tests::rejects_empty_task_intent`
- `cargo test subagents::tests::rejects_out_of_range_concurrency`

### Task 2 — Extract cwd/root safety helper
What: Move cwd canonicalization and containment validation out of monolith.

Where:
- New: `src/subagents/cwd.rs`
- Edit: `src/subagents/scheduler.rs` after Task 3 or `src/subagents/mod.rs` during interim
- Symbol: `resolve_child_cwd`

Why: cwd/root safety is high-risk security boundary; isolating it makes future changes easier to audit and keeps scheduler logic focused on orchestration.

Acceptance criteria:
- `src/subagents/cwd.rs` owns `resolve_child_cwd(parent_cwd, child_cwd, allow_absolute_paths)`.
- Existing behavior and error text remain unchanged for absolute paths, relative escapes, missing cwd, non-directory cwd, and symlink escapes.
- Scheduler calls same helper; no child cwd access is widened.

Guardrails:
- Do not weaken `canonicalize`, `is_dir`, or `starts_with(parent_canonical)` checks.
- Do not change `tools.parallel_subagents.absolute_paths` semantics.
- Do not add filesystem snapshots or shell mutation detection.
- Do not move or centralize tool traversal/read/search path policy into `src/subagents/cwd.rs`; keep read/search/tool traversal policy in `src/tools/*` and related tool modules.

Verification:
- `cargo test subagents::tests::resolve_child_cwd_allows_absolute_by_default_and_false_rejects_outside`
- `cargo test subagents::tests::resolve_child_cwd_rejects_missing_non_directory_and_symlink_escape`
- `cargo test subagents::tests::child_cwd_write_stays_inside_requested_child_directory`

### Task 3 — Extract scheduler module
What: Move batch scheduling, worker thread spawning, result ordering, stall cancellation, and aggregate output assembly into `src/subagents/scheduler.rs`.

Where:
- New: `src/subagents/scheduler.rs`
- Edit: `src/subagents/mod.rs`
- Symbols: `PreparedSubagentTask`, `SharedTaskQueue`, `SharedTaskResults` test alias, `SchedulerWaitConfig`, `TaskActivityFinisher`, `SchedulerTaskState`, `WorkerEvent`, `SchedulerTaskReporter`, `SubagentScheduler`, `annotate_shutdown_pending`, `join_finished_workers`, `output_from_results`

Why: Scheduler/worker lifecycle is the main monolith pressure. Separating scheduler state makes cancellation/stall behavior auditable without mixing provider execution code.

Acceptance criteria:
- Scheduler module owns `SubagentScheduler::new/run`, event application, stall detection, cancellation, worker joining, and output summary creation.
- Scheduler-internal lifecycle events (`WorkerEvent`) stay in `scheduler.rs`; activity/display event plumbing is not mixed into scheduler.
- `run_parallel_subagents_with_wait` remains callable by tests, but delegates to scheduler module.
- Result ordering by stable `g1..gN` IDs remains unchanged.
- Stalled child behavior still returns failed result and preserves already observed child tool results.

Guardrails:
- Do not change bounded worker count logic: `min(validated_concurrency, tasks.len())`.
- Do not change scheduler wait defaults or test timeout constants.
- Do not introduce async runtime, unbounded queues, detached workers, or panic-on-worker-error behavior.
- Keep `WorkerEvent::TaskFinished` boxed if clippy still needs large enum avoidance.

Verification:
- `cargo test subagents::tests::scheduler_preserves_order_and_isolates_failures`
- `cargo test subagents::tests::parallel_subagents_stalled_child_returns_failed_result_and_preserves_child_tool_result`
- `cargo test subagents::tests::scheduler_mutex_poisoning_returns_errors`
- `cargo test subagents::tests::scheduler_missing_result_guard_returns_error`
- `cargo test subagents::tests::parent_cancellation_reaches_child_agent_run`

### Task 4 — Extract worker execution module
What: Move one-child execution, child agent selection, session/hook setup, tool cloning, nested `parallel_subagents` bridge, result building, prompt construction, and failure result handling into `src/subagents/worker.rs`.

Where:
- New: `src/subagents/worker.rs`
- Edit: `src/subagents/scheduler.rs`, `src/subagents/mod.rs`
- Symbols: `SubagentRunInput`, `run_one_subagent`, `ChildAgentRun`, `child_agent_for_task`, `child_agent_with_profile_overrides`, `subagent_model_supports_reasoning`, `subagent_prompt`, `FailedSubagentInput`, `finish_failed_subagent`, `failed_result_with_session`, `failed_result` test helper if still needed, `changed_files_from_tool_results`, `truncate_parallel_subagents_output`, `truncate_string_field` if not put in `result.rs`

Why: Worker code owns provider-facing and session/hook behavior; keeping it separate from scheduler avoids accidental changes to cwd/scheduling while moving child execution logic.

Acceptance criteria:
- Worker module exposes only functions/types needed by scheduler and dispatch facade with `pub(super)` visibility.
- Session creation failure remains visible as failed child result and provider is not invoked.
- Child tools still inherit cwd depth, hooks, profiles, provider override, sessions root, cancellation, and activity sender exactly as before.
- Nested `parallel_subagents` runtime rejection/schema hiding remains unchanged at max depth.
- `changed_files` still reports successful write/edit metadata only, sorted and unique.

Guardrails:
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex` while touching provider override code.
- Do not expose child raw output/error in parent visible display paths.
- Do not alter inherited hook local-only session persistence or parent-safe hook policy summaries.
- Do not change child prompt format or identity/profile prompt ordering.

Verification:
- `cargo test subagents::tests::subagent_result_references_child_session_artifact`
- `cargo test subagents::tests::child_session_creation_failure_is_reported`
- `cargo test subagents::tests::subagent_result_includes_changed_files_from_child_write`
- `cargo test subagents::tests::changed_files_reports_successful_write_and_edit_only_sorted_unique`
- `cargo test subagents::tests::nested_parallel_subagents_tool_call_is_rejected`
- `cargo test subagents::tests::default_max_depth_allows_one_nested_batch_and_hides_schema_at_limit`
- `cargo test subagents::tests::multiple_child_sessions_are_unique`

### Task 5 — Extract activity sink/event helpers if needed to keep worker readable
What: If `worker.rs` remains too broad after Task 4, move activity display plumbing into `src/subagents/activity.rs`. Decision boundary: scheduler-internal worker events stay in `scheduler.rs`; parent-visible child activity/display event plumbing belongs in `activity.rs` only if extraction is needed to keep `worker.rs` readable and `mod.rs` facade-small.

Where:
- Optional new: `src/subagents/activity.rs`
- Symbols: `emit_activity`, `SubagentActivitySink`, `numbered_reasoning_lines`, `final_preview_detail`, `subagent_task_activity_metadata`

Why: Activity sink is event/display plumbing, not scheduler state or child provider setup. Extracting it keeps files aligned with issue's “event types” note.

Acceptance criteria:
- Activity module owns `AgentOutputSink` implementation for child activity updates if extracted.
- Existing activity labels/details/status events remain unchanged.
- `worker.rs` imports activity helpers through `pub(super)` functions/types only.

Guardrails:
- Do not change parent/child activity IDs, `ActivityKind::SubagentTask`, context usage forwarding, reasoning summary grouping, or tool final preview behavior.
- Do not change Mission Control transcript/card expectations.

Verification:
- `cargo test subagents::tests::subagent_activity_sink_emits_context_usage_for_task`
- `cargo test subagents::tests::subagent_activity_sink_groups_consecutive_reasoning_summary_lines`
- `cargo test subagents::tests::subagent_activity_sink_splits_reasoning_groups_on_activity_boundaries`
- `cargo test subagents::tests::subagent_activity_sink_tool_result_final_preview`
- `cargo test subagents::tests::child_tasks_attach_directly_to_parent_activity_without_synthetic_batch`

### Task 6 — Reduce `mod.rs` to facade/orchestrator and move tests
What: Keep `src/subagents/mod.rs` as module declarations, re-exports, `SubagentRunConfig`/`SubagentProviderOverride` if not moved, `dispatch_parallel_subagents`, and `run_parallel_subagents` orchestration. Move current inline `#[cfg(test)] mod tests` to `src/subagents/tests.rs` if needed to keep facade small.

Where:
- Edit: `src/subagents/mod.rs`
- Optional new: `src/subagents/tests.rs`
- Optional new: `src/subagents/config.rs` only if `SubagentRunConfig` and `SubagentProviderOverride` make facade noisy

Why: Issue acceptance says `mod.rs` becomes facade/orchestrator, not monolith. Moving implementation and tests out makes this observable.

Acceptance criteria:
- `src/subagents/mod.rs` is small and primarily declares modules/re-exports plus dispatch/run orchestration.
- `profiles` remains `pub(crate) mod profiles;` or equivalent visibility required by existing callers.
- Existing imports such as `crate::subagents::SubagentRunConfig` and `crate::subagents::dispatch_parallel_subagents` still compile.
- Test names remain stable where practical so suggested verification commands keep working.

Guardrails:
- Do not add public `src/lib.rs` exports.
- Do not move profile code into this refactor.
- Do not perform unrelated readability rewrites or rename externally referenced symbols.

Verification:
- `cargo test subagents`
- `cargo check`

### Task 7 — Cleanup, changelog, and full verification
What: Remove dead imports/exports introduced by extraction, format, run focused and broad checks, then update changelog.

Where:
- Edit: extracted `src/subagents/*.rs`
- Edit: `CHANGELOG.md`

Why: Refactor can leave stale imports and visibility leaks. git-issue-fix workflow requires changelog before commit.

Acceptance criteria:
- No unused imports, dead helper exports, or clippy warnings remain.
- Changelog contains one concise `[Unreleased]` → `### Changed` bullet for issue #114.
- Working tree contains only planned refactor, tests if needed, and changelog/plan artifacts.

Guardrails:
- Do not change `Cargo.toml` or `Cargo.lock` unless an existing check proves unavoidable; this refactor should not need dependency changes.
- Do not change README or feature docs unless behavior changes, which should be treated as a blocker.
- Use `trash` rather than `rm` if any file deletion becomes necessary; no deletion is expected.

Verification:
- `cargo fmt --check`
- `cargo check`
- `cargo test subagents`
- `cargo test tools::tests::parallel_subagents_schema_bounds_tasks_and_concurrency`
- `cargo test output::tests::parallel_subagents_summary_uses_aggregate_safe_metadata`
- `cargo test tool_display::tests::parallel_subagents_tool_block_does_not_leak_child_secret_payloads`
- `cargo clippy --all-targets --all-features -- -D warnings`
- If full-suite time allows: `cargo test --quiet` (preferred in this harness because full `cargo test` output can hit broken-pipe capture issues per `AGENTS_CUSTOM.MD`).

## Commit and PR expectations
- Commit after verification only.
- Suggested commit title: `Refactor subagent module boundaries`
- Push current branch `issue-114`.
- PR title: `Split subagent module responsibilities`
- PR body must include:
  - Summary of extracted `dto`, `scheduler`, `worker`, and `cwd` modules.
  - Verification commands and results.
  - `Closes #114`.

## Risks / blockers
- Main risk: privacy/safety regressions from visibility changes or moved helper boundaries. Mitigation: keep APIs `pub(super)`/`pub(crate)` only where required and run subagent/output/tool display tests.
- Main risk: scheduler tests may be sensitive to timing in full suite. Mitigation: run targeted `cargo test subagents`; if full `cargo test --quiet` fails only known harness-sensitive stall test, capture exact output and rerun isolated test before reporting.
- Unknown: exact final file count. Required distinct files are `dto.rs`, `scheduler.rs`, `worker.rs`, and `cwd.rs`; `activity.rs`, `tests.rs`, or `config.rs` are allowed only if they reduce `mod.rs`/`worker.rs` complexity without broad redesign.
