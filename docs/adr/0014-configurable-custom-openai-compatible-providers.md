# ADR-0014: Configurable Custom OpenAI-Compatible Providers

- **Status:** Superseded by ADR-0015
- **Date:** 2026-05-19
- **Decision Maker:** Magi Metal
- **Related:** [ADR-0002](0002-use-mc-for-configuration-and-caches.md); [ADR-0006](0006-separate-openai-api-key-and-codex-oauth-transports.md); [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [ADR-0011](0011-dynamic-provider-model-catalog-discovery.md); [`src/providers/`](../../src/providers/); [`src/config/mod.rs`](../../src/config/mod.rs); [`src/login.rs`](../../src/login.rs); [`src/model_catalog.rs`](../../src/model_catalog.rs)
- **Supersedes:** None

## Context

`magi-code` currently has explicit provider identities for `openai` and `openai-codex`, with `openai-codex` as the default runtime provider. ADR-0006 deliberately separates standard OpenAI API-key transport from Codex OAuth transport because Codex is not a simple base URL override. The current source reflects that split: `src/providers/mod.rs` exposes `OPENAI_PROVIDER`, `OPENAI_CODEX_PROVIDER`, fixed Responses/Codex URLs, and concrete `OpenAiResponsesProvider` / `OpenAiCodexProvider` implementations; `src/config/mod.rs` resolves provider-keyed auth and restricts supported credential/provider combinations; `src/login.rs` only lists `openai-codex` for interactive login; and `src/model_catalog.rs` currently validates `/model` IDs as `provider/model-name` but only supports `openai-codex` catalog loading.

The requested feature adds a `/login` option for a user-defined custom provider. A custom provider must let the user choose a base URL and specify the environment variable name that supplies that provider's API key. Once configured, it becomes a selectable provider and `/model` should show models from all configured providers.

This crosses the ADR threshold because it changes the provider/config/auth boundary, introduces durable provider registry state, and expands the model catalog contract from one hardcoded provider to an aggregate across configured providers. The decision must not weaken the Codex OAuth separation from ADR-0006, and it must keep secrets out of durable non-secret settings per ADR-0008.

## Decision Drivers

- Support OpenAI-compatible providers whose endpoint base URL is user-configurable without hardcoding every provider in Rust source.
- Keep API keys out of persisted settings/auth records when the user chooses environment-variable-backed custom providers.
- Preserve ADR-0006: `openai-codex` remains a distinct OAuth/Codex transport and must not become a custom OpenAI-compatible provider.
- Keep provider selection and model IDs stable through `provider/model-name` identifiers so `/model` can aggregate multiple configured providers.
- Avoid storing raw credentials, authorization headers, account ids, or provider responses in provider registry or model catalog cache files.
- Keep provider construction, catalog discovery, and UI presentation separated: slash commands and TUI should consume provider-neutral service results, not own HTTP/auth logic.
- Leave room for future first-class providers without breaking user-defined custom provider IDs.

## Options Considered

### Option A: Durable custom provider registry with env-var-backed API keys

- Pros: Gives users durable provider definitions without storing secrets; supports multiple OpenAI-compatible endpoints; fits existing `~/.mc` config/cache boundaries; lets `/model` aggregate configured provider catalogs using stable `provider/model-name` IDs; keeps custom provider auth explicit as an environment variable lookup.
- Cons: Adds provider ID validation, config schema/versioning, URL validation, missing-env diagnostics, and aggregate catalog error handling.

### Option B: Single global OpenAI base URL override

- Pros: Smallest implementation surface; could reuse most standard OpenAI Responses code.
- Cons: Only supports one override at a time; cannot represent multiple configured providers in `/model`; risks repeating the ADR-0006 mistake of treating all OpenAI-family integrations as endpoint swaps; makes provider/model identity ambiguous.

### Option C: Store custom provider API keys directly in `~/.mc/auth.json`

- Pros: Login appears self-contained because users would not need shell environment variables at runtime.
- Cons: Expands secret persistence scope; conflicts with the requested environment-variable-name design; increases risk of logging or leaking API keys; duplicates credential lifecycle concerns already avoided by env-backed runtime configuration.

### Option D: Hardcode each additional OpenAI-compatible provider as a first-class provider

- Pros: Each provider can receive purpose-built validation, labels, and defaults.
- Cons: Requires code changes/releases for each endpoint; does not satisfy arbitrary custom providers; makes `/login` scale poorly; still needs a common aggregation model for `/model`.

## Decision

Chosen: **Durable custom provider registry with env-var-backed API keys**.

Rationale: Custom OpenAI-compatible providers should be represented as durable non-secret provider definitions under the `MC_HOME` configuration boundary, while their API keys remain runtime secrets loaded from user-named environment variables. A custom provider definition records the provider ID, display label, OpenAI-compatible base URL, API-key environment variable name, and optional catalog/model defaults. It does not store the API key value.

The architecture will distinguish three provider classes:

1. `openai-codex`: first-class Codex OAuth provider using Codex backend transport and ADR-0006 credential semantics.
2. `openai`: first-class standard OpenAI API-key provider using OpenAI Responses API semantics and `OPENAI_API_KEY` / existing API-key resolution.
3. Custom OpenAI-compatible providers: user-defined provider IDs using a standard OpenAI-compatible API-key transport, where the key is read from the configured environment variable name at runtime.

Custom provider IDs must be explicit, stable, and collision-safe. They must not equal reserved first-class IDs such as `openai` or `openai-codex`, must be safe for use in `provider/model-name` IDs and cache filenames, and should be validated with a conservative slug-like character set. Base URLs must be parsed and validated as HTTP(S) URLs. The implementation may normalize whether the user enters an API root or Responses-compatible endpoint, but that normalization must be documented and tested rather than guessed silently.

`/login custom provider` is a configuration flow, not a secret capture flow. It should collect and persist non-secret provider metadata, then report which environment variable must be set for authentication. Runtime auth resolution should read the named variable, produce a provider-specific missing-auth diagnostic when absent, and redact values in all debug and error surfaces.

`/model` should aggregate model catalogs across configured providers. First-class providers and custom providers can use provider-specific catalog capabilities, but the UI/command layer should receive a provider-neutral collection of sanitized catalog entries. If one provider fails auth or catalog refresh, that failure should be reported for that provider without preventing display of other configured providers whose catalogs are available. Cache records remain non-secret and keyed by provider ID.

## Consequences

- **Positive:** Users can configure multiple OpenAI-compatible providers without new releases or storing API keys in project-managed files.
- **Positive:** `/model` can become a true cross-provider selector while preserving stable `provider/model-name` display IDs from ADR-0011.
- **Positive:** Codex OAuth remains isolated from generic OpenAI-compatible base URL handling, preserving the safety boundary from ADR-0006.
- **Positive:** Provider definitions become inspectable and portable because they contain metadata only, not credentials.
- **Negative:** The config model gains a durable custom provider registry and must handle schema evolution, validation errors, and reserved-name collisions.
- **Negative:** Users must ensure their chosen API-key environment variables are present in the process environment before using a custom provider.
- **Negative:** OpenAI-compatible providers may differ in endpoint paths or model-list behavior despite sharing API shapes, so diagnostics and capability fallbacks must be precise.
- **Follow-on constraints:** Future provider additions must classify themselves as first-class transport providers or custom OpenAI-compatible definitions. Providers with different auth/header/body semantics must not be represented as generic custom providers.

## Implementation Impact

- **apps/api:** Not applicable; `magi-code` is a local Rust CLI project, not an API app.
- **apps/web:** Not applicable; no web UI is involved.
- **packages/shared:** Not applicable as named; equivalent shared runtime contracts should add typed custom provider definition and provider registry types in the Rust crate.
- **packages/utils:** Not applicable as named; equivalent helpers should centralize provider ID validation, URL normalization, environment-variable-name validation, and secret-safe diagnostics.
- **Migration/ops:** Add durable non-secret custom provider definitions under the `MC_HOME` configuration boundary. Existing `~/.mc/settings.json`, provider-keyed `~/.mc/auth.json`, and model catalog cache files should continue to load. No API keys are migrated into settings or provider registry files.

Expected source-level impact:

- `src/config/mod.rs`: introduce typed custom provider definitions and config loading/validation for provider registry state; preserve existing CLI/env/settings/default precedence; resolve custom provider credentials by reading the configured environment variable name; keep secret values out of serialized settings and debug output.
- `src/providers/`: add or generalize an OpenAI-compatible API-key provider constructor that accepts a custom base URL and provider ID while keeping `OpenAiCodexProvider` separate. Shared request/stream parsing may be reused only where the wire protocol is actually compatible.
- `src/login.rs`: extend provider listing and `/login` handling with a custom-provider configuration flow that persists provider metadata, validates reserved IDs/base URLs/env var names, and never prompts for or stores API-key values.
- `src/model_catalog.rs`: remove the `openai-codex`-only assumption from model ID validation and catalog loading; aggregate catalogs across first-class and configured custom providers; keep cache entries sanitized and keyed by safe provider IDs.
- `src/cli/` and interactive command handling: allow selecting configured custom providers, surface provider-specific missing-env diagnostics, and update `/model` selection through existing provider/model settings rules.
- Documentation: describe custom provider setup, environment-variable requirements, base URL expectations, `/model` aggregation behavior, cache location, and secret redaction guarantees.

## Verification

- **Automated:** Config tests proving custom provider definitions deserialize/serialize without secrets, reject reserved or malformed provider IDs, reject invalid base URLs and invalid environment variable names, and preserve existing settings/auth compatibility.
- **Automated:** Auth resolution tests proving custom providers read only their configured environment variable, report missing variables without leaking names' values, and do not accept Codex OAuth credentials or unrelated `OPENAI_API_KEY` values unless explicitly configured to use that env var name.
- **Automated:** Provider construction tests proving custom OpenAI-compatible providers target the configured base URL and apply API-key authorization without affecting `openai-codex` Codex URLs, headers, or OAuth behavior.
- **Automated:** Model catalog tests proving `/model` accepts `provider/model-name` IDs for configured providers, aggregates successful provider catalogs, preserves partial results when one provider fails, writes only sanitized cache records, and rejects unsafe provider IDs for cache paths.
- **Manual:** In an isolated `MC_HOME`, configure a custom provider with a fake/safe environment variable name, confirm the provider appears in `/login` status/listing, set the variable for a real OpenAI-compatible endpoint, run `/model`, select `custom-id/model`, restart, and confirm provider/model precedence works without printing secrets.

## Notes

Do not log API-key values read from custom environment variables. Do not persist them in `settings.json`, `auth.json`, provider registry files, model catalog cache, command history, diagnostics, or test fixtures.

If a custom endpoint needs OAuth, nonstandard headers, non-OpenAI request body fields, or a materially different model catalog shape, it should become a first-class provider decision instead of being forced through the generic custom provider path.

The exact file used for provider registry state is an implementation detail, but it must live under `MC_HOME`, be documented, be non-secret, and be covered by compatibility tests. If custom provider metadata is stored inside `settings.json`, it remains subject to ADR-0008's no-secrets rule.

## Status History

- 2026-05-19: Accepted
- 2026-05-19: Superseded by ADR-0015 because custom provider auth semantics now allow explicitly no-auth providers with blank/omitted API-key environment variable names.
