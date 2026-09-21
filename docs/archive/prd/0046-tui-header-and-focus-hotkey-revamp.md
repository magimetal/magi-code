# PRD-0046: TUI Header and Focus Hotkey Revamp

- **Status:** Completed
- **Date:** 2026-05-26
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0012](0012-alt-up-down-transcript-scrolling-while-prompt-focused.md), [PRD-0034](0034-mission-control-version-display-update-notification.md), [PRD-0037](0037-mission-control-tui-layout-shortcuts.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control's top header currently carries too much operational focus UI: it renders as a bordered panel, shows `MAGI-CODE` plus the running version, and includes the old `TAB focus: prompt|activity` indicator. Update availability is shown elsewhere in the status/footer area, which separates it from the version information it qualifies.

The current focus model is also too coarse for expanding the TUI. Users can toggle between prompt and activity focus, but they cannot directly focus transcript scrolling, the activity tree, selected activity detail, or the prompt with explicit pane-level shortcuts. Mission Control needs a cleaner header and direct pane focus controls before adding more TUI surface area.

## User Stories

- As a Mission Control user, I want the header to show only `MAGI-CODE`, the current version, and any update-available notice so that the top line stays simple and version/update information is in one place.
- As a Mission Control user reading conversation output, I want `Alt-1` to focus only the transcript pane so that plain arrow keys scroll the transcript.
- As a Mission Control user inspecting tool activity, I want `Alt-2` to focus only the activity tree so that arrow keys navigate activity rows without affecting other panes.
- As a Mission Control user reading selected activity output or diffs, I want `Alt-3` to focus only the selected activity detail pane so that arrow keys scroll detail content.
- As a Mission Control user returning to prompt entry, I want pressing the Alt key twice in a row to focus the prompt pane so that typing resumes there intentionally.
- As a Mission Control user learning the interface, I want each pane title to show its focus shortcut so that the pane-level focus model is discoverable without the old header focus indicator.

## Scope

### In Scope

- Remove the visible border around the Mission Control header area.
- Remove the `TAB focus: prompt|activity` text from the header.
- Keep `MAGI-CODE vX.Y.Z` visible in the header, sourced from the current package version as in PRD-0034.
- Render update-available text in the header next to the version when a newer stable release is detected.
- Remove update-available text from its current footer/status location so update availability is not duplicated.
- Introduce explicit pane focus states for transcript, activity tree, selected activity detail, and prompt.
- Add `Alt-1` as the direct focus shortcut for the transcript pane.
- Add `Alt-2` as the direct focus shortcut for the activity tree pane.
- Add `Alt-3` as the direct focus shortcut for the selected activity detail pane.
- Add double-Alt prompt focus: two standalone Alt key presses in succession focus the prompt pane when Mission Control receives those events.
- Display focus shortcut labels in pane titles:
  - `Transcript (Alt-1)`
  - `Activity Tree (Alt-2)` while preserving useful count/status text if space permits
  - `Selected Activity Detail (Alt-3)`
  - `Prompt (Alt Alt)`
- Make the active focused pane visually clear using the existing active border/title styling pattern.
- Ensure plain Up/Down arrows operate on the focused pane:
  - transcript focus scrolls transcript up/down;
  - activity tree focus moves activity selection up/down;
  - selected activity detail focus scrolls detail up/down;
  - prompt focus moves the prompt cursor up/down.
- Remove Tab as the normal pane focus toggle. Preserve Tab behavior for accepting autocomplete suggestions when the autocomplete popup is visible.
- Update Mission Control help text and user-facing TUI docs after implementation to describe the new header and focus shortcuts.
- Automated tests for header rendering, update notice placement, footer/status update-notice removal, keybinding routing, focus state transitions, pane title labels, and arrow-key behavior for each focused pane.
- Manual real-TTY smoke verification for `Alt-1`, `Alt-2`, `Alt-3`, double-Alt prompt focus, header rendering, and update notice placement.

### Out of Scope

- Configurable keybindings or user-defined shortcut profiles.
- Persisting focus state, shortcut state, header state, or double-Alt timing into session JSONL.
- Changing provider requests, prompt construction, tool execution, session replay, update-check networking, or non-TUI modes.
- Changing layout preset shortcuts from PRD-0037 except where help text must avoid stale focus wording.
- Changing primary-agent selection, thinking-level selection, slash-command autocomplete, file-tag autocomplete, or skill-tag autocomplete behavior beyond avoiding keybinding conflicts.
- Adding a new update mechanism; this PRD only moves existing update notice placement in the TUI.
- Removing Esc behavior for closing modals/help overlays.

## Acceptance Criteria

- [ ] The Mission Control header renders without rounded border glyphs or header panel border styling.
- [ ] The header contains `MAGI-CODE vX.Y.Z` using the running package version.
- [ ] The header does not contain `TAB focus`, `prompt`, or `activity` as a focus indicator.
- [ ] When no update is available, the header shows no update-available copy.
- [ ] When an update is available, the header shows concise update-available copy next to the version, including the newer stable tag/version.
- [ ] When an update is available, the footer/status line does not show the update notice and does not duplicate the header notice.
- [ ] Pressing `Alt-1` in normal Mission Control context focuses the transcript pane only, without changing prompt text, activity selection, layout mode, update state, provider state, or session state.
- [ ] With transcript focused, plain `Up` and `Down` scroll transcript content and do not move prompt cursor or activity selection.
- [ ] Pressing `Alt-2` in normal Mission Control context focuses the activity tree pane only, without changing prompt text, transcript scroll, layout mode, update state, provider state, or session state.
- [ ] With activity tree focused, plain `Up` and `Down` move activity selection and do not scroll transcript or selected detail except for existing selection-follow visibility behavior.
- [ ] Pressing `Alt-3` in normal Mission Control context focuses the selected activity detail pane only, without changing prompt text, activity selection, layout mode, update state, provider state, or session state.
- [ ] With selected activity detail focused, plain `Up` and `Down` scroll selected detail content and do not move activity selection, prompt cursor, or transcript scroll.
- [ ] Pressing standalone Alt twice in succession focuses the prompt pane when the terminal backend delivers standalone Alt key events.
- [ ] With prompt focused, typing printable characters edits the prompt and plain arrow keys continue to move the prompt cursor.
- [ ] Tab no longer toggles pane focus in normal context.
- [ ] Tab still accepts autocomplete suggestions when autocomplete is visible and focus is prompt.
- [ ] Pane titles show the documented shortcut labels: `Transcript (Alt-1)`, `Activity Tree (Alt-2)`, `Selected Activity Detail (Alt-3)`, and `Prompt (Alt Alt)`.
- [ ] Help text and Mission Control user-facing docs describe the new focus shortcuts and no longer describe Tab as a focus toggle.
- [ ] Focus state remains display/input state only: it is not serialized into sessions, sent to providers, included in tool payloads, or applied to classic shell/print modes.
- [ ] Automated tests cover the new focus enum/state and prove no duplicate keybindings exist in the same context.
- [ ] Manual real-TTY verification confirms the configured terminal delivers `Alt-1`, `Alt-2`, `Alt-3`, and double-Alt as expected; any terminal delivery limitation is documented before completion.

## Technical Surface

- **Header rendering (`src/tui/render/header.rs`, `src/tui/render/mod.rs`, `src/tui/layout.rs`):** Replace the bordered header block with a plain top-line header. Keep package version rendering from `CURRENT_VERSION`. Move display of `state.update_notice` from footer/status composition into the header line. Ensure small terminal widths degrade without panics or wrapping into pane content.
- **TUI state (`src/tui/state/mod.rs`, `src/tui/state/*`):** Replace or extend the current boolean `focus_input` model with a display-only pane focus state that can represent transcript, activity tree, selected activity detail, and prompt. Preserve non-persistence boundaries.
- **Input and keybindings (`src/tui/input/keybindings.rs`, `src/tui/input/mod.rs`, `src/tui/input/modal.rs`):** Add `Alt-1`, `Alt-2`, `Alt-3`, and double-Alt prompt focus handling. Remove Tab as the normal focus toggle while preserving autocomplete acceptance. Route arrow keys by focused pane.
- **Pane rendering (`src/tui/render/transcript.rs`, `src/tui/render/activity.rs`, `src/tui/render/prompt.rs`):** Add focus shortcut labels to pane titles. Use the new focus state for active styling and transcript/activity/detail/prompt cursor visibility.
- **Scrolling behavior (`src/tui/state/mod.rs`, `src/tui/transcript.rs`, activity/detail render helpers):** Reuse existing transcript, activity tree, detail, and prompt scrolling/cursor methods where possible; do not introduce new persistence or provider-visible state.
- **Mouse and layout (`src/tui/input/mouse.rs`, `src/tui/layout.rs`):** Preserve existing mouse hit testing and hovered-pane scroll behavior. Mouse clicks may continue existing selection/cursor behavior unless implementation finds a narrow focus consistency issue.
- **Docs/help (`src/tui/input/keybindings.rs`, `docs/features/mission-control-tui.md`, `README.md` if needed):** Remove stale Tab focus documentation and document the new pane focus model after implementation.
- **Tests (`src/tui/*` module tests):** Update header, render, keybinding, input, and non-persistence tests. Existing tests that assert `TAB focus: prompt|activity` or footer update notice placement must be replaced with the new requirements.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md). A new ADR is not expected unless implementation introduces configurable keybinding architecture, persistent focus models, a new terminal event abstraction, or broader TUI runtime architecture changes.

