# TUI FPS Fixes Batch 2 Plan

## Objective

Implement next Mission Control TUI FPS batch:

1. Transcript cache marker optimization.
2. Git diff render offload/windowing.
3. Activity detail preview windowing.
4. Debug-only TUI perf counters.

Preserve blocking/synchronous runtime, TUI display-only state boundary, public API, redaction, terminal lifecycle, and existing tests.

## Documentation Decisions

- PRD: skipped. Performance/diagnostic implementation batch for existing TUI behavior; no new product surface.
- RFC: skipped. Existing `docs/plans/tui-fps-fixes.md` selected this follow-up batch; approaches below stay inside established TUI architecture.
- ADR: skipped. No async runtime, dependency, persistence schema, CLI contract, public API, or subsystem boundary change.

## Evidence Snapshot

- **Observed:** `Cargo.toml` pins Rust 2024, `ratatui = 0.30`, `crossterm = 0.29`; runtime stays blocking/synchronous.
- **Observed:** Batch 1 landed at `f21a5d5` and added startup deferral, budgeted drain, streaming/plain-tail transcript behavior, async session/footer work, and render profiling harness.
- **Observed:** `src/tui/transcript_cards/visual_lines.rs::cached_visual_lines_ref` computes `transcript_cards_marker(state)` by folding every transcript entry before each visible-lines cache lookup.
- **Observed:** `src/tui/state/layout.rs::transcript_visual_rows` calls `cached_visual_lines_ref`, so scroll overflow/render-scroll checks can trigger full transcript marker folding even when visual-line cache is valid.
- **Observed:** `src/tui/state/git_state.rs::replace_diff_text` renders complete Git diff on UI thread; `src/tui/render/git.rs::draw_diff_detail` clones full `diff_display_lines` each frame.
- **Observed:** Git diff text is collected on a background thread in `src/tui/controller/app/git.rs::spawn_git_refresh_worker`; only projection/render application remains UI-thread heavy.
- **Observed:** `src/tui/render/activity.rs::draw_detail` clones/maps full selected activity body every frame; `detail_body_visual_rows` caches total body visual rows but computes via full `plain_projection` first.
- **Observed:** `ActivityDetailCache` already isolates selected detail state and has per-width `body_visual_rows`, giving a natural window/cache extension point.
- **Observed:** Current profiling harness is test/maintainer-only; no live TUI debug counters exist for drain time, render time, projected cards, or channel backlog.
- **Inferred:** Highest leverage order is marker removal first, then Git/activity windowing, then perf counters to measure next bottleneck.
- **Unknown:** Real terminal I/O/paint ceiling remains outside TestBackend metrics; perf counters should label process-side timings only.

## Required Preflight

**What:** Implementer reads local guidance and target files before edits.

**Where:**
- `AGENTS_CUSTOM.MD`
- `src/AGENTS.md`
- `src/tui/AGENTS.md`
- `src/tui/state/AGENTS.md`
- `src/tui/render/AGENTS.md`
- `src/tui/controller/AGENTS.md`
- Target files listed under each fix.

**Why:** Fixes cross render projection, state cache invalidation, event drain, and background worker seams.

**Acceptance criteria:** Implementation notes show target guidance was read before production edits.

**Guardrails:** No async runtime, no new dependency, no public API widening, no provider/session/tool policy moved into TUI render/state.

**Verification:** Read evidence in implementation notes; no command required.

## Implementation Order

1. **Transcript cache marker optimization** — smallest change, removes full-history marker fold in a hot path.
2. **Git diff render offload/windowing** — removes UI-thread diff projection and full diff clone per frame.
3. **Activity detail preview windowing** — reuses same viewport-window pattern for selected activity body.
4. **TUI perf counters** — add after hot paths stabilize so counters measure post-fix behavior.
5. **Cleanup + full verification** — remove dead imports/helpers and run full checks.

## Parallelization Plan

| Workstream | Fixes | Parallelizable? | Notes |
| --- | --- | --- | --- |
| Transcript cache | 1 | Yes | Mostly `visual_lines.rs`, state invalidation, transcript cache structs/tests. Avoid concurrent edits with perf projected-card counter in `projection.rs` until merged. |
| Git pane | 3 | Yes | Touches Git collector/controller/state/render. Independent from activity detail. |
| Activity detail | 4 | Yes | Touches activity/state/render tests. Avoid changing shared `display_line_to_tui_line` while Git work is active unless coordinated. |
| Perf counters | 7 | Last | Cross-cuts drain/render/transcript projection; land after other fixes to avoid merge churn and false baselines. |

