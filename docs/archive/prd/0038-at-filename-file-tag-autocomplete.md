# PRD-0038: @filename File Tag Autocomplete

- **Status:** Completed
- **Date:** 2026-05-22
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0006](0006-prompt-editor-navigation-scroll-control.md), [PRD-0007](0007-mission-control-tui-slash-command-autocomplete.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control users often need to reference repository files while writing a prompt. Today they must type paths manually, switch context to inspect filenames, or ask the assistant to infer the intended file. That slows prompt composition and increases ambiguity, especially in larger repositories where exact paths are hard to remember.

Users need an inline `@filename` tagging flow that can be triggered anywhere in the prompt, fuzzy-match files under the current working directory, and reuse the existing slash-command autocomplete interaction model so selecting a file inserts the tag into the prompt without submitting it.

## User Stories

- As a Mission Control TUI user, I want typing `@` plus part of a filename anywhere in my prompt to show matching repository files so that I can reference files without leaving the prompt editor.
- As a keyboard-first user, I want the file autocomplete popup to behave like slash-command autocomplete so that navigation, acceptance, and dismissal are predictable.
- As a user composing a sentence, I want accepting a file suggestion to replace only the active `@` token so that surrounding prompt text is preserved.
- As a maintainer, I want file matching scoped to the current working directory and bounded so that autocomplete stays responsive and does not weaken filesystem safety boundaries.

## Scope

### In Scope

- Detect an active `@` file-reference token at the prompt cursor anywhere in the prompt, not only at the beginning of the prompt.
- Reuse the existing Mission Control autocomplete popup affordance for candidate display, selection movement, acceptance, and dismissal.
- Fuzzy-match candidate file paths under the active current working directory against the token text after `@`.
- Insert the selected file reference into the prompt by replacing only the active `@` token with an `@relative/path` style tag.
- Preserve surrounding prompt text, cursor position after the inserted tag, prompt scrolling, transcript state, activity focus, provider state, and running/cancel state.
- Keep file autocomplete state display-only and TUI-local; do not serialize it to sessions, send it to providers separately, or store it in settings/cache.
- Bound filesystem scanning, candidate count, and rendered rows so large repositories do not make prompt editing unusable.
- Respect existing cwd/root safety expectations and avoid exposing files outside the active working directory.
- Automated tests for token detection anywhere in the prompt, fuzzy candidate ordering, popup visibility rules, accept/dismiss behavior, token replacement, and non-persistence boundaries.
- Manual real-TTY smoke verification for popup placement, keyboard controls, and insertion behavior in `magi-code --tui`.

### Out of Scope

- Automatically attaching file contents, embedding file metadata, or changing provider/tool payloads beyond the literal prompt text the user submits.
- Implementing clickable file tags, hover previews, file-opening actions, or transcript-side file link rendering.
- Changing slash-command execution behavior or classic interactive shell command handling.
- Matching files outside the current working directory, following unsafe traversal outside cwd, or widening existing tool filesystem permissions.
- Persisting autocomplete caches across sessions or introducing background indexing daemons.
- Supporting non-file symbols such as `#issue`, `@agent`, directories-only tagging, or semantic code symbol search in this PRD.
- Changing prompt submission semantics; accepting a suggestion must not submit the prompt.

## Acceptance Criteria

- [ ] When the prompt is focused, typing or moving the cursor into an active `@` token anywhere in the prompt computes file suggestions for the token text after `@`.
- [ ] File suggestions are scoped to files under the active current working directory and are displayed as relative paths.
- [ ] The matching behavior supports fuzzy filename/path fragments, so a partial non-prefix query can surface relevant files in a deterministic ranked order.
- [ ] The popup reuses the existing autocomplete visual pattern and keyboard interaction model for moving selection, accepting a suggestion, and dismissing the popup.
- [ ] Accepting a suggestion replaces only the active `@` token with the selected `@relative/path` tag and preserves text before and after the token.
- [ ] The cursor lands immediately after the inserted tag, with a documented spacing behavior that does not corrupt adjacent prompt text.
- [ ] The popup can trigger after whitespace, punctuation, or normal prose, and is not limited to the first token or beginning of the prompt.
- [ ] The popup closes when the cursor leaves the active `@` token, when no candidates match, when dismissed, after acceptance, or when another higher-priority modal/input state takes precedence.
- [ ] Slash-command autocomplete continues to work for `/` command tokens and is not regressed by file autocomplete token detection.
- [ ] Large repositories remain responsive through bounded scanning/candidate limits and deterministic truncation of displayed results.
- [ ] File autocomplete state remains TUI-only and is never serialized into JSONL sessions, sent as structured provider metadata, or stored in settings/cache.
- [ ] Existing prompt editing, scrolling, `/new` and `/quit` behavior, activity focus keybindings, cancellation, and modal interactions are not regressed.
- [ ] README or Mission Control help text documents `@filename` autocomplete, accepted tag format, controls, cwd scoping, and any matching limitations.
- [ ] Automated tests cover token detection at beginning/middle/end of prompt, fuzzy ranking, bounded candidate behavior, accept/dismiss, token replacement, slash-command coexistence, and non-persistence.
- [ ] Manual real-TTY verification confirms popup placement near the prompt, keyboard interaction, dismissal, and insertion behavior in `magi-code --tui`.

## Technical Surface

- **TUI autocomplete (`src/tui/input/autocomplete.rs`):** Generalize the slash-command autocomplete model to support multiple candidate kinds, including slash commands and cwd-scoped file tags, without treating autocomplete as execution authority.
- **TUI state (`src/tui/state/mod.rs`):** Extend display-only autocomplete state with candidate kind, active token range, selected index, dismissal state, and rendered labels needed for file suggestions. Do not serialize this state.
- **TUI prompt/input (`src/tui/input/mod.rs`, `src/tui/prompt.rs`, `src/tui/input/keybindings.rs`):** Detect active `@` tokens at the cursor anywhere in prompt text, route navigation/accept/dismiss consistently with slash autocomplete, and replace only the active token on accept.
- **TUI rendering (`src/tui/render/mod.rs`):** Reuse the existing autocomplete popup layout and styling for file candidates, keeping it bounded and readable at small terminal sizes.
- **File candidate source:** Add or reuse a cwd-scoped file walking helper that returns relative file paths, avoids traversal outside cwd, handles hidden/ignored files according to the chosen policy, and enforces scan/result limits.
- **Fuzzy matching/ranking:** Add deterministic matching for filename/path fragments. Prefer a small local implementation unless an existing dependency already provides suitable behavior; introduce a new dependency only if justified during implementation.
- **README/TUI help (`README.md`, TUI help/status text):** Document how to trigger `@filename` autocomplete, controls, cwd scoping, tag insertion format, and limitations.
- **Sessions/provider/runtime (`src/sessions/*`, `src/agent/mod.rs`, `src/providers/*`, `src/tools/*`):** No structured behavior change expected; submitted prompt text may include `@relative/path` tags exactly as the user inserted them.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md). A new ADR is not expected unless implementation adds a persistent indexing subsystem, broadens filesystem access policy, or introduces a significant autocomplete architecture/dependency decision.

