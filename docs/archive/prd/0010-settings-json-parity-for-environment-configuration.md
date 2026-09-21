# PRD-0010: Settings JSON Parity for Environment Configuration

- **Status:** Completed
- **Date:** 2026-05-16
- **Author:** magimetal
- **Related:** README.md runtime configuration; src/config/mod.rs; src/cli/interactive.rs; ADR-0008
- **Supersedes:** —

## Problem Statement

Users can currently configure some runtime behavior through `~/.mc/settings.json`, but not every non-secret runtime option that is managed by environment variables has a settings-file equivalent. This creates two configuration paths with different capabilities: durable user preferences live in `settings.json`, while several runtime toggles require shell exports or wrapper scripts.

The product goal is to make every eligible environment-variable-managed runtime option configurable through `settings.json`, while preserving CLI/env precedence and keeping credentials, tokens, and other secrets out of `settings.json` unless they already belong in `auth.json`.

## User Stories

- As a CLI user, I want durable non-secret runtime preferences in `~/.mc/settings.json` so that I do not need shell-specific environment exports for normal use.
- As a user who switches between projects or machines, I want `settings.json` to cover the same non-secret behavior as environment variables so that configuration is inspectable and portable.
- As a maintainer, I want a documented parity rule so future environment-variable runtime options either get a settings field or an explicit exclusion.
- As a security-conscious user, I want secret/auth environment variables to remain excluded from `settings.json` parity so credentials stay in CLI process overrides or `~/.mc/auth.json`.

## Scope

### In Scope

- Discover all user-facing environment variables that control runtime behavior in current source and docs.
- Add `settings.json` equivalents for non-secret runtime options that are eligible for durable configuration.
- Preserve existing precedence semantics: CLI flags remain highest, environment variables override settings, and settings override runtime defaults.
- Keep existing settings support for `provider`, `model`, and `context` intact.
- Cover at least the currently observed non-secret runtime env surface:
  - `MC_PROVIDER` → existing `settings.provider` parity.
  - `MC_MODEL` → existing `settings.model` parity.
  - `NO_COLOR` → new settings-file equivalent for classic interactive output styling behavior, if implementation confirms no stronger terminal policy conflict.
- Explicitly document environment variables that are excluded from settings parity and why:
  - `MC_HOME`, because it selects the runtime directory before `settings.json` can be located.
  - `MC_API_KEY` and `OPENAI_API_KEY`, because they are credentials and belong in process env/CLI overrides or `~/.mc/auth.json`, not `settings.json`.
- Update user-facing configuration documentation with the final parity matrix and precedence rules.
- Add regression coverage for each included settings/env parity rule and each explicit exclusion that affects config resolution.

### Out of Scope

- Storing API keys, OAuth access tokens, refresh tokens, account ids, or any other secret/auth material in `settings.json`.
- Replacing or weakening `~/.mc/auth.json` provider-keyed credential behavior.
- Making `MC_HOME` configurable from `settings.json`; this is impossible at startup without first knowing where `settings.json` is.
- Changing provider transport behavior, auth readiness rules, or supported provider list.
- Changing CLI flag names or removing existing environment variable support.
- Implementing project-local settings files beyond the existing user-level `~/.mc/settings.json` behavior.
- Treating test-only or maintainer-only environment variables as user-facing runtime configuration unless implementation discovers they are documented for normal users.

## Acceptance Criteria

- [x] The implementation includes an inventory of all environment variables read by runtime code and classifies each as: settings parity already exists, settings parity added, or explicitly excluded with rationale.
- [x] Every non-secret user-facing runtime environment option that can be resolved after `McPaths` is known has a documented `settings.json` field with the same effective behavior when no higher-precedence CLI/env override is present.
- [x] `MC_PROVIDER` and `MC_MODEL` continue to behave as environment overrides above `settings.provider` and `settings.model`.
- [x] `NO_COLOR` behavior has either a tested `settings.json` equivalent or a documented exclusion accepted during implementation review; if included, env `NO_COLOR` overrides the settings value.
- [x] `MC_API_KEY` and `OPENAI_API_KEY` are not accepted from `settings.json`; credentials remain supported only through CLI/process env overrides or `~/.mc/auth.json`.
- [x] `MC_HOME` remains environment-only and is documented as a bootstrap path selector that cannot be configured from the settings file it locates.
- [x] README configuration documentation includes a parity matrix for environment variables, settings fields, auth fields, precedence, and exclusions.
- [x] Automated tests cover effective config precedence for added settings fields and prove secret exclusions are not deserialized or honored from `settings.json`.
- [x] Existing provider/model/context settings behavior and auth resolution tests continue to pass.

## Technical Surface

- **src/config/mod.rs:** `Settings` schema, settings read/write behavior, effective configuration precedence, auth exclusion tests.
- **src/cli/interactive.rs:** classic interactive `NO_COLOR` styling and line-editor selection policy if a settings equivalent is added.
- **README.md:** runtime configuration section, example `settings.json`, precedence rules, and env/settings/auth parity matrix.
- **docs/prd:** PRD lifecycle and index entry.
- **Related ADRs:** [ADR-0008: Settings JSON Covers Non-Secret Environment Configuration](../adr/0008-settings-json-covers-non-secret-environment-configuration.md)

## UX Notes

`settings.json` should remain hand-editable and safe to share after redaction checks. Field names should be clear, stable, and aligned with existing JSON style. Documentation examples must use placeholder values only and must not include real API keys, OAuth tokens, refresh tokens, account ids, or terminal auth output.

The effective precedence should be easy to explain:

1. CLI flags and slash-command mutations where applicable.
2. Environment variables for process-local overrides.
3. `~/.mc/settings.json` for durable non-secret preferences.
4. `~/.mc/auth.json` for durable credentials only.
5. Runtime defaults.

## Open Questions

- Should the `NO_COLOR` settings equivalent be a direct boolean such as `no_color`, or should it be a more general output style preference that can also represent future plain/rich/unicode choices?
- Are there currently undocumented runtime environment variables outside `src/config/mod.rs` and `src/cli/interactive.rs` that should be treated as user-facing rather than test/maintainer-only controls?
- Should future environment-variable additions require a PRD/README update when they intentionally do not have settings parity?

## Revision History

- 2026-05-16: Completed after implementation and acceptance criteria verification; settings parity now covers non-secret runtime configuration while keeping credentials and `MC_HOME` excluded.
- 2026-05-16: Activated for implementation and linked ADR-0008 as the governing configuration-source decision.
- 2026-05-16: Draft created
