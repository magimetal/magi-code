<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src/agent KNOWLEDGE BASE

## OVERVIEW
Turn orchestration helpers under `src/agent.rs`. Own prompt composition, provider stream collection, session persistence, tool lifecycle, duplicate tool suppression, and per-turn replay state.

## WHERE TO LOOK
| Need | Start Here | Contract |
|------|------------|----------|
| Prompt assembly | `prompt.rs` | Bundled/user prompt fragments plus discovered instructions/skills/subagent section. |
| Provider stream | `provider_stream.rs` | Flush assistant text before tool handling; persist provider response items in order. |
| Session writes/diagnostics | `session_persistence.rs` | Warn once on optional persistence failure; required records still fail hard. |
| Tool call identity | `tool_continuation.rs` | Function-call item shape, fallback activity ids, redacted running metadata. |
| Tool execution lifecycle | `tool_lifecycle.rs` | Before/after hooks, activity events, provider tool results, session result records. |
| Turn replay state | `turn_state.rs` | Current-turn items, duplicate call checks, assistant replay flushing, iteration count. |
| Shared helpers | `util.rs` | Token estimates, safe errors, assistant chunk batching, id normalization. |
| Regression coverage | `tests.rs`, inline tests | Continuation ordering, duplicate suppression, hook/session edge cases. |

## CONVENTIONS
- Keep stream order stable: assistant deltas → flush pending text → provider response item/tool call → tool result continuation.
- `AgentTurnState` is source of truth for current-turn provider replay items; do not scatter replay assembly.
- Tool calls with duplicate ids/arguments are suppressed before state append.
- Hook diagnostics are local output only; provider receives bounded tool result content.
- Session replay diagnostics stay warnings unless current write is required for correctness.
- Prompt templates accept only exact supported variables; whitespace variants should error.

## ANTI-PATTERNS
- Do not emit provider tool results without matching function-call ordering for custom chat-completions and Codex continuations.
- Do not duplicate final assistant text via both deltas and completion paths.
- Do not leak hook payloads, raw tool arguments, auth material, hidden reasoning, or credential-shaped stream bodies.
- Do not add local provider-loop caps without tests proving cancellation and continuation semantics.
- Do not move CLI/TUI display state into agent turn state.
