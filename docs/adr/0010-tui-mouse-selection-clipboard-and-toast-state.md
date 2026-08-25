# ADR-0010: TUI Mouse Selection, Clipboard, and Toast State

- **Status:** Accepted
- **Date:** 2026-05-18
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0014](../prd/0014-mission-control-tui-mouse-selection-copy-and-cursor-placement.md); [ADR-0007](0007-opt-in-ratatui-mission-control-tui.md); [ADR-0009](0009-reusable-terminal-markdown-and-syntax-highlighting.md)
- **Supersedes:** None

## Context

Mission Control already owns an opt-in ratatui/crossterm TUI under `src/tui/` with mouse capture enabled in `src/tui/terminal.rs`, pane hit-testing in `src/tui/layout.rs`, mouse-wheel routing in `src/tui/mod.rs`, display-only state in `src/tui/state/mod.rs`, and prompt cursor/editing logic in `src/tui/prompt.rs`. The current mouse behavior is limited to scrolling. Users now need to select text in the prompt or transcript with click-drag-release, automatically copy the selected text to the clipboard, clear the highlight, show a transient copied toast, and click in the prompt to move the cursor to that visual position.

This crosses the ADR trigger threshold because it changes TUI input architecture, adds a transient notification subsystem, and requires an explicit clipboard integration choice. The implementation must preserve the existing Mission Control boundary: TUI focus, layout, selection, toast, and render state remain display-only and must not enter JSONL sessions, provider payloads, tool results, or classic CLI output.

## Decision Drivers

- Provide predictable mouse selection in terminal panes without destabilizing keyboard-first prompt editing.
- Copy selected text to the user's clipboard while keeping dependency and platform risk bounded.
- Reuse existing ratatui/crossterm TUI ownership instead of adding a second UI framework or async runtime.
- Keep selection, highlight, toast, cursor-click, and pane geometry state ephemeral and display-only.
- Map terminal coordinates through the same wrapping/Unicode-width rules used for rendered prompt and transcript text.
- Preserve terminal lifecycle safety: raw mode, alternate screen, mouse capture, and cleanup stay owned by `TerminalGuard`.
- Keep tests focused on pure coordinate/state transformations plus light render checks; avoid brittle full-screen snapshots.

## Options Considered

### Option A: Use crossterm mouse events, an internal selection/toast model, and OSC 52 clipboard copy

- Pros: Uses the existing TUI dependency stack; no new clipboard crate is required because `base64` is already available; OSC 52 is the terminal-native clipboard mechanism and works over many local and remote terminal sessions; keeps the implementation inside `src/tui/`; can be hidden behind a small clipboard adapter for future replacement.
- Cons: OSC 52 support depends on the terminal and its clipboard settings; failures may be silent or difficult to detect; copy behavior must be manually verified across terminals.

### Option B: Add a system clipboard crate such as `arboard` behind a TUI clipboard adapter

- Pros: Direct OS clipboard access gives clearer success/failure semantics on supported desktops; avoids depending on terminal OSC 52 support.
- Cons: Adds a new external dependency with platform backends and Linux display-server caveats; may fail in SSH/headless environments where OSC 52 would work; expands build/runtime surface for an opt-in TUI feature.

### Option C: Keep terminal-native selection only and do not intercept selection/copy

- Pros: Lowest implementation and dependency cost; preserves terminal emulator defaults.
- Cons: Does not satisfy auto-copy, highlight clearing, toast confirmation, or prompt cursor repositioning; alternate-screen mouse capture already means Mission Control owns much of the mouse interaction.

### Option D: Store rendered spans/coordinates as durable transcript metadata

- Pros: Could make coordinate mapping straightforward by replaying exact render output.
- Cons: Violates the display-only TUI boundary; risks leaking layout/render artifacts into sessions or provider context; couples persistence to terminal size and theme.

## Decision

Chosen: **Use crossterm mouse events, an internal selection/toast model, and OSC 52 clipboard copy**.

