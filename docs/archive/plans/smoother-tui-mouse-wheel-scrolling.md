# Smoother TUI Mouse Wheel Scrolling Implementation Plan

## Objective

Improve Mission Control TUI mouse wheel scrolling accuracy and smoothness with minimal, performance-preserving changes localized to `src/tui/` and tests. Keep crossterm's discrete wheel event model; do not add animation, event coalescing, new dependencies, or provider/live-streaming changes.

## Context / Observed Baseline

- `src/tui/mod.rs::handle_mouse_event` routes `ScrollUp` / `ScrollDown` directly to `MissionControlState` scroll methods and requests redraw whenever a handled pane receives a wheel event.
- `src/tui/state.rs` currently hardcodes a 5-row scroll increment in transcript and detail scroll methods.
- Transcript rendering clamps effective render scroll in `transcript_render_scroll`, but stored `transcript_scroll` can overshoot available overflow.
- Detail scroll is unbounded and `src/tui/render.rs::draw_detail` passes stored `detail_scroll` directly to ratatui.
- Transcript/detail paragraphs use wrapping, so max scroll must be based on wrapped visual row counts, not raw line counts.
- Keyboard PageUp/PageDown/Alt-Up/Alt-Down behavior is routed through `src/tui/input.rs` and should remain page-like unless the implementation intentionally adds separate mouse-specific methods.

## Assumptions

- A discrete 3-row mouse wheel step is the desired compromise: smoother than 5 rows and faster than 1 row.
- `wrapped_visual_rows` in `src/tui/state.rs` is good enough for deterministic wrapped-row estimates used by tests and clamping.
- The detail pane's scrollable text is `MissionControlState::selected_activity_text()`.
- Unit tests in `src/tui/state.rs`, `src/tui/mod.rs`, and `src/tui/render.rs` are sufficient for deterministic behavior; no live terminal/browser validation is required for this plan.

## Task 1 — Introduce named scroll constants and separate mouse-wheel semantics

### What

Replace magic scroll increments with named constants and add mouse-specific scroll methods using a 3-row wheel step while preserving existing keyboard detail-scroll behavior.

### References

- `src/tui/state.rs`
- `src/tui/input.rs`
- `src/tui/mod.rs`

### Implementation Notes

- Add constants near existing TUI state constants:
  - `MOUSE_WHEEL_SCROLL_ROWS: u16 = 3`
  - `KEYBOARD_DETAIL_SCROLL_ROWS: u16 = 5` (or equivalent name matching current PageUp/PageDown semantics)
- Keep existing keyboard-routed methods `scroll_detail_up` / `scroll_detail_down` at 5 rows if they are used by `input.rs`.
- Add explicit mouse methods, for example:
  - `scroll_transcript_mouse_up(...)`
  - `scroll_transcript_mouse_down(...)`
  - `scroll_detail_mouse_up(...)`
  - `scroll_detail_mouse_down(...)`
- Prefer returning `bool` from new viewport-aware methods to indicate whether the effective scroll position changed.

### Acceptance Criteria

- Mouse wheel events use a 3-row step.
- Keyboard detail scrolling remains at the current 5-row/page-like step.
- No hardcoded `5` remains in scroll methods without a named constant.
- No provider, session, or streaming code is modified.

### Guardrails

- Do not change key bindings or help text unless behavior changes require it.
- Do not add animation, timers, event batching, async runtime, or dependencies.
- Do not rename public crate APIs.

### Verification

- Add/update unit tests proving mouse methods move by 3 rows and keyboard methods still move by 5 rows.
- Run targeted tests with `cargo test tui` or exact test names added in this work.

## Task 2 — Make transcript scrolling viewport-aware and clamp stored scroll

### What

Update transcript scroll mutations so stored `transcript_scroll` never exceeds current wrapped overflow, and only report a change when the effective rendered scroll changes.

### References

- `src/tui/state.rs::scroll_transcript_up`
- `src/tui/state.rs::scroll_transcript_down`
- `src/tui/state.rs::transcript_render_scroll`
- `src/tui/render.rs::draw_transcript`
- `src/tui/mod.rs::handle_mouse_event`

### Implementation Notes

- Add a helper such as `transcript_scroll_overflow(visible_rows: u16, wrap_width: u16) -> u16` using `transcript_visual_rows(wrap_width).saturating_sub(visible_rows as usize)` and safe conversion/clamping to `u16::MAX` if needed.
- Add viewport-aware methods such as:
  - `scroll_transcript_up_by(rows, visible_rows, wrap_width) -> bool`
  - `scroll_transcript_down_by(rows, visible_rows, wrap_width) -> bool`
