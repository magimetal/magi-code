# src Performance Cleanup Implementation Plan

## Scope and Objective

Implement a focused, low/medium-risk subset of the prior Rust performance audit in `src/`, prioritizing repeated TUI transcript rendering and CLI flush overhead while preserving existing user-visible behavior.

This plan intentionally does **not** implement the full audit. It recommends implementing now:

1. TUI transcript render/projection caching and invalidation.
2. TUI transcript visual row caching by wrap width.
3. CLI assistant-delta flush coalescing that preserves stream order and final flushing.

Defer the broader and riskier items unless profiling later justifies them:

- Agent-loop request-component clone reductions in `src/agent.rs`.
- SSE parser buffer-copy/drain rewrites in `src/providers/stream.rs`.
- Whole-file read/indexing changes in `src/tools/fs.rs`.
- Fallback grep context de-duplication beyond small local cleanups in `src/tools/grep.rs`.

## Evidence and Constraints

- `src/tui/render_transcript.rs` calls `render(body, RenderInputKind::Markdown)` for assistant transcript entries during each draw via `transcript_lines` / `append_transcript_entry_lines`.
- `src/tui/state.rs` computes scroll overflow and mouse-selection positions through `self.transcript_visual_text()`, which rebuilds the full visual transcript string each call.
- `src/tui/transcript.rs` formats assistant visual text through `render(...Markdown)` plus `plain_projection(...)`, so draw, scroll, and selection paths can re-render the same assistant markdown repeatedly.
- `src/output.rs` currently flushes the writer on every `OutputEvent::AssistantDelta` in both plain and rich CLI renderers.
- Repository constraints: runtime remains blocking/synchronous; do not introduce unsafe code; do not add dependencies unless absolutely justified; do not serialize TUI cache/focus/layout/render state into JSONL sessions or provider payloads; preserve CLI streaming order and visible transcript behavior.

## Task 1 — Add TUI transcript cache state and invalidation

### What

Add display-only cache fields to `MissionControlState` for transcript-derived render artifacts, and clear them whenever transcript-visible content or active assistant labeling can change.

Suggested shape:

- Add an internal cache struct in `src/tui/state.rs` or `src/tui/transcript.rs`, e.g. `TranscriptRenderCache`, stored on `MissionControlState`.
- Cache only display projections, not session/provider state:
  - rendered transcript `Vec<ratatui::text::Line<'static>>` for normal drawing;
  - visual text `String` for selection/copy and row calculations;
  - visual row count keyed by `wrap_width` for transcript scrolling.
- Provide a narrow invalidation method, e.g. `invalidate_transcript_cache(&mut self)`, and call it from transcript mutation paths and assistant streaming state changes.

### References

- `src/tui/state.rs`
- `src/tui/transcript.rs`
- `src/tui/render_transcript.rs`
- `src/tui/AGENTS.md`

### Acceptance Criteria

- Transcript cache is display-only and not included in JSONL sessions or provider payloads.
- Cache invalidates when entries are pushed, assistant deltas append, assistant final reconciliation occurs, active tool transcript display changes, state resets, or `assistant_streaming` changes active assistant labeling.
- Existing transcript formatting remains byte-for-byte equivalent for tested plain projection cases and visually equivalent for TUI draw cases.
- No `unsafe` and no new dependency.

### Guardrails

- Do not change `MissionControlState` persistence semantics; TUI state must remain display-only.
- Do not introduce a global cache shared across sessions.
- Do not cache secret-bearing unsanitized text; cache only already-sanitized transcript display content.
- Do not modify provider, session, or tool execution behavior.

### Verification

- Add or update unit tests in `src/tui/state.rs` / `src/tui/transcript.rs` proving cache invalidation after assistant delta, user/tool/error entries, reset, and assistant streaming label change.
- Run targeted tests first:
  - `cargo test tui::state::`
  - `cargo test tui::transcript::`

## Task 2 — Route transcript drawing and visual text through cache

### What

Refactor transcript read paths to reuse the cache introduced in Task 1.

Implementation direction:

- Change `draw_transcript` / `transcript_lines` in `src/tui/render_transcript.rs` to request cached rendered lines from `MissionControlState` instead of rebuilding markdown projections on every draw.
- Change `MissionControlState::transcript_visual_text`, `transcript_visual_rows`, `transcript_scroll_overflow`, `transcript_render_scroll`, `finish_selection`, and `transcript_text_position_for_cell` to reuse cached visual text and wrap-width row counts.
- Keep selection highlighting as a draw-time overlay if that is simpler; it may consume cached visual text but should not poison the normal rendered-lines cache.

### References

- `src/tui/render_transcript.rs`
- `src/tui/state.rs`
- `src/tui/transcript.rs`
- `src/rendering/mod.rs`

### Acceptance Criteria

- Normal transcript draws do not call markdown rendering for unchanged transcript entries on every frame.
- Scroll overflow and render-scroll calculations reuse cached visual row counts for repeated calls with the same wrap width.
- Mouse selection and copy still return the same selected visible transcript text as before.
- Empty transcript placeholder behavior remains unchanged.
- Active assistant label (`✦ Assistant …`) remains correct while streaming and reverts afterward.

