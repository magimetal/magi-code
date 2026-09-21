# Remove Fixed Provider Tool-Continuation Cap Implementation Plan

## Objective
Remove the fixed local provider/tool continuation budget that emits `provider tool continuation budget exceeded after 32 iterations`, while preserving provider/tool correctness checks and normal completion/error/cancellation/context-limit behavior from PRD-0020.

## Scope
- Plan only; implementation must be narrowly scoped to the provider/tool continuation loop, focused tests, and README only if user-visible docs require it.
- Runtime stays blocking/synchronous. No async runtime, new dependency, new timeout, config knob, or replacement fixed numeric continuation cap.
- Preserve non-budget guardrails: provider errors, malformed/invalid tool calls, duplicate tool-call detection, response-item/tool-result ordering, tool/runtime safety, sink errors, cancellation/runtime interruption, persistence errors, and context-budget failures.

## Evidence Read During Planning
- `AGENTS.md`, `src/AGENTS.md`, `src/providers/AGENTS.md`, `src/tools/AGENTS.md`, `docs/AGENTS.md`
- `docs/prd/0020-remove-fixed-provider-tool-continuation-cap.md`
- `src/agent.rs`, especially `MAX_PROVIDER_TOOL_CONTINUATIONS`, `AgentSession::run_print_with_tools_streaming_output`, duplicate tool-call checks, and existing continuation tests.
- `src/agent_runner.rs` provider runner wiring.
- `tests/foundation.rs`
- `README.md`

## Exact Search Targets Before Editing
Run these searches first and use the results to constrain the diff:

```sh
rg -n "MAX_PROVIDER_TOOL_CONTINUATIONS|provider tool continuation budget exceeded|continuation budget|32 iterations" src tests README.md docs
rg -n "agent_continues_past_eight_tool_iterations|provider_tool_loop_stops_at_continuation_budget|duplicate_tool_call_is_blocked|conflicting_duplicate_tool_call_id" src/agent.rs
rg -n "with_response_items|with_tool_results|function_call_output_item|has_function_call_item|ToolCallFingerprint" src/agent.rs src/agent src/providers
```

Acceptance for this discovery step: every production reference to the removed fixed budget is identified; README is confirmed to either need no change or only a small behavior note; duplicate/correctness tests remain located before any edits. Do not edit files outside the implementation scope based only on broad search results.

## Implementation Tasks

### 1. Remove the fixed continuation budget from the agent loop
**What**
- In `src/agent.rs`, delete `const MAX_PROVIDER_TOOL_CONTINUATIONS: usize = 32;` if no longer used.
- In `AgentSession::run_print_with_tools_streaming_output`, remove only the pre-request budget check:
  - `if iteration >= MAX_PROVIDER_TOOL_CONTINUATIONS && !continuation_results.is_empty() { ... }`
- Keep `iteration` if still needed for `activity_id_for_call(iteration, tool_index, &call)` and preserve `iteration += 1` after tool execution.
- Do not add any replacement numeric limit, timeout, environment setting, CLI flag, or recursion guard for consecutive provider/tool continuations.

**References**
- `src/agent.rs`: top-level constant and loop around `ProviderRequest::new(...).with_response_items(...).with_tool_results(...)`
- `src/agent/tool_continuation.rs`: continuation item helpers used by the loop; inspect only unless tests expose a bug.

**Acceptance criteria**
- No production code emits `provider tool continuation budget exceeded after 32 iterations` or an equivalent fixed-count continuation-budget error.
- Loop termination remains provider completion (`tool_calls.is_empty()`), provider/tool/sink/persistence/context errors, or external runtime interruption.
- Provider request construction still accumulates `conversation_items` and sends only current `continuation_results` for the next request.

**Guardrails**
- Do not weaken `seen_tool_calls`, `seen_tool_call_ids`, `has_function_call_item`, or function-call output ordering.
- Do not change tool execution semantics or filesystem/shell safety.
- Do not add public exports.

**Verification**
- Covered by the targeted tests in Tasks 2 and 3.

### 2. Replace the fixed-budget regression test with a >32-cycle success regression
**What**
- In `src/agent.rs` tests, replace `provider_tool_loop_stops_at_continuation_budget` with a success test such as `agent_continues_past_former_provider_tool_budget`.
- Script more than 32 valid provider/tool cycles using unique read calls, then a final assistant completion response:
  - create `file.txt`
  - build responses for a count such as `40` valid `read_call(&format!("call_{index}"))` turns
  - append a final response containing `ProviderEvent::TextDelta("done".to_string())` and `ProviderEvent::Done`
