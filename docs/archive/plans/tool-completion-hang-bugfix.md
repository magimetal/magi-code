# Plan: Fix Hang After Final Tool Completion

## Objective
Restore expected completion after final assistant tool or subagent tool finishes. Parent assistant must either continue to provider completion or return a bounded provider/cancellation error. Alt-C must cancel parent provider continuation and active subagent child runs even when only raw SSE keepalive/no-op chunks arrive and no child shell/process is running.

## Scope
- Bugfix only; no PRD/ADR because this restores intended behavior.
- Runtime stays blocking/synchronous.
- No tool/cwd/root boundary widening, no subagent limit widening, no TUI/session state serialization.
- Do not add user-visible timeout settings unless implementation proves current internal constants cannot cover the bug.

## Observed Evidence
- `src/agent.rs` carries `AgentRunRequest.cancellation` into the provider/tool loop, then calls `collect_provider_events` for each provider request and `run_tool_lifecycle` for tool calls.
- `src/agent/provider_stream.rs` currently checks cancellation only inside the parsed `ProviderEvent` callback and after `provider.stream()` returns.
- `src/providers/openai.rs` parses raw chunks in `stream_attempt`, but the raw chunk closure has no cancellation input from `AgentRunRequest`.
- `src/providers/transport.rs` times out on raw-byte idle only. SSE comments, empty frames, or unknown/no-op events can keep raw bytes flowing forever without semantic provider progress.
- `src/providers/stream.rs` already accumulates partial tool-call state in `StreamParser`: pending call id/name and `arguments_text` can change before a full `ProviderEvent::ToolCall` is emitted.
- `src/subagents/mod.rs` creates child runs through non-cancellable `run_print_with_tools_streaming_output`; `SubagentRunConfig` does not carry parent `AgentCancellation`.
- `src/agent_runner.rs` constructs `SubagentRunConfig` before invoking parent `run_print_with_tools_streaming_output_cancellable`, so parent cancellation exists at the right seam and is not yet threaded into subagents.

## Root-Cause Hypothesis
**Inferred:** final tool result is produced locally, then the next provider continuation stream stays open while emitting only heartbeat/comment/empty/no-op SSE chunks. Raw-byte idle timeout never fires, no parsed `ProviderEvent` is emitted, cancellation is not checked inside the raw chunk loop, and parent waits forever. Subagent variant has the same provider-continuation risk inside child agent runs plus missing parent cancellation propagation through `SubagentRunConfig`.

## Required Behavior
- Final tool result remains recorded/emitted and included in the next provider continuation request.
- Semantic progress, not raw bytes, resets the provider no-progress window.
- Heartbeat/comment/empty/no-op SSE chunks do not reset no-progress timeout.
- Partial tool-call parser state mutation counts as semantic progress: call id assignment, function/tool name assignment, argument text append, response item key insertion, text/usage/response/tool/done event emission, and terminal completion flag mutation.
- Incomplete raw UTF-8 buffering or plain `event_buffer` growth without a complete parsed data event does not count as semantic progress.
- Alt-C cancellation is checked on every raw chunk before parsing, after parsing, and after event callback dispatch, even when zero provider events were emitted.
- Provider retry behavior remains bounded: retry no-progress/terminal/transport failures only while no semantic progress occurred in that attempt; never retry after text, usage, response item, terminal, or partial tool-call state mutation.

## Tasks

### 1. Add failing regression tests first
- **What:** Add focused tests that reproduce assistant and subagent final-tool completion followed by provider no-progress/cancellation cases.
- **References:**
  - `src/agent/tests.rs`
  - `src/providers/mod.rs`
  - `src/providers/openai.rs`
  - `src/providers/stream.rs`
  - `src/subagents/mod.rs`
