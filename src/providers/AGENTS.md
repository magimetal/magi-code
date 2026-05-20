<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src/providers KNOWLEDGE BASE

## OVERVIEW
Provider boundary for API-key OpenAI Responses, ChatGPT Codex OAuth/access-token transport, and custom OpenAI-compatible providers. Owns endpoints, headers, request bodies, SSE parsing, model-catalog requests, continuation items, and response-body redaction.

## WHERE TO LOOK
| Task | Start Here | Contract |
|------|------------|----------|
| Public seam/tests | `mod.rs` | Provider constants, schema/body tests, exported request/event types. |
| Provider impls | `openai.rs` | Auth headers, request/model-catalog bodies, account-id extraction. |
| Selection/request data | `request.rs` | Provider readiness and agent-to-provider structs. |
| SSE parsing | `stream.rs` | Text deltas, response items, tool-call assembly, usage, terminal `Done`. |
| HTTP transport | `transport.rs` | Blocking reqwest, UTF-8 chunk buffering, failed-body redaction. |

## CONVENTIONS
- Treat `openai`, `openai-codex`, and custom providers as separate transports with explicit readiness rules.
- `openai-codex` uses provider-keyed OAuth/access-token auth, ChatGPT backend endpoints, `chatgpt-account-id`, `originator: pi`, and `openai-beta: responses=experimental`.
- API-key OpenAI uses `OPENAI_RESPONSES_URL` and bearer API key only for provider `openai`.
- Custom providers derive `{base}/responses` and `{base}/models`; optional auth reads only their configured env var.
- Codex requests keep `store: false`, system messages in `instructions`, `include: ["reasoning.encrypted_content"]`, `tool_choice: "auto"`, and parallel tool calls.
- Prior reasoning/function-call response items must precede matching `function_call_output`s on continuation.
- Keep transport synchronous and preserve split UTF-8 buffering across chunks.

## ANTI-PATTERNS
- Do not route Codex OAuth/access tokens to `https://api.openai.com/v1/responses`.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex` readiness.
- Do not let custom providers fall back to standard OpenAI/Codex credentials.
- Do not log, fixture, snapshot, or echo authorization headers, access tokens, account ids, auth codes, or credential-bearing request bodies.
- Do not weaken failed-body redaction; endpoint/status context is enough, secrets are not.
- Do not drop `reasoning.encrypted_content`, model-catalog filtering, or response-item propagation without tests.
- Do not make provider parsing depend on tool execution internals; agent owns execution.
