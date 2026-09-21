# `src/agent.rs` Maintainability Refactor Implementation Plan

## Objective

Refactor `src/agent.rs` into smaller, behavior-preserving seams matching prior maintainability recommendations. Keep runtime synchronous, preserve provider/tool/session semantics, and avoid public crate API changes.

## Scope

**In scope**
- Move inline `src/agent.rs` tests to `src/agent/tests.rs`.
- Centralize session persistence warning/diagnostic helpers.
- Extract provider event collection from the main turn loop.
- Extract tool lifecycle execution from the main turn loop.
- Normalize `AgentSession` construction/configuration boundary.

**Out of scope**
- Async conversion or streaming architecture changes.
- Provider protocol, tool schema, session JSONL format, or output event changes.
- README/PRD/ADR updates unless implementation discovers a user-visible behavior change.
- New dependencies, unsafe code, public exports, or broad refactors outside `src/agent.rs`, `src/agent/*`, and narrowly necessary `src/agent_runner.rs` call sites.

## Evidence Snapshot

- **Observed:** `src/agent.rs` is 4,130 lines; inline `#[cfg(test)] mod tests` starts at line 961 and contains most of the file.
- **Observed:** Existing agent child modules already exist: `src/agent/prompt.rs`, `src/agent/tool_continuation.rs`, `src/agent/turn_state.rs`, `src/agent/util.rs`.
- **Observed:** Main loop in `AgentSession::run_print_with_tools_streaming_output_inner` owns request assembly, context usage output, provider stream callback handling, assistant chunk persistence, tool dispatch, hook diagnostics, session writes, and continuation state.
- **Observed:** Tests already pin critical order: `streaming_tool_turn_preserves_session_event_order`, `text_then_tool_flushes_assistant_chunk_before_tool_call`, `write_start_activity_happens_before_file_mutation_and_session_order_is_unchanged`, `assistant_delta_reaches_sink_before_best_effort_session_chunk_recording`, sink-error tests, hook tests, context-cache tests, and continuation tests.
- **Observed:** `src/agent_runner.rs` constructs two `AgentSession` values with duplicated provider/model/thinking/context/cache chaining.

## Global Guardrails

- Preserve exact order: provider stream event -> session write/flush where current code does it -> output event/activity event -> tool continuation state.
- Move code mechanically before renaming or redesigning.
- One extraction per patch where practical; stop after each patch if verification fails.
- Keep all new modules private to `agent` with `pub(super)`/private visibility unless a call site proves `pub(crate)` is necessary.
- Do not alter `ProviderRequest`, `ProviderEvent`, `ProviderToolResult`, `ToolResult`, `OutputEvent`, or session JSON payload shapes.
- Do not add `allow` attributes to hide unused code/imports. Remove dead imports after each patch.
- Do not touch `src/lib.rs` public exports. If implementation appears to require public API change, stop and request separate approval.

## Verification Ladder

Run narrow checks after each patch, then full checks at the end:

```bash
cargo fmt --check
cargo check
cargo test agent::
cargo test agent_runner::
cargo test --test foundation
cargo test
cargo clippy -- -D warnings
```

If `cargo test agent::` filter misses moved tests, use the exact test names listed in each task plus `cargo test` before proceeding.

---

## Task 0 — Baseline and Test Map

### What
Capture current working tree and baseline behavior before edits. Map existing tests to each extraction seam so refactor patches can rely on current characterization coverage.

### References
- `src/AGENTS.md`
- `src/agent.rs`
- `src/agent_runner.rs`
- `src/agent/turn_state.rs`
- `src/agent/tool_continuation.rs`
- `tests/foundation.rs`

### Acceptance Criteria
- `git status --short` is recorded before edits.
- Baseline results for formatting, check, agent tests, foundation tests, and full tests are recorded.
- Implementer identifies which existing tests protect stream/session/output/tool continuation ordering.
- No source edits happen until baseline is known or a pre-existing failure is explicitly reported.

### Guardrails
- Do not start code movement on ambiguous dirty changes without caller direction.
- Do not fix unrelated baseline failures inside this refactor.
- Do not skip baseline `cargo test` unless it is blocked; if blocked, record exact failure and stop for direction.

### Verification
```bash
git status --short
cargo fmt --check
cargo check
cargo test agent::
cargo test --test foundation
cargo test
```

---

## Task 1 — Move Inline Agent Tests to `src/agent/tests.rs`

### What
Mechanically move the entire inline `#[cfg(test)] mod tests` block from `src/agent.rs` into `src/agent/tests.rs`, then add `#[cfg(test)] mod tests;` near the other `mod` declarations in `src/agent.rs`.

