# Plan: PRD-0046 TUI Header and Focus Hotkey Revamp

## Objective
Implement PRD-0046 by simplifying Mission Control header, moving update availability next to version text, replacing prompt/activity Tab focus with explicit pane focus hotkeys, and updating help/docs/tests without changing provider, tool, session, or non-TUI behavior.

## Context Read
- `AGENTS.md`
- `AGENTS_CUSTOM.MD`
- `src/AGENTS.md`
- `src/tui/AGENTS.md`
- `docs/AGENTS.md`
- `docs/prd/0046-tui-header-and-focus-hotkey-revamp.md`
- `docs/features/mission-control-tui.md`
- `README.md` search results for Mission Control references
- `src/tui/{state.rs,input.rs,keybindings.rs,render.rs,render_header.rs,render_transcript.rs,render_activity.rs,render_prompt.rs,layout.rs,mouse.rs,mod.rs}`

## Observed Current State
- Header rendering is in `src/tui/render_header.rs`; it uses `header_block(state.focus_input)`, a rounded border, and `MAGI-CODE v... · TAB focus: prompt|activity`.
- Footer/status text in `render_header::footer_left_text` appends `state.update_notice`; `MissionControlState::apply_update_check_result` also copies the full update command into `state.status` and a toast.
- Focus is a boolean `MissionControlState::focus_input`, so non-prompt focus collapses activity tree and selected activity detail into one activity state; transcript cannot be directly focused.
- Input routing in `src/tui/input.rs` maps active context to `Prompt` or `Activity`; Tab is a global `ToggleFocus` action except when autocomplete is visible and prompt-focused.
- `KeyViewports` currently carries prompt, transcript, and modal viewports. It does not carry selected activity detail viewport, so detail arrow scrolling needs viewport plumbing.
- Pane titles live in `render_transcript.rs`, `render_activity.rs`, and `render_prompt.rs`; active styling currently follows `focus_input`.
- `src/tui/mouse.rs` already has help scrolling and activity/prompt click focus assumptions tied to `focus_input`.
- External crossterm standalone-Alt docs were not checked because EXA-backed `code_search` is unavailable without `EXA_API_KEY`; treat double-Alt delivery as terminal-dependent and verify in real TTY during implementation.

## Constraints / Guardrails
- Keep work scoped to PRD-0046 TUI behavior and documentation.
- Do not change provider requests, prompt construction, tool execution, update-check networking, session replay, or classic shell/print modes.
- Keep focus state display/input-only; do not serialize it to JSONL, provider payloads, tool payloads, or config.
- Keep layout mode (`TuiLayoutMode`) separate from pane focus; layout shortcuts remain column-width controls, not pane focus controls.
- Remove dead focus actions/imports/tests after replacing `focus_input` and Tab toggle.
- Preserve Tab autocomplete acceptance when autocomplete popup is visible and prompt is focused.
- Do not reinterpret two `Esc` presses as double-Alt. Double-Alt must only use a distinguishable standalone Alt event if crossterm/terminal delivers one.
- Keep active styling to exactly one primary pane: transcript, activity tree, selected activity detail, or prompt.
- No new dependencies or public crate exports expected.

## Implementation Tasks

### 1. Add failing behavior tests for PRD-0046 surface
**What**
- Add or update focused tests before implementation where practical:
  - header has no rounded border glyphs and contains only `MAGI-CODE vX.Y.Z` plus optional concise update notice;
  - footer/status line no longer renders update notice;
  - Tab does not toggle normal focus, while Tab still accepts autocomplete;
  - `Alt-1`, `Alt-2`, `Alt-3` focus transcript, activity tree, and selected detail without changing prompt text, selection, scrolls, layout mode, update state, provider state, or session state;
  - focused-pane `Up`/`Down` route to transcript scroll, activity selection, detail scroll, or prompt cursor only;
  - pane titles include `Transcript (Alt-1)`, `Activity Tree (Alt-2)`, `Selected Activity Detail (Alt-3)`, and `Prompt (Alt Alt)`;
  - keymap has no duplicate keybindings in same context;
  - focus state is not involved in session/provider serialization paths by keeping changes inside `src/tui` state/input/render tests.

**References**
- `src/tui/render_header.rs`
- `src/tui/render.rs`
- `src/tui/input.rs`
- `src/tui/keybindings.rs`
- `src/tui/state.rs`
- `src/tui/render_transcript.rs`
- `src/tui/render_activity.rs`
- `src/tui/render_prompt.rs`

