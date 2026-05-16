# src/subagents Audit Repair Plan

## Objective
Implement the accepted Rust code-quality audit repairs for `src/subagents` and adjacent tool/output/docs contracts without widening the established synchronous, bounded subagent architecture.

## Constraints and Invariants
- Preserve subagent bounds: max tasks `10`, default/max concurrency `4`, max depth `1`.
- Preserve synchronous runtime and bounded worker threads; do not introduce async runtime or unbounded queues.
- Do not widen cwd/root containment, child cwd handling, shell access, or session paths.
- Do not expose production internals publicly solely for tests unless no private/unit-test route exists.
- Use fake secrets only; no network or real credentials.
- Keep changes minimal and remove dead imports/exports.

## Current Evidence
- `README.md` currently states requested subagent concurrency is clamped.
- `src/subagents/mod.rs` runtime currently clamps `concurrency` but `src/tools/args.rs` validation rejects values outside `1..=4`.
- `src/subagents/mod.rs` creates child sessions via `SessionManager::new(...).create().ok()`, silently losing failures.
- `changed_files_from_tool_results` reports successful `write`/`edit` metadata only and does not dedupe/sort.
- `SubagentStatus::Canceled` and summary `canceled` accounting exist, but no cancellation path produces that status.
- Tool-facing `src/tools/args.rs::ParallelSubagentsArgs` duplicates runtime-facing `src/subagents/mod.rs::ParallelSubagentsArgs` validation/conversion concerns.

## Task 1 — Align subagent concurrency contract at the tool/runtime/doc boundary
### What
Make the public and runtime contract consistently reject out-of-range requested concurrency rather than claiming to clamp caller input. Keep default concurrency at `4`, max concurrency at `4`, and effective concurrency capped by task count.

### References
- `README.md` Parallel subagents section
- `src/subagents/mod.rs` `run_parallel_subagents`
- `src/tools/args.rs` `ParallelSubagentsArgs::validate`
- `src/tools/capability.rs` provider schema for `parallel_subagents.concurrency`

### Acceptance Criteria
- README says requested `concurrency` must be between `1` and `4`; it no longer says requests are clamped.
- Runtime rejects `Some(0)` and `Some(>4)` with a clear error before scheduling workers.
- Runtime still uses default concurrency `4` when omitted and still limits worker count to `min(concurrency, tasks.len())`.
- Provider tool schema remains `minimum: 1`, `maximum: 4`.

### Guardrails
- Do not change `MAX_SUBAGENT_TASKS`, `DEFAULT_SUBAGENT_CONCURRENCY`, or `MAX_SUBAGENT_DEPTH` values.
- Do not broaden accepted concurrency above `4`.

### Verification
- Add/adjust unit tests in `src/subagents/mod.rs` for `concurrency: Some(0)` and `Some(5)` rejection.
- Run: `cargo test subagents::tests::rejects_out_of_range_concurrency`
- Run: `cargo test tools::tests::mvp_tool_specs_define_provider_order_and_bash_alias`

## Task 2 — Make child session creation failures visible
### What
Replace silent `.create().ok()` handling with explicit failure reporting in each child result when `sessions_root` is configured but the child session cannot be created.

### References
- `src/subagents/mod.rs` `run_one_subagent`
- `src/sessions/mod.rs` `SessionManager::new(...).create()`

### Acceptance Criteria
- If `sessions_root` is `None`, behavior remains sessionless and successful child execution is still possible.
- If `sessions_root` is `Some(...)` and child session creation fails, the child result is `failed` with an error message mentioning session creation.
- The child provider is not invoked after a session creation failure for that child.
- Activity finish event for that child is emitted with failed status.

### Guardrails
- Do not panic on session creation errors.
- Do not suppress the original underlying error text.
- Do not change successful session path layout under `<sessions_root>/subagents`.

### Verification
- Add a unit test in `src/subagents/mod.rs` using an invalid/non-directory session root scenario and a counting provider to assert provider call count remains zero.
- Run: `cargo test subagents::tests::child_session_creation_failure_is_reported`
- Run: `cargo test subagents::tests::subagent_result_references_child_session_artifact`

## Task 3 — Clarify and tighten `changed_files` semantics
### What
Keep the safe/minimal contract: `changed_files` reports successful `write` and `edit` tool metadata only. Do not attempt shell mutation detection. Dedupe and sort reported paths for deterministic output.

