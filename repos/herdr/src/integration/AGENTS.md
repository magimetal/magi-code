<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/integration

## OVERVIEW
Installs and updates agent hooks, plugins, and extensions that report Herdr state or native session identity.

## STRUCTURE
- `mod.rs`: supported integration registry, install paths, embedded assets, version markers, and install/update/remove logic.
- `assets/`: checked-in shell, PowerShell, JavaScript, TypeScript, YAML, and Python payloads organized by agent.
- Integration constants distinguish native session restore, semantic state reporting, and both.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add an agent integration | `mod.rs`, `assets/<agent>/` | Define install paths, supported events, version, and platform asset selection. |
| Change an installed hook | `assets/<agent>/` | Preserve the JSON/socket contract and update the integration version deliberately. |
| Change config merging | `mod.rs` | Keep unrelated user configuration and existing hooks intact. |
| Check migration behavior | `mod.rs` tests | Exercise install/update/remove and marker migration with focused integration tests. |

## CONVENTIONS
- Assets are embedded with `include_str!`; runtime installation writes the selected platform variant.
- `HERDR_INTEGRATION_VERSION` markers are migration versions relative to the latest release, not commit counters.
- Hook/plugin state is reported through the local API and must retain source, agent, state, metadata, and session identity semantics.
- Platform-specific shell/PowerShell selection is compile-gated where the source path differs.
- Update version markers once per release cycle when an integration changes repeatedly on `master`.

## ANTI-PATTERNS (THIS PROJECT)
- Do not log or fixture credentials, tokens, or full agent payloads containing secrets.
- Do not replace an installed config block without preserving unrelated user settings.
- Do not bump a marker as a per-commit counter or leave an asset marker inconsistent with its constant.
- Do not confuse native resume identity with semantic working/blocked state.