**Acceptance criteria**
- Tests fail against current code for real PRD gaps: bordered header, `TAB focus`, footer update duplication, Tab focus toggle, missing explicit focus enum, missing Alt pane focus, and missing pane-title labels.
- Tests do not require network, real terminal, credentials, snapshots, or ANSI byte matching beyond ratatui `TestBackend` buffer text/cell checks.

**Guardrails**
- Do not add broad integration fixtures for one TUI behavior slice.
- Avoid tests that lock exact full-screen geometry except where header height/border behavior requires it.

**Verification**
- Run targeted tests and record expected failures before fixing, for example:
  - `cargo test tui::render_header::tests::header_renders_plain_version_without_focus_indicator`
  - `cargo test tui::render_header::tests::status_omits_update_notice`
  - `cargo test tui::input::tests::alt_number_focuses_panes_without_side_effects`
  - `cargo test tui::input::tests::plain_arrows_route_by_focused_pane`
  - `cargo test tui::render::tests::pane_titles_show_focus_hotkeys`

### 2. Replace boolean prompt/activity focus with explicit display-only pane focus
**What**
- Add a new focused-pane enum in `src/tui/state.rs`, for example:
  - `TuiFocusPane::Prompt`
  - `TuiFocusPane::Transcript`
  - `TuiFocusPane::ActivityTree`
  - `TuiFocusPane::ActivityDetail`
- Replace `MissionControlState::focus_input: bool` with `focus_pane: TuiFocusPane` and helper methods such as `is_prompt_focused()`, `is_transcript_focused()`, `is_activity_tree_focused()`, `is_activity_detail_focused()`, `focus_prompt()`, `focus_transcript()`, `focus_activity_tree()`, and `focus_activity_detail()`.
- Keep `TuiLayoutMode` unchanged for column sizing. `Alt-Left`, `Alt-Right`, `Ctrl-Shift-Left`, and `Ctrl-Shift-Right` continue changing layout mode only.
- Update prompt cursor visibility and autocomplete refresh rules to depend on prompt focus.
- Update caches that key active styling off `focus_input` to use pane-specific active status.
- Update `reset_for_new_session` only for existing conversation scroll/activity reset; do not reset focus unless current code already intentionally resets prompt focus on session creation.

**References**
- `src/tui/state.rs`
- `src/tui/input.rs`
- `src/tui/render_transcript.rs`
- `src/tui/render_activity.rs`
- `src/tui/render_prompt.rs`
- `src/tui/mouse.rs`
- `src/tui/mod.rs`

**Acceptance criteria**
- State can represent all four PRD focus targets.
- Exactly one primary pane is active at a time.
- Prompt typing only edits when prompt is focused.
- Focus state remains private TUI state; no session/provider/tool/config structs are changed.
- Dead boolean focus field and obsolete helper/action paths are removed.

**Guardrails**
- Do not use `TuiPane` directly as focus state unless invalid focus values (`Header`, `Status`, `Help`) are made impossible.
- Do not persist or replay focus.
- Do not change layout mode semantics while migrating focus.

**Verification**
- `cargo test tui::state::tests::pane_focus_defaults_and_switches_without_touching_display_state`
- `cargo test tui::input::tests::prompt_typing_requires_prompt_focus`
- `cargo test tui::render::tests::exactly_one_primary_pane_uses_active_style`

### 3. Implement pane focus hotkeys and arrow routing
**What**
- Update `src/tui/keybindings.rs`:
  - remove `ToggleFocus` and the normal-context Tab binding;
  - add global actions/bindings for `Alt-1`, `Alt-2`, and `Alt-3`;
  - add key contexts or route logic for `Prompt`, `Transcript`, `ActivityTree`, and `ActivityDetail`;
  - preserve autocomplete Tab/Enter handling before normal keybinding dispatch.
- Update `src/tui/input.rs`:
  - map `Alt-1` to transcript focus;
  - map `Alt-2` to activity tree focus;
  - map `Alt-3` to selected activity detail focus;
  - route plain `Up`/`Down` by focused pane:
    - transcript: scroll transcript one visual row per keypress using transcript viewport;
    - activity tree: move selected row up/down and preserve existing selection-follow visibility behavior;
    - selected detail: scroll selected detail one visual row per keypress using detail viewport;
    - prompt: move prompt cursor up/down using prompt viewport;
  - keep existing `PageUp`/`PageDown`, `Alt-Up`/`Alt-Down`, activity expand/collapse, layout shortcuts, cancel shortcut, help/modal handling, and autocomplete precedence where not conflicting.
