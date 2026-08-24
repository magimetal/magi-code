<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# ratatui-widgets

Read [`../AGENTS.md`](../AGENTS.md) first.

## OVERVIEW
`ratatui-widgets` owns Ratatui's built-in widgets while depending on the contracts in
`ratatui-core`. The `ratatui` facade re-exports this public surface for application authors.

## STRUCTURE
- Top-level modules implement `Block`, `Paragraph`, `List`, `Table`, `Chart`, gauges, tabs,
  scrollbars, logos, and small utility widgets.
- `src/block/`, `src/list/`, `src/table/`, and `src/barchart/`: split modules for complex widgets and their state/rendering.
- `src/canvas.rs` plus `src/canvas/`: coordinate-based drawing and shapes; see the child guide.
- `examples/`: minimal copy-pastable widget snippets; `tests/block/`: merge-output fixtures.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add or change a widget | matching module under `src/` | Render through core widget traits. |
| Change selection/scroll state | `src/list/state.rs`, `src/table/state.rs` | State belongs to the caller and is updated by stateful rendering. |
| Change block composition | `src/block.rs`, `tests/block/` | Review border merge and title output. |
| Change canvas behavior | `src/canvas.rs`, `src/canvas/` | Preserve coordinate and marker rules. |
| Update a widget example | `examples/`, `examples/README.md` | Run with the package-specific example command. |
| Update crate README | `src/lib.rs` | Regenerate with `cargo xtask readme`; never edit generated sections. |

## CONVENTIONS
- Keep the default `all-widgets` feature useful; dependency-adding `calendar` stays feature-gated.
  Respect `std`, `serde`, and unstable rendered-line-info boundaries.
- Built-in widgets depend on `ratatui-core` for `Widget`, `StatefulWidget`, `Buffer`, layout, text,
  and style. Do not move foundational contracts into this crate.
- Keep state ownership explicit. Stateful widgets may update their supplied state during rendering;
  ordinary render code should not mutate unrelated application state.
- Document public widget builders and options. Assert visible buffer output and update block fixtures
  only for intentional behavior changes.
- Widget examples stay small and independent; run with the package example command:
  `cargo run -p ratatui-widgets --example <name>`.

## ANTI-PATTERNS
- Do not duplicate core layout, text, buffer, or backend contracts here.
- Do not add optional dependencies without a feature gate or make unstable APIs appear stable.
- Do not rewrite widget examples into a shared abstraction.
- Do not update `tests/block/` fixtures blindly; compare the intended rendered behavior first.
- Do not hand-edit `README.md`; edit `src/lib.rs` and regenerate it.