### References
- `src/agent.rs` lines around `#[cfg(test)] mod tests`
- New file: `src/agent/tests.rs`
- Existing child module path convention: `src/agent/prompt.rs`, `src/agent/turn_state.rs`

### Acceptance Criteria
- Test code content is unchanged except indentation/import adjustments required by file-module form.
- Tests still access parent private items through `use super::*;` without broadening production visibility.
- `src/agent.rs` line count drops substantially and production code becomes easier to review.
- No runtime code behavior changes.

### Guardrails
- Do not rename tests or weaken assertions while moving.
- Do not make private agent helpers public to satisfy tests.
- Do not mix this patch with production extraction.

### Verification
```bash
cargo fmt --check
cargo test agent::tests::
cargo check
```

---

## Task 2 — Centralize Session Persistence Warnings and Diagnostics

### What
Extract session persistence warning state and diagnostic emission into a private agent child module, likely `src/agent/session_persistence.rs`. Replace scattered `session_persistence_warning_emitted` handling with one small helper object.

Suggested shape:
- `SessionPersistence<'a> { session: Option<&'a Session>, cwd: &'a Path, warning_emitted: bool }`
- `warn_once(&mut self, output_sink, error)`
- `try_record(&mut self, kind, payload, output_sink)` for best-effort session writes that should warn once
- `record_required(...)` only for writes that must still abort, such as initial user input
- `emit_replay_diagnostics(output_sink, diagnostics)`

### References
- `src/agent.rs`
  - `emit_session_replay_diagnostics`
  - `emit_session_persistence_warning_once`
  - `append_tool_call_event`
  - all `try_record_session_event` calls in `run_print_with_tools_streaming_output_inner`
  - initial required `record_session_event` for `SessionEventKind::UserInput`
- `src/agent/util.rs`
  - `AssistantChunkBatch`
- `src/sessions/mod.rs`
  - `record_session_event`, `try_record_session_event`, `SessionEventKind`, `SessionReadDiagnostic`

### Acceptance Criteria
- Persistence warnings still emit at most once per agent run.
- Required user-input persistence failure still aborts before provider run with same meaning.
- Best-effort provider response/tool/hook/context-cache/session-title diagnostics still warn instead of aborting unless current behavior aborts for sink errors.
- Existing session event payloads and event kinds are byte-shape compatible.
- `safe_error_message` remains used before user-visible persistence diagnostics.

### Guardrails
- Do not change session JSONL schema or event order.
- Do not make best-effort session failures abort provider/tool continuation.
- Do not move `AssistantChunkBatch` in this patch unless compiler ownership requires a tiny import-only adjustment.

### Verification
```bash
cargo fmt --check
cargo test agent::tests::session_persistence_warning_is_emitted_once_per_run
cargo test agent::tests::session_replay_read_diagnostics_emit_local_warning_without_provider_leak
cargo test agent::tests::streaming_tool_turn_preserves_session_event_order
cargo test agent::tests::text_then_tool_flushes_assistant_chunk_before_tool_call
cargo check
```

---

## Task 3 — Extract Provider Event Collector

### What
Move provider stream callback handling into a private module, likely `src/agent/provider_stream.rs`, with a collector function that mutates existing turn/output state and returns collected tool calls for the current provider turn.

Suggested contract:
- Inputs: provider, request, cancellation, output sink, `AgentRunOutput`, `AgentTurnState`, `AssistantChunkBatch`, `SessionPersistence`, context budget max tokens.
- Output: `Vec<ToolCall>` for current turn.
- Preserve current event order inside each `ProviderEvent` arm exactly.

### References
- `src/agent.rs`
  - provider `stream_result = provider.stream(request, &mut |event| { ... })` block
  - surrounding flush/error handling after stream result
- `src/agent/turn_state.rs`
- `src/agent/util.rs`
- New file: `src/agent/provider_stream.rs`

### Acceptance Criteria
- `ProviderEvent::TextDelta` still updates `output.text`, `turn_state`, assistant chunk batch, emits `OutputEvent::AssistantDelta`, then flushes when full.
- Sink error during assistant delta still flushes pending assistant chunks before returning the sink error.
- `ProviderEvent::Usage` still emits context usage and updates `output.usage`.
- `ProviderEvent::ToolCall` still flushes assistant chunks before the tool call is processed.
- `ProviderEvent::ResponseItem` still updates `turn_state`, flushes text, then records `ProviderResponseItem` best-effort.
- Cancellation checks still happen inside callback and after stream completion.

