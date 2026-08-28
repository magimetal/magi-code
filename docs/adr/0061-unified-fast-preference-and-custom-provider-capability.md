# ADR-0061: Unified Fast Preference and Explicit Custom Provider Capability

- **Status:** Accepted
- **Date:** 2026-08-27

## Decision

Fast mode is one provider-neutral, non-secret global preference at `fast.enabled`, defaulting to `false`. Project settings cannot override it, and the existing Fast settings APIs read and write only global settings.

Fast applies to eligible primary turns, subagents, and manual or automatic blocking compaction. Session-title requests are excluded.

Custom providers may explicitly declare Fast capability with nested metadata:

```json
{"fast_mode":{"service_tier":"priority","models":["model-id"]}}
```

The tier is an ASCII identifier and outer whitespace is trimmed at load time. Model IDs are exact values: they are not trimmed, leading, trailing, or internal whitespace is invalid, IDs are limited to 200 Unicode characters, and `*` is allowed only as the sole exact model entry. Raw IDs keep schema `uniqueItems` aligned with runtime duplicate rejection. Runtime also rejects control characters and secret-like values, which JSON Schema cannot express. This metadata is never inferred or collected by login prompts. Existing nested metadata is preserved by provider upserts.

Runtime request emission, returned-tier tracking, and user-facing Fast status are shipped behavior. Successful eligible requests keep an in-memory, session-local observation keyed by canonical provider/model; it is used by `/fast status` and Mission Control, and is never written to settings, JSONL, or provider replay. Failed and cancelled requests do not create observations. Session changes clear the observation view.

## Consequences

This removes the provider-specific Fast preference and the accidental flat custom-provider tier field. Capability claims remain explicit and model-scoped, while the user preference remains global.
