<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/agent KNOWLEDGE BASE

## OVERVIEW
Turn engine for prompt construction, structured replay, provider streaming, tool continuation, cancellation, hooks, and session persistence.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Session boundary | `mod.rs` | `AgentSession`, run requests, output sink, replay, context budget. |
| Construction | `runner.rs` | Settings/auth, provider, hooks/tools/subagents, AGENTS context. |
| Stream mapping | `provider_stream.rs` | Assistant/reasoning deltas, tool-call assembly, usage. |
| Tool lifecycle | `tool_lifecycle.rs` | Start/finish events, hooks, provider-visible result. |
| Continuation | `tool_continuation.rs`, `turn_state.rs` | Call/result order, duplicate suppression, iteration boundaries. |
| Prompt inputs | `prompt.rs`, `prompt_injections.rs` | Templates, dynamic guides, skills, hash-tag context. |
| Persistence | `session_persistence.rs` | Required/best-effort records and replay diagnostics. |
| Cancellation | `cancellation.rs` | Boundary checks shared by stream/tool/continuation work. |

## CONVENTIONS
- Build sessions through `runner.rs` when runtime settings, auth, hooks, tools, subagents, or guide context are needed.
- Persist user input before provider execution and each tool call before its result. Preserve provider item order: system/replay/user, assistant/function call, function result, continuation.
- Send `OutputEvent::AssistantDelta` to the sink before mutating output, turn, or chunk-batch state; a rejected sink send must not advance internal/session state.
- Flush assistant completion before tool execution. Keep display metadata, hook internals, and TUI state out of provider conversation items.
- Replay cancelled/failed partial assistant text with terminal `turn_status`; do not discard it as an uncommitted EOF fragment.
- Check cancellation before stream, between tools, before continuation, and before completion. Keep required user/steering persistence errors visible.

## ANTI-PATTERNS
- Do not instantiate providers or start parallel stream loops outside the runner/session path.
- Do not append tool results directly to provider requests outside sanctioned lifecycle/continuation helpers.
- Do not turn malformed session events into provider context or persist hidden reasoning, previews, hook output, or UI-only state.
- Do not reorder delta flush, tool call, and tool result events; replay and UI depend on the sequence.
