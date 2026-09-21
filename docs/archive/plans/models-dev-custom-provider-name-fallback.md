# Plan: Use Custom Provider Id as models.dev Fallback Namespace

## Objective
Change custom-provider catalog enrichment so every configured custom provider without `models_dev_provider` falls back to its custom provider id as the `models.dev` namespace. Explicit `models_dev_provider` remains highest priority. Remove the current special-case behavior where only normalized `https://api.openai.com/v1` falls back to `openai`.

## Scope
- Repo: `/Users/magimetal/Dev/magi-code`
- Rust behavior: `src/model_catalog.rs` enrichment and catalog-cache fingerprinting.
- Docs behavior: `README.md`, `docs/features/configuration.md`, `docs/features/provider-authentication.md`.
- Prior context: `docs/plans/models-dev-custom-provider-alignment.md` implemented narrower official-OpenAI-base fallback; this plan supersedes only that fallback rule.

## Observed Evidence
- `src/model_catalog.rs::effective_custom_provider_models_dev_namespace(custom)` currently returns explicit `custom.models_dev_provider`, otherwise normalizes `custom.base_url` and returns `openai` only for exact `https://api.openai.com/v1`.
- `src/model_catalog.rs::enrich_custom_provider_catalog()` and `enrich_custom_provider_catalog_with_models_dev_value()` only receive `CustomProviderConfig`, so they cannot use the custom provider id today.
- `src/model_catalog.rs::custom_provider_catalog_cache_fingerprint(custom)` fingerprints the current effective namespace; it also lacks provider id input.
- Current tests encode old official-OpenAI-base fallback, old non-OpenAI `None` no-enrichment behavior, and an invalid-base-url/no-namespace case named `custom_provider_invalid_base_url_without_models_dev_provider_leaves_catalog_unchanged`.
- Docs still say omitted `models_dev_provider` only falls back to namespace `openai` for exact official OpenAI base URL, and other providers remain conservative.

## Target Behavior
1. For custom provider id `<provider-id>` with `models_dev_provider: Some("namespace")`, use `namespace`.
2. For custom provider id `<provider-id>` with `models_dev_provider: None`, use `<provider-id>` as the exact `models.dev` namespace.
3. Provider id means the `custom_providers` map key / selected provider id, not display label and not base URL host.
4. Enrichment still requires exact `models.dev[namespace].models[entry.model]` match.
5. Provider identity in catalog entries stays the custom provider id; enrichment must not rewrite provider/model ids.
6. Invalid custom-provider base URLs are still rejected at load/config validation boundaries, not inside namespace fallback logic.
7. No credentials, API keys, OAuth tokens, account ids, bearer headers, or auth file contents are read for docs/tests beyond existing credential readiness paths.

## Assumptions
- Custom provider ids already pass lowercase slug validation compatible with `models.dev` namespace validation shape.
- A custom provider configured as id `openai` naturally falls back to namespace `openai` without needing base URL logic.
- A provider using official OpenAI base URL but id `custom-openai` should fall back to `custom-openai` unless it explicitly sets `models_dev_provider: "openai"`.
- Existing cache fingerprint field can continue representing effective namespace; changed namespace values invalidate affected caches without broad cache deletion.

## Task 1 — Update resolver shape and call sites

### What
Change custom-provider namespace resolution in `src/model_catalog.rs` to accept provider id plus config, then use provider id fallback when `models_dev_provider` is absent.

Resolution order:
1. Explicit `custom.models_dev_provider.as_deref()`.
2. Fallback `provider` argument.

### References
- `src/model_catalog.rs`
  - `effective_custom_provider_models_dev_namespace()`
  - `enrich_custom_provider_catalog()`
  - `enrich_custom_provider_catalog_with_models_dev_value()`
  - `custom_provider_catalog_cache_fingerprint()`
  - `read_custom_provider_catalog_cache()`
  - `write_custom_provider_catalog_cache()`
  - `load_aggregated_catalog()` live custom-provider path
  - `load_custom_provider_catalog()` live custom-provider path
