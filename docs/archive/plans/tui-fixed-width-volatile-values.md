# TUI Fixed-Width Volatile Value Rendering Plan

## Objective
Stop Mission Control transcript header context/thinking values from shifting horizontally as values change width, reducing ghost fragments during repaint. Primary repro: context percent `3%` -> `30%`.

## Documentation Decision
- PRD: skipped. Bugfix restoring stable TUI rendering for existing Mission Control header.
- ADR: skipped. No architecture, persistence, dependency, provider, or CLI contract change.
- RFC: skipped. One obvious local render-formatting fix.

## Observed Facts
- Ratatui `0.30`, crossterm `0.29` in `Cargo.toml`.
- Volatile context/thinking label renders in `src/tui/render/transcript.rs` via `context_usage_title()`.
- Current percent formatting is variable width: `format!("🗄️Context {percent}%/{}", compact_context_limit(max_tokens))`.
- Existing tests already cover `context_usage_title()` output in `src/tui/render/transcript.rs`.

## Inferred Cause
Right-aligned transcript header text changes total width when volatile numeric fields gain/lose digits. That moves label start columns, and terminal/effect repaint can leave stale glyph fragments visible during animation or rapid updates.

## Task 1: Make context percent fixed width
- What: Change percent formatting from variable `"5%"`, `"30%"`, `"100%"`, `"--%"` to stable-width field like `"  5%"`, `" 30%"`, `"100%"`, `" --%"`.
- Where: `src/tui/render/transcript.rs`, `context_usage_title()`.
- Why: Keeps context title width stable across common percent changes, so right-aligned text does not slide left/right for `3%` -> `30%`.
- Acceptance criteria:
  - `context_usage_title(3000, 100000, None)` contains `"  3%"`.
  - `context_usage_title(30000, 100000, None)` contains `" 30%"`.
  - `context_usage_title(100000, 100000, None)` contains `"100%"`.
  - `context_usage_title(0, 0, None)` renders exactly `"🗄️Context  --%/0"`.
- Guardrails:
  - Do not change context token accounting, state, provider events, sessions, or layout splits.
  - Do not add new TUI state fields.
  - Do not broaden formatting beyond transcript header volatile values.
- Verification: focused unit tests in `src/tui/render/transcript.rs`.

## Task 2: Stabilize optional thinking-token display enough for header jitter
- What: Right-align raw reasoning token count to a fixed minimum width: `🧠Thinking: {reasoning_tokens:>6}`.
- Where: `src/tui/render/transcript.rs`, `context_usage_title()`.
- Why: Thinking token growth can also shift same right-aligned header. User named thinking/context display, not only percent.
- Acceptance criteria:
  - `context_usage_title(16274, 272000, Some(0))` renders exactly `"🗄️Context   5%/272k • 🧠Thinking:      0"`.
  - `context_usage_title(16274, 272000, Some(42))` contains `"🧠Thinking:     42"`.
  - Existing separator remains `PADDED_INLINE_SEPARATOR`.
- Guardrails:
  - Keep raw numeric meaning visible; do not compact, round, or truncate thinking tokens.
  - Values wider than 6 digits may expand rather than truncate.
  - Do not modify activity detail or transcript card body rendering.
- Verification: update existing `context_usage_title_uses_icon_labels_and_compact_limit` and separator tests.

## Task 3: Add regression test for stable rendered column
- What: Add `TestBackend` regression using one `Terminal<TestBackend>` and same `Rect`: first render state with `30%`, then render state with `3%`; assert `Context` label begins at same `(x, y)` after both draws; after second draw fixed percent field is exactly `"  3%"`, coordinate that held prior tens digit `3` is now padding, coordinate that held prior ones digit `0` is now `3`, and `%` stays in same column.
- Where: `src/tui/render/transcript.rs` test module.
- Why: String tests prove formatting; buffer test proves user-visible header position stays stable in Ratatui render path and catches stale-cell regressions.
- Acceptance criteria:
  - Test fails on current variable-width formatting.
  - Test passes after fixed-width formatter.
  - Test remains local to transcript render tests.
- Guardrails:
  - Use `ratatui::backend::TestBackend`; no live terminal required.
  - Do not snapshot whole buffer; assert exact minimal text positions/cells.
- Verification: `cargo test tui::render::transcript::tests::context_usage_title_uses_fixed_width_volatile_fields` or actual generated test name.

## Task 4: Verify formatting and compile
- What: Run focused and standard checks after implementation.
- Where: repo root.
- Why: Ensures Rust formatting, local tests, and compile all pass.
- Acceptance criteria:
  - `cargo fmt --check` passes.
  - focused transcript render test passes.
  - `cargo check` passes.
- Guardrails:
  - No PRD/ADR/README change unless implementation unexpectedly changes user-visible command/docs surface.
  - No broad TUI rewrite or terminal lifecycle change.
- Verification commands:
  - `cargo test tui::render::transcript::tests::context_usage_title_uses_fixed_width_volatile_fields`
  - `cargo fmt --check`
  - `cargo check`

## Risks / Unknowns
- Unknown: Some ghosting may also involve tachyonfx overlay/effect repaint. If fixed-width header still ghosts after implementation, inspect effect target clearing separately, but do not mix that into first fix.
- Risk: Fixed-width raw thinking token field can overflow if token count exceeds reserved width. Acceptable; formatting should not truncate.

## Ready For Implementation
YES
