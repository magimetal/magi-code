# PRD-0011: Assistant Markdown and Code Rendering in Mission Control TUI

- **Status:** Completed
- **Date:** 2026-05-17
- **Author:** Magi Metal
- **Related:** [PRD-0002](0002-immediate-assistant-token-streaming.md), [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0005](0005-live-tui-streaming-for-assistant-and-tool-events.md), [PRD-0009](0009-mission-control-tui-matrix-theme.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0009](../adr/0009-reusable-terminal-markdown-and-syntax-highlighting.md)
- **Supersedes:** N/A

## Problem Statement

Assistant responses in Mission Control TUI are currently rendered as plain text. That preserves content, but it makes Markdown-heavy responses harder to scan: headings do not stand out, lists blend into paragraphs, inline code is not visually distinct, and fenced code blocks are difficult to separate from surrounding explanation. This is especially costly in a coding-agent interface where assistant output often includes commands, paths, Rust snippets, shell examples, JSON, and multi-step instructions.

The first user-facing improvement should make assistant transcript Markdown and code blocks readable inside the TUI while preserving script-safe classic/plain output. The design should also avoid trapping syntax highlighting inside one transcript-only path: the same rendering foundation should be reusable for Selected Activity Detail previews and future git-style code-edit diff highlighting when those surfaces need it.

## User Stories

- As a Mission Control TUI user, I want assistant Markdown to render with readable visual hierarchy so that long responses are easier to scan while work is running.
- As a developer reading generated code snippets, I want fenced code blocks and inline code to stand out so that commands, paths, and source examples are not lost in plain text.
- As a developer comparing tool/activity output, I want the rendering approach to be reusable for Selected Activity Detail when that pane shows source, command output, or structured text.
- As a future maintainer, I want syntax highlighting to support git-style diffs later without rewriting transcript rendering from scratch.
- As a user piping or scripting `magi-code --print` output, I want non-TUI output to remain plain and free of styling artifacts.

## Scope

### In Scope

- Render assistant transcript content in Mission Control TUI with a bounded Markdown subset optimized for terminal readability:
  - headings;
  - paragraphs and blank lines;
  - bullet and numbered lists;
  - blockquotes where practical;
  - inline code spans;
  - fenced code blocks with optional language labels.
- Add syntax-highlighted styling for fenced code blocks when a language is known or safely inferred by the highlighting layer, with graceful fallback to readable monospaced/plain styling when unsupported.
- Preserve the exact assistant text content semantically: rendering may style and segment content, but must not rewrite provider output, remove user-visible text, or inject content into sessions/provider payloads.
- Keep classic shell, `--print`, non-TTY, JSONL session, and provider-facing continuation behavior plain and script-safe.
- Define a reusable TUI text-rendering/highlighting path that can later be applied to Selected Activity Detail without duplicating parser/highlighter logic.
- Account for future git-style code-edit diff highlighting by reserving style roles for inserted, removed, changed/context, hunk header, file header, and metadata lines, even if full diff rendering is deferred.
- Keep rendering compatible with existing transcript wrapping, scrolling, live assistant deltas, context usage title, focus styling, and Matrix-green theme semantics.
- Add focused automated coverage for Markdown/code rendering behavior, fallback behavior, wrapping/scrolling safety, and preservation of plain output/session semantics where implementation touches those contracts.

### Out of Scope

- Rendering arbitrary HTML, images, tables, footnotes, task-list checkboxes, Mermaid diagrams, math, embedded links with terminal openers, or other rich Markdown extensions.
- Changing provider prompts, provider request/response parsing, assistant streaming semantics, tool execution semantics, or session storage schemas.
- Adding ANSI escape sequences, theme names, syntax tokens, or styled spans to JSONL sessions or provider continuation payloads.
- Changing classic interactive shell or `--print` output formatting beyond existing behavior.
- Implementing a full generic Markdown viewer, external pager, copy mode, mouse link handling, or syntax theme picker.
- Implementing Selected Activity Detail syntax highlighting in v1 unless it falls out as a low-risk reuse demonstration; the product requirement is to make the rendering foundation reusable.
- Implementing full git-style diff rendering in v1; reserve the extension point and acceptance coverage for safe fallback only.
- Introducing broad dependency churn or large renderer refactors unrelated to this feature.