If multiple implementers work in parallel: land transcript + Git + activity branches independently, then rebase perf counters on combined result.

## Fix 1 — Transcript Cache Marker Optimization

### Task 1.1 — Replace folded transcript marker with generation marker

**What:** Stop folding every transcript entry for every `cached_visual_lines_ref` lookup. Use a cheap generation number that increments on transcript visual projection invalidation.

**Where:**
- `src/tui/state/mod.rs`
  - `MissionControlState` fields.
  - `invalidate_transcript_cache`.
  - `invalidate_transcript_visual_projection_cache`.
  - `invalidate_transcript_entry_cache` / `invalidate_transcript_entries_cache`.
  - `invalidate_transcript_append_cache`.
  - `invalidate_transcript_changed_entry_cache`.
- `src/tui/transcript_cards/visual_lines.rs`
  - `cached_visual_lines_ref`.
  - remove `transcript_cards_marker` hot-path fold.
- `src/tui/transcript.rs`
  - `CachedTranscriptVisualLines` marker field if needed.
  - `TranscriptRenderCache` clear/evict helpers if returning invalidation booleans is cleaner.

**Why:** Visible-line cache validation should be O(1). Current marker fold is O(transcript entries) even when cached lines are valid, and scroll/render paths call this repeatedly.

**Approach:**
- Add crate-private visual projection generation to `MissionControlState`, e.g. `transcript_visual_generation: Cell<u64>` or equivalent interior-mutability marker.
- Increment generation whenever visual projection could change:
  - full transcript cache clear,
  - visual projection clear,
  - entry/card eviction for changed transcript row,
  - append/truncation/drain paths,
  - activity-linked transcript invalidation when affected entries are non-empty.
- Store generation in `CachedTranscriptVisualLines` instead of folded `cards_marker`.
- In `cached_visual_lines_ref`, check only `{width, generation, active}`.
- Remove `transcript_cards_marker` and its imports (`hash_combine`, `transcript_card_content_marker`) from `visual_lines.rs` if no longer used there.
- Keep per-entry `content_marker` inside `projection.rs` for card cache correctness; this fix replaces only full-transcript visual-lines marker folding.
- If `TranscriptRenderCache::evict_cards` remains the invalidation gate, make it return `bool` or pre-collect entry indices in state so generation bumps only when work is real.

**Acceptance criteria:**
- `cached_visual_lines_ref` performs no iteration over `state.transcript` when cached lines for `{width, active, generation}` already exist.
- Any transcript append, truncation, active assistant/thinking update, changed entry, activity-linked card update, session reset, or full cache clear invalidates cached visual lines through generation bump and cache clear.
- Focus change still refreshes active/inactive styles via existing `active` cache key.
- Selection path remains uncached/full as today.
- Tail and scrollback windowing from batch 1 still project only visible card windows.
- No stale activity button/status/body after linked activity events.

**Guardrails:**
- Do not remove per-card content markers; they protect projected-card cache correctness.
- Do not recompute stable hashes for all transcript entries in `cached_visual_lines_ref`.
- Do not widen `MissionControlState` outside crate-private TUI state.
- Do not over-invalidate unrelated activity events when `transcript_activity_links` has no affected entry.
- Do not persist generation markers.

**Verification:**
- Add focused state/transcript tests:
  - cached visual-line lookup after warm cache does not call full marker/fold path; use a test counter or absence of marker function plus behavior test.
  - appending a transcript entry changes generation and refreshes width cache.
  - mutating active assistant row invalidates one entry and refreshes visual cache.
  - linked activity update invalidates only affected transcript activity entry.
  - unrelated activity event with no affected link does not bump generation.
- Existing tests that must keep passing:
  - `draw_transcript_tail_window_does_not_project_all_entries`
  - `draw_transcript_scrollback_window_does_not_project_all_entries`
  - transcript cache invalidation tests in `src/tui/state/tests/transcript.rs`.
- Focused commands:
```bash
cargo test transcript_cache
cargo test draw_transcript_tail_window_does_not_project_all_entries
cargo test draw_transcript_scrollback_window_does_not_project_all_entries
cargo test transcript_cards
```

## Fix 3 — Git Diff Render Offload + Windowing

