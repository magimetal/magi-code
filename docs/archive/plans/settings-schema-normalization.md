# Plan: Normalize Settings Schema Organization

## Objective

Normalize `~/.mc/settings.json` shape around existing behavior: active model selection under `selected_model`, Herdr under `integrations`, and disabled skills under `skills`. Preserve runtime behavior, auth separation, unknown-field preservation, and focused tests.

## Status update — 2026-06-10

Completed: settings schema normalization is implemented and documented. Reported implementation verification covered targeted settings/config/model/skill/thinking/Herdr tests, `config/example.settings.json` JSON parsing, `cargo fmt --check`, `cargo check`, and a full `cargo test` pass after rerun. Review verdict was PASS; review did not rerun full `cargo test`. This plan is retained as historical execution traceability for [ADR-0035](../adr/0035-normalize-settings-json-schema-keys.md).

## Evidence Snapshot

- **Observed:** Current schema lives in `src/config/settings.rs::Settings` with top-level `provider`, `model`, `thinking_level`, `herdr`, `disabled_skills`, and `selected_primary_agent`.
- **Observed:** Effective model selection resolves in `src/config/mod.rs::EffectiveConfig::from_loaded_settings` with CLI > env > settings.
- **Observed:** `/model` persistence goes through `src/config/settings.rs::set_selected_model`, called from `src/model_catalog.rs::persist_selected_model`.
- **Observed:** Thinking persistence goes through `set_thinking_level`; TUI calls it in `src/tui/mod.rs::persist_thinking_level`.
- **Observed:** Skill disable persistence goes through `set_skill_disabled`; discovery reads `settings.skills.additional_paths` in `src/cli/mod.rs`.
- **Observed:** Herdr runtime reads `settings.herdr` in `src/agent/runner.rs`.
- **Observed:** `src/profile_harness.rs` directly reads `settings.provider` for startup benchmark scoring.
- **Observed:** `update_settings_preserving_unknown_top_level_fields` currently rewrites known top-level fields while preserving unrelated unknown top-level fields.
- **Observed:** `settings.json` is non-secret; `auth.json` owns credentials. `MC_HOME` path selection happens before settings reads.
- **Observed:** ADR-0035 records the accepted settings-key normalization decision.

## Proposed Canonical Schema

```json
{
  "selected_model": {
    "provider": "openai-codex",
    "model": "gpt-5.5",
    "thinking_level": "default"
  },
  "skills": {
    "additional_paths": ["/Users/example/Dev/magi-skills/skills"],
    "disabled": ["example-skill-name"]
  },
  "integrations": {
    "herdr": {
      "enabled": false
    }
  }
}
```

Keep these existing groups unchanged:

- `session_titles.provider/model`: separate title-generation model, not active assistant selection.
- `compaction.provider/model`: separate summary model override, not active assistant selection.
- `custom_providers`: provider metadata registry, not selected model state.
- `tools`, `hooks`, `context`, `tui`: already coherent groups.
- `selected_primary_agent`: keep top-level for this change; ADR-0019 records it as a compact non-secret id and it is not model-related.

Legacy input stance: accept old top-level `provider`, `model`, `thinking_level`, `herdr`, and `disabled_skills` on read because existing durable config files and docs use them. Canonical writes should emit only `selected_model`, `integrations.herdr`, and `skills.disabled` for moved fields. If canonical and legacy are both present, canonical wins.

## Documentation Decision

- PRD: skipped. User requested schema cleanup, not new product behavior.
- RFC: skipped. One direct approach satisfies examples; no unresolved design fork.
- ADR: created. `docs/adr/0035-normalize-settings-json-schema-keys.md` records canonical `selected_model`, `skills.disabled`, and `integrations.herdr` keys plus legacy-read/canonical-write migration stance. `docs/adr/README.md` updated.

## Public API Stance

`Settings` is public through `magi_code::config`. Implementation should intentionally move Rust settings access to nested public structs and update `tests/foundation.rs` to cover the new public surface. Export `SelectedModelSettings` and `IntegrationsSettings` from `src/config/mod.rs` only if they are needed to construct public `Settings` values in integration tests or downstream-visible examples. Do not preserve duplicate top-level Rust fields solely for compatibility; legacy compatibility belongs at JSON deserialization boundary.

## Task 1: Introduce normalized settings structs

### What

In `src/config/settings.rs`, replace moved top-level fields with nested typed structs:

- `SelectedModelSettings { provider: Option<String>, model: Option<String>, thinking_level: Option<ThinkingLevel>, extra }`
- `IntegrationsSettings { herdr: HerdrSettings, extra }`
- Extend `SkillsSettings` with `disabled: Vec<String>` alongside `additional_paths`.

