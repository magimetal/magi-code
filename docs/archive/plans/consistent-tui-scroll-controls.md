# Consistent TUI Scroll Controls Implementation Plan

## Objective

Add a consistent scroll-control policy across Mission Control scrollable panes: use plain `Up`/`Down` where the focused/modal pane can safely own those keys, support `Alt-Up`/`Alt-Down` as secondary scroll bindings, and route mouse wheel events to the hovered scrollable pane. Preserve prompt editor arrow-key cursor movement unless a modal/picker or activity focus explicitly owns the keys.

## Source-Grounded Current State

- `src/tui/keybindings.rs`
  - Prompt focus maps plain `Up`/`Down` to `MovePromptCursorUp`/`MovePromptCursorDown`.
  - Prompt focus maps `Alt-Up`/`Alt-Down` to transcript scrolling.
  - Activity focus maps plain `Up`/`Down` to activity selection and `Alt-Up`/`Alt-Down` plus `PageUp`/`PageDown` to detail scrolling.
  - Help text advertises transcript `Alt-Up`/`Alt-Down`, prompt mouse-wheel scrolling, help mouse-wheel scrolling, and system-prompt modal keyboard scrolling.
- `src/tui/input.rs`
  - Modal/picker priority is already above normal keybindings: system prompt modal, logout confirmation, active login, login picker, model picker, autocomplete, then context keybindings.
  - System prompt modal currently supports `Esc`/`q`, plain `Up`/`Down`, `PageUp`/`PageDown`, `Home`/`End`, but does not handle `Alt-Up`/`Alt-Down`.
  - Model and login pickers support plain `Up`/`Down`; they are not text editors and can safely own those keys while open.
  - Help overlay is toggled by F1, but key handling does not give help a focused keyboard-scroll branch; mouse wheel over Help works.
- `src/tui/state.rs`
  - Existing viewport-aware scroll methods cover transcript, activity tree, detail, prompt editor, help, and system prompt modal.
  - Mouse-wheel increments use `MOUSE_WHEEL_SCROLL_ROWS`; keyboard detail uses `KEYBOARD_DETAIL_SCROLL_ROWS`.
  - System prompt modal has open/close and clamped wrapped-content scroll methods.
- `src/tui/mod.rs::handle_mouse_event()`
  - Routes wheel events by hovered pane for Transcript, ActivityTree, Detail, Prompt, and Help.
  - Does not currently route wheel events to the system prompt modal overlay, because `TuiPane` has no system-prompt overlay pane and `layout_for(...).pane_at(...)` only knows base panes plus Help.
- `src/tui/render.rs`
  - `draw_system_prompt_modal()` renders above base panes and Help; `system_prompt_text_area(area)` exposes the content viewport geometry for key handling.
  - Modal guidance currently says `Esc/q: close  Up/Down/PgUp/PgDn/Home/End: scroll`.
- Existing plans relevant to scroll behavior: `docs/plans/prompt-editor-navigation-scroll-controls.md`, `docs/plans/alt-up-down-transcript-scrolling-while-prompt-focused.md`, `docs/plans/smoother-tui-mouse-wheel-scrolling.md`, `docs/plans/update-scrollable-tui-help-modal.md`, and `docs/plans/system-prompt-command.md`.

## Product / Governance Verdict

No new PRD or ADR is needed. This is UX polish inside the existing ratatui input/render/state architecture, reusing existing display-only scroll state, keybinding patterns, and mouse capture. Reconsider governance only if implementation introduces persisted focus/scroll state, a new input-routing architecture, terminal backend replacement, provider/session schema changes, or new dependencies.

## Interaction Policy

