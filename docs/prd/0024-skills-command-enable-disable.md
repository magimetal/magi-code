# PRD-0024: /skills Command Enable/Disable

- **Status:** Completed
- **Date:** 2026-05-20
- **Author:** Magi Metal
- **Related:** PRD-0023 (Built-in Skill Tool)
- **Supersedes:** N/A

## Problem Statement

Magi-code discovers assistant skills from supported skill roots and exposes the enabled skill set to the assistant through prompt/tool context. Today users can add, remove, or edit skill files, but they do not have an in-app way to temporarily disable discovered skills without changing files on disk.

Users need a `/skills` command that opens a Mission Control TUI modal listing discovered assistant skills, starts every discovered skill enabled by default, lets users toggle individual skills with keyboard controls, persists disabled choices in the config directory `settings.json`, and excludes disabled skills from assistant-visible/available skill context.

## User Stories

- As a Mission Control TUI user, I want `/skills` to show all discovered assistant skills so that I can inspect what Magi-code would make available to the assistant.
- As a user, I want every discovered skill to be enabled by default so that existing skill behavior continues unless I explicitly opt out.
- As a keyboard user, I want arrow-key navigation and Enter toggling so that skill management works without mouse interaction.
- As a repeat user, I want disabled skills saved in the config directory `settings.json` so that my preferences survive restarts.
- As a privacy/scope-conscious user, I want disabled skills omitted from assistant-visible and assistant-available skills so that the assistant cannot see or load disabled skill instructions.

## Scope

### In Scope

- Add a `/skills` slash command to the shared command registry and Mission Control TUI command surface.
- Opening `/skills` in Mission Control TUI shows a modal containing discovered assistant skills from the current skill discovery result.
- The modal indicates each skill's enabled/disabled state and the currently focused row.
- All discovered skills are enabled by default when no disabled-skill setting exists.
- `Up`/`Down` navigate the modal list; navigation should remain bounded or wrap consistently with existing TUI modal conventions.
- `Enter` toggles the focused skill between enabled and disabled without closing the modal.
- The modal provides an explicit close/cancel key consistent with existing modals, such as `Esc`.
- Disabled skill identifiers are persisted as a non-secret preference in the config directory `settings.json` under a stable, documented field.
- The persisted setting records disabled skills, not enabled skills, so newly discovered skills start enabled by default.
- Disabled skills are filtered out before assistant-visible skill prompt rendering, provider tool/runtime skill availability, and subagent inherited skill availability.
- Unknown or no-longer-discovered disabled skill names in `settings.json` do not break startup; they may remain in the setting for future rediscovery or be safely ignored during filtering.
- User-facing README documentation describes `/skills`, default-enabled behavior, controls, persistence, and assistant-visibility effects.
- Focused automated coverage verifies command registration, settings parsing/persistence behavior, skill filtering, and TUI state/key handling where existing test topology supports it.

### Out of Scope

- Creating, editing, installing, deleting, renaming, reordering, or searching skills.
- Changing skill discovery roots, precedence, naming rules, or collision behavior.
- Adding a non-TUI classic-shell interactive skill-management UI, unless implementation chooses to return a clear unsupported diagnostic for `/skills` outside TUI.
- Persisting per-project skill enablement; this PRD targets the config directory `settings.json` only.
- Provider-specific, model-specific, session-specific, or subagent-specific skill enablement profiles.
- Storing full skill contents, paths, credentials, auth material, or secrets in `settings.json`.
- Changing the built-in `skill` tool safety boundary beyond filtering out disabled discovered skills.

## Acceptance Criteria

