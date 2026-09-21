# Implementation Plan: Reusable Markdown, Code, and Diff Rendering for Mission Control TUI

## Objective

Implement display-only Markdown and syntax-highlighted code rendering for assistant transcript content in Mission Control TUI, while creating a reusable rendering boundary for Selected Activity Detail and future git-style code-edit diffs.

This plan aligns with:

- `docs/prd/0011-assistant-markdown-code-rendering.md`
- `docs/adr/0009-reusable-terminal-markdown-and-syntax-highlighting.md`

## Current Evidence

- `src/tui/render.rs` currently renders transcript content through `transcript_lines(state)`, which converts `MissionControlState::transcript_display_text()` into plain `ratatui::text::Line` values and applies only role-header styling.
- `src/tui/render.rs` currently renders Selected Activity Detail with `Paragraph::new(state.selected_activity_text())`, so detail rendering is plain text.
- `src/tui/state.rs` stores raw transcript entries in `MissionControlState::transcript` and builds display strings via `transcript_display_text()` / `format_transcript_entry()`.
- `src/tui/state.rs` computes transcript/detail scrolling using `ratatui_wrapped_visual_rows(&plain_text, wrap_width)`.
- `src/tui/theme.rs` contains Matrix-green semantic styles but no Markdown/code/diff style roles yet.
- `src/output.rs` owns plain/rich non-TUI output contracts and redaction. TUI rendering must not add ANSI/rich spans to output events, JSONL sessions, provider payloads, or `--print` output.
- `Cargo.toml` does not yet include `pulldown-cmark` or `syntect`.

## Key Assumptions

- Assistant transcript raw text remains the source of truth; styled output is derived at render time or via display-only cache.
- The first implementation applies Markdown/code rendering to assistant transcript content, not user/tool/session transcript entries unless doing so is necessary to preserve existing labels and spacing.
- Selected Activity Detail should receive a reusable call path now, but full rich highlighting for every detail kind can be limited to a low-risk fallback or opt-in content kind if implementation cost grows.
- Future git-style diff highlighting should be represented by content kinds/style roles and tested classifier behavior, not by building a full diff viewer in v1.
- `syntect` initialization should be lazy/static so classic CLI and non-TUI paths do not pay unnecessary startup cost.

## Guardrails

- Do not persist rendered spans, syntax tokens, display blocks, scroll positions, or TUI styling into JSONL sessions or provider/tool payloads.
- Do not add ANSI escapes to plain output, `--print`, non-TTY output, or session records.
- Do not change provider streaming/tool continuation semantics.
- Do not surface secrets in renderer errors, debug text, snapshots, or fixtures; keep using existing redaction for activity previews.
- Do not use `as any`, `@ts-ignore`, or similar type suppression patterns. Rust equivalent: do not silence correctness errors with broad `allow` attributes unless a narrow existing lint policy requires it.
- Do not overbuild Markdown: no HTML rendering, table engine, link opening, images, Mermaid, math, pager, or syntax theme picker.
- Keep new exports private or `pub(crate)` unless integration tests require public API; every new export should have a real call site.
- Keep diffs minimal and isolated around rendering, theme, state scroll measurement, dependencies, and focused tests.

## Proposed Code Boundary

Create a display-only renderer boundary under `src/rendering/`:

- `src/rendering/mod.rs`
  - Exposes crate-internal rendering types and helpers.
  - Intended consumers: `src/tui/render.rs` now; Selected Activity Detail and future diff UI later/optionally now.
- `src/rendering/markup.rs`
  - Uses `pulldown-cmark` to parse bounded Markdown subset.
  - Produces a neutral display model independent of ratatui.
- `src/rendering/highlight.rs`
  - Uses lazy `syntect` syntax/theme initialization.
  - Converts code lines into semantic token/style roles, with deterministic fallback for unknown/missing languages.
- `src/rendering/diff.rs`
  - Lightweight git-style diff line classifier only: file header, hunk header, insertion, deletion, context/changed, metadata/no-newline marker.
  - No embedded code diff renderer in v1.
