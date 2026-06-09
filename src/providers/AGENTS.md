<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/providers KNOWLEDGE BASE

## OVERVIEW
Provider transport boundary. Keeps OpenAI Codex OAuth transport separate from custom OpenAI-compatible chat-completions transport while normalizing streams, errors, usage, redaction, and request construction.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Provider traits/types | `mod.rs`, `error.rs`, `stream.rs` | Chat messages, usage, stream events, retry/error contracts. |
| OpenAI transports | `openai.rs` | Codex responses API, custom chat completions, SSE parsing, retries. |
| Request shape | `request.rs` | Conversation/tool/prompt request body construction. |
| HTTP boundary | `transport.rs` | Blocking client calls and test doubles. |
| Auth/catalog | `../login.rs`, `../model_catalog.rs`, `../config/auth.rs` | OAuth tokens, custom providers, model cache/selection. |

## CONVENTIONS
- Codex OAuth and custom providers stay separate; credentials never cross provider IDs.
- Use blocking `reqwest`; do not introduce async transport casually.
- Redact before errors/debug strings become user-visible, metadata, transcripts, or fixtures.
- Preserve SSE item ordering, tool-call IDs, usage parsing, retry semantics, and reasoning-summary handling.
- Custom providers use OpenAI-compatible chat completions; Codex uses its own OAuth-backed request path.
- Tests may use transport doubles; no live credentials in default test suite.

## ANTI-PATTERNS
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
- Do not log bearer headers, OAuth access/refresh tokens, auth codes, account IDs, raw credential bodies, or encrypted reasoning content.
- Do not make provider-specific quirks leak into CLI/TUI dispatch logic.
- Do not broaden retry loops or stream buffering without bounded-output and cancellation coverage.
