# Plan: migrate Mission Control scrolling to `tui-scrollview`

## Objective

Replace custom scroll offsets, clipping, and scroll rendering under `src/tui/` with `tui-scrollview` 0.6.7. Exclude `src/tui2/`. Preserve current keyboard, mouse, selection, follow-tail, wrapping, cursor, modal, and TestBackend behavior. Remove obsolete custom scroll code after callers migrate.

## Evidence and scope

Observed:

- `Cargo.toml` declares Ratatui 0.30 but does not directly declare `tui-scrollview`; `Cargo.lock` search did not find a `tui-scrollview` package entry. Verify dependency state before editing; add exact `tui-scrollview = "0.6.7"` and update lockfile if absent.
- `tui-scrollview` 0.6.7 exposes `ScrollView`, `ScrollViewState`, `ScrollViewState::set_offset`, `offset`, `scroll_up/down`, `scroll_page_up/down`, `scroll_to_top/bottom`, and `is_at_bottom`; `ScrollView` renders widgets into an offscreen content buffer and clips/render-scrolls it into a target area.
- Stable TUI state owns custom scroll state in `src/tui/state/mod.rs` and `src/tui/state/modal.rs`; input dispatch is in `src/tui/input/mod.rs`, `src/tui/input/modal.rs`, and `src/tui/input/mouse.rs`; render paths are in `src/tui/render/` and `src/tui/render/modals/`.
- Existing direction is inconsistent: transcript and prompt use `Paragraph::scroll`; detail/help/system-prompt/rewind/session-preview/usage use `Paragraph::scroll`; activity tree and picker/settings modal lists manually `skip(...).take(...)`; selected detail manually computes wrapped windows and partial offsets.
- Existing scroll offsets use reverse transcript semantics (`transcript_scroll = 0` means latest, render offset is overflow minus scrollback), while other panes use top-origin offsets. Preserve this externally visible behavior or explicitly translate it at the adapter boundary.

Excluded:

- Every path under `src/tui2/`.
- Prompt text editing/cursor visibility and autocomplete selection scrolling unless implementation proves they are content viewport scrolling. Keep cursor/edit invariants intact; only replace rendering/clipping state where safe.
- Activity selection semantics, picker selected-row semantics, transcript selection/copy mapping, modal focus routing, and terminal lifecycle.

## Migration tasks

### 1. Establish dependency/API baseline

**What:** Confirm crate resolution and compile-compatible API for `tui-scrollview` 0.6.7 with Ratatui 0.30. Add direct dependency only if missing and refresh `Cargo.lock`.

**Where:** `Cargo.toml`, `Cargo.lock`.

**Why:** Current repository evidence does not show a direct or lockfile entry despite task context saying dependency exists. A direct dependency makes the migration explicit and prevents accidental transitive reliance.

**Acceptance criteria:** `Cargo.toml` contains the intended 0.6.7 dependency (or existing equivalent is documented); lockfile resolves 0.6.7; imports compile against this repository's Ratatui version.

**Guardrails:** Do not change Ratatui, crossterm, edition, features, or unrelated dependencies. Do not touch `src/tui2`.

**Verification:** `cargo check` after API integration; inspect `cargo tree -i tui-scrollview` if dependency provenance is ambiguous.

### 2. Introduce per-view scroll state without leaking widget state into provider/session state

**What:** Add `ScrollViewState` fields for scrollable TUI surfaces that need persistent offset, and define a narrow state/render bridge for content size, viewport size, offset conversion, reset, and changed detection.

**Where:** `src/tui/state/mod.rs` (`MissionControlState`), `src/tui/state/layout.rs`, `src/tui/state/modal.rs`, and modal state structs in `src/tui/state/modal.rs`.

**Why:** `ScrollViewState` owns clamped viewport offset after render, while existing input methods need deterministic changed results before render. State must remain display-only and preserve current modal/session lifecycle resets.

**Acceptance criteria:** Every migrated scroll surface has one authoritative `ScrollViewState`; state resets on new session, modal open/close, selected activity change, selected session/preview change, usage result replacement, and rewind plan change where current code resets offsets. No duplicate authoritative offset remains after migration.

**Guardrails:** Preserve top-origin vs reverse-tail semantics through explicit conversion. Do not serialize scroll state into sessions/provider payloads. Do not replace selection indexes with scroll offsets.

**Verification:** Existing state/input tests continue to compile; add focused tests for offset reset, top/bottom/page movement, empty content, and viewport resize/clamping.

### 3. Migrate transcript pane

**What:** Build a `ScrollView` for the transcript text area using existing projected/cached `Line`s and render it with `ScrollViewState`; retain title/context/scrollback labels and selection styling. Translate current reverse `transcript_scroll` to `ScrollViewState` offset or replace the field with an equivalent tail-distance representation backed by the crate state.

**Where:** `src/tui/render/transcript.rs`, `src/tui/state/layout.rs`, `src/tui/state/mod.rs`, `src/tui/transcript_cards/`, `src/tui/input/mod.rs`, `src/tui/input/mouse.rs`.

