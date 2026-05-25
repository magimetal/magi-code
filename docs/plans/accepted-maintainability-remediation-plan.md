# Accepted Maintainability Remediation Implementation Plan

## Objective

Implement accepted Rust maintainability remediation tasks in recommended order while preserving behavior, provider/tool safety boundaries, session compatibility, TUI display-only semantics, and public crate surface.

## Mode / Scope

- Mode: `PLAN_CREATION`.
- Repo: `/Users/magimetal/Dev/magi-code`.
- No PRD/ADR: internal refactor only.
- Implementation target: private, incremental Rust refactors with tests before risky movement.
- No intended user-visible behavior changes.

## Evidence Baseline

Observed during planning:

- `Cargo.toml` uses Rust 2024, `rust-version = "1.88.0"`, one lib `magi_code`, one bin `magi-code`.
- `src/AGENTS.md`: runtime remains blocking/synchronous; do not widen cwd/root/session paths, shell execution, subagent nesting, skill exposure, provider loops, or event drains without safety tests.
- `src/tools/AGENTS.md` and `src/tools/AGENTS_CUSTOM.MD`: bash must keep cwd preflight, timeout, process-tree termination, bounded output, and redaction-aware display metadata.
- `src/tui/AGENTS.md`: `MissionControlState` is display-only and must not be serialized into sessions or provider messages.
- `src/providers/AGENTS.md`: provider request bodies, auth routing, SSE parsing, retry ordering, and reasoning/tool continuation semantics are compatibility-sensitive.
- `rg '#\[allow(dead_code)\]' src` currently finds allows in `src/agent.rs`, `src/output.rs`, `src/tools/mod.rs`, and `src/providers/request.rs`.
- `src/subagents/mod.rs` repeats `failed_result(...)` plus failed activity finish handling in several early-return branches inside `run_one_subagent`.
- `src/tools/bash.rs` and `src/hooks.rs` duplicate platform shell invocation, cwd preflight tokenization, parent/absolute path checks, and Windows drive detection.
- `src/tui/input.rs` is 2712 lines and contains a large modal-priority key handler ladder.
- `src/tui/mod.rs` is 3690 lines and still owns controller/app lifecycle, worker handling, submit/login/model/session command orchestration, and many tests.
- `src/tui/state.rs` is 4647 lines; some submodules already exist under `src/tui/state/`, but the parent still owns many state domains and caches.
- `src/providers/request.rs` keeps `messages`, `response_items`, `tool_results`, and `conversation_items` as public fields with refresh helpers, so request invariants can drift if callers mutate fields directly.

## Global Guardrails

- Before implementation, re-read `src/AGENTS.md` and relevant child docs: `src/tools/AGENTS.md`, `src/tools/AGENTS_CUSTOM.MD`, `src/tui/AGENTS.md`, `src/providers/AGENTS.md`.
- Keep each task independently compile-safe and revertible.
- Add characterization tests before moving behavior that lacks focused coverage.
- Do not widen cwd/root access, shell execution, hook payloads, subagent limits/nesting, skill access, provider loops, or event channels.
- Do not serialize TUI focus/layout/render/modal state into JSONL sessions or provider payloads.
- Do not alter provider request body shape, Codex/custom auth routing, reasoning continuation order, tool schemas, or public binary target.
- Do not add dependencies, async runtime, new binaries, public exports, or feature gates for this remediation.
- Remove unused imports/exports/helpers introduced by each slice before marking it done.

## Prerequisite — Baseline and Worktree Safety

### What

Capture current state before remediation so refactor failures are separable from pre-existing failures.

### References

- `Cargo.toml`
- `src/AGENTS.md`
- `src/tools/AGENTS.md`
- `src/tools/AGENTS_CUSTOM.MD`
- `src/tui/AGENTS.md`
- `src/providers/AGENTS.md`

### Acceptance Criteria

- Worktree status is recorded before edits.
- Baseline command failures, if any, are captured as pre-existing and not refactored through silently.
- Implementation proceeds task-by-task, not as one broad rewrite.

### Guardrails