- [x] `/skills` is present in slash-command autocomplete/discovery for Mission Control TUI users.
- [x] Submitting `/skills` from the Mission Control TUI prompt opens a modal instead of sending `/skills` to the provider as user prompt text.
- [x] The modal lists every currently discovered skill by stable skill name, including skills from supported roots after existing precedence/collision rules are applied.
- [x] With no disabled-skill setting in `settings.json`, every listed discovered skill is shown as enabled.
- [x] The modal visually distinguishes enabled and disabled rows and the currently focused row.
- [x] Pressing `Up` and `Down` while the modal is open moves focus through the skill list without editing the prompt or transcript scroll state.
- [x] Pressing `Enter` while the modal is open toggles only the focused skill's enabled/disabled state and leaves the modal open.
- [x] Pressing the modal close/cancel key closes the modal and returns focus to the prompt without submitting text to the provider.
- [x] Disabling a skill writes the disabled skill name to the config directory `settings.json` using the same config root selected by `MC_HOME`/default path resolution.
- [x] Re-enabling a previously disabled skill removes it from the disabled-skill setting or otherwise makes the persisted setting represent that the skill is enabled.
- [x] Settings writes are non-secret, preserve unrelated settings, and do not write API keys, OAuth tokens, account ids, skill bodies, or absolute skill file contents.
- [x] After restart or fresh config load, skills listed as disabled in `settings.json` are shown disabled in the `/skills` modal.
- [x] Disabled skills are omitted from the assistant-visible skill list in the computed system prompt.
- [x] Disabled skills are not available to the built-in `skill` tool and cannot be loaded by name while disabled.
- [x] Disabled skills are not inherited as available skills by subagents spawned from the current session.
- [x] Unknown disabled skill names in `settings.json` do not cause config load, prompt construction, TUI startup, or skill discovery to fail.
- [x] Automated tests cover default-enabled behavior, persistence round-trip, filtering from prompt/tool availability, unknown persisted names, and key-driven modal toggling.
- [x] README or equivalent user-facing documentation explains `/skills`, controls, persistence field behavior, and the fact that disabled skills are hidden from the assistant.

## Technical Surface

- **Command registry (`src/commands/mod.rs`):** Add `/skills` to the shared command list so autocomplete and command dispatch recognize it without bypassing registry parity rules.
- **Mission Control TUI state/input/rendering (`src/tui/state/mod.rs`, `src/tui/input/mod.rs`, `src/tui/render/*`, related modal modules):** Add modal state for skill rows, focused index, toggle behavior, close behavior, and visual enabled/disabled markers.
- **TUI command dispatch (`src/tui/mod.rs` and related command handling):** Route `/skills` to modal open behavior and prevent provider submission.
- **Config/settings (`src/config/`, `src/cli/`, `persistence` helpers):** Add a non-secret `settings.json` field for disabled skill names, preserve unrelated settings, and write atomically using existing durable-write conventions.
- **Skill discovery/filtering (`src/skills/mod.rs`, prompt construction in `src/agent/mod.rs`/prompt modules):** Apply disabled-skill filtering after existing discovery/precedence resolution and before assistant-visible prompt/tool availability is constructed.
- **Tool runtime/subagents (`src/tools/*`, `src/subagents/mod.rs`, runtime wiring):** Ensure the built-in `skill` tool and child agent contexts receive only enabled skills.
- **Documentation (`README.md`, `docs/prd/README.md`):** Document user behavior and index this PRD.
- **Related ADRs:** None identified for the Draft PRD. Create an ADR only if implementation introduces a broader configuration architecture or skill registry ownership change beyond persisted disabled-name filtering.

## UX Notes

The `/skills` modal should be boring and reversible: open, move, toggle, close. It should not require confirmation because each toggle is non-destructive and can be reversed with Enter.

Suggested modal behavior:

- Title: `Skills`
- Row format: `[x] skill-name` for enabled, `[ ] skill-name` for disabled.
- Footer/help: `Up/Down move • Enter toggle • Esc close`.
- Empty state: If no skills are discovered, show a clear message such as `No skills discovered` and keep `Esc` available to close.

Disabled means unavailable to the assistant, not deleted. The UI should avoid implying that skill files were modified.

## Completion Notes

Completed implementation added the `/skills` command and Mission Control TUI modal for discovered assistant skills. Skills are enabled by default; users navigate with arrow keys and press `Enter` to toggle a skill with immediate persistence to the top-level `disabled_skills` field in config-directory `settings.json`. Disabled skills are filtered from assistant prompt/tool visibility and subagent inherited skill availability. The classic shell returns a clear diagnostic for `/skills`, and README documentation was updated.

Verification reported by implementation review: `cargo fmt --check`, `cargo test --no-fail-fast`, and `git diff --check` passed. Focused coverage includes settings persistence, filtering, TUI modal behavior/rendering including small viewport handling, and restart/fresh-load behavior.

## Open Questions

- None; implementation review passed and PRD acceptance criteria are complete.

## Revision History

- 2026-05-20: Marked completed after implementation and execution review PASS; added completion notes and checked acceptance criteria.
- 2026-05-20: Draft created for `/skills` command enable/disable scope and acceptance criteria before implementation.
