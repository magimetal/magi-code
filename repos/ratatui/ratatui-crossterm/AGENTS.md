<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# ratatui-crossterm

Read [`../AGENTS.md`](../AGENTS.md) first.

## OVERVIEW
`ratatui-crossterm` implements the core `Backend` contract with Crossterm. Most applications use the
`ratatui` facade; this crate owns direct backend dependencies and version selection.

## STRUCTURE
- `src/lib.rs`: `CrosstermBackend`, conversions, selected-crate re-export, and drawing operations.
- `Cargo.toml`: Crossterm 0.28/0.29 feature matrix plus optional backend behavior.

## WHERE TO LOOK
| Concern | Location |
|---------|----------|
| Cell, cursor, clear, and size translation | `src/lib.rs`, `impl Backend for CrosstermBackend` |
| Selected Crossterm API | `ratatui_crossterm::crossterm` re-export in `src/lib.rs` |
| Version and optional behavior | `Cargo.toml` features |
| Conversion regressions | inline tests in `src/lib.rs` |

## CONVENTIONS
- Enable `crossterm_0_28` or `crossterm_0_29`; if both are enabled, the higher version wins. The
  default is `crossterm_0_29` plus `underline-color`.
- Use `ratatui_crossterm::crossterm` for direct Crossterm calls so downstream types match the
  selected backend version. Keep `serde`, `scrolling-regions`, and writer access feature-gated.
- The backend writes and flushes commands but does not enter raw mode or the alternate screen;
  application setup and restoration belong to the owning lifecycle.
- Keep support for the two supported Crossterm versions synchronized with feature docs and xtask
  matrix checks.

## ANTI-PATTERNS
- Do not import an independently selected Crossterm type when the crate re-export is available.
- Do not remove a supported version, change precedence, or alter escape output without matrix and
  conversion coverage.
- Do not make `CrosstermBackend` silently own raw mode, alternate-screen, or panic cleanup.