- Do not commit, branch, stash, or run destructive operations.
- Use `trash` over `rm` if any later file deletion becomes necessary.

### Verification

```bash
git status --short
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

---

## Task 1 — Audit, Remove, or Justify `#[allow(dead_code)]`

### What

Review every `#[allow(dead_code)]` and make each outcome explicit:

1. Remove the allow when code is truly used after visibility/test adjustment.
2. Delete code only if repository-wide search proves no references and compatibility is not intentional.
3. Retain a narrow allow only with a nearby rationale plus test/import evidence where practical.

Current targets from planning:

- `src/agent.rs`: `AssistantTextSink`, `run_print_with_tools`, `run_print_with_tools_streaming`.
- `src/output.rs`: `ActivityStatus` variants used by live/TUI paths but not every target.
- `src/tools/mod.rs`: `ToolRuntime::new`, `ToolRuntime::dispatch`.
- `src/providers/request.rs`: `ProviderRequest::new`, `with_response_items`, `with_tool_results`.

### References

- `src/agent.rs`
- `src/output.rs`
- `src/tools/mod.rs`
- `src/providers/request.rs`
- `src/lib.rs`
- `tests/foundation.rs`

### Acceptance Criteria

- `rg '#\[allow\(dead_code\)\]' src` returns only allows with current, specific compatibility/test rationale; no vague or stale comments remain.
- No broad crate/module-level dead-code allow is added.
- If a helper is removed, `rg` proves no references remain before deletion.
- If an allow is retained for compatibility, at least one focused test or documented import path explains why removal is unsafe.
- Public crate exports in `src/lib.rs` remain stable unless `tests/foundation.rs` proves a contraction is safe.

### Guardrails

- Do not change provider/tool/TUI behavior to silence dead-code warnings.
- Do not make private internals public only to avoid dead-code warnings.
- Do not hide warnings with broader `allow` attributes.

### Verification

```bash
rg '#\[allow\(dead_code\)\]' src
cargo test providers::request::tests::
cargo test tools::tests::
cargo test agent::tests::
cargo test --test foundation
cargo fmt --check
cargo check
```

---

## Task 2 — Consolidate Subagent Failure Construction

### What

Reduce repeated failed-subagent result/activity handling in `src/subagents/mod.rs` without changing output JSON, metadata, session artifact fields, activity status, or cancellation behavior.

Recommended implementation:

- Add one private helper near `run_one_subagent`, e.g. `finish_failed_subagent(...)`, that:
  - builds `failed_result(...)`,
  - emits `ActivityEvent::Finished { status: ActivityStatus::Failed }`,
  - preserves `id`, `task`, `cwd`, and error text exactly.
- Replace repeated early-return branches for child-agent creation, session creation, tool clone, and run failure where the helper fits mechanically.
- Keep `failed_result(...)` itself if tests or readability benefit; otherwise fold it into the new helper only if all call sites remain clear.

### References

- `src/subagents/mod.rs`
- `src/tools/AGENTS.md` for subagent bounds and child cwd safety
- Existing tests in `src/subagents/mod.rs`

### Acceptance Criteria

- `SubagentTaskResult` for failures is byte-for-byte equivalent after JSON serialization except for formatting generated by existing serializers.
- Failed subagent tasks still emit exactly one failed activity finish for each started task.
- Summary counts (`total`, `completed`, `failed`) remain unchanged.
- Child cwd resolution, max task count, concurrency cap, nesting limit, session creation, changed-file reporting, and cancellation checks are untouched.
- Repeated failure-return boilerplate in `run_one_subagent` is materially reduced.

### Guardrails

- Do not alter `MAX_SUBAGENT_TASKS`, `MAX_SUBAGENT_CONCURRENCY`, or `MAX_SUBAGENT_DEPTH`.
- Do not change `resolve_child_cwd` or absolute-path settings.
- Do not route subagent dispatch around `ToolDispatchContext`.

### Verification

```bash
cargo test subagents::tests::
cargo test parallel_subagents
cargo fmt --check
cargo check
```

---

## Task 3 — Extract Shared Shell Invocation and Cwd Preflight

### What

