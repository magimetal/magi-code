# PRD-0006: Prompt Editor Navigation and Scroll Control

- **Status:** Completed
- **Date:** 2026-05-15
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0005](0005-live-tui-streaming-assistant-tool-events.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

> **Superseded/current-contract note (2026-08-24):** This completed PRD remains historical. [ADR-0059](../adr/0059-use-tui-textarea-2-for-mission-control-prompt-editing.md) is current for prompt editing: wheel-over-Prompt is intentionally ignored, and cursor keys are the navigation path for long prompts. The historical body below is retained unchanged.

## Problem Statement

The Mission Control TUI prompt now wraps visually, grows up to five visible rows, and tail-scrolls long prompt text, but users still cannot reliably navigate or inspect a long draft prompt before submitting it. Cursor movement, edits away from the end of input, and manual prompt scrolling are required for the prompt editor to behave like a usable terminal text field instead of a display-only tail view.

This is needed before further prompt-editor expansion because users composing multi-line or long wrapped prompts must be able to move through text, correct mistakes at the cursor, inspect hidden lines, and submit exactly the canonical prompt text they authored.

## User Stories

- As a developer using Mission Control TUI, I want Left and Right to move the prompt cursor by character so that I can edit text away from the end.
- As a developer composing a wrapped prompt, I want Up and Down to move the cursor between visual wrapped rows so that I can navigate long input naturally.
- As a developer with more prompt rows than the visible prompt container can show, I want the mouse wheel or Alt-Up/Alt-Down to scroll the prompt viewport so that I can inspect hidden prompt text without submitting it.
- As a developer moving the cursor through hidden prompt text, I want the prompt container to auto-scroll to keep the cursor visible so that I always know where edits will apply.
- As a developer relying on provider/session correctness, I want cursor and scroll state to remain display-only so that submitted provider input and JSONL sessions contain only the canonical prompt string.

## Scope

### In Scope

- Prompt-editor-only cursor state for the Mission Control TUI input area.
- Left and Right arrow navigation through the prompt's editable text.
- Up and Down arrow navigation across visual wrapped prompt rows, preserving a sensible target column where possible.
- Character insertion at the current cursor position instead of always appending to the end.
- Backspace behavior that deletes the character before the cursor and moves the cursor backward when possible.
- Delete behavior that deletes the character at the cursor when possible.
- Enter continues to submit the current canonical prompt text.
- Mouse wheel scrolling over the prompt container when the prompt has more wrapped rows than visible rows.
- Alt-Up and Alt-Down prompt scrolling when the prompt has more wrapped rows than visible rows.
- Automatic prompt viewport scrolling when cursor movement or editing places the cursor above or below the visible prompt fold.
- Preservation of the recent prompt visual wrapping, dynamic prompt height up to five visible rows, and tail-scroll behavior when the cursor is at the end.
- Display-only cursor, viewport, and scroll state that is not persisted to JSONL sessions and is not sent to providers.
- Tests or manual verification that cover wrapped input, overflow input, cursor movement, scroll behavior, and canonical submission.

### Out of Scope

- Multi-line prompt submission semantics beyond existing behavior; this PRD targets wrapped visual rows, not adding newline insertion.
- Selection ranges, copy/paste overhaul, undo/redo, history search, prompt drafts, or persisted editor state.
- Changing transcript, activity tree, details pane, provider streaming, tool execution, or session schemas.
- Making TUI mode the default.
- Persisting cursor position, prompt scroll offset, visual cursor glyphs, wrapping metadata, or editor viewport state.
- Broad editor abstraction work outside what is needed for the Mission Control TUI prompt.

## Acceptance Criteria

- [ ] When the prompt is focused, Left moves the cursor one character left unless it is already at the start of the canonical prompt text.
- [ ] When the prompt is focused, Right moves the cursor one character right unless it is already at the end of the canonical prompt text.
- [ ] When the prompt is focused, Up moves the cursor to the nearest valid character position on the previous visual wrapped row when one exists.
- [ ] When the prompt is focused, Down moves the cursor to the nearest valid character position on the next visual wrapped row when one exists.
- [ ] Up/Down navigation preserves a sensible visual column across rows of different lengths, clamping to row start/end as needed.
- [ ] Typing printable text inserts at the cursor position and leaves the cursor after the inserted text.
- [ ] Backspace deletes the character before the cursor and moves the cursor backward; at the start of the prompt it is a no-op.
- [ ] Delete deletes the character at the cursor; at the end of the prompt it is a no-op.
- [ ] Enter submits the canonical prompt string and does not submit cursor glyphs, scroll offsets, viewport metadata, or other display-only state.
- [ ] After submit, the submitted user prompt recorded in JSONL/session state is exactly the canonical input text the user authored.
- [ ] Provider request payloads use only the canonical prompt text and never include TUI-only cursor/scroll/render artifacts.
- [ ] When prompt content wraps beyond the visible prompt container, mouse wheel over the prompt area scrolls the prompt viewport up or down without changing the canonical prompt text.
- [ ] When prompt content wraps beyond the visible prompt container, Alt-Up and Alt-Down scroll the prompt viewport up or down without changing the canonical prompt text.
- [ ] Prompt scroll controls are no-ops or visibly stable when the prompt does not overflow.
- [ ] Moving the cursor above the current prompt viewport auto-scrolls upward enough to reveal the cursor.
- [ ] Moving the cursor below the current prompt viewport auto-scrolls downward enough to reveal the cursor.
- [ ] Editing text before or after the current viewport keeps the cursor visible after wrapping and height recalculation.
- [ ] Existing activity-tree navigation remains available when activity focus is active; prompt arrow-key behavior applies only when prompt focus is active.
- [ ] Existing detail/transcript scroll behavior is not regressed by prompt scroll controls.
- [ ] Prompt visual height still grows with wrapped content up to five visible rows and then uses scrolling for additional rows.
- [ ] Automated tests cover cursor movement, insertion, Backspace/Delete, visual-row Up/Down movement, prompt viewport scrolling, cursor auto-reveal, and canonical submission without persisted display state.
- [ ] Manual TTY verification confirms arrow navigation, mouse wheel prompt scrolling, Alt-Up/Alt-Down prompt scrolling, auto-scroll-to-cursor, Enter submission, and terminal restoration.

## Technical Surface

- **TUI input handling (`src/tui/input/mod.rs`):** Add prompt-focused actions/key handling for cursor movement, Delete, insertion-at-cursor, and prompt viewport scrolling while preserving activity-focused bindings.
- **TUI state reducer (`src/tui/state/mod.rs`):** Add display-only prompt cursor index and prompt scroll offset/state needed for wrapped-row navigation and cursor auto-reveal; canonical `input` remains the only prompt text source.
- **TUI rendering (`src/tui/render/mod.rs`):** Render the prompt with the cursor at the current logical position and scroll the prompt paragraph so the cursor row is visible within the dynamic prompt container.
- **TUI app loop (`src/tui/mod.rs`):** Route mouse wheel events to prompt scrolling when the event occurs over the prompt pane and prompt overflow exists.
- **TUI terminal/layout (`src/tui/terminal.rs`, `src/tui/render/mod.rs`):** Preserve existing terminal lifecycle and layout behavior while allowing prompt-specific viewport calculations.
- **Sessions (`src/sessions/mod.rs`):** No schema change expected; validate that recorded user input remains canonical text only.
- **Provider/runtime (`src/agent/mod.rs`, `src/providers/*`):** No provider contract change expected; validate that submitted prompt payloads are unaffected by editor display state.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md). A new ADR is not required unless implementation introduces a reusable editor architecture or changes provider/session contracts.

