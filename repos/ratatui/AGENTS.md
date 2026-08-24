<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.MD (if present)

# PROJECT KNOWLEDGE BASE

## OVERVIEW
Ratatui 0.30 is a Rust 2024 workspace for terminal user interfaces. The `ratatui` facade is the
application entry point; core rendering, built-in widgets, backends, macros, examples, and the
private task runner live in separate workspace packages.

## STRUCTURE
```text
ratatui/
├── ratatui/             # application facade, setup, and public re-exports
├── ratatui-core/        # no_std rendering types, layout, text, style, and contracts
├── ratatui-widgets/     # no_std built-in widgets and widget examples
├── ratatui-crossterm/   # Crossterm backend with version-selecting features
├── ratatui-termion/     # Unix Termion backend
├── ratatui-termwiz/     # Termwiz buffered-terminal backend
├── ratatui-macros/      # declarative text, layout, and table macros
├── examples/            # isolated application and concept packages
└── xtask/               # private cargo-xtask command runner
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Application API and lifecycle | `ratatui/src/` | Facade, re-exports, and Crossterm setup. |
| Core rendering contracts | `ratatui-core/src/` | Backend, buffer, layout, terminal, text, widgets. |
| Built-in widgets | `ratatui-widgets/src/` | See its child guide and the canvas guide. |
| Backend translation | `ratatui-crossterm/src/`, `ratatui-termion/src/`, `ratatui-termwiz/src/` | Each implements core `Backend`. |
| Macro grammar | `ratatui-macros/src/` and `ratatui-macros/tests/` | Declarative expansion and UI diagnostics. |
| Applications and patterns | `examples/` | Each package remains readable on its own. |
| Workspace task behavior | `xtask/src/commands.rs` | Command routing and feature matrices. |

## CONVENTIONS
- Workspace metadata fixes edition 2024 and MSRV/Rust version `1.88.0`; keep public crates within
  that floor unless the workspace policy changes deliberately.
- `ratatui` owns the application facade and re-exports core, widgets, selected backends, and macros.
  Put foundational ownership in `ratatui-core`, not in the facade.
- `ratatui-core`, `ratatui-widgets`, and `ratatui-macros` are `no_std` crates using `alloc`; keep
  `std`-only behavior behind their feature boundaries. Backend crates are `std` integrations.
- Treat core traits, facade paths, backend feature names, and macro grammar as public API surfaces.
  Preserve MSRV and migration paths when changing them.
- Keep rendered behavior covered by focused buffer assertions; use `Stylize` shorthand for styles.

## DOCUMENTATION
- Edit each generated crate's rustdoc in its `src/lib.rs`, not generated README sections. `cargo xtask readme` updates
  core, backend, macro, and widget READMEs; the main workspace `README.md` is hand-crafted.
- `cargo xtask docs` runs the docs.rs-style matrix with nightly tooling. Keep feature-gated docs
  aligned with the corresponding `Cargo.toml` features.

## ANTI-PATTERNS (THIS PROJECT)
- Do not put widget, layout, buffer, or backend ownership in the wrong crate.
- Do not bypass `no_std` or feature gates, add `unsafe`, or assume an arbitrary backend dependency.
- Do not edit generated crate READMEs directly or turn examples into a shared application framework.
- Do not break public APIs, MSRV, backend matrices, or macro diagnostics without an explicit path.

## COMMANDS
```bash
cargo xtask ci
cargo xtask build
cargo xtask check --all-features
cargo xtask test
cargo xtask test-libs
cargo xtask test-docs
cargo xtask check-backend crossterm
cargo xtask test-backend crossterm
cargo xtask readme --check
cargo xtask format --check
cargo xtask clippy
cargo xtask docs
cargo xtask hack
```

## NOTES
- `ratatui-termion` is Unix-only in normal workspace defaults; Windows checks exclude it.
- `ratatui-crossterm` carries both supported Crossterm feature versions (`0.28` and `0.29`).
- Read the nearest crate guide before changing ownership, feature wiring, generated docs, or examples.