## Acceptance Criteria

- [x] In Mission Control TUI, assistant transcript headings, lists, paragraphs, blockquotes, inline code, and fenced code blocks are visually distinguishable using the current theme semantics.
- [x] Fenced code blocks show a clear block boundary and language label when the assistant supplies one.
- [x] Fenced code blocks with recognized languages receive syntax-highlighted spans; unsupported or missing languages remain readable with deterministic fallback styling.
- [x] Inline code spans are visually distinct without changing the underlying text content.
- [x] Rendering handles live assistant deltas without panics, duplicate text, corrupted Markdown state, or unstable scrolling as a message grows.
- [x] Existing transcript wrapping, tailing, manual transcript scroll, focus styling, empty-state text, and context usage title behavior are preserved.
- [x] Classic interactive shell output, `--print` output, non-TTY output, provider continuation payloads, and JSONL session records remain plain text with no TUI styling artifacts or ANSI escapes introduced by this feature.
- [x] The implementation exposes or centralizes a reusable TUI rendering/highlighting component that can be used by both assistant transcript rendering and Selected Activity Detail rendering.
- [x] The reusable rendering/highlighting component includes explicit style roles or token categories suitable for future git-style diffs: inserted, removed, changed/context, hunk header, file header, and metadata.
- [x] Selected Activity Detail behavior is not regressed; if v1 does not apply syntax highlighting there, existing detail text remains readable and unchanged except for any intentionally shared fallback styling documented by implementation.
- [x] Syntax highlighting degrades gracefully when language detection fails, input is incomplete, code fences are unclosed during streaming, or terminal dimensions are narrow.
- [x] Long code blocks and Markdown-heavy responses remain bounded by existing transcript scroll behavior and do not materially block provider/tool execution.
- [x] No provider credential, authorization header, access token, API key, account id, or other secret material is newly surfaced by renderer diagnostics or debug output.
- [x] Automated tests cover Markdown parsing/render segmentation for headings, lists, inline code, fenced code blocks, unsupported-language fallback, and unclosed streaming code fences.
- [x] Automated tests cover TUI transcript rendering of styled Markdown/code without regressing existing render tests for wrapping, scrolling, focus state, and Matrix-green theme colors.
- [x] Automated or snapshot-style tests cover that plain output/session-facing paths do not receive rendered spans, ANSI sequences, or style metadata.
- [ ] Manual TTY verification confirms Markdown/code readability in a real terminal for at least one assistant response containing headings, lists, inline code, Rust or shell code fences, an unsupported code fence, and narrow-terminal wrapping.

## Technical Surface