Create one crate-private implementation for platform shell selection and cwd-scope preflight shared by built-in `bash` and hooks.

Recommended implementation:

- Add a crate-private module with a non-confusing name, e.g. `src/shell_runtime.rs` or `src/command_shell.rs` (avoid colliding semantically with existing `src/shell.rs` REPL state).
- Move shared pieces from `src/tools/bash.rs` and `src/hooks.rs`:
  - `ShellInvocation`,
  - `shell_invocations()`,
  - `try_shell_invocations(...)`,
  - `has_parent_directory_component(...)`,
  - `is_absolute_or_drive_qualified_path(...)`,
  - `cwd_scope_path_candidate(...)`,
  - `has_windows_drive_prefix(...)`,
  - `shell_like_tokens(...)`,
  - a `preflight_bash_cwd_scope(command, allow_absolute_paths)` helper with identical error text.
- Share shell spawning with a small stdin policy if it stays simple:
  - tools bash uses `stdin(Stdio::null())`,
  - hooks use `stdin(Stdio::piped())`.
- Keep bounded pipe reading and process-tree termination in `src/tools/process.rs`; do not redesign hook stdin handling in this pass.

### References

- `src/tools/bash.rs`
- `src/hooks.rs`
- `src/tools/process.rs`
- `src/tools/AGENTS.md`
- `src/tools/AGENTS_CUSTOM.MD`

### Acceptance Criteria

- Tools bash and hooks call the same cwd preflight logic and receive the same rejection messages for denied shell expansion, unsafe `cd`, parent-directory components, and absolute paths when disabled.
- Unix shell remains `/bin/bash -lc`; Windows fallback remains `pwsh` then `powershell.exe`.
- Bash still uses null stdin; hooks still receive JSON on stdin.
- Output byte limits, timeout handling, process-tree termination, cleanup warnings, and metadata keys remain unchanged.
- Duplicate preflight helper copies are removed from `src/tools/bash.rs` and `src/hooks.rs`.

### Guardrails

- Do not widen allowed shell syntax or cwd escape handling.
- Do not change hook payload redaction or failure policy behavior.
- Do not add unbounded output or longer timeouts.
- Do not make shell execution an OS sandbox claim; keep existing conservative-preflight semantics.

### Verification

```bash
cargo test tools::bash::tests::
cargo test hooks::tests::
cargo test bash_captures_stdout_stderr_and_exit_code
cargo test hook_runtime_sends_json_on_stdin_and_respects_cwd
cargo fmt --check
cargo check
```

---

## Task 4 — Split TUI Modal Key Handlers

### What

Extract modal-specific key handling from `src/tui/input.rs` into a focused private module while preserving modal priority and returned `InputAction`s.

Recommended implementation:

- Add `src/tui/input_modal.rs` or a similarly scoped sibling module.
- Move modal branches in current priority order:
  1. session picker,
  2. skills modal,
  3. system prompt modal,
  4. logout confirmation,
  5. custom-provider replacement confirmation,
  6. custom-provider setup,
  7. active login,
  8. login picker,
  9. model picker.
- Provide a helper such as `handle_modal_key(key, state, modal_viewports) -> Option<InputAction>`.
- Leave prompt editing, autocomplete, action keybindings, and transcript/activity navigation in `src/tui/input.rs`.

### References

- `src/tui/AGENTS.md`
- `src/tui/input.rs`
- `src/tui/keybindings.rs`
- `src/tui/state.rs`
- `src/tui/state/modal.rs`

### Acceptance Criteria

- `handle_key_inner` first delegates to modal handling and returns immediately when a modal consumes the key.
- Modal priority is unchanged; a visible earlier modal still wins over later prompt/autocomplete handling.
- Existing status strings and `InputAction` variants remain unchanged.
- No execution authority moves into the modal module; it only mutates display state and returns actions.
- Tests cover at least one key path for each extracted modal family or preserve existing tests that already do.

### Guardrails

- Do not make TUI required for non-TUI modes.
- Do not serialize modal state into sessions/provider messages.
- Do not change login/logout/model command behavior while moving key handlers.

### Verification