### References
- `README.md` Parallel subagents result description
- `src/subagents/mod.rs` `changed_files_from_tool_results`
- `src/tools/mod.rs` write/edit metadata shape

### Acceptance Criteria
- README explicitly says changed-file summaries include successful child `write`/`edit` tool paths only and do not attempt to infer shell-side mutations.
- `changed_files_from_tool_results` ignores failed tool results and non-write/edit tools.
- Duplicate paths are removed and output order is deterministic sorted path order.
- Existing child write coverage still passes.

### Guardrails
- Do not add filesystem snapshots or shell mutation inference.
- Do not report failed write/edit paths as changed.

### Verification
- Add/adjust tests in `src/subagents/mod.rs` for edit metadata inclusion, failed/non-write exclusion, duplicate dedupe, and sort order.
- Run: `cargo test subagents::tests::changed_files_reports_successful_write_and_edit_only_sorted_unique`
- Run: `cargo test subagents::tests::subagent_result_includes_changed_files_from_child_write`

## Task 4 — Remove dead subagent cancellation state
### What
Remove only the unproduced subagent-result cancellation state: `SubagentStatus::Canceled` and canceled summary accounting from subagent result output because no cancellation path produces it. Keep unrelated output/activity cancellation concepts intact.

### References
- `src/subagents/mod.rs` `SubagentStatus`, `ParallelSubagentsSummary`, `output_from_results`, dispatch success condition
- `src/output.rs` rendering of `parallel_subagents` summary metadata and `ActivityStatus` consumers
- Tests in `src/subagents/mod.rs` and `src/output.rs`

### Acceptance Criteria
- `SubagentStatus` only includes produced states: `completed` and `failed`; `SubagentStatus::Canceled` is removed if no implementation path produces it.
- `ParallelSubagentsSummary` includes `total`, `completed`, and `failed`; no `canceled` field for subagent summaries.
- Dispatch success depends on `failed == 0`.
- Output rendering/tests no longer expect `summary.canceled` for `parallel_subagents`.
- `ActivityStatus::Canceled` remains untouched unless implementation inspection proves it is unrelatedly dead and a separate scope is approved; do not couple activity cancellation cleanup to this task.

### Guardrails
- Do not implement partial cancellation in this repair.
- Do not remove unrelated TUI/output cancellation status variants, including `ActivityStatus::Canceled`, as part of this repair.

### Verification
- Run: `cargo test subagents::tests::dispatch_returns_structured_json`
- Run: `cargo test output::tests::parallel_subagents_summary_uses_aggregate_safe_metadata`
- Run: `rg -n "SubagentStatus::Canceled|summary\.canceled|\"canceled\"" src/subagents src/output.rs README.md` and confirm no subagent summary/status dependency remains while unrelated `ActivityStatus::Canceled` usages may remain.

## Task 5 — Consolidate tool/runtime argument validation and conversion
### What
Create a single conversion path from tool-facing args to runtime subagent args so task count, task intent, cwd, and concurrency validation cannot drift. Prefer implementing `TryFrom<tools::args::ParallelSubagentsArgs>` for `subagents::ParallelSubagentsArgs` or an equivalent crate-private conversion helper that reuses `src/subagents` constants and validation. Avoid maintaining a second independent serde/validation path where practical: deserialize once at the tool boundary into the typed tool args, then convert through the shared helper into runtime args before dispatch.

### References
- `src/tools/args.rs` `ParallelSubagentsArgs`, `ParallelSubagentTaskArgs`
- `src/tools/mod.rs` `ToolCapability::ParallelSubagents` dispatch path
- `src/tools/capability.rs` provider schema for `parallel_subagents.tasks` and `parallel_subagents.concurrency`
- `src/subagents/mod.rs` runtime args/constants and validation

### Acceptance Criteria
- Provider schema declares `tasks` with `minItems: 1` and `maxItems: 10`; `concurrency` remains `minimum: 1`, `maximum: 4`.
- Tool validation uses `MAX_SUBAGENT_TASKS` and `DEFAULT_SUBAGENT_CONCURRENCY`/max constant from `src/subagents/mod.rs` instead of duplicated numeric literals.
- Empty task batches are rejected consistently at all practical boundaries: provider schema (`minItems: 1`), tool argument validation/conversion, and direct runtime validation.
- Too many task batches remain rejected consistently at all practical boundaries: provider schema (`maxItems: 10`), tool argument validation/conversion, and direct runtime validation.
- The runtime receives already validated/converted args or runs the same validation helper; invalid tool inputs and direct runtime calls fail consistently.
- Unknown-field rejection remains provided by `#[serde(deny_unknown_fields)]` and is covered by tests.
- `intent` empty/whitespace validation applies consistently to every task.
- `concurrency` range validation applies consistently for omitted, valid, zero, and above-max values.