- `src/rendering/plain.rs` or methods on the display model
  - Produces plain text lines for scroll-row estimation and fallback tests.

Suggested neutral types:

- `RenderInputKind`: `Markdown`, `Plain`, `Code { language: Option<String> }`, `Diff`.
- `DisplayLine { spans: Vec<DisplaySpan> }`.
- `DisplaySpan { text: String, role: DisplayRole }`.
- `DisplayRole`: base prose roles (`Plain`, `Heading`, `ListMarker`, `BlockQuote`, `InlineCode`, `CodeFence`, `CodeLanguageLabel`) plus syntax roles (`Keyword`, `String`, `Comment`, `Number`, `Function`, `Type`, `Operator`, `Punctuation`, `FallbackCode`) plus future diff roles (`DiffInserted`, `DiffRemoved`, `DiffChanged`, `DiffContext`, `DiffHunkHeader`, `DiffFileHeader`, `DiffMetadata`).

The ratatui-specific mapping should stay in `src/tui/render.rs` or a small `src/tui/markup.rs` adapter so the shared renderer does not depend on TUI state, panes, or provider/session semantics.

## Ordered Implementation Steps

### 1. Add dependencies deliberately

**What**
- Add `pulldown-cmark` and `syntect` to `Cargo.toml` per ADR-0009.
- Review feature flags before choosing defaults. Prefer the smallest feature set that still supports fenced-code Markdown and bundled syntax sets needed for Rust/shell/JSON/common code snippets.

**References**
- `Cargo.toml`
- `docs/adr/0009-reusable-terminal-markdown-and-syntax-highlighting.md`

**Acceptance criteria**
- `Cargo.toml` includes both dependencies with explicit versions/features.
- No dependency is used outside display-only rendering code.

**Guardrails**
- Do not introduce process-based renderers such as `bat` or `delta`.
- Do not wire dependencies into classic output paths.

**Verification**
- Later full verification: `cargo check` and `cargo test`.

### 2. Add shared neutral rendering model

**What**
- Add `src/rendering/mod.rs` and supporting modules for neutral display lines/spans/roles.
- Wire `mod rendering;` in `src/lib.rs` as private crate module.
- Provide pure functions that accept raw text and return `Vec<DisplayLine>` plus a plain-text projection used by tests and scroll measurement.

**References**
- `src/lib.rs`
- `src/rendering/mod.rs` (new)
- `src/rendering/markup.rs` (new)
- `src/rendering/highlight.rs` (new)
- `src/rendering/diff.rs` (new)

**Acceptance criteria**
- Rendering model has no ratatui dependency unless implementation proves a ratatui adapter belongs here; preferred boundary is neutral.
- Raw input text can be projected back to readable plain lines without ANSI/style metadata.
- Unit tests cover empty input, plain fallback, and basic line/span construction.

**Guardrails**
- Do not make renderer state persistent.
- Do not expose the module publicly from the crate unless tests require it.

**Verification**
- `cargo test rendering` or equivalent targeted module tests during implementation.

### 3. Implement Markdown segmentation with streaming-safe fallback

**What**
- Use `pulldown-cmark` to parse assistant Markdown into neutral `DisplayLine` values.
- Support headings, paragraphs/blank lines, bullet/numbered lists, blockquotes where practical, inline code, and fenced code blocks with optional language labels.
- Treat incomplete/unclosed fences during streaming as a code block fallback, not a panic/error.

**References**
- `src/rendering/markup.rs` (new)
- `docs/prd/0011-assistant-markdown-code-rendering.md`

**Acceptance criteria**
- Tests prove headings, lists, inline code, fenced code with label, unsupported-language fence, and unclosed fence produce stable display lines.
- Unsupported Markdown constructs degrade to readable text.
- The rendered plain projection preserves visible assistant content semantically.

