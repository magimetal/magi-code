# Immediate Assistant Token Streaming Implementation Plan

## Objective

Implement PRD-0002 immediate visible assistant-token streaming for `magi-code` without changing provider protocol semantics. Provider streams must continue to emit `ProviderEvent::TextDelta`; the runtime should forward those deltas to a caller-supplied visible output sink while preserving successful-turn `AgentRunOutput.text`, tool continuation behavior, usage accounting, and JSONL session events.

## Grounding Evidence

- PRD: `docs/prd/0002-immediate-assistant-token-streaming.md`
- Agent runtime: `src/agent.rs`
  - Currently handles `ProviderEvent::TextDelta` by appending to `AgentRunOutput.text` and recording `assistant_chunk` inside the provider callback.
  - Calls `provider.stream(request, &mut |event| { ... })?`; the callback returns `()` because `Provider::stream` accepts `FnMut(ProviderEvent) -> ()`.
  - Records one final `assistant_output` after `provider.stream` returns and no more tool calls remain.
  - Executes tools only from collected `ProviderEvent::ToolCall` values after the provider callback completes.
- Provider contract: `src/providers/openai.rs`, `src/providers/mod.rs`, `src/providers/stream.rs`
  - `Provider::stream` callback type returns `()`, so sink errors cannot be propagated with `?` from inside the callback.
  - Shared event stream already exposes `ProviderEvent::TextDelta`, `Usage`, `ToolCall`, `ResponseItem`, and `Done`.
- Print mode: `src/cli/mod.rs`
  - `run_print_mode` currently prints `output.text` only after `run_print_mode_with_runner` returns.
- Interactive shell: `src/shell.rs`, `src/cli/mod.rs`
  - `run_repl` currently calls `on_prompt(...) -> String` and writes the returned response after callback completion.
- Sessions: `src/sessions/mod.rs`
  - `assistant_chunk`/runtime event writes are best-effort; CLI diagnostics use propagated recording.
- Existing tests: inline tests in `src/agent.rs`, `src/cli/mod.rs`, `src/shell.rs`, plus `tests/foundation.rs`.

## Design Summary

Add a narrow streaming callback/sink at the agent boundary and thread it through CLI print and interactive prompt handling. Keep the provider trait and event callback contract unchanged.

Recommended shape:

```rust
pub type AssistantTextSink<'a> = dyn FnMut(&str) -> anyhow::Result<()> + 'a;

impl AgentSession {
    pub fn run_print_with_tools(...) -> anyhow::Result<AgentRunOutput> {
        self.run_print_with_tools_streaming(..., None)
    }

    pub fn run_print_with_tools_streaming(
        ...,
        mut on_text_delta: Option<&mut AssistantTextSink<'_>>,
    ) -> anyhow::Result<AgentRunOutput> { ... }
}
```

Successful `ProviderEvent::TextDelta(delta)` handling should preserve current runtime behavior and add visible forwarding:

1. Append `delta` to `output.text`.
2. Record `assistant_chunk` exactly as today.
3. If a sink exists, call it with `&delta`.

Because `Provider::stream` accepts `FnMut(ProviderEvent) -> ()`, do **not** use `?` inside the provider callback. Instead, capture the first sink error in a local `Option<anyhow::Error>`/state flag in `src/agent.rs`. Once a sink error is captured, suppress later sink calls and avoid further event side effects from subsequent provider events where practical, because the run is already failed and the callback cannot abort the provider stream. Immediately after `provider.stream(...)` returns, check the stored sink error and return it before recording final `assistant_output`, extending response items, executing tools, or returning `AgentRunOutput`.

The CLI/shell sinks should `write_all(delta.as_bytes())` and `flush()` after each delta. Print and shell code must not reprint the final accumulated `output.text` after streaming has occurred. If a streaming sink error occurs after partial visible output, add terminal newline hygiene outside the agent where needed so later diagnostics/prompts do not attach to the partial answer; do not reprint buffered assistant text.

## Tasks

### Task 1 — Add an agent-level visible streaming sink with callback-compatible error capture

**What**

