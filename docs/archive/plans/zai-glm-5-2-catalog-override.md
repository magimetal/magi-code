# Implementation Plan: Z.ai `glm-5.2` Custom Provider Catalog Override

## Status update — 2026-06-14

Implemented. Custom providers now support non-secret provider-local `extra_models`, catalog merge/dedupe, cache fingerprint invalidation, docs, and local `zai` settings override for `glm-5.2`.

## Objective

Add a provider-scoped catalog override so `zai/glm-5.2` validates through `/model` even when Z.ai `/models` omits `glm-5.2`, while keeping live catalog parsing correct and credential-free tests hermetic.

## Observed code path

- `src/commands/runtime.rs::switch_model_selection` routes `/model <provider>/<model>` into `src/model_catalog.rs::switch_model`.
- `src/model_catalog.rs::switch_model` loads provider catalog, then rejects when no entry matches `entry.provider == provider && entry.model == model` with `model '<id>' is not available in the discovered provider catalog`.
- Custom providers load through `src/model_catalog.rs::load_custom_provider_catalog_with_models_dev` and `OpenAiCompatibleProvider::custom(...).discover_model_catalog()`.
- OpenAI-compatible `/models` parsing lives in `src/providers/openai/catalog.rs::parse_openai_compatible_model_catalog_response` and correctly extracts `data[].id` only.
- Custom provider settings shape lives in `src/config/custom_provider_config.rs::CustomProviderConfig`; settings schema derives from `src/config/settings.rs::Settings`.
- AGENTS_CUSTOM says Z.ai works with provider id `zai`, base URL `https://api.z.ai/api/coding/paas/v4`, model `glm-5.2`, env var `ZAI_API_KEY`; direct chat/tool-loop works, `/models` omits `glm-5.2`.

## Design

Add `extra_models: Vec<String>` to each `custom_providers.<id>` entry. These strings are provider-local model ids, not `provider/model` ids.

Example settings shape:

```json
{
  "custom_providers": {
    "zai": {
      "label": "Z.ai",
      "base_url": "https://api.z.ai/api/coding/paas/v4",
      "api_key_env_var": "ZAI_API_KEY",
      "extra_models": ["glm-5.2"]
    }
  }
}
```

Injection point: after live `/models` entries are parsed and optional `models.dev` metadata is merged, append missing `ModelCatalogEntry::new(provider, model)` entries for `custom.extra_models`, then write cache. Also apply same merge before returning a fresh cache if cache fingerprint matches current overrides.

Cache identity: extend `CatalogCacheFingerprint` with normalized `extra_models`. This prevents stale custom-provider caches from hiding newly added overrides or retaining removed overrides.

## Documentation decision

- PRD: skipped. Narrow bug/workaround for upstream catalog omission; no new product workflow beyond a small existing custom-provider config field.
- RFC: skipped under task-local `DOCUMENTATION: none`, treated as explicit approval to skip governance docs for this immediate override. Without that constraint, a config-schema RFC would be reasonable because `custom_providers.<id>.extra_models` is a new settings contract.
- ADR: skipped. Fits existing custom-provider config/catalog architecture; no new subsystem, dependency, persistence format class, or runtime architecture change.
- User docs: update required because `extra_models` is user-visible settings config.

## Task 1 — Add provider-scoped setting

- **What:** Add `extra_models: Vec<String>` to `CustomProviderConfig` with `#[serde(default, skip_serializing_if = "Vec::is_empty")]`; trim entries during deserialize; default to empty in `make_custom_provider_config` and every test fixture constructing `CustomProviderConfig`.
- **Where:** `src/config/custom_provider_config.rs`; fixture literals in `src/model_catalog.rs`, `src/config/mod.rs`, `src/providers/request.rs`, `src/agent/runner.rs`, `src/subagents/tests.rs`, and `src/tui/mod.rs`.
- **Why:** Gives users a clean, provider-scoped override without hardcoding `glm-5.2` or touching built-in providers.
- **Acceptance criteria:** Existing settings without `extra_models` deserialize unchanged; serializing default configs omits `extra_models`; settings containing `"extra_models":[" glm-5.2 "]` deserialize to `"glm-5.2"`.
- **Guardrails:** Do not store API keys or credentials; do not make override global; do not accept qualified `zai/glm-5.2` as required shape.
- **Verification:** `cargo test custom_provider_optional_auth_serde_compatibility`; add focused config serde assertions in existing custom provider settings test area.