- **Dependencies (`Cargo.toml`):** Implementation may add a focused Markdown parser and/or syntax-highlighting dependency only if existing dependencies are insufficient. Dependency choice should favor terminal-compatible spans, bounded compile/runtime cost, and graceful fallback over exhaustive Markdown compatibility.
- **TUI renderer (`src/tui/render/mod.rs`):** Replace the current plain `transcript_lines` path for assistant transcript content with a Markdown/code-aware rendering path while preserving pane layout, wrapping, scrolling, focus styling, context usage title, and empty-state behavior.
- **TUI state (`src/tui/state/mod.rs`):** Preserve raw transcript text as state. Any parsed/styled representation should be derived display state or cache only; it must not become the persisted/session source of truth unless a later ADR explicitly changes that architecture.
- **TUI theme (`src/tui/theme.rs`):** Add semantic styles for Markdown roles and code/syntax roles using the existing Matrix-green palette. Include future diff roles for inserted, removed, changed/context, hunk header, file header, and metadata.
- **Output contracts (`src/output.rs`):** Plain output and event/session payloads should remain raw text. No TUI-only render spans, ANSI styling, or syntax token data should be added to output events.
- **Tool/activity display (`src/tool_display.rs`, `src/tui/state/mod.rs`, `src/tui/render/mod.rs`):** Keep Selected Activity Detail readable and preserve current content. Design the renderer so this pane can opt into the same Markdown/code/diff highlighting later, especially for source previews and edit/diff previews.
- **Tests (`src/tui/render/mod.rs` tests or dedicated TUI rendering tests):** Add coverage for Markdown/code rendering, fallback behavior, streaming/incomplete fences, wrapping/scrolling, and plain-output isolation.
- **Documentation:** Update user-facing TUI documentation after implementation if README/help text describes transcript rendering behavior.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0009: Reusable Terminal Markdown and Syntax Highlighting](../adr/0009-reusable-terminal-markdown-and-syntax-highlighting.md). A new ADR beyond ADR-0009 is only needed if implementation introduces a substantial renderer architecture, persistent styled document model, or broad syntax-highlighting subsystem beyond the bounded TUI display layer.

## UX Notes

- Prioritize scan speed over Markdown completeness. This is a cockpit, not a browser.
- Headings should be distinct but not so loud that every assistant response looks like a warning panel.
- Code blocks should have clear boundaries and sufficient contrast against normal prose, while still wrapping/scrolling predictably in terminal constraints.
- Language labels should be concise and non-blocking; absence or unknown language should not look like an error.
- Syntax colors should remain compatible with the Matrix-green theme and common terminal backgrounds. Avoid depending on red/green contrast alone for future diff roles.
- During streaming, incomplete Markdown is normal. Rendering should prefer stable fallback over flicker or panic.
- Future diff highlighting should make inserted/removed/context/hunk lines quickly scannable without implying that v1 can apply or review patches.

## Open Questions

- Which Markdown/syntax highlighting dependency, if any, best balances Rust compile cost, terminal span output, language coverage, and maintenance risk?
- Should v1 highlight only a small language allowlist common to this repo and coding-agent output, or rely on a broader syntax set when available?
- Should Selected Activity Detail adopt the shared renderer immediately for code-like previews, or should that be a follow-up once assistant transcript rendering is proven?
- What maximum code-block size or parse budget should trigger fallback styling to protect TUI responsiveness?

## Completion Evidence

- **Implementation review:** PASS. Feature accepted after implementation review.
- **Implementation summary:** Added a reusable display-only `src/rendering/` boundary backed by `pulldown-cmark` and `syntect`; assistant transcript rendering now uses Markdown/code-aware TUI spans; Selected Activity Detail uses the shared rendering path for plain content and a git-diff heuristic/classifier when diff-like content is detected; future diff roles remain reserved for inserted, removed, changed/context, hunk header, file header, and metadata lines.
- **Output/session/provider boundaries:** Classic/plain output, `--print`, non-TTY behavior, JSONL session records, and provider-facing payloads remain raw/plain and unchanged by the TUI renderer.
- **Verification recorded:** `cargo fmt --check`; `cargo check`; `cargo test` with 309 unit tests, 18 integration tests, and doctests passing.
- **Manual verification gap:** Real-TTY visual smoke was not performed in this harness. Markdown/code readability, Matrix-theme contrast, Selected Activity Detail rendering, and narrow-terminal behavior should still receive a manual terminal smoke pass when a real TTY is available.
- **ADR alignment:** ADR-0009 still matches the implementation: the renderer is display-only, uses `pulldown-cmark` and `syntect`, keeps a reusable `src/rendering/` boundary, includes diff classification/style roles, and preserves plain output/session/provider contracts. No ADR status or decision update was needed.

## Revision History

- 2026-05-17: Draft created.
- 2026-05-17: Moved to Active after plan approval.
- 2026-05-17: Completed after implementation review PASS and automated verification; manual real-TTY visual smoke remains unperformed and documented as a closure caveat.