Add custom deserialization or a narrow intermediate `SettingsWire` so legacy top-level fields still populate canonical structs. Add serialization that writes canonical fields only.

### Where

- `src/config/settings.rs`
- `src/config/mod.rs` exports
- `tests/foundation.rs`

### Why

Moves related persisted settings together while keeping typed config and public integration coverage aligned.

### Acceptance Criteria

- `{}` deserializes to current defaults.
- Canonical schema deserializes into same effective values as old flat schema.
- Legacy flat schema deserializes into canonical `Settings` values.
- Canonical keys win when both canonical and legacy keys exist.
- `serde_json::to_value(Settings::default())` omits default nested groups.
- Unknown nested fields under `selected_model`, `integrations`, `integrations.herdr`, `skills`, and `tui` survive helper-driven settings writes.
- `tests/foundation.rs` compiles against final public settings surface.

### Guardrails

- Do not add credential fields to `Settings`.
- Do not move `MC_HOME` into settings.
- Do not keep duplicate public runtime state fields unless required by tests.
- Keep `HerdrSettings`, `SkillsSettings`, `TuiSettings`, `CompactionSettings`, and `SessionTitleSettings` unknown-field behavior where it exists.
- Add `#[serde(default, flatten)] extra: BTreeMap<String, serde_json::Value>` to new nested groups unless an explicit test proves dropping future nested keys is intended.

### Verification

- Add focused tests in `src/config/settings.rs` for canonical, legacy, conflict, default, serialization, and nested unknown-field preservation behavior.
- Run `cargo test settings`.
- Run `cargo test --test foundation`.

## Task 2: Update effective config and persistence helpers

### What

Point all settings resolution and persistence helpers at normalized fields:

- `EffectiveConfig::from_loaded_settings`: read `settings.selected_model.provider/model/thinking_level`.
- `load_effective_provider_selection`: read custom providers plus normalized thinking setting.
- `set_selected_model`: write `selected_model.provider` and `selected_model.model` without disturbing `selected_model.thinking_level`.
- `set_thinking_level`: write `selected_model.thinking_level`.
- `disabled_skill_names_from_settings` and `set_skill_disabled`: use `settings.skills.disabled`.
- Herdr caller paths: use `settings.integrations.herdr`.
- `update_settings_preserving_unknown_top_level_fields`: insert/remove canonical groups and remove moved legacy top-level keys during any canonical write.

### Where

- `src/config/mod.rs`
- `src/config/settings.rs`
- `src/model_catalog.rs` tests expecting saved provider/model
- `src/agent/runner.rs`
- `src/cli/mod.rs`
- `src/tui/mod.rs`
- `src/profile_harness.rs` if direct field reads remain

### Why

Maintains existing CLI/env/runtime behavior while changing durable JSON organization.

### Acceptance Criteria

- CLI/env precedence remains CLI > env > `selected_model` > defaults.
- `/model` persists `selected_model.provider/model` and preserves unrelated fields.
- Thinking picker persists `selected_model.thinking_level`.
- `/skills` disable/enable persists `skills.disabled`.
- Herdr opt-in still requires settings + `HERDR_ENV=1` + `HERDR_PANE_ID`.
- Unknown unrelated top-level fields survive settings updates.
- Unknown fields nested under canonical `selected_model`, `integrations`, and `skills` survive settings updates.
- Old moved top-level keys are removed on canonical writes, not duplicated.

### Guardrails

- Do not read or write `auth.json` differently.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
- Do not change compaction/session-title provider/model semantics.
- Do not change active model for current process except existing `/model` and TUI thinking behavior.

### Verification

- `cargo test config::tests::config_precedence`
- `cargo test model_catalog_switch`
- `cargo test thinking_level`
- `cargo test disabled_skill`
- `cargo test herdr`

## Task 3: Update tests that assert persisted JSON shape

### What

Adjust tests from flat key assertions to canonical key assertions. Add legacy-read and canonical-write regressions.

### Where

- `src/config/mod.rs` test module
- `src/config/settings.rs` test module
- `src/model_catalog.rs` tests around `switch_model`
- `src/shell/mod.rs::model_builtin_switches_*`
- `src/tui/mod.rs::tui_direct_model_switch_*`
- `src/profile_harness.rs` direct settings reads
- `tests/foundation.rs`

### Why

Existing tests encode old schema. Updated tests prove normalized shape and prevent behavior drift.

### Acceptance Criteria

