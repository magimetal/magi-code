# PRD-0025: /sessions Session Switching Modal

- **Status:** Completed
- **Date:** 2026-05-20
- **Author:** Magi Metal
- **Related:** PRD-0008 (/new Command Execution), PRD-0013 (Slash-Command Parity Clean Slate)
- **Supersedes:** N/A

## Problem Statement

Mission Control TUI users can create a fresh session with `/new`, but they do not have an in-app way to inspect existing sessions and switch back to one without leaving the TUI or restarting with an explicit session argument.

Users need a `/sessions` command that opens a modal consistent with existing Mission Control modals, lists available sessions by most recent use, supports keyboard and mouse navigation for overflowing lists, and switches the active TUI session when a session is selected.

## User Stories

- As a Mission Control TUI user, I want to type `/sessions` and press Enter so that I can choose from my existing sessions without leaving the app.
- As a returning user, I want sessions ordered by most recently used so that the session I likely need is near the top.
- As a keyboard user, I want Up/Down navigation and Enter selection so that I can switch sessions without a mouse.
- As a mouse user, I want the mouse wheel to scroll the session list and update the focused selection so that long session lists remain usable.
- As a user, I want selecting a session to close the modal and make that session the active conversation so that subsequent prompts continue in the chosen session.

## Scope

### In Scope

- Add a `/sessions` slash command to the shared command registry and Mission Control TUI command surface.
- Submitting `/sessions` from the Mission Control TUI prompt opens a modal instead of sending `/sessions` to the provider as prompt text.
- The modal follows existing Mission Control modal styling, focus behavior, and close/cancel conventions.
- The modal lists existing persisted sessions from the configured session store.
- Sessions are displayed in descending most-recently-used order, with the most recently active session first.
- The currently active session is visually distinguishable from other sessions.
- `Up` and `Down` move the focused row within the modal without editing the prompt or transcript scroll state.
- `Enter` selects the focused session, closes the modal, and switches the active TUI session to that session.
- If the session list exceeds the visible modal list area, the list scrolls while keeping the focused row visible.
- Mouse wheel input over the modal scrolls the visible list and updates the focused session row consistently with the scroll direction.
- The modal provides a clear empty state if no persisted sessions are available.
- The modal provides an explicit close/cancel key consistent with existing modals, such as `Esc`, that leaves the active session unchanged.
- Focused automated coverage verifies command registration, modal state/navigation behavior, ordering, overflow scrolling, mouse-wheel behavior, and session-switch dispatch where existing test topology supports it.
- User-facing README documentation describes `/sessions`, ordering, controls, and TUI-only behavior if the classic shell does not support interactive selection.

### Out of Scope

- Additional triggers beyond typing `/sessions`; the user explicitly postponed other trigger mechanisms.
- Creating, deleting, renaming, archiving, pinning, searching, filtering, tagging, importing, exporting, or merging sessions.
- Editing session metadata or transcript content from the modal.
- Changing session JSONL format, session identifier validation rules, or durable event redaction semantics.
- Persisting TUI display state such as modal focus, scroll offsets, transcript scroll position, activity expansion, or prompt cursor state.
- Adding a non-TUI classic-shell interactive picker; a clear unsupported diagnostic is acceptable if `/sessions` is entered outside Mission Control TUI.
- Showing raw event payloads, credentials, provider auth state, API keys, OAuth tokens, account ids, or secret-bearing transcript content in the session list.

## Acceptance Criteria