- Add a streaming variant of `AgentSession::run_print_with_tools` that accepts an optional mutable text-delta sink.
- Keep the existing `run_print_with_tools` as the non-streaming compatibility wrapper used by existing tests/callers.
- In `ProviderEvent::TextDelta`, preserve successful-turn accumulation and `assistant_chunk` recording, then call the sink immediately when no prior sink error exists.
- Do not attempt `?` from inside the provider callback. Capture the first sink error in local state, skip later sink calls/event side effects after that state is set, and return the stored error immediately after `provider.stream` returns.
- Ensure a stored sink error is returned before final `assistant_output` recording, tool execution, or final `AgentRunOutput` return.

**References**

- `src/agent.rs`
- `src/providers/openai.rs`
- `src/providers/mod.rs`
- `docs/prd/0002-immediate-assistant-token-streaming.md` acceptance criteria:
  - incremental one-shot streaming
  - `AgentRunOutput.text` complete after successful streaming
  - `assistant_chunk` plus exactly one final `assistant_output` on completed turns
  - tool calls dispatch only from complete existing tool-call events
  - usage remains captured on successful streamed turns
  - explicit flushing through caller sink

**Acceptance criteria**

- Existing `AgentSession::run_print_with_tools` behavior remains source-compatible for current tests.
- New streaming API forwards each `ProviderEvent::TextDelta` to the sink before the method returns on successful runs.
- `AgentRunOutput.text` still equals concatenated deltas on successful streamed runs.
- Existing session event ordering remains unchanged for successful text-only and tool-continuation turns.
- Provider trait, provider callback type, protocol/request construction, and SSE parsing are untouched.
- A sink error is returned from `run_print_with_tools_streaming` even though the provider callback returns `()`.
- After the first sink error, later provider events in the same stream do not trigger additional sink calls, final `assistant_output`, or tool execution.

**Guardrails**

- Do not modify provider event semantics, `Provider::stream` callback signature, SSE parsing, auth, endpoints, request bodies, or provider identities.
- Do not change the JSONL session schema or event names.
- Do not duplicate `assistant_output` recording.
- Do not introduce async runtimes, threads, channels, unsafe code, or new dependencies for this synchronous callback path.
- Do not suppress sink errors or convert them into plain text assistant output.

**Verification**

- Add targeted unit tests in `src/agent.rs`:
  - text-only scripted provider forwards deltas to a captured sink before `run_print_with_tools_streaming` returns and still returns complete `AgentRunOutput.text`.
  - multi-delta provider preserves sink order, e.g. `hel` then `lo`.
  - sink error test: sink accepts first partial delta or fails on a chosen delta; provider then emits additional text/tool events; assert the method returns the sink error, no later sink calls occur, no final `assistant_output` is recorded, and no post-error tool execution occurs.
  - tool-call-then-final-text turn records event types in existing order and streams only the assistant text delta after tool continuation.
  - optional if practical: text-before-tool-then-final-text scripted turn streams visible text before and after tool continuation while preserving existing tool session ordering.
- Suggested commands after implementation:
  - `cargo test agent::tests::text_only_run_streams_deltas_and_preserves_output`
  - `cargo test agent::tests::streaming_sink_error_returns_after_provider_callback_without_final_output`
  - `cargo test agent::tests::streaming_tool_turn_preserves_session_event_order`

### Task 2 — Stream one-shot print mode and remove final duplicate printing

**What**

- Update `run_provider_once` or add a sibling helper so print mode can pass a stdout sink into the agent run.
- In `run_print_mode`, create a sink that writes each delta to stdout and flushes immediately.
- Stop printing `output.text` after the runner returns for streaming print mode.
- If output text does not end in `\n`, add at most one final newline after a successful streamed run to keep terminal prompts readable. Apply this only as terminal hygiene, not as reprinting the answer.
- If a sink error or provider/tool error occurs after some streamed bytes and the stream did not end with `\n`, write at most one newline before the diagnostic path so diagnostics and the next prompt do not attach to partial assistant text.
- Keep `run_print_mode_with_runner` error diagnostic behavior.

**References**

- `src/cli/mod.rs`
- `src/agent.rs`
- `docs/prd/0002-immediate-assistant-token-streaming.md` acceptance criteria:
  - `mc --print` and trailing prompt stream incrementally
  - final visible assistant answer is not duplicated
  - output flushing is explicit
  - errors recorded as diagnostics without leaking secrets

