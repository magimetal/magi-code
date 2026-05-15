# PRD-0002: Immediate Assistant Token Streaming

- **Status:** Completed
- **Date:** 2026-05-14
- **Author:** Magi Metal
- **Related:** [PRD-0001](0001-magi-code-cli-coding-agent-mvp.md), [ADR-0003](../adr/0003-separate-providers-tools-and-subagents.md), [ADR-0006](../adr/0006-separate-openai-api-key-and-codex-oauth-transports.md)
- **Supersedes:** N/A

## Problem Statement

magi-code currently waits until an agent turn completes before displaying the assistant answer to the user. This makes long responses feel stalled even though the provider already emits streamed text deltas. The user should see assistant response text as soon as provider text tokens/deltas arrive, while the runtime preserves existing tool execution, continuation, and JSONL session recording semantics.

This change is needed because the provider layer already uses streaming responses, but the user-facing CLI output path buffers the completed assistant text before printing it in both one-shot and interactive flows.

## User Stories

- As a developer running `mc --print` or a trailing one-shot prompt, I want assistant text to appear incrementally as the provider emits it so that I can read progress immediately instead of waiting for the full turn.
- As a developer in the interactive shell, I want assistant text to stream during a normal prompt so that long answers feel responsive.
- As a developer using tool-capable agent turns, I want tool calls and tool results to keep their current execution/session behavior so that streaming text does not corrupt continuations or transcripts.
- As a developer relying on saved sessions, I want streamed chunks and final assistant output to remain recorded consistently so that resuming and compaction still work from the transcript.

## Scope

### In Scope

- Stream visible assistant text deltas to stdout immediately for one-shot print mode.
- Stream visible assistant text deltas to the interactive shell output during prompt handling.
- Preserve accumulated final assistant text in `AgentRunOutput.text` for callers and tests that consume the completed turn output.
- Preserve existing session events for `user_input`, `assistant_chunk`, `assistant_output`, `tool_call`, `tool_result`, diagnostics, context/cache, and compaction behavior.
- Preserve provider-driven tool continuation semantics across multiple provider iterations.
- Ensure terminal output is readable when a turn includes both assistant text and tool execution phases.
- Cover both supported providers (`openai` and `openai-codex`) through the shared provider event stream contract.
- Document the user-facing behavior in README usage text after implementation.

### Out of Scope

- Adding a graphical UI, alternate TUI, progress animation, or broader terminal redesign.
- Changing provider transport protocols or adding new provider identities.
- Changing tool authorization, cwd scoping, or which tools are auto-executable.
- Changing session file format beyond continuing to record existing event types.
- Streaming subagent child-session internals directly into the parent terminal output; parent-visible subagent results remain governed by existing tool result behavior.
- Streaming non-text model events such as reasoning internals, raw SSE payloads, function-call argument deltas, usage events, or hidden provider metadata.
- Adding user configuration flags for enabling/disabling streaming in the first implementation.

## Acceptance Criteria

- [x] In one-shot mode (`mc --print "..."` and trailing prompt mode), assistant text is written to stdout incrementally as `ProviderEvent::TextDelta` events arrive, rather than only after `run_print_with_tools` returns.
- [x] In interactive shell mode, assistant text is written to the shell writer incrementally during prompt handling and the prompt loop remains usable for the next command after the turn completes.
- [x] The final visible assistant answer is not duplicated after streaming completes.
- [x] `AgentRunOutput.text` still contains the complete assistant text for the turn after streaming finishes.
- [x] Session transcripts still record `assistant_chunk` for streamed deltas and exactly one final `assistant_output` for a completed assistant answer, matching the current recording intent.
- [x] Tool calls continue to execute only when provider tool-call events are complete enough for the existing tool dispatch path, and tool results continue to be sent back to the provider for continuation.
- [x] A turn that includes a tool call followed by assistant text streams only the assistant text visible to the user and preserves the existing `tool_call`/`tool_result` session ordering.
- [x] Provider usage accounting remains captured in `AgentRunOutput.usage` when emitted by the provider.
- [x] Provider or tool errors are still returned and recorded as diagnostics without leaking secrets.
- [x] Output flushing is explicit enough that text is visible promptly in a real terminal or captured process stdout.
- [x] Automated tests prove text deltas are forwarded to a streaming output sink before the completed output is returned.
- [x] Automated tests prove no duplicate final assistant text is printed in print mode or interactive mode.
- [x] Automated tests prove session event semantics for streamed chunks, final output, and tool events are preserved.
- [x] README user-facing usage text describes that assistant responses stream as they are generated.

