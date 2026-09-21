# PRD-0072: Custom Provider Reasoning Protocol

- **Status:** Completed
- **Date:** 2026-07-08
- **Related:** [ADR-0048](../adr/0048-custom-provider-reasoning-protocol.md), [PRD-0040](0040-model-thinking-level-control.md), [PRD-0051](0051-configurable-custom-provider-endpoint-mode.md), [implementation plan](../plans/custom-provider-reasoning-protocol.md), [PRD-0073](0073-provider-wide-gpt-like-reasoning-capability.md)
- **Supersedes:** N/A
- **Revised by:** [PRD-0073](0073-provider-wide-gpt-like-reasoning-capability.md) (capability-resolution criteria; protocol-specific request serialization record retained here)

## Problem Statement

Configured custom providers use OpenAI-compatible transports, but reasoning-capable models may require different request-field dialects. Users need provider-local selection between GPT-like and Anthropic-like reasoning fields without changing endpoint, authentication, catalog discovery, conversation shape, or stream parsing.

Omitted configuration must preserve current GPT-like custom-provider behavior. Anthropic-like means request-field dialect only; it does not make a custom provider an Anthropic Messages API provider.

## User Stories

- As a custom-provider user, I want to select `gpt-like` or `anthropic-like` reasoning per provider so that my reasoning model receives fields it supports.
- As an existing custom-provider user, I want omitted configuration to behave exactly as before so that existing settings remain compatible.
- As a user with multiple custom providers, I want independent protocol choices so that each provider uses its own reasoning contract.
- As a maintainer, I want unsupported levels and output limits handled deterministically without exposing chain-of-thought or secrets.

## Scope

### In Scope

- Optional `custom_providers.<id>.reasoning_protocol` enum with exact serde values `gpt-like` and `anthropic-like`.
- Omitted value defaults to `gpt-like`; managed serialization omits that default.
- Protocol-aware selectable thinking levels across CLI/runtime, subagents, and Mission Control paths.
- GPT-like fields preserved: Chat Completions `reasoning_effort`; Responses `reasoning: {"summary":"auto","effort":...}`.
- Anthropic-like request fields on existing OpenAI-compatible Chat Completions and Responses transports: enabled `thinking` only for effective `high` or `max`, with budgets 16384 and 32768, clamped below effective output ceiling; emit `max_tokens` only with `thinking`.
- Regression coverage, generated schema support, examples, and user documentation.

### Out of Scope

- Anthropic Messages URLs, `x-api-key` headers, Anthropic conversation/tool/replay shapes, or `AnthropicStreamParser` routing.
- Automatic protocol inference from host, model, provider id, URL, metadata, or failed requests.
- Additional reasoning protocols, new credentials, auth changes, catalog enrichment, cache identity changes, or `/login` prompt changes.
- Raw chain-of-thought, signatures, encrypted reasoning, or upstream payload exposure.

## Acceptance Criteria

- [x] Missing `reasoning_protocol` deserializes as `gpt-like`; explicit `gpt-like` and `anthropic-like` round-trip; default is omitted from managed serialization; other or non-string values fail; generated schema exposes exactly both enum values.
- [x] Two providers in one settings object can independently select protocols; no protocol or secret is added to provider selections, requests, sessions, prompts, or credentials.
- [x] GPT-like custom requests retain current Chat Completions and Responses reasoning shapes and default behavior.
- [x] Anthropic-like capability resolution intersects existing results with `default|high|max`; unsupported persisted levels resolve to `default`; absent metadata exposes only `default`; built-in provider behavior remains unchanged.
- [x] Anthropic-like `high` emits `thinking: {"type":"enabled","budget_tokens":16384}` and `max` emits budget `32768` when permitted; budgets clamp to one less than effective output ceiling; cached limits zero or one disable thinking; no `thinking` or reasoning-only `max_tokens` is emitted otherwise.
- [x] Anthropic-like requests emit neither GPT-like `reasoning_effort` nor Responses `reasoning`; endpoint URLs, headers, auth, tools, conversation shape, `store`, `include`, stream option, catalog `GET /models`, and endpoint selection remain unchanged.
- [x] Both protocols retain OpenAI-compatible stream parsing, including text, usage, tool calls, terminal Done, and normalized `reasoning_content`; neither routes to Anthropic SSE parsing.
- [x] Focused tests cover config/schema, level resolution, provider propagation, both endpoint modes, body matrices, output-limit boundaries, stream characterization, and provider-local independence.

## Technical Surface

- **Configuration:** `src/config/custom_provider_config.rs`, settings schema and affected config literals.
- **Thinking/runtime:** `src/thinking.rs`, `src/agent/runner.rs`, subagent and Mission Control selection paths.
- **Provider:** `src/providers/openai/compatible.rs`, `src/providers/openai/bodies.rs`, existing OpenAI-compatible stream modules.
- **Catalog:** Existing custom-provider `GET /models` path and cached selected-model output metadata remain protocol-independent.
- **Docs/examples:** Settings example and configuration documentation.
- **Related ADRs:** [ADR-0048](../adr/0048-custom-provider-reasoning-protocol.md) records the architecture contract; [ADR-0031](../adr/0031-custom-provider-endpoint-selection-config.md) remains endpoint-selection precedent only.

## UX Notes

Users configure protocol directly under each custom provider:

```json
{
  "custom_providers": {
    "reasoning-provider": {
      "label": "Reasoning Provider",
      "base_url": "https://provider.example/v1",
      "api_key_env_var": "REASONING_PROVIDER_API_KEY",
      "reasoning_protocol": "anthropic-like"
    }
  }
}
```

Omitted or `gpt-like` preserves current behavior. `anthropic-like` is a request-field dialect for OpenAI-compatible endpoints, not Anthropic API transport support. Only `high` and `max` can emit enabled thinking; no reasoning content is shown or persisted.

## Open Questions

- **Observed:** Exact upstream acceptance of Anthropic-like fields varies; this contract intentionally supports one explicit dialect.
- **Unknown:** Full Anthropic Messages transport would require separate scope, transport, body, and SSE parser decisions.

## Revision History

- 2026-07-08: Completed after implementation and independent review PASS; formatting, check, clippy, focused acceptance tests, and full test suite passed (2611 passed, 17 ignored). ADR-0048 remains Accepted.
- 2026-07-11: Capability-resolution criteria (metadata-gated GPT-like capability, split resolver) revised by PRD-0073 / ADR-0049. This PRD remains the historical record of shipped protocol-specific request-field serialization (`gpt-like` / `anthropic-like`); completed historical claims are retained, not rewritten.
