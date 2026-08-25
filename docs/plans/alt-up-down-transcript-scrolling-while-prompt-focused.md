# Alt-Up/Down Transcript Scrolling While Prompt Focused Implementation Plan

> **Superseded note (2026-08-24):** This historical plan is superseded by the accepted `tui-textarea-2` prompt-editor contract. Prompt mouse-wheel scrolling is intentionally ignored in the current Mission Control TUI; use cursor keys to navigate long prompts. The implementation notes below remain historical context and are not the current feature contract.

## Objective

Implement PRD-0012 / GitHub issue #1 for Mission Control TUI: when the prompt is focused, `Alt-Up` scrolls the transcript upward and `Alt-Down` scrolls the transcript downward while prompt focus, draft text, cursor position, autocomplete state, submission payloads, and existing prompt editing/navigation behavior remain intact.

## Source-Grounded Current State

- `Cargo.toml` pins `ratatui = 0.30` and `crossterm = 0.29`; use existing APIs and do not add dependencies.
- `src/tui/keybindings.rs`
  - `TuiAction` currently has `ScrollPromptUp` / `ScrollPromptDown`, but no keyboard transcript-scroll action.
  - Prompt-context `Alt-Up` / `Alt-Down` currently map to prompt viewport scrolling.
  - Activity-context `Alt-Up` / `Alt-Down` map to detail scrolling and must remain unchanged.
- `src/tui/input.rs`
  - `handle_key_with_viewport()` receives only `PromptViewport` geometry.
  - `apply_action()` currently handles prompt-context `ScrollPromptUp` / `ScrollPromptDown` by mutating `state.prompt_scroll`.
  - Existing tests include `prompt_alt_up_down_scroll_prompt_not_detail_when_prompt_focused`; that test now describes the behavior PRD-0012 intentionally supersedes.
  - `refresh_autocomplete_after_key()` is called after all keybinding actions; PRD-0012 requires `Alt-Up` / `Alt-Down` not to disturb prompt/autocomplete state.
- `src/tui/state.rs`
  - `MissionControlState` already owns display-only `transcript_scroll` and methods `scroll_transcript_up_by(rows, visible_rows, wrap_width)` / `scroll_transcript_down_by(...)` with top/bottom clamping.
  - Transcript mouse-wheel tests already verify wrapped-row counting and boundary clamping.
- `src/tui/mod.rs`
  - Main key loop computes prompt viewport from `last_area` before calling `input::handle_key_with_viewport()`.
  - Mouse wheel over transcript already calls `state.scroll_transcript_mouse_up/down()` using transcript pane geometry.
- `src/tui/render_transcript.rs`
  - Rendering uses `state.transcript_render_scroll(visible_rows, wrap_width)` and displays a scroll-position label, so changing `transcript_scroll` is sufficient for visible behavior.
- `docs/prd/0012-alt-up-down-transcript-scrolling-while-prompt-focused.md`
  - Acceptance criteria require prompt-focused transcript scrolling in both directions, focus preservation, canonical prompt/session/provider stability, boundary no-ops/clamping, and regression coverage for normal prompt editing/navigation.

## Key Assumptions

- PRD-0012 intentionally supersedes PRD-0006's prompt-focused `Alt-Up` / `Alt-Down` prompt-scroll shortcut. Mouse wheel over the prompt continues to scroll long prompt text.
- Scroll distance should reuse existing `MOUSE_WHEEL_SCROLL_ROWS` unless implementation evidence shows a better local keyboard transcript-scroll increment is already present.
- No ADR is needed because this is a localized input-routing/keybinding change, not a TUI focus architecture change.
- TUI display state remains non-persistent; provider and session code should not be edited for this feature.

## Implementation Tasks

### Task 1 — Add prompt-context transcript-scroll actions and remap keybindings

**What**
- In `src/tui/keybindings.rs`, add `TuiAction::ScrollTranscriptUp` and `TuiAction::ScrollTranscriptDown`.
- Change prompt-context `Alt-Up` from `ScrollPromptUp` to `ScrollTranscriptUp` and update its description from "scroll prompt up" to "scroll transcript up".
- Change prompt-context `Alt-Down` from `ScrollPromptDown` to `ScrollTranscriptDown` and update its description from "scroll prompt down" to "scroll transcript down".
- Leave activity-context `Alt-Up` / `Alt-Down` mapped to `ScrollDetailUp` / `ScrollDetailDown`.
- Update `help_text()` prose so it advertises `Alt-Up/Alt-Down` as transcript scrolling while focused in the prompt, and keeps mouse wheel over Prompt as the prompt-scroll mechanism.

