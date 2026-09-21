# PRD-0014: Mission Control TUI Mouse Selection Copy and Cursor Placement

- **Status:** Completed
- **Date:** 2026-05-18
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0006](0006-prompt-editor-navigation-scroll-control.md), [PRD-0011](0011-assistant-markdown-code-rendering.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0009](../adr/0009-reusable-terminal-markdown-and-syntax-highlighting.md), [ADR-0010](../adr/0010-tui-mouse-selection-clipboard-and-toast-state.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control TUI users can read rich transcript output and edit long prompts, but copying visible text still depends on terminal-native selection behavior that can conflict with alternate-screen mouse handling and does not understand the app's prompt/transcript layout. Users also cannot reposition the prompt cursor with a mouse click, making small edits slower when the prompt has wrapped or scrolled.

This feature adds app-owned mouse selection for visible prompt and transcript text. When the user click-drags over selectable text and releases the mouse button, Mission Control copies the selected text to the system clipboard, clears the transient highlight, and shows a toast confirming the copy. While adding mouse targeting, prompt clicks should also move the prompt cursor to the clicked text position.

## User Stories

- As a developer using Mission Control TUI, I want to click and drag over prompt text or transcript text so that I can copy the exact visible text I need without leaving the TUI.
- As a developer copying text from a terminal UI, I want selected text to copy automatically when I release the mouse button so that the interaction feels fast and unambiguous.
- As a developer, I want the selection highlight to clear after copy and a short confirmation toast to appear so that I know the copy succeeded without persistent visual clutter.
- As a developer editing a prompt, I want to click within the prompt and move the cursor to that location so that I can edit wrapped or long text directly.

## Scope

### In Scope

- Mouse drag selection for text rendered inside the Mission Control transcript pane.
- Mouse drag selection for text rendered inside the Mission Control prompt editor pane.
- Selection is app-owned and limited to selectable text regions; non-text chrome such as borders, status bars, activity tree decorations, and help chrome is ignored for v1.
- On mouse-button release after a non-empty selection, copy the selected text to the user's system clipboard.
- After a copy attempt, clear the transient selection highlight so normal prompt/transcript rendering resumes.
- Show a short-lived toast in the TUI after release indicating copy success, using user-facing copy such as `Copied to clipboard`.
- If clipboard write fails, show a short-lived failure toast that does not crash the TUI and does not lose the current prompt text or transcript state.
- Prompt mouse click placement: clicking a valid text position in the prompt moves the prompt cursor to the nearest canonical character position represented by that click.
- Prompt click placement respects wrapped rows, prompt viewport scroll, and current prompt cursor auto-reveal behavior from PRD-0006.
- Selection/copy/cursor state remains display-only and is not persisted to JSONL sessions or sent to providers.
- Tests or manual verification cover transcript selection, prompt selection, clipboard success/failure handling where practical, toast display/expiry, highlight clearing, prompt cursor placement, and no provider/session payload changes.

### Out of Scope

- Selection in the activity tree, details pane, header, status/help bars, disabled tabs, or toast text itself.
- Multi-pane selections that begin in one pane and continue into another; v1 may clamp or cancel cross-pane drags.
- Keyboard selection shortcuts, explicit copy shortcuts, paste behavior changes, clipboard history, or rich-text/ANSI clipboard formats.
- Changing transcript content, provider requests, tool results, session persistence, or JSONL schemas.
- Persisting selection ranges, cursor click history, toast history, or clipboard contents.
- Making TUI mode the default or changing classic shell/`--print` copy behavior.
- Guaranteeing clipboard access in headless, SSH, or unsupported terminal environments beyond clear failure feedback.

## Acceptance Criteria

- [x] Pressing the mouse button on selectable transcript text, dragging within the transcript pane, and releasing over a valid transcript selection copies exactly the selected transcript text to the system clipboard.
- [x] Pressing the mouse button on selectable prompt text, dragging within the prompt pane, and releasing over a valid prompt selection copies exactly the selected prompt text to the system clipboard.
- [x] A non-empty successful selection copy shows a short-lived toast with copy text such as `Copied to clipboard`.
- [x] After mouse release and copy attempt, the selection highlight is cleared without requiring extra user action.
- [x] Empty clicks, clicks on non-selectable chrome, and drags that produce no selected text do not overwrite the clipboard and do not show a misleading success toast.
- [x] If the clipboard write fails, the TUI remains usable and shows a short-lived failure toast rather than panicking or silently claiming success.
- [x] Selection highlight is visible while dragging and is limited to the selected prompt or transcript text range.
- [x] Transcript selection preserves the visible text order across wrapped lines and multiple transcript rows within the selected range.
- [x] Prompt selection uses canonical prompt text ordering and does not copy cursor glyphs, borders, line-wrap artifacts, scroll metadata, or styling escape sequences.
- [x] Clicking a valid prompt text position without an active drag moves the prompt cursor to the nearest corresponding character position.
- [x] Clicking beyond the end of a prompt visual row moves the cursor to the nearest valid row/end position rather than corrupting prompt text.
- [x] Prompt click placement works when prompt text wraps and when the prompt viewport is scrolled.
- [x] Prompt click placement does not submit the prompt, alter the prompt text, clear autocomplete except where existing cursor movement semantics require it, or change provider/session payloads.
- [x] Mouse selection and prompt click placement do not regress existing keyboard prompt navigation, prompt editing, transcript scrolling, `/new`, or `/quit` behavior.
- [x] JSONL session files and provider request payloads contain no selection ranges, highlight markers, toast text, clipboard contents, or other TUI-only artifacts.
- [x] Verification includes automated state/input tests where practical; the real-TTY manual check for mouse drag selection, clipboard result, toast visibility, highlight clearing, and prompt cursor click placement remains a documented API-harness limitation.

## Technical Surface

- **TUI input and mouse routing (`src/tui/input/mod.rs`, `src/tui/input/keybindings.rs`, `src/tui/events/mod.rs`, `src/tui/mod.rs`):** Interpret mouse down/drag/up coordinates for selectable panes, distinguish click placement from drag selection, and avoid interfering with existing scroll and keyboard handling.
- **TUI layout and hit testing (`src/tui/layout.rs`, `src/tui/render/mod.rs`, `src/tui/render/prompt.rs`, `src/tui/render/transcript.rs`):** Map terminal coordinates to prompt/transcript text positions using the current rendered layout, wrapped rows, viewport offsets, and pane bounds.
- **TUI state (`src/tui/state/mod.rs`, `src/tui/prompt.rs`, `src/tui/transcript.rs`):** Add display-only selection drag state, selected range metadata, toast state, and prompt cursor placement helpers while preserving canonical prompt/transcript data as the source of truth.
- **Clipboard integration (`src/tui/*` or a small isolated helper):** Write copied text to the system clipboard from the TUI path only, surface success/failure to the reducer, and avoid logging or persisting clipboard contents.
- **Toast rendering (`src/tui/render/mod.rs` or a dedicated toast renderer):** Add a small transient overlay/status widget that can display copy success or failure without obscuring prompt editing for longer than necessary.
- **Tests (`src/tui/*`):** Cover coordinate-to-text mapping, drag lifecycle, selected text extraction, prompt cursor placement, toast state transitions, and display-only isolation from session/provider behavior where feasible.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0009: Reusable Terminal Markdown and Syntax Highlighting](../adr/0009-reusable-terminal-markdown-and-syntax-highlighting.md), [ADR-0010: TUI Mouse Selection, Clipboard, and Toast State](../adr/0010-tui-mouse-selection-clipboard-and-toast-state.md).