**Acceptance criteria**

- `mc --print "..."` writes assistant deltas as they arrive rather than after `run_print_with_tools` returns.
- Trailing prompt mode follows the same streaming path as `--print`.
- Final output is not printed a second time.
- Successful streamed output gets only the minimal missing trailing newline.
- Partial streamed output followed by an error gets only newline hygiene before diagnostics, not replayed assistant text.
- Missing-auth and provider/tool errors preserve current diagnostic recording behavior.

**Guardrails**

- Do not write provider secrets, headers, raw SSE, or internal JSON to stdout.
- Do not change startup argument semantics: `--print` and non-empty trailing prompts still select print mode.
- Do not make streaming configurable in this first implementation.
- Avoid holding long-lived global stdout locks across unrelated setup if it complicates tests; keep the sink narrow.

**Verification**

- Add/update tests in `src/cli/mod.rs` using an injectable writer/runner path rather than live providers:
  - print-mode helper writes streamed chunks once and does not append `output.text` after completion.
  - no duplicate final assistant text appears when provider emits multiple deltas.
  - partial streaming error inserts at most one newline before the diagnostic and does not replay accumulated text.
  - missing-auth diagnostic test remains passing.
- Suggested commands after implementation:
  - `cargo test cli::tests::print_mode_streams_without_duplicate_final_output`
  - `cargo test cli::tests::print_mode_streaming_error_uses_newline_hygiene_without_replay`
  - `cargo test cli::tests::print_mode_missing_key_returns_actionable_diagnostic_and_persists_events`

### Task 3 — Stream interactive shell prompt responses during callback execution

**What**

- Adjust `run_repl` prompt callback shape so normal prompts can stream to the shell writer while the callback is running.
- Recommended minimal shape:

```rust
mut on_prompt: impl FnMut(&mut ShellState, &str, &mut W) -> anyhow::Result<String>
```

- In the `ShellAction::Prompt` branch, pass `writer` into `on_prompt`.
- In `src/cli/mod.rs` interactive callback, pass a sink into the agent run that writes deltas to the shell writer and flushes after each delta.
- After callback returns, do not write the completed assistant text again. Instead, add only a minimal newline if streamed output was non-empty and lacked a trailing newline.
- If streaming fails after partial output, ensure the next diagnostic or prompt starts cleanly with at most one hygiene newline, then return/report the error through the existing diagnostic path.
- Continue returning and printing error strings for errors that happen before streaming begins or from provider/tool failures. For streamed successful output, return an empty string or metadata that prevents duplicate printing.

**References**

- `src/shell.rs`
- `src/cli/mod.rs`
- `src/agent.rs`
- `docs/prd/0002-immediate-assistant-token-streaming.md` acceptance criteria:
  - interactive shell mode streams incrementally
  - prompt loop remains usable for next command
  - final answer is not duplicated
  - explicit flush makes text visible promptly

**Acceptance criteria**

- During a normal interactive prompt, assistant text is written to the shell writer from the streaming sink before provider completion returns.
- The next `> ` prompt appears cleanly after the streamed answer, including after partial streaming errors.
- Built-in slash commands, skill loading, unknown command handling, `/quit`, and diagnostics retain current behavior.
- No duplicate final assistant answer is printed after streaming.

**Guardrails**

- Do not stream slash-command output through the agent streaming sink; only normal prompts stream assistant text.
- Do not expose tool call JSON, tool results, provider metadata, or subagent internals as streamed assistant text.
- Avoid borrow conflicts by keeping the writer sink scoped inside the prompt branch/callback.
- Do not redesign the REPL or add a TUI/progress indicator.

**Verification**

- Add/update tests in `src/shell.rs`:
  - a prompt callback writes `hel`, flushes, writes `lo`, returns empty or non-printable final value; output contains `hello` exactly once and then the next prompt/`bye` remains usable.
  - partial streaming error path adds newline hygiene before the next prompt/diagnostic without replaying the final response.
  - existing login/logout and skill-context tests still pass with the new callback signature.
