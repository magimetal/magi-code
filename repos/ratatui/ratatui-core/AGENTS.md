<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# ratatui-core

Read [`../AGENTS.md`](../AGENTS.md) first.

## OVERVIEW
`ratatui-core` is the no_std foundation for Ratatui. It owns buffers, layout, text, styles, terminal
rendering, backend contracts, and the `Widget`/`StatefulWidget` traits used by other crates.

## STRUCTURE
- `src/backend/`: `Backend`, clear/cursor operations, `WindowSize`, and `TestBackend`.
- `src/buffer/`: `Buffer`, `Cell`, unicode cell width, and buffer diffing.
- `src/layout/`: `Rect`, `Layout`, constraints, positions, margins, and split/cache logic.
- `src/terminal/`: `Terminal`, `Frame`, `Viewport`, double buffers, resize, and draw pipeline.
- `src/text/`, `src/style/`, `src/symbols/`: text shaping, styles, colors, and terminal markers.
- `src/widgets/`: the core `Widget` and `StatefulWidget` contracts.

## WHERE TO LOOK
| Concern | Location | Notes |
|---------|----------|-------|
| Backend contract | `src/backend.rs` | `Backend`, `ClearType`, `WindowSize`, `TestBackend`. |
| Frame and lifecycle | `src/terminal.rs`, `src/terminal/` | Diff, viewport, cursor, and buffer ownership. |
| Layout semantics | `src/layout/` | Coordinate types and constraint solving. |
| Visible output | `src/buffer/`, `src/backend/test.rs` | Use buffer assertions for regressions. |
| Widget implementation boundary | `src/widgets/` | Traits only; built-in widgets live elsewhere. |

## CONVENTIONS
- Keep the default build `#![no_std]`; use `alloc` and gate `extern crate std` plus std-only paths
  behind the `std` feature. The `layout-cache` feature uses `critical-section` without std.
- `Backend` is the low-level contract for drawing cells, cursor state, clear operations, sizes, and
  flushing. `Terminal` owns frame diffing and viewport bookkeeping; process-wide raw mode belongs in
  the `ratatui` facade or an application.
- Core types and traits are the stable dependency target for third-party widget libraries. Preserve
  the workspace MSRV (`1.88.0`) and add API changes deliberately.
- Keep unicode width, truncation, layout, buffer, viewport, and cursor edge cases characterized by
  focused tests; `TestBackend` is the rendered-output oracle.

## ANTI-PATTERNS
- Do not add built-in widget policy, backend-specific escape handling, or application setup here.
- Do not import `std` in default no_std paths or bypass feature forwarding in `Cargo.toml`.
- Do not change buffer diff, coordinate, layout, or text-width semantics without observable-output
  coverage.
- Do not mutate terminal modes from `Terminal`; it owns rendering contracts, not process lifecycle.
- Do not add unsafe code; the workspace lint forbids it.