- Add `DetailViewport { visible_rows, wrap_width }` to `KeyViewports`, compute it in `src/tui/mod.rs` from `TuiPane::Detail`, and use it for detail scroll clamping.
- Update tests that currently assert `Tab` toggles focus.

**References**
- `src/tui/keybindings.rs`
- `src/tui/input.rs`
- `src/tui/mod.rs`
- `src/tui/render.rs`
- `src/tui/state.rs`

**Acceptance criteria**
- PRD hotkeys focus correct pane with no unrelated state mutation.
- Plain `Up`/`Down` have PRD-defined behavior for all four focused panes.
- Tab hidden-normal-context keypress is a no-op for focus.
- Tab still accepts autocomplete suggestions when prompt focus and autocomplete visible.
- No duplicate keybindings exist in the same context.

**Guardrails**
- Modal handling remains first; Alt pane focus must not leak through active modals.
- Running-prompt `Alt-C` cancellation remains higher priority than activity collapse-all where current code already does that.
- Do not make focus changes produce transcript entries, toasts, provider events, or session writes.

**Verification**
- `cargo test tui::input::tests::alt_number_focuses_panes_without_side_effects`
- `cargo test tui::input::tests::plain_arrows_route_by_focused_pane`
- `cargo test tui::input::tests::autocomplete_tab_accepts_when_visible_and_tab_is_noop_when_hidden`
- `cargo test tui::input::tests::active_modals_ignore_pane_focus_shortcuts`
- `cargo test tui::input::tests::keybindings_have_no_duplicate_keys_in_same_context`

### 4. Implement bounded double-Alt prompt focus state machine
**What**
- Add display-only input state for double-Alt detection, either in `MissionControlState` or an input-local helper reachable from tests:
  - `last_standalone_alt: Option<Instant>` or equivalent.
- Add helper `is_standalone_alt_key(key: KeyEvent) -> bool` using only crossterm events that clearly represent a standalone Alt press. Bounded default:
  - accept double-Alt only when two standalone Alt press events arrive within `500ms`;
  - clear the pending first Alt on any non-Alt key, modal-handled key, paste, mouse event if needed, or timeout;
  - focus prompt and show prompt cursor on the second Alt;
  - do not treat `Esc` alone as Alt, preserving Esc focus/help/modal behavior.
- For deterministic tests, introduce an internal `handle_key_at(key, state, viewports, candidates, now)` helper or equivalent test-only path.
- If crossterm cannot deliver standalone Alt in current supported terminals, keep the state machine dormant for real input, document limitation, and keep `Esc` as the existing prompt-focus fallback/alias.

**References**
- `src/tui/input.rs`
- `src/tui/keybindings.rs`
- `src/tui/state.rs`
- `src/tui/mod.rs`
- `docs/features/mission-control-tui.md`

**Acceptance criteria**
- Synthetic standalone Alt events prove first Alt only arms and second Alt within 500ms focuses prompt.
- Synthetic second Alt after 500ms does not focus prompt; it re-arms.
- Non-Alt key between Alt presses clears pending state.
- Esc behavior remains unchanged.
- Manual real-TTY verification later records whether target terminal delivers standalone Alt events.

**Guardrails**
- Do not introduce a busy timer or background thread for double-Alt.
- Do not persist timing state.
- Do not broaden Esc semantics to satisfy double-Alt artificially.

**Verification**
- `cargo test tui::input::tests::double_alt_focuses_prompt_within_timing_window`
- `cargo test tui::input::tests::double_alt_times_out_and_does_not_hijack_escape`
- Manual implementation-phase smoke: run `cargo run --bin magi-code -- --tui` in a real TTY and test `Alt-1`, `Alt-2`, `Alt-3`, double-Alt, and fallback behavior.

### 5. Simplify header and move update notice into header only
**What**
- Change `src/tui/layout.rs` header row from bordered-panel height to plain top-line height, likely `Constraint::Length(1)`.
- Change `src/tui/render_header.rs::draw_header` to render a plain `Paragraph` directly into `layout.header` without `header_block`, rounded borders, or `pane_text_area(header_block(...))`.
- Header content:
  - no update: `MAGI-CODE v{CURRENT_VERSION}`;
  - update available: `MAGI-CODE v{CURRENT_VERSION} · Update available: {tag_or_version}`.
