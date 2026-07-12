# PRD-0073: Provider-Wide GPT-Like Reasoning Capability

- **Status:** Superseded by PRD-0074
- **Date:** 2026-07-11
- **Author:** Magi Metal
- **Related:** [ADR-0049](../adr/0049-provider-wide-gpt-like-reasoning-capability.md), [ADR-0051](../adr/0051-metadata-gated-custom-gpt-like-reasoning-capability.md), [PRD-0072](0072-custom-provider-reasoning-protocol.md), [PRD-0040](0040-model-thinking-level-control.md)
- **Supersedes:** PRD-0072 capability-criteria only (PRD-0072 remains the record of shipped protocol-specific request-field serialization; see revision note)

## Problem Statement

Configured custom providers support `reasoning_protocol = "gpt-like"`, but capability resolution was metadata-gated. A GPT-like custom provider with no catalog reasoning metadata exposed only `default` in Mission Control, the main runtime, and subagent overrides, so metadata-free custom GPT aliases could not select canonical GPT-style reasoning levels and persisted higher settings silently clamped to `default`.

`reasoning_protocol = "gpt-like"` is an operator assertion covering **every model in that configured provider**. It must make canonical GPT-style levels selectable and enforceable for catalog-discovered models, aliases, and `extra_models`, even where catalog reasoning metadata is absent. It must control capability resolution and existing GPT-shaped request serialization only; it must not alter endpoint selection, authentication, catalog discovery, or response parsing.

## User Stories

- As a custom-provider user, I want metadata-free GPT-like models and aliases to expose `default|low|medium|high` so I can pick a reasoning effort without first enriching catalog metadata.
- As an existing user who omits `reasoning_protocol`, I want my metadata-free custom provider to behave as a provider-wide GPT-like provider so that reasoning levels are available by default.
- As a custom Anthropic-like user, I want selectable levels to remain intersected with `default|high|max` because that is a serializer constraint, not a provider-wide capability assertion.
- As a first-party (`openai-codex`, Anthropic, Claude Code) user, I want capability behavior unchanged.
- As a maintainer, I want one resolver to own all capability precedence with no duplicated policy branches.

## Scope

### In Scope

- One typed shared capability resolver `available_thinking_levels(provider, model, catalog, scope)` with a required `ThinkingCapabilityScope::{BuiltIn, Custom(CustomReasoningProtocol)}`.
- Locked capability precedence: non-empty catalog `reasoning_efforts` win (normalized); otherwise `Custom(GptLike)` returns `EFFORT_GENERIC`; otherwise built-in profile; otherwise `supports_reasoning == true` returns `EFFORT_GENERIC`; otherwise `default` only.
- `Custom(GptLike)` scope wins over built-in model-name/wildcard profiles and coarse `supports_reasoning == false`; `Custom(AnthropicLike)` remains a serializer constraint intersected with `default|high|max`.
- Migrate Mission Control, main runtime, subagent overrides, and first-party Anthropic resolution onto the shared resolver; remove `available_custom_thinking_levels` and duplicated policy branches.
- Non-destructive clamp of unsupported persisted levels; explicit catalog efforts remain authoritative; `xhigh` only via exact metadata or first-party profile.
- Preserve existing protocol-specific request serialization (GPT-like `reasoning_effort` / Responses `reasoning`; Anthropic-like `thinking`); capability gate drives Responses `{"summary":"auto"}`.

### Out of Scope

- Per-model custom-provider reasoning configuration.
- New thinking levels or protocol values.
- Capability probes, automatic downgrade/retry, model-name/host inference, or upstream compatibility promises.
- Catalog/cache schema or fingerprint changes.
- Provider authentication, endpoint selection, tool transport, parser, or broad catalog refactors.
- First-party provider capability changes.
- Async runtime or dependency additions.

## Acceptance Criteria

- [ ] One typed shared resolver owns all precedence; no caller duplicates capability policy; `available_custom_thinking_levels` removed.
- [ ] Metadata-free custom GPT-like models expose `default|low|medium|high` in Mission Control, main runtime, and subagent overrides.
- [ ] Explicit non-empty catalog efforts remain authoritative and normalized.
- [ ] Custom GPT-like scope wins over built-in profiles and coarse false metadata; Anthropic-like behavior remains intentionally distinct.
- [ ] Effective unsupported persisted level clamps non-destructively to `default`; stored selection is not rewritten and works after provider switch.
- [ ] GPT-like selected effective levels reach existing endpoint-specific request serializers with no endpoint/auth/discovery/parser/session/prompt behavior changes outside the stated reasoning payload effect.
- [ ] Dead split-resolver code, obsolete tests, and unused imports/exports are removed.
- [ ] Governance and shipped-document updates are complete, indexed, and cross-linked.

## Technical Surface

- **Thinking/runtime:** `src/thinking.rs` (shared resolver, required scope, `capability_scope_for_provider`), `src/agent/runner.rs` (main runtime scope derivation and first-party Anthropic `BuiltIn`), `src/tui/controller/app_support.rs` and TUI callers (`app/{mod.rs,auth.rs,catalog.rs}`), `src/subagents/{config.rs,worker.rs,mod.rs}` (resolved-provider record carrying provider and scope; failure propagation).
- **Provider:** `src/providers/openai/bodies.rs` serialization contract unchanged from ADR-0048.
- **Config:** `CustomReasoningProtocol` Serde default of `GptLike` unchanged; scope is derived at runtime, not persisted.
- **Docs/governance:** ADR-0049, PRD-0072 revision, README, configuration docs, CHANGELOG, ADR/PRD indexes.

## UX Notes

Omitting `reasoning_protocol` is intentionally an implicit provider-wide GPT-like assertion for metadata-free custom providers. Existing providers that omit the key may newly show four selectable levels, and a persisted `low`/`medium`/`high` may now generate GPT reasoning fields. Custom Anthropic-like providers keep intersected `default|high|max` and unchanged request serialization.

## Compatibility Behavior Change

- Existing providers that omit the key may newly show four selectable levels.
- A persisted `low`/`medium`/`high` may now generate GPT reasoning fields.
- On the Responses endpoint, effective `default` now gets `{"summary":"auto"}` whenever the provider-wide capability gate is on; Chat Completions default continues omitting `reasoning_effort`.
- No probe, model allowlist, host inference, silent downgrade, or retry is allowed. If upstream rejects GPT reasoning fields, surface the normal provider error.

## Open Questions

- None active. Capability probes and per-model custom-provider reasoning remain explicitly out of scope.

## Revision History


- 2026-07-11: Superseded by PRD-0074; implementation correction changed custom GPT-like capability from provider-wide assertion to metadata-gated exposure. Codex cache-key behavior remains unverified.
- 2026-07-11: Active. Supersedes PRD-0072 capability-resolution criteria; PRD-0072 remains the historical record of shipped protocol-specific request-field serialization and is cross-linked here.
