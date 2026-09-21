# Agent Rust Quality Fixes: Exact Duplicate Tool-Call Prevention

## Objective

Resolve the prior `src/agent.rs` audit items while preserving the synchronous runtime and provider continuation model. Replace any static bounded tool-loop mitigation with exact duplicate tool-call prevention: the agent may continue through any number of distinct tool calls, but an exact repeat of the same tool call identity and parameters is blocked.

## Key Constraints

- Do not add a static max iteration/tool-loop cap; distinct tool calls may continue without a fixed bound.
- Duplicate suppression is exact only: `id`, `name`, and parsed `arguments` must all be equal. If any value differs, including a different call ID or different `offset`/parameter value, the call continues normally.
- Duplicate fingerprinting must happen before `append_tool_call_event` and before `execute_tool_call`; duplicates must not be persisted as a second `tool_call`, must not emit activity events, and must not dispatch the tool.
- Keep the runtime synchronous; do not introduce async runtime dependencies.
- Preserve provider continuation behavior for non-duplicate tool calls.
- Preserve current event ordering unless this plan explicitly calls out and tests a change.
- Do not leak raw tool arguments/results in duplicate/cache/sink diagnostics.
- Do not suppress clippy with broad `allow` attributes.
- Remove dead compatibility code if it becomes unused and no external import exists.

## Task 1 — Add Regression Tests for Exact Duplicate Tool Calls

### What
Add failing tests that prove exact duplicate tool calls are blocked without imposing a static iteration bound.

### References
- `src/agent.rs`
  - existing test helpers: `ScriptedProvider`, `read_call`, `CapturingOutputSink`
  - existing tests: `agent_supports_multiple_tool_iterations`, `agent_continues_past_eight_tool_iterations`

### Acceptance Criteria
- A test with two identical `ToolCall` values (`id`, `name`, and parsed `arguments` all equal) proves the second call is not dispatched.
- The run returns a clear error or controlled failure state that identifies duplicate suppression without including raw arguments or tool output.
- Session events show only the first duplicate instance produced `tool_call`/`tool_result` execution events; the duplicate produces no second `tool_call` event.
- The duplicate produces no `ActivityEvent::Started`/`Finished` events and does not call `execute_tool_call`/`ToolRuntime`.
- A same-turn duplicate case is covered, not only a duplicate across continuation turns.

### Guardrails
- Must not assert on a static iteration count.
- Must not place raw `arguments` JSON, parsed sensitive values, or tool output in expected duplicate diagnostics.
- Must not make distinct calls fail just because the same tool name repeats.

### Verification
- `cargo test agent::tests::duplicate_tool_call_is_blocked_before_second_dispatch`
- `cargo test agent::tests::same_turn_duplicate_tool_call_is_blocked`

## Task 2 — Add Tests for Unlimited Distinct Continuations

### What
Add or adjust tests proving distinct tool calls may continue beyond prior static bounds when any identifying value or parameter differs.

### References
- `src/agent.rs`
  - `agent_continues_past_eight_tool_iterations`
  - `ToolCall { id, name, arguments }`

### Acceptance Criteria
- At least one test runs more than eight tool iterations with distinct calls and completes successfully.
- A test proves calls with the same `id` and `name` but different arguments, such as different `offset` values, are treated as distinct.
- A test proves calls with the same `name` and identical parsed arguments but different call IDs are treated as distinct and execute normally.

### Guardrails
- Do not add a `max_iterations`, `max_tool_turns`, `iteration >=`, or equivalent fixed cap/static bound.
- Do not weaken provider continuation payloads for non-duplicates.

### Verification
- `cargo test agent::tests::agent_continues_past_eight_tool_iterations`
- `cargo test agent::tests::tool_calls_with_different_arguments_are_not_duplicates`

## Task 3 — Implement Exact Duplicate Detection in the Tool Continuation Loop

### What
Track executed tool calls for the duration of one `AgentSession::run_print_with_tools_streaming_output` invocation and reject only exact duplicates.

Recommended design:
- Add a small private helper type in `src/agent.rs`, for example `ToolCallFingerprint`.
- Fingerprint fields must include exactly the duplicate identity values: `call.id`, `call.name`, and a canonical representation of parsed `call.arguments`.
- Canonicalize `serde_json::Value` structurally rather than by raw provider text when possible, so semantically parsed object params compare deterministically. Object key order from `serde_json` should not produce false negatives.
- Maintain a `HashSet<ToolCallFingerprint>` across the loop.
- Compute and insert the fingerprint before any side effect for that call: specifically before `append_tool_call_event`, before `ActivityEvent::Started`, and before `execute_tool_call`.
- If insertion fails, stop immediately and return a safe `anyhow` error such as `duplicate tool call suppressed`; do not append a second `tool_call` session event, do not emit activity events, and do not dispatch the tool.

