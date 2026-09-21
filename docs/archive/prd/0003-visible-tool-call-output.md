# PRD-0003: Visible Tool Call Output

- **Status:** Completed
- **Date:** 2026-05-15
- **Author:** Magi Metal
- **Related:** [PRD-0001](0001-magi-code-cli-coding-agent-mvp.md), [PRD-0002](0002-immediate-assistant-token-streaming.md), [ADR-0003](../adr/0003-separate-providers-tools-and-subagents.md), [ADR-0005](../adr/0005-subagent-parity-and-tool-safety-boundaries.md)
- **Supersedes:** N/A

## Problem Statement

magi-code records tool calls and results in session transcripts, but the live CLI output does not make each tool execution clearly visible to the developer while an agent turn is running. When the agent reads files, runs shell commands, edits files, writes files, searches, or delegates to subagents, the user should be able to see a legible per-tool-call block with the relevant metadata and output for that specific invocation.

This is needed because tool activity is part of the user-facing coding-agent experience: developers need to understand what the agent is doing, inspect command/file/search results, and distinguish assistant prose from tool output without changing the underlying tool execution semantics.

## User Stories

- As a developer using the interactive shell, I want each tool call to appear in a clearly bounded block so that I can follow what the agent is doing during a turn.
- As a developer using one-shot print mode, I want the same visible tool-call blocks so that captured terminal output remains understandable.
- As a developer reviewing a tool call, I want metadata relevant to that tool, such as file path, command, search pattern, edit target, or subagent task id, so that I can quickly identify the operation.
- As a developer inspecting results, I want tool output or errors shown in a distinct output section so that assistant text and tool results are not visually confused.
- As a developer working with secrets or credentials, I want tool-call display to avoid introducing new secret exposure beyond the existing tool result content and existing redaction/error hygiene.

## Scope

### In Scope

- Display a visible start and end boundary for each agent tool call in live CLI output.
- Include the tool name and tool-specific metadata for each invocation.
- Include a distinct rendered output block for each tool result, including failures.
- Cover built-in MVP tools: `read`, `bash`, `edit`, `write`, `ffgrep`, and `parallel_subagents`.
- Support both one-shot output modes (`magi-code --print` and trailing prompt mode) and interactive shell prompt handling.
- Preserve existing provider tool-call continuation semantics and session transcript event semantics.
- Preserve current tool safety behavior, cwd scoping, auto-execution rules, and mutation behavior.
- Keep formatting readable in plain terminals and captured stdout without requiring a TUI or terminal-specific control sequences.
- Ensure assistant token streaming remains readable before, between, and after tool-call blocks.
- Apply existing secret/error hygiene and avoid displaying raw provider internals that are not already part of the tool invocation/result surface.

### Out of Scope

- Adding a graphical UI, full-screen TUI, progress spinner, color theme system, or configurable layout system.
- Changing which tools exist, how tools are authorized, or when tools execute.
- Changing provider request/response protocols or tool-call JSON schema sent to providers.
- Changing JSONL session file format except as needed to continue recording existing `tool_call` and `tool_result` events.
- Streaming raw provider function-call argument deltas before a complete tool call is available for dispatch.
- Redesigning assistant text streaming beyond keeping it legible around tool-call blocks.
- Adding user configuration flags for enabling/disabling the display in the first implementation.
- Redacting arbitrary file contents or command output beyond existing secret-hygiene requirements; users remain responsible for what tools are asked to read or print.

## Acceptance Criteria