- Each method should:
  - compute previous effective render scroll via `transcript_render_scroll(visible_rows, wrap_width)` or previous clamped stored scroll;
  - update `transcript_scroll` with saturating arithmetic;
  - clamp stored `transcript_scroll` to overflow;
  - return `true` only when the effective rendered scroll changes.
- Keep `transcript_render_scroll` as the final render-side safety clamp.

### Acceptance Criteria

- Repeated transcript wheel-up events at top/backscroll limit do not increase stored `transcript_scroll` beyond overflow.
- Wheel-down at bottom/tail leaves `transcript_scroll == 0` and reports no effective change when already at tail.
- Wrapped text overflow uses visual rows based on `wrap_width`, not raw transcript line count.
- Effective transcript render scroll is unchanged for normal tailing behavior when no manual scrollback is active.

### Guardrails

- Do not make scroll calculations allocate more than current transcript text/wrapped-row path already does.
- Do not alter transcript truncation limits or streaming event handling.

### Verification

- Add deterministic tests in `src/tui/state.rs` for:
  - clamping stored transcript scroll to overflow;
  - returning `false` at scroll boundaries;
  - wrapped visual rows affecting max scroll.

## Task 3 — Make detail scrolling viewport-aware with wrapped visual row bounds

### What

Clamp detail scrolling to the selected activity detail's wrapped visual overflow and avoid unbounded `detail_scroll` growth.

### References

- `src/tui/state.rs::selected_activity_text`
- `src/tui/state.rs::scroll_detail_up`
- `src/tui/state.rs::scroll_detail_down`
- `src/tui/render.rs::draw_detail`
- `src/tui/input.rs` detail scroll actions

### Implementation Notes

- Add `detail_visual_rows(wrap_width: u16) -> usize` that calls the same wrapping helper on `selected_activity_text()`.
- Add `detail_scroll_overflow(visible_rows: u16, wrap_width: u16) -> u16`.
- Add viewport-aware methods such as:
  - `scroll_detail_up_by(rows, visible_rows, wrap_width) -> bool`
  - `scroll_detail_down_by(rows, visible_rows, wrap_width) -> bool`
- For existing keyboard methods, either:
  - route through the new viewport-aware methods from `input.rs` only if `input.rs` is given viewport dimensions, or
  - leave keyboard methods as fixed 5-row stored-scroll methods and apply clamping opportunistically in render/mouse paths.
- Preferred minimal path: use viewport-aware clamped methods for mouse handling in `mod.rs`; keep keyboard methods unchanged except replacing magic 5 with a named constant.

### Acceptance Criteria

- Mouse detail scrolling cannot grow `detail_scroll` beyond wrapped overflow for the current detail pane viewport.
- Mouse detail scrolling reports `false` at top/bottom boundaries when effective scroll does not change.
- Selection changes still call `reset_detail_scroll()` and keep detail scroll at zero.
- Keyboard detail scroll behavior is not regressed from current behavior.

### Guardrails

- Do not cache detail text unless profiling later proves this path expensive.
- Do not change selected activity formatting while implementing scroll behavior.

### Verification

- Add deterministic tests in `src/tui/state.rs` for:
  - detail overflow calculation with wrapped long preview/detail text;
  - clamped mouse scroll down/up boundaries;
  - keyboard scroll methods retaining the named 5-row step if left unchanged.

## Task 4 — Pass pane viewport geometry into mouse handling and suppress no-op redraws

### What

Change mouse handling to compute visible rows and wrap width for the target pane, call viewport-aware scroll methods, and return `true` only if effective scroll changed.

### References

- `src/tui/mod.rs::handle_mouse_event`
- `src/tui/render.rs::TuiLayout`
- `src/tui/render.rs::layout_for`
- `src/tui/render.rs::draw_transcript`
- `src/tui/render.rs::draw_detail`

### Implementation Notes

- Add accessor methods to `TuiLayout` for pane rectangles, e.g. `pane_area(TuiPane) -> Option<Rect>`, or targeted helpers for transcript/detail areas.
- Use the same inner dimensions as rendering:
  - `visible_rows = area.height.saturating_sub(2)`
  - `wrap_width = area.width.saturating_sub(2).max(1)`
- In `handle_mouse_event`, for transcript/detail wheel events:
  - resolve pane and pane area;
  - call the new viewport-aware mouse scroll method;
  - return that method's `bool`.
