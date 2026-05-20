# PRD-0028: Persist Selected Primary Agent

- **Status:** Completed
- **Date:** 2026-05-20
- **Author:** Magi Metal
- **Related:** PRD-0027; ADR-0019
- **Supersedes:** None

## Problem Statement

Primary agent selection is currently session-local. A Mission Control TUI user can switch from `None` to a discovered primary agent such as `Orchestrator`, but after exiting and relaunching Magi-code the selection resets to `None`. This makes the primary agent feature feel temporary and forces users to repeat the same selection each run.

Persisting the selected primary agent in user settings makes the preferred main-assistant identity survive normal application restarts while preserving the existing `None` fallback when no valid selection is configured.

## User Stories

- As a Mission Control TUI user, I want my selected primary agent to be remembered after restart so that I do not need to reselect it every session.
- As a user with multiple primary agents, I want changes made through the existing selection UI to update my settings so that the next launch restores my latest preference.
- As a user whose selected profile was removed or became invalid, I want Magi-code to fall back safely to `None` with an actionable diagnostic instead of crashing.

## Scope

### In Scope

- Add a non-secret user setting for the selected primary agent identifier in the existing `settings.json` configuration surface.
- Restore the selected primary agent during application startup after primary agent profiles are discovered and validated.
- Persist selection changes made through the existing Mission Control TUI primary-agent cycling behavior, including selecting `None`.
- Preserve existing `None` behavior when the setting is absent, empty, unknown, or references an invalid/unavailable profile.
- Emit sanitized diagnostics for settings values that cannot be resolved to a valid primary agent.

### Out of Scope

- Persisting selected primary agent state in JSONL session history.
- Per-session, per-project, or repository-local primary agent preferences.
- New primary agent creation/edit/delete UI.
- Changing primary agent profile discovery, prompt append semantics, or subagent isolation from PRD-0027.
- Storing profile bodies, secrets, credentials, or provider-specific state in settings.

## Acceptance Criteria

- [x] Given `settings.json` has no selected primary agent setting, Magi-code starts with `Agent: None` and preserves existing behavior.
- [x] Given `settings.json` references a valid discovered primary agent, Magi-code starts with that primary agent selected and the main assistant prompt includes that profile body.
- [x] Given the user changes the primary agent in Mission Control TUI, the selected profile identifier is written to `settings.json` before process exit is required for durability.
- [x] Given the user cycles back to `None`, `settings.json` records a no-selection state and the next launch starts with `Agent: None`.
- [x] Given `settings.json` references a missing, malformed, disabled, or otherwise unavailable primary agent, Magi-code starts with `Agent: None`, emits a sanitized actionable diagnostic, and does not remove or expose secret material.
- [x] Given a primary agent is restored from settings, subagent prompts remain unaffected unless selected through existing subagent identity mechanisms.
- [x] Tests or documented checks cover absent setting, valid restore, selection persistence, `None` persistence, invalid setting fallback, and subagent prompt isolation.

## Technical Surface

- **Settings:** extend the existing user `settings.json` configuration schema/loading/saving path for a non-secret selected primary agent identifier.
- **Primary agents:** resolve the persisted identifier against discovered valid profiles without changing profile file format or discovery precedence from PRD-0027.
- **Mission Control TUI:** initialize selected primary agent state from settings and persist changes made through existing `Shift-Tab` cycling.
- **Prompt construction:** restored selection must feed the existing main-assistant-only primary-agent prompt append path.
- **Diagnostics:** invalid persisted selections must be sanitized and must not include profile bodies, credentials, or raw secret-bearing configuration.
- **Related ADRs:** ADR-0019 (persist selected primary agent id in `settings.json`).

## UX Notes

- The visible prompt border remains the existing `Agent: None` / `Agent: <name>` display.
- Persistence should feel immediate: after changing the selected primary agent, quitting and relaunching should restore the last visible selection.
- If the configured selection cannot be restored, a concise diagnostic should explain that the stored primary agent was unavailable and that `None` was used.

## Resolved Decisions

- The stable persisted identifier is the primary-agent profile id, serialized as the `selected_primary_agent` settings key.
- Invalid persisted selections fall back to `None` with sanitized diagnostics; unavailable ids are not treated as prompt bodies, credentials, or fatal startup state.

## Completion Notes

Completed on 2026-05-20 after implementation and execution review. The implementation added the `selected_primary_agent` settings key, restores valid saved profile ids after primary-agent discovery, persists Mission Control TUI `Shift-Tab` selection changes including `None`, and falls back to `None` for invalid, empty, or unavailable ids with sanitized diagnostics.

The completed scope intentionally does not persist prompt bodies, secrets, auth material, TUI layout/focus state, or session-local UI state. Subagent isolation remains preserved: persisted primary-agent selection affects only the main assistant prompt path.

## Verification Evidence

Reported passing verification:

- `cargo fmt --check`
- `cargo test primary_agent`
- `cargo test config::`
- `cargo test tui::input::primary_agent_input_tests`
- `cargo test tui::state::primary_agent_state_tests`
- `cargo test subagents::tests::selected_primary_agent_is_excluded_from_subagent_identity_child_prompt`
- `cargo test`

## Revision History

- 2026-05-20: Draft created
- 2026-05-20: Activated for implementation
- 2026-05-20: Completed after implementation/review PASS; recorded implementation summary and verification evidence


