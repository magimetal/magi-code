# Issue #218 Anthropic Pending Tool Diagnostics Plan

## Objective
Enhance Anthropic SSE stream parser diagnostics when `message_stop` or stream finish arrives while `tool_use` content blocks remain pending. Preserve strict failure: no incomplete tool execution, no auto-retry, no auto-continue.

## Observed Context
- `src/providers/anthropic.rs` owns `AnthropicStreamParser`, `PendingAnthropicTool`, `parse_data_event`, and `ensure_no_pending_tools`.
- `PendingAnthropicTool` already stores `id`, `name`, and `arguments_text`; diagnostics can report id/name plus `arguments_text.len()` without raw argument content.
- Existing tests cover `content_block_start -> message_stop` and `content_block_start -> finish` pending-tool errors.
- `src/providers/openai_stream.rs::incomplete_stream_error` wraps parser errors after semantic progress and appends `unsafe tool-call progress observed` when parser reports unsafe recovery progress.

## Documentation Decision
- PRD: skipped. Bugfix diagnostics for existing provider behavior; no new user-facing feature surface.
- RFC: skipped. One direct implementation path inside established parser architecture.
- ADR: skipped. No architecture, persistence, config, dependency, or contract boundary change.

## Implementation Tasks

### 1. Add bounded recent event tracking
- What: Add small bounded event-type history to `AnthropicStreamParser`.
- Where: `src/providers/anthropic.rs`, `AnthropicStreamParser` fields near `event_buffer`, plus `parse_data_event` after extracting `event_type`.
- Why: Error path needs last parsed event types without storing raw SSE data or unbounded stream history.
- Suggested shape:
  - Add `recent_event_types: VecDeque<String>` or fixed-size `Vec<String>` field.
  - Add local constant such as `const ANTHROPIC_STREAM_RECENT_EVENT_LIMIT: usize = 5;`.
  - Push non-empty event type before match dispatch; keep only newest N entries.
  - Keep `ping` either included or excluded deliberately; prefer include because it is parsed provider event metadata and not sensitive. If excluding, make tests not depend on ping.
- Acceptance criteria:
  - Parser error for pending tool includes bounded recent event list, e.g. `recent events: content_block_start, content_block_delta, message_stop`.
  - History stores event type strings only; no raw `data`, text deltas, tool arguments, or provider payloads.
- Guardrails:
  - Do not add dependency.
  - Do not store unbounded history.
  - Do not include raw partial JSON or text deltas in state used for diagnostics.
- Verification:
  - `cargo test --quiet anthropic_stream_parser`
  - Inspect error assertions in new/updated tests.

### 2. Enhance pending-tool error details
- What: Replace current index-only message in `ensure_no_pending_tools` with safe per-pending-tool diagnostics.
- Where: `src/providers/anthropic.rs::ensure_no_pending_tools`.
- Why: Operators need enough context to diagnose malformed Anthropic stream ordering without leaking partial tool arguments.
- Required diagnostic fields:
  - Context: existing `message_stop` or `stream finish`.
  - Pending indexes: preserve current list.
  - Recent parsed event types from task 1.
  - For each pending tool: `index`, `id`, `name`, `argument_bytes` from `arguments_text.len()`.
- Suggested message form:
  - `anthropic provider stream {context} with incomplete tool_use content block index(es): {indexes}; recent events: {events}; pending tools: index 1 id call_1 name read argument_bytes 17`
- Acceptance criteria:
  - Existing pending-tool tests still pass and assert `incomplete tool_use` plus index.
  - New tests assert message contains `recent events`, `content_block_delta`, `message_stop`, `call_1`, `read`, and expected byte count.
  - New tests assert message does **not** contain raw partial JSON payload text.
- Guardrails:
  - Do not redact id/name unless project already treats these as sensitive; issue scope says include if non-sensitive.
  - Do not parse or validate partial arguments in error path.
  - Use byte count, not char count, to match existing byte limits.
- Verification:
  - `cargo test --quiet anthropic_stream_parser_errors_on_pending_tool_at_message_stop`
  - `cargo test --quiet anthropic_stream_parser_errors_on_pending_tool_at_finish`

### 3. Add regression coverage for partial input JSON then message_stop
- What: Add focused test for `content_block_start(tool_use index 1) -> input_json_delta(partial JSON) -> message_stop`.
- Where: `src/providers/anthropic.rs` tests near existing pending-tool tests around line ~1058.
- Why: Issue #218 repro path includes unsafe partial tool-call progress before malformed terminal event.
- Test outline:
  - Create `AnthropicStreamParser::default()`.
  - Push `content_block_start` with index `1`, id `call_1`, name `read`.
  - Push `content_block_delta` with `delta.type = input_json_delta` and partial JSON like `{"path":"/tmp`.
  - Capture second outcome and assert `unsafe_recovery_progress == true` if testing delta outcome separately.
  - Push `message_stop`; capture error string.
  - Assert error contains incomplete-stream diagnostic fields from task 2.
  - Assert error does not contain raw `/tmp` or raw partial JSON fragment.
  - Assert no `ProviderEvent::ToolCall` or `ProviderEvent::ResponseItem` emitted in any successful outcome before error.
- Acceptance criteria:
  - Test fails on current code for missing id/name/argument byte/recent-event diagnostics, then passes after implementation.
  - No `ToolCall` or `ResponseItem` emitted before `content_block_stop`.
  - Partial argument content absent from error string.
- Guardrails:
  - Keep test as module unit test; no network, credentials, snapshots, or fixtures.
  - Do not weaken parser strictness to make test pass.
- Verification:
  - `cargo test --quiet anthropic_stream_parser_errors_on_pending_tool_with_partial_input_at_message_stop`

### 4. Confirm incomplete-stream wrapper behavior remains strict
- What: Verify no changes are needed in `src/providers/openai_stream.rs::incomplete_stream_error`; rely on existing `unsafe_recovery_progress` propagation.
- Where: Read-only check of `src/providers/openai_stream.rs` unless tests reveal mismatch.
- Why: Issue requires unsafe recovery flag behavior and no auto-retry/auto-continue after tool-call progress.
- Acceptance criteria:
  - Parser still returns `unsafe_recovery_progress = true` after `content_block_start` and `input_json_delta`.
  - No change introduces retry/continue path for incomplete tool calls.
- Guardrails:
  - Do not modify retry policy for this issue.
  - Do not classify pending-tool parser error as actionable provider HTTP error.
- Verification:
  - `cargo test --quiet anthropic_stream_parser`
  - If wrapper tests exist for incomplete stream behavior, run focused relevant test; otherwise rely on broader commands below.

### 5. Final verification and hygiene
- What: Run project checks after implementation.
- Where: repository root.
- Why: Ensure Rust formatting, type checks, clippy, and focused parser tests pass.
- Acceptance criteria:
  - No unused imports or dead fields remain.
  - No new dependency or broad refactor.
  - Verification commands pass or failures are reported with exact blocker.
- Guardrails:
  - Prefer `cargo test --quiet` style where applicable due project harness note.
  - Do not run credentialed or network provider smoke tests.
- Verification commands:
  - `cargo test --quiet anthropic_stream_parser`
  - `cargo check`
  - `cargo clippy -- -D warnings`
  - `cargo fmt --check`

## Risks / Unknowns
- Observed: `PendingAnthropicTool` stores id/name/arguments_text; byte count is direct and cheap.
- Inferred: Tool id/name are acceptable diagnostics because issue asks for them when non-sensitive and they are provider metadata, not raw arguments.
- Unknown: Exact preferred formatting for recent event list; keep string assertions stable but not over-specific.

## Ready For Implementation
YES
