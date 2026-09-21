# Prompt Editor Navigation and Scroll Controls Implementation Plan

## Objective

Implement PRD-0006 for Mission Control TUI prompt editing: cursor navigation, insertion/deletion at cursor, prompt viewport scrolling via mouse wheel and Alt-Up/Alt-Down, cursor-driven auto-scroll, and rendering the cursor at its actual logical position. Keep cursor and scroll state display/input-only; do not persist or send it to providers.

## Source-Grounded Current State

- `src/tui/state.rs`
  - `MissionControlState` currently stores canonical prompt text in `input: String` plus blink-only `prompt_cursor_visible: bool`.
  - `prompt_text()` appends the cursor glyph at the end only.
  - `prompt_render_scroll()` always tail-scrolls overflowing prompt content.
  - Existing prompt wrapping helpers/tests: `wrapped_visual_rows`, `prompt_visible_rows`, `prompt_visual_rows`, `prompt_visible_rows_grow_to_five_and_then_tail_scroll`.
- `src/tui/input.rs`
  - `handle_key(KeyEvent, &mut MissionControlState)` currently appends printable characters and pops Backspace from the end.
  - Prompt context has only Enter submit; Activity context owns arrow keys and Alt-Up/Alt-Down for detail scrolling.
- `src/tui/render.rs`
  - `draw_prompt()` renders `Paragraph::new(state.prompt_text())` with `.scroll((state.prompt_render_scroll(...), 0))`.
  - `layout_for()` sizes prompt height from `state.prompt_visible_rows(...)`.
  - `TuiLayout::pane_at()` can identify `TuiPane::Prompt` for mouse routing.
- `src/tui/mod.rs`
  - `handle_mouse_event()` routes wheel events to transcript/activity/detail panes only.
  - Main event loop calls `input::handle_key(key, &mut state)` without prompt viewport metrics.
  - `submit()` receives only a `String` prompt and passes it to `ProviderRunOptions`; no existing provider/session contract requires editor state.
- `docs/prd/0006-prompt-editor-navigation-scroll-control.md`
  - Draft PRD requires char-boundary cursor movement at minimum, visual-row Up/Down navigation, manual prompt scrolling, auto-reveal, and no persisted display state.

## Key Assumptions

- Prompt text remains a single canonical `String` in `MissionControlState::input`; this plan does not add newline insertion semantics.
- Cursor index should be stored as a UTF-8 byte index that is always clamped to a valid Rust `char` boundary.
- Visual wrapping can initially match existing behavior: character-count wrapping by `wrap_width`, not full grapheme/display-width measurement. This satisfies the PRD's minimum Unicode-safe char-boundary requirement but should be documented if completing the PRD.
- Alt-Up/Alt-Down in prompt focus scroll the prompt; the same keys in activity focus continue to scroll detail.

## Implementation Tasks

### Task 1 — Add prompt editor state and visual-row helpers

**What**
- Extend `MissionControlState` with display-only prompt editor fields:
  - `prompt_cursor: usize` — byte index into `input`, always at a char boundary.
  - `prompt_scroll: u16` — top visible wrapped row from the start of prompt content.
  - `prompt_target_column: Option<usize>` — preserved visual column for repeated Up/Down movement.
- Add state methods for prompt editing/navigation:
  - `clamp_prompt_cursor()`
  - `move_prompt_cursor_left()` / `move_prompt_cursor_right()`
  - `move_prompt_cursor_up(wrap_width: u16, visible_rows: u16)` / `move_prompt_cursor_down(...)`
  - `insert_prompt_char(ch: char)`
  - `backspace_prompt_char()`
  - `delete_prompt_char()`
  - `clear_prompt_input()` or equivalent reset helper
  - `take_prompt_for_submit()` or equivalent submit reset helper
  - `scroll_prompt_up_by(rows, visible_rows, wrap_width)` / `scroll_prompt_down_by(...)`
  - `prompt_scroll_overflow(visible_rows, wrap_width)`
  - `prompt_render_scroll(visible_rows, wrap_width)` returning clamped `prompt_scroll`
  - `ensure_prompt_cursor_visible(visible_rows, wrap_width)`
- Add internal prompt wrap mapping helpers near `wrapped_visual_rows`, for example:
  - `prompt_cursor_visual_position(input: &str, cursor: usize, wrap_width: u16) -> (row, column)`
  - `prompt_byte_index_for_visual_position(input: &str, row: usize, column: usize, wrap_width: u16) -> usize`
  - If useful, model rows as start/end byte ranges to make Up/Down tests readable.

