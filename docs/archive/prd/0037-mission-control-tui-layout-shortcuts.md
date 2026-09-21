# PRD-0037: Mission Control TUI Layout Shortcuts

- **Status:** Completed
- **Date:** 2026-05-22
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0012](0012-alt-up-down-transcript-scrolling-while-prompt-focused.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control TUI currently uses a fixed body split where the transcript receives most horizontal space and the activity tree/detail column receives the remainder. That default is appropriate while reading assistant output, but it makes detailed tool activity, diffs, and nested activity inspection cramped when users are actively investigating the activity panes.

Users need quick keyboard shortcuts to switch between the default transcript-focused layout and an activity-focused layout without leaving the TUI, changing focus, resizing the terminal, or persisting layout state into sessions.

## User Stories

- As a Mission Control TUI user inspecting tool activity, I want Ctrl-Shift-Right Arrow to give the activity tree and selected activity detail pane the majority of the screen so that I can read activity metadata, output, and diffs with less horizontal truncation.
- As a Mission Control TUI user returning to conversation flow, I want Ctrl-Shift-Left Arrow to restore the default transcript-focused layout so that assistant and transcript content again receive the majority of the screen.
- As a user with prompt or activity focus, I want the layout shortcut to preserve my current focus, prompt draft, selected activity, scroll positions, and running prompt state so that changing layout is display-only.

## Scope

### In Scope

- Add Mission Control TUI keyboard handling for Ctrl-Shift-Right Arrow to switch the body layout into an activity-focused column sizing mode.
- Add Mission Control TUI keyboard handling for Ctrl-Shift-Left Arrow to restore the default transcript-focused column sizing mode.
- Define the default transcript-focused layout as the current/default body split where the transcript receives the larger horizontal share and activity panes receive the smaller share.
- Define the activity-focused layout as a body split where the activity tree plus selected activity detail region receives the larger horizontal share and the transcript receives the smaller share.
- Preserve existing vertical split behavior inside the activity column between activity tree and selected detail unless implementation discovers a narrow reason to adjust it.
- Preserve prompt text, prompt cursor, prompt focus/activity focus, selected activity, expansion state, transcript scroll, detail scroll, running/canceling state, modals, and session/provider/tool behavior when the layout changes.
- Preserve existing Alt-Right/Alt-Left layout shortcuts as secondary aliases where terminals deliver those events.
- Update Mission Control help/status documentation for the new shortcuts after implementation.
- Automated tests for keybinding routing, reducer/state behavior, and layout geometry for both layout modes.
- Manual real-TTY smoke verification for terminal delivery of Ctrl-Shift-Left/Ctrl-Shift-Right, secondary Alt-Left/Alt-Right aliases, and visual layout behavior.

### Out of Scope

- Drag-to-resize panes, mouse resizing, arbitrary percentage controls, configurable keybindings, or persisted user layout preferences.
- Additional layout presets beyond default transcript-focused and activity-focused modes.
- Changing activity tree/detail vertical proportions except where necessary to preserve existing behavior under the wider activity column.
- Changing prompt height behavior, help/modal geometry, activity data models, transcript rendering semantics, provider requests, tool execution, session JSONL storage, or classic shell/print modes.
- Renaming panes, redesigning the overall Mission Control information architecture, or changing existing Alt-Up/Alt-Down transcript/detail scrolling behavior.

## Acceptance Criteria

- [ ] Pressing Ctrl-Shift-Right Arrow in Mission Control switches to an activity-focused layout where the combined activity tree/detail column receives the majority of body width and the transcript receives less width.
- [ ] Pressing Ctrl-Shift-Left Arrow in Mission Control restores the default transcript-focused layout where the transcript receives the majority of body width and the activity tree/detail column receives less width.
- [ ] Repeated Ctrl-Shift-Right Arrow presses while already activity-focused are stable no-ops and do not drift pane percentages or corrupt state.
- [ ] Repeated Ctrl-Shift-Left Arrow presses while already transcript-focused/default are stable no-ops and do not drift pane percentages or corrupt state.
- [ ] The default Mission Control startup layout remains transcript-focused without requiring a shortcut.
- [ ] Layout changes preserve prompt text, prompt cursor, prompt focus/activity focus, selected activity, expansion state, transcript scroll, detail scroll, running prompt/cancel state, and modal visibility.
- [ ] Layout mode is display-only and is not persisted to JSONL sessions, sent to providers, included in tool payloads, or applied to non-TUI modes.
- [ ] Existing Alt-Up/Alt-Down transcript scrolling in prompt focus and detail scrolling in activity focus continue to behave as specified.
- [ ] Existing plain Left/Right prompt cursor movement and activity collapse/expand behavior continue to work; Ctrl-Shift-Left/Ctrl-Shift-Right are reserved for primary layout shortcuts and Alt-Left/Alt-Right remain secondary aliases.
- [ ] Help text or equivalent discoverability text documents Ctrl-Shift-Right as activity-focused layout and Ctrl-Shift-Left as transcript-focused/default layout, with Alt aliases noted only as secondary shortcuts.
- [ ] Automated tests cover Ctrl-Shift-Left/Ctrl-Shift-Right keybinding routing without duplicate keybindings in the same context and preserve Alt alias coverage.
- [ ] Automated tests cover layout geometry for both transcript-focused and activity-focused modes at representative terminal sizes.
- [ ] Manual real-TTY verification confirms Ctrl-Shift-Left/Ctrl-Shift-Right are delivered by the terminal backend and visually resize the columns in `magi-code --tui`; Alt aliases may remain terminal-dependent.

## Technical Surface

- **TUI layout (`src/tui/layout.rs`):** Replace the fixed horizontal body split with layout mode-aware constraints for transcript-focused and activity-focused sizing. Keep the existing activity tree/detail vertical split unless scoped implementation evidence requires otherwise.
- **TUI state (`src/tui/state/mod.rs`):** Add display-only layout mode state to `MissionControlState`; do not serialize it to sessions or provider/tool payloads.
- **TUI input/keybindings (`src/tui/input/keybindings.rs`, `src/tui/input/mod.rs`):** Add context-safe Ctrl-Shift-Left/Ctrl-Shift-Right actions that switch layout modes without mutating prompt text or activity selection. Preserve Alt-Left/Alt-Right as secondary aliases where possible. Ensure no duplicate keybindings within the same context.
- **TUI rendering (`src/tui/render/mod.rs`, `src/tui/render/transcript.rs`, `src/tui/render/activity.rs`):** Ensure render paths use the layout-mode geometry and remain stable at narrow terminal widths.
- **TUI help/documentation (`src/tui/input/keybindings.rs`, `README.md`):** Document the new primary Ctrl-Shift Mission Control shortcuts after implementation, noting Alt only as secondary aliases.
- **Sessions/provider/runtime (`src/sessions/*`, `src/agent/mod.rs`, `src/providers/*`, `src/tools/*`):** No behavior change expected; verify layout mode remains display-only.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md). A new ADR is not expected unless implementation introduces a generalized layout persistence/configuration architecture or a broader TUI state model change.