- **Acceptance criteria:**
  - Add these concrete tests before implementation and confirm they fail for expected reasons:
    - `post_tool_continuation_no_progress_error_preserves_tool_result_output`
    - `parallel_subagents_final_result_is_sent_to_parent_continuation`
    - `provider_no_progress_timeout_ignores_sse_comments_and_empty_events`
    - `provider_no_progress_timeout_resets_on_pending_tool_argument_delta`
    - `provider_cancellation_stops_raw_chunk_stream_without_parsed_events`
    - `parent_cancellation_reaches_child_agent_run`
  - Tests use scripted providers/transports and test-only short timeout or fake clock; no live network; no unbounded sleeps.
  - Agent test proves `OutputEvent::ToolResult` and continuation `ProviderToolResult` exist before no-progress error returns.
  - Subagent test proves parent `parallel_subagents` tool result content is delivered to parent provider with original call id and no display-only tool block text.
- **Guardrails:**
  - Do not use real provider credentials or network.
  - Do not weaken malformed SSE, missing terminal completion, or failed/incomplete response parsing.
  - Do not introduce sleeps longer than small bounded milliseconds if fake clock is impractical.
- **Verification:**
  - `cargo test post_tool_continuation_no_progress_error_preserves_tool_result_output`
  - `cargo test parallel_subagents_final_result_is_sent_to_parent_continuation`
  - `cargo test provider_no_progress_timeout_ignores_sse_comments_and_empty_events`
  - `cargo test provider_no_progress_timeout_resets_on_pending_tool_argument_delta`
  - `cargo test provider_cancellation_stops_raw_chunk_stream_without_parsed_events`
  - `cargo test parent_cancellation_reaches_child_agent_run`

### 2. Add explicit cancellation seam from agent run to provider raw chunks
- **What:** Thread `AgentRunRequest.cancellation` into provider streaming before raw chunk parsing.
- **References:**
  - `src/agent.rs` (`AgentRunRequest`, provider loop)
  - `src/agent/provider_stream.rs` (`collect_provider_events`, `ProviderEventCollector`)
  - `src/providers/openai.rs` (`Provider` trait, `OpenAiCodexProvider::stream`, `OpenAiCompatibleProvider::stream`, `stream_with_transport`, `stream_attempt`)
  - `src/cancellation.rs`
- **Acceptance criteria:**
  - Add a non-serializable runtime control seam, e.g. `Provider::stream_cancellable(..., cancellation: &AgentCancellation, ...)` with default fallback to existing `stream`; OpenAI providers override it and pass cancellation into raw chunk handling.
  - `collect_provider_events` calls the cancellable provider entrypoint using `collector.cancellation`.
  - Raw chunk closure in `stream_attempt` calls `cancellation.check()` before `StreamParser::push_chunk`, after parser returns, and after dispatching parsed events.
  - Existing compatibility callers of `Provider::stream` keep compiling; no provider payload/session JSON includes cancellation.
- **Guardrails:**
  - Do not store `AgentCancellation` in `ProviderRequest` or any serialized/replayed structure.
  - Do not convert cancellation into a provider error string; preserve `AgentRunCanceled` downcast via `is_run_canceled`.
  - Do not make blocking reads force-cancellable beyond existing raw-byte idle design; raw chunk cancellation covers heartbeat/no-op stream case.
- **Verification:**
  - `cargo test cancellation_before_start_skips_provider_request`
  - `cargo test cancellation_during_provider_callback_stops_active_stream_promptly`
  - `cargo test provider_cancellation_stops_raw_chunk_stream_without_parsed_events`

### 3. Implement semantic no-progress timeout in provider stream attempts
- **What:** Bound provider stream attempts by semantic parser progress instead of raw bytes.
- **References:**
  - `src/providers/openai.rs` (`PROVIDER_STREAM_MAX_ATTEMPTS`, `stream_with_transport`, `stream_attempt`)
  - `src/providers/stream.rs` (`StreamParser::push_chunk`, `collect_tool_call`, `finish`)
  - `src/providers/error.rs` (`ProviderError::stream_terminal`, `retryable_provider_error`)
  - `src/providers/transport.rs` (`stream_reader_with_idle_timeout` remains raw-byte idle fallback)