### Guardrails
- Do not make internal args public API unless required by module visibility.
- Do not loosen serde unknown-field rejection.
- Do not introduce `as any`-style type erasure or broad `serde_json::Value` plumbing where typed structs already exist.
- Do not create parallel, independently maintained validation logic in both `src/tools/args.rs` and `src/subagents/mod.rs` if a shared helper or conversion can carry the same checks.

### Verification
- Add/adjust tests in `src/tools/mod.rs`, `src/tools/capability.rs`, and `src/subagents/mod.rs` for schema `minItems`/`maxItems`, empty tasks, unknown fields, empty intent, too many tasks, and out-of-range concurrency.
- Run: `cargo test tools::tests::parallel_subagents_schema_bounds_tasks_and_concurrency`
- Run: `cargo test tools::tests::runtime_argument_validation_rejects_empty_tasks`
- Run: `cargo test tools::tests::runtime_argument_validation_rejects_unknown_fields`
- Run: `cargo test subagents::tests::validates_min_one_and_max_ten_tasks`
- Run: `cargo test subagents::tests::rejects_empty_task_intent`
- Run: `cargo test subagents::tests::rejects_out_of_range_concurrency`

## Task 6 — Add nested tool-call rejection coverage
### What
Add a regression test proving a subagent cannot recursively launch `parallel_subagents` through a provider-emitted tool call when depth is already at the child limit.

### References
- `src/subagents/mod.rs` nested dispatch closure in `run_one_subagent`
- `src/subagents/mod.rs` `MAX_SUBAGENT_DEPTH`
- `src/agent.rs` tool-call continuation behavior, inspected only as needed

### Acceptance Criteria
- Test provider emits a child `parallel_subagents` tool call during a child run.
- Tool result returned to the child is a failure containing the nesting-limit message.
- Parent child run completes or fails according to existing agent continuation semantics, but the nested tool call itself is visibly rejected.

### Guardrails
- Do not raise nesting depth.
- Do not disable `parallel_subagents` provider schema globally; rejection must happen at runtime depth boundary.

### Verification
- Add test in `src/subagents/mod.rs`.
- Run: `cargo test subagents::tests::nested_parallel_subagents_tool_call_is_rejected`

## Task 7 — Expand child cwd safety and positive cwd-write coverage
### What
Add tests for positive and negative child cwd behavior: child writes in a narrowed cwd, missing/non-directory cwd rejection, and symlink escape rejection.

### References
- `src/subagents/mod.rs` `resolve_child_cwd`
- `src/tools/mod.rs` `ToolRuntime::clone_for_cwd_with_subagent_depth`
- Existing `resolve_child_cwd_rejects_absolute_outside_and_relative_escape` test

### Acceptance Criteria
- Positive test shows a child with `cwd: Some("child-dir")` writes inside that directory and reports that path.
- Missing child cwd returns a clear error before provider invocation.
- File-as-cwd/non-directory child cwd returns a clear error before provider invocation.
- Symlink under parent pointing outside parent is rejected as escaping parent cwd.

### Guardrails
- Do not allow symlink escape.
- Do not widen absolute path behavior.

### Verification
- Add tests in `src/subagents/mod.rs`.
- Run: `cargo test subagents::tests::child_cwd_write_stays_inside_requested_child_directory`
- Run: `cargo test subagents::tests::resolve_child_cwd_rejects_missing_non_directory_and_symlink_escape`

## Task 8 — Add multiple child session uniqueness coverage
### What
Add coverage that multiple children in a batch each receive distinct session ids and paths when sessions are enabled.

### References
- `src/subagents/mod.rs` session creation in `run_one_subagent`
- `src/sessions/mod.rs` session id/path behavior

### Acceptance Criteria
- Batch with at least two successful child tasks and configured `sessions_root` yields `Some(session_id)` and `Some(session_path)` for each child.
- Session ids are unique.
- Session paths are unique and exist under `<sessions_root>/subagents`.

### Guardrails
- Do not change session id generation semantics unless necessary for uniqueness.
- Do not write sessions outside the configured test temp directory.