### Task 3.1 — Move Git diff projection off UI thread

**What:** Render Git diff text into display lines in the Git worker before sending `TuiEvent::GitRefresh`, so UI drain only swaps precomputed projection.

**Where:**
- `src/tui/git.rs`
  - `collect_diff` stays text collection/redaction.
  - add or call a `RenderedGitDiff`/`GitDiffProjection` helper only if collector owns projection construction.
- `src/tui/state/git_state.rs`
  - create `RenderedGitDiff` or equivalent display-only struct if better state-local.
  - split `replace_diff_text` into small-text synchronous path and `replace_rendered_diff` path.
- `src/tui/controller/app/git.rs`
  - `spawn_git_refresh_worker` renders selected diff before sending event.
- `src/tui/mod.rs`
  - update `TuiEvent::GitRefresh { diff: ... }` type if needed.
- `src/tui/controller/drain.rs`
  - `apply_git_refresh_result` applies pre-rendered diff.

**Why:** Large diff syntax projection currently runs during event drain on UI thread, blocking input/draw despite Git collection already running in a worker.

**Approach:**
- Introduce internal display-only projection type, e.g.:
  - `text: String` for state/debug/tests.
  - `lines: Vec<Line<'static>>` or `Vec<DisplayLine>`.
  - `line_widths: Vec<usize>` for scroll overflow/windowing, derived from rendered display lines (`DisplayLine::plain_text()` or final `Line` text), not raw diff text, so wrap metadata matches actual pane content.
- Put conversion from `DisplayLine` to `Line<'static>` in one reusable helper; avoid duplicate theme mapping.
- Worker path:
  - `collect_diff(&cwd, &row)` returns redacted `String` as today.
  - immediately render projection using existing `looks_like_diff` semantics.
  - send projection in `TuiEvent::GitRefresh`.
- UI loading/empty/status messages can keep synchronous `replace_diff_text("Loading Git diff…")` because they are tiny.
- Preserve stale request-id behavior and `GitRefreshCoordinator` coalescing.

**Acceptance criteria:**
- Successful Git refresh with selected diff sends pre-rendered diff projection to UI.
- UI drain for large selected diff does not call `render(&diff_text, RenderInputKind::Diff)`.
- Loading/status/clean messages still show immediately.
- Redaction still happens before projection/state storage.
- Stale Git refresh result still ignored by request id.

**Guardrails:**
- Do not call Git commands from UI thread.
- Do not mutate `MissionControlState` from worker.
- Do not move Git truth into render code; source text remains state/debug display only.
- Do not weaken `DIFF_OUTPUT_CAP`, timeout, path traversal, symlink, or external diff protections.
- Do not add async runtime.

**Verification:**
- Add tests:
  - `RenderedGitDiff::from_text` classifies diff/plain with existing markers.
  - `GitRefresh` event with rendered diff updates `diff_text`, projected lines, widths, and resets `diff_scroll`.
  - stale Git refresh result does not apply projection.
  - worker-generated selected diff event carries rendered projection for changed file.
- Existing tests:
  - `git_refresh_result_updates_pane`
  - `stale_git_refresh_result_is_ignored`
  - Git collector tests in `src/tui/git.rs`.
- Focused commands:
```bash
cargo test git_refresh
cargo test git_diff
cargo test git_tab_renders_changed_files_and_selected_diff
```

### Task 3.2 — Window rendered Git diff lines per frame

**What:** Stop cloning full `diff_display_lines` in `draw_diff_detail`; materialize only lines intersecting the visible wrapped viewport.

**Where:**
- `src/tui/state/git_state.rs`
  - `visible_diff_lines` or `diff_visible_window` helper.
  - cached per-width line row metadata if needed.
- `src/tui/render/git.rs`
  - `draw_diff_detail` uses visible window instead of `state.git_pane.diff_display_lines.clone()`.

**Why:** Offloaded projection removes one UI stall, but full `Vec<Line>` clone per frame still scales with diff size.

**Approach:**
- Add `GitDiffVisibleWindow { lines: Vec<Line<'static>>, scroll_offset: usize }`.
- Use existing `diff_render_scroll(visible_rows, wrap_width)` as visual-row start.
- Walk rendered lines with `diff_line_widths`/per-width row counts to:
  - skip lines above viewport,
  - include lines until viewport end plus small overscan if needed,
  - set `scroll_offset` for first partially visible line.