- **Acceptance criteria:**
  - `StreamParser::push_chunk` exposes whether semantic progress occurred, using an internal result such as `StreamParseOutcome { events, semantic_progress }`.
  - Semantic progress is true for parser state mutations and emitted events: text delta, usage, response item, tool call, done, terminal completion, emitted response item key insert, pending tool call id/name assignment, pending argument append, pending tool emitted flag.
  - Semantic progress is false for SSE comments (`: keepalive`), empty frames, raw chunks that only extend incomplete `event_buffer`, `[event:]` frames without `data:`, and valid JSON events that do not mutate known parser state or emit events.
  - `stream_attempt` tracks `made_semantic_progress` and `last_semantic_progress`; if elapsed exceeds internal semantic timeout, return `ProviderError::stream_terminal("provider stream no semantic progress ...")`.
  - Retry policy: retry no-progress/terminal/transport errors only when `made_semantic_progress == false`; after any semantic progress, return error immediately to avoid replaying/discarding partial assistant/tool-call state.
  - Raw-byte idle timeout remains as existing fallback for fully stalled reads.
- **Guardrails:**
  - Do not count raw bytes alone as progress.
  - Do not mask malformed JSON or incomplete tool-call argument errors as no-progress timeout.
  - Do not add global user config unless required by existing settings conventions.
  - Do not log raw provider chunks or secrets in diagnostics.
- **Verification:**
  - `cargo test provider_no_progress_timeout_ignores_sse_comments_and_empty_events`
  - `cargo test provider_no_progress_timeout_resets_on_pending_tool_argument_delta`
  - `cargo test provider_retries_retryable_http_status_before_events`
  - `cargo test provider_does_not_retry_retryable_stream_failure_after_text_delta`
  - `cargo test stream_parser_reports_incomplete_tool_call_arguments`

### 4. Propagate parent cancellation through subagent runs
- **What:** Carry parent `AgentCancellation` into `parallel_subagents` scheduler and child agent runs.
- **References:**
  - `src/agent_runner.rs` (`SubagentRunConfig` construction, parent cancellable run)
  - `src/subagents/mod.rs` (`SubagentRunConfig`, nested `child_config`, `SubagentScheduler::run_worker`, `run_one_subagent`)
  - `src/agent.rs` (`run_print_with_tools_streaming_output_cancellable`, `AgentRunRequest`)
- **Acceptance criteria:**
  - Add `cancellation: AgentCancellation` to `SubagentRunConfig` and initialize it from parent run cancellation in `agent_runner.rs`.
  - Preserve same cancellation when cloning nested `child_config` and when recursively dispatching nested `parallel_subagents`.
  - `run_one_subagent` invokes `child_agent.run_print_with_tools_streaming_output_cancellable` with `AgentRunRequest { cancellation: config.cancellation.clone(), ... }` instead of non-cancellable wrapper.
  - Scheduler checks cancellation before fetching next queued task and after recording each result so queued subagents stop promptly after Alt-C.
  - Parent cancellation remains observable after `run_tool_lifecycle`; canceled child results must not make parent continue normally.
- **Guardrails:**
  - Do not alter subagent concurrency/depth limits.
  - Do not widen child cwd path resolution or absolute-path settings.
  - Do not treat cancellation as normal subagent failure in user-visible final status when parent run is canceled.
- **Verification:**
  - `cargo test parent_cancellation_reaches_child_agent_run`
  - `cargo test scheduler_preserves_order_and_isolates_failures`
  - `cargo test nested_subagents_respect_depth_limit`

### 5. Verify final tool/subagent result continuation payload
- **What:** Strengthen payload tests so the bugfix cannot drop the last tool result while fixing the hang.
- **References:**
  - `src/agent/tests.rs`
  - `src/subagents/mod.rs`
  - `src/providers/request.rs` (`ProviderToolResult`, `ProviderConversationItem::ToolResult`)
  - `src/providers/openai.rs` (`codex_responses_body`, chat body conversion)
  - `src/tool_display.rs` (`format_tool_block`, display-only redaction)
- **Acceptance criteria:**
  - Final assistant tool result appears in next `ProviderRequest.tool_results` and `conversation_items` with original call id.
  - `parallel_subagents` output is sent to parent provider as one `ProviderToolResult` under the original parent tool call id.
  - Provider payload uses raw tool output contract, not formatted display block text (`--- TOOL START`, `STATUS:`, preview-only metadata, or redacted display substitute).
  - Existing `agent_executes_parallel_subagents_tool_call_and_continues` behavior remains intact if present; otherwise add equivalent coverage under the new test name above.