### Verification
- Add test in `src/subagents/mod.rs`.
- Run: `cargo test subagents::tests::multiple_child_sessions_are_unique`

## Task 9 — Add redaction/display regression for subagent output paths
### What
Add fake-secret regressions proving rendered output/session display paths do not leak sensitive values through subagent tool-call summary surfaces. Scope this to existing redaction/output rendering seams and the direct tool-block formatter; do not add real credentials.

### References
- `src/output.rs` redaction and `parallel_subagents` summary rendering
- `src/tool_display.rs` `format_tool_block` display metadata for `parallel_subagents`
- `src/subagents/mod.rs` result content shape if needed

### Acceptance Criteria
- Test uses a fake secret/token value only.
- Visible rendering for `parallel_subagents` uses aggregate-only safe metadata: totals/status counts and safe task/result identifiers are allowed; raw child `output`, `error`, tool result JSON payloads, or provider text are not visible.
- Add a direct unit test for `src/tool_display.rs::format_tool_block` proving a fake secret embedded in child `output` and/or `error` JSON for a `parallel_subagents` result is not included in the formatted tool block.
- Existing `src/output.rs` rendering coverage still proves `parallel_subagents` summary output uses aggregate-safe metadata and does not include raw child payloads containing the fake secret.
- If full persisted session transcript rendering is not directly testable without broad harness changes, document the remaining gap in the implementation final response rather than expanding scope.

### Guardrails
- Do not place real credentials in fixtures.
- Do not weaken useful diagnostics just to hide safe aggregate fields.
- Do not redesign session persistence.
- Do not render raw child output/error JSON for `parallel_subagents`; keep visible output aggregate-only.

### Verification
- Add/adjust a unit test in `src/tool_display.rs` for `format_tool_block` with `parallel_subagents` JSON containing a fake secret in child output/error.
- Keep/add unit coverage in `src/output.rs` for aggregate-safe `parallel_subagents` rendering.
- Run: `cargo test tool_display::tests::parallel_subagents_tool_block_does_not_leak_child_secret_payloads`
- Run: `cargo test output::tests::parallel_subagents_summary_uses_aggregate_safe_metadata`
- Run any new exact output test name, e.g. `cargo test output::tests::parallel_subagents_rendering_does_not_leak_child_secret_payloads`

## Task 10 — Final cleanup and full verification
### What
Run formatting and relevant quality checks, then remove any dead imports/exports introduced by the repairs.

### References
- All touched files: likely `src/subagents/mod.rs`, `src/tools/args.rs`, `src/tools/mod.rs`, `src/output.rs`, `README.md`, optionally `tests/foundation.rs`
- `Cargo.toml` only if an existing dependency is required for tests and unavailable; otherwise do not touch it.

### Acceptance Criteria
- All targeted tests pass.
- `cargo fmt --check`, `cargo check`, and `cargo clippy -- -D warnings` pass.
- `cargo test` passes, or any failure is unrelated and explicitly documented with output.
- No new public exports remain unused outside their file unless needed by integration tests.

### Guardrails
- Do not commit, branch, stash, or run destructive operations.
- Do not add network/credential-dependent tests.

### Verification
- Run: `cargo fmt --check`
- Run: `cargo check`
- Run: `cargo test`
- Run: `cargo clippy -- -D warnings`
- Optional user-visible docs sanity: `cargo run --bin mc -- --help` and `cargo run --bin magi-code -- --help` if CLI help surfaces are affected.

## Ordered Execution Notes
1. Start with validation/constants/conversion (Tasks 1 and 5) because later tests depend on settled error semantics.
2. Repair visible child session failure (Task 2) before adding session uniqueness coverage (Task 8).
3. Tighten changed-files semantics and docs (Task 3) before cwd write tests (Task 7) to keep expected paths deterministic.
4. Remove canceled subagent state (Task 4) before updating output rendering/redaction tests (Task 9).
5. Add nested/cwd/session/redaction regressions (Tasks 6–9), then run final verification (Task 10).

## Open Risks / Unknowns
- Exact session creation failure setup may be platform-sensitive; prefer deterministic temp-file-as-parent or permission-independent invalid path patterns.
- Fake-secret session transcript assertions may require broader harnessing; keep this bounded to existing output/display seams if transcript display is not directly exposed.
- Conversion visibility between `src/tools/args.rs` and `src/subagents/mod.rs` may need minor module visibility changes; keep them `pub(crate)` and justified by internal dispatch only.