- Keep existing behavior for unhandled panes/events (`false`).

### Acceptance Criteria

- Wheel events outside transcript/detail panes still return `false`.
- Wheel events inside transcript/detail return `true` only when the effective render scroll changes.
- No redraw is requested for wheel events at scroll boundaries.
- Rendering and mouse handling use consistent visible row and wrap width calculations.

### Guardrails

- Do not rewrite the event loop.
- Do not change low-latency polling or cursor blink timing.
- Do not introduce frame-time allocations beyond existing layout/text calculations.

### Verification

- Add/update `src/tui/mod.rs` tests for `handle_mouse_event`:
  - transcript wheel-up from tail changes scroll and returns `true` when overflow exists;
  - transcript wheel-up at max overflow returns `false`;
  - transcript wheel-down at tail returns `false`;
  - detail wheel events behave similarly with a scrollable selected activity.

## Task 5 — Keep render-side clamps as final safety net

### What

Ensure rendering remains safe if any non-mouse path leaves scroll state temporarily out of range.

### References

- `src/tui/render.rs::draw_transcript`
- `src/tui/render.rs::draw_detail`
- `src/tui/state.rs::transcript_render_scroll`

### Implementation Notes

- Keep transcript using `transcript_render_scroll(visible_rows, wrap_width)`.
- Add and use `detail_render_scroll(visible_rows, wrap_width) -> u16` in `draw_detail` instead of passing raw `state.detail_scroll`.
- This preserves safe rendering for keyboard detail scroll even if keyboard methods remain viewport-unaware.

### Acceptance Criteria

- Detail rendering never receives a scroll value above the current wrapped overflow.
- Transcript rendering behavior remains clamped and safe.
- Existing render tests continue to pass.

### Guardrails

- Do not change visual styling, borders, titles, or layout ratios.
- Do not change ratatui widget types.

### Verification

- Add/update tests in `src/tui/render.rs` or `src/tui/state.rs` proving detail render scroll clamps to overflow.

## Task 6 — Full verification and regression sweep

### What

Run focused and full Rust verification after implementation.

### References

- `src/tui/state.rs`
- `src/tui/mod.rs`
- `src/tui/render.rs`
- `src/tui/input.rs`
- `tests/foundation.rs`
- `Cargo.toml`

### Acceptance Criteria

- All added tests fail against the old behavior for the relevant bug/defect and pass after implementation.
- Formatting, type checking, tests, and clippy all pass.
- Diff remains local to `src/tui/` and tests unless a compelling issue is discovered.

### Guardrails

- Do not weaken lints or hide errors with `as any`, `#[allow(...)]`, `#[ignore]`, `@ts-ignore`, or equivalent suppression patterns.
- Do not add dependencies.
- Do not modify provider/live streaming/session persistence paths.

### Verification Commands

```bash
cargo test tui
cargo test transcript_render_scroll_tails_overflow_and_supports_manual_scrollback
cargo test transcript_render_scroll_counts_wrapped_visual_rows
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

If test names change during implementation, replace the targeted commands with the exact added/updated test names.

## Expected Minimal File Changes

- `src/tui/state.rs`: constants, viewport-aware transcript/detail scrolling, detail visual/render scroll helpers, unit tests.
- `src/tui/mod.rs`: mouse handling calls viewport-aware methods and suppresses no-op redraws; unit tests if existing module test access supports it.
- `src/tui/render.rs`: expose/reuse pane geometry helpers if needed; use detail render scroll clamp.
- `src/tui/input.rs`: only replace hardcoded keyboard detail step indirectly if needed; avoid behavior change.
- `tests/foundation.rs`: likely no changes unless an integration-level regression test is clearly more appropriate.

## Open Risks / Unknowns

- **Observed:** crossterm wheel events are discrete; true fractional smooth scrolling is unavailable without a different input layer or synthetic animation, both out of scope.
- **Inferred:** `wrapped_visual_rows` may not perfectly match terminal grapheme/display-width behavior for all Unicode; it is already used by transcript scroll tests and is acceptable for this minimal hardening.
- **Unknown:** Exact private visibility constraints may make `handle_mouse_event` tests easier inside `src/tui/mod.rs` than external integration tests.

## Self-Review

- The plan keeps changes local to TUI state/render/mouse handling and tests.
- It preserves provider/live streaming paths and avoids an event-loop rewrite.
- Each task has concrete files, acceptance criteria, guardrails, and verification.
- The plan explicitly separates mouse-wheel smoothness from keyboard page-like behavior.