```bash
cargo test tui::input::tests::
cargo test logout_picker_escape_preserves_auth_runtime_state_and_workers
cargo test tui_custom_provider_login_setup_persists_metadata_without_worker
cargo test submit_system_prompt_opens_modal_without_worker_or_session_event
cargo fmt --check
cargo check
```

---

## Task 5 — Split TUI Controller Helpers

### What

Continue reducing `src/tui/mod.rs` by extracting controller-only helpers that do not own provider/session semantics.

Recommended sequence:

1. Extract worker outcome/final-event helpers to `src/tui/worker.rs` if signatures stay private and mechanical:
   - `WorkerState`,
   - `WorkerOutcomeState`,
   - `WorkerFinalEvent`,
   - `send_completion(...)`,
   - `apply_worker_final_event(...)` only if it does not create circular state imports.
2. Extract submit command classification to `src/tui/submit_command.rs` if not already clean enough in `mod.rs`:
   - `TuiSubmitCommand`,
   - `tui_submit_command(...)`,
   - `slash_command_token(...)`,
   - idle-only command checks.
3. Leave actual side effects in `MissionControlApp` methods unless extraction can be done without broad borrowing work.

### References

- `src/tui/AGENTS.md`
- `src/tui/mod.rs`
- `src/tui/events.rs`
- `src/tui/event_delivery.rs`
- `src/tui/session_commands.rs`
- `src/tui/primary_agent_startup.rs`
- `src/agent_runner.rs`

### Acceptance Criteria

- `MissionControlApp::run`, `submit`, login/model/session flows, cancellation, and worker lifecycle behave unchanged.
- Normal prompt execution still uses `run_provider_once_streaming` through the existing blocking worker thread.
- Critical events remain non-lossy per `src/tui/AGENTS.md`.
- Existing TUI tests compile with only import/path updates.
- `src/tui/mod.rs` loses cohesive helper blocks without creating public TUI APIs.

### Guardrails

- Do not bypass `agent_runner.rs`.
- Do not change channel capacity, event-drain loops, cancellation semantics, or provider worker thread model.
- Do not move command execution into autocomplete/input/render modules.
- If Rust borrowing pressure forces broad redesign, stop after the mechanical helper extraction and defer remainder.

### Verification

```bash
cargo test tui::tests::
cargo test worker_handle_is_joined_after_run_finished
cargo test submit_idle_only_commands_reject_while_provider_run_active
cargo test provider_ready_becomes_false_when_refresh_fails_before_prompt_run
cargo fmt --check
cargo check
```

---

## Task 6 — Decompose `MissionControlState` Incrementally

### What

Continue decomposing `MissionControlState` along existing `src/tui/state/` seams without changing display behavior.

Recommended sequence:

1. Move cohesive methods, not fields first, where submodules already exist:
   - transcript visual text/cache/scroll helpers to `state/transcript_state.rs`,
   - activity detail/tree scroll/cache helpers to `state/activity_state.rs`,
   - prompt cursor/scroll helpers to `state/prompt_state.rs`,
   - modal open/close/selection helpers to `state/modal.rs`.
2. Only after method movement is stable, consider grouping fields into nested private structs for one domain at a time.
3. Do not force full decomposition in one pass; stop after the first domain that yields clear size/ownership improvement with tests green.

### References

- `src/tui/AGENTS.md`
- `src/tui/state.rs`
- `src/tui/state/activity_state.rs`
- `src/tui/state/transcript_state.rs`
- `src/tui/state/prompt_state.rs`
- `src/tui/state/modal.rs`
- `src/tui/render*.rs`
- `src/tui/input.rs`
- `src/tui/mouse.rs`

### Acceptance Criteria

- `MissionControlState` remains the central display state type consumed by input/render/mouse modules.
- Extracted methods remain behavior-preserving and covered by existing or moved tests.
- Transcript rendering, activity tree selection/scrolling, prompt cursor movement, toast, and modal behavior are unchanged.
- No TUI state is persisted to sessions/provider messages.
- Field grouping is limited to one domain per implementation slice and only if it reduces direct field mutation without broad churn.

### Guardrails

