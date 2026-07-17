# PRD-0020: Remove Fixed Provider Tool-Continuation Cap

- **Status:** Completed
- **Date:** 2026-05-19
- **Author:** Magi Metal
- **Related:** [PRD-0001](0001-magi-code-cli-coding-agent-mvp.md), [PRD-0003](0003-visible-tool-call-output.md), [PRD-0005](0005-live-tui-streaming-assistant-tool-events.md), [ADR-0003](../adr/0003-separate-providers-tools-and-subagents.md), [ADR-0005](../adr/0005-subagent-parity-and-tool-safety-boundaries.md)
- **Supersedes:** N/A

## Problem Statement

Magi-code currently stops provider/tool continuation after a fixed runtime budget and returns the user-visible error `provider tool continuation budget exceeded after 32 iterations`. That cap can interrupt legitimate long-running assistant work where the model needs many sequential tool calls to inspect, edit, verify, and iterate across a large task.

Users who explicitly ask for long-running tasks do not want a hard provider/tool continuation count to terminate the run. They need Magi-code to keep processing consecutive provider tool calls until the provider completes, an existing provider/tool correctness rule fails, the user or runtime cancels the process, or a non-count-based error occurs.

## User Stories

- As a Magi-code user, I want long-running assistant tasks to continue beyond 32 provider/tool continuation iterations so that large investigations or implementations are not cut off by an arbitrary local cap.
- As a power user, I want no fixed consecutive-tool-call guardrail to stop an otherwise valid run so that I can delegate extended workflows intentionally.
- As a maintainer, I want provider/tool continuation correctness checks to remain intact while removing only the fixed iteration budget so that long-running support does not corrupt provider protocol state.
- As a tester, I want focused regression coverage proving the former 32-iteration failure no longer occurs and invalid provider/tool behavior is still rejected.

## Scope

### In Scope

- Remove the fixed provider/tool continuation iteration budget that currently produces `provider tool continuation budget exceeded after 32 iterations`.
- Allow assistant runs to continue through more than 32 consecutive provider/tool continuation cycles when each cycle is otherwise valid.
- Preserve existing provider request construction, response item ordering, tool-result continuation payloads, duplicate tool-call detection, tool execution semantics, cancellation/error propagation, session recording, and visible tool output behavior.
- Preserve provider-specific correctness requirements for continuation items and tool outputs.
- Add focused automated tests proving a valid run can exceed the former 32-iteration cap and complete successfully.
- Add focused automated tests or preserve existing coverage proving invalid provider/tool states still fail for the existing correctness reasons, not because of a fixed iteration count.
- Update user-facing documentation if it currently describes a fixed continuation cap or if README behavior notes need to mention long-running tool-call support.

### Out of Scope

- Adding a replacement numeric cap, configuration knob, timeout, token budget override, or consecutive-tool-call guardrail.
- Changing model/provider context-window limits, provider rate limits, provider request schemas, auth, retry policy, or network timeout behavior.
- Changing tool authorization, sandboxing, filesystem permissions, working-directory restrictions, or destructive-operation safeguards.
- Changing duplicate tool-call detection, malformed tool-call handling, provider response validation, or cancellation behavior except where tests need to assert those paths remain intact.
- Adding UI controls for pausing, resuming, or manually approving long-running tool loops.
- Optimizing performance or memory behavior beyond avoiding the removed fixed-count failure.

## Acceptance Criteria

- [x] A valid assistant run with more than 32 consecutive provider/tool continuation cycles does not fail with `provider tool continuation budget exceeded after 32 iterations` or any equivalent fixed-count continuation-budget error.
- [x] The runtime does not enforce any other fixed numeric limit on consecutive provider tool-call continuation iterations.
- [x] Provider requests after the former 32-iteration point still include the correct accumulated response items and the current tool-result continuation payloads expected by the provider implementation.
- [x] Existing provider/tool correctness checks remain active, including duplicate tool-call detection and required response-item/tool-result ordering.
- [x] Tool execution results remain recorded and surfaced consistently in `AgentRunOutput`, session events, and visible output paths before each continuation request.
- [x] Provider completion without additional tool calls still terminates the run normally and returns the final assistant output after an extended continuation sequence.
- [x] Provider, tool, sink, cancellation, context-budget, and persistence errors still stop the run through their existing error paths without being masked by long-running continuation support.
- [x] Focused automated verification covers at least one scripted run that performs more than 32 valid continuation cycles and then completes successfully.
- [x] Focused automated verification covers at least one invalid continuation scenario to prove correctness guardrails still fail for the intended reason after the fixed cap is removed.
- [x] README or other user-facing documentation is updated during implementation if it references fixed continuation limits or needs a behavior note for long-running tool-call tasks.

