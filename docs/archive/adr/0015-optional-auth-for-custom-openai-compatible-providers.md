# ADR-0015: Optional Auth for Custom OpenAI-Compatible Providers

- **Status:** Superseded by ADR-0018
- **Date:** 2026-05-19
- **Decision Maker:** Magi Metal
- **Related:** [ADR-0002](0002-use-mc-for-configuration-and-caches.md); [ADR-0006](0006-separate-openai-api-key-and-codex-oauth-transports.md); [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [ADR-0011](0011-dynamic-provider-model-catalog-discovery.md); [ADR-0014](0014-configurable-custom-openai-compatible-providers.md); [PRD-0021](../prd/0021-custom-provider-login-and-multi-provider-model-selection.md); [PRD-0022](../prd/0022-custom-provider-tui-setup-ux-refinement.md); [`src/providers/`](../../src/providers/); [`src/config/mod.rs`](../../src/config/mod.rs); [`src/login.rs`](../../src/login.rs); [`src/model_catalog.rs`](../../src/model_catalog.rs)
- **Supersedes:** ADR-0014

## Context

ADR-0014 established configurable custom OpenAI-compatible providers with durable non-secret provider metadata: provider ID, display label, base URL, and an API-key environment variable name. It intentionally avoided storing API-key values and treated missing environment-variable values as provider-specific missing-auth diagnostics.

The custom provider setup requirement has changed: setup should be multi-step and must allow the API-key environment variable field to be empty because some OpenAI-compatible providers, local model servers, proxies, or trusted network endpoints do not require API-key authentication. This materially changes ADR-0014 because the previous decision made the environment-variable name part of the required custom provider auth contract and described missing env vars as a readiness/auth failure.

This ADR replaces ADR-0014 while preserving its core boundaries: custom provider configuration remains durable and non-secret, Codex OAuth remains separate, model IDs remain provider-qualified, and provider catalog/cache data must remain secret-free.

## Decision Drivers

- Support custom OpenAI-compatible providers that require API-key authentication and providers that require no API-key authentication.
- Preserve the no-secret-persistence rule from ADR-0008: API-key values are never stored in settings, auth files, provider registries, caches, logs, transcripts, or test fixtures.
- Keep setup explicit enough that users know whether a provider is configured for env-var-backed auth or no auth.
- Preserve ADR-0006: `openai-codex` remains a distinct OAuth/Codex transport and must not be represented as a custom no-auth provider.
- Keep provider/model IDs stable and collision-safe for model selection and cache keys.
- Avoid false readiness failures for no-auth providers while still producing actionable diagnostics for providers configured with an env var whose value is missing.

## Options Considered

### Option A: Optional auth mode in custom provider metadata

- Pros: Represents both env-var-backed and no-auth providers with one durable provider definition; avoids fake env var names; keeps secret values out of config; makes runtime behavior explicit and testable; preserves multi-provider model aggregation.
- Cons: Requires schema/validation changes, UI branching, auth-mode-specific diagnostics, and provider readiness logic that distinguishes "no auth required" from "auth configured but missing".

### Option B: Require users to enter a dummy environment variable for no-auth providers

- Pros: Minimal change from ADR-0014 and simpler data shape.
- Cons: Misrepresents provider auth semantics; causes unnecessary missing-env diagnostics; teaches users to configure meaningless variables; makes no-auth providers appear broken until users add irrelevant process environment state.

### Option C: Infer no-auth mode when the configured environment variable is missing

- Pros: Avoids adding an explicit auth mode or optional field.
- Cons: Unsafe ambiguity: a typo in an env var name would silently downgrade authenticated requests to unauthenticated requests; diagnostics become unreliable; providers that require auth fail later and less clearly.

### Option D: Split no-auth providers into a separate provider type

- Pros: Makes auth behavior explicit at the type level.
- Cons: Duplicates most custom provider configuration and catalog logic; complicates `/login`, `/model`, and cache flows without adding meaningful architectural separation because the wire protocol remains OpenAI-compatible.

## Decision

Chosen: **Optional auth mode in custom provider metadata**.

Rationale: Custom OpenAI-compatible provider definitions will continue to store durable non-secret metadata under the `MC_HOME` configuration boundary, but authentication becomes optional. A custom provider must record provider ID, display label, and base URL. It may also record an API-key environment variable name when the provider requires bearer/API-key authentication. If the env var name is blank or omitted through the supported setup flow, the provider is explicitly configured as no-auth.

The architecture will distinguish these provider classes and auth modes:

1. `openai-codex`: first-class Codex OAuth provider using Codex backend transport and ADR-0006 credential semantics.
2. `openai`: first-class standard OpenAI API-key provider using OpenAI Responses API semantics and existing API-key resolution.
3. Custom OpenAI-compatible providers with env-var-backed auth: user-defined provider IDs whose requests read the configured environment variable at runtime and fail readiness/auth resolution when that variable is unset.
4. Custom OpenAI-compatible providers with no auth: user-defined provider IDs whose requests omit authorization credentials and are considered auth-ready without any API-key environment variable.

The setup flow should be multi-step and explicit. It may present the API-key environment variable step as optional, but it must not treat blank input as a secret value, an invalid value, or a request to read `OPENAI_API_KEY` implicitly. For providers configured with an environment variable name, runtime auth resolution must read only that named variable and redact values. For providers configured with no auth, runtime request construction must not add an authorization header derived from unrelated defaults.

Provider readiness and diagnostics must be auth-mode-specific: missing-env diagnostics apply only to env-var-backed custom providers; no-auth providers should surface connectivity, protocol, or catalog errors directly. Provider definitions and model catalog caches remain non-secret and keyed by safe provider IDs.

## Consequences

- **Positive:** Users can configure local or trusted OpenAI-compatible endpoints that do not require API keys without fake environment variables.
- **Positive:** Auth behavior becomes explicit: configured env-var auth fails fast when missing; no-auth providers do not fail readiness on absent secrets.
- **Positive:** The no-secret persistence boundary remains intact because optional auth stores at most an environment variable name, never a value.
- **Positive:** `/model` aggregation can include no-auth providers without requiring process environment setup.
- **Negative:** The config model and UI validation must distinguish omitted/blank auth from malformed env-var names.
- **Negative:** Implementations must avoid accidental fallback to global OpenAI credentials for no-auth custom providers.
- **Negative:** Existing custom provider records created under ADR-0014 may need compatibility handling so absent or empty auth fields are interpreted intentionally and older non-empty env var fields keep their original behavior.
- **Follow-on constraints:** Providers with OAuth, custom headers, signed requests, or materially different request/catalog semantics still require a first-class provider decision rather than being forced into the generic custom provider path.

## Implementation Impact

- **apps/api:** Not applicable; `magi-code` is a local Rust CLI project, not an API app.
- **apps/web:** Not applicable; no web UI is involved.
- **packages/shared:** Not applicable as named; equivalent shared runtime contracts in the Rust crate should model custom provider auth as optional or as an explicit auth-mode enum.
- **packages/utils:** Not applicable as named; equivalent helpers should centralize provider ID validation, base URL validation/normalization, optional environment-variable-name validation, and secret-safe diagnostics.
- **Migration/ops:** Preserve existing custom provider records with non-empty env var names. Treat blank or omitted env var fields only through documented compatibility rules; do not migrate or write any API-key values.

Expected source-level impact:

- `src/config/mod.rs`: update custom provider definition/auth representation so API-key environment variable name is optional or encoded as an explicit auth mode; preserve existing non-empty env-var records; validate blank as no-auth and non-blank values with safe env-var naming rules.
- `src/providers/`: ensure custom OpenAI-compatible request construction omits authorization headers for no-auth providers and reads only the configured variable for env-var-backed providers.
- `src/login.rs`: make custom provider setup multi-step and allow the API-key environment variable step to be skipped/blank with clear no-auth confirmation or messaging.
- `src/model_catalog.rs`: treat no-auth providers as auth-ready for catalog loading while preserving per-provider failures and sanitized cache behavior.
- `src/cli/` and interactive command handling: surface auth-mode-specific provider status and errors without leaking secrets or implying `OPENAI_API_KEY` fallback.
- Documentation: explain optional API-key environment variable behavior, when to leave it blank, when to set it, and how missing-env diagnostics differ from no-auth provider errors.

## Verification

- **Automated:** Config tests proving custom provider definitions accept blank/omitted API-key environment variables as no-auth, accept valid non-empty environment variable names, reject malformed non-empty names, and preserve existing non-empty env-var records.
- **Automated:** Auth resolution/provider construction tests proving no-auth custom providers do not read unrelated environment variables and do not attach authorization headers, while env-var-backed providers read only their configured variable and fail with redacted missing-env diagnostics when unset.
- **Automated:** Login/setup tests proving the custom provider flow is multi-step, allows skipping the API-key environment variable field, stores no secrets, and displays accurate follow-up instructions for both auth modes.
- **Automated:** Model catalog tests proving no-auth custom providers participate in discovery/selection without missing-env readiness failures and that failures remain isolated per provider.
- **Manual:** In an isolated `MC_HOME`, configure one no-auth local/custom provider with a blank API-key environment variable and one env-var-backed provider with a safe test variable name; confirm both appear in provider status, `/model` handles each according to auth mode, and no API-key values are printed or persisted.

## Notes

Do not infer no-auth mode from a missing environment variable when an env var name is configured. That is an auth misconfiguration and should remain an actionable missing-env diagnostic.

Do not implicitly fall back from a no-auth custom provider to `OPENAI_API_KEY`, Codex OAuth credentials, provider-specific defaults, or any other credential source. Blank means no auth, not ambient auth.

If a provider initially works without auth but later requires credentials, users should update the provider configuration to set an explicit API-key environment variable name rather than relying on automatic detection.

## Status History

- 2026-05-19: Accepted
