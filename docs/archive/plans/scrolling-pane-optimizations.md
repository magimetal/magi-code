# Scrolling Pane Optimizations Implementation Plan

## Objective

Implement all recommended Mission Control pane scrolling optimizations:

1. Coalesce mouse/trackpad scroll events.
2. Add burst-aware redraw throttle.
3. Remove `visible_nodes()` hot-path clones in activity rendering/update paths.
4. Decouple activity-tree wheel scroll from selection/detail reset.
5. Avoid full transcript cached-line clone on every draw.
6. Add per-card Markdown/render cache.
7. Add transcript virtualization.
8. Move owned scroll offsets from `u16` to `usize`; convert to `u16` only at Ratatui/widget boundaries.

## Evidence

- Observed: `src/tui/mod.rs::MissionControlApp::run` handles one `crossterm::event::read()` result per loop and redraws when `needs_redraw` is set.
- Observed: `src/tui/render/transcript.rs::draw_transcript` passes `state.cached_transcript_lines(wrap_width)` into `Paragraph`, and `MissionControlState::cached_transcript_lines` clones full cached `Vec<Line<'static>>`.
- Observed: `src/tui/transcript_cards.rs::visual_lines` projects all cards and all visual lines for the whole transcript each render-width request.
- Observed: `src/tui/state/mod.rs::visible_nodes` clones cached visible activity nodes; call sites include `VisualPacer::apply_next_activity_step`, `select_activity_id`, activity scrolling/clicking, and input handlers.
- Observed: `scroll_activity_tree_up_by/down_by` calls `keep_activity_selection_in_scroll_window`; `activity_tree_render_scroll` also adjusts viewport to selected row, causing wheel scroll to mutate effective selection/detail state.
- Observed: owned scroll offsets are mixed: `MissionControlState::{prompt_scroll, transcript_scroll, activity_scroll, detail_scroll, help_scroll}` and modal/git preview/diff scrolls use `u16`; model/session/skills picker list scrolls already use `usize`.
- Observed: Ratatui `Paragraph::scroll` requires `(u16, u16)`; project uses Ratatui `0.30` and Crossterm `0.29`.

## Scope

In scope:
- Mission Control TUI input/render/state only.
- Existing visual behavior preserved except smoother wheel scrolling and activity wheel no longer changing selected activity.
- Focused tests for scroll behavior, transcript correctness, activity selection/detail behavior, cache invalidation, and no dead code.

Out of scope:
- Provider/session persistence behavior.
- New dependencies.
- New user-facing controls.
- Persisting scroll/focus/render state.

## Phase 1 — Coalesce mouse/trackpad scroll events

### Task 1.1 — Add scroll burst accumulator

- What: Add small event-drain path that merges consecutive mouse wheel events before state mutation.
- Where: `src/tui/mod.rs::MissionControlApp::run`, near `crossterm::event::Event::Mouse(mouse)` arm; helper can live in `src/tui/input/mouse.rs` if it only classifies/accumulates mouse scrolls.
- Why: Trackpads emit many small scroll events; current loop handles one event then redraws, causing unnecessary full-frame renders.
- Acceptance criteria:
  - Consecutive `MouseEventKind::ScrollUp` / `ScrollDown` events for same hovered scroll target are applied as one logical scroll operation per burst.
  - Non-scroll mouse events, key events, paste events, resize events, and modal interactions keep existing order semantics.
  - Scroll burst does not cross pane/modal target boundaries.
- Guardrails:
  - Do not block waiting for more input. Only drain immediately available events with zero-duration poll.
  - If zero-poll lookahead reads the first non-coalescible event, process it immediately after the scroll batch or store it in a one-item pending-event slot for the next dispatch; never drop or reorder it past later events.
  - Do not coalesce clicks, drags, copy-selection mouse-up, key, paste, resize, or provider/TUI channel events.
  - Do not change terminal lifecycle or worker/channel behavior.
- Verification:
  - Add unit tests in `src/tui/input/mouse.rs` or `src/tui/mod.rs` for two same-target wheel events becoming one batched scroll delta.
  - Add test proving scroll events separated by a click are not reordered or merged.

### Task 1.2 — Let mouse scroll handlers accept row deltas

