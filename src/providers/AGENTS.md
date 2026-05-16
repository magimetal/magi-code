<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src/providers KNOWLEDGE BASE

## OVERVIEW
Provider boundary for OpenAI API-key Responses transport and ChatGPT Codex OAuth transport; endpoint, header, request-body, stream, and redaction contracts are pinned here.

## STRUCTURE
| File | Owns |
|------|------|
| `mod.rs` | Public provider exports, endpoint constants, schema/request-shape tests. |
| `openai.rs` | Provider trait impls, auth headers, Responses/Codex body construction, account-id JWT extraction. |
| `request.rs` | Provider selection plus chat/request/tool-result structs passed in from agent orchestration. |
| `stream.rs` | SSE event parser, response item capture, tool-call assembly, usage parsing, final-buffer diagnostics. |
| `transport.rs` | Blocking reqwest transport, UTF-8 chunk dispatch, failed-response body redaction. |

## WHERE TO LOOK
| Task | Start Here | Contract |
|------|------------|----------|
| API-key OpenAI calls | `OpenAiResponsesProvider::build_http_request` | `OPENAI_RESPONSES_URL`, bearer API key, `stream` follows request. |
| Codex OAuth calls | `OpenAiCodexProvider::build_http_request` | `CODEX_RESPONSES_URL`, access token, ChatGPT account id, Codex-only headers. |
| Auth readiness | `ProviderSelection::from_config` | `openai-codex` requires provider-keyed OAuth/access-token auth, not API keys. |
| Request continuation | `append_response_items_and_tool_results` | Prior reasoning/function-call items precede matching `function_call_output`s. |
| Stream contract | `StreamParser` | Emit text deltas, complete tool calls, response items, usage, then `Done`. |
| Error disclosure | `redact_response_body` | Preserve status/context; redact `sk-` keys and JWT-looking `eyJ...` tokens. |

## CONVENTIONS
- Treat `openai` and `openai-codex` as separate transports, not aliases with different default models.
- Codex requests keep `store: false`, `instructions` from system messages, `include: ["reasoning.encrypted_content"]`, `tool_choice: "auto"`, and parallel tool calls.
- Codex headers include `chatgpt-account-id`, `originator: pi`, and `openai-beta: responses=experimental` in addition to SSE JSON headers.
- OpenAI Responses requests keep system messages in `input`; Codex strips system messages into `instructions`.
- Use typed provider structs at this seam; only body/event payload internals should be raw `serde_json::Value`.
- When changing body shape, add or adjust focused assertions in `mod.rs` or provider-local tests.
- Keep transport synchronous and streaming; preserve split UTF-8 buffering across chunks.

## ANTI-PATTERNS
- Do not route Codex OAuth/access tokens to `https://api.openai.com/v1/responses`.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex` auth readiness.
- Do not log, fixture, snapshot, or echo authorization headers, access tokens, account ids, or raw credential-bearing bodies.
- Do not weaken failed-response redaction when adding diagnostics; endpoint/status is enough, secrets are not.
- Do not drop `reasoning.encrypted_content` or prior response item propagation without matching continuation coverage.
- Do not make provider parsing depend on tool execution internals; provider owns schema/events, agent owns execution.
