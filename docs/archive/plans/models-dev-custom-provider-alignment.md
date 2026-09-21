# Plan: Fix models.dev Custom-Provider OpenAI Fallback

## Objective
Restore custom-provider catalog enrichment for official OpenAI-compatible custom providers whose legacy settings omit `models_dev_provider`. Keep fallback narrow: only official OpenAI API root maps to `models.dev` namespace `openai`; every other custom provider remains conservative unless explicitly configured.

## Scope
- Repo: `/Users/magimetal/Dev/magi-code`
- Bug surface: `src/model_catalog.rs` custom-provider enrichment and cache fingerprinting.
- Docs surface: user-facing configuration/auth docs that currently state no namespace inference occurs.
- Out of scope: PRD/ADR, credential handling changes, `/login custom-provider` prompts, `openai-codex` behavior, live network smoke tests as required verification.

## Observed Evidence
- `src/model_catalog.rs::enrich_custom_provider_catalog()` returns entries unchanged when `custom.models_dev_provider.is_none()`.
- `src/model_catalog.rs::enrich_custom_provider_catalog_with_models_dev_value()` also requires explicit `models_dev_provider` before enriching from a supplied fixture.
- `src/model_catalog.rs::custom_provider_catalog_cache_fingerprint()` stores raw `custom.models_dev_provider`, so old `None` cache can remain fresh unless fingerprint uses effective namespace after fallback.
- Existing test `custom_provider_models_dev_provider_none_leaves_catalog_unchanged` uses `base_url: "https://api.openai.com/v1"`; after fallback, that fixture should enrich, so this test must be renamed/changed to a non-OpenAI base URL.
- `src/config/custom_provider_config.rs::normalize_custom_provider_base_url()` trims trailing slashes and rejects non-API-root URLs, which should be reused for fallback URL comparison.
- Docs mention optional `models_dev_provider` and currently state custom providers do not infer namespaces from labels, base URLs, or model prefixes.

## Assumptions
- Fallback should be based on normalized official OpenAI API root, not provider id, so a proxy named `openai` does not inherit `models.dev/openai` accidentally.
- Explicit `models_dev_provider` must override official OpenAI fallback, including when base URL is `https://api.openai.com/v1`.
- Legacy settings should not be mutated; behavior changes at catalog load/enrichment/cache layers only.

## Task 1 — Update regression tests before implementation

### What
Replace the existing misleading `None` test and add focused fallback/override tests in `src/model_catalog.rs`.

### References
- `src/model_catalog.rs`
  - `custom_provider_models_dev_provider_none_leaves_catalog_unchanged`
  - `enrich_custom_provider_catalog_with_models_dev_value()`
  - `custom_provider_catalog_cache_fingerprint()`
- `src/config/custom_provider_config.rs::normalize_custom_provider_base_url()`

### Acceptance Criteria
- Rename/update `custom_provider_models_dev_provider_none_leaves_catalog_unchanged` to use non-OpenAI base URL such as `https://provider.example/v1` and expect no enrichment when `models_dev_provider: None`.
- Add separate official OpenAI fallback test using `base_url: "https://api.openai.com/v1"`, `models_dev_provider: None`, and fixture key `openai.models.gpt-5.5`; expect enriched metadata.
- Add trailing-slash fallback test using `base_url: "https://api.openai.com/v1/"`; expect same enrichment as non-slash official URL.
- Add explicit-namespace override test using official OpenAI base plus `models_dev_provider: Some("openrouter")`; fixture must contain distinct `openai` and `openrouter` metadata and expect only `openrouter` values.
- Tests assert provider identity stays custom provider/model id, e.g. `provider == "openai"` and `id == "openai/gpt-5.5"`; no rewrite to `openai-codex`.

### Guardrails
- Do not hit network in unit tests; use JSON fixtures only.
- Do not read or print `auth.json`, environment secret values, request headers, or API keys.
- Do not broaden fallback to provider id, model prefix, or arbitrary host matching.
- Do not alter `openai-codex` tests or behavior.

### Verification
```bash
cargo test model_catalog::tests::custom_provider_models_dev_provider_none_leaves_non_openai_catalog_unchanged
cargo test model_catalog::tests::custom_provider_openai_official_base_defaults_to_models_dev_openai_when_missing
cargo test model_catalog::tests::custom_provider_openai_official_base_trailing_slash_defaults_to_models_dev_openai
cargo test model_catalog::tests::custom_provider_explicit_models_dev_provider_overrides_openai_official_base_fallback
```

## Task 2 — Add effective models.dev namespace resolver

### What
Add a small private helper in `src/model_catalog.rs` to resolve the effective `models.dev` namespace for custom providers, and use it from enrichment paths.

