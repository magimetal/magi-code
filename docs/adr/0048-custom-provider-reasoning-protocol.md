# ADR-0048: Custom Provider Reasoning Protocol

- **Status:** Superseded by ADR-0049
- **Date:** 2026-07-08
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0072](../prd/0072-custom-provider-reasoning-protocol.md), [ADR-0031](0031-custom-provider-endpoint-selection-config.md), [implementation plan](../plans/custom-provider-reasoning-protocol.md), [ADR-0049](0049-provider-wide-gpt-like-reasoning-capability.md)
- **Superseded by:** [ADR-0049](0049-provider-wide-gpt-like-reasoning-capability.md) (metadata-gated GPT-like capability decision; ADR-0048 protocol-specific request serialization contract remains authoritative)

## Context

Custom providers use OpenAI-compatible Chat Completions or Responses endpoints. Existing reasoning serialization is GPT-like, but some reasoning-capable models require an Anthropic-like request-field dialect. The setting changes request fields while the provider must retain its existing URL, headers, auth, conversation/tool shapes, catalog request, response envelope, and stream parser.

This is a durable provider-local config and wire contract. It must not infer protocol from host or model, and it must not blur request-field compatibility with full Anthropic Messages transport.

## Decision Drivers

- Preserve omitted-setting behavior and existing GPT-like payloads.
- Make protocol choice explicit, typed, provider-local, and non-secret.
- Keep OpenAI-compatible transport and stream parsing for both custom endpoint modes.
- Prevent unsupported thinking levels from silently producing misleading requests.
- Keep output budgets valid under provider/model output ceilings.
- Preserve `openai-codex`, first-party Anthropic, auth, catalog, session, and prompt boundaries.

## Options Considered

### Option A: Typed provider-local protocol enum

- Pros: Explicit durable contract; exact schema values; backward-compatible default; independent settings for multiple providers; testable.
- Cons: Adds protocol-aware resolution and two request-field branches.

### Option B: Infer dialect from provider or model metadata

- Pros: Less visible configuration.
- Cons: Hostnames, model names, and metadata do not reliably identify request dialect; failures are difficult to diagnose and can send invalid fields.

### Option C: Route custom providers through Anthropic Messages transport

- Pros: Uses first-party Anthropic request and SSE conventions.
- Cons: Changes URLs, headers, conversation/tool/replay shapes, and stream parser; violates custom OpenAI-compatible provider boundary and exceeds this feature's scope.

## Decision

Chosen: **Option A: Typed provider-local protocol enum**.

Add optional `custom_providers.<id>.reasoning_protocol` with exact serde values `gpt-like` and `anthropic-like`. Omission defaults to `gpt-like` and default serialization is omitted.

- `gpt-like` preserves current behavior: Chat Completions uses `reasoning_effort` when capability and explicit level permit; Responses uses `reasoning: {"summary":"auto","effort":...}`.
- `anthropic-like` changes request fields only. Existing OpenAI-compatible endpoint URLs, headers, auth, conversation/tool shapes, catalog `GET /models`, response parsing, and `StreamParser` remain selected.
- Capability resolution occurs first. Anthropic-like selectable levels are the existing result intersected with `default|high|max`; unsupported persisted values resolve to `default`.
- When effective reasoning is enabled at `high` or `max`, emit `thinking: {"type":"enabled","budget_tokens":...}` and `max_tokens`. Use budgets 16384 and 32768, clamped to one less than effective output ceiling. Use cached selected-model `max_output_tokens` when greater than one, otherwise `DEFAULT_MAX_TOKENS`; cached zero or one disables thinking for that request.
- Anthropic-like requests emit neither GPT-like `reasoning_effort` nor Responses `reasoning`.
- No automatic detection, extra protocol, Anthropic Messages compatibility, raw reasoning exposure, credential change, catalog cache identity change, or session/prompt field is introduced.

## Consequences

- **Positive:** Existing settings and custom-provider payloads remain compatible by default.
- **Positive:** Users can target two known reasoning request dialects per provider without new transport types.
- **Positive:** One capability intersection keeps CLI, runtime, subagent, and Mission Control choices consistent.
- **Negative:** Provider body construction and tests must cover protocol × endpoint × thinking-level combinations.
- **Negative:** Anthropic-like support is intentionally limited to upstreams accepting these fields inside existing OpenAI-compatible envelopes.
- **Follow-on constraints:** Full Anthropic Messages support requires a separate transport/body/parser decision. Future dialects require explicit typed configuration, not inference.

## Implementation Impact

- **apps/api:** Not applicable; local CLI.
- **apps/web:** Not applicable.
- **packages/shared:** Not applicable; typed settings schema is equivalent contract.
- **packages/utils:** No generic utility change.
- **Migration/ops:** No migration. Existing settings omit the field and read as `gpt-like`; no secrets move or persist.
- **Source boundary:** Configuration and thinking resolver carry protocol into runtime custom-provider construction; OpenAI-compatible body builders serialize dialect-specific fields; catalog construction remains protocol-independent.

## Verification

- **Completed:** Focused config/schema, thinking-resolution, provider-construction, request-body, output-ceiling, endpoint, catalog, and stream tests passed.
- **Completed:** Final verification passed `cargo fmt --check`, `cargo check`, `cargo clippy -- -D warnings`, and `cargo test --quiet` with 2611 tests passed and 17 ignored; focused acceptance tests also passed.
- **Confirmed:** Custom providers retain OpenAI-compatible URLs, headers, auth, conversation/tool shapes, catalog requests, response envelopes, and stream parsing under both protocol values. Anthropic-like remains a request payload dialect, not Anthropic Messages transport.
- **Documentation:** PRD-0072, configuration docs, and examples record omission default, exact values, level restriction, OpenAI-compatible stream boundary, and absence of Anthropic Messages support.

## Notes

ADR-0031 governs custom endpoint selection only. It remains related precedent and is not modified by this decision. Anthropic-like is a request payload dialect, not provider identity or transport routing.

## Status History

- 2026-07-08: Implementation and independent review PASS confirmed; remains Accepted.
- 2026-07-11: Capability-resolution decision (metadata-gated GPT-like capability, split resolver) Superseded by ADR-0049. Protocol-specific request serialization contract (`gpt-like` / `anthropic-like` request fields, output budgets, and stream boundary) remains authoritative and is retained by ADR-0049.