- Tests check `value["selected_model"]["provider"]`, `value["selected_model"]["model"]`, and `value["selected_model"]["thinking_level"]` where relevant.
- Tests check `value["skills"]["disabled"]` for disabled skills.
- Tests check `value["integrations"]["herdr"]` for Herdr.
- Legacy fixture tests prove old flat config still loads.
- Canonical write tests prove old flat keys are absent after helper-driven writes.
- Nested unknown-field tests prove `selected_model.future`, `integrations.future`, `integrations.herdr.future`, and `skills.future` survive unrelated helper writes.

### Guardrails

- Do not update tests by loosening assertions until regressions become invisible.
- Do not add network/provider-live tests.
- Keep env-mutating tests under existing `ENV_LOCK` pattern.

### Verification

- `cargo test model_catalog_switch`
- `cargo test shell::tests::model_builtin_switches`
- `cargo test tui_direct_model_switch`
- `cargo test settings`

## Task 4: Update docs and example config

### What

Update user-facing config examples and schema text to the canonical keys. Mention legacy flat keys are read but canonical writes use the normalized layout.

### Where

- `README.md`
- `docs/features/configuration.md`
- `docs/adr/0035-normalize-settings-json-schema-keys.md` if implementation details differ from planned canonical keys
- `config/example.settings.json`
- Relevant ADR/PRD references only if exact key names in accepted docs need clarification links; do not rewrite governance history.
- `scripts/profile_cpu.py` fixture settings JSON if it still writes flat provider/model.

### Why

Prevents users copying stale config shape and documents migration behavior without changing auth boundaries.

### Acceptance Criteria

- Example JSON uses `selected_model`, `skills.disabled`, and `integrations.herdr`.
- Configuration table maps `MC_PROVIDER` and `MC_MODEL` to `selected_model.provider/model`.
- Thinking level docs map to `selected_model.thinking_level`.
- Herdr docs map to `integrations.herdr.enabled`.
- Skill disable docs map to `skills.disabled`.
- No examples include API keys, OAuth tokens, bearer headers, account ids, or credential bodies.

### Guardrails

- Do not document `auth.json` secrets inside `settings.json` examples.
- Do not change release/version instructions.
- Do not claim automatic file migration on read if implementation only canonicalizes on write.

### Verification

- `python3 -m json.tool config/example.settings.json >/dev/null`
- Manual readback of README and `docs/features/configuration.md` normalized key mentions.

## Task 5: Remove stale schema code and verify

### What

After implementation, remove dead imports, dead struct fields, stale helper variables, and old test fixtures that only exist for flat keys. Re-run focused checks, then broad Rust checks.

### Where

- `src/config/**`
- `src/model_catalog.rs`
- `src/shell/mod.rs`
- `src/tui/mod.rs`
- `src/agent/runner.rs`
- `src/profile_harness.rs`
- `README.md`
- `docs/features/configuration.md`
- `config/example.settings.json`

### Why

Prevents a half-normalized schema where old and new keys both remain authoritative.

### Acceptance Criteria

- `rg -n 'settings\.(provider|model|thinking_level|herdr|disabled_skills)|object\.insert\("(provider|model|thinking_level|herdr|disabled_skills)"\)|"disabled_skills"|"thinking_level"|"herdr"' src README.md docs/features/configuration.md config/example.settings.json` has only intentional legacy-read tests/docs or new nested-key references.
- No unused imports/fields remain.
- Focused and broad checks pass.

### Guardrails

- Do not remove legacy-read tests.
- Do not delete unrelated historical docs under `docs/plans/**` just because they mention old keys.
- Do not alter session JSONL or auth formats.

### Verification Commands

Run in this order:

```sh
cargo test settings
cargo test config::tests::config_precedence
cargo test model_catalog_switch
cargo test shell::tests::model_builtin_switches
cargo test tui_direct_model_switch
cargo test disabled_skill
cargo test thinking_level
cargo test herdr
cargo test --test foundation
python3 -m json.tool config/example.settings.json >/dev/null
cargo fmt --check
cargo test
cargo check
```

## Risks / Unknowns

- **Observed:** `Settings` is a public type used in `tests/foundation.rs`; this plan treats the nested Rust settings surface as intentional and requires public integration coverage.
- **Observed:** `update_settings_preserving_unknown_top_level_fields` must be carefully updated or moved legacy keys may survive next to canonical keys.
- **Observed:** New nested groups can accidentally drop future nested keys unless `flatten extra` and tests are added.
- **Observed:** `compaction` and `session_titles` also contain provider/model but represent different model roles; moving them into `selected_model` would break semantics.
- **Inferred:** Canonical-on-write is enough migration; automatic rewrite on read would surprise users and risk unnecessary file churn.
- **Unknown:** Whether release semver checks require version/release-note follow-up for public `Settings` field movement; implementation should report that separately if CI includes semver validation.