**References**
- `src/tui/keybindings.rs`: `TuiAction`, `DEFAULT_KEYBINDINGS`, `help_text()`, `action_for_key()`.
- `docs/prd/0012-alt-up-down-transcript-scrolling-while-prompt-focused.md`: acceptance criteria 1, 2, 7, 9 and UX notes.
- `docs/prd/0006-prompt-editor-navigation-scroll-control.md`: completed prior behavior being intentionally narrowed for `Alt-Up/Alt-Down`; do not regress plain prompt arrows or mouse-over-prompt scrolling.

**Acceptance criteria**
- Prompt-focused `Alt-Up` resolves to a transcript-scroll action.
- Prompt-focused `Alt-Down` resolves to a transcript-scroll action.
- Activity-focused `Alt-Up` / `Alt-Down` still resolve to detail-scroll actions.
- There are no duplicate keybindings within the same context.
- Help text no longer claims prompt-focused `Alt-Up/Alt-Down` scroll the prompt.

**Guardrails**
- Do not add new shortcut families beyond `Alt-Up` / `Alt-Down`.
- Do not change plain `Up` / `Down` prompt cursor navigation.
- Do not change activity-focus detail scrolling.
- Do not add dependencies or introduce terminal backend changes.

**Verification**
- Existing/updated unit: `keybindings_have_no_duplicate_keys_in_same_context`.
- Existing/updated unit: `help_text_is_generated_from_keymap` plus assertions for transcript-scroll wording and no stale prompt-scroll wording for `Alt-Up/Alt-Down`.

### Task 2 — Pass transcript viewport geometry into key handling

**What**
- In `src/tui/input.rs`, introduce a small viewport type for transcript geometry, for example:
  - `pub(crate) struct TranscriptViewport { visible_rows: u16, wrap_width: u16 }`, with the same `safe()` behavior as `PromptViewport`.
  - Or, if cleaner, introduce `InputViewports { prompt: PromptViewport, transcript: TranscriptViewport }` while preserving the existing test helper ergonomics.
- Add a default transcript viewport for unit tests, e.g. `visible_rows: 1`, `wrap_width: 80`.
- Update `handle_key_with_viewport()` and `apply_action()` so transcript-scroll actions have transcript pane dimensions available.
- In `src/tui/mod.rs`, compute transcript viewport from `render::layout_for(last_area, &state).pane_area(render::TuiPane::Transcript)` using `render::content_text_area_for_pane(...)`, mirroring existing mouse transcript scroll geometry.
- Pass both prompt and transcript viewport data into input handling.

**References**
- `src/tui/input.rs`: `PromptViewport`, `DEFAULT_PROMPT_VIEWPORT`, `handle_key()`, `handle_key_with_viewport()`, `apply_action()`.
- `src/tui/mod.rs`: main key event loop around `input::handle_key_with_viewport(...)`; mouse transcript scroll branch in `handle_mouse_event()` for geometry pattern.
- `src/tui/render.rs`: `layout_for(...)`, `content_text_area_for_pane(...)`, `TuiPane::Transcript`, `TuiPane::Prompt`.

**Acceptance criteria**
- Key handling can scroll transcript by wrapped transcript rows using actual transcript pane height/width.
- Existing prompt editing code still receives prompt viewport dimensions for cursor auto-reveal and prompt mouse-wheel behavior.
- Unit tests can still call a convenient key handler without constructing full terminal layout.

**Guardrails**
- Do not compute transcript dimensions from prompt pane dimensions.
- Do not mutate render code to route input; render remains pure immediate-mode drawing.
- Do not make transcript focusable or move focus as part of this shortcut.

**Verification**
- `cargo test input::` after implementation.
- `cargo test tui::` if module filtering permits; otherwise use `cargo test` as the broader check.

### Task 3 — Apply transcript scroll without touching prompt state