**Guardrails**
- Do not support arbitrary HTML, images, tables, footnotes, Mermaid, math, or link openers.
- Do not rewrite provider text beyond display segmentation/prefixes.

**Verification**
- Targeted unit tests in `src/rendering/markup.rs`.

### 4. Implement syntax highlighting with deterministic fallback

**What**
- Add `syntect`-backed highlighting for code blocks using language hints from fenced code blocks.
- Add a deterministic fallback for missing/unknown languages and highlighter initialization failure.
- Consider a maximum code-block size or line count threshold that falls back to plain code roles to protect TUI responsiveness.

**References**
- `src/rendering/highlight.rs` (new)
- `src/tui/theme.rs`
- `docs/adr/0009-reusable-terminal-markdown-and-syntax-highlighting.md`

**Acceptance criteria**
- Tests cover recognized language (at least Rust or shell), unknown language fallback, no language fallback, and large/incomplete code fallback if a budget is implemented.
- No panic when syntax lookup fails.
- Highlighting is lazy/static and display-only.

**Guardrails**
- Do not block provider/tool execution; rendering should be computed on TUI render path only and bounded.
- Do not log raw code snippets or credentials from highlighter errors.

**Verification**
- Targeted unit tests in `src/rendering/highlight.rs`.

### 5. Reserve future diff support without building a full diff viewer

**What**
- Implement only a lightweight diff line classifier and style roles for git-style diffs.
- Classify lines such as `diff --git`, `---`, `+++`, `@@`, `+`, `-`, context lines, and `\\ No newline at end of file`.
- Expose this through `RenderInputKind::Diff` or equivalent for future consumers.

**References**
- `src/rendering/diff.rs` (new)
- `src/tui/theme.rs`
- `docs/prd/0011-assistant-markdown-code-rendering.md`
- `docs/adr/0009-reusable-terminal-markdown-and-syntax-highlighting.md`

**Acceptance criteria**
- Unit tests cover file header, hunk header, inserted, removed, context/changed, and metadata/no-newline marker roles.
- No UI surface claims full diff rendering in v1.

**Guardrails**
- Do not implement patch application, semantic diffing, or embedded per-language diff highlighting in v1.

**Verification**
- Targeted unit tests in `src/rendering/diff.rs`.

### 6. Extend Matrix-green theme with semantic Markdown/code/diff styles

**What**
- Add semantic style methods to `MissionControlTheme` for Markdown, code, syntax token categories, and diff roles.
- Keep colors compatible with the existing Matrix-green palette and terminal readability.

**References**
- `src/tui/theme.rs`
- `docs/prd/0011-assistant-markdown-code-rendering.md`

**Acceptance criteria**
- Style methods exist for all display roles used by the TUI adapter.
- Existing theme tests remain valid or are extended for new semantic roles.
- Diff roles include inserted, removed, changed/context, hunk header, file header, and metadata.

**Guardrails**
- Do not add a theme picker or broad theming framework.
- Avoid red/green-only contrast for future diff roles.

**Verification**
- Unit tests in `src/tui/theme.rs` for role availability/readability invariants where practical.

### 7. Adapt assistant transcript rendering in TUI

**What**
- Replace the assistant body portion of `transcript_lines(state)` in `src/tui/render.rs` with the shared Markdown/code renderer and ratatui adapter.
- Preserve existing transcript role labels (`◇ You`, `✦ Assistant`, `⚙ Tool`, `· Session`), spacing, context usage title, focus styling, empty state, wrap behavior, and scroll behavior.
- Keep non-assistant transcript entries plain or minimally styled as today unless using the shared `Plain` path simplifies the code without changing semantics.

**References**
- `src/tui/render.rs`
- `src/tui/state.rs`
- `src/tui/theme.rs`

**Acceptance criteria**
- Assistant Markdown headings, lists, blockquotes, inline code, fenced code labels, and highlighted recognized code render as distinguishable ratatui spans.
- Unknown/missing-language fences render with clear boundaries and fallback code styling.
- Empty transcript text remains dim and unchanged.
- Existing transcript render tests for wrapping, focus, context usage title, and scrolling still pass after test updates.