- Render `Paragraph::new(window.lines).scroll((usize_to_u16_saturating(window.scroll_offset), 0))`.
- Keep `diff_visual_rows` cached total row count for scroll overflow.

**Acceptance criteria:**
- `draw_diff_detail` never clones full `diff_display_lines` for ordinary draw.
- Large diff frame clone/render cost scales with visible pane height, not total diff line count.
- Scroll behavior and bounds match existing `diff_render_scroll` tests.
- Wrapped long lines still scroll correctly with partial first-line offset.
- Tiny panes return without panic.

**Guardrails:**
- Do not break selected-file title or file list behavior.
- Do not alter Git status collection semantics.
- Do not use approximate row math if it regresses existing scroll tests; prefer cached per-line `ratatui_wrapped_visual_rows` if exactness is required.

**Verification:**
- Add tests:
  - large diff visible window returns bounded line count near viewport height.
  - scrolling down shows later diff lines and hides initial sentinel.
  - wrapped long diff line sets non-zero scroll offset when viewport starts mid-line.
  - `draw_diff_detail` tiny pane still no-panic.
- Existing tests:
  - `git_diff_scroll_is_bounded`
  - `git_diff_rebuilds_cached_lines_and_visual_rows_on_replace`
  - `git_tab_renders_untracked_file_contents`.

## Fix 4 — Activity Detail Preview Windowing

### Task 4.1 — Add selected activity body wrap/window cache

**What:** Avoid cloning/rendering full selected activity body on every detail draw. Cache per-width body row metadata and return only visible body lines.

**Where:**
- `src/tui/state/mod.rs`
  - `ActivityDetailCache`.
  - `ensure_selected_activity_detail_cache`.
  - `selected_activity_body_lines` call sites or replacement helper.
  - `detail_body_visual_rows`.
  - new `selected_activity_body_window` helper.
- `src/tui/render/activity.rs`
  - `draw_detail` body pane rendering.

**Why:** Long tool outputs/diffs are already bounded for activity preview storage, but selected detail can still have hundreds/thousands of display lines. Current render path clones/maps the full body each frame.

**Approach:**
- Extend `ActivityDetailCache` with per-width body wrap cache, e.g.:
  - `total_rows: usize`,
  - `line_rows: Vec<usize>`,
  - `row_starts: Vec<usize>` for binary search.
- Build body wrap metadata lazily per `wrap_width` from `body_lines` using `DisplayLine::plain_text()` and `transcript::ratatui_wrapped_visual_rows` per line.
- Replace `detail_body_visual_rows` full `plain_projection(&body_lines)` with cached total rows.
- Add `selected_activity_body_window(body_height, wrap_width)` returning:
  - only `DisplayLine` or `Line<'static>` values intersecting `detail_render_scroll(body_height, wrap_width)`.
  - `scroll_offset` for first partially visible wrapped line.
- In `draw_detail`, keep summary path simple; body path uses window helper and maps only visible body lines to TUI lines.
- Keep existing summary-visible/body-scroll split.

**Acceptance criteria:**
- Selected activity body draw clones/converts only visible body lines, not all `body_lines`.
- Detail scroll overflow uses cached total body rows and does not allocate full plain projection each frame.
- Summary lines remain always visible while body scrolls.
- Long activity detail still renders all lines when scrolled through; no truncation beyond existing preview caps.
- Embedded diff styling in body remains intact.
- Cache invalidates when selected activity changes, selected node metadata/preview changes, or activity cache is cleared.

**Guardrails:**
- Do not recompute activity detail from raw node on every draw.
- Do not drop existing redaction/sanitization.
- Do not flatten `DisplayLine` into plain text for rendering; only use plain text for row measurement.
- Do not change activity tree selection/follow-tail behavior.
- Do not hold `RefCell` borrows across render calls that need mutable state.

**Verification:**
- Add tests:
  - long selected activity detail window returns bounded line count for small viewport.
  - scrolling selected detail shows later sentinel and hides earlier sentinel.
  - embedded diff body line styles survive windowing.
  - selected activity update invalidates body window cache.
  - `detail_body_visual_rows` cache reused for same width and rebuilt for new width.
- Existing tests:
  - `selected_activity_detail_keeps_summary_visible_while_body_scrolls`
  - `selected_activity_detail_tiny_pane_does_not_panic`
  - `mixed_activity_detail_with_embedded_diff_uses_diff_styles`
  - `optimization_harness_renders_large_activity_detail_without_dropping_lines`.
