# PRD-0074: Metadata-Gated Custom GPT-Like Reasoning Capability

- **Status:** Completed
- **Date:** 2026-07-11
- **Author:** Magi Metal
- **Related:** [ADR-0051](../adr/0051-metadata-gated-custom-gpt-like-reasoning-capability.md), [PRD-0073](0073-provider-wide-gpt-like-reasoning-capability.md), [PRD-0072](0072-custom-provider-reasoning-protocol.md)
- **Supersedes:** [PRD-0073](0073-provider-wide-gpt-like-reasoning-capability.md)

## Problem Statement

Custom OpenAI-compatible providers can select a GPT-like request dialect, but that dialect does not prove every model supports reasoning effort fields. Capability exposure must use catalog evidence and fall back safely when metadata is absent.

## User Stories

- As a custom-provider user, I want supported models to expose reasoning levels without unsupported fields being sent to unknown models.
- As a maintainer, I want explicit catalog metadata to control capability exposure without host, alias, or provider-name inference.
- As an existing user, I want unsupported persisted levels to clamp to `default` without rewriting settings.

## Scope

### In Scope

- Shared capability resolution across Mission Control, main runtime, and subagent overrides.
- Non-empty catalog `reasoning_efforts` as authoritative evidence.
- Generic levels for `supports_reasoning: true`; `default` only for missing or false metadata.
- Existing protocol-specific GPT-like and Anthropic-like serialization.
- Non-destructive persisted-level clamping.

### Out of Scope

- Capability probes, retries, automatic downgrade, model-name/host inference, new levels, endpoint/auth/discovery/parser changes, and provider-wide capability assumptions.
- Codex backend cache-key acceptance or scope; evidence remains unavailable.

## Acceptance Criteria

- [x] One shared resolver owns custom capability precedence.
- [x] Metadata-free and explicit-false custom GPT-like models expose only `default`.
- [x] Explicit catalog efforts override fallback data; explicit `supports_reasoning: true` exposes generic levels.
- [x] Persisted unsupported levels clamp to `default` without rewriting settings.
- [x] First-party provider behavior and protocol-specific serializers remain unchanged.
- [x] Governance records and changelog describe metadata-gated capability behavior.

## Technical Surface

- **Runtime:** `src/thinking.rs`, main runtime, Mission Control, and subagent resolution callers.
- **Provider:** Existing OpenAI-compatible request dialect serializers.
- **Governance:** [ADR-0051](../adr/0051-metadata-gated-custom-gpt-like-reasoning-capability.md); supersedes [PRD-0073](0073-provider-wide-gpt-like-reasoning-capability.md).

## Revision History

- 2026-07-11: Completed and superseded PRD-0073; corrected capability policy from provider-wide assertion to metadata-gated resolution. Codex cache-key behavior remains unverified.
