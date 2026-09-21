# PRD-0013: Slash-Command Parity Clean Slate

- **Status:** Completed
- **Date:** 2026-05-18
- **Author:** Magi Metal
- **Related:** [PRD-0001](0001-magi-code-cli-coding-agent-mvp.md), [PRD-0007](0007-mission-control-tui-slash-command-autocomplete.md), [PRD-0008](0008-mission-control-tui-new-command-execution.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

The classic interactive shell exposes slash commands that Mission Control TUI does not execute. The TUI currently supports only `/new` and `/quit`, while the non-TUI command registry and shell still expose model, login, logout, session, resume, and skill-backed commands. That mismatch creates user-facing ambiguity: the same slash-command vocabulary is not portable across the two interactive surfaces.

Users want command parity now, even if that means fewer commands. The product direction is a clean slate: keep only the slash commands that exist in both TUI and non-TUI today, remove the rest from user-facing docs and code paths, and rebuild future commands only when they can ship on both sides together.

## User Stories

- As a user moving between the classic shell and Mission Control TUI, I want the same slash-command set in both modes so that command behavior is predictable.
- As a TUI user, I want autocomplete and help to list only executable commands so that suggestions do not advertise unsupported behavior.
- As a maintainer, I want removed command handlers, tests, and documentation cleaned up so that future commands are intentionally rebuilt for both interactive surfaces.

## Scope

### In Scope

- Keep `/new` and `/quit` as the only supported user-facing slash commands in both classic shell and Mission Control TUI.
- Remove user-facing support for `/model`, `/login`, `/logout`, `/session`, `/resume`, and `/skill:<name>` from the classic shell command registry, parser dispatch, handlers, help, README command docs, and tests.
- Remove TUI/user-facing references that describe the removed commands as future TUI work or autocomplete candidates.
- Ensure slash-command autocomplete in Mission Control TUI lists only `/new` and `/quit`.
- Preserve `/new` semantics in both modes: create and switch to a new session; in TUI, also clear session-scoped display state per PRD-0008.
- Preserve `/quit` semantics in both modes: exit cleanly and restore terminal state where applicable.
- Preserve non-command configuration surfaces for model/auth/session behavior where they already exist outside slash commands, including CLI flags, environment variables, `~/.mc/settings.json`, provider auth import/configuration, and direct session mechanisms.
- Remove or rewrite tests whose only purpose is to prove removed slash-command behavior.
- Update completed historical PRDs only if necessary to add a short supersession/compatibility note; do not rewrite history to pretend the removed commands never existed.

### Out of Scope

- Rebuilding `/model`, `/login`, `/logout`, `/session`, `/resume`, `/skill:<name>`, `/compact`, or any new command in this PRD.
- Adding a general cross-surface command execution architecture.
- Removing skill discovery, skill loading for non-slash-command contexts, instruction discovery, provider configuration, auth storage, settings support, or session persistence merely because some slash commands are removed.
- Changing `--print`, non-interactive prompt execution, provider behavior, tool execution, JSONL session schema, or TUI layout.
- Introducing aliases, command migration prompts, hidden compatibility shims, or deprecated-but-working command paths for the removed commands.

## Acceptance Criteria

- [x] The command registry exposes exactly two built-in commands: `/new` and `/quit`.
- [x] The classic interactive shell executes `/new` and `/quit` and no longer dispatches `/model`, `/login`, `/logout`, `/session`, `/resume`, or `/skill:<name>` as supported commands.
- [x] Removed slash commands entered in the classic shell return the same unknown-command path as any other unsupported slash command and are not silently sent as provider prompts.
- [x] Mission Control TUI autocomplete and help list only `/new` and `/quit` as slash commands.
- [x] Mission Control TUI continues to execute `/new` and `/quit` with the existing accepted behavior from PRD-0008 and prior `/quit` support.
- [x] README and in-app help no longer document removed commands as available, suggested, or future-work exceptions; they describe only `/new` and `/quit` for interactive slash commands.
- [x] Slash-command tests are updated so the expected supported set is `/new` and `/quit`, and removed commands are covered as unsupported or absent where practical.
- [x] Dead code dedicated only to removed slash commands is deleted, including unused enum variants, match arms, handlers, shell actions, skill command registration/dispatch paths, and command-specific test fixtures.
- [x] Non-command model/auth/session/skill functionality that remains in scope elsewhere continues to be reachable through its non-slash-command surfaces and is not deleted as collateral damage.
- [x] Verification includes focused automated tests for registry contents, classic shell parsing/dispatch, TUI autocomplete/help candidates, `/new`, `/quit`, and representative removed-command rejection.

## Technical Surface

- **Command registry (`src/commands/mod.rs`):** Shrink built-ins to `New` and `Quit`; stop registering skill-backed slash commands; update registry/list/get tests to prove the reduced surface.
- **Classic shell (`src/shell/mod.rs`):** Remove built-in dispatch and handlers for model/auth/session/resume and skill slash commands; keep `/new`, `/quit`, normal prompt routing, empty input handling, and unknown-command diagnostics.
- **TUI command integration (`src/tui/mod.rs`, `src/tui/input/mod.rs`, `src/tui/input/keybindings.rs`, `src/tui/render/mod.rs`, `src/tui/render/prompt.rs`, `src/tui/state/mod.rs`):** Keep `/new` and `/quit`; ensure autocomplete/help/render tests expect no removed command labels.
- **CLI/config/session/skills (`src/cli/*`, `src/config/*`, `src/sessions/*`, `src/skills/*`, `src/agent/prompt.rs`):** Preserve non-slash-command functionality. Only remove code when it exists solely to support removed slash-command dispatch.
- **Docs (`README.md`, historical PRD notes if needed):** Update user-facing command documentation to the two-command parity set and remove stale TUI limitation copy.
- **Tests (`src/commands/mod.rs`, `src/shell/mod.rs`, `src/tui/*`, `tests/foundation.rs` if impacted):** Replace old MVP command-set assertions with parity assertions and add rejection coverage for at least one removed command such as `/model` and one removed skill command such as `/skill:review`.
- **Related ADRs:** [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md). A new ADR is not expected unless implementation introduces a durable shared command architecture rather than reducing the existing surface.

## UX Notes

- The slash-command promise is now deliberately small: `/new` starts fresh; `/quit` exits. Everything else waits until it can be built in both surfaces at the same time.
- Removed commands should fail plainly as unknown slash commands. No ghost compatibility. Ghosts are bad crew.
- Documentation should frame the change as parity and clean slate, not as TUI missing features.
- Avoid exposing internal implementation language such as enum variants in user help.

## Open Questions

- Resolved: README/docs update is sufficient for this repository phase; release notes can be handled separately if a release artifact is introduced.
- Resolved: PRD-0013 remains a forward-looking behavior change without changing PRD-0001 status.

## Implementation Notes

- Command registry reduced to `/new` and `/quit` only.
- Classic shell and Mission Control TUI support only `/new` and `/quit`; removed commands now use unknown-command diagnostics and are not routed to provider workers.
- Slash-only dead code was removed, including `ShellAction::Skill`, pending shell skill context plumbing, `ProviderRunOptions.skill_context`, `AgentSession::with_extra_context`, slash-command auth/model writers, and removed command dispatch paths.
- TUI `/new` and `/quit` preserve token-parity behavior with the shell, including `/quit` extra-exit handling.
- README was updated to document only the two-command interactive slash surface.
- Verification reported after implementation: `cargo fmt --check`, `cargo test tui`, `cargo test commands`, `cargo test shell`, and `cargo test` all passed. Final execution review verdict: PASS.

## Revision History

- 2026-05-18: Status changed from Active to Completed after implementation review PASS; slash-command parity clean slate shipped with only `/new` and `/quit` supported in both interactive surfaces. Verification passed: `cargo fmt --check`, `cargo test tui`, `cargo test commands`, `cargo test shell`, and `cargo test`.
- 2026-05-18: Activated after plan review passed; implementation planned against `docs/plans/slash-command-parity-clean-slate.md`.
- 2026-05-18: Draft created for slash-command parity and clean-slate removal scope.
