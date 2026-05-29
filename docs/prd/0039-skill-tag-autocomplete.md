# PRD-0039: $skillname Skill Tag Autocomplete

- **Status:** Completed
- **Date:** 2026-05-22
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0007](0007-mission-control-tui-slash-command-autocomplete.md), [PRD-0023](0023-built-in-skill-tool.md), [PRD-0024](0024-skills-command-enable-disable.md), [PRD-0038](0038-at-filename-file-tag-autocomplete.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control users can load or reference skills, but they must remember exact skill names and type them manually while composing prompts. That creates friction for users with many discovered skills, especially when skill names are long, hyphenated, or similar to one another.

Users need an inline `$skillname` autocomplete flow that can trigger anywhere in the chat prompt, fuzzy-match known skills intelligently, and reuse the existing autocomplete popup behavior so selecting a skill inserts the tag into the prompt without submitting it.

## User Stories

- As a Mission Control TUI user, I want typing `$` plus part of a skill name anywhere in my prompt to show matching skills so that I can reference skills without memorizing exact names.
- As a keyboard-first user, I want skill autocomplete to behave like slash-command and file autocomplete so that navigation, acceptance, and dismissal are predictable.
- As a user composing normal prose, I want accepting a skill suggestion to replace only the active `$` token so that surrounding prompt text is preserved.
- As a maintainer, I want skill suggestions to reuse existing skill discovery and disabled-skill filtering so that autocomplete reflects the same skills available to runtime prompt/tool behavior.

## Scope

### In Scope

- Detect an active `$` skill-reference token at the prompt cursor anywhere in the prompt, not only at the beginning of the prompt.
- Reuse the existing Mission Control autocomplete popup affordance for candidate display, selection movement, acceptance, and dismissal.
- Fuzzy-match discovered skill names against the token text after `$`, with deterministic ranking suitable for partial and non-prefix queries.
- Insert the selected skill reference into the prompt by replacing only the active `$` token with a `$skill-name` style tag.
- Reuse or align with the file autocomplete token-detection, replacement, fuzzy-matching, popup, and bounded-candidate logic where practical.
- Show only skills available to the current user/session after applying existing skill discovery and disabled-skill filtering rules.
- Preserve surrounding prompt text, cursor position after the inserted tag, prompt scrolling, transcript state, activity focus, provider state, and running/cancel state.
- Keep skill autocomplete state display-only and TUI-local; do not serialize it to sessions, send it to providers separately, or store it in settings/cache.
- Bound candidate count and rendered rows so prompt editing remains responsive even with many installed skills.
- Automated tests for token detection anywhere in the prompt, fuzzy candidate ordering, popup visibility rules, accept/dismiss behavior, token replacement, disabled-skill filtering, slash/file autocomplete coexistence, and non-persistence boundaries.
- Manual real-TTY smoke verification for popup placement, keyboard controls, and insertion behavior in `magi-code --tui`.

### Out of Scope

- Automatically loading a skill, calling the `skill` tool, attaching skill contents, or changing provider/tool payloads beyond the literal prompt text the user submits.
- Changing skill discovery roots, skill install/update workflows, skill file formats, or disabled-skill settings semantics.
- Adding a new classic-shell autocomplete surface; this PRD covers Mission Control prompt composition.
- Changing slash-command execution behavior, `@filename` file autocomplete behavior, or prompt submission semantics.
- Persisting autocomplete caches across sessions or introducing background skill indexing daemons.
- Supporting other inline tag syntaxes such as `#issue`, `@agent`, or semantic command aliases in this PRD.
- Treating `$skillname` tags as structured metadata in JSONL sessions, provider requests, tools, or subagent dispatch.

## Acceptance Criteria

- [ ] When the prompt is focused, typing or moving the cursor into an active `$` token anywhere in the prompt computes skill suggestions for the token text after `$`.
- [ ] Skill suggestions are sourced from the existing discovered skill set and exclude skills disabled by the current settings/session behavior.
- [ ] The matching behavior supports fuzzy skill-name fragments, so partial non-prefix queries can surface relevant skills in a deterministic ranked order.
- [ ] The popup reuses the existing autocomplete visual pattern and keyboard interaction model for moving selection, accepting a suggestion, and dismissing the popup.
- [ ] Accepting a suggestion replaces only the active `$` token with the selected `$skill-name` tag and preserves text before and after the token.
- [ ] The cursor lands immediately after the inserted tag, with documented spacing behavior that does not corrupt adjacent prompt text.
- [ ] The popup can trigger after whitespace, punctuation, or normal prose, and is not limited to the first token or beginning of the prompt.
- [ ] The popup closes when the cursor leaves the active `$` token, when no candidates match, when dismissed, after acceptance, or when another higher-priority modal/input state takes precedence.
- [ ] Slash-command autocomplete continues to work for `/` command tokens and file autocomplete continues to work for `@` file tokens without priority or replacement regressions.
- [ ] Candidate display makes clear that results are skills, not slash commands or files.
- [ ] Skill autocomplete state remains TUI-only and is never serialized into JSONL sessions, sent as structured provider metadata, or stored in settings/cache.
- [ ] Existing prompt editing, scrolling, `/new` and `/quit` behavior, `/skills` behavior, activity focus keybindings, cancellation, and modal interactions are not regressed.
- [ ] README or Mission Control help text documents `$skillname` autocomplete, accepted tag format, controls, disabled-skill filtering, and any matching limitations.
- [ ] Automated tests cover token detection at beginning/middle/end of prompt, fuzzy ranking, bounded candidate behavior, accept/dismiss, token replacement, disabled-skill filtering, slash-command and file-autocomplete coexistence, and non-persistence.
- [ ] Manual real-TTY verification confirms popup placement near the prompt, keyboard interaction, dismissal, and insertion behavior in `magi-code --tui`.

## Technical Surface

- **TUI autocomplete (`src/tui/input/autocomplete.rs`):** Extend the shared autocomplete model used by slash commands and file tags to support a skill candidate kind, labels, insertion text, and bounded ranking without treating autocomplete as execution authority.
- **TUI state (`src/tui/state/mod.rs`):** Represent active skill-token range, candidate kind, selected index, dismissal state, and rendered labels as display-only state. Do not serialize this state.
- **TUI prompt/input (`src/tui/input/mod.rs`, `src/tui/prompt.rs`, `src/tui/input/keybindings.rs`):** Detect active `$` tokens at the cursor anywhere in prompt text, route navigation/accept/dismiss consistently with existing autocomplete, and replace only the active token on accept.
- **TUI rendering (`src/tui/render/mod.rs`):** Reuse the existing autocomplete popup layout and styling while visually identifying skill candidates and keeping displayed rows bounded.
- **Skill discovery (`src/skills/*`, `src/config/*`):** Reuse existing skill discovery and disabled-skill filtering as the candidate source; do not add new skill-loading side effects during prompt editing.
- **Fuzzy matching/ranking:** Reuse file autocomplete fuzzy matching where suitable, with ranking tuned for skill names. Prefer deterministic local logic over a new dependency unless implementation proves a dependency is justified.
- **README/TUI help (`README.md`, TUI help/status text):** Document how to trigger `$skillname` autocomplete, controls, insertion format, disabled-skill filtering, and limitations.
- **Sessions/provider/runtime (`src/sessions/*`, `src/agent/mod.rs`, `src/providers/*`, `src/tools/*`):** No structured behavior change expected; submitted prompt text may include `$skill-name` tags exactly as the user inserted them.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md). A new ADR is not expected unless implementation introduces persistent indexing, changes skill discovery semantics, or adds a significant autocomplete architecture/dependency decision.

