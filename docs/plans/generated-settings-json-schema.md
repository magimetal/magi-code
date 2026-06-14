# Plan: Generate Settings JSON Schema Now

## Status update — 2026-06-14

Implemented. Runtime now generates `McPaths.state/settings.schema.json` from Rust settings types and safely injects/preserves `$schema` metadata in `settings.json`.

## Objective

Generate `~/.mc/state/settings.schema.json` from Rust settings types during normal startup and add a relative `$schema` reference to `~/.mc/settings.json` without changing settings semantics, auth boundaries, or invalid-settings failures.

## Evidence Snapshot

- **Observed:** `src/cli/mod.rs::run` calls `McPaths::resolve()` and `paths.ensure_runtime_dirs()` before `load_config_with_settings`, so startup can create `~/.mc/state` before settings parse.
- **Observed:** `src/config/paths.rs::McPaths` already exposes `state` and creates it in `ensure_runtime_dirs`.
- **Observed:** `src/config/settings.rs::Settings` owns typed settings serde; unknown top-level fields such as `$schema` are ignored on read by the current wire deserializer.
- **Observed:** `update_settings_preserving_unknown_top_level_fields` preserves unknown top-level fields, but `write_settings` serializes typed `Settings` directly and would drop `$schema` unless changed.
- **Observed:** Settings-related nested types live across `src/config/settings.rs`, `src/config/hooks.rs`, `src/config/custom_provider_config.rs`, `src/context/tokens.rs`, and `src/thinking.rs`.
- **Inferred:** Generated schema needs a schema-generation crate such as `schemars`; no existing dependency generates JSON Schema.

## Documentation Decision

- PRD: skipped. This is config-editor metadata for existing `settings.json`, not new product behavior.
- RFC: skipped. One direct approach satisfies objective: generate schema from Rust serde structs and write it to existing state dir.
- ADR: skipped for this plan because user requested immediate implementation planning and no documentation artifact. If maintainers require governance for adding `schemars`, make ADR creation the first implementation task before code edits.

## Task 1: Add generated-schema support to settings types

### What

Add JSON Schema derivation to settings structs and enums, using `schemars::JsonSchema`. Keep serde behavior unchanged.

### Where

- `Cargo.toml`: add `schemars` with derive support.
- `src/config/settings.rs`: derive `JsonSchema` for `Settings`, nested settings structs, and settings enums.
- `src/config/hooks.rs`: derive `JsonSchema` for hook structs/enums.
- `src/config/custom_provider_config.rs`: derive `JsonSchema` for `CustomProviderConfig` only; do not derive `CustomProviderRegistration` unless compiler proves it is part of generated schema.
- `src/context/tokens.rs`: derive `JsonSchema` for `ContextBudget`.
- `src/thinking.rs`: derive `JsonSchema` for `ThinkingLevel`.

### Why

Schema follows Rust source of truth, so future settings fields update generated schema with local derives instead of hand-maintained JSON.

### Acceptance Criteria

- `schemars::schema_for!(Settings)` compiles.
- Generated schema includes representative fields: `selected_model`, `tools`, `hooks`, `custom_providers`, `context`, `tui`, `skills`, and `instructions`.
- Existing settings deserialization tests still pass.

### Guardrails

- Do not add a `$schema` field to `Settings`; it stays unknown metadata in the JSON file.
- Do not remove `serde(default)`, `skip_serializing_if`, `flatten extra`, or custom validators.
- Do not add credential fields or auth examples to the schema.
- Do not convert runtime validation failures into schema-only validation.

### Verification

- `cargo test config::settings`
- `cargo check`

## Task 2: Write schema and inject `$schema` safely

### What

Add settings-schema helpers that write `settings.schema.json` and insert `$schema` only when safe.

Suggested API:

```rust
pub(crate) const SETTINGS_SCHEMA_RELATIVE_REF: &str = "./state/settings.schema.json";
pub(crate) fn ensure_settings_schema_files(paths: &McPaths) -> anyhow::Result<()>;
```