- [x] `/sessions` is present in slash-command autocomplete/discovery for Mission Control TUI users.
- [x] Submitting `/sessions` from the Mission Control TUI prompt opens the session switching modal and does not submit `/sessions` to the provider.
- [x] The modal uses the same visual overlay style, focus treatment, and close/cancel convention as existing Mission Control modals.
- [x] The modal lists persisted sessions from the configured session directory and excludes invalid session filenames according to existing session-id validation behavior.
- [x] Sessions appear in most-recently-used order with the most recent session at the top.
- [x] The currently active session is indicated in the list without preventing the user from closing the modal unchanged.
- [x] Pressing `Up` and `Down` changes only the focused session row while the modal is open.
- [x] Pressing `Enter` with a session focused closes the modal and changes the active session used for subsequent prompts to the selected session.
- [x] Selecting the already-active session closes the modal without creating a new session or mutating session history.
- [x] Pressing `Esc` or the modal's standard cancel key closes the modal and leaves the active session unchanged.
- [x] When more sessions exist than fit in the modal list area, keyboard navigation scrolls the list to keep the focused row visible.
- [x] Mouse wheel input over the modal scrolls through overflowing sessions and updates the focused row in the wheel direction.
- [x] Mouse wheel input at the top or bottom of the list remains bounded and does not panic or wrap unexpectedly unless existing modal conventions require wrapping.
- [x] Empty-state rendering clearly communicates that no persisted sessions are available and keeps cancel/close available.
- [x] Switching sessions clears or refreshes TUI transcript/activity display as needed so the visible conversation corresponds to the selected active session, not the previously active session.
- [x] Switching sessions preserves unrelated runtime configuration such as selected provider/model, working directory, auth state, and tool safety boundaries unless existing session-resume semantics explicitly say otherwise.
- [x] Session list rows do not expose secret-bearing payload content; any preview/label text is sanitized or limited to non-secret identifiers/timestamps.
- [x] Automated tests cover `/sessions` command registration, modal open/cancel/select flows, descending recent-use ordering, keyboard overflow scrolling, mouse wheel selection/scrolling, empty state, and no provider submission.
- [x] README or equivalent user-facing documentation explains `/sessions`, controls, ordering, session switch behavior, and any non-TUI diagnostic.

## Technical Surface

- **Command registry (`src/commands/mod.rs`):** Add `/sessions` to the shared command list so autocomplete and command dispatch recognize it without bypassing registry parity rules.
- **Mission Control TUI command dispatch (`src/tui/mod.rs`):** Route `/sessions` to modal open behavior, prevent provider submission, load session candidates, and apply the selected session to the active TUI runtime state.
- **Mission Control TUI state/input/rendering (`src/tui/state/mod.rs`, `src/tui/input/mod.rs`, `src/tui/render/mod.rs`, related modal/keybinding modules):** Add session modal state, selected index, scroll offset, keyboard navigation, mouse wheel behavior, close/select actions, and visual row markers.
- **Session management (`src/sessions/mod.rs` and caller wiring):** Reuse existing session listing/opening/validation behavior; ensure ordering is adapted to display most recent first if existing list APIs return oldest first.
- **Session resume/display hydration path (`src/tui/mod.rs`, `src/agent/mod.rs`, related context/session loading code):** Ensure selecting a session updates the active session identity and visible TUI state consistently with existing resume/new-session semantics.
- **Documentation (`README.md`, `docs/prd/README.md`):** Document user behavior and index this PRD.
- **Related ADRs:** None identified for the Draft PRD. Create an ADR only if implementation requires a broader session lifecycle, TUI ownership, or persistence architecture change beyond a command/modal and existing session-open semantics.

## UX Notes

Suggested modal behavior:

- Title: `Sessions`
- Row content: a stable non-secret session label, such as shortened session id plus last-activity timestamp; include a marker for the active session, such as `current`.
- Ordering: most recently used first.
- Footer/help: `Up/Down move • Mouse wheel scroll • Enter switch • Esc close`.
- Empty state: `No saved sessions found` with `Esc` available.

Selection should be immediate after `Enter`: close the modal, switch the active session, and make the visible transcript/activity reflect the selected session. If the implementation cannot hydrate historical display immediately, it must provide a truthful status message and ensure subsequent prompts persist to the selected session.

## Completion Notes

Completed implementation added the `/sessions` command and Mission Control TUI modal for persisted session selection. The modal lists sessions newest-first, marks the active session, supports `Up`/`Down`/`Enter`/`Esc`, handles mouse wheel scroll and selection with modal-first input handling, and revalidates stale selections before switching. Successful switches clear visible activity/transcript state and update the active session used by the next provider run. The classic shell reports a TUI-only diagnostic, and README documentation was updated.

Verification reported by implementation review: `cargo fmt --check`, `cargo check`, and `cargo test` passed, with 550 unit tests and 1 integration test reported. Focused tests for `/sessions` command registration, modal behavior, ordering, overflow scrolling, mouse wheel handling, empty state, no provider submission, and session switching passed non-zero.

No ADR was created because implementation stayed within existing APIs and did not require schema or persistence architecture changes.

## Open Questions

- None; implementation review passed and PRD acceptance criteria are complete.

## Revision History

- 2026-05-20: Marked completed after implementation and execution review PASS; added completion notes and checked acceptance criteria.
- 2026-05-20: Status changed to Active for implementation start.
- 2026-05-20: Draft created for `/sessions` Mission Control TUI session switching modal before implementation planning.