## UX Notes

- Prompt focus owns plain arrow keys for text navigation. Activity focus continues to own activity selection/expand/collapse keys.
- The cursor should be visibly positioned inside the prompt text, not appended as a misleading end-only marker.
- Manual prompt scrolling should not move the cursor by itself; it only changes the visible viewport.
- Cursor movement should override stale manual scroll when needed to reveal the cursor. The machine points at the thing that will be edited. Radical concept.
- When the cursor is at the end and the user types, the prompt should continue to feel like a tail-following editor.
- Behavior should be Unicode-safe at the Rust `char` boundary at minimum; byte-index cursor bugs must not corrupt prompt text.
- If terminal/editor limitations force narrower v1 behavior for grapheme clusters, document that limitation before marking the PRD completed.

## Open Questions

- Should Home/End, Ctrl-A/Ctrl-E, or word-wise movement be included in this PRD or deferred to a follow-up editor polish PRD?
- Should Alt-Up/Alt-Down scroll by one visual row, a fixed small number of rows, or match existing detail-pane keyboard scroll distance?
- Should mouse wheel prompt scrolling require pointer-over-prompt only, or should prompt focus be enough when terminal mouse coordinates are unavailable?

## Revision History

- 2026-05-15: Status changed to Completed after implementation and execution review PASS; delivered prompt-focused Left/Right and visual-row Up/Down cursor navigation, insertion and Backspace/Delete at the cursor, prompt viewport scrolling via mouse wheel and Alt-Up/Alt-Down, cursor auto-reveal across wrapped overflow, preserved canonical provider/session prompt text, and retained activity/detail scroll behavior outside prompt focus. Automated verification reported: `cargo fmt --check` passed and `cargo test` passed. Caveat preserved: manual live TTY checklist was not exercised in this agent run.
- 2026-05-15: Status changed from Draft to Active before implementation start
- 2026-05-15: Draft created
