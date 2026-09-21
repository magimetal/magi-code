# Visible Tool Call Output Blocks Implementation Plan

## Objective

Implement PRD-0003 visible per-tool-call output blocks for `magi-code` so every executed tool call is shown live in both one-shot print mode and interactive shell mode with clear boundaries, tool name, relevant metadata, output content, and success/failure status. Preserve provider continuation semantics, `AgentRunOutput.tool_results`, existing JSONL session event intent/order, cwd/tool safety behavior, and assistant token streaming readability.

## Grounding Evidence

- PRD: `docs/prd/0003-visible-tool-call-output.md`
  - Requires bounded blocks for print and interactive modes, metadata/output per MVP tool, failures in same format, prompt usability, preserved provider/session semantics, explicit flushing, no new secret exposure, tests, and README update.
- Agent runtime: `src/agent.rs`
  - `AgentSession::run_print_with_tools_streaming` currently accepts only `AssistantTextSink` for assistant deltas.
  - Provider events collect `ProviderEvent::ToolCall` values during `provider.stream`, record `tool_call`, then execute tools after stream completion.
  - `execute_tool_call` dispatches `ToolRuntime`, records `tool_result`, builds `ProviderToolResult` from raw `ToolResult.content`, and returns `(ProviderToolResult, ToolResult)`.
  - `AgentRunOutput.tool_results` accumulates returned `ToolResult` values after execution.
- Tool runtime: `src/tools/mod.rs`
  - MVP tools return `ToolResult { tool_name, success, content, metadata }`.
  - Tool arguments contain display metadata not always present in `ToolResult.metadata` (`bash.command`, `read.offset`, `write.content` size, `edit.edits` count, `ffgrep.pattern/path/limit/context`, `parallel_subagents.tasks/concurrency`).
  - Existing metadata includes resolved paths and result details such as bash `exit_code`, `timed_out`, `stdout`, `stderr`.
- CLI print mode: `src/cli/mod.rs`
  - `run_print_mode_streaming_with_runner` writes assistant deltas to stdout, flushes, and applies newline hygiene after the run.
  - It does not currently receive tool execution notifications.
- Interactive shell: `src/shell.rs`, `src/cli/mod.rs`
  - `run_repl` passes the shell writer into prompt handling.
  - Interactive prompt handling writes assistant deltas directly to the same writer, flushes, and returns `String::new()` to avoid duplicate final assistant output.
  - Prompt readability currently depends on newline hygiene after streaming.
- Existing tests: `src/agent.rs`, `src/cli/mod.rs`, `src/shell.rs`, `tests/foundation.rs` cover assistant streaming, tool continuation, session event order, print-mode duplication prevention, and REPL prompt readability.
- README: `README.md` is user-visible command/source documentation and currently says assistant text streams, but does not describe visible tool-call blocks.

## Design Summary

Add a narrow visible tool-output formatter plus a single mutable output writer adapter at the CLI/agent boundary. Do not wire print/interactive modes with two independent closures that both capture the same writer; that design is borrow-checker fragile and obscures line-start state. Instead, introduce one stateful adapter/trait/struct that owns the mutable writer borrow and exposes methods for assistant deltas and formatted tool blocks. The agent should call through this single adapter, emitting a formatted visible block immediately after each tool execution result is available and recorded, before provider continuation with the raw `ProviderToolResult`. The formatter must use the complete `ToolCall` arguments plus the returned `ToolResult` and must not alter `ToolRuntime::dispatch`, provider request construction, `ProviderToolResult.output`, `AgentRunOutput.tool_results`, or session event payloads.

Recommended new types in `src/agent.rs` or a small internal module such as `src/tool_display.rs`:

```rust
pub trait AgentOutputSink {
    fn assistant_delta(&mut self, text: &str) -> anyhow::Result<()>;
    fn tool_block(&mut self, block: &str) -> anyhow::Result<()>;
}

pub struct ToolDisplayEvent<'a> {
    pub call: &'a crate::providers::ToolCall,
    pub result: &'a crate::tools::ToolResult,
}
```

Recommended public API shape:

```rust
pub struct AgentOutputSinks<'a> {
    pub output: Option<&'a mut dyn AgentOutputSink>,
}

// Keep run_print_with_tools as a source-compatible wrapper. If retaining
// AssistantTextSink for compatibility, adapt it through an AgentOutputSink
// implementation rather than capturing the same writer in two closures.
```