1. **Prompt editor:** plain `Up`/`Down` remain cursor movement; `Alt-Up`/`Alt-Down` remain transcript scroll; mouse wheel over Prompt scrolls the prompt editor.
2. **Activity focus:** plain `Up`/`Down` remain activity selection; `Alt-Up`/`Alt-Down` and `PageUp`/`PageDown` scroll Detail; mouse wheel over ActivityTree scrolls tree and over Detail scrolls detail.
3. **System prompt modal:** plain `Up`/`Down` scroll modal content; add `Alt-Up`/`Alt-Down` as equivalent secondary scroll bindings; mouse wheel over the modal content scrolls the modal and must not fall through to base panes.
4. **Help overlay:** do not steal prompt/activity plain arrows globally. Keep mouse wheel over Help. Add keyboard scrolling only if a clear help-active branch can avoid prompt-editor regressions; preferred minimal change is `Alt-Up`/`Alt-Down` scroll Help when Help is visible and no higher-priority modal/picker is active.
5. **Pickers:** model/login/logout pickers keep plain `Up`/`Down` for selection; no mouse wheel requirement unless implementation can add it locally without changing selection semantics.

## Implementation Tasks

### Task 1 — Document and encode scroll-control policy in keybinding/help text

#### What

Update the TUI help copy to describe the consistent policy and remove ambiguity around which scrollable surface owns each key family. If adding a small helper/comment near keybindings reduces future drift, keep it local to `src/tui/keybindings.rs`.

#### References

- Modify `src/tui/keybindings.rs::help_text()`
- Inspect `src/tui/keybindings.rs::DEFAULT_KEYBINDINGS`
- Existing tests in `src/tui/input.rs` that assert help text contains scroll guidance
- README only if it already has a Mission Control controls section that would become inaccurate

#### Acceptance Criteria

- Help text states that prompt plain arrows move the cursor, not scroll panes.
- Help text states `Alt-Up`/`Alt-Down` scroll transcript while prompt focus is active.
- Help text states mouse wheel follows the hovered scrollable pane.
- Help text states system prompt modal supports `Up`/`Down`, `Alt-Up`/`Alt-Down`, `PageUp`/`PageDown`, `Home`/`End`, and mouse wheel.
- Any README update, if needed, matches in-app wording and does not mention an `mc` binary target.

#### Guardrails

- Do not change command behavior in this task.
- Do not claim Help or pickers have keyboard wheel-equivalent behavior until implemented.
- Do not document `/system-prompt` as available outside Mission Control TUI.

#### Verification

- Add/update focused assertions in existing help-text tests for the new wording.
- Manual readback of `help_text()` and any README section changed.

### Task 2 — Add `Alt-Up`/`Alt-Down` to the system prompt modal key branch

#### What

Extend the top-priority system prompt modal handler so `Alt-Up` and `Alt-Down` perform the same one-row modal scroll as plain `Up` and `Down`.

#### References

- Modify `src/tui/input.rs::handle_key_inner()` system prompt modal branch
- Use existing `SystemPromptViewport`, `state.scroll_system_prompt_up_by(...)`, and `state.scroll_system_prompt_down_by(...)`
- Existing modal tests near `system_prompt` in `src/tui/input.rs`

#### Acceptance Criteria

- While system prompt modal is visible, plain `Up` and `Alt-Up` both scroll modal content up by one row.
- While system prompt modal is visible, plain `Down` and `Alt-Down` both scroll modal content down by one row.
- The modal branch still returns `InputAction::None` and suppresses prompt cursor movement, transcript scroll, activity selection, detail scroll, autocomplete changes, and submit actions.
- Existing `PageUp`/`PageDown`/`Home`/`End`/`Esc`/`q` behavior remains unchanged.

#### Guardrails

- Do not route modal `Alt-Up`/`Alt-Down` through general `action_for_key()`; keep modal behavior in the existing higher-priority modal branch.
- Do not change prompt-focused `Alt-Up`/`Alt-Down` transcript scrolling outside the modal.
- Do not change prompt plain-arrow cursor movement.

#### Verification

- Add/update `src/tui/input.rs` tests proving modal `Alt-Up`/`Alt-Down` scroll modal content and leave `prompt_cursor`, `prompt_scroll`, `transcript_scroll`, `activity_scroll`, and `detail_scroll` unchanged.
- Focused command during implementation: `cargo test system_prompt_modal` or exact new test names.

### Task 3 — Route mouse wheel to the system prompt modal overlay before base panes