- Focused commands:
```bash
cargo test selected_activity_detail
cargo test mixed_activity_detail_with_embedded_diff_uses_diff_styles
cargo test optimization_harness_renders_large_activity_detail_without_dropping_lines
```

## Fix 7 — Debug-Only TUI Perf Counters

### Task 7.1 — Add gated perf counter module

**What:** Add debug/test-only TUI performance counters for drain time, render time, projected cards, and channel backlog. Disabled path must not time, allocate, lock, or affect release builds.

**Where:**
- New `src/tui/perf.rs` or small `src/tui/controller/perf.rs`.
- `src/tui/mod.rs` module declaration.
- `src/tui/state/mod.rs` optional debug snapshot field if counters are displayed.
- `src/tui/render/header.rs` if adding footer display.

**Why:** Future FPS work needs live evidence from actual TUI loop, not only ignored TestBackend profiling tests.

**Approach:**
- Compile all runtime counter storage and display under `#[cfg(any(test, debug_assertions))]`.
- Add release no-op shims under `#[cfg(not(any(test, debug_assertions)))]` so optimized builds compile away instrumentation.
- Gate actual collection behind env var, e.g. `MAGI_TUI_PERF=1` or `MC_TUI_PERF=1`, read once in `MissionControlApp::new` under debug/test only.
- When disabled:
  - no `Instant::now()` calls,
  - no formatting,
  - no allocations,
  - no card counter increments beyond compile-time no-op.
- Record compact rolling snapshot:
  - last/max drain microseconds,
  - last/max render/draw microseconds,
  - projected cards in last frame,
  - receiver backlog before/after drain and before draw,
  - optional frame counter.
- Prefer `Cell`/plain struct on UI thread. Avoid atomics/locks unless a worker thread truly writes a counter.

**Acceptance criteria:**
- Release build contains no live perf-counter fields or timing calls after `cfg` elimination.
- Debug build with env disabled does not call `Instant::now()` for perf measurements.
- Debug build with env enabled exposes drain/render/projected-card/backlog counters in a compact footer/status string or test-accessible snapshot.
- Counter display never mutates durable state/session history.
- Counter text is clearly diagnostic, e.g. `perf drain 0.4ms render 2.1ms cards 12 backlog 0/1024`.

**Guardrails:**
- Do not print to stdout/stderr while alternate screen is active.
- Do not make counters user-facing stable CLI/API.
- Do not add a config setting or persistence key.
- Do not use counters to throttle/drop critical events.
- Do not leak prompt/tool/diff contents in perf text.

**Verification:**
- Add tests under debug/test cfg:
  - disabled perf runtime does not update timings or projected-card counters.
  - enabled runtime records drain/render/backlog values when hooks are called.
  - footer/status includes perf text only when snapshot exists/enabled.
  - tests use a constructor/test-only enable flag instead of process env; if env parsing itself is tested, guard that test with a global mutex to avoid parallel Rust test races.
- Add release compile guard via `cargo check --release` if practical, or include in final optional checks.
- Focused commands:
```bash
cargo test tui_perf
cargo test footer_right_shows_version_without_update
cargo check --release
```

### Task 7.2 — Instrument drain/render/projected-card/backlog seams

**What:** Wire counters into existing hot seams without changing behavior.

**Where:**
- `src/tui/controller/app/mod.rs`
  - top-of-loop budgeted drain.
  - receiver-branch drain.
  - `terminal.draw` block.
  - `receiver.len()` backlog sampling.
- `src/tui/controller/drain.rs`
  - optional helper wrapping `drain_tui_events_budgeted` only if it keeps app loop cleaner.
- `src/tui/transcript_cards/projection.rs`
  - increment projected-card counter in `project_entry` when enabled.

**Why:** Counters must measure the places that changed in batch 1 and this batch: drain chunks, full draw, projected transcript cards, and queued events.

**Approach:**
- Wrap drain calls like `if perf.enabled() { measure } else { direct call }` to avoid timing when disabled.
- Reset per-frame projected-card counter immediately before `render::draw`; read it after draw completes.
- Sample `receiver.len()` before/after drain and before draw; label as approximate backlog because crossbeam length can change.
- Store latest snapshot on `MissionControlState` after draw so next frame can display it.

