# PRD-0031: Alt-C Running Prompt Cancellation

- **Status:** Completed
- **Date:** 2026-05-21
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0005](0005-live-tui-streaming-assistant-tool-events.md), [PRD-0012](0012-alt-up-down-transcript-scrolling-while-prompt-focused.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control TUI users can submit a prompt that starts a long-running assistant/provider/tool turn, but there is no user action to stop that running prompt once it is in flight. If the prompt is wrong, too expensive, or no longer needed, the user must wait for the turn to finish or terminate the whole application.

Users need a clear, low-friction cancellation action for the active running prompt. While a prompt is running, the transcript border should also show which prompt is currently active, and the bottom-left transcript status label should expose the cancellation shortcut in the same status region.

## User Stories

- As a developer who submitted the wrong prompt, I want to press Alt-C while the prompt is running so that I can stop the active turn without closing Mission Control.
- As a developer monitoring a long-running prompt, I want the transcript border to show the running prompt text so that I can confirm what work is currently in progress.
- As a developer learning the TUI controls, I want `(alt-c to cancel)` shown only while cancellation is available so that the shortcut is discoverable without adding persistent clutter.
- As a developer reviewing completed transcript history, I want cancellation UI state to disappear after the run finishes or is canceled so that the transcript does not imply stale activity.

## Scope

### In Scope

- Add an Alt-C keyboard action in Mission Control TUI that requests cancellation of the currently running prompt/turn.
- Show the actual running prompt text on the transcript border while a prompt is running.
- Show `(alt-c to cancel)` beside the bottom-left transcript status/activity label only while a prompt is running and cancelable.
- Style `(alt-c to cancel)` as darker green and non-bold; keep the running prompt text legible and visually distinct from the hint.
- Stop the active provider/agent turn as promptly and safely as the existing runtime boundaries allow.
- Ensure cancellation produces a visible, safe transcript/activity indication that the running prompt was canceled.
- Preserve prompt editor contents and allow the user to enter or submit a new prompt after cancellation completes.
- Avoid persisting TUI-only border text, hint styling, focus state, or layout state into JSONL sessions.

### Out of Scope

- Adding cancellation controls to classic line mode, `--print`, or non-TUI execution paths.
- Adding mouse-click cancellation, command-palette cancellation, slash commands, or configurable keybindings.
- Guaranteeing immediate termination of already-started external child processes or provider network calls if the underlying boundary cannot safely interrupt them in v1.
- Adding pause/resume, retry, rollback, undo, or partial-result editing semantics.
- Changing tool cwd/root safety, provider authentication, session storage format, or provider-facing tool result payloads except where a narrow cancellation result/status is required.
- Persisting canceled prompt border/hint render artifacts in session history.

## Acceptance Criteria

- [x] While a prompt/turn is running in Mission Control TUI, the transcript border displays the actual running prompt text.
- [x] While a prompt/turn is running and cancellation is available, the transcript border displays `(alt-c to cancel)` beside the bottom-left transcript status/activity label (for example, next to `prompt running`).
- [x] The `(alt-c to cancel)` hint is rendered in darker green with no bold styling.
- [x] When no prompt/turn is running, the transcript border does not display stale running prompt text or `(alt-c to cancel)`.
- [x] Pressing Alt-C while a prompt/turn is running requests cancellation of that active turn and does not submit prompt editor text.
- [x] Pressing Alt-C when no prompt/turn is running is a stable no-op or produces a non-disruptive diagnostic; it must not modify prompt text, transcript content, session state, or provider state.
- [x] After cancellation is requested, Mission Control shows a clear canceled/canceling state in the transcript and/or activity surface without exposing provider credentials, raw request payloads, or secret-like content.
- [x] After cancellation settles, the user can continue editing the prompt and submit a new prompt without restarting the TUI.
- [x] Cancellation does not leave the application in a permanently running, locked, or unresponsive state.
- [x] Cancellation does not persist TUI-only border labels, hint text styling, focus markers, or layout artifacts into JSONL sessions.
- [x] Provider-facing continuation and tool-result semantics remain safe and coherent; if a cancellation result is recorded, it is a deliberate status/result rather than rendered UI text.
- [x] Existing prompt editing shortcuts, transcript scrolling shortcuts, `/new`, `/quit`, and normal successful prompt execution do not regress.
- [x] Automated tests cover Alt-C input routing for running and not-running states.
- [x] Automated tests cover TUI state/render model behavior for running prompt border text, hint visibility, and clearing after completion/cancellation.
- [x] Automated or targeted integration tests cover cancellation lifecycle behavior enough to prove the TUI exits the running state and accepts another prompt.
- [ ] Manual real-TTY verification confirms the border text/hint styling, Alt-C behavior, terminal responsiveness, and post-cancel prompt usability in `magi-code --tui`. Manual real-TTY Mission Control smoke was not exercised in this non-interactive agent environment. Automated cancellation, formatting, check, targeted TUI, and full test verification passed, but actual terminal rendering/styling and live terminal responsiveness remain unverified and should be smoke-tested by a maintainer in `magi-code --tui`.

## Technical Surface

- **TUI input (`src/tui/input/mod.rs`, `src/tui/input/keybindings.rs`, `src/tui/events/mod.rs`):** Reserve Alt-C for running prompt cancellation in Mission Control and route it without mutating prompt editor text.
- **TUI state (`src/tui/state/mod.rs`):** Track the current running prompt text, cancellation availability, canceling/canceled status, and clearing behavior after completion/cancellation.
- **TUI rendering (`src/tui/render/transcript.rs`, `src/tui/render/mod.rs`):** Render the running prompt text on the transcript border and render the darker-green non-bold `(alt-c to cancel)` hint beside the bottom-left transcript status/activity label only while active.
- **Agent/runtime cancellation boundary (`src/agent/mod.rs`, `src/agent/runner.rs`, `src/providers/*`, `src/tools/*`):** Provide a safe cancellation signal or cancellation-aware lifecycle path for the active turn without widening tool or provider safety boundaries.
- **Output/activity events (`src/output.rs`, `src/tool_display.rs`):** Surface canceling/canceled status to transcript/activity views using safe display-only metadata.
- **Sessions (`src/sessions/*`):** Preserve durable transcript semantics and avoid persisting TUI-only border/hint/focus/render artifacts.
- **Documentation (`README.md`):** After implementation, document the Mission Control Alt-C cancellation shortcut and its limits.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md). A new ADR may be needed if implementation introduces a general runtime cancellation architecture, provider interruption contract, or session schema change.