- `src/config/custom_provider_config.rs::validate_custom_provider_id()`

### Acceptance Criteria
- Helper signature includes provider id, e.g. `fn effective_custom_provider_models_dev_namespace<'a>(provider: &'a str, custom: &'a CustomProviderConfig) -> &'a str` or equivalent.
- `enrich_custom_provider_catalog(provider, entries, custom)` and `enrich_custom_provider_catalog_with_models_dev_value(provider, entries, custom, value)` accept the provider id explicitly; all production call sites pass the configured/selected provider id argument already available in `load_aggregated_catalog()` and `load_custom_provider_catalog()`.
- `custom_provider_catalog_cache_fingerprint(provider, custom)` accepts provider id explicitly; `read_custom_provider_catalog_cache()` and `write_custom_provider_catalog_cache()` pass their existing `provider` parameter through.
- Direct unit-test helper calls are updated to pass the intended provider id explicitly, rather than relying on `CustomProviderConfig` or `entry.provider` inference.
- Explicit `models_dev_provider` wins over provider id fallback in every enrichment and cache-fingerprint path.
- Missing `models_dev_provider` always uses provider id as namespace, independent of `base_url`.
- Invalid base URL behavior remains handled by existing load validation; namespace resolver does not parse URLs.
- `OFFICIAL_OPENAI_API_BASE_URL` is removed if unused.

### Guardrails
- Do not infer from display label, model prefix, host, normalized URL, or partial URL.
- Do not derive namespace from `entry.provider`; use configured provider id so cache fingerprint and enrichment share one source of truth.
- Do not mutate settings or add `/login custom-provider` prompts.
- Do not add public exports for private helper unless external import need exists.
- Do not add async/runtime changes.

### Verification
```bash
cargo test model_catalog::tests::custom_provider_missing_models_dev_provider_falls_back_to_provider_id
cargo test model_catalog::tests::custom_provider_explicit_models_dev_provider_overrides_provider_id_fallback
cargo test model_catalog::tests::custom_provider_openai_base_does_not_override_provider_id_fallback
```

## Task 2 — Revise enrichment tests for provider-id fallback

### What
Replace tests that encode old URL-only fallback with tests for provider-id fallback, explicit override, stale invalid-base-url expectations, and unchanged unknown namespace behavior.

### References
- `src/model_catalog.rs` tests:
  - `custom_provider_models_dev_provider_none_leaves_non_openai_catalog_unchanged`
  - `custom_provider_invalid_base_url_without_models_dev_provider_leaves_catalog_unchanged`
  - `custom_provider_openai_official_base_defaults_to_models_dev_openai_when_missing`
  - `custom_provider_openai_official_base_trailing_slash_defaults_to_models_dev_openai`
  - `custom_provider_explicit_models_dev_provider_overrides_openai_official_base_fallback`
  - `custom_provider_catalog_skips_unknown_models_dev_namespace`
  - `models_dev_output_limit_does_not_become_context_window`

### Acceptance Criteria
- Replace `custom_provider_models_dev_provider_none_leaves_non_openai_catalog_unchanged` with `custom_provider_missing_models_dev_provider_falls_back_to_provider_id`: provider id `hosted-provider` enriches from fixture namespace `hosted-provider` even when base URL is `https://provider.example/v1`.
- Rewrite or remove stale invalid-base-url test `custom_provider_invalid_base_url_without_models_dev_provider_leaves_catalog_unchanged`: if kept, rename to show resolver ignores base URL and falls back to provider id, with fixture namespace `invalid-provider`; if removed, keep invalid base URL load-validation coverage elsewhere intact.
- Replace official-base missing-namespace tests with provider-id semantics: provider id `custom-openai` plus base URL `https://api.openai.com/v1` and no explicit namespace uses namespace `custom-openai`, not `openai`.
- Add/keep test: provider id `openai` with missing namespace enriches from `openai` due to id fallback, not due to base URL.
- Add/keep test: explicit namespace `openrouter` overrides provider id `hosted-provider` and any base URL.
- Unknown namespace/model still leaves entries unchanged.
- Output-token metadata still populates only `max_output_tokens`, never context budget fields.