The visible block should be plain text and stable enough for assertions. Example format:

```text

--- TOOL START: read ---
STATUS: success
PATH: file.txt
OFFSET: 2
LIMIT: 20
OUTPUT:
<tool result content>
--- TOOL END: read ---
```

Use ASCII separators unless the implementer deliberately documents a different plain-text choice. Insert a leading newline only when needed so a tool boundary never attaches to a streamed assistant token. Always terminate blocks with a newline and flush at CLI sinks.

## Tasks

### Task 1 — Add a pure formatter for visible tool-call blocks

**What**

- Add a small pure formatting function that accepts a `ToolCall` and `ToolResult` and returns the visible block string.
- Keep it independent from provider continuation and session recording.
- Include common fields for every block:
  - opening boundary with tool name
  - `STATUS: success` or `STATUS: failure`
  - relevant metadata lines
  - `OUTPUT:` section containing `ToolResult.content`
  - closing boundary with tool name
- Implement tool-specific metadata per PRD-0003:
  - `read`: requested `path`, `offset` and `limit` when provided or derived default metadata if useful.
  - `bash`/`shell`: command and timeout when provided; exit code and timeout status when available from result metadata.
  - `edit`: target path and edit count; do not dump `oldText`/`newText` replacement payloads unless already present in `ToolResult.content`.
  - `write`: target path and content-size metadata; do not dump full written content by default.
  - `ffgrep`: pattern, path, limit, context when provided; include engine/exit metadata when available.
  - `parallel_subagents`: task count, concurrency, and stable task identifiers when available from arguments/result content/metadata.
  - unknown/unconfigured tools: show tool name and any safe scalar argument metadata, then output the error content.
- Prefer scalar extraction from `ToolCall.arguments`; avoid printing raw full JSON arguments because write/edit contents may contain sensitive or huge payloads.
- Do not add dependencies.

**References**

- `docs/prd/0003-visible-tool-call-output.md` acceptance criteria for per-tool metadata, output section, failures, secret hygiene.
- `src/providers/mod.rs` for `ToolCall` shape.
- `src/tools/mod.rs` for `ToolResult` shape, tool argument schemas, and result metadata.
- Potential location: `src/agent.rs` if kept private; `src/tool_display.rs` if separate formatter tests/readability justify it.

**Acceptance criteria**

- Formatting is deterministic and plain-text.
- Every formatted block has one opening boundary, one `OUTPUT:` section, and one closing boundary.
- Success and failure are visibly different.
- Write/edit formatter never prints full `content`, `oldText`, or `newText` from arguments.
- Bash formatter can show stdout/stderr/exit status via current `ToolResult.content` plus metadata without changing `ToolRuntime`.
- Formatter unit tests cover at least `read`, `bash`, `write`, `edit`, `ffgrep`, `parallel_subagents`, and a failing/unknown tool.

**Guardrails**

- Do not change `ToolResult` serialization or `ToolRuntime::dispatch` behavior.
- Do not include provider credentials, auth headers, API keys, OAuth tokens, or runtime config values in display metadata.
- Do not redact or mutate `ToolResult.content`; PRD allows mirroring existing result content for first implementation.

**Verification**

- Add unit tests near the formatter:
  - `formats_read_tool_block_with_path_offset_limit_and_output`
  - `formats_bash_tool_block_with_command_timeout_exit_status_stdout_stderr`
  - `formats_failed_tool_block_with_failure_status`
  - `formats_write_and_edit_without_argument_payloads`
  - `formats_ffgrep_and_parallel_subagents_metadata`

### Task 2 — Thread a visible tool-output sink through the agent execution path

**What**

- Extend `AgentSession::run_print_with_tools_streaming` to accept one optional mutable `AgentOutputSink`-style adapter, or replace sink parameters with a small sink struct while preserving existing `run_print_with_tools` as a source-compatible wrapper.
- Avoid two independent `FnMut` closures that capture the same stdout/shell writer. The adapter should own the mutable writer borrow and any `at_line_start` state, with separate methods for assistant deltas and tool blocks.
- Enforce this execution sequence for every tool call:
  1. provider stream yields a complete `ToolCall`;
  2. existing session recording records `tool_call`;
  3. `execute_tool_call` runs the tool and returns `(ProviderToolResult, ToolResult)`;
  4. existing session recording records `tool_result` with raw `ToolResult.content`;
  5. `AgentRunOutput.tool_results` preserves the raw `ToolResult` in execution order;
  6. formatter renders a display-only block from `ToolCall` + `ToolResult`;
  7. output adapter emits the formatted block only to the display sink;
  8. provider continuation uses the raw `ProviderToolResult` and never the formatted block.
