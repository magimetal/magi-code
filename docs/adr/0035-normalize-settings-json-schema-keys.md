# ADR-0035: Normalize Settings JSON Schema Keys

- **Status:** Accepted
- **Date:** 2026-06-10
- **Decision Maker:** Magi Metal
- **Related:** [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [ADR-0019](0019-persist-selected-primary-agent-in-settings-json.md); [ADR-0022](0022-session-title-metadata-and-generation-boundary.md); [ADR-0030](0030-session-compaction-checkpoints.md); [ADR-0031](0031-custom-provider-endpoint-selection-config.md); [`src/config/settings.rs`](../../src/config/settings.rs); [`src/config/mod.rs`](../../src/config/mod.rs)
- **Supersedes:** None

## Context

`magi-code` stores durable non-secret preferences in `~/.mc/settings.json` under ADR-0008. The current schema has grown by accretion: active assistant provider and model are top-level `provider` and `model`; active reasoning effort is top-level `thinking_level`; Herdr integration settings are top-level `herdr`; disabled skills are top-level `disabled_skills` while other skill settings live under `skills`.

That layout works mechanically, but it mixes active assistant selection, integration settings, and skill settings at the top level. As settings grow, flat keys make ownership less obvious and make future writes harder to keep normalized without spreading one-off compatibility rules through config code.

This decision is limited to durable settings JSON key organization. It does not move auth secrets, change `MC_HOME`, change provider transport boundaries, or alter compaction/session-title provider-model semantics.

## Decision Drivers

- Group settings by ownership so users and code can distinguish assistant selection, integrations, and skills.
- Keep `settings.json` non-secret per ADR-0008; credentials remain in auth/env mechanisms only.
- Preserve existing user settings files by reading legacy flat keys.
- Make writes canonical so new files and edited files converge on one normalized schema.
- Avoid changing established compaction and session-title model-pair behavior.
- Keep `MC_HOME` environment-only because it selects the settings file location before settings can be read.

## Options Considered

### Option A: Keep flat top-level keys

- Pros: No schema movement; smallest immediate implementation.
- Cons: Continues mixing unrelated domains; keeps duplicated skill settings surfaces; makes future settings harder to organize and document.

### Option B: Normalize only new settings going forward

- Pros: Avoids migration work for existing keys; future fields can be grouped.
- Cons: Leaves active assistant, Herdr, and disabled skills as permanent exceptions; users still see two schemas in one file.

### Option C: Normalize current misplaced keys with legacy read compatibility

- Pros: Establishes a canonical grouped schema now; preserves existing settings; gives writers one target shape; keeps security and bootstrap boundaries intact.
- Cons: Requires compatibility parsing and tests for canonical-versus-legacy precedence.

## Decision

Chosen: **Normalize current misplaced keys with legacy read compatibility**.

The canonical `settings.json` schema moves these fields:

- active assistant provider/model/thinking level move under `selected_model`:
  - `provider` -> `selected_model.provider`
  - `model` -> `selected_model.model`
  - `thinking_level` -> `selected_model.thinking_level`
- Herdr settings move from `herdr` to `integrations.herdr`.
- disabled skills move from top-level `disabled_skills` to `skills.disabled`.

Existing nested settings keep their established semantics unless listed above. In particular, `session_titles.provider`/`session_titles.model` and `compaction.provider`/`compaction.model` remain unchanged because they are task-specific model pairs, not the active assistant selection.

Compatibility rules:

1. Load paths read both canonical nested keys and legacy flat keys.
2. If canonical and legacy values are both present for the same setting, canonical wins.
3. Write paths emit normalized canonical keys for the moved settings.
4. Write paths must not re-emit known legacy flat keys for `provider`, `model`, `thinking_level`, `herdr`, or `disabled_skills`.
5. Unknown unrelated settings remain preserved by the existing unknown-field preservation behavior where that behavior already applies.

Secrets remain outside `settings.json`. API keys, OAuth access tokens, refresh tokens, account ids, bearer headers, auth codes, and provider auth records stay in provider-keyed `auth.json`, CLI flags, or environment variables as already defined by auth ADRs and config code. `MC_HOME` remains environment-only.

## Consequences

- **Positive:** `settings.json` becomes easier to inspect: active model selection, integrations, and skills have clear namespaces.
- **Positive:** Existing installations keep loading because legacy flat keys remain accepted.
- **Positive:** New writes converge old files toward one canonical schema instead of extending flat-key drift.
- **Negative:** Config loading and persistence need temporary legacy compatibility logic.
- **Negative:** Documentation and tests must cover both legacy reads and canonical writes.
- **Follow-on constraints:** Future settings should be placed under the owning namespace instead of adding more top-level keys unless the setting is truly global.

## Implementation Impact

- **apps/api:** Not applicable; `magi-code` is a local CLI project, not an API service.
- **apps/web:** Not applicable; no web app is involved.
- **packages/shared:** Not applicable as named; the equivalent shared contract is the typed settings schema in `src/config/settings.rs` and effective config resolution in `src/config/mod.rs`.
- **packages/utils:** Not applicable as named; normalization belongs in config read/write helpers, not generic utilities.
- **Migration/ops:** No separate migration command is required. Existing `~/.mc/settings.json` files with legacy flat keys continue to load. Any settings write that touches these fields should emit canonical nested keys and remove the known legacy flat keys from the written JSON.

Expected source and documentation impact:

- `src/config/settings.rs`: add typed canonical containers for selected model and integrations; read legacy aliases for moved keys; make canonical fields win; write normalized keys.
- `src/config/mod.rs`: resolve active provider, model, and thinking level from `selected_model` while preserving CLI/env/settings/default precedence.
- Skill settings helpers: read legacy `disabled_skills` but write `skills.disabled` alongside existing `skills.additional_paths` behavior.
- Herdr settings helpers: read legacy `herdr` but write `integrations.herdr`.
- README/settings docs: document canonical examples, legacy-read compatibility, secret exclusions, `MC_HOME` environment-only behavior, and unchanged compaction/session-title provider-model pairs.

## Verification

- **Automated:** Settings deserialization tests prove canonical `selected_model`, `integrations.herdr`, and `skills.disabled` parse correctly.
- **Automated:** Legacy compatibility tests prove flat `provider`, `model`, `thinking_level`, `herdr`, and `disabled_skills` still load.
- **Automated:** Precedence tests prove canonical values beat legacy values when both are present, and CLI/env overrides still beat persisted active assistant selection.
- **Automated:** Persistence tests prove writes emit `selected_model`, `integrations.herdr`, and `skills.disabled` while omitting known legacy flat keys.
- **Automated:** Regression tests prove `compaction.provider`/`compaction.model` and `session_titles.provider`/`session_titles.model` are unchanged.
- **Automated:** Secret-boundary tests prove settings normalization does not read or write API keys, OAuth tokens, refresh tokens, account ids, auth codes, bearer headers, or provider auth records.
- **Manual:** In an isolated `MC_HOME`, load a legacy flat settings file, change active model, thinking level, Herdr, and disabled skills through supported flows, then inspect `settings.json` for canonical keys and no known legacy flat key re-emission.

## Notes

This ADR refines ADR-0008's durable non-secret settings boundary. It does not supersede ADR-0008 because the boundary remains the same: non-secret runtime preferences may live in settings; secrets and bootstrap path selection do not.

Do not normalize task-specific provider/model pairs into `selected_model`. Session titles and compaction intentionally name their own provider/model because those jobs may use models different from the active assistant.

## Status History

- 2026-06-10: Accepted