### Guardrails
- Use JSON fixtures only; no network tests.
- Keep provider entry identity unchanged: `entry.provider == <provider-id>` and `entry.id == "<provider-id>/<model>"`.
- Do not weaken exact model id matching, case sensitivity, or slash-id behavior.
- Do not print secret-like values in test fixtures.

### Verification
```bash
cargo test model_catalog::tests::custom_provider_missing_models_dev_provider_falls_back_to_provider_id
cargo test model_catalog::tests::custom_provider_openai_base_does_not_override_provider_id_fallback
cargo test model_catalog::tests::custom_provider_id_openai_falls_back_to_openai_namespace
cargo test model_catalog::tests::custom_provider_explicit_models_dev_provider_overrides_provider_id_fallback
cargo test model_catalog::tests::custom_provider_catalog_skips_unknown_models_dev_namespace
cargo test model_catalog::tests::models_dev_output_limit_does_not_become_context_window
cargo test providers::openai::tests::parse_openai_compatible_model_catalog_response_preserves_provider_native_slash_ids
```

## Task 3 — Update cache fingerprint semantics

### What
Fingerprint custom-provider catalog caches with the effective namespace from explicit `models_dev_provider` or provider id fallback.

### References
- `src/model_catalog.rs`
  - `CatalogCacheFingerprint`
  - `CACHE_SCHEMA_VERSION` comment
  - `custom_provider_catalog_cache_fingerprint()`
  - `read_custom_provider_catalog_cache()`
  - `write_custom_provider_catalog_cache()`
  - `read_catalog_cache_for_configured_provider()`
- Tests using custom provider cache helpers:
  - `custom_provider_cache_invalidates_when_models_dev_provider_added`
  - `custom_provider_openai_official_base_rejects_legacy_none_models_dev_cache`
  - `custom_provider_cache_invalidates_when_models_dev_provider_removed_or_changed`
  - `custom_model_switch_uses_target_fresh_cache_without_live_discovery`
  - `custom_metadata_supported_model_exposes_thinking_levels`

### Acceptance Criteria
- `custom_provider_catalog_cache_fingerprint(provider, custom)` stores `Some(explicit_namespace)` when explicit, otherwise `Some(provider_id)`.
- Legacy custom caches with `models_dev_provider: None` are rejected for provider-id fallback configs.
- Rename/rewrite `custom_provider_openai_official_base_rejects_legacy_none_models_dev_cache` to provider-id fallback terminology, e.g. `custom_provider_cache_rejects_legacy_none_fingerprint_for_provider_id_fallback`.
- Add test: cache written for provider id `custom-openai`, official OpenAI base, and old effective namespace `openai` is rejected unless explicit `models_dev_provider: "openai"` is present.
- Existing tests that seed custom-provider caches use `write_custom_provider_catalog_cache()` or a matching fingerprint when they expect custom cache reads to succeed; tests using `write_catalog_cache()` for custom providers are revised if provider-id fingerprinting would make them stale.
- `custom_model_switch_uses_target_fresh_cache_without_live_discovery` and `custom_metadata_supported_model_exposes_thinking_levels` continue to use fresh matching custom-provider cache fingerprints.
- `CACHE_SCHEMA_VERSION` comment is updated to describe provider-id fallback. Do not bump schema version unless a test demonstrates fingerprint comparison cannot invalidate changed behavior.
- Cache fingerprint remains non-secret; it does not include API key env var values, OAuth data, auth headers, full settings, or base URL.

### Guardrails
- Do not change cache file path semantics.
- Do not delete user cache files as runtime migration.
- Do not serialize `base_url` or credentials into cache fingerprint.
- Preserve stale-cache behavior: fingerprint mismatch means cache ignored, then live refresh attempted or existing error reported.

