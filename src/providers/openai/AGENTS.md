<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# src/providers/openai KNOWLEDGE BASE

## OVERVIEW
OpenAI-family provider implementations: Codex Responses with OAuth/account headers and configured OpenAI-compatible chat/responses endpoints with named env-var or no-auth configuration. This directory provides the family facade and shared `Provider` trait; the agent runner preparation path resolves selection, while `../factory.rs` validates and constructs providers.

## STRUCTURE
```text
src/providers/openai/
├── mod.rs        # OpenAI-family facade and shared `Provider` trait
├── codex.rs      # Codex Responses request/stream lifecycle
├── compatible.rs # configured compatible endpoint behavior
├── bodies.rs     # provider-specific request bodies
├── headers.rs    # auth and endpoint headers
├── catalog.rs    # model catalog requests
└── tests.rs      # request/auth/replay coverage
```

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Provider facade/trait | `mod.rs` | OpenAI-family re-exports and shared `Provider` trait; selection is resolved by the agent runner, not here. |
| Codex request | `codex.rs`, `bodies.rs` | OAuth Responses body and replay item shaping. |
| Compatible request | `compatible.rs`, `bodies.rs` | Chat-completions/responses mode and configured auth. |
| Headers | `headers.rs` | Provider-specific credential lane and redaction. |
| Catalog | `catalog.rs` | Bounded model discovery and sanitized errors. |
| Regression coverage | `tests.rs` | Body, auth, stream, and replay shape checks. |

## CONVENTIONS
- Codex OAuth/account headers and custom endpoint headers are separate paths. Never use global or Codex credentials for a custom or Anthropic request.
- Keep Codex Responses and compatible chat/responses bodies distinct; tool schemas, replay items, reasoning, and usage fields are not interchangeable by default.
- Codex replay sanitization strips unsupported `tool_calls` from Chat Completions assistant items while preserving replayed `function_call` and `function_call_output` items.
- Preserve call ids, arguments, item order, cancellation, retry-before-progress, and redacted catalog/request diagnostics.

## ANTI-PATTERNS
- Do not collapse provider-specific request shapes into shared JSON, emit credentials in errors, or bypass configured env-var/no-auth validation.
- Do not retry after semantic progress, drop replay function items, or add endpoint/auth fallbacks without focused tests.
