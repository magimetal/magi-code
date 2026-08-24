<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# ratatui-termwiz

Read [`../AGENTS.md`](../AGENTS.md) first.

## OVERVIEW
`ratatui-termwiz` adapts Termwiz's buffered terminal to Ratatui's core `Backend` contract. It is a
specialized backend; normal applications should start with the `ratatui` facade.

## STRUCTURE
- `src/lib.rs`: `TermwizBackend`, terminal construction, conversions, and backend operations.
- `Cargo.toml`: Termwiz feature forwarding and docs configuration.

## WHERE TO LOOK
| Concern | Location |
|---------|----------|
| Backend drawing and buffered changes | `src/lib.rs`, `TermwizBackend::draw` |
| Terminal lifecycle | `src/lib.rs`, `TermwizBackend::new`, and owned Termwiz terminal types |
| Custom buffered terminal | `TermwizBackend::with_buffered_terminal` |
| Feature behavior | `Cargo.toml` |

## CONVENTIONS
- Implement and preserve `ratatui_core::backend::Backend`; keep Termwiz-specific translation inside
  this crate.
- `TermwizBackend::new` queries capabilities, creates an owned `BufferedTerminal<SystemTerminal>`, enables raw mode, and enters the alternate screen.
- `TermwizBackend` has no `Drop` implementation. Its owned `BufferedTerminal<SystemTerminal>` is dropped normally, and the contained `SystemTerminal` performs Termwiz's alternate-screen exit and terminal-mode cleanup.
- `with_buffered_terminal` accepts caller-preconfigured terminal state but transfers ownership of the `BufferedTerminal<SystemTerminal>` to the backend.
- Keep `pub use termwiz` stable for callers that need direct operations on the selected dependency.
- Preserve the distinction between queued `BufferedTerminal` changes and Ratatui's frame diffing.
- `serde`, `underline-color`, and `scrolling-regions` remain opt-in; default features are empty.

## ANTI-PATTERNS
- Do not duplicate terminal setup in the facade or in `draw`.
- Do not claim unsupported partial clear regions are implemented; the backend currently supports the
  full-screen clear path and reports errors for unsupported region variants.
- Do not bypass `BufferedTerminal` with arbitrary output that can desynchronize the frame diff.
- Do not add platform-specific behavior without checking the core backend contract and feature map.