- What: Add `rows` parameter or batch-specific helper for scroll paths instead of hardcoding `MOUSE_WHEEL_SCROLL_ROWS` per event.
- Where: `src/tui/input/mouse.rs::handle_mouse_event`; `src/tui/state/mod.rs::{scroll_transcript_*_by, scroll_activity_tree_*_by, scroll_detail_*_by, scroll_prompt_*_by, scroll_help_*_by}`; modal/git scroll helpers as needed.
- Why: Coalesced events need one state mutation using accumulated rows, not N repeated mutations/redraws.
- Acceptance criteria:
  - One wheel notch still scrolls existing `MOUSE_WHEEL_SCROLL_ROWS` rows.
  - N coalesced notches scroll `N * MOUSE_WHEEL_SCROLL_ROWS` rows and clamp at bounds.
  - Existing mouse tests pass with updated expectations only where behavior intentionally changes.
- Guardrails:
  - Keep `MOUSE_WHEEL_SCROLL_ROWS` as user-feel constant.
  - Do not alter keyboard scroll increments.
- Verification:
  - Update existing `mouse_wheel_scrolls_hovered_scrollable_pane` coverage.
  - Add transcript and detail clamp tests for batched scroll larger than overflow.

## Phase 2 — Burst-aware redraw throttle

### Task 2.1 — Track redraw reason and throttle scroll-only redraws

- What: Replace bare `needs_redraw: bool` with minimal redraw intent that distinguishes immediate redraws from scroll-only redraws; draw scroll bursts at most once per frame interval while still drawing final/coalesced result.
- Where: `src/tui/mod.rs::MissionControlApp::run`; `should_draw_frame`; constants near `EFFECT_FRAME_INTERVAL`.
- Why: Coalescing removes intra-loop churn; throttle prevents continuous trackpad streams from forcing full redraw faster than terminal frame rate.
- Acceptance criteria:
  - Non-scroll changes draw immediately as today: provider output, activity updates, effects, prompt cursor, resize, key input, paste, model/login/session state.
  - Scroll-only changes during burst draw no faster than configured frame interval (reuse `EFFECT_FRAME_INTERVAL` unless code clarity needs `SCROLL_FRAME_INTERVAL`).
  - Final scroll position is drawn after burst quiets via explicit pending-scroll intent plus frame deadline or quiet deadline.
- Guardrails:
  - Do not starve `TuiEvent::Done`, `RunFinished`, errors, activity completion effects, or assistant reveal effects.
  - Do not throttle copy-to-clipboard toast feedback.
  - Keep redraw logic local; no async runtime or extra thread.
- Verification:
  - Add unit tests for `should_draw_frame`/new redraw-intent helper: immediate redraw bypasses throttle; scroll-only redraw respects interval; effects redraw still works.
  - Manual smoke after implementation: rapid trackpad scroll in transcript and activity panes remains responsive and does not lag final position.

## Phase 3 — Remove activity `visible_nodes()` hot-path clones

### Task 3.1 — Add borrow/count helpers for visible activity nodes

- What: Add helper(s) that return cached visible-node count and allow scoped borrowed access without cloning whole vector.
- Where: `src/tui/state/mod.rs::{cached_visible_nodes, visible_nodes}`; new helpers like `visible_node_count`, `visible_node_at`, or `selected_visible_activity`.
- Why: `visible_nodes()` clones `Vec<(usize, ActivityId)>`; hot render/update paths only need length, index lookup, or iteration.
- Acceptance criteria:
  - `visible_nodes()` either becomes test-only/compat helper or no longer used in render/update hot paths.
  - `VisualPacer::apply_next_activity_step` uses count helper, not clone.
  - `render/activity.rs::{draw_tree, activity_tree_row_area}` already use `cached_visible_nodes`; keep borrowed pattern.
- Guardrails:
  - Do not hold `RefCell` borrow across mutations. Scope borrows tightly before state mutation.
  - Do not expose public API from crate for internal cache.
- Verification:
  - `rg "visible_nodes\(\)" src/tui` shows only intentionally retained test/helper uses or call sites with explicit justification.
  - Add/adjust tests for `selected_activity_id`, `click_activity_tree_row`, collapse/expand paths.