- Do not rewrite render/input logic just to achieve a cleaner state split.
- Do not introduce trait-heavy abstractions or generic controllers.
- Do not change status text, keybindings, scroll amounts, cache invalidation semantics, or visual rendering output.

### Verification

```bash
cargo test tui::state::tests::
cargo test tui::input::tests::
cargo test tui::render_transcript::tests::
cargo test tui::render_activity::tests::
cargo fmt --check
cargo check
```

---

## Task 7 — Decide and Enforce `ProviderRequest` Single-Source/Invariants

### What

Remove or constrain the current drift risk between `ProviderRequest` compatibility fields and ordered conversation items.

Recommended implementation path:

1. Add characterization tests first for every body-building path that depends on current fields:
   - Codex responses request with messages,
   - custom chat-completions conversion,
   - ordered response item + tool result continuation,
   - no-tools title/model request.
2. Choose one source of truth:
   - preferred: `conversation_items` owns request content order; compatibility accessors derive `messages`, `response_items`, and `tool_results`, or
   - interim: keep compatibility fields but make them private and refresh only through constructors/builders, with `debug_assert`/test helpers proving consistency.
3. Replace direct field mutation call sites with builder/accessor methods.
4. Keep public provider module private to crate; do not add new public exports.

### References

- `src/providers/AGENTS.md`
- `src/providers/request.rs`
- `src/providers/openai.rs`
- `src/providers/mod.rs`
- `src/agent.rs`
- `src/agent/provider_stream.rs`
- `src/agent/tests.rs`

### Acceptance Criteria

- Provider request body JSON remains identical for Codex and custom providers under existing tests.
- Prior reasoning/function-call response items still precede matching tool outputs on continuation.
- `ProviderRequest` cannot be left inconsistent by normal crate call sites.
- `new_without_tools(...)` still disables tool definitions for title/model helper requests.
- Any retained compatibility fields have explicit invariant tests and are no longer freely mutable unless required by a documented crate-internal call site.

### Guardrails

- Do not drop encrypted reasoning, tool-call assembly, response-item propagation, or retry ordering.
- Do not route credentials differently.
- Do not make provider parsing depend on tool execution internals.
- If full single-source conversion expands beyond request construction, stop at invariant enforcement and create a follow-up plan instead of broad provider rewrites.

### Verification

```bash
cargo test providers::request::tests::
cargo test providers::tests::request_construction_targets_openai_responses_streaming
cargo test providers::tests::codex_compatible_request_construction_targets_chatgpt_backend
cargo test providers::tests::openai_compatible_chat_body_converts_response_tool_items_to_chat_messages
cargo test providers::tests::openai_compatible_chat_body_deduplicates_chat_and_response_tool_calls
cargo test agent::tests::agent_continues_after_one_tool_result_and_records_session_events
cargo fmt --check
cargo check
```

---

## Final Verification and Diff Audit

### What

Run full verification after all accepted slices that remain in scope are complete. Inspect the diff for behavior drift and dead code.

### Acceptance Criteria

- All task acceptance criteria are met or explicitly deferred with a scope-reduction note.
- No user-facing behavior changes are introduced.
- No cwd/root/shell/subagent/provider/session/TUI safety boundary is widened.
- No new dead imports, unused exports, unused helpers, broad allows, or duplicate helper copies remain.
- README remains unchanged unless implementation accidentally creates user-visible behavior; if so, stop and reassess scope.

### Verification

```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
rg '#\[allow\(dead_code\)\]' src
rg 'spawn_platform_shell|shell_like_tokens|has_parent_directory_component|is_absolute_or_drive_qualified_path' src/tools/bash.rs src/hooks.rs src
cargo run --bin magi-code -- --help
git diff -- src tests Cargo.toml README.md
```

## Scope Reductions / Split Points

- Task 6 (`MissionControlState`) is intentionally one-domain-at-a-time. Full state decomposition is too risky for one pass.
- Task 7 (`ProviderRequest`) may stop at private-field invariant enforcement if full single-source conversion starts touching provider transport/stream semantics broadly.
- No Cargo dependency/feature cleanup is included; this plan only addresses the accepted seven remediation recommendations.