**References**
- `src/tui/state.rs`: `MissionControlState`, `prompt_text`, `prompt_visible_rows`, `prompt_render_scroll`, `prompt_visual_rows`, `wrapped_visual_rows`, existing `#[cfg(test)] mod tests`.
- `docs/prd/0006-prompt-editor-navigation-scroll-control.md`: acceptance criteria for cursor state, visual navigation, scroll, auto-reveal, canonical text.

**Acceptance criteria**
- Cursor never exceeds `input.len()` and never lands inside a UTF-8 codepoint.
- Left/Right move by Rust `char`; boundary positions are no-ops.
- Typing inserts at cursor and moves cursor after the inserted char.
- Backspace deletes before cursor; Delete deletes at cursor; both are no-ops at boundaries.
- Up/Down move to previous/next wrapped visual row when it exists, preserving `prompt_target_column` and clamping to valid row positions.
- Manual prompt scroll clamps to overflow and does not mutate `input` or `prompt_cursor`.
- Cursor movement/editing calls `ensure_prompt_cursor_visible` when viewport metrics are available.
- Submit/Clear reset prompt cursor and scroll state while returning/submitting only canonical `input`.

**Guardrails**
- Do not add provider/session fields or serialize cursor/scroll metadata.
- Do not use byte slicing unless indices are proven char boundaries.
- Do not introduce unsafe code or new dependencies for v1.
- Do not refactor transcript/detail/activity scrolling beyond localized reuse if unavoidable.

**Verification**
- Add unit tests in `src/tui/state.rs` for:
  - `prompt_left_right_move_by_char_boundaries`
  - `prompt_insert_backspace_delete_at_cursor`
  - `prompt_up_down_move_between_wrapped_rows_and_clamp_column`
  - `prompt_manual_scroll_clamps_without_changing_cursor_or_input`
  - `prompt_cursor_auto_reveal_scrolls_above_and_below_fold`
  - `prompt_submit_or_clear_resets_display_only_editor_state`

### Task 2 — Render cursor at the logical prompt cursor and use stored prompt viewport

**What**
- Change `MissionControlState::prompt_text()` so it inserts `▌` or a placeholder space at `prompt_cursor`, not at the end.
- Ensure `prompt_text()` clamps `prompt_cursor` before insertion or uses a helper that safely computes the insertion point.
- Keep `prompt_visual_rows(wrap_width)` and `prompt_visible_rows(wrap_width)` consistent with the rendered prompt text, including cursor glyph while focused.
- Update `draw_prompt()` to use the new `state.prompt_render_scroll(visible_rows, wrap_width)` semantics based on `prompt_scroll`, with auto-scroll handled by state mutations.

**References**
- `src/tui/state.rs`: `prompt_text`, `prompt_visual_rows`, `prompt_visible_rows`, `prompt_render_scroll`.
- `src/tui/render.rs`: `draw_prompt`, tests `render_shows_prompt_cursor_only_when_prompt_focused`, `render_prompt_tails_overflow_after_five_wrapped_rows`.

**Acceptance criteria**
- Rendered cursor appears at the logical cursor location for beginning, middle, and end positions.
- Existing prompt height behavior remains: grows up to `MAX_PROMPT_VISIBLE_ROWS`, then scrolls.
- Tail-following still occurs naturally when cursor is at end and typing extends beyond the fold because `ensure_prompt_cursor_visible` scrolls to reveal it.

**Guardrails**
- Do not make render mutate state.
- Do not persist or submit cursor glyphs.
- Keep render tests deterministic with `TestBackend`.

**Verification**
- Update/add tests in `src/tui/render.rs`:
  - cursor rendered between surrounding characters when `prompt_cursor` is in the middle.
  - overflow prompt with cursor near start shows start content after auto-reveal instead of always tailing.
  - overflow prompt with cursor at end still shows tail content.

### Task 3 — Wire prompt key handling with viewport metrics

**What**
- Extend `TuiAction` and `DEFAULT_KEYBINDINGS` in `src/tui/input.rs` with Prompt-context actions:
  - `MovePromptCursorLeft` for Left
  - `MovePromptCursorRight` for Right
  - `MovePromptCursorUp` for Up
  - `MovePromptCursorDown` for Down
  - `ScrollPromptUp` for Alt-Up
  - `ScrollPromptDown` for Alt-Down
