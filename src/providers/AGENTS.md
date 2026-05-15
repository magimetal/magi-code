<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src/providers KNOWLEDGE BASE

## OVERVIEW
Provider transport boundary for OpenAI Responses API and ChatGPT Codex-compatible responses. Auth, headers, request bodies, SSE parsing, and tool schema shape are contract-sensitive.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Public exports/constants | `mod.rs` | Provider names, URLs, defaults, tests for schemas. |
| Provider implementations | `openai.rs` | Request building, header selection, Codex account id extraction. |
| Request model | `request.rs` | Chat messages, selections, prior response/tool result continuation. |
| SSE parser | `stream.rs` | Provider events, tool calls, usage, stream tolerance. |
| HTTP seam | `transport.rs` | Blocking reqwest transport and UTF-8 chunk dispatch. |

## CONVENTIONS
- Keep `openai` API-key and `openai-codex` OAuth/access-token flows separate.
- Preserve Codex headers: `chatgpt-account-id`, `originator: pi`, `openai-beta: responses=experimental`.
- Tool continuation order is API-shape sensitive; tests in `mod.rs` pin it.
- Transport stays synchronous; no async runtime just for provider calls.
- Add request/body assertions when changing provider JSON.

## ANTI-PATTERNS
- Do not send Codex tokens to `https://api.openai.com/v1/responses`.
- Do not accept `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` as Codex OAuth auth.
- Do not log auth headers, access tokens, account ids, or raw credential-bearing request bodies.
- Do not remove `reasoning.encrypted_content` handling without matching continuation tests.
- Do not make provider code depend on `ToolRuntime` execution internals; share schema only.
