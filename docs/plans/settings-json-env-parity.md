# Settings JSON Environment Parity Implementation Plan

## Objective

Add `settings.json` support for every non-secret runtime option that is currently configurable via environment variables, using PRD-0010 and ADR-0008 as scope and precedence authority.

## Evidence Snapshot

- **Observed:** Root and source guidance read from `AGENTS.md` and `src/AGENTS.md`; governance guidance read from `docs/AGENTS.md`.
- **Observed:** PRD source: `docs/prd/0010-settings-json-parity-for-environment-configuration.md`.
- **Observed:** ADR source: `docs/adr/0008-settings-json-covers-non-secret-environment-configuration.md`.
- **Observed env reads in source:**
  - `src/config/mod.rs`: `MC_HOME`, `MC_PROVIDER`, `MC_MODEL`, `MC_API_KEY`, `OPENAI_API_KEY`.
  - `src/cli/interactive.rs`: `NO_COLOR`.
- **Observed docs mentions:** `README.md` documents `MC_HOME`, `MC_PROVIDER`, `MC_MODEL`, `MC_API_KEY`, `OPENAI_API_KEY`, and `NO_COLOR`.
- **Observed current settings schema:** `src/config/mod.rs::Settings` has `provider`, `model`, and `context` only.
- **Observed example file:** `config/example.settings.json` mirrors provider/model/context only.

## Env Var Classification Target

| Env var | Classification | Settings parity action | Rationale |
| --- | --- | --- | --- |
| `MC_PROVIDER` | Non-secret runtime option | Already covered by `settings.provider`; preserve behavior | Provider is durable preference; env overrides settings. |
| `MC_MODEL` | Non-secret runtime option | Already covered by `settings.model`; preserve behavior | Model is durable preference; env overrides settings. |
| `NO_COLOR` | Non-secret runtime option | Add typed settings equivalent, recommended field: `no_color: Option<bool>` | Controls classic interactive styling and line-editor choice; safe to persist; env presence must override settings. |
| `MC_HOME` | Bootstrap path selector | Exclude from settings | It determines where `settings.json` is found. Circularity is a feature request with a trapdoor. |
| `MC_API_KEY` | Secret credential | Exclude from settings | Credential; remains CLI/env/auth-only. |
| `OPENAI_API_KEY` | Secret credential | Exclude from settings | Credential; remains env/auth-only for `openai`. |

## Implementation Tasks

### 1. Confirm env inventory immediately before code changes

- **What:** Re-run the source and docs inventory and classify any newly discovered environment variables before modifying code.
- **References:** `src/`, `README.md`, `docs/prd/0010-settings-json-parity-for-environment-configuration.md`, `docs/adr/0008-settings-json-covers-non-secret-environment-configuration.md`.
- **Acceptance criteria:**
  - All runtime env reads are listed in implementation notes or review summary as already-covered, newly-covered, secret-excluded, bootstrap-excluded, or test/maintainer-only.
  - Any additional user-facing non-secret env var found after this plan gets a settings field or explicit documented exclusion.
- **Guardrails:**
  - Do not treat path display strings, provider constants, URLs, or test fixture text as env vars.
  - Do not expand scope to project-local settings or new providers.
- **Verification:**
  - `rg -n 'env::var|env::var_os|std::env|MC_|OPENAI_|NO_COLOR' src README.md tests config docs/prd/0010-settings-json-parity-for-environment-configuration.md docs/adr/0008-settings-json-covers-non-secret-environment-configuration.md`

### 2. Extend settings schema for non-secret output styling parity

- **What:** Add an optional settings field for the `NO_COLOR` behavior, recommended as `Settings { no_color: Option<bool>, ... }`, keeping absent-field compatibility.
- **References:** `src/config/mod.rs`, `src/output.rs`, `src/cli/interactive.rs`.
- **Acceptance criteria:**
  - Existing settings files without `no_color` deserialize unchanged.
  - `settings.no_color: true` disables color/unicode styling and disables the line editor when no `NO_COLOR` env override is present.
  - `settings.no_color: false` allows normal TTY rich mode when no `NO_COLOR` env override is present.
  - `NO_COLOR` env presence overrides `settings.no_color` and remains a boolean-presence convention.
- **Guardrails:**
  - Do not change `--print` output behavior; it should remain plain/script-safe.
  - Do not add secret-like fields to `Settings`.
  - Do not hide malformed JSON or unknown design issues with untyped `serde_json::Value` plumbing.
- **Verification:**
  - Add unit/integration tests proving `Settings` deserialization with absent and present `no_color`.
  - Add tests around the resolver/helper used by `src/cli/interactive.rs` for env-over-settings behavior.

### 3. Centralize effective non-secret runtime resolution without moving credentials into settings

- **What:** Add a small typed resolver/API so `src/cli/interactive.rs` can compute the effective `no_color` value from env/settings/default after `McPaths` and settings are available. Prefer adding the resolved non-secret field to `EffectiveConfig` or a narrow helper over scattering repeated `read_settings` calls.
- **References:** `src/config/mod.rs`, `src/cli/interactive.rs`.
- **Acceptance criteria:**
  - Existing precedence for provider/model remains CLI > env > settings > default.
  - New `no_color` precedence is env `NO_COLOR` presence > settings `no_color` > default `false`.
  - Credential resolution remains CLI/env/auth-only; no settings field is used for API keys, OAuth tokens, refresh tokens, or account ids.
  - `MC_HOME` remains resolved before settings are read and remains settings-excluded.
