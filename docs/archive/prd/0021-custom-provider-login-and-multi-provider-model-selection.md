# PRD-0021: Custom Provider Login and Multi-Provider Model Selection

- **Status:** Completed
- **Date:** 2026-05-19
- **Author:** Magi Metal
- **Related:** [PRD-0015](0015-openai-codex-dynamic-model-discovery-model-selection.md), [PRD-0016](0016-login-command-and-openai-codex-chatgpt-oauth.md), [PRD-0017](0017-logout-provider-auth-command.md), [ADR-0002](../adr/0002-use-mc-for-configuration-and-caches.md), [ADR-0006](../adr/0006-separate-openai-api-key-and-codex-oauth-transports.md), [ADR-0008](../adr/0008-settings-json-covers-non-secret-environment-configuration.md), [ADR-0011](../adr/0011-dynamic-provider-model-catalog-discovery.md), [ADR-0014](../adr/0014-configurable-custom-openai-compatible-providers.md)
- **Supersedes:** N/A

## Problem Statement

Magi-code currently behaves as if `openai-codex` is the only practical provider path. Existing wording around OpenAI API keys and provider support implies broader OpenAI-compatible use, but the product does not give users a complete way to register another provider, bind that provider to its own API-key environment variable, and then select models from all configured providers.

Users who run OpenAI-compatible endpoints, proxies, hosted inference gateways, local model servers, or organization-specific provider URLs need a first-class custom provider path. They should be able to configure a base URL and the environment variable name that supplies the provider's API key without storing secret values in Magi-code configuration. Once configured, that provider should participate in model discovery and `/model` selection alongside OpenAI Codex and any other configured providers.

## User Stories

- As a Magi-code user with an OpenAI-compatible provider, I want `/login` to offer a `Custom Provider` option so that I can configure a provider without editing internal config files manually.
- As a user configuring a custom provider, I want to enter the provider base URL and the environment variable name containing its API key so that Magi-code can authenticate without storing the key itself.
- As a user with multiple configured providers, I want `/model` to show models from every configured provider so that I can choose the best model for the current session.
- As a Mission Control TUI user, I want custom provider setup and model selection to use modal flows consistent with existing `/login` and `/model` behavior.
- As a classic interactive CLI user, I want command-line prompts and direct forms that let me configure and select provider models without needing the TUI.
- As a security-conscious user, I want diagnostics, config files, caches, transcripts, and tests to avoid exposing API-key values.
- As a maintainer, I want custom providers modeled generically enough that future built-in providers can share provider catalog and model-selection behavior without rewriting slash-command flows.

## Scope

### In Scope

- Add `Custom Provider` as a selectable provider option in `/login` for both classic interactive CLI and Mission Control TUI.
- During custom provider login, collect a user-facing provider name or slug, a base URL, and the environment variable name that Magi-code should read for that provider's API key.
- Validate custom provider inputs before saving: non-empty provider identity, syntactically valid HTTP(S) base URL, non-empty environment variable name using safe environment-variable naming rules, and no raw API-key value in the environment-variable-name field.
- Persist custom provider configuration as non-secret runtime configuration under the resolved `~/.mc` tree, respecting `MC_HOME` and existing settings/config conventions.
- Store only the environment variable name, never the API-key value, for custom provider authentication.
- Treat a successfully configured custom provider as available for model discovery and selection.
- Extend `/model` so no-argument model selection in Mission Control TUI can list models from all configured providers, grouped or labeled by provider.
- Extend direct model switching so users can select a model using an unambiguous provider-qualified form such as `/model <provider>/<model-name>` for custom providers and built-in providers.
- Preserve OpenAI Codex behavior, including OAuth credential handling, model discovery/cache behavior, and existing selected-model semantics.
- Define fallback behavior when one configured provider fails discovery: other providers remain selectable, and the failing provider shows an actionable error or stale-cache state without exposing secrets.
- Cache custom provider model catalogs only with non-secret model metadata, under the same resolved runtime tree conventions used by existing model discovery.
- Add focused automated tests for custom provider input validation, config persistence, secret redaction, provider-qualified parsing, multi-provider listing/merging, per-provider discovery failure behavior, and TUI model-picker state where practical.
- Update user-facing documentation for `/login`, custom provider setup, required environment variable behavior, `/model` multi-provider selection, and limitations.