- Stop `footer_left_text` from appending `state.update_notice`.
- Adjust `MissionControlState::apply_update_check_result` so `update_notice` stores concise header copy or structured enough data to render concise copy. Avoid setting footer/status text to the full update command; keep any detailed install command in docs and optional toast only if tests prove it does not duplicate footer/status.
- Remove `header_block` if it becomes unused and update `content_text_area_for_pane(TuiPane::Header, ...)` accordingly.
- Update small-terminal tests so header truncation/fit does not panic or overlap pane content.

**References**
- `src/tui/render_header.rs`
- `src/tui/layout.rs`
- `src/tui/render.rs`
- `src/tui/state.rs`
- `src/tui/mod.rs`
- `src/update_check.rs`

**Acceptance criteria**
- Header has no rounded border glyphs/panel border styling.
- Header contains `MAGI-CODE vX.Y.Z` using `CURRENT_VERSION` / package version.
- Header never contains `TAB focus`, `prompt`, or `activity` as focus indicator.
- Header shows no update copy when no update exists.
- Header shows concise update copy including newer stable tag/version when update exists.
- Footer/status line does not show or duplicate update notice.
- Small widths do not panic or wrap into pane content.

**Guardrails**
- Do not change update-check network behavior, release filtering, or install-command generation.
- Do not remove `magi-code --update` docs or release policy.
- Do not hide update availability entirely; it must remain in header.

**Verification**
- `cargo test tui::render_header::tests::header_renders_plain_version_without_focus_indicator`
- `cargo test tui::render_header::tests::header_renders_concise_update_notice`
- `cargo test tui::render_header::tests::status_omits_update_notice`
- `cargo test tui::render::tests::render_header_uses_plain_top_line_without_border`
- `cargo test tui::render::tests::small_terminal_header_does_not_panic_or_overlap`

### 6. Update pane titles and active styling
**What**
- Update transcript title generation:
  - base title `Transcript (Alt-1)`;
  - preserve running-prompt border detail if space permits, e.g. `Transcript (Alt-1) · <prompt>`.
- Update activity tree title to include `Activity Tree (Alt-2)` while preserving count/status text, e.g. `Activity Tree (Alt-2) · {count}`.
- Update selected detail title to `Selected Activity Detail (Alt-3)`.
- Update prompt title to begin `Prompt (Alt Alt)` and preserve primary-agent selection text.
- Use `focus_pane` helpers for `themed_block` active flags and title styles in all panes.
- Ensure prompt cursor renders only when prompt is focused.

**References**
- `src/tui/render_transcript.rs`
- `src/tui/render_activity.rs`
- `src/tui/render_prompt.rs`
- `src/tui/render.rs`
- `src/tui/state.rs`

**Acceptance criteria**
- Pane titles contain exact PRD labels.
- Active styling makes exactly one primary pane visibly active.
- Useful existing metadata remains where practical: transcript context usage/status, activity count, prompt agent/model/thinking, selected detail content.
- Prompt cursor visibility follows prompt focus only.

**Guardrails**
- Do not remove running prompt/cancel status, context usage, activity count, provider/model/thinking, or primary-agent title unless terminal width makes ratatui naturally clip it.
- Do not duplicate title strings in multiple modules if a helper reduces risk without broad refactor.

**Verification**
- `cargo test tui::render::tests::pane_titles_show_focus_hotkeys`
- `cargo test tui::render::tests::active_style_tracks_exact_focused_pane`
- `cargo test tui::render::tests::prompt_cursor_only_visible_when_prompt_focused`
- Existing render tests for context usage, prompt metadata, and activity detail still pass.

### 7. Update help text and user-facing docs
**What**
- Update `src/tui/keybindings.rs::help_text()` prose and generated binding assertions:
  - document `Alt-1`, `Alt-2`, `Alt-3`, and `Alt Alt` prompt focus;
  - remove stale `Tab toggles focus` wording;
  - state Tab accepts autocomplete suggestions only when autocomplete is visible;
  - keep layout shortcut wording separate from pane focus wording;
  - state double-Alt is terminal-dependent if real-terminal verification confirms limitations.
- Update `docs/features/mission-control-tui.md`:
  - header now plain `MAGI-CODE vX.Y.Z` plus optional `Update available: vX.Y.Z`;
  - update notice no longer appears in footer/status;
  - controls table uses new pane focus shortcuts and arrow semantics;
  - no stale Tab focus row.
- Update `README.md` only for stale or high-level Mission Control control copy. If README has no detailed controls, add at most one concise pointer to the feature doc rather than duplicating keybinding tables.