## Technical Surface

- **Agent runtime (`src/agent.rs`):** Existing `ProviderEvent::TextDelta` handling already accumulates assistant text and records `assistant_chunk`; implementation should add a narrow user-visible streaming output path without weakening final-output accumulation or tool-loop continuation behavior.
- **Provider layer (`src/providers/mod.rs`, `src/providers/stream.rs`, `src/providers/openai.rs`):** Providers already emit `ProviderEvent::TextDelta` from streamed Responses/Codex events. This PRD does not require changing provider request shape, auth, endpoints, or raw SSE parsing except for defects discovered while testing visible streaming.
- **CLI print mode (`src/cli/mod.rs`):** Current print mode prints `output.text` after the agent turn returns. It must instead connect a streaming sink to the agent run and avoid reprinting already-streamed final text.
- **Interactive shell (`src/shell.rs`, `src/cli/mod.rs`):** Current REPL prompt callback returns a complete `String` that is written after the turn. It must support streaming assistant text to the shell writer during the turn while preserving prompt-loop control and error reporting.
- **Commands (`src/commands/mod.rs`):** Slash-command behavior is not changed; normal prompts are the streaming surface.
- **Sessions:** Existing JSONL event semantics must be preserved: chunks may be recorded as they arrive, and final assistant output remains available for resume/compaction continuity.
- **User documentation (`README.md`):** Update feature/usage wording to state that assistant text streams during provider responses.
- **Related ADRs:** [ADR-0003: Separate Providers, Tools, and Subagents](../adr/0003-separate-providers-tools-and-subagents.md), [ADR-0006: Separate OpenAI API-Key and Codex OAuth Transports](../adr/0006-separate-openai-api-key-and-codex-oauth-transports.md). A new ADR is only needed if implementation changes runtime architecture or provider contracts beyond a narrow output callback/sink.

## UX Notes

- Streamed text should appear exactly as assistant text, without decorative token markers or artificial animation.
- The final completed answer must not be printed a second time after streaming.
- If a response does not end with a newline, the CLI may add only the minimal newline needed to keep the next shell prompt readable.
- Tool execution events should not interleave raw JSON or provider internals into the user-facing answer.
- Error messages should remain concise and redact provider credentials, access tokens, API keys, account ids, and authorization headers.

## Open Questions

- Should tool call start/result notifications become user-visible in a later feature, or remain transcript-only for this change?
- Should streaming be configurable in a later release for scripts that prefer fully buffered output?

## Completion Notes

- Implemented an `AgentSession` streaming sink and `run_print_with_tools_streaming` path so visible assistant deltas flush immediately while preserving final `AgentRunOutput.text`.
- Updated CLI print mode and interactive shell output to stream assistant text without replaying the completed answer.
- Preserved session ordering and transcript semantics for `assistant_chunk`, final `assistant_output`, tool calls/results, diagnostics, usage accounting, and max-tool-iteration diagnostic streaming.
- Added sink-error capture and tests covering agent, CLI, shell, provider parser, duplicate-output prevention, error hygiene, and session ordering.
- Updated README usage documentation for streamed assistant responses.
- No new ADR was created; provider trait and transport contract remained unchanged.
- Implementation review passed. Reported verification: `git diff --check`, `cargo fmt --check`, `cargo test` (77 unit + 14 integration), and `cargo clippy -- -D warnings`.

## Revision History

- 2026-05-15: Status changed from Active to Completed after implementation and passing execution review
- 2026-05-14: Status changed from Draft to Active after implementation plan approval (`docs/plans/immediate-assistant-token-streaming.md`)
- 2026-05-14: Draft created