## UX Notes

- The inserted tag should use the exact discovered skill name prefixed with `$`, for example `$rust-dev` or `$twitch-magimetal-watch`.
- Accepting a skill suggestion edits the prompt only; it should not auto-load the skill, open a modal, submit the prompt, add a transcript event, or trigger a tool call.
- Ranking should favor exact skill-name matches, prefix matches, contiguous fragment matches, then broader fuzzy matches. Determinism matters more than cleverness. Skill roulette is still roulette, just with better branding.
- If both `$` and surrounding punctuation are present, only the active `$` token should be replaced; punctuation and normal prose should remain intact.
- The popup should make it clear that disabled skills are not included and that the tag is plain prompt text until submitted.

## Open Questions

- What exact characters terminate an active `$` token: whitespace only, or punctuation such as `,`, `)`, `]`, `.`, and `:` as well?
- Should accepting a skill tag automatically append a trailing space when the next character is absent or whitespace?
- Should candidate labels include skill source/root metadata, or only the skill name for a compact v1 popup?
- Should fuzzy matching include aliases or metadata if future skill manifests expose them, or should v1 match names only?
- Should `$skillname` tags have any documented relationship to explicit `skill` tool calls, or remain strictly plain-text user intent markers?

## Completion Notes

Implemented Mission Control `$skillname` autocomplete using the shared autocomplete popup/navigation flow. The shipped behavior detects active `$` skill tokens anywhere in the prompt, fuzzy-matches enabled discovered skills with deterministic bounded ranking, replaces only the active token with a `$skill-name` tag on accept, preserves surrounding prompt/cursor state, keeps autocomplete state TUI-local/non-persistent, refreshes candidates after `/skills` enable/disable changes, and preserves slash-command and `@filename` autocomplete behavior. README/TUI help documentation was updated for trigger behavior, controls, inserted tag format, enabled-skill filtering, and matching limitations.

Verification reported by implementation and execution review passed: `cargo fmt --check`, `cargo test --quiet`, and `cargo clippy -- -D warnings`; execution review also reran targeted TUI tests successfully. Manual real-TTY smoke for popup placement, terminal keyboard delivery, dismissal, insertion, and `/skills` toggle behavior in `magi-code --tui` was not performed in the non-interactive environment and remains a maintainer follow-up caveat.

## Revision History

- 2026-05-22: Status changed from Active to Completed after accepted implementation and execution review PASS; delivered enabled-skill fuzzy `$skillname` autocomplete in Mission Control with shared popup reuse, inline token replacement, `/skills` candidate refresh, docs/help updates, automated coverage, and manual real-TTY caveat preserved.
- 2026-05-22: Activated for implementation after plan review PASS; implementation plan notes candidate refresh after `/skills` toggles and final `cargo clippy -- -D warnings` verification.
- 2026-05-22: Draft created.
