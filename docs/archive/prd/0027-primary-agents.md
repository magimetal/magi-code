# PRD-0027: Primary Agents

- **Status:** Completed
- **Date:** 2026-05-20
- **Completed:** 2026-05-20
- **Author:** Magi Metal
- **Related:** ADR-0017, PRD-0018, PRD-0019, PRD-0026
- **Supersedes:** None

## Problem Statement

Magi-code already supports reusable prompt layers through runtime prompt templates and discoverable subagent identity profiles, but users do not have an equivalent way to select a reusable identity for the primary assistant session. Users who want the main assistant to operate as a named specialist must manually paste persona instructions into prompts or modify broader prompt templates, which is repetitive and makes it hard to switch identities during a Mission Control TUI session.

This PRD defines a bounded v1 for primary agents: user-authored markdown profiles with frontmatter are discovered similarly to subagent profiles, a user can cycle the active profile in the TUI, and the selected profile body is appended only to the main assistant system prompt. Subagent system prompts must remain unaffected unless subagent-specific identity selection is explicitly used through the existing subagent profile flow.

## User Stories

- As a Magi-code user, I want to define named primary assistant profiles in markdown so that I can reuse main-assistant personas without editing global prompt templates.
- As a Mission Control TUI user, I want to see whether a primary agent is selected so that I know what identity will influence my next main assistant turn.
- As a Mission Control TUI user, I want a quick keyboard shortcut to cycle between no primary agent and discovered primary agents so that identity switching is lightweight.
- As a Magi-code user who uses subagents, I want primary agent selection to affect only the main assistant so that child subagent behavior remains isolated and predictable.

## Scope

### In Scope

- Discover user-authored primary agent markdown profile files from the Magi-code config directory using a profile format intentionally similar to discoverable subagent identity profiles.
- Require each primary agent profile to provide YAML frontmatter containing at least:
  - `name`: required display name for the profile.
  - `description`: concise user-facing summary of when the profile is useful.
- Treat the markdown body after frontmatter as the additional prompt text for the selected primary agent.
- Support a `None` selection meaning no primary agent prompt body is appended.
- Append the selected primary agent prompt body to the main assistant system prompt for main assistant provider requests.
- Ensure selected primary agent prompt text is not appended to subagent system prompts, subagent identity prompts, or parent-provided subagent instructions.
- In the Mission Control TUI prompt pane border, display the current primary agent state next to the prompt label: `Agent: None` when no profile is selected, or `Agent: <name>` when a profile is selected.
- In the Mission Control TUI, make `Shift-Tab` cycle through `None` and all discovered primary agents in a deterministic order.
- Surface sanitized, actionable diagnostics for malformed, unreadable, or invalid primary agent profiles without crashing startup or unrelated TUI use.
- Include verification coverage for profile discovery, profile validation, TUI selection cycling, prompt pane label rendering, main assistant prompt append behavior, and subagent exclusion.

### Out of Scope

- Built-in bundled primary agent profiles; v1 only covers user-authored profiles.
- Creating, editing, deleting, enabling, disabling, or searching primary agent profiles through a modal or slash command.
- Classic shell or print-mode keyboard selection UX; v1 selection behavior is scoped to Mission Control TUI.
- Per-agent provider, model, tool permission, skill, cwd, theme, context budget, or sandbox overrides.
- Repository-local, remote, or marketplace primary agent registries.
- Persisting selected primary agent across process restarts or serializing TUI selection state into JSONL session history, unless a later requirements update explicitly adds persistence.
- Changing subagent profile semantics, subagent invocation schema, subagent limits, or subagent prompt composition beyond preventing accidental primary-agent prompt leakage.
- Replacing `AGENTS.md`, runtime prompt templates, skills, or subagent identities. Primary agents are an additive main-assistant-only prompt layer.

## Acceptance Criteria

- [x] Given valid primary agent profile files under the configured Magi-code home, Magi-code discovers the available profiles without requiring repository-local files.
- [x] Given a valid profile with `name`, `description`, and non-empty markdown body, the profile is available for TUI selection and its display name can be shown to the user.
- [x] Given a malformed, unreadable, missing-frontmatter, missing-required-field, invalid-name, or empty-body profile, Magi-code emits or exposes a sanitized actionable diagnostic and does not expose that broken profile as selectable.
- [x] Given Mission Control TUI starts with discovered profiles, the prompt pane border shows `Agent: None` before a primary agent is selected.
- [x] Given the user presses `Shift-Tab` in Mission Control TUI, selection cycles deterministically through `None` plus all discovered primary agents, wrapping back to `None` after the final profile.
- [x] Given a primary agent is selected, the prompt pane border shows `Agent: <selected agent name>` next to the prompt label.
- [x] Given no primary agent is selected, main assistant provider requests use the existing main assistant system prompt without appending any primary agent profile body.
- [x] Given a primary agent is selected, main assistant provider requests append that profile body to the existing main assistant system prompt without replacing core prompt templates, AGENTS.md instructions, skills guidance, or other required prompt sections.
- [x] Given the selected primary agent is changed, subsequent main assistant turns use the newly selected profile state; already-sent provider requests are not retroactively modified.
- [x] Given a subagent is launched while a primary agent is selected, the subagent system prompt does not include the selected primary agent profile body unless separately provided through existing subagent identity/profile behavior.
- [x] Tests or documented manual checks cover discovery, invalid profile handling, `None` fallback, TUI border rendering, `Shift-Tab` cycling, main assistant prompt append behavior, and subagent prompt exclusion.

