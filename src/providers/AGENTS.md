# Provider guide

Owns provider construction, request formats, HTTP transport, catalogs, and stream parsing.

## Where to look

| Task | Path |
| --- | --- |
| Validate selection and construct providers | `factory.rs` |
| Conversation and request types | `request.rs` |
| Codex and compatible endpoints | `openai/codex.rs`, `openai/compatible.rs` |
| Live Codex quota for `/usage` | `codex_usage.rs` |
| Bodies, headers, model discovery | `openai/bodies.rs`, `openai/headers.rs`, `openai/catalog.rs` |
| Anthropic Messages and parser | `anthropic.rs`, `anthropic/stream.rs` |
| Claude subscription subprocess, loopback admission, inert MCP inventory, replay | `claude_subscription.rs`, `claude_admission.rs`, `claude_inert.rs`, `claude_projection.rs` |
| Attempts, cancellation, semantic timeout | `openai_stream.rs` |
| Blocking HTTP and byte-idle watchdog | `transport.rs` |
| SSE framing and diagnostics | `sse.rs` |
| Chat/Responses event assembly | `stream.rs`, `stream/chat_completions.rs`, `stream/openai_responses.rs` |
| Inline calls and reasoning summaries | `stream/inline_tools.rs`, `stream/reasoning.rs` |

## Local rules

- Preparation selects the provider; the factory validates/builds it. The shared `Provider` trait lives in `openai.rs` despite the family-specific location.
- Keep provider-family auth headers separate, and Chat Completions/Responses body builders distinct.
- Claude subscription auth comes only from installed `claude` CLI. Keep `anthropic` API-key auth separate. Relay accepts one official Messages request, forwards native headers only in memory, and closes sockets and process tree on cancellation; never run tools in native MCP server. Preserve ordered host replay and validate complete upstream stop/usage before emitting events.
- `openai/codex/web_search.rs` uses the existing Codex transport/auth-refresh path. Bound raw SSE, require `response.completed`, preserve citations and label synthesis separately from page content. Do not add an experimental search endpoint or Exa fallback.
- Codex replay sanitization in `openai/bodies.rs` replaces null role-item content with a space, removes role-item `tool_calls`, and strips `id`/`status` from reasoning/function-call items. Retain function calls and outputs, including call identity.
- Preparation gates primary reasoning updates. `ProviderConversationItem::ReasoningSelection` is local durable metadata; projection emits eligible ordered `configuration_update` items and preserves original effort. Body builders omit unprojected selections.
- `skill_projection.rs` replaces only validated duplicate skill bodies in a request-owned overlay. Retain raw conversation storage, validate earlier witnesses against serializer call-ID filtering, and rebuild after conversation changes. No disk reads or cross-request availability state belong here.
- Fast service-tier metadata alone is not semantic progress. Preserve call ids, partial arguments, response-item order and terminal events; bound SSE-event and argument buffers. Retry decisions belong above parsers.
- Distinguish byte-idle transport failures from semantic-progress failures; use configured request timeouts rather than one assumed timeout for all workloads.
- Redact catalog/wire diagnostics. Terminal streaming-redaction boundaries belong to output renderers, not parsers.
- `codex_session.rs` owns turn-scoped routing and salted prefix diagnostics. Keep `session-id` stable per conversation, child identities distinct, and server turn state private, bounded, and unchanged across retries. Reset state across turns/account ownership changes; never persist routing values or salts. Diagnostics are local-only, not semantic progress.
- Quota reads use stored Codex OAuth, bounded direct HTTP and one refresh on 401. Never substitute cached quota after failure.

## Profiling

`openai/profiling.rs` measures request-body construction without provider traffic. Shared parser workload: `../profiling/profile_harness/cpu.rs`. Measurements do not establish auth or stream correctness.