**References**
- `src/tui/keybindings.rs`
- `docs/features/mission-control-tui.md`
- `README.md`

**Acceptance criteria**
- In-app help and docs match implemented behavior.
- No user-facing docs describe Tab as normal focus toggle.
- Docs mention terminal-dependent double-Alt limitation if observed.
- README and feature docs do not contradict source behavior.

**Guardrails**
- Do not duplicate full help content in README.
- Do not update PRD status in this implementation task; PRD lifecycle change belongs to documentation governance flow after accepted implementation.

**Verification**
- `cargo test tui::input::tests::help_text_is_generated_from_keymap_and_mentions_focus_hotkeys`
- Manual doc search: `rg "Tab.*focus|TAB focus|toggle prompt/activity focus" README.md docs src/tui`

### 8. Final cleanup and verification
**What**
- Re-read all modified files.
- Remove obsolete `ToggleFocus`, `focus_input`, `header_block`, imports, stale tests, and any unused helpers.
- Run focused TUI tests first, then full project checks.
- Perform manual real-TTY smoke for terminal key delivery and visual layout.

**References**
- `src/tui/*.rs` touched above
- `docs/features/mission-control-tui.md`
- `README.md`
- `docs/prd/0046-tui-header-and-focus-hotkey-revamp.md`

**Acceptance criteria**
- All PRD-0046 acceptance criteria are either satisfied by automated tests or explicitly covered by manual smoke.
- No dead props/imports/exports remain.
- No non-TUI runtime behavior changed.

**Guardrails**
- Do not commit unless explicitly requested.
- Do not mark PRD Completed in this implementation pass unless separately dispatched under documentation governance.

**Verification**
- `cargo fmt --check`
- `cargo check`
- `cargo test tui::render_header`
- `cargo test tui::input`
- `cargo test tui::render`
- `cargo test tui::state`
- `cargo test tui::mouse`
- `cargo test`
- `cargo clippy -- -D warnings`
- `cargo run --bin magi-code -- --help`
- Manual real-TTY smoke:
  - launch `cargo run --bin magi-code -- --tui`;
  - confirm plain header/no border and no `TAB focus` text;
  - confirm update notice placement with a synthetic/test hook if available, or document not exercised against live GitHub;
  - confirm `Alt-1`, `Alt-2`, `Alt-3` focus panes;
  - confirm `Up`/`Down` route by focused pane;
  - confirm double-Alt focuses prompt if terminal delivers standalone Alt events; otherwise document limitation and fallback (`Esc` prompt focus).

## PRD-0046 Acceptance Coverage
- Header no border/version/no focus indicator/update placement: Tasks 1 and 5.
- Footer/status update notice removal/no duplication: Tasks 1 and 5.
- Explicit focus states and `Alt-1`/`Alt-2`/`Alt-3`: Tasks 2 and 3.
- Double-Alt prompt focus with bounded timing and terminal limitation: Task 4.
- Arrow routing for transcript/activity/detail/prompt: Task 3.
- Tab no longer toggles focus; autocomplete Tab preserved: Tasks 1 and 3.
- Pane title hotkey labels and active styling: Task 6.
- Help/docs update: Task 7.
- Display-only focus and no session/provider/tool leakage: Tasks 2 and 8.
- Automated tests/no duplicate keybindings/manual TTY smoke: Tasks 1, 3, 4, and 8.

## Risks / Unknowns
- **Observed:** Current `focus_input` is directly referenced across state, input, mouse, render, and tests; replacing it will touch several TUI files.
- **Observed:** Header layout height is currently `3` because it is a bordered block; moving to one plain row shifts body/prompt coordinates and requires geometry test updates.
- **Observed:** `apply_update_check_result` currently sets both `update_notice` and `status`, while footer also appends `update_notice`; this is the duplication to remove.
- **Observed:** Detail key routing currently lacks a detail viewport in `KeyViewports`.
- **Inferred:** Keeping Ctrl-T activity focus and Esc prompt focus as compatibility aliases is safest unless PRD owner explicitly wants them removed; do not advertise them as primary pane labels.
- **Unknown:** Crossterm/target terminals may not deliver standalone Alt press events. Bounded default is two distinguishable standalone Alt events within 500ms; if real terminals do not deliver them, document limitation and preserve Esc fallback.

## Readiness Verdict
Ready for CODE_WRITING_EXECUTION. Scope is bounded to Mission Control TUI input/render/state/docs/tests. Main uncertainty is standalone Alt delivery; plan contains deterministic unit-test path plus mandatory real-TTY smoke.