Resolution order:
1. Return explicit `custom.models_dev_provider` when present.
2. Else normalize `custom.base_url` with `normalize_custom_provider_base_url()`; if result is exactly `https://api.openai.com/v1`, return `openai`.
3. Else return `None`.

### References
- `src/model_catalog.rs`
  - `enrich_custom_provider_catalog()`
  - `enrich_custom_provider_catalog_with_models_dev_value()`
  - new private helper, e.g. `effective_custom_provider_models_dev_namespace()`
- `src/config/custom_provider_config.rs::normalize_custom_provider_base_url()`

### Acceptance Criteria
- Official OpenAI custom provider with missing `models_dev_provider` enriches exact matching models from `models.dev` namespace `openai`.
- Base URL with trailing slash normalizes and still triggers fallback.
- Invalid base URL does not panic and does not hide existing validation errors elsewhere; helper returns no fallback if normalization fails.
- Non-OpenAI custom provider with missing `models_dev_provider` remains unenriched.
- Explicit namespace wins over fallback for every enrichment call.

### Guardrails
- Keep helper private unless a test/import outside `src/model_catalog.rs` proves export need.
- Do not add network calls to config parsing or namespace resolution.
- Do not mutate `Settings`, write settings files, or add `/login custom-provider` prompts.
- Do not infer by label, provider id, model prefix, or partial URL host matching.

### Verification
```bash
cargo test model_catalog::tests::custom_provider_openai_official_base_defaults_to_models_dev_openai_when_missing
cargo test model_catalog::tests::custom_provider_openai_official_base_trailing_slash_defaults_to_models_dev_openai
cargo test model_catalog::tests::custom_provider_models_dev_provider_none_leaves_non_openai_catalog_unchanged
cargo test model_catalog::tests::custom_provider_explicit_models_dev_provider_overrides_openai_official_base_fallback
```

## Task 3 — Use effective namespace in cache fingerprinting

### What
Change custom-provider cache fingerprinting to store/compare the effective namespace, not only raw `custom.models_dev_provider`.

### References
- `src/model_catalog.rs`
  - `CatalogCacheFingerprint`
  - `custom_provider_catalog_cache_fingerprint()`
  - `read_custom_provider_catalog_cache()`
  - `write_custom_provider_catalog_cache()`
  - `custom_provider_cache_invalidates_when_models_dev_provider_added`

### Acceptance Criteria
- Cache written under old behavior with fingerprint `models_dev_provider: None` is rejected for official OpenAI base after fallback because effective namespace is now `Some("openai")`.
- Existing cache invalidation tests for explicit namespace add/remove/change still pass.
- New cache regression creates old `None` fingerprint for official OpenAI base, then reads/loads with fallback-enabled config and proves cache is not reused.
- Fingerprint remains non-secret and does not include API key env var value or auth material.

### Guardrails
- Do not change cache file path semantics unless required by fingerprint comparison.
- Do not serialize raw credential values, bearer headers, auth state, or full settings into cache fingerprints.
- Do not delete user cache as part of runtime behavior; stale cache should be rejected by fingerprint mismatch.

### Verification
```bash
cargo test model_catalog::tests::custom_provider_cache_invalidates_when_models_dev_provider_added
cargo test model_catalog::tests::custom_provider_openai_official_base_rejects_legacy_none_models_dev_cache
cargo test model_catalog::tests::custom_provider_cache_invalidates_when_models_dev_provider_removed_or_changed
```

## Task 4 — Preserve exact matching and metadata semantics

### What
Ensure fallback only chooses namespace; model matching and metadata assignment stay exact and conservative.

### References
- `src/model_catalog.rs::enrich_with_models_dev_namespace()`
- `src/providers/openai.rs::parse_openai_compatible_model_catalog_response()`
- Existing tests:
  - `custom_provider_catalog_skips_unknown_models_dev_namespace`
  - `models_dev_output_limit_does_not_become_context_window`
  - `parse_openai_compatible_model_catalog_response_preserves_provider_native_slash_ids`

### Acceptance Criteria
- `models.dev[namespace].models[entry.model]` remains exact; no fuzzy, alias, case-folding, or prefix matching.
- Provider-native slash IDs and case-sensitive model IDs remain valid catalog model names.
- Unknown namespace/model leaves catalog entry unchanged.
- `limit.output` continues to populate only `max_output_tokens`, never `context_window` or `max_context_window`.

### Guardrails
- Do not normalize model IDs beyond existing OpenAI-compatible catalog parsing behavior.
- Do not convert output token limits into context budgets.
- Do not add public exports for tests unless a same-module private test cannot cover behavior.

### Verification
```bash
cargo test model_catalog::tests::custom_provider_catalog_skips_unknown_models_dev_namespace
cargo test model_catalog::tests::models_dev_output_limit_does_not_become_context_window
cargo test providers::openai::tests::parse_openai_compatible_model_catalog_response_preserves_provider_native_slash_ids
```