## UX Notes

- Ctrl-Shift-Right should read as "make room for the right-side activity area"; Ctrl-Shift-Left should read as "return space to the left transcript area." Alt-Right/Alt-Left remain secondary aliases only where terminal delivery supports them.
- Use simple, predictable presets rather than incremental resizing in v1. The user request is directional, but the desired behavior is a toggle between two named layouts.
- Keep layout changes immediate and quiet; no modal, confirmation, provider event, or transcript entry is needed.
- If some terminals do not report Ctrl-Shift-Left/Ctrl-Shift-Right or Alt aliases consistently, document the limitation before marking the PRD complete and preserve automated coverage for the crossterm events the app receives.
- Suggested v1 proportions: keep default at the current 60% transcript / 40% activity split, and use the inverse or similar clear majority for activity-focused mode. Final exact percentages can be implementation-selected if tests prove the intended majority relationship.

## Open Questions

- Should the current layout mode be surfaced in the status/help text only, or should there be a persistent indicator when activity-focused mode is active?
- Should Ctrl-Shift-Left close or ignore activity-focused mode when a modal/help overlay is visible, or should modal-specific key handling continue to take precedence?

## Revision History

- 2026-05-22: Updated primary documented shortcuts to Ctrl-Shift-Right activity-focused and Ctrl-Shift-Left transcript-focused after user terminal feedback; Alt-Right/Alt-Left retained as secondary aliases. Manual real-TTY smoke remains required for terminal emulator key encoding variability.
- 2026-05-22: Status changed from Active to Completed after implementation completed; delivered primary Ctrl-Shift-Right activity-focused and Ctrl-Shift-Left transcript-focused Mission Control body layout shortcuts, retained Alt-Right/Alt-Left as secondary aliases, added display-only layout state, help/docs updates, and automated coverage for key routing, reducer behavior, layout geometry, and non-persistence boundaries. Verification passed: `cargo fmt --check`, `cargo test tui` (319 passed), `cargo test --quiet` (789 unit + 2 integration passed), display-only safety `rg` check, and reviewer-run targeted tests. Manual real-TTY smoke was not run in the noninteractive environment; residual maintainer-action caveat remains for terminal emulator Ctrl-Shift-arrow and Alt-arrow encoding variability.
- 2026-05-22: Marked Active after plan review PASS.
- 2026-05-22: Draft created.