- **Guardrails:**
  - Do not change tool result JSON/content contract except for cancellation error propagation required by Task 4.
  - Do not add README changes unless timeout behavior becomes user configurable.
- **Verification:**
  - `cargo test post_tool_continuation_no_progress_error_preserves_tool_result_output`
  - `cargo test parallel_subagents_final_result_is_sent_to_parent_continuation`
  - `cargo test optimization_harness_executes_large_synthetic_tool_set_before_continuation`

### 6. Check TUI worker reconciliation stays sufficient
- **What:** Validate TUI does not remain visually stuck after worker completion; fix only if focused test exposes a real gap.
- **References:**
  - `src/tui/mod.rs` (`send_completion`, `finish_worker_if_ready`, `reconcile_worker_outcome`, `drain_tui_events`)
  - `src/tui/events.rs`
  - `src/tui/state.rs`
- **Acceptance criteria:**
  - Add or adjust one focused unit test named `finished_worker_reconciliation_clears_running_prompt_after_lost_final_event` if existing tests do not already cover this exact lost-final-event path.
  - Finished worker clears `active_run` and `running_prompt` without requiring a child process to kill.
  - Final outcome applies once; critical final event delivery policy remains intact.
- **Guardrails:**
  - Do not persist TUI display state.
  - Do not increase channel capacity as workaround.
  - Do not change CLI/print-mode semantics for a TUI-only display issue.
- **Verification:**
  - `cargo test finished_worker_reconciliation_clears_running_prompt_after_lost_final_event`

### 7. Run scoped verification and cleanup
- **What:** Re-read touched files, remove dead code/imports, format, and run focused then broad Rust checks.
- **References:**
  - All touched files.
  - `Cargo.toml` only if test/build configuration changes become necessary.
- **Acceptance criteria:**
  - Bug has failing-then-passing regression coverage.
  - No unused imports, dead helper functions, unused exports, broad `allow`, `as any` equivalent, or secret-bearing diagnostics.
  - Existing retry, cancellation, parser, subagent, and continuation-payload tests pass.
- **Guardrails:**
  - Do not commit, branch, stash, or run destructive operations.
  - Do not add dependencies unless strictly necessary; fake-clock/test seams should use standard library where possible.
- **Verification:**
  - `cargo fmt --check`
  - Focused tests listed in Tasks 1-6
  - `cargo test` if focused tests pass and runtime is acceptable
  - `cargo clippy -- -D warnings` if code touched by the fix creates non-obvious warnings risk

## Key Assumptions
- **Inferred:** live hang is heartbeat/comment/empty/no-op SSE after a local final tool result, not an unbounded child process.
- **Inferred:** adding a default cancellable provider trait method is lower risk than embedding runtime controls into `ProviderRequest`.
- **Observed:** existing retry policy already avoids retry after emitted provider events; new logic should generalize that to parser semantic progress.

## Open Risks / Unknowns
- **Unknown:** exact live provider frame pattern after final tool completion; tests cover comments, empty frames, no-op JSON, and partial tool-call progress so likely variants are bounded.
- **Unknown:** ideal semantic timeout duration. Implementation should start with existing provider idle timeout scale or a conservative internal constant, then keep test timeout injectable.
- **Inferred:** a fully blocked read with no raw bytes still depends on existing raw-byte idle timeout; this plan fixes the forever-heartbeat/no-op case and cancellation on raw chunks.

## Self-Review Checklist
- PLAN_REVIEW cancellation seam issue addressed by Tasks 2 and 4.
- PLAN_REVIEW parent cancellation propagation issue addressed by Task 4.
- PLAN_REVIEW semantic progress definition issue addressed in Required Behavior and Task 3.
- PLAN_REVIEW heartbeat/comment/no-op SSE issue addressed in Required Behavior and Task 3.
- PLAN_REVIEW retry/no-progress behavior issue addressed in Required Behavior and Task 3.
- PLAN_REVIEW concrete test names issue addressed in Tasks 1-6.