## Task 2 — Validate override entries

- **What:** Add `normalized_extra_models(extra_models: &[String]) -> anyhow::Result<Vec<String>>` in config code and use it from both settings validation and model-catalog loading. Exact rules: trim each entry; reject blank after trim; reject more than 64 entries; reject model ids longer than 200 bytes; reject any ASCII control or whitespace char; reject `looks_like_secret_value(model)`; dedupe while preserving first occurrence. Error message must name `custom provider '<id>'` and `extra_models` but must not echo invalid values.
- **Where:** `src/config/custom_provider_config.rs::validate_custom_provider_settings`; helper near `validate_models_dev_provider_namespace`.
- **Why:** Prevents accidental credential leakage into settings schema, cache, errors, or docs.
- **Acceptance criteria:** `glm-5.2` passes; blank/whitespace-only entries reject settings/catalog load; `sk-secret-looking` fails without being echoed; duplicate entries are deduped at catalog merge and cache fingerprint construction.
- **Guardrails:** Do not overconstrain model ids to provider-id rules; real model ids may contain dots, slashes, colons, underscores, or mixed punctuation.
- **Verification:** Add `custom_provider_settings_reject_secret_like_extra_models`, `custom_provider_extra_models_trim_and_serialize`, and `custom_provider_invalid_extra_models_do_not_reach_catalog_cache` tests in `src/config/mod.rs` / `src/model_catalog.rs`.

## Task 3 — Merge overrides into custom provider catalogs

- **What:** Add a small merge helper in `src/model_catalog.rs`, e.g. `fn merge_custom_provider_extra_models(entries: Vec<ModelCatalogEntry>, provider: &str, custom: &CustomProviderConfig) -> Result<Vec<ModelCatalogEntry>, String>`. It calls the config normalization helper, then appends `ModelCatalogEntry::new(provider, model)` for override models not already present.
- **Where:** `src/model_catalog.rs::load_custom_provider_catalog_with_models_dev` after enrichment and before cache write; cache return path if needed through cached entries/fingerprint.
- **Why:** Makes `/model zai/glm-5.2` validate because `switch_model` already checks returned catalog entries.
- **Acceptance criteria:** Live `/models` with `glm-5.1` plus `extra_models=["glm-5.2"]` returns both `zai/glm-5.1` and `zai/glm-5.2`; if live `/models` later includes `glm-5.2`, result has one entry; override entry has provider `zai`, model `glm-5.2`, id `zai/glm-5.2`; invalid `extra_models` returns a redacted catalog error and does not write cache.
- **Guardrails:** Do not modify `parse_openai_compatible_model_catalog_response`; upstream parser stays faithful to `/models`. Do not add hardcoded Z.ai-specific branch. Do not override metadata for live entries.
- **Verification:** Add `custom_provider_catalog_includes_extra_models_and_dedupes_live_models` in `src/model_catalog.rs` using local test server.

## Task 4 — Include overrides in custom catalog cache fingerprint

- **What:** Extend `CatalogCacheFingerprint` with normalized `extra_models: Vec<String>` and update `custom_provider_catalog_cache_fingerprint` to include current override list plus existing `models_dev_provider` namespace.
- **Where:** `src/model_catalog.rs::CatalogCacheFingerprint`, `custom_provider_catalog_cache_fingerprint`, cache tests around custom provider invalidation.
- **Why:** Ensures adding/removing `glm-5.2` changes cache identity, so `/model` sees current config instead of stale cached discovered-only catalog.
- **Acceptance criteria:** Cache written with no overrides is not reused after adding `extra_models=["glm-5.2"]`; cache written with `glm-5.2` is not reused after removing it; unchanged override list still reuses fresh cache.
- **Guardrails:** Do not put base URL, API key env var, or secrets into cache fingerprint. Do not invalidate built-in provider caches for custom-provider-only override changes.
- **Verification:** Add `custom_provider_cache_invalidates_when_extra_models_change` in `src/model_catalog.rs`; run `cargo test model_catalog`.

## Task 5 — Prove `/model zai/glm-5.2` selection succeeds

