<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/providers KNOWLEDGE BASE

## OVERVIEW
Provider boundary for Codex OAuth, Anthropic API-key Messages API, and configured OpenAI-compatible/no-auth endpoints. The agent runner preparation path resolves provider selection and invokes the factory; this layer validates selections, constructs concrete providers, and owns request bodies, headers, stream parsing, retry/cancel behavior, model catalogs, and redacted diagnostics.

## STRUCTURE
```text
src/providers/
├── mod.rs, request.rs       # provider exports/types, conversation/tool items
├── factory.rs               # validate selections and construct concrete providers
├── openai/                  # Codex Responses and compatible endpoint logic
├── stream/                  # stream parsers and event assembly
├── openai_stream.rs         # OpenAI-family attempts and semantic timeout
├── transport.rs, error.rs   # blocking HTTP and error categories
├── prompt_dump.rs           # redacted request preview
└── anthropic.rs             # Messages API and SSE parser
```

## WHERE TO LOOK
| Need | Location | Contract |
|------|----------|----------|
| Request shape | `request.rs`, `openai/`, `anthropic.rs` | Provider-specific conversation/tool/body fields. |
| Selection validation/construction | `factory.rs` | Validates runner-provided selection and constructs concrete providers with provider-keyed auth. |
| Stream events | `stream/`, `openai_stream.rs` | Text/reasoning/tool/usage/done ordering and assembly. |
| HTTP | `transport.rs` | Blocking reqwest, read-idle watchdog, bounded error body. |
| Auth/catalog | provider modules | Provider-keyed credentials and model fetches. |

## CONVENTIONS
- Keep Codex OAuth/account headers, Anthropic `x-api-key`, and custom configured env/no-auth lanes separate.
- Preserve text, reasoning, response item, tool-call, usage, and done ordering; keep call ids and accumulated arguments exact.
- Retry only before semantic progress. The 120s read-idle diagnostic means no bytes; the 60s semantic-progress diagnostic means chunks arrived without parsed progress.
- Keep transport timeout/cancel checks through header wait, stream read, and backoff. Sanitize bodies, URLs, headers, prompt dumps, and catalog errors.
- Provider internals stay crate-private; normalize events upward without moving body/header quirks into agent, CLI, or TUI.

## ANTI-PATTERNS
- Do not route Codex/global credentials into Anthropic or custom providers.
- Do not emit `Done` early, drop call ids, collapse tool chunks prematurely, or widen retry/buffer/timeout caps without tests.
- Do not expose raw bearer headers, auth codes, account ids, credential JSON, or prompt dumps.