- Preserve the raw provider continuation:
  - `ProviderToolResult.output` must remain `ToolResult.content` exactly as before.
  - `function_call_output_item` must still use raw `provider_result.output`.
  - `continuation_results` must still receive raw `ProviderToolResult` values.
  - provider request/conversation items must not contain `TOOL START`, `OUTPUT:`, closing boundaries, or any other display-only formatting.
- Preserve `AgentRunOutput.tool_results.push(tool_result)` behavior and ordering with raw `ToolResult` values, not formatted blocks.
- Ensure sink errors are handled like assistant sink errors: return the error and do not claim completion. Because tool sink calls happen outside the provider callback, use direct `?` after required session event recording and raw output preservation have completed.
- Ensure assistant text before a tool call remains readable by letting the single output adapter insert a leading newline before blocks when the previous assistant delta did not end with newline.

**References**

- `src/agent.rs`
  - `AssistantTextSink`
  - `run_print_with_tools_streaming`
  - `execute_tool_call`
  - `function_call_output_item`
  - `AgentRunOutput.tool_results`
  - tests `agent_continues_after_one_tool_result_and_records_session_events`, `streaming_tool_turn_preserves_session_event_order`, `agent_supports_multiple_tool_iterations`.
- `docs/prd/0003-visible-tool-call-output.md` acceptance criteria preserving provider continuation, session events, `AgentRunOutput.tool_results`, execution order, no duplicate final answer.

**Acceptance criteria**

- For each executed `ToolCall`, exactly one visible block is sent to the display sink in execution order.
- Tool blocks are emitted after execution result exists, after existing `tool_result` session recording, after raw `AgentRunOutput.tool_results` preservation, and before the next provider continuation request.
- Existing tests asserting provider request continuation outputs continue to pass unchanged.
- New tests assert provider request/conversation items do not contain formatted block boundaries or display labels.
- Existing session event order remains `tool_call` then `tool_result` for tool turns, with `assistant_chunk`/`assistant_output` semantics unchanged.
- `AgentRunOutput.tool_results` remains complete, raw, and in execution order after successful runs.
- Text-only runs are unaffected.

**Guardrails**

- Do not emit formatted visible blocks into provider-facing `ProviderToolResult.output`.
- Do not record formatted visible blocks as new JSONL event types unless explicitly required later; PRD requires existing event intent/order to remain.
- Do not execute tools earlier, stream partial provider function-call arguments, or alter provider continuation/tool execution behavior.

**Verification**

- Add/adjust `src/agent.rs` tests:
  - one read tool call captures exactly one visible block while `ProviderToolResult.output == "hello"` in the next provider request.
  - two sequential tool iterations capture two blocks in order.
  - failing tool call captures a failure block and still sends raw failure content to provider continuation.
  - existing `streaming_tool_turn_preserves_session_event_order` still passes.

### Task 3 — Wire one-shot print mode to the tool-output sink with newline and flushing hygiene

**What**

- Update `run_print_mode_streaming_with_runner` and its runner closure signature in `src/cli/mod.rs` so print mode passes a single mutable stdout output adapter into the agent.
- The adapter should expose `assistant_delta` and `tool_block` methods, own the writer borrow for the whole run, and track whether current visible stdout position is at line start. Assistant delta writes should update this state; tool-block writes should prepend a newline if needed before writing the block.
- Write each complete block with `write_all`, then `flush` immediately.
- Keep existing no-duplicate-final-output behavior: do not replay `AgentRunOutput.text` or visible tool blocks after the run returns.
- Keep final newline hygiene so shell prompts or captured output remain readable.

**References**

- `src/cli/mod.rs`
  - `run_print_mode`
  - `run_print_mode_streaming_with_runner`
  - `run_provider_once_streaming`
  - tests `print_mode_streams_without_duplicate_final_output`, `print_mode_streaming_error_uses_newline_hygiene_without_replay`, and the closest current diagnostic-streaming coverage.