#### What

Make mouse wheel events scroll the system prompt modal when the modal is visible and the wheel occurs over the modal content viewport. Prevent those events from falling through to transcript/detail/prompt panes underneath.

#### References

- Modify `src/tui/mod.rs::handle_mouse_event()` before `layout.pane_at(...)` base-pane matching
- Use `src/tui/render.rs::system_prompt_text_area(terminal_area)` for modal content viewport geometry
- Use `src/tui/state.rs::MOUSE_WHEEL_SCROLL_ROWS`
- Use `state.scroll_system_prompt_up_by(...)` / `state.scroll_system_prompt_down_by(...)`
- Existing mouse tests in `src/tui/mod.rs`, especially `mouse_wheel_scrolls_hovered_scrollable_pane`

#### Acceptance Criteria

- With system prompt modal visible, `MouseEventKind::ScrollUp` over `system_prompt_text_area` scrolls modal content up by `MOUSE_WHEEL_SCROLL_ROWS`.
- With system prompt modal visible, `MouseEventKind::ScrollDown` over `system_prompt_text_area` scrolls modal content down by `MOUSE_WHEEL_SCROLL_ROWS`.
- Wheel events over the modal content do not mutate transcript, prompt, activity, detail, or help scroll state.
- Wheel events outside the modal content while the modal is visible do not scroll underlying panes. Prefer returning handled/no-change to preserve modal isolation.
- When the modal is not visible, existing hovered-pane mouse-wheel behavior remains unchanged for Transcript, ActivityTree, Detail, Prompt, and Help.

#### Guardrails

- Do not add `SystemPrompt` to `TuiPane` unless it reduces complexity without disturbing base layout semantics; the overlay can be handled as a preflight branch.
- Do not change `layout_for()` base pane geometry for overlay behavior.
- Do not make mouse wheel over the modal close, focus, select, copy, or edit anything.

#### Verification

- Add `src/tui/mod.rs` tests for modal mouse wheel down/up over content viewport.
- Add a regression test showing modal-visible wheel over underlying detail/prompt coordinates does not mutate underlying scroll state.
- Re-run existing hovered-pane mouse test to ensure no regression when modal is absent.

### Task 4 — Add optional `Alt-Up`/`Alt-Down` help overlay scroll without stealing plain arrows

#### What

If Help is visible and no higher-priority modal/picker/login state is active, support `Alt-Up`/`Alt-Down` to scroll Help as a secondary keyboard binding. Keep plain `Up`/`Down` routed to the active prompt/activity context to avoid surprising prompt cursor or activity navigation behavior.

#### References

- Modify `src/tui/input.rs::handle_key_inner()` after modal/picker/autocomplete priority branches and before general `action_for_key(...)`
- Use `input::help_text()` content and existing `state.scroll_help_up_by(...)` / `state.scroll_help_down_by(...)`
- Existing help scroll tests in `src/tui/state.rs` and `src/tui/input.rs`

#### Acceptance Criteria

- With Help visible and no system prompt modal/picker active, `Alt-Up` scrolls Help up and `Alt-Down` scrolls Help down.
- Help `Alt-Up`/`Alt-Down` do not move prompt cursor, do not scroll transcript/detail, do not change activity selection, and do not alter autocomplete state.
- Plain `Up`/`Down` remain prompt cursor movement when prompt is focused and activity selection when activity is focused, even if Help is visible.
- Mouse wheel over Help continues to work as before.

#### Guardrails

- Skip this task if implementation evidence shows Help is intentionally non-focusable by keyboard; in that case update Task 1 help text to avoid claiming keyboard help scroll.
- Do not introduce new Help focus state or persistent overlay focus.
- Do not make Help steal `PageUp`/`PageDown` unless the user explicitly asks; those already belong to detail in activity context and no current prompt binding exists.

#### Verification

- Add `src/tui/input.rs` tests for Help-visible `Alt-Up`/`Alt-Down` behavior and plain-arrow non-regression.
- Add/update help-text test only if keyboard Help scrolling is implemented.