**Why:** Transcript is largest custom scroll path and already has expensive visual projection caches. `ScrollView` should clip prepared content without manually selecting a window, while preserving tail-follow and copy-selection row alignment.

**Acceptance criteria:** Initial render shows latest content; wheel/Alt-Up/Alt-Down move exactly current row count; reaching older content shows same labels; new transcript entries follow tail only under existing conditions; copy selection maps to same cells; no full transcript projection is rendered solely to display a small viewport.

**Guardrails:** Keep transcript sanitization, visual-line cache, grapheme wrapping, selection overlays, and activity-link coordinates. Do not use crate horizontal scrolling to alter current horizontal behavior.

**Verification:** Existing transcript render tests, transcript input tests, selection/copy tests, plus a focused TestBackend case for latest/scrollback at small height.

### 4. Migrate activity tree and selected-detail pane

**What:** Render activity rows into a `ScrollView` content buffer and use `ScrollViewState` for clipping. Render selected-detail summary separately, then render wrapped detail body into a scroll view sized to body content. Preserve activity-tree follow-tail and selected-row visibility; preserve detail body wrapping and sticky summary.

**Where:** `src/tui/render/activity.rs`, `src/tui/state/layout.rs`, `src/tui/state/mod.rs`, `src/tui/input/mod.rs`, `src/tui/input/mouse.rs`.

**Why:** Current code manually `skip/take`s tree rows and computes wrapped body windows/partial offsets. These are custom clipping implementations targeted by the migration.

**Acceptance criteria:** Selected tree row remains visible after keyboard selection, click, expand/collapse, and resize; follow-tail behavior matches current behavior; detail summary remains fixed while body scrolls; wrapped lines render at same width and row positions; clicking a visible tree row selects same activity.

**Guardrails:** Do not put summary and body into one scroll state. Do not change tree depth markers, selection styling, redaction, status aggregation, or activity cache invalidation. Remove `ActivityBodyWindow`, `selected_activity_body_window_from_cache`, and partial-window machinery only after no render/input/test caller remains.

**Verification:** Activity render tests, layout/state selection tests, detail keyboard/mouse tests, and TestBackend cases for hidden rows and sticky summary.

### 5. Migrate help overlay and prompt viewport only where appropriate

**What:** Replace help overlay's `Paragraph::scroll` with a `ScrollView`. Evaluate prompt separately: retain prompt editor's logical `prompt_scroll` and cursor-visibility calculations unless `ScrollViewState` can be integrated without changing cursor row/cell mapping; if migrated, use one scroll state for rendering while preserving editor offset semantics.

**Where:** `src/tui/render/header.rs`, `src/tui/render/prompt.rs`, `src/tui/state/layout.rs`, `src/tui/state/prompt_actions.rs`, `src/tui/input/mod.rs`, `src/tui/input/mouse.rs`.

**Why:** Help is passive content scrolling. Prompt scrolling is coupled to editing, cursor placement, selection, autocomplete, and paste; it is highest risk and must not be mechanically replaced.

**Acceptance criteria:** Help keyboard/wheel scrolling and wrapping match current behavior. Prompt multiline cursor remains visible after insert/delete/move/paste, selection coordinates remain correct, and prompt rendering does not jump or desynchronize from editor state.

**Guardrails:** Do not delete `prompt_scroll`, `ensure_cursor_visible`, or prompt row calculations unless replacement has equivalent cell-coordinate behavior and tests prove it. Do not scroll autocomplete overlay with the prompt content unintentionally.

**Verification:** Help input/render tests; prompt cursor, multiline, paste, selection, autocomplete, and small viewport tests. If prompt cannot safely use `ScrollViewState`, document it as an intentional retained editor scroll implementation rather than claiming all scrolling was replaced.

### 6. Migrate text-heavy modals

**What:** Replace custom text clipping for system prompt, rewind, session preview, and usage text with `ScrollView` content buffers. For mixed usage rows, render `Paragraph`/`Gauge` widgets into the scroll buffer at row coordinates rather than manually `skip/take` rows. Keep session list and settings picker selection behavior separate from preview/text scrolling.

**Where:** `src/tui/render/modals/system_prompt.rs`, `rewind.rs`, `sessions.rs`, `usage.rs`; `src/tui/state/modal.rs`; `src/tui/input/modal.rs`; `src/tui/input/mouse.rs`.

**Why:** These paths use custom `scroll` fields, visual-row overflow calculations, `.scroll`, and manual row slicing.

**Acceptance criteria:** Up/down/page/home/end/wheel behavior remains unchanged for each modal; session preview resets to top on session selection; rewind content resets on target selection; usage loading/text/gauge states render correctly and preserve row order; modal hit-test rectangles stay unchanged.

**Guardrails:** Do not use one shared state across simultaneous modal surfaces. Do not alter modal dimensions, help rows, focus priority, selected row, or async usage/session preview lifecycle. Remove `system_prompt_render_scroll`, `usage_render_scroll`, `rewind_render_scroll`, and associated overflow helpers only after all callers migrate.

**Verification:** Modal input/state tests, modal render tests, usage row/gauge tests, session picker preview tests, and wheel hit-target tests.

### 7. Migrate picker/settings list clipping only if crate state can coexist with selection state