### Guardrails
- Do not alter provider request construction or tool continuation in this patch.
- Do not batch, reorder, or drop output events.
- Do not convert provider streaming to async or channels.

### Verification
```bash
cargo fmt --check
cargo test agent::tests::assistant_delta_reaches_sink_before_best_effort_session_chunk_recording
cargo test agent::tests::streaming_sink_error_returns_after_provider_callback_without_final_output
cargo test agent::tests::text_then_tool_flushes_assistant_chunk_before_tool_call
cargo test agent::tests::context_usage_refreshes_from_provider_usage_input_tokens
cargo test agent::tests::cancellation_during_provider_callback_stops_before_tool_dispatch
cargo check
```

---

## Task 4 — Extract Tool Lifecycle Helpers

### What
Mechanically move tool lifecycle helper types/functions into `src/agent/tool_lifecycle.rs` without first changing the loop shape.

Move candidates:
- `StartedToolActivity`
- `emit_tool_started`
- `emit_tool_finished`
- `ToolExecutionOutcome`
- `before_hook_failure_activity_result`
- `execute_tool_call`
- `emit_hook_diagnostics`
- `append_tool_call_event`

### References
- `src/agent.rs` helper block after session diagnostic helpers
- `src/agent/tool_continuation.rs`
- `src/hooks.rs`
- `src/output.rs`
- `src/tools/`
- New file: `src/agent/tool_lifecycle.rs`

### Acceptance Criteria
- Helper behavior and signatures stay as close as possible to current code.
- No provider-visible tool result content changes.
- Hook diagnostic persistence/output order remains unchanged.
- Activity started/finished metadata remains unchanged.
- Main loop compiles with import changes only.

### Guardrails
- Do not combine mechanical move with loop extraction.
- Do not make helper functions broader than `pub(super)`.
- Do not alter hook block/fail semantics or local blocked-tool provider result behavior.

### Verification
```bash
cargo fmt --check
cargo test agent::tests::hooks_warn_continue_and_do_not_change_provider_tool_output
cargo test agent::tests::before_hook_block_prevents_target_tool_dispatch
cargo test agent::tests::before_hook_fail_emits_local_diagnostic_and_skips_tool_dispatch
cargo test agent::tests::after_hook_fail_preserves_tool_result_and_stops_before_provider_continuation
cargo test agent::tests::lifecycle_events_wrap_tool_result_without_persistence_or_provider_changes
cargo check
```

---

## Task 5 — Extract Tool Lifecycle Runner

### What
After helper movement is stable, extract the `for (tool_index, call) in tool_calls...` loop into a runner function or small `ToolLifecycleRunner` in `src/agent/tool_lifecycle.rs`.

Suggested contract:
- Inputs: current iteration, collected tool calls, tools, hooks, session persistence, cwd/session context, output sink, cancellation, mutable `AgentTurnState`, mutable `AgentRunOutput`.
- Output: `Vec<ProviderToolResult>` for `turn_state.finish_tool_iteration(...)`.
- Runner owns start activity -> dispatch/hooks -> finish activity -> output `ToolResult` -> continuation result sequencing.

### References
- `src/agent.rs`
  - tool processing loop inside `run_print_with_tools_streaming_output_inner`
- `src/agent/tool_lifecycle.rs`
- `src/agent/turn_state.rs`
- `src/agent/tool_continuation.rs`

### Acceptance Criteria
- Tool call session event is recorded before local function-call replay append exactly as before.
- Tool start output/activity still happens before dispatch and before file mutation.
- Tool finish activity still happens before visible `OutputEvent::ToolResult`.
- Provider continuation still receives raw `ProviderToolResult` content, not display-formatted text.
- Before-hook fail still skips dispatch and stops before provider continuation.
- After-hook block/fail still preserves tool result output, then stops before provider continuation.
- Duplicate tool-call detection remains in `AgentTurnState` and still blocks before second dispatch.

### Guardrails
- Do not move duplicate detection out of `AgentTurnState`.
- Do not change continuation iteration counting.
- Do not widen tool runtime, cwd, hook payload, or subagent behavior.
- Do not change sink-error propagation semantics.

### Verification
```bash
cargo fmt --check
cargo test agent::tests::write_start_activity_happens_before_file_mutation_and_session_order_is_unchanged
cargo test agent::tests::write_tool_start_event_precedes_result_and_provider_gets_raw_output
cargo test agent::tests::edit_tool_start_event_precedes_failure_result_and_provider_gets_raw_error
cargo test agent::tests::sink_error_during_activity_started_stops_before_dispatch
cargo test agent::tests::sink_error_during_activity_finished_stops_without_continuation
cargo test agent::tests::sink_error_during_tool_result_stops_without_continuation
cargo test agent::tests::duplicate_tool_call_is_blocked_before_second_dispatch
cargo test agent::tests::same_turn_duplicate_tool_call_is_blocked
cargo test agent::tests::agent_continues_past_former_provider_tool_budget
cargo check
```

