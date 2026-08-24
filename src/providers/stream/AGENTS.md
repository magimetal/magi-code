<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# src/providers/stream KNOWLEDGE BASE

## OVERVIEW
Provider stream parsing and assembly for OpenAI-family chat/responses and reasoning/tool events. It converts wire chunks into ordered normalized provider events.

## STRUCTURE
```text
src/providers/stream/
├── mod.rs              # parser facade and shared event types
├── chat_completions.rs # chat delta/tool/usage parsing
├── openai_responses.rs # Responses item/event parsing
├── inline_tools.rs     # inline tool-call accumulation
└── reasoning.rs         # reasoning summary deltas/completion
```

## WHERE TO LOOK
| Need | File | Signal |
|------|------|--------|
| Chat stream | `chat_completions.rs` | Text deltas, tool arguments, finish/usage. |
| Responses stream | `openai_responses.rs` | Item lifecycle, output text, function calls/results. |
| Tool assembly | `inline_tools.rs` | Id/argument accumulation and completion. |
| Reasoning | `reasoning.rs` | Summary delta boundaries and terminal completion. |

## CONVENTIONS
- Preserve event order: text, reasoning, response items, tool calls, usage, then done/terminal completion as applicable.
- Accumulate partial tool arguments without dropping call ids. Emit semantic progress only when a chunk parses into text, reasoning, tool, usage, or done state.
- Keep buffers bounded and parser errors sanitized. Transport retry is decided above this module and only before semantic progress.
- Hard stream boundaries flush/clear output redaction buffers before non-stream rows; callers own sink acceptance and internal state ordering.
- Add focused fixtures for split JSON, empty deltas, usage-only chunks, malformed frames, duplicate calls, and terminal ordering.

## ANTI-PATTERNS
- Do not emit `Done` early, treat arbitrary bytes as semantic progress, discard partial call arguments, or silently turn malformed chunks into provider context.
- Do not leak raw wire headers, credentials, account data, or unbounded provider error bodies in parser diagnostics.