**What**
- In `src/tui/input.rs::apply_action()`, handle `TuiAction::ScrollTranscriptUp` by calling `state.scroll_transcript_up_by(state::MOUSE_WHEEL_SCROLL_ROWS, transcript_viewport.visible_rows, transcript_viewport.wrap_width)`.
- Handle `TuiAction::ScrollTranscriptDown` similarly with `state.scroll_transcript_down_by(...)`.
- Ensure neither action changes:
  - `state.focus_input`
  - `state.input`
  - `state.prompt_cursor`
  - `state.prompt_scroll`
  - `state.prompt_target_column`
  - `state.autocomplete`
  - `state.autocomplete_dismissed_token`
- Adjust autocomplete refresh logic so transcript-scroll actions do not recompute, hide, reset selection, accept, or dismiss autocomplete. Keep existing refresh behavior for actual prompt text edits and focus changes.
- Keep existing boundary clamping by relying on `MissionControlState::scroll_transcript_up_by/down_by`.

**References**
- `src/tui/input.rs`: `apply_action()`, `refresh_autocomplete_after_key()`, autocomplete pre-handler in `handle_key_with_viewport()`.
- `src/tui/state.rs`: `scroll_transcript_up_by()`, `scroll_transcript_down_by()`, `transcript_scroll_overflow()`, `MOUSE_WHEEL_SCROLL_ROWS`.
- `docs/prd/0012-alt-up-down-transcript-scrolling-while-prompt-focused.md`: acceptance criteria 1-6 and autocomplete preservation in Scope.

**Acceptance criteria**
- With prompt focused and transcript overflow present, `Alt-Up` increases `state.transcript_scroll` up to overflow.
- With prompt focused and nonzero transcript scrollback, `Alt-Down` decreases `state.transcript_scroll` toward latest.
- At top and bottom boundaries, repeated shortcut use is stable and clamped.
- Prompt focus remains active after both shortcuts.
- Prompt text, cursor, prompt scroll, submitted prompt value, and autocomplete state are unchanged by both shortcuts.

**Guardrails**
- Do not repurpose `detail_scroll` or `prompt_scroll` for transcript movement.
- Do not clear or reset autocomplete unless the user actually edits prompt text, accepts/dismisses autocomplete, or changes focus according to existing behavior.
- Do not alter provider/session code; this is display/input-only.

**Verification**
- Add/update unit tests in `src/tui/input.rs`:
  - `prompt_alt_up_down_scroll_transcript_not_prompt_or_detail_when_prompt_focused`
  - `prompt_alt_up_down_transcript_scroll_clamps_at_boundaries`
  - `prompt_alt_up_down_preserve_prompt_text_cursor_focus_and_autocomplete`
  - update/replace old `prompt_alt_up_down_scroll_prompt_not_detail_when_prompt_focused`.

### Task 4 — Preserve existing prompt and activity behavior regressions

**What**
- Keep current prompt-focused plain arrow behavior:
  - `Left` / `Right` move prompt cursor.
  - `Up` / `Down` move prompt cursor or autocomplete selection when autocomplete is visible.
- Keep current prompt text editing behavior:
  - printable character insertion at cursor
  - `Backspace` / `Delete`
  - `Enter` submission
  - `Shift-Enter` newline insertion
- Keep current prompt mouse-wheel scrolling over Prompt pane in `src/tui/mod.rs::handle_mouse_event()`.
- Keep current activity-focused navigation and detail scrolling.

**References**
- `src/tui/input.rs`: tests `prompt_arrows_move_cursor_not_activity_selection_when_prompt_focused`, `prompt_typing_backspace_delete_edit_at_cursor`, `shift_enter_inserts_newline_at_cursor_and_plain_enter_submits_multiline_prompt`, `activity_arrows_still_control_activity_when_activity_focused`, `alt_up_down_scroll_detail_like_page_keys`, autocomplete tests.
- `src/tui/mod.rs`: mouse branches for `TuiPane::Prompt`, `TuiPane::Transcript`, and `TuiPane::Detail`.
- `docs/prd/0012-alt-up-down-transcript-scrolling-while-prompt-focused.md`: acceptance criteria 7-9.

