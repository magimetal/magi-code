# src/config agent guide

## Overview

Configuration owns `MC_HOME` resolution, global/project settings, protected auth, provider readiness, hooks, and custom-provider validation.

## Where to look

| Need | Path | Signal |
| --- | --- | --- |
| Module boundary | `mod.rs` | `EffectiveConfig` and config-facing exports. |
| Paths and storage | `paths.rs`, `settings_storage.rs` | Resolve `MC_HOME`; lock, merge, and atomically write settings. |
| Settings facade | `settings.rs` | Re-exports the schema and mutations implemented under `settings/`. |
| Settings schema | `settings/core.rs`, `agent.rs`, `providers.rs`, `services.rs`, `tools.rs` | Public models and defaults for agent, provider, service, and tool settings. |
| Settings behavior | `settings/persistence.rs`, `mutations.rs`, `validation.rs`, `wire.rs` | Scoped writes, unknown-field preservation, validation, compatibility wire format, and schema. |
| Credentials | `auth.rs` | Provider-keyed credentials, protected writes, and readiness. |
| Hooks/providers | `hooks.rs`, `custom_provider_config.rs` | Hook settings and custom-provider validation. |

## Local conventions

- `settings.rs` is the stable facade; keep implementation modules crate-private and preserve the public settings types and intentional re-exports.
- `settings.json` is non-secret. Keep credentials out of settings models, schemas, examples, errors, debug output, and fixtures.
- Resolve paths before reads. Global and project settings merge at the settings-storage boundary; `openai_codex.fast_mode` is global-only.
- Preserve unknown top-level fields during mutations. Settings and auth writes use mutexes, cross-process locks, atomic replacement, permissions, and symlink rejection.
- Provider readiness remains explicit: Codex OAuth, Anthropic API key, configured custom env var, or custom no-auth mode.
- Service login commits check the provider generation under auth locks; local logout advances that generation even for an absent record. Fresh login must not inherit a prior account's refresh token.
- Long-lived runtime preparation rereads Anthropic credentials so logout cannot leave a usable startup key cached; environment-backed credentials remain process-owned.

## Boundaries

- Do not route one provider's credentials into another transport or accept legacy/secret-looking values as built-in auth.
- Do not bypass validation, locking, atomic writes, or the global/project scope rules from a caller.
