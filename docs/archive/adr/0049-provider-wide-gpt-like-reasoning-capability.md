# ADR-0049: Provider-Wide GPT-Like Reasoning Capability

- **Status:** Superseded by ADR-0051
- **Date:** 2026-07-11
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0073](../prd/0073-provider-wide-gpt-like-reasoning-capability.md), [PRD-0074](../prd/0074-metadata-gated-custom-gpt-like-reasoning-capability.md), [ADR-0031](0031-custom-provider-endpoint-selection-config.md)
- **Supersedes:** [ADR-0048](0048-custom-provider-reasoning-protocol.md) (metadata-gated GPT-like capability resolution only; protocol-specific request serialization contract from ADR-0048 remains in force)

## Context

`reasoning_protocol` on a configured custom provider is an operator assertion about **every model in that provider**. ADR-0048 treated reasoning capability as metadata-gated: a GPT-like custom provider gained no provider-wide capability, so metadata-free custom GPT aliases exposed only `default` in Mission Control, the main runtime, and subagent overrides, and persisted higher settings silently clamped.

Custom Anthropic-like providers already filter selectable levels after resolution; that is a serializer constraint, not a provider-wide capability assertion. Capability policy was split across `available_thinking_levels`, `available_custom_thinking_levels`, and duplicated `map_or_else` / `if let custom` branches in the TUI controller, main runtime, and subagent worker.

## Decision Drivers

- A configured `reasoning_protocol = "gpt-like"` must make canonical GPT-style levels selectable and enforceable for catalog-discovered models, aliases, and `extra_models`, even where catalog reasoning metadata is absent.
- One typed shared resolver must own all capability precedence; no caller duplicates policy.
- First-party `openai-codex`, Anthropic, and Claude Code capability behavior must not change.
- Capability resolution must be non-destructive: an unsupported persisted level clamps to `default` without rewriting global persisted settings.
- Custom Anthropic-like behavior must remain intentionally distinct (a serializer constraint).
- No probe, model allowlist, host inference, silent downgrade, retry, endpoint/auth/discovery/parser/session/prompt behavior change, or new dependency is allowed.

## Options Considered

### Option A: One typed shared resolver with a required capability scope

- Pros: Single precedence owner; required scope removes built-in-vs-failed-lookup ambiguity; custom GPT-like scope is a provider-wide assertion; explicit catalog efforts remain authoritative; custom Anthropic-like stays a serializer constraint; testable.
- Cons: Every caller must construct a typed scope from configured-provider state.

### Option B: Keep split resolver and add a provider-wide GPT-like filter post-hoc

- Pros: Smaller diff at the resolver entry points.
- Cons: Duplicated policy branches remain; capability precedence and serialization filtering blur; callers keep independently choosing base vs custom resolution.

### Option C: Infer provider-wide capability from provider id/name or host

- Pros: No explicit scope plumbing.
- Cons: Provider ids, names, hosts, and model prefixes do not reliably identify capability; ambiguous between built-in and configured custom; violates non-inference constraint.

## Decision

Chosen: **Option A: One typed shared resolver with a required capability scope**.

Introduce a required typed scope, `ThinkingCapabilityScope::{BuiltIn, Custom(CustomReasoningProtocol)}`. Refactor capability resolution into one shared resolver `available_thinking_levels(provider, model, catalog, scope)`. Remove `available_custom_thinking_levels`. All capability consumers (Mission Control, main runtime, subagent overrides, first-party Anthropic) construct the scope from successfully loaded configured-provider state and call the same resolver.

### Capability precedence (locked)

1. A **non-empty** catalog `reasoning_efforts` list wins; normalized with `default`, deduplicated, canonical stable order.
2. Otherwise, `Custom(GptLike)` scope returns `EFFORT_GENERIC` (`default|low|medium|high`) regardless of model name or coarse `supports_reasoning` value.
3. Otherwise, built-in provider/model profile applies.
4. Otherwise, catalog `supports_reasoning == true` returns `EFFORT_GENERIC`.
5. Otherwise return `default` only.

Empty `reasoning_efforts` means absent metadata, not an explicit empty capability set.

### Required invariants

- Scope is never `Option`; `None` must not ambiguously represent built-in versus failed custom lookup. Construct `Custom(protocol)` only from successfully loaded configured-provider state; do not infer it from provider ids or names.
- `Custom(GptLike)` scope wins over built-in model-name/wildcard profiles and coarse `supports_reasoning == false`.
- `Custom(AnthropicLike)` is a serializer constraint: retain current base resolution (including wildcard profiles), then intersect with `default|high|max`.
- The resolver has no writes: it does not mutate catalog, cache fingerprints, settings, or persisted selected level.
- `normalize_thinking_levels` remains canonical and `EFFORT_GENERIC` is not widened.
- `resolve_thinking_level` clamps an unsupported persisted selection to `default` non-destructively.

