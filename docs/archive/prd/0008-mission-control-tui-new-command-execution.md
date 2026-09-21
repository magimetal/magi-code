# PRD-0008: Mission Control TUI /new Command Execution

- **Status:** Completed
- **Date:** 2026-05-16
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0007](0007-mission-control-tui-slash-command-autocomplete.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control TUI can suggest slash commands, but most submitted slash commands are still treated like normal prompt text. A user who submits `/new` expects a command action, not a provider turn. The TUI needs first-class `/new` execution that starts a fresh session lifecycle and clears stale conversation/activity UI so the next prompt is visibly isolated from the previous work.

## User Stories

- As a Mission Control TUI user, I want submitting `/new` to create and switch to a new session so that I can start fresh without leaving the TUI.
- As a user, I want `/new` to clear the transcript, activity tree, and selected activity detail so that old context is not visually mixed with the new session.
- As a maintainer, I want `/new` handled before provider submission so that command text is never sent as a user or assistant message.

## Scope

### In Scope

- Detect an exact `/new` submission in Mission Control TUI prompt handling.
- Execute the existing new-session lifecycle used by the classic shell: create a session through `SessionManager`, make it active, and surface the new session id/status to the user.
- Clear TUI display state tied to the prior session: transcript, activity nodes/tree, selected activity detail, activity expansion/selection/scroll, transcript scroll, and any active autocomplete state.
- Clear the prompt after successful `/new` execution.
- Prevent `/new` from reaching the provider or being recorded as a normal user/assistant transcript message.
- Add focused automated coverage for command routing and display-state reset behavior.
- Update user-facing TUI guidance to document that `/new` executes in TUI mode.

### Out of Scope

- Executing slash commands other than `/new` in Mission Control TUI, except preserving existing `/quit` behavior.
- Changing classic shell slash-command behavior.
- Resuming existing sessions or loading previous transcript history in TUI mode.
- Persisting TUI display state such as scroll offsets, selected activity detail, autocomplete state, or pane focus.
- Changing provider request construction, model selection, authentication commands, skill invocation, or compaction behavior.

## Acceptance Criteria

- [x] Given the Mission Control TUI prompt contains exactly `/new` after normal command trimming, submitting it creates a new session and makes that session active.
- [x] `/new` submission clears the visible transcript to the empty-state message, clears the activity tree, and causes the detail pane to show the no-activity-selected state.
- [x] `/new` clears related UI offsets/state for the old view, including transcript scroll, activity selection/scroll, detail scroll, and autocomplete state.
- [x] `/new` clears the prompt and displays a terse success status containing the new session id.
- [x] `/new` is not sent to the provider and is not recorded as a normal prompt/assistant transcript entry.
- [x] `/new` is rejected or ignored with a clear status while a provider run is active; it must not race against an in-flight prompt.
- [x] Existing TUI prompt submission, `/quit`, autocomplete suggestion/acceptance, and activity navigation behavior are not regressed.
- [x] README or TUI help text accurately states that `/new` executes in TUI mode while broader slash-command execution remains future work.
- [x] Automated tests cover successful `/new` execution, no-provider-submission routing, display-state clearing, active-run rejection, and preservation of `/quit` behavior.

## Technical Surface

- **TUI app loop (`src/tui/mod.rs`):** Intercept submitted prompt text before provider worker creation; route `/new` to session creation and UI reset instead of `run_provider_once_streaming`.
- **TUI state (`src/tui/state/mod.rs`):** Provide or use a reset operation that clears transcript/activity/detail/autocomplete display state without persisting those display-only fields.
- **TUI input (`src/tui/input/mod.rs`):** Preserve existing submit, autocomplete, `/quit`, and active-run input rules while allowing `/new` command routing.
- **Sessions (`src/sessions/mod.rs`, `src/shell/mod.rs`):** Reuse the existing `SessionManager::create` / `ShellState` session-switching semantics where practical; avoid duplicating divergent session-id behavior.
- **Command registry (`src/commands/mod.rs`):** `/new` already exists as a built-in command and autocomplete candidate; no broad registry redesign is required for this PRD.
- **README/TUI help (`README.md`, `src/tui/input/mod.rs`, or `src/tui/render/mod.rs`):** Update user-facing text so the execution boundary is explicit.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md). A new ADR is not required unless implementation introduces a general command execution architecture or changes session persistence semantics.

## UX Notes

- Treat `/new` as a command only when submitted as the command itself after trimming surrounding whitespace; text like `/new please` should not be silently interpreted as a successful new-session command.
- Keep the success message operational and short, for example `new session: <id>`.
- Clearing the transcript/activity UI is intentional: old work belongs to the previous session and should not remain visually selected after session switch.
- If a run is active, prefer a clear status such as `cannot start a new session while a prompt is running` over queuing or cancelling implicitly.
- Broader slash-command execution should remain explicitly documented as not yet supported to avoid accidental scope creep. Tiny scope. Fewer ways to damage the hull.

## Open Questions

- Should `/new` with trailing whitespace be accepted after trimming? Default recommendation: yes.
- Should `/new` create a diagnostic/session event in the old or new session, or remain only a status message? Default recommendation: status only for v1 unless existing shell semantics already record a diagnostic.

## Revision History

- 2026-05-16: Completed after implementation and verification: `/new` now creates and activates a new TUI session, clears transcript/activity/detail/autocomplete UI state, bypasses provider submission, rejects active-run execution, preserves `/quit`, and documents the execution boundary. Verified with `cargo fmt --check`, `cargo test tui::state`, `cargo test tui`, and full `cargo test` per execution review PASS.
- 2026-05-16: Status changed to Active before implementation
- 2026-05-16: Draft created
