# ADR-0009: Reusable Terminal Markdown and Syntax Highlighting

- **Status:** Accepted
- **Date:** 2026-05-17
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0004](../prd/0004-opt-in-mission-control-tui.md); [PRD-0011](../prd/0011-assistant-markdown-code-rendering.md); [ADR-0007](0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** None

## Context

Mission Control currently renders assistant transcript text and selected activity detail content primarily as plain wrapped text inside ratatui widgets. That is stable, but it leaves fenced code blocks, inline code, lists, headings, tool-output snippets, and future code-edit diff displays visually flat. The product scope is tracked in [PRD-0011](../prd/0011-assistant-markdown-code-rendering.md).

The next rendering improvement crosses the ADR trigger threshold because it will add display-layer parsing and likely new dependencies. The architecture must avoid hardcoding transcript-only logic: syntax highlighting may be useful in the transcript, `Selected Activity Detail`, shell/tool previews, and future git-style code-edit diffs. It must also preserve existing classic line mode, `--print`, non-TTY behavior, session JSONL semantics, and provider/tool payloads.

This decision extends [ADR-0007](0007-opt-in-ratatui-mission-control-tui.md): rich rendering remains a display-only TUI concern first, not provider state, not persistence, and not a replacement for the plain renderer.

## Decision Drivers

- Improve readability for assistant Markdown and fenced code in the TUI without changing script-friendly output.
- Keep Markdown parsing and syntax highlighting reusable across transcript rendering, selected activity detail, tool previews, and future code-edit diffs.
- Avoid a fragile hand-rolled Markdown scanner once fenced code, nested lists, inline code, links, and headings matter.
- Support future git-style diffs with additions, deletions, hunk headers, file headers, and embedded language highlighting where practical.
- Keep rendering display-only: no Markdown/TUI styling artifacts in JSONL sessions or provider continuation payloads.
- Bound dependency and performance risk for an interactive terminal application.
- Preserve a plain-text fallback for unsupported languages, disabled color, non-TTY output, and parser/highlighter failures.

## Options Considered

### Option A: Shared render pipeline with `pulldown-cmark` for Markdown and `syntect` for syntax highlighting

- Pros: Uses mature Rust crates; separates parsing from TUI rendering; supports fenced language hints; gives broad syntax coverage; can emit ratatui `Line`/`Span` values for TUI and plain strings for classic/print paths; leaves room for a diff-specific adapter.
- Cons: Adds dependency weight, especially `syntect`; requires theme mapping from syntect styles to terminal colors; needs caching/lazy initialization to avoid startup cost.

### Option B: Minimal custom Markdown/code scanner first

- Pros: Smallest dependency surface; quick to implement for fenced code blocks only; easier to reason about binary size.
- Cons: Becomes a bespoke Markdown parser as soon as lists, inline code, headings, escapes, and nested constructs matter; likely duplicates logic for transcript and detail panes; weaker foundation for future diffs.

### Option C: `comrak` or another full Markdown AST library

- Pros: Full CommonMark/GFM-oriented AST; rich extension support.
- Cons: More capability than needed for terminal display; heavier API/dependency surface; HTML-oriented features are not useful for this renderer.

### Option D: External renderer/highlighter integration such as `bat`/`delta` style output

- Pros: Excellent highlighting and diff presentation when available.
- Cons: Adds process/runtime dependency or much larger integration surface; harder to keep display-only and deterministic inside ratatui widgets; poor fit for pure reducer/render tests.

## Decision

Chosen: **Shared render pipeline with `pulldown-cmark` for Markdown and `syntect` for syntax highlighting**.

Rationale: The implementation should introduce a reusable display-rendering boundary, not transcript-specific formatting. A module such as `src/rendering/` or `src/display/markup.rs` should accept plain Markdown/code/diff inputs and produce a neutral display model that can be adapted to ratatui `Line`/`Span` values for the TUI while still supporting plain text output for classic/print contexts.

`pulldown-cmark` should parse assistant Markdown into display blocks/spans. Fenced code blocks should carry language hints into the code renderer. `syntect` should provide syntax highlighting for code blocks and code-like detail panes, with lazy/static initialization of syntax and theme data so the normal CLI path does not pay unnecessary TUI startup cost. Unsupported languages or highlighting failures must degrade to unhighlighted text.

Diff rendering should be a first-class future extension of the same boundary. The shared renderer should treat git-style diffs as a content kind, with a lightweight diff-line classifier for file headers, hunk headers, additions, deletions, and context lines. Embedded code highlighting inside diff lines may be added later, but the architecture must not require a separate transcript-only parser to make diffs readable.

The first implementation should target TUI rendering. Classic line mode, `--print`, non-TTY output, and redirected output remain plain and must not receive ANSI styling or ratatui control artifacts unless a separate explicit colored-output decision is made.

## Consequences

- **Positive:** Markdown/code rendering becomes reusable across transcript, selected activity detail, tool previews, and future diff surfaces.
- **Positive:** Dependency choices are explicit and avoid growing a custom Markdown parser under pressure.
- **Positive:** Fenced code language hints can flow naturally into syntax highlighting.
- **Positive:** The same display model can support ratatui output now and plain fallback output indefinitely.
- **Negative:** `syntect` increases compile time, binary size, and theme/syntax initialization complexity.
- **Negative:** Terminal color mapping will need careful theme choices to remain readable in the existing Matrix-green TUI style and in constrained terminals.
- **Negative:** Markdown-to-terminal rendering will not be a browser-equivalent Markdown renderer; unsupported constructs should degrade rather than sprawl scope.
- **Follow-on constraints:** Rendering output is display-only and must not be persisted to JSONL sessions or sent to providers/tools as semantic content.
- **Follow-on constraints:** Parser/highlighter state should be cached or lazily initialized and should not block provider/tool progress.
- **Follow-on constraints:** New exports from the renderer must have real call sites outside their defining module or remain private until needed.

## Implementation Impact

- **Dependencies (`Cargo.toml`):** Add `pulldown-cmark` and `syntect` during implementation, with default features reviewed for terminal use, compile cost, and license compatibility.
- **Reusable renderer:** Add an isolated display-layer module, likely under `src/rendering/` or a similarly named boundary, for Markdown parsing, code block extraction, syntax highlighting, plain fallback, and future diff classification.
- **TUI transcript/detail (`src/tui/render/mod.rs`, `src/tui/state/mod.rs`):** Consume the shared renderer for transcript and selected activity detail where rich display is enabled, while preserving existing scrolling/wrapping behavior and testability.
- **Selected Activity Detail:** Treat detail content as a reusable rendering consumer, not an afterthought; tool outputs, shell snippets, and error blocks should be able to use code/diff rendering when their content kind is known.
- **Future diffs:** Reserve a renderer content kind for git-style diffs so future code-edit diff displays do not create an independent highlighter path.
- **Plain output:** Keep `src/output.rs`, classic shell output, `--print`, and non-TTY paths plain unless separately opted into color. No ANSI control sequences should leak into script/log output.
- **Persistence/provider boundaries:** No schema migration is expected. Raw assistant/tool/session content remains the source; rendered Markdown/highlight spans are derived at display time only.

## Verification

- **Automated:** Unit tests for Markdown parsing into headings, paragraphs, inline code, lists, fenced code blocks with language hints, unknown languages, and malformed/unclosed fences.
- **Automated:** Unit tests for plain fallback output to prove readable text remains available without TUI styling.
- **Automated:** Unit tests for syntax-highlighting fallback when a language is unknown or unavailable.
- **Automated:** Unit tests for diff-line classification: file headers, hunk headers, additions, deletions, context, and no-newline markers.
- **Automated:** TUI render tests using ratatui `TestBackend` for transcript/detail display of Markdown and fenced code, avoiding brittle full-screen golden snapshots where possible.
- **Automated:** Regression tests proving `--print`, non-TTY, JSONL sessions, and provider tool-result payloads contain raw/plain content only, not ratatui spans, ANSI escapes, or display-only diff markers.
- **Manual:** In a real TTY, verify readable Markdown, fenced Rust/shell/JSON examples, unknown-language fallback, selected activity detail output, and Matrix-theme contrast.
- **Manual:** When future diff UI lands, verify git-style additions/deletions/hunks are visually distinct and still readable without color.

## Notes

The renderer should prefer conservative terminal presentation over Markdown completeness. Links can render as text plus URL, images can render as alt text or a placeholder, tables can degrade to wrapped text, and unsupported inline constructs can remain plain.

The initial implementation should not introduce a broad theming framework. It should provide a small adapter from semantic roles such as heading, emphasis, inline code, code block, diff addition, diff deletion, and diff hunk to the existing TUI theme.

## Status History

- 2026-05-17: Accepted