### Task 3.2 — Update input/state paths to avoid clone loops

- What: Replace clone-heavy calls in `select_activity_id`, `click_activity_tree_row`, `activity_tree_scroll_overflow`, `normalize_selection_after_visible_change`, and input `select_status`/expand-all loops with borrowed helper usage or narrowly cloned IDs only when mutation follows.
- Where: `src/tui/state/mod.rs`; `src/tui/input/mod.rs`; `src/tui/mod.rs::VisualPacer::apply_next_activity_step`.
- Why: Activity tree can be large under subagent/tool floods; cloning full visible list per event is avoidable.
- Acceptance criteria:
  - Only single `ActivityId` clones remain where needed to mutate selection/expanded state.
  - No borrow checker workarounds that clone entire visible vector.
- Guardrails:
  - Preserve selection normalization and expansion behavior.
  - Keep activity cache invalidation exact: root/child expansion changes invalidate visible nodes; selected detail invalidates only selected-detail cache.
- Verification:
  - Run focused tests: `cargo test activity_tree` and `cargo test modifier_bindings_trigger_activity_actions`.

## Phase 4 — Decouple activity wheel scroll from selection

### Task 4.1 — Make wheel scroll move viewport only

- What: Change mouse wheel scroll for activity tree so it updates `activity_scroll` viewport offset without changing `selected` or resetting detail scroll.
- Where: `src/tui/state/mod.rs::{scroll_activity_tree_up_by, scroll_activity_tree_down_by, activity_tree_render_scroll, keep_activity_selection_in_scroll_window}`; `src/tui/input/mouse.rs` activity tree scroll arms.
- Why: Wheel scroll is viewport navigation. Current behavior mutates selected activity and resets detail pane, making trackpad scroll noisy and surprising.
- Acceptance criteria:
  - Mouse wheel over Activity tab changes visible activity rows but leaves `selected_activity_id()` unchanged.
  - `detail_scroll` is unchanged by wheel-only viewport scroll.
  - Clicking visible row still changes selection and resets detail scroll when selection changes.
  - Keyboard `Alt-J` / `Alt-K` still changes selection and keeps selection visible.
- Guardrails:
  - Preserve tail-follow behavior when new activity arrives and user is at tail.
  - Do not decouple Git file list behavior unless needed for shared helper correctness; Git selection currently owns diff refresh behavior.
- Verification:
  - Update `mouse_wheel_scrolls_hovered_scrollable_pane` expected selected value: activity wheel changes `activity_scroll`, not `selected`.
  - Add test: selected activity detail text and `detail_scroll` survive activity wheel scroll.
  - Add keyboard test: moving selection after mouse-scroll re-centers/keeps selected visible.

### Task 4.2 — Split viewport scroll from selection-visible adjustment

- What: Introduce explicit method such as `ensure_activity_selection_visible(visible_rows)` for keyboard/click/programmatic selection paths; remove selection correction from `activity_tree_render_scroll`.
- Where: `src/tui/state/mod.rs`; `src/tui/input/mod.rs` after MoveSelectionUp/Down and status select; `select_activity_id` and collapse/expand normalization paths.
- Why: Render function should reflect viewport offset, not secretly override it based on selection.
- Acceptance criteria:
  - `activity_tree_render_scroll` clamps only to overflow.
  - Keyboard selection paths call selection-visible helper.
  - Selection can be offscreen after mouse wheel scroll until user clicks/uses keyboard.
- Guardrails:
  - Effects targeting should return `None` for offscreen selected/activity rows as today via visible range.
  - Do not reset detail scroll unless selected ID changes.
- Verification:
  - Add unit test for `activity_tree_render_scroll` returning viewport offset even when selected row is outside viewport.

## Phase 5 — Avoid full transcript cached-line clone on every draw

Phase boundary: this phase removes the full-vector clone first. It may materialize a visible-only vector as an interim draw path. Phase 7 owns the fuller viewport/card-range API and should replace any interim helper rather than adding a parallel permanent path.

### Task 5.1 — Stop cloning cached transcript lines for render