- `docs/prd/0003-visible-tool-call-output.md` acceptance criteria for one-shot print mode, execution order, assistant text readability, explicit flushing.

**Acceptance criteria**

- `mc --print` and trailing-prompt print mode display each tool block once on stdout.
- Assistant streamed text before, between, and after tool blocks remains legible with clean boundaries.
- Captured stdout contains assistant text and tool blocks in runtime order.
- Final assistant answer is not duplicated.

**Guardrails**

- Do not change auth/provider selection or session startup behavior.
- Do not route tool blocks to stderr unless an existing error path already does so; PRD requires print-mode stdout visibility.
- Do not add configuration flags for enabling/disabling display in this first implementation.

**Verification**

- Add `src/cli/mod.rs` tests using scripted provider/tool runtime:
  - print mode with a read tool emits one block containing `TOOL START: read`, `PATH`, `OUTPUT`, and file content.
  - print mode with assistant text before and after a tool has readable newlines and no duplicated final answer.
  - print mode with multiple tool calls emits blocks in order.

### Task 4 — Wire interactive shell prompt handling to the same tool-output sink

**What**

- Update the interactive prompt closure in `run_interactive` to pass one mutable shell-writer output adapter into `run_provider_once_streaming`.
- Use the same line-start/newline hygiene as print mode against the shell writer, implemented inside the adapter rather than duplicated independent closures.
- Flush after each assistant delta and each tool block.
- Preserve `run_repl` prompt loop behavior: prompt remains usable after a turn, errors return as text once, and successful streamed output returns `String::new()`.

**References**

- `src/cli/mod.rs` interactive closure in `run_interactive`.
- `src/shell.rs` `run_repl` prompt loop.
- `src/shell.rs` tests `repl_streams_prompt_output_without_duplicate_final_response` and `repl_streaming_error_keeps_next_prompt_readable`.
- `docs/prd/0003-visible-tool-call-output.md` acceptance criteria for interactive shell display and prompt usability.

**Acceptance criteria**

- Interactive shell displays one bounded block for every executed tool call in the shell writer.
- The next `> ` prompt appears on a clean, usable line after the turn completes.
- Successful assistant output remains non-duplicated.
- Existing slash command and prompt-loop tests continue to pass.

**Guardrails**

- Do not change `run_repl` command parsing or built-in command behavior unless required by writer signature changes.
- Do not make the shell depend on terminal control codes, colors, or TUI state.

**Verification**

- Add tests in `src/cli/mod.rs` or `src/shell.rs` with a runner closure that writes assistant text and tool block output to the REPL writer:
  - simulated prompt output includes a visible tool block and then `> bye` on a clean line.
  - block appears exactly once and assistant text appears exactly once.
- If direct end-to-end interactive provider wiring is awkward due auth/provider construction, keep a focused REPL writer test plus agent/CLI print-mode tests; document what remains unverified manually.

### Task 5 — Preserve and explicitly test session/provider semantics

**What**

- Add regression tests proving visible formatting is only a display side effect.
- Reuse scripted providers and real `ToolRuntime` where practical.
- Assert session JSONL event types and key payloads remain unchanged for tool calls/results.
- Assert provider continuation receives raw `ToolResult.content`, not formatted visible blocks.

**References**

- `src/agent.rs` provider continuation tests.
- `src/sessions/mod.rs` event recording behavior.
- `tests/foundation.rs` for public/session integration patterns.
- PRD-0003 acceptance criteria preserving `AgentRunOutput.tool_results`, JSONL session events, and provider continuation.

**Acceptance criteria**

- Tests prove formatted block strings do not appear in `ProviderRequest.tool_results[*].output`, provider conversation items, or `function_call_output` response items.
- Tests prove formatted block strings do not replace `tool_result.payload.result.content` in session JSONL.
- Tests prove `AgentRunOutput.tool_results[*].content` remains the raw tool result content and does not contain display boundaries.
- Existing `tool_call`, `tool_result`, `assistant_chunk`, and `assistant_output` ordering remains compatible with current assertions.

**Guardrails**

- Do not add new session schema fields for visible display unless a later PRD/ADR requires it.
- Do not weaken current assertions around request counts, call ids, or output content.

**Verification**

- Suggested targeted tests:
  - `cargo test agent::tests::visible_tool_blocks_do_not_change_provider_continuation`
  - `cargo test agent::tests::visible_tool_blocks_preserve_session_tool_result_content`
  - Existing: `cargo test agent::tests::agent_continues_after_one_tool_result_and_records_session_events`

