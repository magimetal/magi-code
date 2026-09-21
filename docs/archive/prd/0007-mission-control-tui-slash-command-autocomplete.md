# PRD-0007: Mission Control TUI Slash-Command Autocomplete

- **Status:** Completed
- **Date:** 2026-05-16
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0006](0006-prompt-editor-navigation-scroll-control.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control TUI currently accepts prompt text but does not help users discover slash commands while typing. The classic shell exposes built-in and skill slash commands, while TUI mode documents that most classic-shell slash commands are not processed there. Users need lightweight command discovery in the TUI prompt before deeper command execution work begins.

## User Stories

- As a Mission Control TUI user, I want suggestions when I start typing a slash command so that I can discover available commands without leaving the TUI.
- As a keyboard-first user, I want to move through suggestions, accept one, or dismiss the popup so that autocomplete does not interrupt normal prompt composition.
- As a maintainer, I want candidates sourced from the existing command registry and no new dependency so that the feature stays aligned with the current ratatui/crossterm stack.

## Scope

### In Scope

- Show autocomplete suggestions when the prompt command token begins with `/`.
- Source candidates from `CommandRegistry::list()` so built-in commands and registered skill commands share the same list.
- Prefix-match candidates against the current slash-command token after `/`.
- Render a ratatui popup near the prompt with command names and descriptions.
- Support keyboard navigation through suggestions, accepting the selected suggestion, and dismissing the popup.
- Keep autocomplete selection, visibility, and filter state display-only inside the TUI layer.
- Preserve existing prompt editing, prompt scrolling, transcript, activity tree, provider, and session behavior.
- Document that autocomplete does not by itself make classic-shell slash commands executable in TUI mode.

### Out of Scope

- Executing `/model`, `/login`, `/logout`, `/session`, `/new`, `/compact`, `/resume`, or `/skill:<name>` in TUI mode.
- Changing classic shell slash-command behavior.
- Adding fuzzy matching, ranking, command history, descriptions beyond existing registry descriptions, or aliases.
- Adding any new crate dependency.
- Persisting autocomplete state to JSONL sessions, provider payloads, settings, or cache files.

## Acceptance Criteria

- [ ] When the prompt is focused and the current command token begins with `/`, the TUI computes suggestions from `CommandRegistry::list()`.
- [ ] Suggestions are prefix-filtered by the token after `/`; for example `/mo` can suggest `/model`.
- [ ] The popup renders near the prompt and shows at least command name plus description for each visible candidate.
- [ ] Keyboard controls allow moving selection up/down, accepting the selected candidate into the prompt, and dismissing the popup without submitting.
- [ ] Accepting a suggestion replaces only the active slash-command token and preserves surrounding prompt text where applicable.
- [ ] The popup closes when the active token no longer begins with `/`, when no candidates match, when dismissed, or after a suggestion is accepted.
- [ ] No new dependency is added; implementation uses existing ratatui/crossterm infrastructure.
- [ ] Autocomplete state remains TUI-only and is never serialized into sessions, sent to providers, or stored in settings/cache.
- [ ] Existing prompt editing, scrolling, `/quit` submit-to-exit behavior, and activity focus keybindings are not regressed.
- [ ] README or TUI help text documents the limitation that most slash commands may be suggested before they are executable in TUI mode unless execution is implemented in the same scope.
- [ ] Automated tests cover candidate filtering, popup visibility rules, navigation/accept/dismiss behavior, token replacement, and non-persistence of autocomplete state.
- [ ] Manual TTY verification confirms popup placement near the prompt, keyboard interaction, dismissal, and terminal restoration.

## Technical Surface

- **Command registry (`src/commands/mod.rs`):** Use existing `CommandRegistry::list()` as the candidate source; no registry contract change expected unless TUI needs injected access to the registry.
- **TUI state (`src/tui/state/mod.rs`):** Add display-only autocomplete state such as visible suggestions, selected index, dismissal state, and active token range.
- **TUI input (`src/tui/input/mod.rs`):** Route prompt-focused keys for suggestion navigation, accept, and dismiss without breaking existing prompt editor behavior.
- **TUI render (`src/tui/render/mod.rs`):** Draw a bounded autocomplete popup near the prompt using ratatui widgets and existing layout calculations.
- **TUI app loop (`src/tui/mod.rs`):** Ensure Mission Control has access to the command registry and updates autocomplete after prompt edits.
- **README/TUI help (`README.md`, `src/tui/input/mod.rs`, or `src/tui/render/mod.rs`):** Update user-facing guidance for autocomplete controls and the current TUI slash-command execution limitation.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md). A new ADR is not required unless implementation changes the command execution architecture or adds dependencies.

## UX Notes

- Prefer predictable prefix matching over fuzzy matching for v1. Discovery first; magic later, if we survive it.
- Visible labels should include the slash prefix (for example `/model`) even though registry names omit it.
- The popup should avoid covering the typed prompt when terminal space permits and should remain readable in small terminals.
- `Esc` should dismiss autocomplete before changing broader prompt/help behavior if both are active.
- `Enter` should keep its current submit semantics unless a deliberate accept key is chosen and documented; avoid accidental command submission.

## Open Questions

- Which exact keys should accept suggestions: `Tab`, `Enter`, or both? Default recommendation: `Tab` accepts, `Enter` continues to submit.
- Should suggestions appear only for the first token in the prompt or for any whitespace-delimited token that begins with `/`? Default recommendation: first command token only for v1.
- Should TUI slash-command execution be included in a follow-up PRD after autocomplete, or added before marking this PRD completed?

## Revision History

- 2026-05-16: Draft created
- 2026-05-16: Status changed to Active before implementation begins
- 2026-05-16: Completed after implementation delivered custom TUI slash-command autocomplete with registry-sourced prefix suggestions, popup rendering, keyboard navigation/accept/dismiss behavior, README limitation documentation, and verification passing (`cargo fmt --check`, `cargo test`, static non-persistence `rg` check).
