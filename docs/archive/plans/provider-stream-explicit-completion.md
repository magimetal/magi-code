# Provider Stream Explicit Completion Bugfix Plan

## Objective
Fix assistant response cutoff risk by requiring an explicit whole-stream provider terminal signal before finalizing assistant output. Clean EOF after partial or otherwise nonterminal SSE data must fail closed.

## Scope
- Bugfix plan only; no PRD/ADR, production redesign, build, lint, or format during planning.
- Keep the current synchronous provider/agent architecture.
- Preserve successful streams that end with a valid whole-stream terminal signal:
  - exact SSE payload `data: [DONE]`
  - JSON event with top-level `type == "response.completed"`
  - a clearly whole-response envelope whose `response.status == "completed"` and not an item/function-call envelope

## Key Evidence
- `src/providers/stream.rs`: `StreamParser::finish` currently accepts an empty buffer as successful EOF and returns no event.
- `src/providers/openai.rs`: provider stream paths call `parser.finish()?`; if the parser accepts EOF, `stream(...)` returns `Ok(())`.
- `src/agent.rs`: `AgentSession::run_print_with_tools_streaming_output` finalizes `assistant_output` when `provider.stream(...)` returns `Ok(())`.
- Existing provider tests in `src/providers/mod.rs` include success streams that currently omit a terminal signal in some fixtures; those must become explicitly terminal.

## Implementation Tasks

### 1. Add narrow whole-stream terminal tracking in `StreamParser`
**What**
- Add private parser state in `src/providers/stream.rs` to track whether a valid whole-stream terminal signal was observed and whether `ProviderEvent::Done` was already emitted.
- Only these inputs may satisfy stream completion:
  1. `data: [DONE]`
  2. JSON event with top-level `type == "response.completed"`
  3. JSON event with a clearly whole-response envelope, e.g. top-level `/response/status == "completed"`, where the payload represents the response object rather than an output item/tool-call item
- Explicitly do **not** treat item-level completion as terminal, including:
  - `type == "response.output_item.done"`
  - `type == "response.output_text.done"`
  - `type == "response.function_call_arguments.done"`
  - any output item/function call `status: "completed"`
- In `finish`, after existing incomplete-buffer and pending tool-call checks, return an error if no valid whole-stream terminal signal was seen.
- Emit at most one `ProviderEvent::Done` even if both `response.completed` and `[DONE]` appear.

**References**
- `src/providers/stream.rs`: `StreamParser`, `push_chunk`, `finish`, `parse_data_event`, `parse_response_items`, `parse_tool_calls`, `parse_usage`, `diagnostic_snippet`
- `src/providers/mod.rs`: provider-level stream parser tests using `CapturingTransport`

**Acceptance criteria**
- EOF after nonterminal events without `[DONE]`, `response.completed`, or whole-response `response.status == "completed"` returns `Err`.
- EOF after `[DONE]` returns `Ok` and emits one `Done`.
- EOF after `response.completed` returns `Ok` and emits one `Done`.
- EOF after both `response.completed` and `[DONE]` emits exactly one `Done`.
- Item-level `status: "completed"` and item-level `*.done` events never satisfy terminal completion.

**Guardrails**
- Do not add dependencies or async infrastructure.
- Do not change public `Provider`, `ProviderEvent`, or `HttpTransport` signatures.
- Do not expose raw provider payloads beyond existing redacted/snippet diagnostics.

**Verification**
- Add/update parser unit tests in `src/providers/stream.rs` for terminal tracking and duplicate-Done suppression.
- Implementation-time targeted command: `cargo test stream_parser`.

### 2. Preserve full parsing for JSON terminal events before appending `Done`
**What**
- For `response.completed` and whole-response `response.status == "completed"` events, run the same existing JSON parsing paths before appending `ProviderEvent::Done`:
  - text delta/final text suppression rules
  - response output/item collection
  - tool-call collection
  - usage parsing
- Append `Done` only after those events are collected, so terminal payloads carrying usage, response output/items, or tool calls are not dropped.
- Keep `data: [DONE]` as a sentinel-only event; it has no JSON payload to parse.

**References**
- `src/providers/stream.rs`: `parse_data_event`, `parse_response_items`, `parse_tool_calls`, `parse_usage`, `is_final_text_event`
- Existing tests: `stream_parser_emits_text_and_usage_events_without_double_done`, `stream_parser_emits_responses_function_call_events`

**Acceptance criteria**
- A `response.completed` event containing `/usage` or `/response/usage` emits `Usage` and then one `Done`.
- A `response.completed` event containing `/response/output` emits expected `ResponseItem`/`ToolCall` events and then one `Done`.
- No terminal handling early-return skips usage/items/tool calls for JSON terminal events.

**Guardrails**
- Do not treat `response.completed` only as a `Done` shortcut.
- Do not reorder nonterminal parsing in a way that drops existing tool-call behavior.

**Verification**
- Add tests specifically proving usage and output/items are emitted from a `response.completed` terminal payload before `Done`.
- Implementation-time targeted command: `cargo test stream_parser`.

### 3. Update provider fixtures and add premature EOF regressions
**What**
- Update existing successful provider fixtures in `src/providers/mod.rs` that currently end after ordinary events to include a valid whole-stream terminal signal.
- Add provider-level regression coverage for clean EOF after text delta without terminal signal.
- Add provider-level coverage that item-level completion does not satisfy stream completion.