**What:** Replace manual list `skip(scroll).take(height)` paths with `ScrollView` buffers containing all `ListItem` rows, while retaining `ListState` or equivalent selected-row highlight and current selection/clamp logic. Apply to auth, model, models, skills, MCP, tools, subagents, and session lists.

**Where:** `src/tui/render/modals/auth.rs`, `model.rs`, `models.rs`, `skills.rs`, `mcp.rs`, `tools.rs`, `subagents.rs`, `sessions.rs`; `src/tui/state/modal.rs`.

**Why:** These are custom clipping implementations, but selection and scroll are coupled. `ScrollViewState` must replace only viewport clipping, not semantic selection.

**Acceptance criteria:** Selected row remains visible; keyboard up/down/page and mouse wheel produce same selected item and visible window; empty/loading/disabled rows retain current rendering; list hit-testing maps visible row to same backing index.

**Guardrails:** Do not render `ListState` against an incorrectly sliced list. Prefer rendering full list into scroll buffer with absolute row coordinates, or retain current picker scroll until a focused implementation proves equivalent. Remove picker `scroll` fields and `clamp_picker_window` only when all picker callers use the new state.

**Verification:** Existing picker navigation/clamping/input/render tests for every modal type, including empty and fewer-than-viewport cases.

### 8. Remove replaced custom code and reconcile caches

**What:** After all call sites migrate, delete dead offset fields/helpers, manual window structs/functions, obsolete `Paragraph::scroll` calls, manual `skip/take` clipping, and imports/constants used only by them. Keep projection caches that still serve content construction, selection, wrapping, or copy mapping.

**Where:** All touched files under `src/tui/`; expected high-impact removals in `src/tui/state/layout.rs`, `src/tui/state/modal.rs`, `src/tui/state/mod.rs`, `src/tui/render/{transcript,activity,prompt,header}.rs`, and `src/tui/render/modals/*.rs`.

**Why:** Migration is incomplete if old custom scrolling remains as dead or duplicate behavior.

**Acceptance criteria:** Search under `src/tui` finds no obsolete custom clipping path except explicitly retained prompt editor semantics; no unused imports/exports/constants; no `src/tui2` changes; `tui-scrollview` is used by migrated render paths.

**Guardrails:** Do not delete caches used for display projection or copy mapping. Verify references before removing each helper/field. Do not broaden refactor beyond scrolling.

**Verification:** `grep`/structural search for `Paragraph::scroll`, `skip(...).take(...)`, `render_scroll`, `scroll_overflow`, `ActivityBodyWindow`, and old offset fields; `cargo fmt --check`; `cargo check`.

## Cross-cutting behavior acceptance

- Scroll direction and amount preserved for wheel, arrows, Alt-arrows, PageUp/PageDown, Home/End.
- Scroll state clamps after content changes, viewport resize, empty content, modal replacement, activity selection, session selection, and new session reset.
- Tail-follow semantics remain transcript/activity-specific and are not replaced by unconditional `is_at_bottom` behavior.
- Rendering remains deterministic under `ratatui::backend::TestBackend`; no terminal lifecycle changes.
- No provider, session persistence, protocol, prompt assembly, or `src/tui2` changes.
- All replaced code is removed only after reference and test coverage checks.

## Verification sequence

1. Focused state/input/render tests for transcript, activity/detail, prompt/help, and each text/list modal.
2. `cargo fmt --check`.
3. `cargo check`.
4. Relevant `cargo test` filters or full `cargo test --quiet` if focused coverage cannot isolate all migrated paths.
5. `cargo clippy -- -D warnings` if migration changes broad widget/state APIs or produces lint-sensitive dead-code fallout.

No build/test commands run during planning.

## Risks and unknowns

- `tui-scrollview` stores offsets as `u16` and learns content/page size during render; existing state uses `usize` and sometimes intentionally accepts pre-render scrolling. Plan must define pre-render behavior and conversion without losing input responsiveness.
- ScrollView content buffer dimensions must be computed from wrapped visual rows and widget width. Reusing existing visual-row caches is required to avoid regressions and unnecessary work.
- `ListState` selection coordinates and ScrollView clipping may conflict; rendering a stateful `List` into an offscreen buffer needs compile-time/API validation for Ratatui 0.30.
- Transcript reverse-tail offset and activity follow-tail are semantic policies, not generic top-origin scrolling; a direct field replacement would invert behavior.
- Prompt scroll is coupled to editor cursor and text selection. It may remain as a specialized logical editor viewport if safe integration with `ScrollViewState` cannot preserve coordinate mapping; implementation must document this exception.
- Current dependency claim conflicts with repository observation. Dependency resolution must be settled before implementation.

## Documentation decision

PRD skipped: this is an internal implementation migration restoring/consolidating existing TUI behavior, not a new user-facing feature or domain.

ADR skipped: `tui-scrollview` is an existing dependency and the change stays inside established `src/tui` rendering/state boundaries; no new architecture or persistence contract is introduced.

RFC skipped: objective specifies crate/version and migration target; no unresolved product or architectural proposal is required. API compatibility and behavior questions are implementation verification risks, not governance documents.