### Omitted/default protocol compatibility

`CustomReasoningProtocol` defaults through Serde to `GptLike`. Omitting `reasoning_protocol` is intentionally an implicit provider-wide GPT-like assertion for existing metadata-free custom providers. This is a deliberate compatibility behavior change documented in PRD-0073 and the configuration docs.

### Request serialization

Protocol-specific request serialization from ADR-0048 remains in force. The resolver decides selectable and effective level; the runtime passes the effective level plus the existing summary gate to `ProviderRequest`; OpenAI-compatible body builders serialize it. Required output shapes:

| Endpoint / protocol / effective level | Request body |
| --- | --- |
| GPT-like Chat Completions / `high` | `"reasoning_effort":"high"` |
| GPT-like Responses / `high` | `"reasoning":{"summary":"auto","effort":"high"}` |
| GPT-like Chat Completions / `default` | omit `reasoning_effort` |
| GPT-like Responses / `default` when capability gate is on | `"reasoning":{"summary":"auto"}` |
| Anthropic-like | remove GPT-like fields; preserve existing `thinking` contract only for supported effective levels |

No both GPT-like and Anthropic-like fields. No chain-of-thought exposure. Endpoint URL, tools, stream fields, parser, auth, and catalog requests unchanged.

## Consequences

- **Positive:** Metadata-free custom GPT-like models expose `default|low|medium|high` in Mission Control, main runtime, and subagent overrides.
- **Positive:** One resolver owns all precedence; dead split-resolver code and duplicated policy branches removed.
- **Positive:** Explicit catalog efforts remain authoritative and normalized; persisted unsupported levels clamp non-destructively.
- **Positive:** Custom Anthropic-like remains intentionally distinct; first-party providers unchanged.
- **Negative:** Existing metadata-free custom providers that omit `reasoning_protocol` may newly show four selectable levels; a persisted `low`/`medium`/`high` may now generate GPT reasoning fields; Responses default now gets `{"summary":"auto"}` when the capability gate is on. This is documented compatibility behavior change.
- **Follow-on constraints:** Per-model custom-provider reasoning configuration, new levels, capability probes, automatic downgrade/retry, host/model inference, and upstream compatibility promises remain non-goals.

## Implementation Impact

- **apps/api:** Not applicable; local CLI.
- **apps/web:** Not applicable.
- **packages/shared:** Not applicable; typed settings schema is equivalent contract.
- **packages/utils:** No generic utility change.
- **Migration/ops:** No migration. Omitted `reasoning_protocol` reads as `gpt-like` as before; no secrets move or persist. Capability scope is derived at runtime from configured-provider state, not persisted.
- **Source boundary:** `src/thinking.rs` owns the shared resolver and required scope; TUI controller support, main runtime, and subagent worker/resolver construct the scope from loaded effective config and call the shared resolver; OpenAI-compatible body builders serialize dialect-specific fields unchanged from ADR-0048.

## Verification

- **Completed:** Focused `src/thinking.rs` table-driven coverage for generic fallback, exact-effort normalization, `xhigh` preservation, empty-effort behavior, coarse `supports_reasoning` true/false/missing under GPT-like scope, `zai/glm-5.2` wildcard asymmetry, non-destructive clamp, and capability-gate semantics.
- **Completed:** TUI support test for metadata-free GPT-like custom provider cache entry exposing four selectable levels.
- **Completed:** Request body coverage for GPT-like default/`high`/explicit-`max` shapes across Chat Completions and Responses, default omission, Responses default summary object, and unsupported persisted level clamping before serialization.
- **Completed:** Subagent override resolver returns both provider and scope from one successful effective config load; settings/effective-config failures propagate and do not silently select `BuiltIn`.
- **Completed:** `cargo fmt --check`, `cargo check`, `cargo clippy -- -D warnings` pass; full `cargo test --quiet` passes.

## Notes

ADR-0031 governs custom endpoint selection only and is not modified. ADR-0048's protocol-specific request-field serialization contract remains authoritative; this decision only changes capability precedence and ownership, making the metadata-gated GPT-like capability decision in ADR-0048 obsolete.

## Status History

- 2026-07-11: Accepted; supersedes ADR-0048's metadata-gated GPT-like capability decision while retaining ADR-0048 request-serialization contract.

- 2026-07-11: Superseded by ADR-0051 because the provider-wide GPT-like capability assertion was materially incorrect; metadata-gated capability resolution is now authoritative.