**References**
- `src/providers/mod.rs`: `CapturingTransport`, `stream_parser_emits_text_and_usage_events_without_double_done`, `stream_parser_emits_responses_function_call_events`, `responses_tool_call_sequence_with_item_id_emits_full_arguments`, `responses_tool_call_sequence_emits_once_when_arguments_complete`
- `src/providers/openai.rs`: `stream_with_transport`

**Acceptance criteria**
- Existing success fixtures include `data: [DONE]` or a valid `response.completed` event.
- `data: {"delta":"partial"}\n\n` followed by EOF makes `provider.stream(...)` return `Err` and emits no `Done`.
- A stream ending with only `response.output_item.done` or a function-call/output item `status: "completed"` returns `Err` for missing whole-stream completion.
- Error assertion uses stable substrings such as `missing provider stream completion` or `incomplete provider stream completion`, not the entire message.

**Guardrails**
- Do not require network access.
- Do not overfit tests to exact full error text.
- Do not weaken tool-call assertions while adding terminal fixtures.

**Verification**
- Implementation-time targeted commands:
  - `cargo test providers::tests::stream_parser`
  - exact new test names for EOF and item-level nonterminal cases

### 4. Parse terminal failed/incomplete response events as provider errors
**What**
- In `StreamParser::parse_data_event`, detect whole-response terminal failures and return an error immediately.
- Candidate failure signals:
  - `type == "response.failed"`
  - `type == "response.incomplete"`
  - clearly whole-response `/response/status` or top-level response object status of `failed` or `incomplete`
- Include concise redacted diagnostics via `diagnostic_snippet`.

**References**
- `src/providers/stream.rs`: `parse_data_event`, `diagnostic_snippet`
- `src/providers/openai.rs`: parser error propagation through `stream_with_transport`

**Acceptance criteria**
- `response.failed` and `response.incomplete` produce `Err` and never allow final assistant output.
- Whole-response status `failed`/`incomplete` produces `Err`.
- Item-level `status` values are not mistaken for whole-response terminal status.

**Guardrails**
- Keep this parser-local unless tests prove call-site changes are required.
- Do not introduce a new public error enum unless necessary.
- Do not include secrets or full long payloads in errors.

**Verification**
- Add parser tests for failed/incomplete terminal response events.
- Add provider propagation test only if parser tests do not prove the existing propagation path.

### 5. Confirm agent does not finalize partial output on missing terminal completion
**What**
- Add or update a focused agent test in `src/agent.rs` using a provider that emits `TextDelta("partial")` and then returns the new EOF-style provider error.
- Confirm the agent returns `Err` and does not persist final `assistant_output` or emit `OutputEvent::AssistantComplete` for partial text.
- Preserve existing behavior that streamed chunks may be flushed as recoverable `assistant_chunk` history on provider error.

**References**
- `src/agent.rs`: `AgentSession::run_print_with_tools_streaming_output`, `ProviderEvent::TextDelta`, `provider_error_flushes_pending_assistant_chunk`, `assistant_chunk_text`

**Acceptance criteria**
- Premature stream termination returns `Err` from the agent path.
- No final assistant output event is recorded.
- No `AssistantComplete` output event is emitted.
- Existing recoverable chunk behavior remains unchanged.

**Guardrails**
- Do not change normal successful finalization behavior.
- Do not discard already-streamed deltas from sinks/chunks; only prevent successful finalization.
- Keep fixtures local and deterministic.

**Verification**
- Implementation-time targeted command: `cargo test agent::tests::provider_error_flushes_pending_assistant_chunk` plus any exact new test name.

### 6. Keep compatibility and final verification tight
**What**
- Prefer private helpers/fields in `src/providers/stream.rs`.
- Touch `src/providers/openai.rs` only if tests expose a propagation gap.
- Remove dead imports/helpers introduced during implementation.

**References**
- `src/providers/stream.rs`
- `src/providers/openai.rs`
- `src/providers/mod.rs`
- `src/agent.rs`

**Acceptance criteria**
- `Provider` trait signature unchanged.
- `HttpTransport` trait signature unchanged.
- No `Cargo.toml` dependency changes.
- No broad refactors or source splits.

**Guardrails**
- Do not modify README/user docs unless implementation changes user-visible CLI messaging materially.
- Do not hide errors with broad `anyhow` swallowing or string-only success checks.

**Verification**
- Final implementation sequence:
  1. `cargo test stream_parser`
  2. `cargo test providers::tests::stream_parser`
  3. `cargo test agent::tests::provider_error_flushes_pending_assistant_chunk` plus new exact agent test name
  4. `cargo test --test foundation` only if public API/integration behavior was touched
  5. `cargo check`
  6. `cargo fmt --check`

## Risks and Handling
- **Provider compatibility risk:** Streams that omit whole-stream terminal signals now fail closed. This is intentional for cutoff prevention.
- **False terminal risk:** Item-level completion can look like success. Keep terminal detection restricted to whole-stream signals only.
- **Terminal payload loss risk:** `response.completed` may carry usage/output/tool calls. Parse JSON content first, append `Done` last.
- **Duplicate terminal risk:** Responses API may send both `response.completed` and `[DONE]`. Track Done emission and emit once.
- **Partial-history risk:** Existing agent behavior may persist assistant chunks on provider errors. Preserve chunks, but prevent final assistant output.

## Self-Review Checklist
- Review blockers are directly covered: whole-stream terminal only, `response.completed` still parses payload, required tests added/updated.
- Every task includes what, references, acceptance criteria, guardrails, and verification.
- Plan is limited to bugfix implementation files and tests.
- No production code or tests were changed by this plan revision.