## Task 5 — Update user-facing docs

### What
Update docs to describe the new narrow official OpenAI fallback and keep explicit namespace behavior documented for all other custom providers.

### References
- `README.md`
- `docs/features/configuration.md`
- `docs/features/provider-authentication.md`

### Acceptance Criteria
- Docs state `models_dev_provider` is optional, non-secret metadata.
- Docs state explicit `models_dev_provider` overrides official OpenAI fallback.
- Docs state missing `models_dev_provider` falls back to `openai` only when normalized custom-provider base URL is exactly `https://api.openai.com/v1`.
- Docs state other custom providers remain conservative with no inferred context/reasoning metadata unless explicitly configured.
- Docs preserve shipped binary name `magi-code` and do not introduce `mc` as Cargo binary.

### Guardrails
- Do not include API key values, bearer headers, OAuth tokens, account ids, or auth output.
- Do not imply `OPENAI_API_KEY` is global custom-provider auth; it is used only when a custom provider config names `api_key_env_var: "OPENAI_API_KEY"`.
- Keep docs scoped to behavior change; no unrelated configuration rewrites.

### Verification
```bash
rg "models_dev_provider|api.openai.com/v1|magi-code" README.md docs/features/configuration.md docs/features/provider-authentication.md
```

## Task 6 — Run focused then broader verification

### What
Run targeted tests first, then model catalog module checks and standard Rust checks for changed surface.

### References
- `src/model_catalog.rs`
- `src/config/custom_provider_config.rs`
- `src/providers/openai.rs`
- `README.md`
- `docs/features/configuration.md`
- `docs/features/provider-authentication.md`

### Acceptance Criteria
- All targeted fallback, override, cache, exact-match, and parser tests pass.
- `cargo test model_catalog` passes to catch nearby cache/enrichment regressions.
- `cargo fmt --check` and `cargo check` pass.
- No unused imports, unused helpers, dead exports, or stale test names remain.

### Guardrails
- Do not run commands that print environment variables, auth file contents, or request headers.
- Do not snapshot real `~/.mc/cache` entries or user-specific model lists.
- If any live manual check is attempted, report only sanitized provider/model metadata.

### Verification Commands
```bash
cargo test model_catalog::tests::custom_provider_models_dev_provider_none_leaves_non_openai_catalog_unchanged
cargo test model_catalog::tests::custom_provider_openai_official_base_defaults_to_models_dev_openai_when_missing
cargo test model_catalog::tests::custom_provider_openai_official_base_trailing_slash_defaults_to_models_dev_openai
cargo test model_catalog::tests::custom_provider_explicit_models_dev_provider_overrides_openai_official_base_fallback
cargo test model_catalog::tests::custom_provider_openai_official_base_rejects_legacy_none_models_dev_cache
cargo test model_catalog::tests::custom_provider_cache_invalidates_when_models_dev_provider_added
cargo test model_catalog::tests::custom_provider_cache_invalidates_when_models_dev_provider_removed_or_changed
cargo test model_catalog::tests::custom_provider_catalog_skips_unknown_models_dev_namespace
cargo test model_catalog::tests::models_dev_output_limit_does_not_become_context_window
cargo test providers::openai::tests::parse_openai_compatible_model_catalog_response_preserves_provider_native_slash_ids
cargo test model_catalog
cargo fmt --check
cargo check
```

## Optional Manual Diagnostic After Unit Verification

Run only if all unit checks pass and credentials are already present. Do not print secret values.

```bash
cargo run --bin magi-code -- --provider openai --model gpt-5.5 --print "Reply with only: ok"
```

Expected sanitized observations:
- Custom provider `openai` remains custom provider identity, not `openai-codex`.
- Matching model may show enriched context/reasoning/output-token metadata when present in `models.dev`.
- No API key values, bearer headers, OAuth tokens, auth file contents, or request bodies are printed.

## Open Risks / Unknowns
- **Unknown:** Whether users expect fallback by provider id as well as URL. Plan deliberately avoids id-based fallback to prevent accidental enrichment for proxies.
- **Unknown:** Future `models.dev` schema changes. Existing parser should stay conservative and ignore absent fields.
- **Risk:** Cached catalogs written before this fix may be rejected and trigger fresh model listing. This is intended; otherwise stale unenriched cache can mask fix.
- **Risk:** Docs currently promise no base-URL inference. Documentation update is required in same implementation changeset.

## Self-Review Checklist
- Review blocker covered: existing `None` test changed to non-OpenAI base URL.
- Review blocker covered: official OpenAI fallback test added.
- Review blocker covered: trailing slash acceptance tested.
- Review blocker covered: explicit namespace override tested.
- Review blocker covered: old `None` cache rejected for official OpenAI fallback.
- Review blocker covered: targeted cargo test plus `cargo test model_catalog` checks included.
