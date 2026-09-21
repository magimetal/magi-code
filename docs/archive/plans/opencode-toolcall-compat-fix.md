# OpenCode/custom provider tool-call compatibility fix plan

## Objective
Fix OpenCode Go and other custom OpenAI-compatible `/chat/completions` streams that emit valid tool-call deltas but do not use `finish_reason: "tool_calls"`. Preserve Kimi/DeepSeek-style `reasoning_content` as reasoning-summary output. Keep provider architecture unchanged.

## Documentation decision
- PRD: skipped. Bugfix restores existing custom-provider tool execution behavior.
- ADR: skipped. No architecture or persistence model change.
- RFC: skipped. Single obvious parser/request compatibility path.

## Observed evidence
- `src/providers/openai.rs::OpenAiCompatibleProvider::custom` already targets `/chat/completions` when `use_responses_endpoint=false`; `CustomProviderConfig` default is false.
- `src/providers/stream.rs::StreamParser::parse_tool_calls` only completes pending chat `delta.tool_calls` when `/choices/0/finish_reason == "tool_calls"`.
- `src/providers/stream.rs::parse_data_event` only emits chat-shaped `ResponseItem` for completed chat tool calls under that same `finish_reason == "tool_calls"` gate.
- `src/providers/stream.rs::text_delta_from_event` reads chat content but not chat `reasoning_content`.
- `src/agent/provider_stream.rs` collects `ProviderEvent::ToolCall`; `src/agent/turn_state.rs::append_function_call_if_missing` adds canonical `function_call` item if provider stream only emitted chat-shaped response item.
- `tests/cli_smoke.rs::print_mode_streams_and_persists_session_with_local_provider` already proves local custom `/chat/completions` tool continuation end-to-end, but fixture uses `finish_reason: "tool_calls"`.

## Inferred cause
Custom/OpenCode stream parsing stalls at assistant text only because valid pending chat tool calls remain buffered when provider sends `finish_reason: "stop"`, omits finish reason, or only sends `[DONE]` after deltas. Agent never receives `ProviderEvent::ToolCall`, so no tool lifecycle or continuation occurs.

## Assumptions
- OpenCode Go must stay configured as custom provider API root `https://opencode.ai/zen/go/v1` with `use_responses_endpoint=false`.
- No live OpenCode/Kimi credentials should enter default tests.
- Chat-completion `tool_calls` shape remains primary compatibility target; legacy `function_call` parsing is best-effort fallback.

## Implementation tasks

### 1. Add regression tests for non-`tool_calls` chat termination
- What: Add parser tests that fail before fix:
  - `chat_completion_streamed_tool_calls_emit_on_stop_finish_reason`
  - `chat_completion_streamed_tool_calls_emit_on_done_without_finish_reason`
  - malformed pending args on `[DONE]` still error instead of silently dropping
  - `finish_reason:"length"` or `"content_filter"` does not execute pending calls.
- Where: `src/providers/stream.rs` test module, near existing `chat_completion_streamed_tool_calls_*` tests.
- Why: Captures OpenCode-compatible stream shape and prevents tool-call drops without executing truncated tool calls.
- Acceptance criteria:
  - Stop/[DONE] tests expect `ProviderEvent::ToolCall` before `ProviderEvent::Done`.
  - Stop/[DONE] tests expect chat-shaped `ProviderEvent::ResponseItem` with `tool_calls` when completed from chat stream.
  - Invalid non-empty arguments still return `malformed non-empty provider tool call arguments`.
  - Length/content-filter terminal events do not emit `ToolCall`.
- Guardrails:
  - Do not weaken max argument/event buffer limits.
  - Do not treat plain assistant text as tool progress.
- Verification:
  - `cargo test chat_completion_streamed_tool_calls_emit_on_stop_finish_reason`
  - `cargo test chat_completion_streamed_tool_calls_emit_on_done_without_finish_reason`
  - `cargo test chat_completion_streamed_tool_calls_do_not_execute_on_length_finish_reason`

### 2. Complete pending chat tool calls on safe chat terminal boundaries
- What: Refactor `StreamParser` terminal handling so completed pending chat tool calls emit before `Done` when stream reaches:
  - `/choices/0/finish_reason == "tool_calls"`, preserving existing path,
  - `/choices/0/finish_reason == "stop"`, or
  - `[DONE]` for pending calls known to originate from chat-completion tool-call/function-call fields.
- Where: `src/providers/stream.rs::{parse_data_event,done_event,complete_pending_chat_tool_calls,chat_tool_call_response_item,PendingToolCall}`.
- Why: Valid custom providers may not set OpenAI’s exact `tool_calls` finish reason even when tool-call delta data is complete.
- Acceptance criteria:
  - Existing `finish_reason:"tool_calls"` behavior and provider-index ordering remain unchanged.
  - `PendingToolCall` or adjacent state records source (`ChatCompletions` vs Responses) so `[DONE]` auto-completion cannot execute Responses API pending calls from `response.function_call_arguments.delta`.
  - Pending complete chat calls emit once only.
  - `ResponseItem(chat_tool_call_response_item(&tool_calls))` is emitted whenever chat pending calls complete on safe chat terminals.
  - `ProviderEvent::Done` remains single emission.
