<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/config

## OVERVIEW
TOML configuration model, paths, keybinding parsing, themes, sound, and diagnostics; the module root is `src/config.rs`.

## STRUCTURE
- `src/config.rs`: public config types, defaults, and cross-section validation.
- `io.rs`: config/state directories, env overrides, load, diagnostics, and save helpers.
- `model.rs`: deserialized model and loaded-config representation.
- `keybinds.rs`: prefix/direct bindings, indexed shortcuts, custom commands, and syntax parsing.
- `theme.rs`, `sound.rs`: palette and notification configuration.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add a setting | `src/config.rs`, `model.rs`, `src/main.rs` default text | Keep defaults, TOML parsing, diagnostics, and docs aligned. |
| Change key syntax | `keybinds.rs`, `src/app/input/` | Preserve explicit prefix/direct semantics and exact modifiers. |
| Change config paths | `io.rs` | Respect `XDG_*`, Windows directories, and `CONFIG_PATH_ENV_VAR`. |
| Change theme/audio settings | `theme.rs`, `sound.rs` | Reuse existing enum/diagnostic patterns. |

## CONVENTIONS
- Invalid configuration falls back to defaults with a diagnostic and a `tracing` warning.
- User-facing key syntax is explicit: prefix bindings and direct modified chords are distinct.
- Platform-specific paths and behavior belong behind compile-gated functions or `src/platform`.
- Changes to shipped settings need matching next-release docs; do not update stable docs for unreleased behavior.

## ANTI-PATTERNS (THIS PROJECT)
- Do not silently accept ambiguous key strings or broaden modifier matching.
- Do not scatter config-directory logic through app modules.
- Do not make a setting work only in the parser while omitting the generated default/config docs.
- Do not use `cfg!` for branches whose OS-specific code cannot compile on every target.