### References
- `src/agent.rs`
  - `run_print_with_tools_streaming_output`
  - `execute_tool_call`
  - `append_tool_call_event`
  - `arguments_json_text`
- `src/AGENTS.md` synchronous runtime and diagnostics rules

### Acceptance Criteria
- First occurrence of an exact call executes normally.
- Exact duplicate is stopped before persistence, activity emission, and dispatch to `ToolRuntime`.
- Different params, including different `offset` or other argument fields, are allowed.
- Different call IDs are allowed even when tool name and parsed arguments are identical.
- No static bounded loop condition is introduced.
- Error text does not include raw argument JSON, parsed sensitive values, or tool result content.

### Guardrails
- Do not use pointer identity or debug formatting as the duplicate key.
- Do not compare only tool name or only name plus arguments.
- Do not persist or emit anything for the rejected duplicate call beyond the safe high-level error.
- Do not mutate provider `response_items` or `tool_results` ordering for non-duplicates.
- Do not add dependencies for this unless the standard library and `serde_json` are insufficient.

### Verification
- `cargo test agent::tests::duplicate_tool_call_is_blocked_before_second_dispatch`
- `cargo test agent::tests::tool_calls_with_different_arguments_are_not_duplicates`
- `cargo test agent::tests::agent_continues_past_eight_tool_iterations`

## Task 4 — Fix Sink Failure Partial-State Handling

### What
Make output sink failures produce consistent state and avoid continuing after a sink error. Focus on tool-result and activity-event sink paths, because text-delta sink errors are already captured through `sink_error`.

Recommended design:
- Add tests for sink failure during `ActivityEvent::Started`, `ActivityEvent::Finished`, and `OutputEvent::ToolResult`.
- Decide and document the invariant: once a sink error is observed, stop the run and do not continue to the provider.
- Prefer emitting/persisting durable session events only after sink-visible operations that can fail, or explicitly test the intended order if durable persistence must precede sink output.
- Ensure pending assistant chunks are flushed consistently before returning an error when text already streamed.

### References
- `src/agent.rs`
  - `run_print_with_tools_streaming_output`
  - `AgentOutputSink`
  - `AssistantChunkBatch`
  - tests around `streaming_sink_error_returns_after_provider_callback_without_final_output`

### Acceptance Criteria
- Sink errors in tool/activity paths return the sink error and do not make another provider request.
- No final `assistant_output` is recorded after sink failure.
- Event ordering remains stable for successful runs.
- Tests define expected partial persistence for each sink failure point.

### Guardrails
- Do not swallow sink errors.
- Do not execute tools after an `ActivityEvent::Started` failure.
- Do not leak tool arguments/results in sink-error diagnostics.

### Verification
- `cargo test agent::tests::sink_error_during_tool_result_stops_without_continuation`
- `cargo test agent::tests::sink_error_during_activity_started_stops_before_dispatch`
- `cargo test agent::tests::streaming_tool_turn_preserves_session_event_order`

## Task 5 — Improve Context Cache Error Diagnostics Safely

### What
Make context cache read/write failures observable enough for debugging without exposing sensitive prompt/tool contents.

### References
- `src/agent.rs`
  - `record_context_cache`
- `src/context` cache types, as needed for error types and messages
- existing tests:
  - `context_cache_records_provider_aware_keys`

### Acceptance Criteria
- Cache read failures and write failures are distinguished in session `context_cache` events, for example `read_error` vs `write_error`.
- Diagnostics include safe metadata only: status, provider/model-aware key, token estimate, and a short error category/message that does not include message contents or tool args/results.
- Cache miss followed by failed write does not report `miss_write` as if the write succeeded.
- Existing provider-aware cache key behavior remains unchanged.

### Guardrails
- Do not make cache failures fatal unless the existing runtime already treats them as fatal.
- Do not persist raw messages, prompts, tool args, or tool results in diagnostics.

### Verification
- `cargo test agent::tests::context_cache_records_write_error_status`
- `cargo test agent::tests::context_cache_records_provider_aware_keys`

## Task 6 — Reduce Clone Pressure in the Continuation Loop

### What
Remove unnecessary clones in `run_print_with_tools_streaming_output` while preserving ownership clarity and continuation payloads.