- What: Replace `MissionControlState::cached_transcript_lines(&self) -> Vec<Line<'static>>` with borrowed/scoped rendering path or a viewport renderer that materializes only visible lines.
- Where: `src/tui/state/mod.rs::cached_transcript_lines`; `src/tui/render/transcript.rs::draw_transcript`; `src/tui/transcript.rs::TranscriptRenderCache`.
- Why: Current code clones full cached `Vec<Line>` every draw before passing to `Paragraph`.
- Acceptance criteria:
  - Full cached `Vec<Line>` is not cloned for ordinary transcript draw.
  - Selection rendering still applies highlight correctly.
  - Empty transcript placeholder still renders.
- Guardrails:
  - Keep Ratatui lifetime constraints simple; if `Paragraph` cannot borrow from `RefCell` ergonomically, prefer materializing only the visible viewport rather than cloning full transcript.
  - Do not remove copy/selection hit-testing correctness.
- Verification:
  - `rg "rendered_lines.clone\(|cached_transcript_lines" src/tui` shows no full-vector clone in draw path.
  - Existing transcript render tests pass: activity button rendering, wide/compact selection, code gutter selection, latest-line tail behavior.

## Phase 6 — Per-card Markdown/render cache

### Task 6.1 — Add card-level projection/render cache

- What: Cache projected transcript cards and assistant Markdown render output per entry/card identity and width/layout mode.
- Where: `src/tui/transcript.rs::TranscriptRenderCache`; `src/tui/transcript_cards.rs::{project_cards, project_entry, assistant_card, visual_lines}`; `src/tui/state/mod.rs::invalidate_transcript_cache`.
- Why: Assistant Markdown rendering (`render(..., RenderInputKind::Markdown)`) is expensive and currently recomputed for all assistant cards when visual lines are rebuilt.
- Acceptance criteria:
  - Unchanged transcript entries reuse cached card render across redraws at same content identity.
  - Active streaming assistant invalidates only active assistant card; completed historical cards stay cached.
  - Tool/activity-linked cards invalidate when linked activity preview/status changes.
  - Width-specific visual wrapping is cached separately from content projection.
- Guardrails:
  - Cache key must include entry index plus content marker/hash; drained transcript indices must not reuse wrong content.
  - Do not cache secret-bearing unsanitized text; cache only sanitized/projected render data already safe for TUI.
  - Keep cache invalidation conservative before clever; correctness beats stale display.
- Verification:
  - Add tests proving changing one transcript entry invalidates only that entry's rendered card data if implementation exposes a test counter/harness.
  - Add tests for active assistant streaming preview truncation and final full render after completion.
  - Existing transcript card tests must pass.

### Task 6.2 — Preserve card/link correctness under activity updates

- What: Ensure activity-linked transcript cards refresh when `transcript_activity_links`, activity node status, metadata, preview, or subagent children change.
- Where: `src/tui/state/activity_state.rs::apply_activity_event`; `src/tui/state/mod.rs::{update_tool_transcript, finish_tool_transcript, normalize_transcript_indices_after_drain}`; `src/tui/transcript_cards.rs::tool_card`.
- Why: Per-card cache can otherwise stale tool status/body/activity button metadata.
- Acceptance criteria:
  - Tool status changing running→success updates transcript card header/body.
  - Parallel subagent child rows update card children without stale metadata.
  - Transcript activity button hit targets remain correct after cache reuse.
- Guardrails:
  - Do not invalidate all transcript cache for unrelated activity events unless linked transcript cards exist and affected activity is linked/descendant.
  - If precise invalidation becomes risky, use conservative invalidation for activity-linked cards only.
- Verification:
  - Add/adjust tests in `src/tui/transcript_cards.rs` for linked tool card updates and subagent child updates after activity events.

## Phase 7 — Transcript virtualization

### Task 7.1 — Render only visible transcript visual rows

- What: Add viewport-based transcript visual-line generation that skips cards/lines before visible range and stops after visible range plus small overscan for wrapping/effects.
- Where: `src/tui/render/transcript.rs::draw_transcript`; `src/tui/transcript_cards.rs` new viewport API; `src/tui/state/mod.rs::{transcript_visual_rows, transcript_render_scroll, transcript_text_position_for_cell, transcript_activity_button_for_cell}`.
- Why: Passing full transcript content to `Paragraph` forces Ratatui and our code to process offscreen history on every scroll frame.
- Acceptance criteria:
  - `draw_transcript` constructs only visible `Line` values for `text_area.height` visual rows at current `render_scroll`.
  - `Paragraph::scroll` is removed or set to `(0, 0)` for already-windowed content.
  - Tail-pinned latest transcript row remains visible at widths covered by existing tests.
  - Scroll label still reports correct scrollback/overflow using cached total visual rows.