### Verification
```bash
cargo test model_catalog::tests::custom_provider_cache_invalidates_when_models_dev_provider_added
cargo test model_catalog::tests::custom_provider_cache_invalidates_when_models_dev_provider_removed_or_changed
cargo test model_catalog::tests::custom_provider_cache_rejects_legacy_none_fingerprint_for_provider_id_fallback
cargo test model_catalog::tests::custom_provider_cache_rejects_old_openai_base_namespace_when_provider_id_differs
cargo test model_catalog::tests::custom_model_switch_uses_target_fresh_cache_without_live_discovery
cargo test model_catalog::tests::custom_metadata_supported_model_exposes_thinking_levels
```

## Task 4 — Remove old base-URL fallback assumptions

### What
Delete or rewrite code/tests/docs that imply normalized official OpenAI base URL controls fallback namespace.

### References
- `src/model_catalog.rs`
  - `OFFICIAL_OPENAI_API_BASE_URL`
  - official-base fallback tests
- `README.md`
- `docs/features/configuration.md`
- `docs/features/provider-authentication.md`
- `docs/plans/models-dev-custom-provider-alignment.md` as historical context only; do not edit this prior plan.

### Acceptance Criteria
- No runtime branch maps `https://api.openai.com/v1` to `openai` unless provider id is `openai` or explicit namespace is `openai`.
- No current test name or assertion still describes official-base fallback as current behavior.
- Shipped docs no longer contain stale current-behavior phrases such as `official OpenAI fallback`, `base URL ... fallback`, `other custom providers stay conservative`, or `api.openai.com/v1 ... openai`.
- Prior plan `docs/plans/models-dev-custom-provider-alignment.md` remains unchanged as historical record and may still contain old fallback text.

### Guardrails
- Do not loosen base URL validation; custom providers still require API root ending in `/v1`.
- Do not modify governance PRD/ADR docs.
- Do not rewrite unrelated README/config sections.

### Verification
```bash
if rg "official OpenAI fallback|base URL.*fallback|other custom providers stay conservative|api\.openai\.com/v1.*openai" src/model_catalog.rs README.md docs/features/configuration.md docs/features/provider-authentication.md; then
  echo "stale base-URL fallback text remains"
  exit 1
fi
```

## Task 5 — Update user-facing docs

### What
Update user docs to state that omitted `models_dev_provider` falls back to the custom provider id as `models.dev` namespace, including migration warning for custom provider ids that differ from desired `models.dev` namespace.

### References
- `README.md`
- `docs/features/configuration.md`
- `docs/features/provider-authentication.md`

### Acceptance Criteria
- Docs state `models_dev_provider` is optional, non-secret metadata.
- Docs state explicit `models_dev_provider` overrides provider-id fallback.
- Docs state missing `models_dev_provider` uses `custom_providers.<id>` as exact `models.dev` namespace.
- Docs state enrichment still requires exact namespace and model id match in `models.dev`; no label/host/model-prefix/base-URL inference.
- Docs state custom provider id `openai` falls back to `models.dev` namespace `openai`; providers wanting another namespace should set explicit `models_dev_provider`.
- Docs include migration warning: if custom provider id differs from desired `models.dev` namespace, set explicit `models_dev_provider`; example: custom provider id `custom-openai` using OpenAI API root must set `models_dev_provider: "openai"` to enrich from `models.dev` namespace `openai`.
- Docs keep shipped binary name `magi-code` and do not introduce `mc` as Cargo binary.

### Guardrails
- Do not include API key values, bearer headers, OAuth tokens, account ids, or auth output.
- Do not imply `OPENAI_API_KEY` is global custom-provider auth; it is only read when named by `api_key_env_var`.
- Keep changes scoped to models.dev fallback behavior.

### Verification
```bash
rg "models_dev_provider|models.dev|custom_providers\." README.md docs/features/configuration.md docs/features/provider-authentication.md
```

## Task 6 — Run focused verification

### What
Run targeted tests first, then module and standard Rust checks for changed surface.