**Guardrails**
- Do not mutate `MissionControlState::transcript` into styled state.
- Do not change `OutputEvent::AssistantDelta` or `AssistantComplete` semantics.

**Verification**
- Add/adjust `src/tui/render.rs` `TestBackend` tests that inspect visible text and selected cell styles for Markdown/code roles without relying on brittle whole-screen snapshots.

### 8. Keep scroll-row estimation consistent with styled lines

**What**
- Update transcript/detail visual row calculations so scrolling is based on the same plain projection produced by the rendering path or an equivalent line-width calculation.
- Ensure live assistant deltas, incomplete code fences, and narrow terminals do not produce unstable overflow or panics.

**References**
- `src/tui/state.rs`
- `src/tui/render.rs`
- `src/rendering/*` (new)

**Acceptance criteria**
- Transcript scrolling/tailing/manual scroll behavior remains correct for Markdown-heavy and code-heavy assistant messages.
- Tests cover narrow wrapping and long code blocks where existing helper tests are affected.

**Guardrails**
- Do not persist rendered row counts in state unless it remains display-only and invalidates safely.
- Do not introduce expensive parse loops outside TUI display calculations without a cache/budget.

**Verification**
- Existing state scroll tests plus new Markdown/code visual-row tests.

### 9. Provide Selected Activity Detail reuse without scope creep

**What**
- Refactor `draw_detail` so it can consume the same ratatui adapter for `RenderInputKind::Plain` now, and optionally `Code` or `Diff` only when content kind is known cheaply.
- If no safe content-kind signal exists, preserve current Selected Activity Detail text exactly and document the shared adapter hook for follow-up.
- Keep sanitized preview behavior in `src/tui/state.rs` unchanged.

**References**
- `src/tui/render.rs`
- `src/tui/state.rs`
- `src/tool_display.rs`
- `src/output.rs`

**Acceptance criteria**
- Selected Activity Detail behavior is not regressed.
- The detail pane has a reusable code path that can opt into Markdown/code/diff rendering without duplicating parser/highlighter logic.
- Tests prove existing detail text and sanitized preview expectations remain intact.

**Guardrails**
- Do not infer sensitive content kinds from raw credentials or log unsanitized previews.
- Do not force syntax highlighting on arbitrary shell output if it hurts readability or performance.

**Verification**
- Existing `selected_activity_text` tests and at least one render test for detail pane unchanged/readable output.

### 10. Preserve plain output, session, and provider boundaries

**What**
- Audit `src/output.rs`, session append paths, and provider message construction to ensure no rendered spans, ANSI escapes, or display roles cross out of TUI rendering.
- Add focused regression tests only if implementation touches those paths. If untouched, add a small test around the new renderer plain projection and existing output behavior as risk control.

**References**
- `src/output.rs`
- `src/sessions/` if touched
- `src/agent.rs` / `src/agent_runner.rs` if touched, but avoid touching them
- `tests/foundation.rs` if integration coverage is needed

**Acceptance criteria**
- Classic shell, `--print`, non-TTY output, JSONL session records, and provider payload construction remain raw/plain.
- No ANSI escape sequences or display role names appear in plain/session-facing test output.

**Guardrails**
- Avoid editing provider/session/agent code unless necessary; this feature should be TUI display-layer work.

**Verification**
- Existing foundation tests plus targeted regression if an output/session boundary is changed.

### 11. Documentation touch-up only if user-visible docs mention transcript limitations

**What**
- Check `README.md` and relevant TUI docs after implementation.
- Update only if current docs explicitly describe transcript rendering as plain or omit a now-user-visible capability that should be documented.

**References**
- `README.md`
- `docs/prd/0011-assistant-markdown-code-rendering.md` only for status later, not during implementation unless requested

**Acceptance criteria**
- User-facing documentation is not stale if it mentions Mission Control transcript rendering.

