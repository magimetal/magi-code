# Plan: src/config code-quality audit fixes

## Scope

Observed target files:
- `src/config/settings.rs`: settings validation/write/update, settings tests.
- `src/config/auth.rs`: auth read validation/locking, auth tests.
- `src/config/hooks.rs`: hook settings serde/default/tests.
- `src/config/custom_provider_config.rs`: custom provider label validation.
- `src/config/mod.rs`: `clear_provider_auth()` branch.
- `src/persistence.rs` or new `src/config/file_locks.rs`: shared in-process lock registry.

Out of scope by instruction: C3, S3, P1, D1, D2.

Global guardrails:
- Preserve public function signatures, struct fields, enum variants unless task says otherwise. `HookSettings` field addition is public API additive; flag in C2.
- Keep durable writes through `persistence::atomic_write*` and `CrossProcessFileLock`.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`, `anthropic`, or `claude-code`.
- No real secrets in logs, fixtures, snapshots, or error messages.
- Keep blocking/synchronous design.

## Dependency order

1. W2 shared lock registry first; S1 changes auth lock/read path and should reuse extracted helper.
2. S1/S2 auth hardening next; same file and tests.
3. C1 validation centralization; touches settings/custom provider flow.
4. M1 label secret check; plugs into C1 tests.
5. C2 hook flatten; independent but settings update tests overlap.
6. W1 dead branch; isolated cleanup.
7. Full verification.

## Task W2 — Extract shared in-process file lock registry

What:
- Replace duplicated `AUTH_FILE_LOCKS`/`auth_file_lock()`/`normalize_auth_lock_path()` and `SETTINGS_FILE_LOCKS`/`settings_file_lock()`/`normalize_settings_lock_path()` with one shared helper.

Where:
- Preferred: `src/persistence.rs`
  - Add `pub(crate) fn in_process_file_lock(path: &Path, registry_label: &'static str) -> anyhow::Result<Arc<Mutex<()>>>` or equivalent small helper.
  - Keep registry static in this helper: `OnceLock<Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>>`.
  - Add private `normalize_lock_path(path: &Path) -> PathBuf`.
- `src/config/auth.rs`
  - Remove local lock static/helper/normalizer.
  - `auth_file_lock(path)` can become tiny wrapper around shared helper if error label needed, or call helper directly at use sites.
- `src/config/settings.rs`
  - Remove local lock static/helper/normalizer.
  - Use shared helper.

Why:
- One implementation prevents divergent lock canonicalization and stale weak cleanup behavior.

Acceptance criteria:
- No duplicated `OnceLock<Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>>` remains in `src/config/auth.rs` or `src/config/settings.rs`.
- Auth/settings concurrent update tests still pass.
- Error messages identify auth/settings lock registry if helper supports label.

Tests:
- Keep existing `concurrent_auth_updates_preserve_independent_providers`, `concurrent_auth_updates_preserve_independent_provider_records`, `concurrent_settings_updates_preserve_independent_fields`.
- Add one small unit test near helper only if helper has non-trivial normalization behavior exposed internally; otherwise existing concurrency tests cover behavior.

Verification:
- `cargo test config::auth::tests::concurrent_auth_updates_preserve_independent_provider_records config::settings::tests::concurrent_settings_updates_preserve_independent_fields`
- `cargo check`

Risk:
- Medium. Shared single registry serializes auth/settings operations on same canonical path only; expected paths differ. If helper uses one registry for all lock classes, no behavior loss. Avoid changing cross-process lock file behavior.

Public API risk:
- None; helper is `pub(crate)`.

## Task S1 — Close auth read TOCTOU and align read lock with writes

What:
- Ensure `read_auth()` validates and reads the same opened file handle, under cross-process lock.
- Preserve missing-file default behavior.

Where:
- `src/config/auth.rs`
  - In `read_auth()`: after in-process lock, acquire `CrossProcessFileLock::acquire(&paths.auth_file)?` before validation/read.
  - Replace `validate_auth_file_before_read(path)` + `read_json_if_exists(path)` split with a handle-based helper, e.g. `read_auth_file(path: &Path) -> anyhow::Result<Option<Auth>>`.
  - Helper opens with no-follow on Unix using `std::os::unix::fs::OpenOptionsExt::custom_flags(O_NOFOLLOW)` with local `const O_NOFOLLOW` if no libc dependency is present. Then call `file.metadata()` and validate metadata from same handle before `read_to_string`.
  - On non-Unix, open normally, then metadata check handles S2 reparse rejection where supported.
  - `read_auth_unlocked()` should assume caller already holds in-process + cross-process lock when needed, but update paths already hold write lock before calling it. Avoid nested `CrossProcessFileLock` in update/remove paths.

Why:
- Current path validates metadata, then reads by path. Attacker can swap symlink between those operations. Same-handle open+metadata+read closes race; cross-process lock aligns reads with writes.

Acceptance criteria:
- `read_auth()` takes both in-process and cross-process lock before reading existing `auth.json`.
- Existing writes/update/remove do not deadlock from nested same lock acquisition.
- Unix symlink read rejection still happens before JSON parse and without leaking secret file content.
- Missing `auth.json` still returns `Auth::default()`.

Tests:
- Update existing Unix tests if helper name changes:
  - `read_auth_missing_file_returns_default`
  - `read_auth_rejects_group_or_world_accessible_file_on_unix`
  - `read_auth_rejects_insecure_invalid_json_before_parse_on_unix`
  - `read_auth_rejects_symlink_on_unix`
- Add Unix regression test:
  - Create real target `target-auth.json`, symlink `auth.json` to it, verify `read_auth()` errors with `symlink`/`regular private file` and does not parse target JSON.
  - Existing symlink test may satisfy if implementation uses no-follow; keep assertion broad enough for OS error `Too many levels of symbolic links` only if mapped to auth-specific error.
- Add concurrency smoke only if simple: one thread repeatedly writes via `write_auth`, one reads via `read_auth`, assert no malformed partial reads. Skip if flaky.

Verification:
- `cargo test config::auth::tests::read_auth_missing_file_returns_default config::auth::tests::remove_provider_auth_malformed_auth_fails_without_write`
- Unix: `cargo test config::auth::tests::read_auth_rejects_symlink_on_unix config::auth::tests::read_auth_rejects_insecure_invalid_json_before_parse_on_unix`

Risk:
- High. Lock nesting can deadlock if `read_auth_unlocked()` reacquires cross-process lock from `update_auth()`/`remove_provider_auth()`. Keep locking boundary explicit.

Public API risk:
- None.

## Task S2 — Reject Windows auth reparse points

What:
- Add non-Unix/Windows auth file unsafe-path rejection at minimum.

Where:
- `src/config/auth.rs`
  - In same-handle validation helper, add `#[cfg(windows)]` check using `std::os::windows::fs::MetadataExt::file_attributes()` and `FILE_ATTRIBUTE_REPARSE_POINT` constant.
  - Error: `auth.json must be a regular private file; reparse-point auth files are not allowed`.
  - Keep documented comment: full Windows ACL owner-only validation not implemented; this fix rejects symlink/reparse point class only.

Why:
- Current non-Unix branch discards metadata; Windows symlink/junction/reparse point can redirect protected auth reads.

Acceptance criteria:
- Windows build compiles without Unix-only imports.
- Windows reparse-point auth file is rejected before parse when test environment can create one.
- Unix behavior unchanged.

Tests:
- Add `#[cfg(windows)]` unit test in `src/config/auth.rs` named `read_auth_rejects_reparse_point_on_windows`:
  - Try to create `auth.json` as a file symlink to `target-auth.json` using `std::os::windows::fs::symlink_file`.
  - If symlink creation returns `PermissionDenied`, return early from test with a comment explaining developer-mode/admin requirement; this is an environment limitation, not product acceptance.
  - Otherwise verify `read_auth()` rejects with `reparse` or `regular private file` before parsing target JSON.
- Add non-Windows compile verification through normal `cargo check`; no ignored tests.

Verification:
- Local macOS/Linux: `cargo check` proves cfg separation.
- Windows runner: `cargo test config::auth::tests::read_auth_rejects_reparse_point_on_windows`.

Risk:
- Medium. Windows symlink creation may be unavailable without privileges; test must be explicit best-effort on `PermissionDenied` only, not ignored or silently skipped for other errors.

Public API risk:
- None.

## Task C1 — Centralize full settings validation and call from all write/update paths

What:
- Add one `validate_settings(&Settings) -> anyhow::Result<()>` covering all persisted settings invariants.
- Replace isolated MCP-only checks with central validation.

Where:
- `src/config/settings.rs`
  - Add `pub(crate) fn validate_settings(settings: &Settings) -> anyhow::Result<()>` near other validation functions.
  - It calls:
    - `validate_custom_provider_settings(settings)?`
    - `validate_mcp_servers_settings(&settings.mcp_servers)?`
    - any currently load-only settings invariant already available through deserialization/typed methods if a direct function exists; do not invent speculative validators.
  - In `Deserialize for Settings`: replace `validate_mcp_servers_settings(&settings.mcp_servers)` with `validate_settings(&settings)`.
  - In `read_settings()`: call `validate_settings(&settings)`.
  - In `write_settings()`: call `validate_settings(settings)`.
  - In `update_settings_preserving_unknown_top_level_fields()`: after mutate, call `validate_settings(&settings)` before `serde_json::to_value` and before modifying raw object.
  - In `upsert_custom_provider()`: validate full candidate config before insert or rely on post-mutate `validate_settings`; either is OK, but error should fail before write.
  - In `ensure_settings_schema_files()`: replace separate custom-provider/MCP checks with `validate_settings(&settings)`.
- `src/config/mod.rs`
  - Re-export `validate_settings` only `pub(crate)` if existing module call sites need it. Do not make public.
  - Replace duplicate `validate_custom_provider_settings` + `validate_mcp_servers_settings` calls in `EffectiveConfig::from_loaded_settings`, `load_effective_provider_selection`, and `custom_provider()` with `validate_settings(&settings)`.

Why:
- Load path enforces custom provider invariants, but write/update paths can persist invalid custom provider data. Central validation prevents invariant drift.

Acceptance criteria:
- No write/update path validates only MCP when writing `Settings`.
- Invalid custom provider label/base_url/env/model config cannot be persisted by `write_settings`, `update_settings_preserving_unknown_top_level_fields`, or `upsert_custom_provider`.
- Existing valid settings behavior unchanged.

Tests:
- Add/adjust in `src/config/settings.rs` or `src/config/mod.rs` tests:
  - `write_settings_rejects_invalid_custom_provider_settings`: construct `Settings` with `custom_providers.local.label = "Local"`, invalid `base_url = "https://user:password@example.test/v1"`; assert `write_settings` errors and file not written or unchanged; assert error does not include password.
  - `settings_update_rejects_invalid_custom_provider_mutation_without_write`: start with valid settings + unknown field, mutate to invalid base_url or label; assert error, original file unchanged.
  - `upsert_custom_provider_rejects_invalid_config_without_write`: pass manually constructed invalid `CustomProviderConfig` not created by factory; assert error and no invalid provider persisted.
  - `read_settings_rejects_invalid_custom_provider_settings`: existing load tests cover via EffectiveConfig; add direct `read_settings` if gap remains.

Verification:
- `cargo test config::settings::tests::settings_write_paths_emit_or_preserve_schema_metadata config::settings::tests::settings_update_rejects_invalid_custom_provider_mutation_without_write`
- `cargo test config::tests::custom_provider_settings_reject_endpoint_urls config::tests::custom_provider_update_preserves_unknown_top_level_settings_fields`

Risk:
- Medium. Central validation may reject settings previously writable but not loadable. That is intended. Keep errors redacted.

Public API risk:
- None if `validate_settings` stays `pub(crate)`.

## Task M1 — Reject secret-looking custom provider labels

What:
- Apply existing `looks_like_secret_value()` to custom provider labels.

Where:
- `src/config/custom_provider_config.rs`
  - In `validate_custom_provider_label(label)`, after trim/length check, call `looks_like_secret_value(label)` and bail with redacted/generic message like `custom provider label must not look like a secret value`.
  - Keep existing length/empty error.

Why:
- Labels are display/config metadata and can be serialized/schema-visible. Secret-looking strings should not be accepted.

Acceptance criteria:
- `make_custom_provider_config("sk-secret-looking", ...)` fails.
- Persisted `settings.json` with custom provider label `sk-secret-looking` fails validation through `read_settings`/`EffectiveConfig::load`.
- Error does not echo label value.

Tests:
- Add in `src/config/mod.rs` tests near custom provider tests:
  - `custom_provider_label_rejects_secret_like_values`: assert factory and persisted settings reject `sk-secret-looking`; error contains `label`, not raw value.
- C1 write tests should also verify invalid label cannot be persisted via `write_settings`/`upsert_custom_provider`.

Verification:
- `cargo test config::tests::custom_provider_label_rejects_secret_like_values`

Risk:
- Low. Some existing users may have labels with whitespace or `=`; `looks_like_secret_value` treats whitespace as secret-looking. Labels with spaces are likely common (`"Local Llama"`). Do not blindly reuse whitespace rule if it would break valid labels. Preferred implementation for label: reject strong secret markers (`sk-`, `Bearer `, `=`, long high-entropy) but allow normal spaces, or split helper into label-specific predicate. This is only task where exact audit fix direction needs product judgment.

Public API risk:
- Behavior change only; no signature change.

## Task C2 — Preserve unknown nested HookSettings fields without public API break

What:
- Preserve unknown nested `hooks` fields during settings update without adding fields to public `HookSettings`.

Where:
- `src/config/settings.rs`
  - Add small helper near update code, e.g. `fn hooks_value_preserving_unknowns(raw: &serde_json::Value, hooks: &HookSettings) -> anyhow::Result<serde_json::Value>`.
  - Helper creates `let mut hooks_value = serde_json::to_value(hooks)?;`.
  - If both `raw.get("hooks")` and `hooks_value` are objects, copy keys from original hooks object into new hooks object only when the new object does not already contain that key.
  - Use helper in `update_settings_preserving_unknown_top_level_fields()` instead of direct `serde_json::to_value(&settings.hooks)?`.
  - Do not change `HookSettings` public fields, derives, or `Default`.
- Optional only if later approved: add flattened `extra` to `HookSettings`. Not part of this plan because public API preservation is required.

Why:
- Current update path serializes typed `HookSettings` and overwrites `raw["hooks"]`, dropping unknown nested hook keys. Merging unknown original keys into serialized hooks fixes update preservation without breaking external struct literals.

Acceptance criteria:
- Unknown nested `hooks.future` field survives unrelated settings updates.
- Known hook fields still update from typed `HookSettings` and win over old raw values.
- `Settings::default()` serialization still omits `hooks`.
- No public `HookSettings` field/signature change.

Tests:
- Update existing `hook_settings_preserve_unknown_fields_on_settings_update` to include `"future":{"keep":true}` inside `hooks` and assert it survives update.
- Add test `hook_settings_update_known_fields_override_unknown_merge_source`:
  - Start with `hooks.enabled = false`, `hooks.future.keep = true`.
  - Mutate `settings.hooks.enabled = true`.
  - Assert output has `hooks.enabled == true` and `hooks.future.keep == true`.
- Keep `settings_schema_includes_injected_content_fields` passing.

Verification:
- `cargo test config::tests::hook_settings_preserve_unknown_fields_on_settings_update config::tests::hook_settings_update_known_fields_override_unknown_merge_source`

Risk:
- Low. Helper preserves only update-path unknowns; direct `serde_json::to_value(HookSettings)` still omits unknowns because public struct shape is preserved. That is acceptable because finding evidence is update-path loss.

Public API risk:
- None; no public struct changes.

## Task W1 — Collapse dead branch in clear_provider_auth

What:
- Remove identical conditional branch.

Where:
- `src/config/mod.rs`
  - Replace:
    - `let provider = config.provider_id(); if provider == OPENAI_CODEX_PROVIDER { return Ok(remove_provider_auth(...)); } Ok(remove_provider_auth(...))`
  - With:
    - `Ok(remove_provider_auth(&config.paths, config.provider_id())?.auth)`

Why:
- Dead branch adds no behavior and obscures auth behavior.

Acceptance criteria:
- `clear_provider_auth()` behavior unchanged for `openai-codex` and other providers.
- No branch remains comparing provider to `OPENAI_CODEX_PROVIDER` inside `clear_provider_auth()`.

Tests:
- Existing logout/remove tests cover underlying behavior.
- Add small test only if clear_provider_auth has direct coverage gap:
  - Build `EffectiveConfig` for `openai-codex` with auth file containing oauth, call `clear_provider_auth`, assert provider removed.
  - Build non-codex provider with keyed auth, call `clear_provider_auth`, assert selected provider removed only.

Verification:
- `cargo test config::tests::remove_provider_auth_removes_only_selected_provider config::tests::remove_provider_auth_missing_provider_is_noop_without_write`

Risk:
- Low.

Public API risk:
- None.

## Whole-plan verification

Run after all tasks:

```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

Focused searches after implementation:

```bash
rg 'OnceLock<Mutex<HashMap<PathBuf, Weak<Mutex<\(\)>>' src/config
rg 'validate_mcp_servers_settings\(&settings\.mcp_servers\)\?' src/config
rg 'if provider == crate::providers::OPENAI_CODEX_PROVIDER' src/config/mod.rs
```

Expected search results:
- First command: no hits in `src/config/auth.rs` or `src/config/settings.rs`.
- Second command: no write/update-path-only MCP validation; central `validate_settings` should own calls.
- Third command: no hit inside `clear_provider_auth()`.

## Key risks and mitigations

- S1 deadlock risk: keep read helper lock-free internally; only public read/write/update/remove functions own locks.
- S1 platform constants risk: avoid new dependency; define only needed OS constants behind cfg, or use available std APIs.
- S2 local verification limit: macOS proves cfg separation with `cargo check`; Windows runner must execute cfg test when available.
- M1 false positives: allow normal human labels with spaces; reject strong secret-looking patterns. If using existing helper literally would reject `Local Llama`, split predicate.
- C2 preservation limit: update path preserves unknown nested hooks; direct standalone `HookSettings` serde still cannot retain unknown fields without public API change.

## Ready for implementation

YES.