- Guardrails:
  - Preserve word wrapping assumptions. Existing code pre-wraps decorated card rows; virtualization must keep row math identical.
  - Do not virtualize selection/copy by breaking `transcript_visual_text` semantics; selection may use a slower full path while active if needed.
  - Effects target area functions may use viewport API but must still return `None` for offscreen targets.
- Verification:
  - Existing transcript tests pass: `wide_transcript_visual_rows_match_rendered_wrapping_and_tail_at_48_and_80`, selection tests, activity button hit-testing tests.
  - Add test with 500 transcript entries: rendering at bottom does not include top-only sentinel text in TestBackend buffer.

### Task 7.2 — Virtualize effect target lookup

- What: Update effect-target helpers to avoid building full visual lines where possible and to use the same viewport/card range computation as draw.
- Where: `src/tui/render/transcript.rs::{running_transcript_card_target_areas, transcript_card_target_area, assistant_reveal_target_area}`.
- Why: Effects can still trigger full transcript projection during scroll/run updates even after draw virtualization.
- Acceptance criteria:
  - Target lookup for visible card computes area using viewport/windowed lines.
  - Offscreen card lookup returns `None` without rendering all unrelated cards.
  - Running card effects continue for visible running tool/subagent cards.
- Guardrails:
  - Keep effect visibility checks (`selection.is_some()`, `transcript_effects_visible`) unchanged.
  - Preserve minimum width guards.
- Verification:
  - Existing assistant reveal and transcript card effect target tests pass.
  - Add offscreen target test with large transcript ensuring `None` for top card while bottom-pinned.

## Phase 8 — Move owned scroll offsets to `usize`

### Task 8.1 — Convert owned scroll fields from `u16` to `usize`

- What: Change owned scroll offsets to `usize`; convert only when passing to Ratatui `Paragraph::scroll` or crossterm geometry APIs.
- Where:
  - `src/tui/state/mod.rs`: `prompt_scroll`, `transcript_scroll`, `activity_scroll`, `detail_scroll`, `help_scroll`.
  - `src/tui/state/modal.rs`: `SessionPickerState::preview_scroll`, `SystemPromptModalState::scroll`.
  - `src/tui/state/git_state.rs`: `GitPaneState::{list_scroll, diff_scroll}`.
  - `src/tui/prompt.rs::PromptEdit::scroll` and scroll helpers.
  - Any tests assigning scroll offsets.
- Why: `u16` saturates large scrollback and conflates state storage with widget boundary type.
- Acceptance criteria:
  - Owned scroll state uses `usize` everywhere practical.
  - Public/internal methods can still accept `visible_rows: u16` and `wrap_width: u16` from terminal geometry.
  - Functions that feed Ratatui return `u16` via a single saturating conversion helper at widget boundary.
- Guardrails:
  - Do not convert picker selected indices; they already use `usize` where appropriate.
  - Do not persist scroll offsets.
  - Avoid sweeping unrelated integer rewrites.
- Verification:
  - `rg "_scroll: u16|scroll: &mut u16|preview_scroll: u16|diff_scroll: u16|list_scroll: u16" src/tui` has no owned-state matches except boundary/local Ratatui values with justification.
  - Existing state/input/modal/git tests compile and pass.

### Task 8.2 — Centralize saturating widget conversion

- What: Reuse or add one helper for `usize -> u16` conversion at Ratatui boundary.
- Where: Existing `src/tui/transcript.rs::usize_to_u16_saturating` or a TUI-local utility module; callers in transcript/activity/detail/git/prompt render-scroll methods.
- Why: Keeps large-scroll correctness and avoids ad hoc casts.
- Acceptance criteria:
  - No direct `as u16` conversions for owned scroll offsets.
  - Large scroll values clamp safely to overflow before widget conversion.