- Run through `AgentSession::run_print_with_tools` or `run_print_with_tools_streaming_output` with `ToolRuntime::new(temp.path())`.
- Assert final output and continuation behavior:
  - `output.text == "done"`
  - `output.tool_results.len() == 40`
  - every scripted tool result is recorded, e.g. `output.tool_results.iter().map(|result| result.call_id.as_str()).collect::<Vec<_>>() == (0..40).map(|index| format!("call_{index}")).collect::<Vec<_>>()` or an equivalent assertion using existing result fields
  - `provider.requests().len() == 41`
  - no error string is produced because the run succeeds.
- Add request-shape assertions around the former boundary to prove continuation payload correctness after 32:
  - note that `provider.requests()` is zero-based: request index `0` is the initial provider request, request index `32` is the request after 32 prior provider calls, and request index `33` is the first request strictly beyond the former 32-continuation boundary
  - request index `32` and `33` both exist
  - request `33` contains the latest previous tool result call id, e.g. `call_32`, in `tool_results[0].call_id`
  - response items include accumulated prior function-call/output items sufficiently to prove accumulation continues beyond the former cap, e.g. `requests[33].response_items.len() >= requests[32].response_items.len()` and contains the relevant prior call/output item if helpers make this straightforward.

**References**
- `src/agent.rs`: existing tests `agent_continues_past_eight_tool_iterations`, `provider_tool_loop_stops_at_continuation_budget`, `ScriptedProvider`, `read_call`
- `docs/prd/0020-remove-fixed-provider-tool-continuation-cap.md`: acceptance criteria for >32 valid continuation cycles and correct continuation payloads.

**Acceptance criteria**
- The former failure test is gone or rewritten so no test expects a fixed-budget error.
- The new focused regression proves at least one valid scripted run exceeds 32 consecutive provider/tool continuation cycles and completes normally.
- The test asserts request count and at least one post-32 continuation payload detail, not only final text.

**Guardrails**
- Do not make the test depend on network credentials or wall-clock sleeps.
- Do not use duplicate tool-call ids; duplicate checks must remain independently meaningful.
- Keep the test in the existing `src/agent.rs` test topology unless implementation uncovers a better existing provider/tool continuation test module.

**Verification**
```sh
cargo test agent_continues_past_former_provider_tool_budget
```

### 3. Preserve correctness-guardrail tests and add one focused invalid continuation assertion if needed
**What**
- Keep existing invalid-state coverage in `src/agent.rs`:
  - `duplicate_tool_call_is_blocked_before_second_dispatch`
  - `same_turn_duplicate_tool_call_is_blocked`
  - `conflicting_duplicate_tool_call_id_stops_before_second_dispatch`
- After removing the cap, run these tests and ensure they still fail for their intended duplicate/conflicting-id reasons, not because of iteration count.
- If PRD acceptance needs a more explicit invalid continuation test, add a minimal test that crosses no budget boundary but proves the relevant guardrail is still active after the cap removal. Prefer extending assertions in the existing duplicate/conflicting-id tests over adding a new topology.

**References**
- `src/agent.rs`: duplicate/fingerprint checks in `run_print_with_tools_streaming_output`; tests listed above.
- `src/agent/tool_continuation.rs`: `ToolCallFingerprint`, function-call item/output helpers.

**Acceptance criteria**
- Duplicate tool calls are still blocked before second dispatch.
- Conflicting duplicate tool-call ids still return `conflicting duplicate tool call id`.
- Existing session/output assertions in invalid tests still prove blocked calls are not recorded/executed twice.

**Guardrails**
- Do not weaken assertions just to make tests pass.
- Do not remove session/output checks that prove failed continuation paths stop before duplicate execution.

**Verification**
Run each test as a separate executable cargo invocation; `cargo test` accepts a single test-name filter before harness arguments.
```sh
cargo test duplicate_tool_call_is_blocked_before_second_dispatch
cargo test same_turn_duplicate_tool_call_is_blocked
cargo test conflicting_duplicate_tool_call_id_stops_before_second_dispatch
```

### 4. Check README/user-facing documentation impact and stale fixed-cap text
**What**
- Search active user-facing/runtime surfaces for references to the removed fixed continuation budget:
  - `rg -n "provider tool continuation budget exceeded|continuation budget|32 iterations" README.md src tests`
