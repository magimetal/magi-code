<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/config KNOWLEDGE BASE

## OVERVIEW
Configuration boundary for `MC_HOME`, `settings.json`, protected `auth.json`, provider readiness, hook settings, and custom-provider validation.

## WHERE TO LOOK
| Task | File | Notes |
|------|------|-------|
| Module facade | `mod.rs` | `EffectiveConfig` and crate-local exports. |
| Paths | `paths.rs` | Resolve `MC_HOME` before reading settings. |
| Settings | `settings.rs` | Schema, unknown-field preservation, tool/skill knobs. |
| Auth | `auth.rs` | Provider-keyed credentials, protected writes, readiness. |
| Hooks | `hooks.rs` | Definitions, phases, limits, failure policies. |
| Custom providers | `custom_provider_config.rs` | IDs, endpoint, env-var, model validation. |

## CONVENTIONS
- `settings.json` is non-secret. Keep API keys and OAuth tokens out of settings models, schemas, examples, and fixtures.
- `auth.json` and MCP token files use owner-only permissions, symlink rejection, locks, and `atomic_write_with_permissions`.
- Read paths after `MC_HOME` resolution; do not add a settings-file `mc_home` fallback.
- Partial settings mutations preserve unknown top-level fields. Settings writes use mutex + cross-process lock + atomic write.
- Auth writes use mutex + cross-process lock + atomic write with `0600` permissions.
- Provider readiness is explicit: Codex OAuth, Anthropic API key, custom named env var, or custom no-auth mode. CLI provider/model overrides env, then selected model.

## ANTI-PATTERNS
- Do not route global or Codex credentials into Anthropic/custom transports; custom keys come only from the configured env var.
- Do not deserialize credential-looking settings into active auth or expose secrets through `Debug`, errors, schemas, tests, or docs.
- Do not use plain writes, broad permissions, symlink targets, or unlocked read-modify-write paths.
- Do not accept secret-looking custom endpoint/userinfo/env-var/model values or legacy flat `api_key` as built-in auth.
- Do not permit `block` hook policy on post-phase hooks.