### Task 6 — Update README user documentation

**What**

- Update `README.md` in the usage/tools sections to describe visible tool-call blocks.
- State that both interactive mode and one-shot print mode show clearly delimited blocks containing tool name, metadata, status, and output.
- Clarify that sessions still record tool calls/results and that users should avoid asking tools to print secrets because visible output mirrors existing tool result content.

**References**

- `README.md`
- `docs/prd/0003-visible-tool-call-output.md` acceptance criterion requiring README usage documentation.

**Acceptance criteria**

- README has a concise user-visible explanation of tool-call blocks.
- README does not promise configurability, TUI/color, truncation, or stronger secret redaction than implemented.

**Guardrails**

- Do not update PRD/ADR status in this implementation task unless separately requested.
- Do not document flags that do not exist.

**Verification**

- Manual read-through of changed README sections.
- Add an implementation checklist note confirming README was manually checked for: print mode visibility, interactive visibility, metadata/status/output description, no promised configurability, and user responsibility for visible secret-bearing tool output.
- `cargo test` does not verify README content; include the manual check in implementation notes.

## Minimum Implementation Verification Commands

Run targeted checks first, then broad checks:

```sh
cargo test agent::tests::visible_tool
cargo test cli::tests::print_mode
cargo test shell::tests::repl
cargo test
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

If test names differ after implementation, run the closest exact targeted tests for formatter, agent, CLI print mode, and shell writer behavior, then the full commands above.

## PRD-0003 Acceptance Criteria Mapping

- Print-mode visible blocks: Tasks 2–3, CLI tests.
- Interactive visible blocks and prompt usability: Task 4, REPL/writer tests.
- Execution order/no duplicate final answer: Tasks 2–4, existing streaming no-dup tests plus new multi-tool tests.
- Assistant readability around tool blocks: Tasks 3–4 line-start/newline hygiene.
- Tool-specific metadata for `read`, `bash`, `edit`, `write`, `ffgrep`, `parallel_subagents`: Task 1 formatter tests.
- Failures in same bounded format: Tasks 1–2 failure tests.
- Preserve `AgentRunOutput.tool_results`: Task 2 existing/new agent tests.
- Preserve JSONL events: Task 5.
- Preserve provider continuation raw output: Tasks 2 and 5.
- Explicit flushing: Tasks 3–4.
- Secret hygiene/no runtime credential metadata: Task 1 guardrails and README note.
- Automated coverage for read, bash, failing tool, sequential tools, print and interactive paths: Tasks 1–5.
- README documentation: Task 6.

## ADR Decision

No ADR is needed if implementation follows this plan: it adds a narrow display sink and pure formatter at the existing agent/CLI output boundary without changing provider/tool contracts, session schema, runtime architecture, tool authorization, or execution semantics. Create an ADR only if implementation introduces a new renderer subsystem boundary with cross-runtime contracts, changes provider/tool result schemas, changes JSONL session semantics, or adds configurable output policy beyond PRD-0003 scope.

## Open Risks / Unknowns

- Large outputs: PRD leaves truncation open. First implementation should mirror current `ToolResult.content` in visible output to avoid changing semantics; revisit truncation separately if terminal noise becomes unacceptable.
- `ffgrep` metadata is incomplete in current `rg` path (`pattern`, requested path, limit, context are in arguments, not result metadata). Formatter should rely on arguments for requested metadata.
- `parallel_subagents` result shape may evolve; formatter should display task count/concurrency from arguments and only display stable ids if present in result content/metadata.
- Borrowing two mutable sink closures against the same writer is an explicit rejected design. Use one mutable output adapter/trait/struct that owns the writer borrow and line-state; keep this local to agent/CLI output plumbing unless implementation evidence proves a broader renderer subsystem is required.
- Tool sink failure after a real tool executed can leave side effects already applied. That is consistent with current execution semantics; report the sink error and do not claim successful completion.

## Self-Review Notes

- This plan is architecture-preserving: display is added outside provider-facing tool result content and outside session event schemas.
- Each task includes exact files, verifiable acceptance criteria, guardrails, and verification.
- The plan references PRD-0003 acceptance criteria directly and covers print, interactive, tests, README, and risk controls.
