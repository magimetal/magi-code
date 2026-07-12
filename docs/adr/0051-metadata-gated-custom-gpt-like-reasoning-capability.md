# ADR-0051: Metadata-Gated Custom GPT-Like Reasoning Capability

- **Status:** Accepted
- **Date:** 2026-07-11
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0074](../prd/0074-metadata-gated-custom-gpt-like-reasoning-capability.md), [ADR-0049](0049-provider-wide-gpt-like-reasoning-capability.md), [ADR-0031](0031-custom-provider-endpoint-selection-config.md)
- **Supersedes:** [ADR-0049](0049-provider-wide-gpt-like-reasoning-capability.md)

## Context

ADR-0049 incorrectly treated `reasoning_protocol = "gpt-like"` as proof that every model at a custom endpoint supports reasoning effort fields. An OpenAI-compatible request dialect does not establish model capability. Metadata-free and explicitly unsupported custom models must not receive generic reasoning parameters.

The implemented correction preserves protocol-specific serialization while making capability exposure evidence-based. Codex backend cache-key behavior remains unverified; this ADR makes no cache contract claim.

## Decision Drivers

- Avoid sending unsupported reasoning fields to arbitrary custom endpoints.
- Keep explicit catalog capability metadata authoritative.
- Preserve existing GPT-like and Anthropic-like request dialects.
- Keep persisted-level fallback non-destructive.
- Avoid provider-name, host, alias, or model-prefix inference.

## Decision

Use one shared capability resolver with this precedence:

1. Non-empty catalog `reasoning_efforts`, normalized and deduplicated, wins.
2. Otherwise, `supports_reasoning == true` exposes existing generic levels.
3. Otherwise, custom GPT-like exposes `default` only.
4. Custom Anthropic-like retains its existing serializer-specific intersection.

`reasoning_protocol` selects request serialization dialect; it does not assert model capability. Unsupported persisted selections resolve to `default` without rewriting settings. First-party provider behavior remains unchanged.

## Consequences

- Metadata-free and `supports_reasoning: false` custom GPT-like models expose only `default` and do not receive effort parameters.
- Explicit catalog efforts remain authoritative; explicit `supports_reasoning: true` permits generic levels.
- Aliases, `extra_models`, labels, hosts, and provider ids do not advertise capability.
- Existing endpoint, authentication, discovery, parser, session, prompt, and cache-key behavior is unchanged.
- Codex `prompt_cache_key` acceptance and scope remain unknown and require authoritative backend evidence before any decision.

## Verification

- **Completed:** Focused resolver, clamp, request-serialization, and custom-provider regression coverage was added by the implementation.
- **Unknown:** Codex backend cache-key contract is not verified by public documentation or static source inspection.

## Status History

- 2026-07-11: Accepted; supersedes ADR-0049 because its provider-wide capability assertion was materially incorrect. Retains protocol-specific serialization boundaries and leaves Codex cache-key behavior unresolved.