## UX Notes

- The success toast should say `Copied to clipboard`; the user's phrase "copied to the keyboard" is treated as clipboard intent.
- Toast placement should avoid covering the prompt cursor when possible; bottom/status-adjacent placement is acceptable if it remains readable.
- Toasts should expire automatically after a short duration and should be replaced or refreshed by a later copy result.
- Selection highlight should be transient and visually distinct from existing Markdown/code styling, focus indicators, and Matrix theme colors.
- Copy output should be plain text. Do not include ANSI escapes, borders, cursor glyphs, line numbers, selection markers, or UI labels unless those labels are actual selected transcript text.
- If terminal mouse support or OS clipboard integration is unavailable, the UI should fail plainly and keep the session usable. Clipboard operations are not worth crashing the spacecraft.

## Open Questions

- Which clipboard backend should implementation use for Rust terminal environments, and what platforms should be considered supported for v1?
- Should transcript selection copy soft-wrapped visual newlines exactly as displayed, or reconstruct the underlying logical transcript text where available?
- Should a drag that starts in the prompt and leaves the prompt pane clamp to the prompt selection, cancel, or switch behavior?
- What exact toast duration and placement should implementation standardize on?

## Revision History

- 2026-05-18: Status changed from Active to Completed after implementation review PASS. Implementation delivered prompt/transcript click-drag selection, app-loop-owned OSC 52 clipboard copy requests, success/failure toasts, highlight clearing, prompt click-to-cursor placement, toast expiry/redraw wiring, wrapped transcript selection mapping, and display-only isolation from provider/session state. Verification passed: `cargo fmt --check`, `cargo check`, and `cargo test` (396 unit tests + 1 integration). Manual real-TTY clipboard/mouse validation was unavailable in the API harness and remains the documented validation caveat.
- 2026-05-18: Status changed from Draft to Active after implementation plan review passed.
- 2026-05-18: Draft created for Mission Control TUI mouse selection auto-copy, clipboard toast confirmation, and prompt cursor click placement.
