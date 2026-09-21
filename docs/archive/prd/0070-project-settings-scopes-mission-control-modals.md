# PRD-0070: Project Settings Scopes in Mission Control Modals

- **Status:** Active
- **Date:** 2026-06-30
- **Author:** magimetal
- **Related:** PRD-0010, PRD-0024; docs/features/configuration.md; docs/features/commands-and-interfaces.md
- **Supersedes:** —

## Problem Statement

Mission Control settings modals currently make scope ownership unclear. Users can configure global `~/.magi-code/settings.json` and project-local `<cwd>/.magi-code/settings.json`, but `/tools`, `/skills`, and `/subagents` do not give a consistent in-UI way to choose where a toggle is written.

Users need these modals to show and edit either global settings or the exact active cwd project settings, with an obvious active scope indicator. This prevents accidental global preference changes when a user only wants repository-specific tool, skill, or subagent behavior.

## User Stories

- As a Mission Control user, I want `/tools`, `/skills`, and `/subagents` to show whether I am editing global or project settings so I do not write preferences to the wrong file.
- As a project maintainer, I want to disable or enable tools, skills, and subagent profiles for only the current cwd project so shared repository behavior can differ from my global defaults.
- As a repeat user, I want the same modal controls across tools, skills, and subagents so scope switching is predictable.
- As a security-conscious user, I want these writes limited to non-secret settings files and never to auth or prompt/profile bodies.

## Scope

### In Scope

- Add a scope selector to the existing Mission Control `/tools`, `/skills`, and `/subagents` modals.
- `Tab` toggles the active settings scope between:
  - `Global`: config directory `settings.json` under the resolved config root (`~/.magi-code` or `MC_HOME`).
  - `Project`: exact runtime cwd `<cwd>/.magi-code/settings.json` only.
- Each modal clearly labels the active scope in its title, header, or footer before any toggle can be ambiguous.
- `Enter` and other existing modal mutation controls write only to the active scope.
- Project-scope writes create `<cwd>/.magi-code/settings.json` when missing and preserve unrelated settings when present.
- Reads use existing effective settings precedence: project settings override global settings for the exact cwd; no parent-directory traversal.
- `/skills` continues to manage disabled skill names, now in either active settings scope.
- `/subagents` gains persistent disabled-profile management through settings for both scopes; disabled profiles are omitted from computed subagent prompt and identity invocation for that effective scope.
- `/tools` manages existing non-secret tool enablement/config toggles through settings for both scopes, without changing tool safety defaults outside explicit persisted settings.
- README and feature docs must later document controls, scope behavior, precedence, file paths, and examples.
- Focused tests must later cover scope toggle state, write target selection, project-file creation, unrelated-setting preservation, effective merge behavior, and modal rendering labels.

### Out of Scope

- Managing settings for parent directories or workspaces other than the exact process cwd.
- Editing `auth.json`, provider credentials, OAuth tokens, API keys, bearer headers, or secret environment values.
- Editing skill files, subagent profile markdown bodies, prompt templates, AGENTS files, or MCP token files.
- Adding a classic-shell UI for these scope controls; modals remain Mission Control-only.
- Changing settings precedence beyond existing CLI/env/project/global/default ordering.
- Hot-reloading active provider/tool runtimes already in flight beyond current modal behavior; changes apply according to existing run/session refresh boundaries.
- Introducing async runtime behavior or a new settings storage backend.

## Acceptance Criteria

- [ ] `/tools`, `/skills`, and `/subagents` modals show an active scope label that distinguishes global config from exact cwd project config.
- [ ] Pressing `Tab` inside each modal toggles active scope without closing the modal, submitting prompt text, or changing row selection unexpectedly.
- [ ] A mutation made while `Global` is active writes only the resolved config-directory `settings.json` and preserves unrelated global settings.
- [ ] A mutation made while `Project` is active writes only `<cwd>/.magi-code/settings.json`, creates the directory/file when needed, and preserves unrelated project settings.
- [ ] Project-scope settings override global settings only for the exact cwd; no ancestor `.magi-code/settings.json` files are discovered or written.
- [ ] `/skills` disabled-skill toggles work in both scopes and effective assistant-visible skill filtering reflects the merged result.
- [ ] `/subagents` disabled-profile toggles persist in both scopes and effective subagent identity availability reflects the merged result.
- [ ] `/tools` toggles/config rows persist in both scopes and effective provider-visible/runtime tool availability reflects the merged result.
- [ ] Settings writes remain non-secret and never serialize auth records, prompt bodies, profile bodies, tool outputs, or session data.
- [ ] README and relevant feature docs describe scope controls, paths, precedence, and examples for all three modals.
- [ ] Automated tests cover modal scope switching, render labels, global write, project write, missing project file creation, deep-merge/unrelated-field preservation, and effective filtering for skills/subagents/tools.

## Technical Surface

- **Mission Control modal state/input/rendering (`src/tui/**`):** Add shared active-scope state and `Tab` handling for `/tools`, `/skills`, and `/subagents`; render unambiguous scope labels and preserve existing navigation/toggle behavior.
- **Command surfaces (`src/commands/mod.rs`, shell/TUI dispatch):** Keep commands Mission Control-only where already TUI-only; do not route scope controls to provider prompt text.
- **Settings and persistence (`src/config/**`, `src/persistence.rs`):** Reuse existing global/project settings loading, exact-cwd project path resolution, deep merge, schema, and atomic writes; add any missing scoped write helper needed by modals.
- **Tools/skills/subagents filtering (`src/tools/**`, `src/skills/**`, `src/subagents/**`, prompt assembly):** Apply effective merged settings consistently when computing enabled tools, visible skills, and available subagent identities.
- **Docs/tests (`README.md`, `docs/features/configuration.md`, `docs/features/commands-and-interfaces.md`, focused Rust tests):** Document and verify scope UX, paths, precedence, persistence, and non-secret boundaries.
- **Related ADRs:** None required if implementation stays within existing settings precedence and persistence architecture. Create an ADR only if implementation changes settings resolution, persistence format, or runtime architecture.

## UX Notes

Suggested modal header pattern:

```text
Skills — Scope: Project (<cwd>/.magi-code/settings.json)
Tab scope • Up/Down move • Enter toggle • Esc close
```

Global scope should name the resolved config directory when possible, especially when `MC_HOME` is set. Project scope should name the exact cwd path or a safely shortened path that still communicates it is cwd-local.

Scope switching must be visually obvious before and after toggles. Disabled means unavailable in the effective assistant/runtime surface for that scope, not deleted from disk.

## Open Questions

Resolved for Active scope:

- Project scope rows inherit global/effective disabled state until local list exists; first project mutation writes replacement disabled list.
- `/subagents` uses new top-level `subagents.disabled` setting.
- `/tools` rows remain toggleable only for rows exposed by current modal.

## Revision History

- 2026-06-30: Marked Active; resolved scope inheritance, subagent persistence, and tools row questions
- 2026-06-30: Draft created
