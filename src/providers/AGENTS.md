<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src/providers KNOWLEDGE BASE

## OVERVIEW
Provider boundary for ChatGPT Codex OAuth transport and configured OpenAI-compatible custom providers. Owns endpoints, headers, request bodies, SSE parsing, model-catalog requests, continuation items, retries, and failed-body redaction.

## WHERE TO LOOK
| Task | Start Here | Contract |
|------|------------|----------|
| Public seam/tests | `mod.rs` | Provider constants, schema/body tests, exported request/event types. |
| Provider impls | `openai.rs` | Auth headers, Codex Responses bodies, custom chat-completions bodies, account-id extraction. |
| Selection/request data | `request.rs` | Provider readiness, conversation items, tool mode, thinking level. |
| SSE parsing | `stream.rs` | Responses and chat-completions text/tool/usage events plus terminal `Done`. |
| HTTP transport | `transport.rs` | Blocking reqwest, UTF-8 chunk buffering, failed-body redaction. |
| Error policy | `error.rs` | Retryable vs terminal upstream failures. |

## CONVENTIONS
- Treat `openai-codex` and custom providers as separate transports with explicit readiness rules.
- `openai-codex` uses provider-keyed OAuth/access-token auth, ChatGPT backend endpoints, `chatgpt-account-id`, `originator: pi`, and `openai-beta: responses=experimental`.
- Custom providers target `{base}/chat/completions`; optional auth reads only their configured env var.
- Codex requests keep `store: false`, system messages in `instructions`, `include: ["reasoning.encrypted_content"]`, `tool_choice: "auto"`, and parallel tool calls.
- Custom chat-completions requests must convert prior response items/tool results into role-based messages in correct order.
- Prior reasoning/function-call response items must precede matching tool outputs on continuation.
- Keep transport synchronous, preserve split UTF-8 buffering, and avoid duplicate final text or duplicate `Done` events.

## ANTI-PATTERNS
- Do not route Codex OAuth/access tokens to standard OpenAI or custom-provider endpoints.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex` readiness.
- Do not let custom providers fall back to standard OpenAI/Codex credentials.
- Do not log, fixture, snapshot, or echo authorization headers, access tokens, account ids, auth codes, or credential-bearing request bodies.
- Do not weaken failed-body redaction; endpoint/status context is enough, secrets are not.
- Do not drop encrypted reasoning, model-catalog filtering, response-item propagation, chat-completions tool-call assembly, or retry ordering without tests.
- Do not make provider parsing depend on tool execution internals; agent owns execution.