### References
- `src/model_catalog.rs`
- `src/config/custom_provider_config.rs`
- `src/providers/openai.rs`
- `README.md`
- `docs/features/configuration.md`
- `docs/features/provider-authentication.md`

### Acceptance Criteria
- Targeted provider-id fallback, explicit override, old-base-url, invalid-base-url resolver, cache, exact-match, and parser tests pass.
- `cargo test model_catalog` passes.
- `cargo fmt --check` and `cargo check` pass.
- No unused imports, unused consts, unused helpers, dead exports, or stale test names remain.

### Guardrails
- Do not run commands that print environment variables, auth file contents, request headers, or credential values.
- Do not snapshot real `~/.mc/cache` entries or user-specific model lists.
- Keep live provider smoke tests out of required verification; network/credentials are not needed for this behavior.

### Verification Commands
```bash
cargo test model_catalog::tests::custom_provider_missing_models_dev_provider_falls_back_to_provider_id
cargo test model_catalog::tests::custom_provider_openai_base_does_not_override_provider_id_fallback
cargo test model_catalog::tests::custom_provider_id_openai_falls_back_to_openai_namespace
cargo test model_catalog::tests::custom_provider_explicit_models_dev_provider_overrides_provider_id_fallback
cargo test model_catalog::tests::custom_provider_invalid_base_url_falls_back_to_provider_id_namespace
cargo test model_catalog::tests::custom_provider_cache_rejects_legacy_none_fingerprint_for_provider_id_fallback
cargo test model_catalog::tests::custom_provider_cache_rejects_old_openai_base_namespace_when_provider_id_differs
cargo test model_catalog::tests::custom_provider_cache_invalidates_when_models_dev_provider_added
cargo test model_catalog::tests::custom_provider_cache_invalidates_when_models_dev_provider_removed_or_changed
cargo test model_catalog::tests::custom_provider_catalog_skips_unknown_models_dev_namespace
cargo test model_catalog::tests::models_dev_output_limit_does_not_become_context_window
cargo test providers::openai::tests::parse_openai_compatible_model_catalog_response_preserves_provider_native_slash_ids
cargo test model_catalog
cargo fmt --check
cargo check
```

## Optional Manual Diagnostic
Run only after unit verification and only if user already has a non-secret test provider configured. Do not print credentials.

```bash
cargo run --bin magi-code -- --provider <custom-provider-id> --model <known-model> --print "Reply with only: ok"
```

Expected sanitized observations:
- Custom provider identity stays `<custom-provider-id>`.
- Matching model may use enriched context/reasoning/output-token metadata only when `models.dev` has exact namespace `<custom-provider-id>` or explicit override namespace and exact model id.
- No API key values, bearer headers, OAuth tokens, auth file contents, or request bodies are printed.

## Open Risks / Unknowns
- **Unknown:** Some existing users may rely on official OpenAI base URL plus non-`openai` provider id implicitly enriching from `openai`; they must now set `models_dev_provider: "openai"` explicitly.
- **Unknown:** `models.dev` may not have namespaces for local/custom provider ids; fallback safely results in unchanged metadata when namespace/model is absent.
- **Risk:** Legacy custom-provider caches with `None` or old URL-derived fingerprints will be ignored and trigger fresh model discovery. This is intended to avoid stale metadata.
- **Risk:** Docs and code must land together; otherwise users receive conflicting fallback rules.

## Self-Review Checklist
- Every task has What, References, Acceptance Criteria, Guardrails, and Verification.
- Plan keeps work surgical: one Rust file plus three docs files, no PRD/ADR.
- Provider-id fallback behavior is explicit and independent of base URL.
- Cache fingerprint impact is covered with concrete tests.
- Stale invalid-base-url test is called out for rewrite/removal.
- Negative `rg` verification uses shell logic that fails only when stale text is found.
- Docs migration warning covers `custom-openai` with OpenAI API root needing `models_dev_provider: "openai"`.
- Secret-protection guardrails are included.