## UX Notes

- The inserted tag should use a stable relative path format, for example `@src/tui/input/mod.rs`, so the assistant sees an unambiguous file reference in normal prompt text.
- Keep the interaction quiet: accepting a file suggestion edits the prompt only; it should not open the file, submit the prompt, add a transcript event, or trigger a tool call.
- Ranking should favor exact basename matches, prefix basename matches, contiguous path fragment matches, then broader fuzzy matches. Determinism matters more than cleverness. Apparently users dislike roulette in their filename picker.
- The popup should make it clear that results are file paths, not slash commands, while preserving the same keyboard controls.
- If scanning is still in progress or truncated by a bound, the UI may show a concise status such as `showing top N matches` without blocking prompt editing.

## Open Questions

- Should file discovery include hidden files and directories such as `.github/`, and should it honor `.gitignore` by default?
- Should directories be selectable in v1, or should candidates be regular files only?
- What exact characters terminate an active `@` token: whitespace only, or punctuation such as `,`, `)`, `]`, and `:` as well?
- Should accepted tags automatically append a trailing space when the next character is absent or whitespace?
- Should matching include only paths under the process cwd, or also the repository root if the TUI is launched from a subdirectory?

## Completion Notes

Implemented Mission Control `@filename` autocomplete using the existing autocomplete popup interaction model. The shipped behavior detects active `@` file tokens anywhere in the prompt, fuzzy-matches cwd-scoped relative file paths with bounded scanning/results, replaces only the active token with an `@relative/path` tag on accept, preserves surrounding prompt/cursor state, keeps autocomplete state TUI-local/non-persistent, and preserves slash-command autocomplete behavior. README/TUI help documentation was updated for trigger behavior, controls, cwd scoping, inserted tag format, and matching limitations.

Verification reported by implementation and execution review passed: `cargo fmt --check`, `cargo test autocomplete -- --nocapture` (27 passed), `cargo test --quiet` (797 unit + 2 integration passed), and `cargo clippy -- -D warnings`. Manual real-TTY smoke for popup placement, terminal keyboard delivery, dismissal, and insertion in `magi-code --tui` was not performed in the non-interactive environment and remains a maintainer follow-up caveat.

## Revision History

- 2026-05-22: Status changed from Active to Completed after accepted implementation and execution review PASS; delivered cwd-scoped fuzzy `@filename` autocomplete in Mission Control with existing popup reuse, inline token replacement, docs/help updates, automated coverage, and manual real-TTY caveat preserved.
- 2026-05-22: Status updated to Active before implementation.
- 2026-05-22: Draft created.
