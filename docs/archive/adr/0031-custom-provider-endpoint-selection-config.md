# ADR-0031: Custom Provider Endpoint Selection Config

- **Status:** Accepted
- **Date:** 2026-05-28
- **Decision Maker:** Magi Metal
- **Related:** [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [ADR-0018](0018-codex-oauth-and-custom-chat-completions-provider-boundary.md); [`src/config/custom_provider_config.rs`](../../src/config/custom_provider_config.rs); [`src/config/settings.rs`](../../src/config/settings.rs); [`src/providers/openai.rs`](../../src/providers/openai.rs)
- **Supersedes:** None

## Context

ADR-0018 made custom OpenAI-compatible providers target Chat Completions by default: `POST {base_url}/chat/completions` for streaming model interaction and `GET {base_url}/models` for discovery. That default is still the broadest compatibility target for local servers and third-party OpenAI-compatible providers.

Some custom providers expose or prefer the OpenAI Responses API request shape instead. Treating all custom providers as Chat Completions blocks those providers even when their API root, authentication model, and model catalog behavior fit the existing custom-provider boundary.

The configuration surface already stores non-secret custom-provider metadata in `~/.mc/settings.json` under `custom_providers.<id>`. Endpoint shape is also non-secret provider metadata. The runtime needs a durable provider-level selector without changing the Codex OAuth boundary, credential handling, or base URL normalization contract.

## Decision Drivers

- Preserve existing custom provider behavior for current settings files and Chat Completions-compatible providers.
- Let users opt a specific custom provider into the Responses endpoint when that provider supports or requires it.
- Keep endpoint shape explicit in typed configuration instead of inferring it from provider id, model name, base URL, or auth state.
- Keep secrets out of `settings.json`; the new field must be a non-secret boolean only.
- Avoid changing `openai-codex`, Codex OAuth auth, or Codex backend request semantics.
- Keep model catalog discovery stable through `{base_url}/models` for custom providers.

## Options Considered

### Option A: Provider-level boolean with Chat Completions default

- Pros: Existing custom providers remain compatible; users can opt in per provider; schema is simple; no secret material is introduced; endpoint choice is easy to test.
- Cons: Adds one more custom-provider setting and requires request construction to support two custom-provider body shapes.

### Option B: Switch all custom providers to Responses

- Pros: One request shape for custom providers that match OpenAI's newer API surface.
- Cons: Breaks existing local and third-party Chat Completions-compatible providers; reverses ADR-0018's compatibility choice; forces migration for users who do not need Responses.

### Option C: Infer endpoint shape automatically

- Pros: Avoids a visible setting in simple cases.
- Cons: Provider id, model name, host, and base URL are not reliable protocol indicators; inference failures would send the wrong payload shape to upstream providers and make debugging harder.

## Decision

Chosen: **Provider-level boolean with Chat Completions default**.

Add optional custom-provider setting `use_responses_endpoint` under each `custom_providers.<id>` record in `~/.mc/settings.json`.

- When absent or `false`, custom providers continue to use Chat Completions: `POST {base_url}/chat/completions` with the existing Chat Completions request and streaming parser behavior.
- When `true`, that custom provider uses Responses: `POST {base_url}/responses` with the Responses request shape and compatible streaming parser behavior.
- Custom provider model discovery remains `GET {base_url}/models` regardless of endpoint mode.
- Endpoint mode is resolved from the selected custom provider's own settings only. It is not inherited globally and is not inferred from provider id, model id, base URL, auth method, or environment variables.
- `openai-codex` remains separate and unchanged. This setting is only for configured custom providers.

## Consequences

- **Positive:** Existing users get no behavior change because the default remains Chat Completions.
- **Positive:** Responses-capable custom providers can be used without adding another first-class provider type or overloading the Codex transport.
- **Positive:** The provider protocol choice is visible, durable, and testable in the same settings object as `label`, `base_url`, `api_key_env_var`, and `models_dev_provider`.
- **Negative:** Custom-provider request construction now has two endpoint/body variants to keep covered by tests.
- **Negative:** Users must know which endpoint their custom provider supports; the runtime will not auto-detect protocol shape.
- **Follow-on constraints:** Any future endpoint modes must be explicit typed settings or a small enum migration, not hostname/model inference. Credential resolution must remain independent from endpoint selection.

## Implementation Impact

- **apps/api:** Not applicable; `magi-code` is a local CLI project, not an API service.
- **apps/web:** Not applicable; no web app is involved.
- **packages/shared:** Not applicable as named; the equivalent shared contract is the typed custom-provider settings schema.
- **packages/utils:** Not applicable as named; endpoint selection should stay in config/provider helpers rather than generic utilities.
- **Migration/ops:** Existing `~/.mc/settings.json` files deserialize with `use_responses_endpoint` defaulting to `false`. No migration is required. No secrets are added or moved.

Expected source and documentation impact:

- `src/config/custom_provider_config.rs`: add `use_responses_endpoint: bool` to `CustomProviderConfig` with serde default `false` and skipped serialization when false.
- `src/config/settings.rs`: preserve unknown fields as before and validate/default the new known custom-provider field through existing settings load paths.
- `src/providers/openai.rs`: carry custom-provider endpoint mode into provider construction and build either `/chat/completions` plus Chat Completions body or `/responses` plus Responses body.
- `src/providers/stream.rs`: ensure the selected endpoint mode uses the matching streaming event parser, reusing existing Responses parsing behavior where compatible.
- `src/agent/runner.rs` and `src/model_catalog.rs`: pass the provider-level endpoint mode into runtime provider construction while leaving `/models` discovery unchanged.
- `README.md`: document `custom_providers.<id>.use_responses_endpoint`, default `false`, and example placement without including credentials.

## Verification

- **Automated:** Config tests prove missing `use_responses_endpoint` defaults to `false`, explicit `false` preserves Chat Completions, and explicit `true` is accepted for a custom provider.
- **Automated:** Provider tests prove default custom providers target `{base_url}/chat/completions` and `use_responses_endpoint: true` targets `{base_url}/responses` with the expected request body shape.
- **Automated:** Tests prove model catalog requests still target `{base_url}/models` for both endpoint modes.
- **Automated:** Tests prove `openai-codex` request construction and auth readiness are unaffected by custom-provider endpoint settings.
- **Manual:** In an isolated `MC_HOME`, configure one custom provider without the field and one with `use_responses_endpoint: true`; verify each sends the expected endpoint path without printing or storing secrets.

## Notes

Do not accept endpoint URLs in `base_url` to select protocol shape. `base_url` remains an API root URL such as `/v1`, `/v4`, `/api`, or a bare HTTPS host; `use_responses_endpoint` selects which request path is appended.

If a provider supports both endpoints, keep the default at Chat Completions unless the user explicitly opts into Responses. Backward compatibility here is not sentimental. It just prevents unnecessary shrapnel.

## Status History

- 2026-05-28: Accepted