- Add/update tests in `src/cli/mod.rs` if needed for the interactive callback adapter.
- Suggested commands after implementation:
  - `cargo test shell::tests::repl_streams_prompt_output_without_duplicate_final_response`
  - `cargo test shell::tests::repl_streaming_error_keeps_next_prompt_readable`
  - `cargo test shell::tests::repl_login_and_logout_update_config_seen_by_next_prompt`
  - `cargo test shell::tests::repl_loads_skill_context_for_next_prompt`

### Task 4 — Preserve session, tool, and usage semantics with regression coverage

**What**

- Strengthen existing tests around successful streamed turns with tools and sessions.
- Verify event sequence remains compatible with current recording intent:
  - text-only: `user_input`, one or more `assistant_chunk`, one `assistant_output`.
  - tool then text: `user_input`, `tool_call`, `tool_result`, `assistant_chunk`, `assistant_output` for the covered scripted case.
  - if testing text-before-tool-then-final-text, assert only text deltas are visible while tool events remain transcript/session events.
- Verify usage events still populate `AgentRunOutput.usage` when a streaming sink is present and no sink error occurs.
- Verify sink receives text deltas only, not tool calls/results/response items/usage.

**References**

- `src/agent.rs`
- `src/sessions/mod.rs`
- `src/providers/mod.rs`
- `docs/prd/0002-immediate-assistant-token-streaming.md` acceptance criteria:
  - session transcripts preserve chunks/final output/tool events
  - tool calls execute only when complete enough for existing dispatch
  - tool-call-followed-by-text preserves ordering
  - usage accounting remains captured

**Acceptance criteria**

- Regression tests fail if final assistant output is omitted, duplicated in session events, or reordered around tool events in existing covered successful cases.
- Regression tests fail if `Usage` is lost when streaming is enabled on successful runs.
- Regression tests fail if sink receives non-text events.
- Existing provider parser tests continue to pass unchanged.

**Guardrails**

- Do not make session event writes blocking/fatal where they are currently best-effort.
- Do not alter `ProviderEvent::ToolCall` emission timing.
- Do not add user-visible tool logs as part of this feature.
- Do not infer sink-error final-output semantics from successful session tests; sink-error behavior is covered separately in Task 1.

**Verification**

- Suggested commands after implementation:
  - `cargo test agent::tests::streaming_preserves_usage_accounting`
  - `cargo test agent::tests::agent_continues_after_one_tool_result_and_records_session_events`
  - `cargo test providers::tests::stream_parser_does_not_duplicate_final_full_text_after_delta`

### Task 5 — Update README user-facing behavior

**What**

- Update README feature/usage text to describe that assistant responses stream as they are generated in one-shot and interactive modes.
- Keep wording concise and avoid implying tool logs, reasoning internals, or provider metadata are streamed.

**References**

- `README.md`
- `docs/prd/0002-immediate-assistant-token-streaming.md` acceptance criterion:
  - README user-facing usage text describes streaming behavior.

**Acceptance criteria**

- README mentions streaming assistant responses in the feature list or usage sections.
- README still distinguishes interactive shell and one-shot print mode.
- No secrets or provider-internal examples are added.

**Guardrails**

- Do not update PRD status in this implementation task unless separately requested by a documentation-governance dispatch.
- Do not create an ADR unless Task 6 determines implementation has exceeded the narrow callback/sink design.

**Verification**

- Manual check: read `README.md` sections for accurate, non-overstated behavior.
- Suggested command after implementation:
  - `cargo test --test foundation` (ensures public/API foundation still passes; README has no doctests currently)

### Task 6 — Final verification sweep

**What**

- Re-read changed files for minimality and consistency.
- Run targeted tests first, then broader Rust checks appropriate to scope.
- Confirm no provider protocol code changed unless a defect was proven by tests.
- Confirm exports/imports are used if adding public helper types.

**References**

- `src/agent.rs`
- `src/cli/mod.rs`
- `src/shell.rs`
- `README.md`
- `docs/prd/0002-immediate-assistant-token-streaming.md`

**Acceptance criteria**