Behavior:

1. Write generated schema to `paths.state.join("settings.schema.json")` with `persistence::atomic_write`.
2. If `settings.json` is missing, create it as `{ "$schema": "./state/settings.schema.json" }`.
3. If `settings.json` exists, acquire the same `settings_file_lock` and `CrossProcessFileLock` used by settings writers, re-read under lock, and insert `$schema` only when the file is a valid JSON object, deserializes as `Settings`, and passes the same non-auth settings validation reached by `load_config_with_settings` before auth resolution, including `validate_custom_provider_settings`.
4. If `$schema` already exists, preserve its value.
5. If file is malformed JSON, non-object JSON, valid JSON with invalid settings values, or valid JSON with invalid custom-provider settings, leave it untouched so later `read_settings`/config load fails exactly as before.

### Where

- `src/config/settings.rs`: implementation and focused tests.
- `src/config/mod.rs`: re-export helper as `pub(crate)` if called from CLI.
- `src/persistence.rs`: reuse `atomic_write`; do not create new write path unless needed.

### Why

Users get editor schema support now, while invalid config still reports existing settings errors instead of being silently rewritten.

### Acceptance Criteria

- Schema file is written under `~/.mc/state/settings.schema.json` or `MC_HOME/state/settings.schema.json`.
- New settings file contains relative `$schema: "./state/settings.schema.json"`.
- Existing valid settings retain all values when `$schema` is added.
- Existing custom `$schema` is not overwritten.
- Malformed, serde-invalid, and custom-provider-invalid settings files are not modified before current parse/validation error is returned.
- Schema insertion path uses the same process-local and cross-process settings locks as existing settings writers, with a re-read under lock before mutation.

### Guardrails

- Do not call `read_settings` before schema-file generation in startup path.
- Do not modify `settings.json` outside existing settings write locks.
- Do not overwrite valid unknown top-level fields.
- Do not migrate legacy flat settings just because `$schema` insertion runs.
- Do not touch `auth.json`, sessions, prompts, or provider payloads.

### Verification

- Add unit tests in `src/config/settings.rs` for schema write, missing settings creation, valid settings insertion, `$schema` preservation, malformed/serde-invalid settings no-op, invalid custom-provider settings no-op, and lock-backed update behavior.
- `cargo test config::settings`

## Task 3: Preserve `$schema` during settings writes

### What

Update settings write paths so future settings mutations keep schema metadata.

### Where

- `src/config/settings.rs::update_settings_preserving_unknown_top_level_fields`: insert `$schema` before atomic write when absent; preserve existing `$schema` value.
- `src/config/settings.rs::write_settings`: serialize typed settings to object, add default `$schema`, and write atomically.
- Shared private helper if needed: `insert_default_schema_ref_if_absent(raw: &mut serde_json::Value)`.

### Why

Startup insertion is not enough if later public write APIs drop `$schema`.

### Acceptance Criteria

- `set_selected_model`, `set_thinking_level`, `set_selected_primary_agent`, `set_skill_disabled`, custom-provider upsert/remove, and `write_settings` leave `$schema` present.
- Unknown top-level fields remain preserved on update helper writes.
- Typed `write_settings` still does not promise preservation of unrelated unknown fields, but it does emit `$schema`.

### Guardrails

- Do not make `write_settings` preserve every unknown field unless required by existing contract.
- Do not change canonical settings serialization shape.
- Do not write secrets or auth-like values.

### Verification

- Add tests for `$schema` after `update_settings_preserving_unknown_top_level_fields` and `write_settings`.
- `cargo test config::settings`
- `cargo test config::tests`

## Task 4: Wire startup order

### What

Call schema setup after runtime dirs exist and before settings load.

### Where

- `src/cli/mod.rs::run` after `paths.ensure_runtime_dirs()?` and before `load_config_with_settings(...)`.

### Why

`~/.mc/state` exists at that point, and invalid settings should still fail during normal config load after schema setup decides whether it can safely update `settings.json`.

### Acceptance Criteria