- Guardrails:
  - `Rect` dimensions remain `u16`; do not wrap terminal geometry in new types.
- Verification:
  - `rg "as u16" src/tui` reviewed; scroll-related casts removed or documented as geometry conversions.

## Phase 9 — Dead-code cleanup and documentation note

### Task 9.1 — Remove dead imports/helpers after refactor

- What: Delete unused helpers, imports, cache fields, tests fixtures, and compatibility shims introduced or made stale by the implementation.
- Where: All touched files: `src/tui/mod.rs`, `src/tui/input/mouse.rs`, `src/tui/state/mod.rs`, `src/tui/state/activity_state.rs`, `src/tui/state/git_state.rs`, `src/tui/state/modal.rs`, `src/tui/render/transcript.rs`, `src/tui/render/activity.rs`, `src/tui/transcript.rs`, `src/tui/transcript_cards.rs`, `src/tui/input/mod.rs`, `src/tui/prompt.rs`.
- Why: Repo instruction makes dead code priority; unused cache paths after virtualization will hide future regressions.
- Acceptance criteria:
  - No unused imports, unused private functions, stale test-only helpers, or dead cache fields remain.
  - `cargo check` reports no warnings.
- Guardrails:
  - Verify file references before deleting any file. This plan does not require file deletion.
- Verification:
  - `cargo check`.
  - `rg` checks listed in previous tasks.

### Task 9.2 — Record new scroll architecture learnings if discovered

- What: If implementation uncovers durable scroll/cache architecture constraints not already captured, update root `AGENTS_CUSTOM.MD` with one concise note.
- Where: `AGENTS_CUSTOM.MD`.
- Why: Repo instruction asks future-discovered learnings to be easy to find.
- Acceptance criteria:
  - Either a short `AGENTS_CUSTOM.MD` note exists, or implementation summary states no new durable learning was discovered.
- Guardrails:
  - Do not edit generated `AGENTS.md` files.
  - Keep note factual and specific.
- Verification:
  - `git diff -- AGENTS_CUSTOM.MD` reviewed if changed.

## Verification Commands

Run after implementation:

```bash
cargo fmt --check
cargo check
cargo test
```

Focused checks to run while iterating:

```bash
cargo test mouse_wheel_scrolls_hovered_scrollable_pane
cargo test activity_tree
cargo test transcript_cards
cargo test render::transcript
cargo test git_keyboard_selection_scroll_keeps_selected_row_visible
```

Manual smoke checks:

- Rapid trackpad scroll transcript pane: smooth movement, no visible lag after burst, selection/copy still works.
- Rapid trackpad scroll activity tree: viewport moves, selected activity/detail remain stable until click/keyboard selection.
- Click activity row after mouse scroll: selection updates, detail resets only on actual selected activity change.
- Long assistant Markdown transcript: bottom-pinned latest line visible; scrolling top/middle/bottom preserves card borders, code gutters, and activity buttons.

## Risks / Rollback Strategy

- Risk: Virtualization can break selection/copy byte mapping. Rollback: keep full-path selection rendering/hit-testing while virtualizing non-selection draw first.
- Risk: Per-card cache can show stale tool/subagent state. Rollback: conservative invalidation of all activity-linked transcript cards before optimizing further.
- Risk: Event coalescing can reorder input. Rollback: only coalesce immediately adjacent scroll events from same pane and stop at first non-scroll event.
- Risk: Activity selection visibility changes can affect keyboard UX. Rollback: keep explicit `ensure_activity_selection_visible` on every keyboard/programmatic selection path.
- Risk: `usize` migration can create noisy diffs. Rollback: migrate owned pane offsets first, then modal/git offsets in same branch only after tests pass.

## Success Criteria

- Wheel bursts cause one bounded set of state mutations/redraws rather than per-event full redraws.
- Transcript draw path does not clone/render full history for ordinary viewport draw.
- Historical assistant Markdown cards are cached and reused until content changes.
- Activity tree rendering/update hot paths do not clone full `visible_nodes` vectors.
- Activity mouse-wheel scroll no longer changes selected activity or resets detail pane.
- Owned scroll offsets are `usize`; Ratatui `u16` conversion is localized.
- `cargo fmt --check`, `cargo check`, and `cargo test` pass.