- Treat matches in `README.md`, production `src`, or active test expectations as stale unless they are part of a renamed regression explicitly proving the old behavior is gone.
- Search docs separately because PRD/plan references may be historical or implementation guidance:
  - `rg -n "provider tool continuation budget exceeded|continuation budget|32 iterations" docs`
- Manually classify docs matches as one of:
  - intentional historical/context reference in PRD/plan material, allowed to remain; or
  - stale user-facing claim/instruction that says the runtime still enforces a fixed local 32-iteration cap, which must be updated if in scope.
- If README contains no fixed-cap claim and no behavior note is needed, leave `README.md` unchanged.
- If a user-visible note is needed, add one concise note under an existing appropriate section such as Features or Known limitations:
  - Magi-code allows extended sequential tool-call continuations and relies on normal provider completion, provider/context/tool errors, cancellation, and tool safety boundaries rather than a fixed local continuation-count cap.
- Do not promise infinite completion or removal of provider/context/tool limits.

**References**
- `README.md`: Features, Known limitations, and tool/session descriptions.
- `docs/prd/0020-remove-fixed-provider-tool-continuation-cap.md`: UX notes and README acceptance criterion.

**Acceptance criteria**
- `rg -n "provider tool continuation budget exceeded|continuation budget|32 iterations" README.md src tests` returns no stale runtime/user-facing fixed-cap claims and no active test expectation for the removed fixed-budget error.
- Any docs matches from `rg -n "provider tool continuation budget exceeded|continuation budget|32 iterations" docs` are explicitly reviewed and classified as intentional historical/planning context or updated if they are stale user-facing claims within implementation scope.
- If changed, README accurately describes long-running tool-call behavior without implying no provider/runtime limits.

**Guardrails**
- Do not edit PRD/ADR status in this implementation pass; that is documentation-governance work, not required for the code change.
- Do not add examples involving credentials or real account ids.

**Verification**
```sh
rg -n "provider tool continuation budget exceeded|continuation budget|32 iterations" README.md src tests
rg -n "provider tool continuation budget exceeded|continuation budget|32 iterations" docs
```
Expected after implementation: first command has no stale matches in production code, README, or active test expectations. Second command may report PRD/plan/history matches only when each match is manually classified as intentional historical context; stale docs claims that the runtime still enforces the fixed local cap must be updated if in scope.

### 5. Run focused and minimal broader Rust verification
**What**
- Run the smallest relevant automated verification first, then broader checks if the targeted suite passes.

**Commands**
```sh
cargo test agent_continues_past_former_provider_tool_budget
cargo test duplicate_tool_call_is_blocked_before_second_dispatch
cargo test same_turn_duplicate_tool_call_is_blocked
cargo test conflicting_duplicate_tool_call_id_stops_before_second_dispatch
cargo test agent::tests::agent_supports_multiple_tool_iterations
cargo test agent::tests::agent_continues_past_eight_tool_iterations
cargo test
cargo fmt --check
cargo clippy -- -D warnings
```

**Acceptance criteria**
- Targeted >32-cycle regression passes.
- Duplicate/conflicting-id guardrail tests pass with their existing intended errors.
- Full test suite, formatting, and clippy pass or any failure is reported with exact output and separated from this change if unrelated.

**Guardrails**
- Do not suppress clippy/compiler errors with `allow`, `as any`-style escapes, or equivalent avoidance.
- Do not perform live provider/network verification; scripted provider tests are the smallest relevant automated verification.

## Risks / Unknowns
- **Observed:** The loop uses `iteration` for activity ids, so removing the cap should not remove `iteration` itself unless activity id generation is redesigned, which is out of scope.
- **Observed:** README search during planning found no fixed-cap text; implementation should re-run the exact search before deciding whether README stays unchanged.
- **Inferred:** `src/agent.rs` unit tests are the smallest adequate place for the >32 regression because `ScriptedProvider` already captures requests and avoids network access.
- **Unknown:** There may be docs outside README/PRD or future generated files referencing the exact error; implementation search should decide whether they are historical or stale user-facing text.

## Definition of Done
- Fixed 32-iteration budget and diagnostic are removed from production behavior.
- No replacement fixed numeric continuation limit is introduced.
- A scripted run with more than 32 valid tool continuations completes and verifies post-32 request payload behavior.
- Existing invalid provider/tool continuation guardrails still fail for their intended reasons.
- README is either confirmed unchanged by search or updated with a precise non-overpromising behavior note.
- Verification commands above pass or failures are reported with evidence.