### Guardrails

- Keep rendering role semantics intact; do not alter `DisplayRole` or shared rendering behavior.
- Avoid invasive architecture changes in `src/rendering/`; this is a TUI consumer optimization.
- If lifetimes become awkward, prefer cloning final `Line<'static>` values over borrowing gymnastics.
- Do not hide correctness issues with broad `#[allow]` attributes.

### Verification

- Add tests that compare cached output with uncached helper output where practical.
- Add tests for:
  - assistant markdown entry visual text and rendered lines;
  - scrolling row count stability across repeated calls;
  - active assistant label cache invalidation;
  - transcript selection text after cache reuse.
- Run:
  - `cargo test tui::state::transcript`
  - `cargo test tui::transcript::`
  - `cargo test rendering::`

## Task 3 — Coalesce CLI assistant-delta flushing without reordering output

### What

Reduce flush frequency in CLI output renderers while preserving streaming order and ensuring final output is flushed at section/tool boundaries and finish.

Implementation direction:

- In `src/output.rs`, replace unconditional flush-on-every-`AssistantDelta` with a small renderer-local policy, such as:
  - flush after newline;
  - flush before any tool block or section transition;
  - flush on `finish()`;
  - optionally flush after a small byte threshold for long newline-free streams.
- Keep plain and rich renderer behavior aligned where possible.
- Preserve `at_line_start`, indentation, tool block ordering, and pending write/edit visibility.

### References

- `src/output.rs`
- `src/agent.rs` only if call-site behavior must be inspected; avoid changing agent streaming logic for this task.

### Acceptance Criteria

- Assistant delta bytes are written in the same order as before.
- Tool-start and tool-result blocks still appear after all prior assistant bytes and before later assistant bytes.
- Final assistant output is flushed by `finish()` even without a trailing newline.
- Existing output tests continue to pass; new tests prove fewer flushes for multiple small deltas using a test writer that counts flush calls.
- No change to `OutputEvent` semantics.

### Guardrails

- Do not buffer across tool events without flushing first.
- Do not delay final output past renderer `finish()`.
- Do not change TUI event handling or provider streaming order.
- Do not add timers or background threads; keep this synchronous and renderer-local.

### Verification

- Add a small counting writer test in `src/output.rs`.
- Run:
  - `cargo test output::`
  - `cargo test plain_renderer_keeps_sequential_write_edit_lifecycle_order_readable`
  - `cargo test rich_renderer_outputs_transcript_sections_without_duplicate_assistant`

## Task 4 — Re-read modified files and run broader checks

### What

After implementation, re-read all modified files and run the smallest meaningful Rust verification suite, escalating to broader checks if targeted tests pass.

### References

- All files changed by Tasks 1–3.
- `Cargo.toml` only if a dependency was unexpectedly added; preferred outcome is no dependency changes.

### Acceptance Criteria

- Modified code is re-read after edits.
- No dependency added unless a concrete, reviewed justification exists.
- Targeted tests pass before broader checks.
- Broader checks pass or failures are reported with exact blockers.

### Guardrails

- Do not broaden into the deferred audit items during this implementation pass.
- Do not update README unless user-visible behavior changes; intended behavior should not change.
- Do not add public exports unless an existing external import need is identified.

### Verification

Run, in order:

```bash
cargo fmt --check
cargo test output::
cargo test tui::state::
cargo test tui::transcript::
cargo test rendering::
cargo check
cargo clippy -- -D warnings
```

If time permits or touched tests are broader than expected, also run:

```bash
cargo test
```

## Deferred Follow-Up Items

These remain valid audit findings but should not be part of the first cleanup pass without additional profiling or a separate plan:

1. `src/agent.rs`: reduce request-component clones only after identifying exact hot allocations and preserving provider continuation semantics.
2. `src/providers/stream.rs`: optimize SSE event buffering (`find` + `to_string` + `drain`) only with parser regression tests across split chunks, multi-line `data:`, malformed JSON, tool-call deltas, and terminal completion.
3. `src/tools/fs.rs`: avoid whole-file read/indexing only if current bounded read behavior is too costly; preserve UTF-8, offset/limit, metadata, and cwd/root guards.
4. `src/tools/grep.rs`: de-duplicate fallback context output only with tests for overlapping matches and limit truncation metadata.

## Key Assumptions

- The immediate performance pain is TUI redraw/scroll/selection CPU and allocation pressure plus excessive CLI flush calls, not provider/network latency.
- Existing unit tests around transcript/output behavior are the best low-cost safety net; no benchmark harness is required for this scoped pass.
- The implementation can remain fully synchronous and standard-library based.

## Open Risks / Unknowns

- **Unknown:** Exact TUI frame-time improvement without profiling. Acceptance should focus on eliminating repeated work by design and preserving behavior.
- **Inferred:** Cache invalidation is the highest correctness risk; tests should target every transcript mutation path found during implementation.
- **Observed:** Assistant markdown rendering is shared with plain projection; cached output must not alter shared renderer semantics.