- Targeted streaming tests pass.
- Existing agent/CLI/shell/provider parser tests pass.
- Formatting and clippy checks pass.
- Manual inspection confirms no duplicate final visible output path remains for print or interactive modes.
- Manual inspection confirms `Provider::stream` still accepts `FnMut(ProviderEvent) -> ()` and no ADR-triggering provider contract change was introduced.

**Guardrails**

- Do not commit secrets, session transcripts, local auth files, or live provider output.
- Do not run live provider smoke tests unless explicitly requested and credentials are already configured locally.
- Do not broaden scope into configurable streaming, progress UI, provider changes, or subagent child-stream forwarding.

**Verification**

Suggested post-implementation command sequence:

```sh
cargo test agent::tests::text_only_run_streams_deltas_and_preserves_output
cargo test agent::tests::streaming_sink_error_returns_after_provider_callback_without_final_output
cargo test agent::tests::streaming_tool_turn_preserves_session_event_order
cargo test cli::tests::print_mode_streams_without_duplicate_final_output
cargo test cli::tests::print_mode_streaming_error_uses_newline_hygiene_without_replay
cargo test shell::tests::repl_streams_prompt_output_without_duplicate_final_response
cargo test shell::tests::repl_streaming_error_keeps_next_prompt_readable
cargo test providers::tests::stream_parser_does_not_duplicate_final_full_text_after_delta
cargo test
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

## Files Expected to Change

- `src/agent.rs` — add streaming run variant, callback-compatible sink error capture, and agent-level tests.
- `src/cli/mod.rs` — connect stdout/shell sinks, remove final duplicate print in streaming paths, handle newline hygiene after success and partial streaming errors, and add print-mode tests.
- `src/shell.rs` — allow prompt callback to write to shell writer during execution; add REPL streaming/error-hygiene test and update callback-signature tests.
- `README.md` — document user-facing streaming behavior.

No provider files are expected to change. No session schema files are expected to change. No ADR files are expected to change if this plan is followed.

## Test Strategy

- Unit tests with scripted providers prove text deltas are forwarded to sinks during provider callback execution before `AgentRunOutput` is returned.
- Agent sink-error regression tests prove errors are captured despite the `FnMut(ProviderEvent) -> ()` provider callback contract, returned immediately after `provider.stream`, and do not produce final assistant output or post-error tool execution.
- CLI/shell tests use in-memory writers to prove visible output is not duplicated and newline hygiene remains readable after successful streaming and partial streaming errors.
- Session regression tests assert `assistant_chunk`, `assistant_output`, `tool_call`, and `tool_result` ordering for covered successful scripted turns.
- Provider parser tests remain unchanged to guard against accidental protocol-semantic changes.
- Broad Rust verification follows targeted tests: `cargo test`, `cargo fmt --check`, and `cargo clippy --all-targets --all-features -- -D warnings`.

## Risks and Mitigations

- **Provider callback cannot return sink errors directly.** Mitigate by capturing the first sink error in `src/agent.rs`, no-oping subsequent event handling where practical, and returning the stored error immediately after `provider.stream` returns.
- **Partial visible output can precede a sink/provider/tool error.** Mitigate with CLI/shell newline hygiene that adds at most one newline before diagnostics/prompts and never replays accumulated assistant text.
- **Borrowing writer through REPL callback may be awkward.** Mitigate by changing the callback signature narrowly to accept `&mut W` only in the prompt branch and keeping writes scoped.
- **Duplicate output can reappear through legacy final-print paths.** Mitigate with explicit CLI and shell tests that count final text occurrence.
- **Turns with tool calls may produce text before and after tools.** Current agent accumulation spans iterations; stream all `TextDelta` events only, keep tool events transcript-only, and add the optional text-before-tool-then-final-text test if practical.
- **No real terminal timing proof in unit tests.** Mitigate by flushing after each sink write and optionally performing a manual local smoke after implementation if credentials are configured.

## ADR Needed Verdict

No new ADR is needed if implementation follows the narrow callback/sink path above and keeps `Provider::stream` unchanged as `FnMut(ProviderEvent) -> ()`. Existing PRD-0002 and ADR-0003/ADR-0006 cover provider/runtime boundaries. Create an ADR only if implementation changes provider contracts, introduces asynchronous streaming infrastructure, adds persistent configuration flags, or changes session schema semantics.