Rationale: Mission Control already owns mouse capture and pane hit-testing through crossterm and ratatui. The smallest architecture is to extend that event path for drag selection and prompt-click cursor movement, not to add a parallel input system. Clipboard writes should start with a narrow TUI clipboard adapter that emits an OSC 52 copy sequence using the existing `base64` dependency and terminal output ownership. Do not add an external clipboard crate in the first implementation. If OSC 52 proves insufficient for target terminals, add a later adapter implementation and record that material dependency change with a new or updated ADR.

The implementation should add a display-only selection model to `MissionControlState` or a closely scoped `src/tui/input/selection.rs` module. Selection state should track the selected pane (`Prompt` or `Transcript`), anchor and current terminal/text positions, and derived byte ranges only for the current rendered content. While dragging, render selected text with an inverted/highlight style. On mouse button release, derive the selected plain text, copy it through the clipboard adapter, clear selection immediately, and show a transient toast such as `Copied to clipboard`. If the copy operation reports a local write error, clear selection and show an error toast instead.

Prompt click-to-cursor should reuse the existing prompt wrapping and Unicode-width cursor logic in `src/tui/prompt.rs`. The coordinate-to-byte-index helper should clamp to valid UTF-8 character boundaries and account for prompt scroll, content-area offsets, wrapping, newlines, wide glyphs, and combining marks. Clicking inside the prompt focuses the prompt, moves `prompt_cursor`, makes the cursor visible, and does not submit or mutate prompt text.

Transcript selection should select from `MissionControlState::transcript_visual_text()` or the richer rendered transcript display model introduced by ADR-0009, whichever is the current source of truth at implementation time. The selected text copied to the clipboard must be plain source/readable text, not ratatui spans, ANSI escapes, border characters, cursor glyphs, or toast text. Mapping must account for transcript scroll and wrapped visual rows.

Toast rendering should be a small display-layer widget or overlay under `src/tui/`, anchored in an unobtrusive area such as above the status bar or near the prompt/status region. Toast state is transient in memory, expires from the app loop using `Instant`/duration or an equivalent tick mechanism, and is cleared on session reset. It must not be sent through `OutputEvent`, `ActivityEvent`, session persistence, provider messages, or tool payloads.

## Consequences

- **Positive:** Mouse selection and prompt cursor repositioning fit the existing crossterm event loop and ratatui render pipeline.
- **Positive:** No new clipboard dependency is required for the first implementation; `base64` already exists for OSC 52 payload encoding.
- **Positive:** A clipboard adapter keeps a future `arboard`/system-clipboard backend possible without spreading terminal escape handling through the TUI.
- **Positive:** Selection, highlight, and toast state remain testable as pure display state and stay outside provider/session semantics.
- **Negative:** OSC 52 clipboard behavior varies by terminal, multiplexer, remote shell, and user settings.
- **Negative:** Coordinate-to-text mapping is easy to get wrong with wrapping, scrolling, Unicode width, and Markdown-rendered transcript spans.
- **Negative:** Mouse capture can conflict with users' terminal-native selection expectations; keyboard workflows must remain complete.
- **Follow-on constraints:** Do not persist TUI selection, highlight, toast, focus, layout rectangles, cursor blink, or render-derived spans.
- **Follow-on constraints:** Do not copy secrets from hidden/internal payloads; copy only user-visible prompt/transcript text after existing transcript sanitization/rendering boundaries.
- **Follow-on constraints:** Do not add `tokio`, a component framework, or broad runtime rewrites for this feature.

## Implementation Impact