### Task 5 — Preserve and verify prompt editor arrow behavior

#### What

Add regression coverage around the primary constraint: text-editor arrows must remain cursor navigation unless an explicit modal/picker branch owns them.

#### References

- `src/tui/input.rs`: prompt key handling and modal/picker priority branches
- `src/tui/state.rs`: prompt cursor/scroll state
- Existing prompt editor tests from `docs/plans/prompt-editor-navigation-scroll-controls.md`

#### Acceptance Criteria

- In prompt focus with no modal/picker, plain `Up`/`Down` move prompt cursor and do not scroll transcript/detail/help/system prompt.
- In prompt focus with autocomplete visible, plain `Up`/`Down` navigate autocomplete as currently implemented.
- In activity focus with no modal/picker, plain `Up`/`Down` move activity selection and reset detail scroll only when selection changes.
- In model/login picker states, plain `Up`/`Down` still move picker selection only.
- In system prompt modal, plain `Up`/`Down` scroll modal content only.

#### Guardrails

- Do not replace the existing context keybinding model with a broad global arrow binding.
- Do not add prompt-scroll keyboard bindings that conflict with transcript `Alt-Up`/`Alt-Down`.
- Do not persist cursor/scroll/focus state.

#### Verification

- Focused tests in `src/tui/input.rs` using explicit viewport sizes.
- Prefer exact test filters added for this work; otherwise `cargo test tui::input`.

### Task 6 — Final verification and cleanup

#### What

Run focused tests while implementing, then standard Rust repository checks.

#### References

- `src/tui/input.rs`
- `src/tui/mod.rs`
- `src/tui/keybindings.rs`
- `src/tui/state.rs`
- `src/tui/render.rs` only if rendering/help guidance changes require render coverage
- `README.md` only if documentation is changed

#### Acceptance Criteria

- Focused scroll-control tests pass.
- Existing mouse-wheel hovered-pane behavior passes.
- Standard checks pass before implementation handoff.
- No new dependency, architecture boundary, persisted setting/session field, or provider/session mutation is introduced.

#### Guardrails

- Do not run credentialed/network smoke tests by default.
- Do not commit, branch, stash, or run destructive commands.
- Do not hide Rust type errors with unchecked escape hatches.

#### Verification

Focused during implementation:

```sh
cargo test system_prompt_modal
cargo test mouse_wheel_scrolls_hovered_scrollable_pane
cargo test help_text
cargo test tui::input
```

Fallback if module/test filters do not match:

```sh
cargo test scroll
```

Final required checks:

```sh
cargo fmt --check
cargo check
cargo test
```

## Risks and Mitigations

- **Risk:** mouse wheel over a modal scrolls a pane underneath. **Mitigation:** handle modal wheel events before base `pane_at(...)` routing and treat modal-visible outside-content wheel events as consumed/no-op.
- **Risk:** plain arrows regress prompt editing. **Mitigation:** keep prompt-context keybindings unchanged and add regression tests for prompt cursor movement.
- **Risk:** help overlay keyboard scrolling creates focus ambiguity. **Mitigation:** only add `Alt-Up`/`Alt-Down` for Help if it can be a narrow preflight while Help is visible; never steal plain arrows.
- **Risk:** scroll-step semantics drift. **Mitigation:** reuse existing constants and methods: `MOUSE_WHEEL_SCROLL_ROWS`, `KEYBOARD_DETAIL_SCROLL_ROWS`, and viewport-aware state scroll methods.
- **Risk:** plan overreaches into architecture. **Mitigation:** keep changes local to `src/tui/*` input/state/render/help tests; no dependency, provider, session, persistence, or command registry changes.

## Out of Scope

- New terminal backend, event coalescing, smooth animation, kinetic scrolling, or dependency changes.
- Persisting scroll/focus state.
- Changing provider/session/runtime behavior.
- Editing `/system-prompt` content or adding copy/export/diff/source-label behavior.
- Reworking the entire focus model.
- Adding PRD/ADR unless implementation crosses the governance boundaries noted above.