**Acceptance criteria:**
- Counters reflect the last completed frame/drain chunk, not stale startup defaults.
- Backlog value updates during event floods.
- Projected-card count remains low for transcript tail/scrollback tests after windowing.
- Tests enable counters through deterministic constructors/test hooks; any process-env parsing test is serialized with a global mutex to avoid parallel Rust test races.

**Guardrails:**
- Do not hold `Receiver` or state borrows across draw closure longer than current code.
- Do not make render functions mutate `MissionControlState` directly.
- Do not add expensive formatting inside frame path when disabled.

**Verification:**
- Add a TestBackend/controller seam test if available, or direct perf runtime unit tests plus transcript projection counter test.
- Existing drain-budget tests must pass.
- Run:
```bash
cargo test budgeted_drain
cargo test draw_transcript_tail_window_does_not_project_all_entries
cargo test tui_perf
```

## Cleanup Task — Dead Code and Regression Sweep

**What:** Remove unused imports/helpers/test counters made obsolete by the batch.

**Where:** All touched files, especially:
- `src/tui/transcript_cards/visual_lines.rs`
- `src/tui/transcript.rs`
- `src/tui/state/mod.rs`
- `src/tui/state/git_state.rs`
- `src/tui/render/git.rs`
- `src/tui/render/activity.rs`
- `src/tui/controller/app/git.rs`
- `src/tui/controller/app/mod.rs`

**Why:** Dead code is priority and perf code can leave stale counters/helpers if not cleaned.

**Acceptance criteria:**
- No unused imports, fields, functions, or stale test-only helpers remain.
- No `#[allow(dead_code)]`/`#[allow(unused)]` added as a workaround.
- No generated `AGENTS.md` files modified.

**Guardrails:**
- Verify references before deleting any file. This batch should not require file deletion.
- Keep changes surgical; no broad render architecture rewrite.

**Verification:**
```bash
cargo check
cargo clippy -- -D warnings
```

## Overall Acceptance Criteria

- Transcript visual-line cache validation is O(1) for cached width/focus/generation and no longer folds all transcript entries per lookup.
- Transcript cache invalidation remains correct for appends, truncation, streaming rows, changed entries, activity-linked cards, session reset, and focus style changes.
- Git diff projection for selected diff happens off UI thread for refresh results, and diff detail draw windows visible lines instead of cloning full diff every frame.
- Activity detail body draw windows visible lines and caches per-width row metadata; summary remains visible and embedded diff styling remains intact.
- Debug/test perf counters measure drain time, render/draw time, projected transcript cards, and channel backlog only when enabled; release/disabled path has no timing/allocation overhead.
- Runtime remains blocking/synchronous; no async runtime or new dependency.
- Public API unchanged.
- Redaction and control-sequence sanitization remain intact for transcript, Git diff, and activity detail.
- No dead imports/unused helpers/unused exports remain.

## Required Verification Commands

Run focused tests while iterating, then full verification:

```bash
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test
```

Repo note from `AGENTS_CUSTOM.MD`: if plain `cargo test` hits harness bounded-output broken pipe while listing many tests, rerun `cargo test --quiet` and report both the broken-pipe mode and quiet-suite result.

## Optional Diagnostic Checks

```bash
cargo test --release profile_tui_render_pipeline -- --ignored --nocapture
cargo check --release
```

Use render profile only for diagnostics; do not make benchmark numbers hard acceptance gates.

## Risks / Unknowns

- **Risk:** Generation marker invalidation misses a narrow transcript/activity mutation and shows stale cached lines. **Mitigation:** centralize generation bump in existing invalidation methods and add tests for append, changed entry, active assistant, activity-linked entry, and session reset.
- **Risk:** Windowed Git/activity row math diverges from Ratatui wrapping. **Mitigation:** prefer existing `ratatui_wrapped_visual_rows` per line for exact row metadata when width math is not enough; keep existing scroll tests.
- **Risk:** Moving diff projection into worker mixes projection with Git collection. **Mitigation:** keep projection type display-only and internal; collector still returns redacted text, worker assembles projection before event send.
- **Risk:** Perf counters perturb frame timing. **Mitigation:** compile out in release, no timing when disabled, compact formatting only when enabled.
- **Unknown:** Whether real terminal paint remains bottleneck after these process-side fixes. Perf counters and optional crossterm profiling should guide follow-up.

## Ready For Implementation

YES. Plan is scoped to TUI state/render/controller internals and has concrete verification.
