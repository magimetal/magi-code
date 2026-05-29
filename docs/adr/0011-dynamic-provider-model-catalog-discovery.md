# ADR-0011: Dynamic Provider Model Catalog Discovery

- **Status:** Accepted
- **Date:** 2026-05-18
- **Decision Maker:** Magi Metal
- **Related:** [ADR-0002](0002-use-mc-for-configuration-and-caches.md); [ADR-0006](0006-separate-openai-api-key-and-codex-oauth-transports.md); [ADR-0007](0007-opt-in-ratatui-mission-control-tui.md); [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [`src/providers/`](../../src/providers/); [`src/config/mod.rs`](../../src/config/mod.rs); [`src/tui/`](../../src/tui/)
- **Supersedes:** None

## Context

`magi-code` currently selects providers and models through CLI flags, environment variables, and `~/.mc/settings.json`, with a runtime default of provider `openai-codex` and model `gpt-5.5`. Provider transport/auth/SSE behavior lives under `src/providers/`, runtime paths and settings live under `src/config/`, local cache/state lives under `~/.mc`, and the Mission Control TUI is an opt-in display boundary under `src/tui/`.

The requested change is to fetch OpenAI Codex model list/info from provider APIs instead of relying on hardcoded model IDs, cache the available models for the user, optionally enrich model metadata from `models.dev`, and expose `/model` selection in CLI/TUI flows. This crosses the ADR threshold because it changes provider contracts, adds a user cache shape/lifetime, introduces an optional external metadata source, and must preserve the separation between provider capability discovery and UI presentation.

OpenAI Codex is the first target. The architecture must still preserve provider selection behavior for `openai-codex` versus `openai` and any future providers.

## Decision Drivers

- Prefer account-available model IDs from the authenticated provider over static hardcoded lists.
- Preserve existing provider identity semantics from ADR-0006: `openai-codex` and `openai` remain separate provider/auth/transport families.
- Keep model catalog fetching in provider/config-capability services, not in the TUI renderer or slash-command presentation layer.
- Cache catalog data under the user `MC_HOME` root without persisting secrets, authorization headers, OAuth tokens, API keys, or account ids.
- Allow optional metadata enrichment, such as context window and cost, without making third-party metadata authoritative for access control.
- Keep offline behavior usable through stale cache fallback and current configured/default model behavior.
- Use stable model identifiers in the form `provider/model-name` when caching or presenting cross-provider choices.

## Options Considered

### Option A: Provider-owned live catalog discovery with user cache and optional metadata enrichment

- Pros: Uses authenticated provider APIs as the authority for account-available model IDs; supports offline/stale fallback; isolates transport/auth details in provider modules; keeps TUI/classic UI as consumers of a neutral catalog; lets `models.dev` enrich display metadata without deciding availability.
- Cons: Adds cache invalidation, provider capability types, network failure modes, and merge logic between authoritative provider data and optional metadata.

### Option B: Continue hardcoded model lists with manual updates

- Pros: Smallest implementation; no new network calls or cache schema.
- Cons: Becomes stale as models change; cannot reflect per-account availability; forces releases for catalog changes; gives `/model` an inaccurate source of truth.

### Option C: Use `models.dev` as the primary catalog source

- Pros: Rich model metadata may be available without provider-specific probing; useful display data such as context and pricing can be centralized.
- Cons: Third-party metadata cannot prove account access; may lag provider APIs; introduces availability and trust coupling outside the selected provider.

### Option D: Let each UI fetch and format models directly

- Pros: Fast to wire for one interface.
- Cons: Violates the TUI display boundary from ADR-0007; duplicates CLI/TUI behavior; risks leaking auth or transport errors into presentation code; makes provider capability testing harder.

## Decision

Chosen: **Provider-owned live catalog discovery with user cache and optional metadata enrichment**.

Rationale: Account-available model IDs must come first from the selected provider's authenticated model-serving API. For the initial scope, `openai-codex` will expose a provider capability for fetching the Codex account's available model IDs from the Codex model-serving surface using the existing Codex OAuth/auth boundary. `openai` and future providers may implement the same capability with their own auth and endpoint semantics; they must not be collapsed into a shared OpenAI base-URL assumption.

Catalog entries are stored and presented with stable IDs of the form `provider/model-name`, for example `openai-codex/gpt-5.5`. The unqualified model name remains the value passed to the selected provider transport, preserving current provider selection behavior and compatibility with existing `--provider` plus `--model` configuration. When a user selects a model through `/model`, the UI/command layer may update the active provider/model pair or persist the same non-secret selection according to the existing settings precedence rules; it must not write credentials or account identifiers.

A user-level model catalog cache will live under `~/.mc/cache` via `McPaths.cache`, in a dedicated namespace such as `~/.mc/cache/model-catalog/`. Cache records should include provider, provider/model ID, model name, fetched timestamp, source freshness/expiry metadata, and optional display metadata. Cache records must not include authorization headers, access tokens, refresh tokens, API keys, full JWT payloads, account ids, or raw provider responses that might contain secret-bearing fields.

Invalidation strategy:

- Use a short default freshness window for provider availability data, such as 24 hours, because account entitlements and model rollouts can change outside local control.
- Refresh on explicit `/model` catalog refresh or equivalent command action.
- Refresh when the selected provider changes, when no cache exists for the provider, or when cache parsing/version validation fails.
- Treat model metadata from `models.dev` as separately cacheable and independently expirable; metadata staleness must not remove a provider-available model.
- On provider auth failure, avoid replacing a usable cache with an error result.

Offline/cache fallback behavior:

- If live provider discovery fails due to network, timeout, rate limit, or offline conditions, use the last valid cached catalog for that provider when present and mark it stale in the UI/diagnostic surface.
- If no cache exists, fall back to the current configured model/default model path and present a diagnostic that live catalog discovery is unavailable.
- If the selected configured model is absent from a fresh live catalog, warn or require confirmation before using it, but do not silently rewrite settings.

`models.dev` enrichment is optional. It may provide display metadata such as context window, output limits, modality, and cost estimates, but it is not authoritative for account availability and must not block provider-discovered models when unavailable. Enrichment failures should degrade to IDs/names only.

The `/model` CLI/TUI boundary should consume a provider-neutral model catalog service result. Classic shell and TUI may render different presentations, but neither should own provider fetch logic, auth construction, cache parsing, or third-party metadata merging. TUI state remains display-only; persisted state belongs to config/cache code.

## Consequences

- **Positive:** Model choices reflect what the authenticated Codex account can actually access, reducing broken selections from stale hardcoded IDs.
- **Positive:** The same catalog service can support classic slash commands, Mission Control TUI presentation, and future providers without duplicating transport logic.
- **Positive:** Offline or degraded network conditions remain usable through stale cache and existing configured model fallback.
- **Positive:** Optional metadata improves selection UX without making `models.dev` a security or availability authority.
- **Negative:** Startup or `/model` flows may need network access, freshness checks, and user-visible stale/error states.
- **Negative:** The cache schema becomes durable user state and needs versioning/migration discipline.
- **Negative:** Tests must cover provider discovery, cache invalidation, offline fallback, and secret redaction across more paths.
- **Follow-on constraints:** Provider catalog APIs must return sanitized capability data; raw provider responses and auth materials must not be logged, persisted, or exposed to UI state.
- **Follow-on constraints:** Future providers must implement catalog discovery behind the same capability boundary and use `provider/model-name` IDs for cross-provider presentation.

## Implementation Impact

- **apps/api:** Not applicable; `magi-code` is a local CLI project, not an API app.
- **apps/web:** Not applicable; no web UI is involved.
- **packages/shared:** Not applicable as named; equivalent shared runtime contracts should introduce typed model catalog records and provider capability result types.
- **packages/utils:** Not applicable as named; equivalent helpers should centralize cache path validation, freshness checks, timestamp handling, and secret-safe diagnostics.
- **Migration/ops:** Add a versioned, non-secret model catalog cache under `~/.mc/cache`, likely `~/.mc/cache/model-catalog/`. Existing settings and auth files require no migration. `~/.mc/settings.json` may continue storing only the selected provider/model as non-secret settings.

Expected source-level impact:

- `src/providers/`: add provider capability methods or service types for model catalog discovery. `openai-codex` should fetch account-available model IDs from the Codex model-serving API using Codex OAuth semantics from ADR-0006. Provider modules should return sanitized catalog records, not raw HTTP responses.
- `src/config/mod.rs`: keep provider/model selection precedence intact and continue treating model as non-secret. Add path helpers if needed for the model catalog cache under `McPaths.cache`.
- `src/persistence.rs` / cache helpers: write catalog cache atomically and validate paths under the cache root. Do not use credential-file permissions as a substitute for redaction; the cache itself must be non-secret.
- `src/context/`: context budget defaults may use enriched metadata later, but provider availability must not depend on context cache behavior.
- `src/commands` / `src/shell/mod.rs`: add `/model` command behavior through the catalog service. Command handling may update active model selection and optionally persisted settings only through existing config rules.
- `src/tui/`: render model selection, stale status, and metadata through display-only state. Do not place provider fetching, auth, or cache writes inside TUI rendering/reducer code.
- `README.md`: document `/model`, `provider/model-name` display IDs, cache location, offline fallback, refresh behavior, and the no-secret cache rule.

## Verification

- **Automated:** Provider tests proving `openai-codex` catalog discovery uses Codex auth/endpoint semantics and never sends Codex OAuth credentials to the standard OpenAI API-key endpoint.
- **Automated:** Cache tests proving model catalog records are written under `~/.mc/cache/model-catalog/`, are versioned, respect freshness/expiry, reject path escapes, survive corrupted-cache fallback, and never serialize tokens, authorization headers, account ids, or raw secret-bearing provider responses.
- **Automated:** Catalog service tests proving live provider data is authoritative for availability; `models.dev` metadata enriches matching models when available; enrichment failure leaves provider models selectable.
- **Automated:** CLI/shell and TUI reducer tests proving `/model` consumes provider-neutral catalog records, preserves `--provider`/`--model` precedence, uses `provider/model-name` presentation IDs, and does not persist TUI-only display state.
- **Manual:** In an isolated `MC_HOME`, run the model selection flow online with Codex credentials, verify the available list appears, select a model, restart, and confirm selected provider/model behavior follows documented precedence.
- **Manual:** Disable network after a successful fetch and confirm `/model` shows stale cached models with a clear diagnostic, without printing or logging secrets.

## Notes

The provider model-serving API is the availability authority; `models.dev` is only an enrichment source. If `models.dev` metadata disagrees with the provider catalog, keep the provider-discovered model selectable and show conservative/unknown metadata.

Do not include real model-serving responses in fixtures unless they are scrubbed and proven non-secret. Prefer synthetic fixtures shaped like sanitized catalog records.

If implementation discovers that the Codex model-serving endpoint requires account identifiers in request headers or paths, those identifiers remain credential-adjacent and must not be written to the model catalog cache or logs.

## Status History

- 2026-05-18: Accepted