- Startup writes schema before reading settings.
- Invalid settings still return current parse/validation error from settings load.
- `MC_HOME` isolation applies to schema and settings paths.

### Guardrails

- Do not generate schema for `--update` path unless that mode already resolves runtime dirs.
- Do not move `MC_HOME` resolution into settings.
- Do not start sessions or provider work before config load.

### Verification

- Add focused CLI/config test or settings helper test using `McPaths::from_root` to prove `MC_HOME`-style roots write under that root.
- `cargo test config::tests`

## Task 5: Update docs and examples

### What

Document generated schema behavior and editor path.

### Where

- `docs/features/configuration.md`: add `~/.mc/state/settings.schema.json` purpose and mention `settings.json` gets `$schema: "./state/settings.schema.json"`.
- `README.md` if it has runtime-files/configuration summary for settings paths.
- `config/example.settings.json`: add `$schema` only if example is intended to be copied to `~/.mc/settings.json`; otherwise mention runtime injects it in docs and avoid misleading repo-relative path.

### Why

Users know schema is generated, local, non-secret, and safe to regenerate.

### Acceptance Criteria

- Docs state schema is generated from Rust settings structs.
- Docs state `$schema` is metadata ignored by parser.
- Docs state malformed settings are not rewritten by schema setup.
- No docs imply `auth.json` schema or credential validation.

### Guardrails

- Do not include API keys, OAuth tokens, bearer headers, account ids, or auth records in examples.
- Do not claim schema validation replaces runtime validation.
- Do not alter historical `docs/plans/**` references.

### Verification

- Manual readback of docs.
- `python3 -m json.tool config/example.settings.json >/dev/null` if file changes.

## Task 6: Dead-code and final verification

### What

Remove unused imports/helpers and run focused then broader checks.

### Where

- `src/config/**`
- `src/context/tokens.rs`
- `src/thinking.rs`
- `Cargo.toml` / `Cargo.lock`
- Docs touched in Task 5.

### Why

Avoid half-wired schema support and keep Rust warnings clean.

### Acceptance Criteria

- No unused imports or dead helper functions remain.
- No hand-written standalone schema file is checked in.
- Generated runtime schema path is not read as source truth by tests.

### Guardrails

- Do not commit.
- Do not change config precedence.
- Do not loosen tests that enforce settings validation.

### Verification Commands

Run in this order:

```sh
cargo fmt --check
cargo test config::settings
cargo test config::tests
cargo check
```

## Focused Test Matrix

- **Schema generation:** `ensure_settings_schema_files` writes `state/settings.schema.json`; JSON parses and includes core settings properties.
- **Missing settings:** helper creates `settings.json` with only `$schema` and `read_settings` returns defaults.
- **Parser ignore:** `serde_json::from_str::<Settings>(r#"{"$schema":"./state/settings.schema.json","selected_model":{"provider":"openai-codex"}}"#)` succeeds and reads selected model.
- **Insertion:** existing valid settings without `$schema` gain `$schema` and keep all values.
- **Preservation:** existing `$schema` value remains unchanged through schema setup and update helpers.
- **Invalid settings:** malformed JSON, invalid enum values, and invalid custom provider settings remain byte-for-byte unchanged; later settings/config load still fails.
- **Write paths:** `update_settings_preserving_unknown_top_level_fields` and `write_settings` emit/preserve `$schema`.

## Risks / Unknowns

- **Observed:** `write_settings` currently drops unknown fields, so it needs explicit `$schema` insertion.
- **Observed:** `update_settings_preserving_unknown_top_level_fields` already preserves unknown top-level fields, so `$schema` is naturally preserved once present.
- **Inferred:** `schemars` may require derives on every nested settings type; compile failures will identify missed types.
- **Unknown:** Exact generated-schema shape from `schemars` may not express every runtime validator. Runtime validation remains authoritative.
- **Unknown:** Governance may require ADR for new dependency. If enforced, create ADR before Task 1.

## Ready For Implementation

YES, with ADR caveat if dependency governance is enforced.