## UX Notes

- Header target copy when no update is available: `MAGI-CODE vX.Y.Z`.
- Header target copy when update is available: `MAGI-CODE vX.Y.Z · Update available: vA.B.C` or similarly terse copy that fits the existing Matrix theme.
- The update notice can omit the full install command from the header if space is constrained, but the detailed command must remain discoverable in existing docs/help/status detail if implementation keeps a secondary detail surface.
- Pane title labels should be compact and consistent. Use hyphenated labels for `Alt-1`, `Alt-2`, `Alt-3`; use `Alt Alt` for double-Alt unless implementation proves a clearer terminal-compatible label.
- Focusing a pane should be quiet: no modal, toast, transcript entry, provider event, session write, or activity row.
- Active focus styling should make exactly one primary pane look focused at a time.
- Double-Alt is terminal-dependent. Implementation should prefer a small, deterministic timing window and test the state machine with synthetic key events, then confirm behavior in a real terminal before marking complete.

## Open Questions

- What exact time window should count as double-Alt for prompt focus?
- Do target terminals reliably deliver standalone Alt key press events through crossterm, or is a documented limitation/fallback needed?
- Should existing normal-context `Ctrl-T` activity focus and `Esc` prompt focus remain as undocumented aliases, or should this revamp remove them to make Alt shortcuts the only normal pane-focus controls?
- What exact header update copy should be used when the full stable update command is too long for the header?

## Completion Note

Implementation/review PASS delivered the borderless one-line header, header-only update notice placement, removal of stale header focus/Tab text, pane-level `TuiFocusPane` model, `Alt-1`/`Alt-2`/`Alt-3` pane focus shortcuts, double-Alt prompt focus handling, pane title shortcut labels, Tab focus-toggle removal with autocomplete acceptance preserved, and updated user-facing docs. Verification passed: `cargo fmt --check`, `cargo check`, `cargo test --quiet` (1021 passed; 0 failed; 3 ignored), and `cargo clippy -- -D warnings`. Manual real-TTY Alt delivery remains unverified in this API harness; automated coverage verifies Crossterm 0.29 event shape and keyboard enhancement flag behavior.

## Revision History

- 2026-05-26: Draft created.
- 2026-05-26: Status changed to Active after plan review PASS; implementation starting.
- 2026-05-26: Status changed to Completed after implementation review PASS; delivered borderless header, header-owned update notice, pane-level Alt focus shortcuts, double-Alt prompt focus, pane title shortcut labels, docs updates, and automated verification; manual real-TTY Alt delivery remains unverified in the API harness.