**Guardrails**
- Do not change PRD/ADR status in this implementation unless explicitly requested.
- Do not document future diff support as shipped.

**Verification**
- Manual read-through of changed docs.

## Testing Strategy

### Automated tests to add or update

- `src/rendering/markup.rs`
  - headings, paragraphs, blank lines;
  - bullet and numbered lists;
  - blockquotes where supported;
  - inline code spans;
  - fenced code with language label;
  - unsupported-language fallback;
  - unclosed streaming fence fallback;
  - plain projection preserves readable text.
- `src/rendering/highlight.rs`
  - recognized language produces non-fallback syntax roles;
  - unknown/missing language produces fallback code roles;
  - highlighter lookup failure does not panic.
- `src/rendering/diff.rs`
  - file headers, hunk headers, additions, deletions, context/changed lines, metadata/no-newline marker.
- `src/tui/theme.rs`
  - new style roles exist and use Matrix-green-compatible colors/modifiers.
- `src/tui/render.rs`
  - assistant Markdown/code rendered through `TestBackend` with text and representative style assertions;
  - transcript empty state and role headers preserved;
  - narrow wrapping and scroll offset remain stable;
  - Selected Activity Detail output remains readable/unchanged unless intentionally opted into shared rendering.
- `src/tui/state.rs`
  - visual-row calculations match rendered plain projection for Markdown/code cases.
- `tests/foundation.rs` or existing output tests only if output/session paths are touched.

### Required verification commands

Run the smallest relevant checks while developing, then the full requested set before final handoff:

```bash
cargo fmt --check
cargo check
cargo test
```

If implementation adds many targeted tests, a useful development loop is:

```bash
cargo test rendering
cargo test tui::render
cargo test tui::state
```

### Manual TUI smoke verification

In a real terminal, run Mission Control and verify an assistant response containing:

- a heading;
- bullet and numbered lists;
- inline code;
- a Rust fenced code block;
- a shell fenced code block;
- a JSON fenced code block if supported;
- an unsupported fenced language;
- an intentionally incomplete fence during streaming if practical;
- enough content to test transcript tailing and manual scroll;
- a narrow terminal width to test wrapping.

Confirm:

- transcript remains readable with Matrix-green contrast;
- code block boundaries and language labels are visible;
- unknown language fallback is readable and not error-like;
- Selected Activity Detail remains readable and does not regress;
- `mc --print` / non-TTY output remains plain with no ANSI or display role leakage.

## Risks and Controls

- **Dependency weight / compile time:** `syntect` can be heavy. Control by reviewing features, lazy initialization, and keeping it display-only.
- **Render-path performance:** Parsing/highlighting on each draw can become expensive for long transcripts. Control with code-block budgets and, if needed, a display-only cache keyed by raw text/content length without persisting it.
- **Streaming instability:** Incomplete Markdown is normal. Control with tests for unclosed fences and fallback rendering.
- **Scroll mismatch:** Styled lines may wrap differently than plain strings if projection diverges. Control by deriving scroll measurement from the same display model/plain projection.
- **Secret leakage:** Activity previews are sanitized today. Control by preserving `sanitize_preview`/redaction and avoiding renderer diagnostics that echo raw sensitive content.
- **Scope creep:** Full Markdown/diff viewers are out of scope. Control by implementing only bounded Markdown roles and a diff classifier/style roles for future work.
- **Plain output regression:** TUI rich rendering must not affect output/session/provider surfaces. Control by keeping renderer module private to display consumers and adding regression tests if any boundary is touched.

## Open Questions / Unknowns

- Exact `syntect` feature set and bundled syntax/theme choice should be decided during dependency review.
- Whether Selected Activity Detail should opt into code/diff highlighting immediately depends on whether current activity metadata carries a reliable content kind. If not, leave it plain behind the shared adapter.
- The final render-performance budget for very large code blocks should be chosen during implementation after measuring or inspecting typical transcript sizes.