## Technical Surface

- **Agent loop (`src/agent/mod.rs`):** Remove the `MAX_PROVIDER_TOOL_CONTINUATIONS` fixed-count stop condition and any test-only assumptions tied to the 32-iteration budget while preserving loop termination on provider completion, cancellation, and existing errors.
- **Tool-continuation helpers (`src/agent/tool_continuation.rs`):** Preserve provider continuation item construction, tool-call fingerprints, and validation semantics.
- **Provider request construction (`src/providers/mod.rs`, `src/providers/openai.rs`):** Preserve continuation request shape and ordering for response items and tool outputs across extended runs.
- **Session/output plumbing (`src/agent/mod.rs`, `src/agent/runner.rs`, TUI/CLI sinks as applicable):** Ensure extended tool sequences continue to record and surface tool events without duplicate or missing outputs.
- **Tests (`src/agent/mod.rs` and provider/tool continuation tests):** Replace the fixed-budget stop test with long-running success coverage and retain targeted invalid-state coverage.
- **Docs (`README.md`, `docs/prd/README.md`):** Record this PRD now; update README during implementation only if fixed-cap behavior is documented or long-running behavior needs user-facing clarification.
- **Related ADRs:** [ADR-0003](../adr/0003-separate-providers-tools-and-subagents.md) and [ADR-0005](../adr/0005-subagent-parity-and-tool-safety-boundaries.md). No new ADR is expected if implementation only removes the fixed iteration cap and preserves existing provider/tool architecture.

## UX Notes

- The user-visible failure string `provider tool continuation budget exceeded after 32 iterations` should disappear for otherwise valid long-running work.
- Long-running tasks may still end because of provider limits, context limits, tool errors, cancellation, network failures, or runtime persistence/output errors. Those errors should remain specific and actionable.
- Do not imply that tasks are infinite or guaranteed to complete; the product behavior is removal of the local fixed continuation-count cutoff.
- Documentation should be plain: Magi-code permits extended tool-call sequences and relies on normal completion/error/cancellation paths rather than a fixed consecutive-tool-call cap.

## Open Questions

- Are there any existing non-test callers or docs that depend on the exact `provider tool continuation budget exceeded after 32 iterations` diagnostic? Default assumption: no; implementation should confirm by search.
- Should implementation add a README note for long-running tool-call tasks if no fixed-cap documentation exists today? Default recommendation: only update README if needed to make the user-visible behavior clear without overpromising unlimited completion.

## Completion Note

Completed on 2026-05-19 after implementation and execution review PASS. Implementation removed `MAX_PROVIDER_TOOL_CONTINUATIONS` and the fixed-cap diagnostic branch from `src/agent/mod.rs` while keeping the iteration value for activity IDs. Regression coverage added `agent_continues_past_former_provider_tool_budget`, exercising 40 tool-continuation cycles, 41 provider requests, all 40 tool results, and post-boundary request payload assertions. Focused tests, `cargo fmt`, and full `cargo test` passed; `cargo clippy` was attempted and failed only on an unrelated existing warning in `src/tools/mod.rs`.
Restoration completed on 2026-07-16 after review PASS. The accidental 64-cycle cutoff was removed, terminal failure status persistence was hardened, and replay now preserves completed paired tool-call/result history from failed or cancelled turns, including oversized turns, while retaining safeguards for incomplete or unpaired activity. Verification reported 2705 tests passed, 17 ignored; formatting, check, and diff validation passed.

## Revision History

- 2026-07-16: Documented restoration of PRD-0020 behavior and durable completed tool-lifecycle replay after the regression fix; status remains Completed.
- 2026-05-19: Marked completed after implementation and execution review PASS.
- 2026-05-19: Draft created for removing the fixed provider/tool continuation iteration budget.