- **What:** Add a model selection regression test using a custom provider whose live `/models` server returns only `glm-5.1`, while config has `extra_models=["glm-5.2"]`; call `switch_model(..., "zai/glm-5.2")`.
- **Where:** `src/model_catalog.rs` tests near `custom_model_switch_uses_target_fresh_cache_without_live_discovery`.
- **Why:** Verifies actual failing slash-command validation path, not just catalog merge helper.
- **Acceptance criteria:** `switch_model` returns model `glm-5.2`, persists `selected_model.provider = "zai"` and `selected_model.model = "glm-5.2"`, and does not require live secrets by using no-auth/local test server. Negative control without `extra_models` still rejects `zai/glm-5.2`.
- **Guardrails:** Do not read or mutate `/Users/magimetal/.mc/settings.json` in tests. Do not use `ZAI_API_KEY` or live network in default suite.
- **Verification:** `cargo test switch_model_accepts_custom_provider_extra_model` and `cargo test model_catalog`.

## Task 6 — Update user docs and local knowledge

- **What:** Document `custom_providers.<id>.extra_models` with Z.ai example using `ZAI_API_KEY` env var name only, no key value. Add a short note to `AGENTS_CUSTOM.MD` after implementation that custom provider catalog overrides are provider-scoped via `extra_models`.
- **Where:** `README.md`; `docs/features/configuration.md`; `docs/features/provider-authentication.md`; `AGENTS_CUSTOM.MD`.
- **Why:** Users need exact setting to unblock `zai/glm-5.2`; future agents need quick lookup.
- **Acceptance criteria:** README and feature docs show `extra_models: ["glm-5.2"]` equivalent JSON; no credential values; docs state overrides augment `/models`, not replace parser behavior.
- **Guardrails:** Do not document live API keys, bearer tokens, account IDs, or raw `/models` payloads. Do not claim Z.ai officially lists `glm-5.2`.
- **Verification:** Manual read of README/feature docs/AGENTS_CUSTOM snippets; `rg "glm-5.2|ZAI_API_KEY|sk-" README.md docs/features/configuration.md docs/features/provider-authentication.md AGENTS_CUSTOM.MD src tests` to confirm no secrets.

## Task 7 — Dead-code/import cleanup

- **What:** Remove unused imports/helpers introduced during implementation; update all `CustomProviderConfig` literals for new field; avoid `#[allow(dead_code)]`.
- **Where:** `src/config/custom_provider_config.rs`, `src/config/mod.rs`, `src/model_catalog.rs`, `src/providers/request.rs`, `src/agent/runner.rs`, `src/subagents/tests.rs`, `src/tui/mod.rs`, any compile failures from new field.
- **Why:** Keeps Rust warnings/clippy clean and avoids test fixture rot.
- **Acceptance criteria:** No unused imports, no dead helper, all struct literals compile, no public exports added.
- **Guardrails:** Do not refactor unrelated catalog/provider code.
- **Verification:** `cargo check`; `cargo fmt --check`.

## Verification sequence

1. `cargo test custom_provider`
2. `cargo test model_catalog`
3. `cargo fmt --check`
4. `cargo check`
5. Optional broader gate if time/noise allows: `cargo clippy --all-targets --all-features -- -D warnings`
6. Manual local config smoke after code lands:
   - Update `/Users/magimetal/.mc/settings.json` `custom_providers.zai.extra_models` to include `"glm-5.2"`.
   - Ensure `ZAI_API_KEY` is set in shell, not stored in settings.
   - Run interactive slash command `/model zai/glm-5.2`.
   - Expected: command succeeds, selected model becomes `zai/glm-5.2`, no `model not available in discovered provider catalog` diagnostic.
   - Send one prompt/tool-loop smoke with explicit or selected provider/model; expected: request still uses existing OpenAI-compatible chat-completions path.

## Risks / Unknowns

- **Observed:** Z.ai `/models` omits `glm-5.2`; direct chat/tool-loop works with explicit `--provider zai --model glm-5.2`.
- **Inferred:** Config-driven `extra_models` is safest because other custom providers may have same upstream catalog omission issue.
- **Unknown:** Z.ai may later add `glm-5.2` to `/models`; dedupe helper prevents duplicate entries.
- **Risk:** Cache reuse could mask override changes unless fingerprint includes normalized `extra_models`; Task 4 mitigates.
- **Risk:** Overstrict validation could reject valid provider model ids; Task 2 explicitly avoids provider-id regex for model strings.