## UX Notes

- The transcript border should remain readable if the running prompt is long. Truncate or elide the prompt text predictably rather than wrapping the border into unusable layout.
- The hint text must appear only when it is actionable. If cancellation has already been requested, prefer a `canceling`/`canceled` status over continuing to advertise Alt-C.
- The darker-green hint should align with the Matrix-green theme vocabulary without using bold emphasis.
- The running prompt text should identify the active user request, not an internal provider payload or rewritten system/developer prompt.
- Cancellation feedback should be calm and explicit: e.g., `canceled` or `canceling`, not a generic failure unless a failure truly occurred.

## Open Questions

- Should cancellation attempt to interrupt currently running tools, or should v1 stop only provider continuation and prevent further tool calls after the current safe boundary completes?
- Should a canceled turn be recorded in JSONL session history as a durable transcript event, and if so, what is the minimal schema-compatible representation?
- What exact truncation strategy should the transcript border use for very long or multi-line prompts?

## Implementation Decisions

- Alt-C cancellation is scoped to Mission Control and only requests cancellation while an active prompt/turn is cancelable; non-running Alt-C input remains non-disruptive.
- Running prompt text and the dim green non-bold `(alt-c to cancel)` hint are display-only transcript border state and are cleared when no prompt is cancelable. The running prompt text may remain in the transcript title/top context; the hint appears beside the bottom-left transcript status label, not beside the running prompt title text.
- Provider stream callbacks propagate cancellation promptly at event/chunk boundaries without widening tool cwd/root safety, provider authentication, session storage, or non-TUI execution behavior.
- README/help documentation covers the Mission Control shortcut and its limits.

## Completion Notes

Implemented Mission Control Alt-C cancellation for the active running prompt, including transcript-border running prompt text, conditional bottom-left status-label dim green non-bold `(alt-c to cancel)` hint, canceled/canceling feedback, prompt usability after cancellation, and prompt provider-stream cancellation propagation at event/chunk boundaries. TUI border/hint/focus state remains display-only and is not persisted to JSONL sessions; `/new`, `/quit`, prompt editing, transcript scrolling, and normal successful prompt execution remain in scope for regression coverage.

Verification reported by implementation and review included `cargo test cancellation -- --nocapture` passing 3 tests, `cargo fmt --check` passing, `cargo check` passing, targeted TUI tests for `alt_c`, `running_prompt`, and `transcript_title` passing, and full `cargo test` passing with 696 unit tests plus 2 integration tests. Implementation review verdict was PASS. Manual real-TTY Mission Control smoke was not exercised in this non-interactive agent environment, so actual terminal styling/responsiveness should still be smoke-tested by a maintainer in `magi-code --tui`.

## Revision History

- 2026-05-21: Aligned final documented UX so `(alt-c to cancel)` appears beside the bottom-left transcript status label, not beside the top-context running prompt text.
- 2026-05-21: Status changed to Completed after implementation, automated verification, and execution review PASS; manual real-TTY Mission Control smoke caveat preserved.
- 2026-05-21: Draft created.