- Add Delete handling for `KeyCode::Delete` in prompt focus.
- Replace direct `state.input.push(ch)` and `state.input.pop()` with state methods from Task 1.
- Because Up/Down and prompt scrolling need `visible_rows`/`wrap_width`, adjust the input boundary. Preferred minimal shape:
  - Add a small `PromptViewport { visible_rows: u16, wrap_width: u16 }` type in `input.rs` or `state.rs`.
  - Change `handle_key` to `handle_key(key, state, prompt_viewport: Option<PromptViewport>)` or add `handle_key_with_viewport` while keeping test ergonomics.
  - In the app loop, compute prompt viewport from `render::layout_for(last_area, &state).pane_area(TuiPane::Prompt)` before calling input handling.
  - In unit tests, pass explicit small viewport metrics for wrapped-row navigation and scrolling tests.
- Ensure global bindings still win where intended (`Ctrl-C`, `Ctrl-D`, `Esc`, `Tab`, `F1`).

**References**
- `src/tui/input.rs`: `TuiAction`, `KeyContext`, `DEFAULT_KEYBINDINGS`, `handle_key`, `apply_action`, existing tests.
- `src/tui/mod.rs`: main event loop key handling around `input::handle_key`.
- `src/tui/render.rs`: `layout_for`, `TuiPane::Prompt`, `TuiLayout::pane_area`.

**Acceptance criteria**
- In prompt focus, plain arrows navigate prompt text, not activity tree.
- In activity focus, plain arrows retain activity selection/collapse/expand behavior.
- In prompt focus, Alt-Up/Alt-Down scroll prompt viewport when overflow exists.
- In activity focus, Alt-Up/Alt-Down continue to scroll detail.
- Typing, Backspace, Delete, Enter all operate on canonical input with cursor-aware semantics.
- Help text includes new prompt keybindings and duplicate-key test still passes.

**Guardrails**
- Do not break existing global shortcuts.
- Do not make prompt scroll require provider/run state.
- If viewport metrics are unavailable, cursor movement that does not need metrics should still work; metric-dependent actions should be stable no-ops or use safe defaults.

**Verification**
- Update/add tests in `src/tui/input.rs`:
  - `prompt_arrows_move_cursor_not_activity_selection_when_prompt_focused`
  - `activity_arrows_still_control_activity_when_activity_focused`
  - `prompt_typing_backspace_delete_edit_at_cursor`
  - `prompt_alt_up_down_scroll_prompt_not_detail_when_prompt_focused`
  - existing `alt_up_down_scroll_detail_like_page_keys` still passes for activity focus.

### Task 4 — Route mouse wheel events to the prompt pane

**What**
- Extend `handle_mouse_event()` in `src/tui/mod.rs` with `TuiPane::Prompt` cases for `MouseEventKind::ScrollUp` and `ScrollDown`.
- Use `layout.pane_area(TuiPane::Prompt)` to derive:
  - `visible_rows = area.height.saturating_sub(2).max(1)`
  - `wrap_width = area.width.saturating_sub(2).max(1)`
- Call `state.scroll_prompt_up_by(MOUSE_WHEEL_SCROLL_ROWS, visible_rows, wrap_width)` and down equivalent.

**References**
- `src/tui/mod.rs`: `handle_mouse_event`, `mouse_wheel_scrolls_hovered_scrollable_pane` test.
- `src/tui/render.rs`: `TuiPane::Prompt`, `TuiLayout::pane_at`, `TuiLayout::pane_area`.
- `src/tui/state.rs`: `MOUSE_WHEEL_SCROLL_ROWS`.

**Acceptance criteria**
- Wheel over the prompt pane scrolls only prompt viewport when prompt content overflows.
- Wheel over transcript/activity/detail preserves existing behavior.
- Wheel over prompt does not change `input`, `prompt_cursor`, provider/session state, or activity/detail/transcript scroll offsets.
- Wheel over non-overflowing prompt returns false/no-op.

**Guardrails**
- Do not route all mouse wheel events to prompt by focus alone; use pane hit-testing first, matching current mouse routing design.
- Do not alter terminal lifecycle or mouse capture behavior unless existing tests prove it is required.

**Verification**
- Extend `src/tui/mod.rs` `mouse_wheel_scrolls_hovered_scrollable_pane` or add a focused test:
  - create overflowing prompt input, set cursor/scroll state, send wheel events at prompt coordinates, assert `prompt_scroll` changes/clamps.
  - assert transcript/detail/activity scroll fields are unchanged for prompt wheel events.

