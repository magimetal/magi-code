<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src/providers KNOWLEDGE BASE

## OVERVIEW
Provider boundary for standard OpenAI Responses API-key transport and ChatGPT Codex OAuth/access-token transport. Endpoint, header, body-shape, SSE parsing, continuation, and redaction contracts live here.

## WHERE TO LOOK
| Task | Start Here | Contract |
|------|------------|----------|
| Public exports/tests | `mod.rs` | Provider constants, schema/body tests, exported request/event types. |
| Provider impls | `openai.rs` | Auth headers, request bodies, account-id extraction. |
| Selection/request data | `request.rs` | Provider readiness and agent-to-provider structs. |
| SSE parsing | `stream.rs` | Text deltas, response items, tool-call assembly, usage, `Done`. |
| HTTP transport | `transport.rs` | Blocking reqwest, UTF-8 chunk buffering, failed-body redaction. |

## CONVENTIONS
- Treat `openai` and `openai-codex` as separate transports, not aliases with different defaults.
- `openai-codex` uses provider-keyed OAuth/access-token auth, Codex endpoint, `chatgpt-account-id`, `originator: pi`, and `openai-beta: responses=experimental`.
- API-key OpenAI uses `OPENAI_RESPONSES_URL` and bearer API key only for provider `openai`.
- Codex requests keep `store: false`, system messages in `instructions`, `include: ["reasoning.encrypted_content"]`, `tool_choice: "auto"`, and parallel tool calls.
- Prior reasoning/function-call response items must precede matching `function_call_output`s on continuation.
- Keep transport synchronous and preserve split UTF-8 buffering across chunks.

## ANTI-PATTERNS
- Do not route Codex OAuth/access tokens to `https://api.openai.com/v1/responses`.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex` readiness.
- Do not log, fixture, snapshot, or echo authorization headers, access tokens, account ids, or credential-bearing request bodies.
- Do not weaken `redact_response_body`; endpoint/status context is enough, secrets are not.
- Do not drop `reasoning.encrypted_content` or response-item propagation without continuation tests.
- Do not make provider parsing depend on tool execution internals; agent owns execution.