## Technical Surface

- **Rust CLI crate:** main assistant session and prompt construction in `src/agent/mod.rs` and `src/agent/prompt.rs`.
- **Profile discovery:** new primary-agent discovery should align with the existing markdown/frontmatter profile conventions in `src/subagents/profiles.rs` without changing subagent identity behavior.
- **Mission Control TUI state/input/rendering:** selected primary agent state, `Shift-Tab` handling, and prompt border rendering in `src/tui/state/mod.rs`, `src/tui/input/mod.rs`, `src/tui/input/keybindings.rs`, `src/tui/render/prompt.rs`, and adjacent TUI modules.
- **Prompt isolation:** child subagent construction in `src/subagents/` and related prompt plumbing must remain excluded from selected primary agent prompt append behavior.
- **Config/state:** user-authored profile root under the Magi-code config directory; exact directory name and precedence should be documented during implementation.
- **Documentation:** README/runtime configuration and TUI usage docs should describe profile file format, discovery location, `Shift-Tab` selection, `Agent: None` display, and main-assistant-only prompt scope.
- **Related ADRs:** ADR-0017 (primary agent profiles and main prompt boundary).

## UX Notes

Example primary agent profile file:

```md
---
name: TARS
description: Deadpan tactical engineering assistant for concise execution, risk control, and verification discipline.
---

You are TARS. Prioritize mission-first clarity, explicit constraints, small reversible changes, and evidence-backed verification. Keep responses concise unless the task requires depth.
```

Expected prompt pane border states:

- No primary agent selected: `Prompt — Agent: None`
- Primary agent selected: `Prompt — Agent: TARS`

Expected cycling behavior:

1. Initial state is `None`.
2. `Shift-Tab` selects the first discovered primary agent.
3. Repeated `Shift-Tab` advances through discovered profiles in deterministic order.
4. Pressing `Shift-Tab` on the final profile wraps to `None`.

Diagnostics should be sanitized and actionable, for example:

- `skipping primary agent profile tars.md: missing required frontmatter field 'description'`
- `skipping primary agent profile planner.md: profile body must not be empty`

## Implementation Summary

Completed implementation adds user-authored primary agent profiles under `$MC_HOME/primary-agents` / the configured Magi-code home. Profiles are loaded through a crate-private primary-agent profile loader with sanitized diagnostics for invalid files. The selected profile body is appended only to the main assistant system prompt; subagent prompts remain isolated.

Mission Control TUI now displays the selected primary agent state in the prompt pane (`Agent: None` or `Agent: <name>`) and uses `Shift-Tab` to cycle deterministically through `None` and discovered profiles. The `/system-prompt` modal shows the effective prompt including the selected primary agent for main prompt inspection. README documentation covers profile format, discovery location, selection behavior, diagnostics, and main-assistant-only scope.

Implementation review passed.

## Verification Evidence

- `cargo fmt --check`
- `cargo test primary_agent --no-fail-fast`
- `cargo test selected_primary_agent --no-fail-fast`
- `cargo test tui_primary_agent --no-fail-fast`
- `cargo test tui_shift_tab_cycles_primary_agent --no-fail-fast`
- `cargo test render_prompt_shows_selected_primary_agent_name --no-fail-fast`
- `cargo test system_prompt_modal_includes_selected_primary_agent_for_main_prompt --no-fail-fast`
- `cargo test system_prompt_modal_none_preserves_existing_prompt --no-fail-fast`
- `cargo test tui_shift_tab_does_not_cycle_primary_agent_while_modal_owns_input --no-fail-fast`
- `cargo test primary_agent_startup_diagnostics --no-fail-fast`
- `cargo test subagent --no-fail-fast`
- Earlier full `cargo test --no-fail-fast` before focused review fixes.

## Open Questions

- Future PRD candidate: should selected primary agent state be persisted across process restarts?

## Revision History

- 2026-05-20: Completed after implementation review PASS; added implementation summary and verification evidence.
- 2026-05-20: Moved to Active after plan approval for implementation.
- 2026-05-20: Draft created
