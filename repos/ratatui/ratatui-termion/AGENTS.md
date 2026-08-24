<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# ratatui-termion

Read [`../AGENTS.md`](../AGENTS.md) first.

## OVERVIEW
`ratatui-termion` is the Unix-focused `Backend` implementation built on Termion. Applications
usually reach it through the `ratatui` facade's `termion` feature.

## STRUCTURE
- `src/lib.rs`: `TermionBackend`, Termion re-export, conversions, and `Backend` implementation.
- `Cargo.toml`: `serde`, `scrolling-regions`, and unstable writer feature boundaries.

## WHERE TO LOOK
| Concern | Location |
|---------|----------|
| Backend drawing and cursor operations | `src/lib.rs`, `TermionBackend` |
| Raw/alternate-screen writer setup | `TermionBackend` docs and Termion writer types |
| Feature behavior | `Cargo.toml` |
| Backend regressions | inline tests in `src/lib.rs` |

## CONVENTIONS
- Keep the implementation against `ratatui_core::backend::Backend`; the facade selects it only on
  non-Windows targets with the `termion` feature.
- `TermionBackend::new` receives a writer. Applications enter raw mode and the alternate screen on
  that writer; the backend does not enter those modes itself.
- Preserve the public `ratatui_termion::termion` re-export so direct Termion operations use the
  dependency selected by this crate.
- Keep `serde`, `scrolling-regions`, and `unstable-backend-writer` opt-in. The crate's default
  feature set is empty.

## ANTI-PATTERNS
- Do not make this backend cross-platform by moving Unix-only behavior into the facade.
- Do not change cursor coordinates, clear behavior, or escape output without focused backend tests.
- Do not write directly to the writer behind Ratatui's diffing assumptions unless the unstable
  writer contract is being changed deliberately.
- Do not remove the Termion re-export or silently add a second Termion dependency.