Likely targets:
- `self.model.clone()` and `messages.clone()` are probably required for `ProviderRequest`; keep unless request API changes locally.
- Avoid repeated `call.clone()` by borrowing for display metadata and moving `call.arguments` only at dispatch boundary.
- Avoid cloning `ToolResult` more than needed for output collection, session persistence, provider result construction, and sink output.
- Consider a helper that executes by reference or returns owned pieces to reduce clone fan-out.

### References
- `src/agent.rs`
  - `run_print_with_tools_streaming_output`
  - `execute_tool_call`
  - `tool_activity_metadata`
  - `tool_display_summary`

### Acceptance Criteria
- Clippy reports no warnings.
- Behavior and event ordering tests still pass.
- Any remaining clone has an ownership reason that is locally obvious.
- No broad refactor of provider request APIs unless necessary.

### Guardrails
- Correctness over micro-optimization.
- Do not introduce shared mutable state or lifetime-heavy abstractions just to remove harmless clones.
- Do not use `as any`, `unwrap` in production paths, or broad clippy allows.

### Verification
- `cargo clippy -- -D warnings`
- `cargo test agent::tests`

## Task 7 — Tighten `AgentSession` Invariants and Remove Dead Compatibility Code

### What
Make invalid `AgentSession` states harder to construct and clean up stale compatibility code if no longer needed.

Recommended design:
- Audit public fields on `AgentSession`; if public mutability is not required, make fields private and preserve builder/accessor methods used by callers.
- Validate or normalize `provider_id` and `model` in constructors/builders so empty values cannot silently propagate, or add a documented error path if changing `new` is too disruptive.
- Re-check `AssistantTextSink`, `AssistantOnlySink`, and compatibility wrappers. If retained, justify via external imports/callers; if unused, remove rather than adding allows.

### References
- `src/agent.rs`
  - `AgentSession`
  - `AssistantTextSink`
  - `AssistantOnlySink`
  - `run_print_with_tools` wrappers
- `tests/foundation.rs` if public API expectations need adjustment
- `src/lib.rs` for exported API surface

### Acceptance Criteria
- Empty provider/model handling is explicit and tested.
- Existing CLI/session construction still compiles.
- Any changed public API has corresponding integration-test or external import coverage.
- Dead compatibility code is removed if it has no remaining caller.

### Guardrails
- Avoid breaking public API unless tests and local call sites are updated intentionally.
- Do not hide dead code with additional `#[allow(dead_code)]`.
- Keep constructors ergonomic for current CLI use.

### Verification
- `cargo check`
- `cargo test agent::tests`
- `cargo test`

## Task 8 — Final Integrated Verification

### What
Run targeted and full quality checks after all fixes.

### References
- repository root
- `src/agent.rs`
- `tests/foundation.rs` if touched

### Acceptance Criteria
- Formatting, compilation, tests, and clippy all pass.
- No static loop bound was added.
- Duplicate suppression behavior is covered by tests.
- Distinct parameter calls and different call IDs continue normally.
- Sink failure, cache diagnostics, clone cleanup, and session invariants are covered or explicitly documented where testing is impractical.

### Guardrails
- Do not commit, branch, stash, or run destructive cleanup commands.
- Do not broaden scope into provider transport or TUI changes unless compilation requires call-site updates.

### Verification
Run in order:

```bash
cargo fmt --check
cargo check
cargo test agent::tests
cargo test
cargo clippy -- -D warnings
rg "max_iterations|max_tool_turns|iteration\s*>=|tool_turns\s*>=|loop_count\s*>=" src tests
```

## Key Assumptions

- Exact duplicate means all duplicate identity fields match: the same `id`, same `name`, and same parsed `arguments` values.
- Blocking a duplicate by returning a safe runtime error is acceptable because it prevents repeated execution without requiring a static loop cap.
- `serde_json::Value` equality/object ordering is sufficient for canonical duplicate comparison in this codebase; if implementation proves otherwise, add a local canonicalization helper and tests.
- Cache errors should remain non-fatal but observable.

## Open Risks / Unknowns

- Public-field changes to `AgentSession` may require broader call-site updates than `src/agent.rs`; inspect `src/lib.rs`, CLI construction, and integration tests before editing.
- The exact sink-failure persistence invariant needs to be chosen carefully to avoid breaking existing session replay expectations.
- Duplicate blocking error semantics may need CLI/TUI rendering follow-up if callers currently expect only provider/tool errors.