- **Dependencies (`Cargo.toml`):** No new dependency for the first implementation. Reuse `crossterm` mouse events and existing `base64` for OSC 52. If a system clipboard fallback is later required, add it behind a TUI clipboard adapter and revisit this decision.
- **Terminal lifecycle (`src/tui/terminal.rs`):** Keep `EnableMouseCapture`/`DisableMouseCapture` owned by `TerminalGuard`; add clipboard escape emission only through a controlled adapter path, not ad hoc `println!`/`eprintln!` calls.
- **Event loop (`src/tui/mod.rs`):** Extend `handle_mouse_event` beyond wheel routing to handle press, drag, and release for prompt/transcript selection and prompt click-to-cursor. Continue ignoring unrelated mouse events safely.
- **State (`src/tui/state/mod.rs` and likely `src/tui/input/selection.rs`):** Add ephemeral selection and toast state plus reducers/helpers for start/update/finish selection, clearing selection, showing/expiring toast, and resetting display-only state.
- **Prompt mapping (`src/tui/prompt.rs`):** Expose or add tested helpers for visual row/column to byte index using existing Unicode-width and wrapping behavior. Clamp to valid character boundaries.
- **Transcript mapping (`src/tui/transcript.rs`, `src/tui/render/transcript.rs`, and ADR-0009 renderer consumers):** Add a plain-text coordinate mapping for rendered transcript rows that respects scroll/wrap and excludes pane borders, ANSI/control characters, and ratatui style spans.
- **Rendering (`src/tui/render/mod.rs`, `src/tui/render/prompt.rs`, `src/tui/render/transcript.rs`):** Render active selection highlight while dragging, clear it after copy, and draw the transient toast overlay/widget without obscuring critical status permanently.
- **Persistence/provider boundaries:** No schema migration. No changes to session JSONL, provider request bodies, `OutputEvent` semantics, tool result payloads, or classic print/shell output are expected.

## Verification

- **Automated:** Unit tests for prompt coordinate-to-byte-index mapping with ASCII, newlines, wrapping, emoji/wide glyphs, combining marks, clicks past end-of-line, and scrolled prompt content.
- **Automated:** Unit tests for transcript coordinate-to-selection mapping with wrapping, transcript scroll, multi-line selections, reversed drag direction, empty selection, and clamping outside content areas.
- **Automated:** Unit tests for selection reducer behavior: start drag, update drag, release copies non-empty text, release clears highlight, empty selection does not copy, pane changes cancel or clamp selection.
- **Automated:** Unit tests for toast state: success/error message set, expiration clears it, session reset clears it, and no toast state appears in output/provider/session structures.
- **Automated:** Render tests with ratatui `TestBackend` for selection highlight and toast presence/absence, avoiding brittle full-screen golden snapshots.
- **Automated:** Regression tests proving selected/copied text excludes prompt cursor glyphs, pane borders, ANSI/control sequences, and ratatui style artifacts.
- **Manual:** In a real TTY, drag-select transcript text and prompt text, release, confirm clipboard contents, highlight clearing, and copied toast.
- **Manual:** Click prompt positions across wrapped lines and Unicode text; verify cursor moves correctly and typing inserts at that position.
- **Manual:** Verify terminal restore and mouse behavior after exit, copy failure/unsupported terminal behavior, small terminal sizes, and existing keyboard-only workflows.

## Notes

OSC 52 should be treated as a best initial clipboard mechanism, not a universal guarantee. Known revisit triggers: common target terminals fail to copy, users need explicit success/failure detection, or Linux desktop environments require direct clipboard integration. At that point, add a system clipboard backend behind the adapter rather than replacing selection/render state.

The toast copy should say `Copied to clipboard`, not `keyboard`. The user's prompt used `keyboard`; that is treated as a wording slip. Mission status text stays terse and truthful. Apparently the machine can copy text, but it still refuses to read minds.

2026-08-24: [ADR-0059](0059-use-tui-textarea-2-for-mission-control-prompt-editing.md) is the current prompt-editor contract and supersedes the old implementation and file-path details recorded above; the original decision remains historical.

## Status History

- 2026-05-18: Accepted
- 2026-08-24: Note added linking [ADR-0059](0059-use-tui-textarea-2-for-mission-control-prompt-editing.md) as the current prompt-editor contract; it supersedes the old implementation and file-path details.
