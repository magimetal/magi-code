<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src/config KNOWLEDGE BASE

## OVERVIEW
Runtime configuration boundary. Resolves `MC_HOME`, settings/auth files, CLI/env precedence, provider credentials, custom providers, tool settings, hooks, disabled skills, thinking level, session-title settings, and selected primary agent.

## STRUCTURE
```text
src/config/
├── mod.rs                    # EffectiveConfig facade and public re-exports
├── settings.rs               # settings.json schema, unknown top-level preservation
├── auth.rs                   # auth.json schema, provider-keyed credentials
├── custom_provider_config.rs # provider id/base URL/env-var validation
├── hooks.rs                  # hook settings schema and validation
└── paths.rs                  # McPaths and runtime directory creation
```

## WHERE TO LOOK
| Need | Start Here | Contract |
|------|------------|----------|
| Effective runtime config | `mod.rs` | CLI overrides > env > settings; auth resolved separately. |
| Settings mutation | `settings.rs` | Preserve unknown top-level fields; use atomic writes. |
| Auth read/write/logout | `auth.rs` | Provider-keyed `auth.json`; Unix owner-only, no symlink reads. |
| Custom providers | `custom_provider_config.rs` | API root must end in `/v1`; localhost-only plain HTTP; env var name stores no secret. |
| Tool/hook settings | `settings.rs`, `hooks.rs` | Defaults are safe/inert; validation rejects bad bounds and after-hook `block`. |
| Runtime paths | `paths.rs` | `MC_HOME` picks root before settings are read. |

## CONVENTIONS
- `settings.json` stores non-secret configuration only; credentials belong in `auth.json` or provider-specific env vars.
- `openai-codex` readiness requires OAuth credential with access token and account id path; API-key overrides are not accepted for it.
- Custom providers read only configured `api_key_env_var`; no fallback to `OPENAI_API_KEY`, `MC_API_KEY`, or CLI key when provider metadata says otherwise.
- Settings updates must preserve unknown top-level fields unless intentionally removing a known managed field.
- Add/adjust config tests when changing precedence, defaults, validation, serialization, or auth safety.

## ANTI-PATTERNS
- Do not place secret values, bearer headers, account ids, OAuth bodies, or copied auth output in settings examples/tests/docs.
- Do not parse credential-shaped fields from `settings.json` as auth.
- Do not relax `auth.json` owner-only or symlink checks.
- Do not add global auth fallback for custom providers.
- Do not make config code run provider transport or UI behavior.