### Out of Scope

- Storing API-key values directly in Magi-code config, sessions, caches, logs, transcripts, docs examples, or tests.
- Implementing OAuth, browser login, account linking, or token refresh for custom providers.
- Guaranteeing compatibility with every OpenAI-compatible server variant, non-OpenAI API protocol, or provider-specific model schema in v1.
- Adding a provider marketplace, plugin registry, remote provider directory, hosted backend service, or automatic provider installation.
- Adding model creation, provider account management, billing display, quota display, or key-management UI.
- Automatically selecting a different provider/model after custom provider login unless the user explicitly chooses one or existing settings semantics already require it.
- Removing or weakening OpenAI Codex OAuth support, `/logout` behavior for existing providers, or existing model cache protections.
- Live network verification in default CI; live custom-provider smoke tests require user-provided endpoint and environment variables.

## Acceptance Criteria

- [ ] `/login` lists `Custom Provider` alongside existing login-capable providers in both classic interactive CLI and Mission Control TUI, and the command is never submitted to the active model provider as prompt text.
- [ ] Selecting `Custom Provider` starts a guided setup flow that captures provider display name or slug, base URL, and API-key environment variable name.
- [ ] The setup flow rejects empty provider names, duplicate provider identifiers unless replacement is explicitly confirmed, invalid base URLs, empty environment variable names, environment variable names with unsafe characters, and values that look like pasted API keys rather than variable names.
- [ ] Custom provider configuration persists under the resolved `~/.mc` configuration tree, respects `MC_HOME`, preserves unrelated provider auth/config records, and uses existing atomic/private write conventions where applicable.
- [ ] Persisted custom provider configuration contains the base URL and API-key environment variable name but never the API-key value.
- [ ] At runtime, custom provider requests read the API key from the configured environment variable and produce an actionable missing-variable diagnostic when it is unset, without printing the key when it is set.
- [ ] After successful custom provider setup, the provider appears as configured/available in subsequent `/login` provider status views.
- [ ] After successful custom provider setup, `/model` can include that provider's discovered or cached models in the available model list.
- [ ] Mission Control TUI `/model` with no argument shows models from all configured providers, with each row or group clearly labeled by provider and current selection state.
- [ ] Classic interactive `/model` no-argument behavior returns usage or listing behavior consistent with existing non-TUI constraints while making the provider-qualified selection format discoverable.
- [ ] Direct switching with `/model <provider>/<model-name>` works for OpenAI Codex and configured custom providers when the model is available for that provider.
- [ ] `/model <provider>/<model-name>` rejects unknown providers, unconfigured providers, malformed provider/model values, and unavailable models as command diagnostics rather than provider prompts.
- [ ] Model discovery failure for one provider does not prevent displaying or selecting usable models from other configured providers.
- [ ] If a custom provider has a usable cached model list and live discovery fails, `/model` may show cached entries with clear stale/failure messaging and no secret exposure.
- [ ] If a custom provider has no usable model catalog, `/model` surfaces an actionable provider-specific error that names the missing setup step or failed discovery without exposing credentials.
- [ ] Model catalog caches for custom providers contain only non-secret model identifiers and metadata and cannot include API-key values, authorization headers, or raw credential-bearing responses.
- [ ] Selecting a custom provider model updates the effective model for subsequent provider calls and updates visible UI/status consistently with existing `/model` behavior.
- [ ] Custom provider login and model switching do not mutate session id, transcript contents, tool state, active working directory, OpenAI Codex OAuth credentials, or unrelated provider configuration.
- [ ] `/logout` behavior for custom providers is either explicitly supported or explicitly documented as not included in v1; in either case it must not delete unrelated provider records.
- [ ] User-facing documentation explains custom provider setup, expected base URL shape, environment variable naming, secret-handling rules, provider-qualified `/model` selection, multi-provider model listing, cache/failure behavior, and opt-in live smoke testing.
- [ ] Automated verification covers validation, persistence, redaction, provider-qualified parsing, multi-provider model listing, per-provider discovery failure isolation, and representative TUI state transitions.