---

## Task 6 — Normalize `AgentSession` Construction and Config Boundary

### What
Make session construction explicit and less duplicated while preserving current public wrappers. Introduce a small crate-private configuration/input type if it reduces repeated provider/model/thinking/context/cache setup without exposing internals.

Suggested approach:
1. Add a crate-private `AgentSessionConfig` or `AgentSessionInit` in `src/agent.rs` or `src/agent/config.rs` containing provider id, model, context budget, thinking level, and optional context cache dir.
2. Keep existing public/test constructors as wrappers.
3. Have prompt-rendering constructors call one internal constructor that accepts already-rendered system prompt plus config.
4. Update `src/agent_runner.rs` to compute shared runtime config once, then build:
   - base parent agent for subagent execution without rendered subagent-profile prompt section, preserving current behavior
   - provider-facing parent agent with rendered subagent profiles and optional primary-agent prompt append

### References
- `src/agent.rs`
  - `AgentSession` fields
  - `new`, `try_new`, `new_with_prompt_dir`, `new_with_prompt_dir_and_subagents`
  - `with_provider_id`, `with_context_budget`, `with_context_cache_dir`, `with_thinking_level`
- `src/agent_runner.rs`
  - `run_provider_once_streaming`
  - `new_parent_agent_with_subagent_profiles`
  - `append_primary_agent_to_main_prompt`
- `tests/foundation.rs` if public surface risk appears

### Acceptance Criteria
- Existing public constructors and compatibility wrappers remain available with same signatures.
- No new public crate exports are added.
- Provider id/model normalization remains unchanged, including empty fallback behavior.
- `run_provider_once_streaming` no longer duplicates the same provider/thinking/context/cache chain in two places.
- Base subagent parent and provider-facing parent prompts remain intentionally different where current code differs.
- Primary-agent prompt append still applies only to provider-facing parent agent.

### Guardrails
- Do not change prompt template rendering order or subagent-profile prompt placement.
- Do not alter provider credential routing or model selection.
- Do not make `AgentSession` fields public.
- Do not remove builder methods unless all external/public compatibility implications are reviewed separately.

### Verification
```bash
cargo fmt --check
cargo test agent::tests::agent_session_normalizes_empty_provider_and_model
cargo test agent_runner::primary_agent_tests::
cargo test --test foundation
cargo check
```

---

## Task 7 — Final Integration, Dead Code Cleanup, and Full Verification

### What
Re-read modified files, remove unused imports/dead helpers, and run full verification. Review diff for accidental behavior/schema/public API changes.

### References
- `src/agent.rs`
- `src/agent/tests.rs`
- New `src/agent/*.rs` modules created by this plan
- `src/agent_runner.rs`
- `tests/foundation.rs`

### Acceptance Criteria
- `src/agent.rs` contains public agent API and high-level orchestration only; extracted modules own cohesive private details.
- No unused imports, dead exports, or broad visibility introduced for convenience.
- No public crate surface changed.
- All existing agent, runner, foundation, and full test suite checks pass.
- Final diff is reviewable as mechanical extraction plus narrow construction cleanup.

### Guardrails
- Do not fold unrelated style rewrites into final cleanup.
- Do not delete any file without `rg` reference verification.
- Do not update docs/README unless a behavior change was intentionally approved in a new scope.

### Verification
```bash
cargo fmt --check
cargo check
cargo test agent::
cargo test agent_runner::
cargo test --test foundation
cargo test
cargo clippy -- -D warnings
git diff --check
git diff --stat
```

## Dependencies and Risks

- Task 1 first reduces review noise for all later production diffs.
- Task 2 before Tasks 3/5 reduces repeated warning plumbing in extracted stream/tool modules.
- Task 3 before Task 5 keeps provider-event and tool-lifecycle seams independent.
- Task 6 last because construction cleanup touches `src/agent_runner.rs` and should not mix with turn-loop extractions.
- Main risk: borrow complexity around `output_sink`, `AssistantChunkBatch`, and persistence helper. Mitigation: keep helper APIs narrow, pass mutable references explicitly, and rely on existing order-sensitive tests after each patch.
- Main regression risk: subtle event ordering changes. Mitigation: run named order tests after each extraction, then full `cargo test` and `cargo clippy -- -D warnings`.
