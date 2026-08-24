<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# ratatui

Read [`../AGENTS.md`](../AGENTS.md) first.

## OVERVIEW
The `ratatui` crate is the application-facing facade for Ratatui 0.30. It supplies terminal setup,
`Terminal`/`Frame` access, built-in widgets, backend selection, and re-exports from the workspace.

## STRUCTURE
- `src/lib.rs`: crate features, facade re-exports, backend module, and top-level docs.
- `src/init.rs`: Crossterm-based `run`, `init`, `restore`, and viewport setup helpers.
- `src/widgets.rs`: public widget re-exports plus unstable `WidgetRef` traits.
- `src/prelude.rs`: compatibility prelude; do not expand it casually.
- `tests/`: facade, terminal, backend, widget, and serde integration coverage.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Change public re-exports | `src/lib.rs`, `src/widgets.rs` | Preserve facade paths and feature gates. |
| Change terminal lifecycle | `src/init.rs` | `run` owns setup and restore around the callback. |
| Change rendering contracts | `ratatui-core/src/terminal/` | Keep implementation in core, not the facade. |
| Change built-in widgets | `ratatui-widgets/src/` | This crate only exposes the facade surface. |
| Check public behavior | `tests/` | Prefer existing integration patterns and buffer assertions. |

## CONVENTIONS
- `src/lib.rs` is `#![no_std]`; `std` and terminal initialization are enabled through features.
- The default feature set selects Crossterm 0.29, all widgets, macros, layout caching, and
  underline color. Backend features are mutually intentional choices for applications.
- Re-export `ratatui-core`, `ratatui-widgets`, selected backends, and `ratatui-macros` rather than
  creating facade-only duplicates. `ratatui_crossterm::crossterm` remains the compatible direct path.
- `run`/`init`/`restore` own raw-mode, alternate-screen, and panic cleanup. Manual `Terminal` use is
  for custom backends or specialized lifecycle control.
- Experimental `WidgetRef`, rendered-line-info, and backend-writer APIs stay behind their feature
  gates and instability markers.
- The main crate uses the hand-crafted workspace `README.md`; generated crate READMEs are handled by
  `cargo xtask readme` for the other packages.

## ANTI-PATTERNS
- Do not break public facade or backend re-export paths while moving implementation between crates.
- Do not put core layout, buffer, or widget implementation in `ratatui/src/`.
- Do not bypass terminal restoration when changing initialization helpers.
- Do not enable a backend's dependencies without its feature gate or Windows condition.
- Do not stabilize experimental APIs by removing their feature and instability boundaries.