**Acceptance criteria**
- Existing prompt-focused plain arrow, edit, submit, and non-conflicting shortcut tests still pass.
- Existing activity-focused detail scroll test still passes.
- Existing prompt mouse-wheel scroll tests in `src/tui/mod.rs` still pass.
- Existing transcript mouse-wheel scroll tests in `src/tui/state.rs` still pass.

**Guardrails**
- Do not remove prompt scrolling entirely; only move the keyboard shortcut off prompt scrolling. Mouse wheel over Prompt remains valid.
- Do not expand scope into Home/End, new focus modes, provider payload changes, session schema changes, or transcript rendering redesign.

**Verification**
- `cargo test input::`
- `cargo test tui::`
- `cargo test`

### Task 5 — Manual TTY smoke verification

**What**
- After automated checks pass, run the TUI in a real terminal and manually verify PRD-0012 behavior.
- Use only the existing binary target: `magi-code`.
- Create enough transcript content to overflow, type a draft prompt, then use `Alt-Up` / `Alt-Down` while prompt focus remains active.

**References**
- `src/bin/magi-code.rs`: binary target is `magi-code`.
- `AGENTS_CUSTOM.MD`: do not refer to `mc` as an in-repo binary.
- `docs/prd/0012-alt-up-down-transcript-scrolling-while-prompt-focused.md`: verification acceptance criteria and UX notes.

**Acceptance criteria**
- `Alt-Up` visually moves transcript upward while the prompt cursor remains active.
- `Alt-Down` visually moves transcript downward toward latest while the prompt cursor remains active.
- Typing immediately after the shortcuts appends/inserts into the same draft prompt without an extra focus step.
- Draft prompt text and cursor position are unchanged by the shortcuts.
- Boundary presses at top/latest are stable.
- Plain prompt arrows, Backspace/Delete, Enter submission, and mouse wheel over Prompt still behave as before.

**Guardrails**
- Do not use real secrets or paste credential-bearing output into logs/screenshots.
- If the terminal cannot emit `Alt-Up` / `Alt-Down` distinctly under the test environment, document that limitation instead of claiming universal support.

**Verification**
- Suggested command for manual smoke, adjusted for local safe configuration:
  - `cargo run --bin magi-code -- --tui`
- If TUI startup requires provider credentials or network, report that live-provider behavior remains unverified and use fixture/manual local transcript generation if the repo has a safe path for it.

## Minimal Verification Commands

Run in this order after implementation:

```bash
cargo fmt --check
cargo test input::
cargo test tui::
cargo test
cargo clippy -- -D warnings
```

If `cargo test input::` or `cargo test tui::` do not match tests under this crate's module names, fall back to exact test names added/changed plus full `cargo test`.

## Files Expected to Change

- `src/tui/keybindings.rs`
  - Add transcript-scroll actions; remap prompt-context `Alt-Up` / `Alt-Down`; update help text.
- `src/tui/input.rs`
  - Carry transcript viewport geometry; apply transcript-scroll actions; preserve prompt/autocomplete state; update/add unit tests.
- `src/tui/mod.rs`
  - Pass transcript viewport geometry into key handling from the current rendered layout.

## Files Expected Not to Change

- `src/sessions/*`
- `src/agent.rs`
- `src/providers/*`
- `src/tools/*`
- `src/tui/render_transcript.rs` unless a test exposes a rendering-only label issue; current render already consumes `transcript_scroll`.
- `Cargo.toml` / `Cargo.lock`; no dependency changes expected.

## Risks / Unknowns

- **Observed:** Prompt-context `Alt-Up` / `Alt-Down` currently scroll the prompt, so at least one existing unit test must be intentionally replaced rather than preserved.
- **Observed:** Current action handling refreshes autocomplete after all keybinding actions. Without a targeted adjustment, transcript scrolling could reset autocomplete selection despite leaving text unchanged.
- **Inferred:** Some terminals may encode `Alt-Up` / `Alt-Down` differently. Crossterm `KeyCode::Up/Down + KeyModifiers::ALT` is already used by the project, so the implementation should follow the existing convention and document any manual smoke limitations.
- **Unknown:** Whether maintainers want a replacement keyboard shortcut for prompt viewport scrolling after PRD-0012. PRD-0012 makes transcript scrolling the priority; defer replacement prompt-scroll shortcut unless separately requested.