- Guardrails:
  - Keep parser state local; no changes to `OpenAiCompatibleProvider`, agent loop, tools, or persistence format.
  - Do not emit incomplete calls missing name/id or unparsable non-empty arguments.
  - Do not execute pending calls for `finish_reason:"length"`, `"content_filter"`, or unknown finish reasons.
  - Do not auto-complete Responses API pending calls on `[DONE]`; Responses calls still require existing Responses completion events.
  - Do not broaden retry/no-progress semantics in `src/providers/openai_stream.rs`.
- Verification:
  - `cargo test chat_completion_streamed_tool_calls_preserve_provider_index_order`
  - `cargo test chat_completion_streamed_tool_calls_emit_on_stop_finish_reason`

### 3. Parse legacy chat `function_call` fallback
- What: Add single-call legacy parsing for `/choices/0/delta/function_call` and `/choices/0/message/function_call` into existing pending-call machinery.
- Where: `src/providers/stream.rs::parse_tool_calls` and `collect_tool_call` helpers.
- Why: Some OpenAI-compatible providers still stream old `function_call` objects instead of `tool_calls` arrays.
- Acceptance criteria:
  - New test `chat_completion_legacy_function_call_stream_parses_tool_call` passes for chunked `{name, arguments}` deltas.
  - Parser synthesizes stable non-empty call id only when provider supplies none.
  - Tool arguments parse through existing `parse_arguments_text` and size limits.
- Guardrails:
  - Keep request body using `tools`/`tool_choice`; do not resurrect legacy `functions` request format without separate evidence.
  - Support one legacy function call per assistant message; do not add speculative parallel legacy support.
- Verification: `cargo test chat_completion_legacy_function_call_stream_parses_tool_call`

### 4. Preserve Kimi/DeepSeek `reasoning_content`
- What: Map chat `/choices/0/delta/reasoning_content` and `/choices/0/message/reasoning_content` to `ProviderEvent::ReasoningSummaryDelta`; let existing completion logic emit `ReasoningSummaryComplete` at stream done.
- Where: `src/providers/stream.rs::{reasoning_summary_delta_from_event,done_event}`.
- Why: Thinking text should not disappear or be mixed into assistant final answer.
- Acceptance criteria:
  - New test `chat_completion_reasoning_content_emits_reasoning_summary` passes.
  - `reasoning_content` does not emit `TextDelta`.
  - Existing Responses API reasoning-summary tests still pass.
- Guardrails:
  - Do not persist encrypted/raw hidden reasoning beyond existing `ReasoningSummaryComplete` event path.
  - Do not parse provider-specific credentials or raw SSE diagnostics into test fixtures.
- Verification:
  - `cargo test chat_completion_reasoning_content_emits_reasoning_summary`
  - `cargo test reasoning_summary`

### 5. Prove agent continuation with OpenCode-like local custom stream
- What: Update or add local fixture coverage where custom `/chat/completions` emits `delta.tool_calls` followed by `finish_reason:"stop"` or only `[DONE]`; assert tool result and final assistant output still persist.
- Where: `tests/cli_smoke.rs::{print_mode_streams_and_persists_session_with_local_provider,tool_call_sse}` or a focused sibling test.
- Why: Parser unit tests prove event normalization; smoke test proves full custom-provider tool lifecycle and continuation.
- Acceptance criteria:
  - Test still sees `tool_call` and `tool_result` session events.
  - Provider request remains `POST /v1/chat/completions`.
  - No live network or credentials.
- Guardrails:
  - Do not add OpenCode live integration to default suite.
  - Do not change CLI/provider config defaults.
- Verification: `cargo test --test cli_smoke print_mode_streams_and_persists_session_with_local_provider`

### 6. Dead-code and protocol compatibility cleanup
- What: Remove unused imports/helpers introduced during parser refactor; keep helper names private and scoped to `stream.rs`.
- Where: `src/providers/stream.rs`, plus any touched test module imports.
- Why: Avoid stale compatibility branches and clippy failures.
- Acceptance criteria:
  - No unused imports, no unused helper functions, no dead test fixture code.
  - No changes to public exports in `src/providers/mod.rs`.
- Guardrails:
  - Do not delete existing tests proving `finish_reason:"tool_calls"` behavior.
  - Do not widen public API surface.
- Verification: `cargo clippy --all-targets --all-features -- -D warnings`

## Required verification sequence
1. `cargo fmt --check`
2. `cargo test provider`
3. `cargo test --test cli_smoke print_mode_streams_and_persists_session_with_local_provider`
4. `cargo test`
5. `cargo clippy --all-targets --all-features -- -D warnings`

## Risks / unknowns
- Unknown: exact OpenCode SSE termination may be `stop`, no finish reason, or another terminal field; task 1 covers both likely variants without live credentials.
- Risk: emitting pending calls on `[DONE]` can surface malformed arguments later than current `finish_reason` path; acceptance requires error, not silent drop.
- Risk: synthetic legacy `function_call` ids may be rejected by providers that require old `role:function` continuation; scope stays best-effort because current request builder already uses modern `tools`.

## Ready for implementation
YES