## Technical Surface

- **Command registry and shell (`src/commands/mod.rs`, `src/shell/mod.rs`, `src/cli/interactive.rs`):** Extend `/login` provider dispatch for custom provider setup and ensure `/model` parsing remains command-routed, provider-qualified, and secret-safe.
- **Mission Control TUI (`src/tui/mod.rs`, `src/tui/state/mod.rs`, `src/tui/input/mod.rs`, `src/tui/input/keybindings.rs`, `src/tui/render/mod.rs`, related render modules):** Add or extend modal state for custom provider field entry, validation errors, confirmation/replacement behavior, provider status, and multi-provider model-picker grouping/navigation.
- **Auth/config (`src/config/`, resolved `~/.mc/settings.json` or adjacent provider config files):** Persist non-secret custom provider metadata, respect `MC_HOME`, preserve unrelated records, avoid secret storage, and reuse existing private/atomic write patterns where relevant.
- **Providers (`src/providers/`, especially provider registry/catalog, request, transport, and model discovery modules):** Add a custom provider adapter for OpenAI-compatible base URLs, API-key environment-variable lookup, request construction, model discovery, diagnostics, and selection integration without coupling to OpenAI Codex OAuth transport.
- **Model catalog/cache (`src/config/`, cache helpers, provider model discovery code):** Support multiple provider catalogs, per-provider failure/stale state, provider-labeled model identities, and non-secret cache persistence.
- **Docs (`README.md`, `docs/prd/README.md`):** Document the PRD now and update user-facing command/provider documentation when implemented.
- **Tests (`tests/`, module-local Rust tests under commands/config/tui/providers as appropriate):** Cover custom provider configuration, env-var lookup behavior, redaction, multi-provider discovery/listing, model switching, and error/fallback paths.
- **Related ADRs:** [ADR-0002](../adr/0002-use-mc-for-configuration-and-caches.md), [ADR-0006](../adr/0006-separate-openai-api-key-and-codex-oauth-transports.md), [ADR-0008](../adr/0008-settings-json-covers-non-secret-environment-configuration.md), [ADR-0011](../adr/0011-dynamic-provider-model-catalog-discovery.md). A new ADR may be warranted if implementation introduces a durable provider registry/config schema or changes provider transport architecture.

## UX Notes

- The custom provider login path should use plain labels: `Custom Provider`, `Provider name`, `Base URL`, and `API key environment variable`.
- The UI must ask for the environment variable name, not the API key. Example placeholder: `MY_PROVIDER_API_KEY`, not a secret-looking value.
- Base URL errors should be specific enough to fix, for example requiring `https://...` or documenting when local `http://localhost` is allowed.
- Provider names should be stable, short, and visible in `/model` entries because users will type them in provider-qualified model values.
- `/model` should avoid flattening identical model names from different providers into ambiguous rows. Provider label first; oxygen second.
- Partial provider failures should be visible but not catastrophic. A broken custom endpoint should not ground OpenAI Codex or another working provider.
- Successful setup should tell the user the next step: set/export the named environment variable if needed, then run `/model` to choose a model.

## Open Questions

- What exact provider identifier rules should v1 enforce: user-supplied slug, derived slug from display name, or both?
- Should custom provider base URLs allow plain `http://` only for localhost/private development endpoints, or any HTTP URL with warning?
- Which OpenAI-compatible model-list endpoint and response fields are required for v1, and what fallback exists for providers without a model-list endpoint?
- Should direct model selection persist to durable settings by default, or remain session-scoped unless current settings semantics already persist it?
- Should `/logout` remove custom provider configuration in v1, or should removal wait for a dedicated provider-management command?
- How should model cache freshness be configured per provider, and should users have a manual refresh command?

## Revision History

- 2026-05-19: Draft created for custom provider login and multi-provider `/model` selection behavior.
- 2026-05-19: Marked Active after implementation plan review passed; implementation is planned to proceed.
- 2026-05-19: Marked Completed after implementation and final review PASS; delivered custom provider registry/login, shell and TUI custom provider setup, environment-variable-backed auth, multi-provider model aggregation/switching, stale-cache readiness guard, TUI duplicate confirmation, documentation, and tests.