### Task 5 — Preserve canonical submission and display-only editor state

**What**
- Ensure `SubmitPrompt` takes only `state.input` via the new state helper, resets `prompt_cursor`, `prompt_scroll`, and `prompt_target_column`, and returns `InputAction::Submit(prompt)` with no display artifacts.
- Ensure `/quit` detection still uses canonical prompt text.
- Ensure `ClearInputOrExit` clears canonical input and display-only editor fields when input is non-empty.
- No changes expected in `MissionControlApp::submit`, `ProviderRunOptions`, `sessions`, or provider modules.

**References**
- `src/tui/input.rs`: `apply_action`, `InputAction::Submit`.
- `src/tui/mod.rs`: `MissionControlApp::submit`, `ProviderRunOptions { prompt: &prompt, ... }`.
- `src/tui/state.rs`: new prompt reset/take helpers.

**Acceptance criteria**
- Submitted `String` equals `input` exactly as authored.
- Cursor glyph, scroll offsets, target column, and viewport metadata cannot appear in submitted prompt.
- Empty/rejected prompt behavior remains unchanged at `submit_decision` level.

**Guardrails**
- Do not edit session schema.
- Do not edit provider request construction unless a failing test proves display state leaks.
- Do not change active-run rejection behavior.

**Verification**
- Add/adjust tests in `src/tui/input.rs`:
  - submit after middle insertion returns exact canonical text.
  - submit resets prompt editor display state.
  - `/quit` still exits when cursor is not at the end.
- Existing `src/tui/mod.rs` submit decision tests should remain applicable.

### Task 6 — Manual TTY verification checklist for executor

**What**
- After implementation and automated tests, manually run Mission Control TUI in a real terminal and verify the visible behavior.

**References**
- `src/tui/mod.rs`: event loop, terminal draw/read handling.
- `src/tui/render.rs`: prompt layout/rendering.
- `docs/prd/0006-prompt-editor-navigation-scroll-control.md`: manual verification acceptance criterion.

**Acceptance criteria**
- Arrow Left/Right move through a long prompt and typing edits in the middle.
- Up/Down move between wrapped rows and clamp at top/bottom.
- Mouse wheel over prompt scrolls overflowing prompt content without moving cursor.
- Alt-Up/Alt-Down scroll prompt while prompt is focused.
- Moving cursor above/below the fold auto-scrolls prompt to reveal it.
- Enter submits canonical prompt text only.
- Transcript/activity/detail scrolling and activity focus navigation still work.
- Terminal restores cleanly after exit.

**Guardrails**
- Do not rely only on visual/manual checks; keep automated unit/render tests as the primary regression net.
- Do not mark PRD complete if Unicode behavior is only char-boundary safe but grapheme-width limitations remain undocumented.

**Verification**
- Suggested commands for implementation verification:
  - `cargo test prompt --lib`
  - `cargo test tui::state --lib`
  - `cargo test tui::input --lib`
  - `cargo test tui::render --lib`
  - `cargo test tui:: --lib`
  - `cargo test --lib`
  - `cargo fmt --check`
  - `cargo clippy --all-targets --all-features`
- Manual command depends on the project’s current CLI invocation for Mission Control TUI; use the documented opt-in TUI command/flag from the repository when executing.

## Sequencing Notes

1. Implement and test state helpers first. That isolates char-boundary correctness and visual wrapping without terminal dependencies.
2. Update rendering second so cursor placement and scroll semantics are visible in `TestBackend` tests.
3. Wire keyboard input third, after state/render primitives exist.
4. Route mouse wheel last; it should call the same prompt scroll helpers as Alt-Up/Alt-Down.
5. Run targeted tests before broad Rust checks.

## Open Risks / Unknowns

- **Observed:** Existing wrapping uses `chars().count()` and does not account for grapheme clusters, double-width glyphs, or combining marks.
- **Inferred:** PRD-0006 can be accepted with char-boundary safety for v1 if the limitation is documented before completion.
- **Unknown:** Exact runtime TUI launch command is not established in the inspected files; executor should use repository documentation or existing CLI help for manual verification.
- **Inferred:** Changing `handle_key` signature will require updating existing unit tests but should not affect external API because `input` is an internal TUI module.

## ADR Assessment

No ADR is needed if implementation stays within Mission Control TUI prompt editor state and does not introduce a reusable editor architecture, new persistence contract, or provider/session schema changes.
