<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/rendering KNOWLEDGE BASE

## OVERVIEW
Shared terminal/text projection helpers for markdown, code, diff, line wrapping, and display roles. This layer formats normalized local data; it does not own TUI state or provider protocol.

## STRUCTURE
```text
src/rendering/
├── mod.rs       # rendering facade and shared display types
├── markup.rs    # markdown/text role projection
├── highlight.rs # code language/style helpers
└── diff.rs      # generic diff display projection
```

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Display roles | `mod.rs`, `markup.rs` | Shared spans/lines and markdown handling. |
| Code | `highlight.rs` | Language-aware display styling. |
| Diff | `diff.rs` | Generic diff lines; activity owns contextual placement. |

## CONVENTIONS
- Keep rendering deterministic, bounded, and independent of terminal backend state. Preserve semantic roles for markdown, code, and diff.
- Sanitize/redact text before terminal/TUI display; keep raw provider/tool/session data out of shared display structures where possible.
- Reuse these helpers from CLI/TUI renderers instead of duplicating wrapping, role mapping, or diff styling.
- Zero/tiny available widths must produce safe output rather than panic; use saturating width/line arithmetic.

## ANTI-PATTERNS
- Do not call providers, tools, session/config writers, workers, or reducers from rendering helpers.
- Do not render control sequences, credentials, bearer data, auth codes, or unredacted sensitive URLs.
- Do not make generic diff formatting imply a durable patch or mutate workspace files.
