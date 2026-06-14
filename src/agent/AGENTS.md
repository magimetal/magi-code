<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/agent KNOWLEDGE BASE

## OVERVIEW
Main assistant turn engine. Builds prompts, replays structured sessions, streams provider events, handles tool lifecycle/continuation, cancellation, and per-turn persistence.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Session boundary | `mod.rs` | `AgentSession`, run inputs, activity sinks, public turn output. |
| Turn execution | `runner.rs` | Provider stream loop and shared runtime coordination. |
| Prompt/context | `prompt.rs`, `prompt_injections.rs` | System fragments, instruction files, skills, hash-tag context. |
| Provider stream | `provider_stream.rs` | Delta flush, response item ordering, usage/context projection. |
| Tools | `tool_lifecycle.rs`, `tool_continuation.rs`, `turn_state.rs` | Duplicate call suppression, display events, continuation payloads. |
| Persistence | `session_persistence.rs` | JSONL event recording and replay boundaries. |
| Cancellation | `cancellation.rs` | User cancel signal and active run teardown. |
| Output compression | `tool_output_compression.rs` | Provider-visible tool summaries and raw-output preservation rules. |
| Tests | `tests.rs`, inline module tests | Regression coverage for ordering, replay, hooks, subagents, redaction. |

## CONVENTIONS
- Preserve assistant delta flush before tool lifecycle output.
- Preserve provider response item ordering and duplicate tool-call suppression.
- Tool results continue conversation only through sanctioned continuation path.
- Provider-visible payloads exclude hook diagnostics, raw hook payloads, display-only metadata, and TUI state.
- Session replay stays structured; malformed session diagnostics must not leak corrupted content into provider requests.
- Cancellation should stop active provider/tool work without corrupting session state.

## ANTI-PATTERNS
- Do not shortcut prompt assembly around instruction/skill/cache/session budget checks.
- Do not mix display events with provider conversation items.
- Do not serialize hidden reasoning, encrypted content, tool previews, or hook internals into JSONL replay payloads.
- Do not make TUI-specific behavior part of agent semantics.