- **Guardrails:**
  - Do not change auth readiness rules or provider transport behavior.
  - Do not pass `MC_API_KEY`, `OPENAI_API_KEY`, or `--api-key` into `openai-codex`.
  - Avoid broad config refactors; keep the change bounded to env/settings parity.
- **Verification:**
  - Existing config precedence tests still pass.
  - New tests prove `NO_COLOR` env overrides both `settings.no_color: false` and `settings.no_color: true` as appropriate under presence semantics.

### 4. Apply effective `no_color` in classic interactive mode

- **What:** Replace the direct `env::var_os("NO_COLOR")` read in `src/cli/interactive.rs` with the resolved effective setting from config/helper.
- **References:** `src/cli/interactive.rs`, `src/output.rs`.
- **Acceptance criteria:**
  - Classic interactive mode uses the same effective `no_color` for `use_line_editor` and `output_mode`.
  - TTY + effective `no_color = true` selects plain styling/no line editor, matching current `NO_COLOR` behavior.
  - Non-TTY classic output remains plain regardless of setting.
- **Guardrails:**
  - Do not alter TUI launch constraints or TUI rendering policy unless a direct call site requires reading shared config for parity.
  - Do not alter shell command behavior unrelated to model/provider/settings persistence.
- **Verification:**
  - Add/adjust tests in `src/cli/interactive.rs` and/or `src/output.rs` for resolver-to-mode behavior.

### 5. Add regression coverage for parity and exclusions

- **What:** Extend tests to cover settings parity, precedence, and explicit secret/bootstrap exclusions.
- **References:** `tests/foundation.rs`, `src/config/mod.rs`, `src/cli/interactive.rs`, `config/example.settings.json`.
- **Acceptance criteria:**
  - `MC_PROVIDER`/`MC_MODEL` precedence tests continue to prove env overrides settings and CLI overrides env.
  - `settings.no_color` test proves durable parity for `NO_COLOR` when env is absent.
  - `NO_COLOR` env test proves env override above settings.
  - Secret exclusion tests prove `settings.json` values such as `api_key`, `openai_api_key`, OAuth `access`, `refresh`, and `accountId` are not used for credentials.
  - `MC_HOME` exclusion is covered by documentation and, if practical, a focused test proving paths are selected before any settings content can affect root.
- **Guardrails:**
  - Use the existing `ENV_LOCK` pattern around tests that mutate process env.
  - Do not put real credentials in fixtures; use placeholders like `settings-should-not-win`.
  - Do not add fragile tests that require an actual TTY.
- **Verification:**
  - `cargo test` after implementation.

### 6. Update user-facing docs and example settings

- **What:** Document the final parity matrix, precedence, and exclusions; update the example settings file with the new non-secret field.
- **References:** `README.md`, `config/example.settings.json`.
- **Acceptance criteria:**
  - README runtime configuration section lists precedence as CLI > env > settings for non-secret settings, with auth kept separate.
  - README includes a parity matrix for `MC_PROVIDER`, `MC_MODEL`, `NO_COLOR`, `MC_HOME`, `MC_API_KEY`, and `OPENAI_API_KEY`.
  - README states credentials and bootstrap path selection are excluded from `settings.json`.
  - `config/example.settings.json` remains valid JSON and includes only non-secret fields.
- **Guardrails:**
  - Do not add redacted credential fields to `settings.json` examples.
  - Do not imply `settings.json` can configure `MC_HOME`.
- **Verification:**
  - JSON validation for `config/example.settings.json`, e.g. `python3 -m json.tool config/example.settings.json >/dev/null`.
  - Manual README inspection for matrix completeness.

### 7. Update PRD/ADR lifecycle and cross-links as implementation work, not during planning

- **What:** Plan the implementation PR to update governance docs when code lands.
- **References:** `docs/prd/0010-settings-json-parity-for-environment-configuration.md`, `docs/prd/README.md`, `docs/adr/0008-settings-json-covers-non-secret-environment-configuration.md`, `docs/adr/README.md`.
- **Acceptance criteria:**
  - PRD-0010 `Status` moves from `Draft` to `Active` when implementation starts, then to `Completed` only after acceptance criteria are met.
  - PRD-0010 Technical Surface links ADR-0008 as the related ADR.
  - PRD README row status matches PRD body.
  - ADR-0008 related metadata/context links PRD-0010 if not already present.
- **Guardrails:**
  - Do not mark PRD completed before tests/docs/source ship.
  - Do not change ADR status unless a new decision supersedes it.
- **Verification:**
  - Re-read PRD and README rows after doc edits.

## Final Verification Commands

Run after implementation, in this order:

```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
python3 -m json.tool config/example.settings.json >/dev/null
```

## Risks and Open Questions

- **Observed:** `NO_COLOR` currently affects both styling and line-editor selection in `src/cli/interactive.rs`; the settings equivalent should preserve both effects unless implementation review accepts a narrower contract.
- **Inferred:** `no_color: Option<bool>` is the smallest compatible schema change. A broader `output_style` enum may be future-friendly, but would exceed the current parity scope.
- **Unknown:** Whether any env vars are added between this plan and implementation. The first task exists because entropy is punctual.