- [ ] In one-shot print mode, every executed tool call is shown in stdout as one clearly delimited block containing at least tool name, relevant metadata, output section, and closing boundary.
- [ ] In interactive shell mode, every executed tool call is shown in the shell writer as one clearly delimited block and the prompt remains usable after the turn completes.
- [ ] Tool-call blocks appear in execution order and do not duplicate the final assistant answer.
- [ ] Assistant streamed text remains readable when it appears before a tool call, after a tool call, or between multiple tool calls.
- [ ] `read` blocks include the requested path and any offset/limit metadata when provided, plus the rendered file contents or error output.
- [ ] `bash` blocks include the command and timeout metadata when provided, plus stdout, stderr, and exit status information when available.
- [ ] `edit` blocks include the target path and edit-count metadata, plus success/failure output without dumping full replacement payloads unless already returned by the tool result.
- [ ] `write` blocks include the target path and content-size metadata, plus success/failure output without dumping full written content by default.
- [ ] `ffgrep` blocks include pattern, path, limit, and context metadata when provided, plus rendered matches or error output.
- [ ] `parallel_subagents` blocks include task count, concurrency, and stable subagent/task identifiers when available, plus rendered aggregate result output.
- [ ] Tool failures are displayed in the same bounded format with a visible success/failure indicator.
- [ ] Existing `AgentRunOutput.tool_results` accumulation remains available to callers after the turn completes.
- [ ] Existing JSONL session events for `tool_call`, `tool_result`, `assistant_chunk`, and `assistant_output` remain recorded with their current intent and ordering.
- [ ] Provider tool continuations still receive the same tool result content as before; visible formatting does not become part of provider-facing tool output unless already intended by the runtime.
- [ ] Output flushing is explicit enough that tool-call start/result blocks are visible promptly in a real terminal or captured stdout.
- [ ] Formatting does not print API keys, authorization headers, access tokens, or provider credential material introduced by runtime metadata.
- [ ] Automated tests cover visible formatting for at least `read`, `bash`, a failing tool call, and multiple sequential tool calls.
- [ ] Automated tests cover both print-mode and interactive-shell output paths.
- [ ] Automated tests prove provider continuation/session transcript semantics are preserved while visible tool-call blocks are emitted.
- [ ] README usage documentation describes the visible tool-call block behavior after implementation.

## Technical Surface

- **Agent runtime (`src/agent/mod.rs`):** Tool calls are observed via `ProviderEvent::ToolCall`, dispatched in `execute_tool_call`, accumulated in `AgentRunOutput.tool_results`, and recorded as `tool_call`/`tool_result` session events. Implementation should add a narrow visible tool-event/output sink around this existing path without changing provider continuation semantics.
- **Tool runtime (`src/tools/mod.rs`):** Built-in tools return `ToolResult { tool_name, success, content, metadata }`. Formatting should use tool arguments plus tool result metadata/content to render tool-specific display without changing tool behavior.
- **CLI print mode (`src/cli/mod.rs`):** One-shot execution currently wires visible assistant streaming; it must also wire visible tool-call rendering and avoid replaying formatted blocks after the run returns.
- **Interactive shell (`src/shell/mod.rs`, `src/cli/mod.rs`):** Prompt handling must write tool-call blocks to the shell writer during the turn while preserving prompt-loop control and error reporting.
- **Sessions (`src/sessions/mod.rs`):** Existing JSONL event recording for tool calls/results must remain compatible for resume and compaction.
- **Subagent runtime (`src/subagents/mod.rs`):** Parent-visible `parallel_subagents` tool output should be formatted as a tool block; child-session internals are not directly streamed into the parent unless already surfaced in the aggregate tool result.
- **User documentation (`README.md`):** Update usage text after implementation to state that tool calls are shown as clearly delimited blocks with per-tool metadata and output.
- **Related ADRs:** [ADR-0003: Separate Providers, Tools, and Subagents](../adr/0003-separate-providers-tools-and-subagents.md), [ADR-0005: Subagent Parity and Tool Safety Boundaries](../adr/0005-subagent-parity-and-tool-safety-boundaries.md). A new ADR is only needed if implementation changes runtime architecture or provider/tool contracts beyond a narrow visible-output sink/formatter.

## UX Notes

- Use plain-text boundaries that are easy to scan in terminal logs, for example a top boundary with `TOOL: <name>`, metadata lines, an `OUTPUT` section, and a closing boundary.
- Metadata labels should be stable, uppercase or otherwise visually distinct, and specific to the tool.
- Output blocks should preserve meaningful line breaks and avoid raw JSON unless the tool result itself is JSON-like output.
- If assistant text is currently streaming without a trailing newline, insert only the minimal newline needed before a tool-call boundary so the block starts cleanly.
- Keep the display compact enough for common file reads/searches while still making the beginning and end of each tool call unambiguous.
- Do not use terminal control codes as the only indicator of structure; captured logs must remain legible.
- Errors should be shown in the same structure as successful results with a clear failure indicator.

## Open Questions

- Should very large tool outputs be visually truncated in the live display while preserving full provider/session content, or should first implementation mirror current full tool result content exactly?
- Should the final formatting use ASCII-only separators for maximum log compatibility, or allow Unicode box-drawing when terminal support is detected?

## Revision History

- 2026-05-15: Status changed to Completed after implementation verification passed (`cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy -- -D warnings`) and execution review returned PASS
- 2026-05-15: Status changed to Active after plan review passed
- 2026-05-15: Draft created
