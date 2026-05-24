<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.MD

# src/rendering KNOWLEDGE BASE

## OVERVIEW
Presentation-only terminal renderer. Converts Markdown, fenced code, diffs, and plain text into deterministic `DisplayLine`/`DisplaySpan` data for CLI/TUI consumers.

## WHERE TO LOOK
| Need | Start Here | Contract |
|------|------------|----------|
| Public rendering seam | `mod.rs` | `RenderInputKind`, `DisplayLine`, `DisplaySpan`, `DisplayRole`, `render`. |
| Markdown | `markup.rs` | Pulldown projection, fenced code, unclosed fence fallback. |
| Syntax highlighting | `highlight.rs` | Syntect-backed bounded highlighting with plain fallback. |
| Diff display | `diff.rs` | Added/removed/context line classification for tool/activity previews. |
| TUI consumers | `../tui/render_activity.rs`, `../tui/render_transcript.rs` | Display only; no runtime ownership. |

## CONVENTIONS
- Rendering must be deterministic and unit-testable; prefer small helpers inside existing modules.
- Enforce existing bounds: large code blocks fall back safely instead of blocking UI progress.
- Preserve role semantics; callers rely on `DisplayRole` for theme and diff coloring.
- User-visible rendering changes need matching tests and README updates when documented behavior changes.
- Keep plain-text projection stable for tests and non-TUI consumers.
- Redaction must happen before rendered text becomes user-visible metadata or transcript output.

## ANTI-PATTERNS
- Do not mutate session/provider/tool state from rendering code.
- Do not expose hidden reasoning, auth headers, API keys, OAuth tokens, account ids, bearer headers, or raw control sequences.
- Do not introduce a new rendering architecture for formatting cleanup.
- Do not make rendering depend on ratatui state; keep output reusable by CLI and TUI surfaces.
