# PRD-0054: Hash Context Injection Tags

- **Status:** Completed
- **Date:** 2026-05-30
- **Author:** Magi Metal
- **Related:** [Issue #40](https://github.com/magimetal/magi-code/issues/40), [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0007](0007-mission-control-tui-slash-command-autocomplete.md), [PRD-0038](0038-at-filename-file-tag-autocomplete.md), [PRD-0039](0039-skill-tag-autocomplete.md)
- **Supersedes:** N/A

## Problem Statement

magi-code users sometimes need predictable repository context in a prompt before the provider responds, such as current project tree output or current Git status. Today they must run commands separately, copy output manually, or ask the assistant to call tools after the prompt is already submitted. That adds friction and makes prompt context inconsistent across print mode, classic shell, and Mission Control.

Users need predefined `#` tags that can be typed in the prompt, autocompleted in Mission Control, and expanded only after submission into bounded context blocks sent through the normal provider path. Initial scope covers `#tree` and `#git-status`, while keeping the implementation localized enough to add more predefined context tags later.

## User Stories

- As a magi-code user, I want to type `#tree` in a prompt so that the provider receives current directory tree context without manual copy/paste.
- As a magi-code user, I want to type `#git-status` in a prompt so that the provider receives current Git status context at submission time.
- As a Mission Control TUI user, I want `#` tag autocomplete to behave like existing `/`, `@`, and `$` autocomplete so that selecting a context tag edits the prompt without submitting it.
- As a maintainer, I want context injections to run through existing bounded shell execution and shared provider submission paths so that behavior is consistent and safety boundaries stay intact.

## Scope

### In Scope

- Recognize only exact predefined prompt tags `#tree` and `#git-status` as standalone submitted prompt tokens.
- Expand recognized tags after prompt submission, not while editing, by appending deterministic context injection blocks to the prompt sent to the provider.
- Preserve the original user text above the appended context section so the provider sees both user intent and generated context.
- Execute `#tree` as `tree` and `#git-status` as `git status` from the active runtime cwd using existing bounded blocking shell/tool execution behavior.
- Handle duplicate recognized tags by injecting each recognized context item once, in first-seen order.
- Treat unknown hash tokens, bare `#`, issue references such as `#40`, Markdown headings without exact supported tag tokens, and embedded words such as `abc#tree`, `#treehouse`, or `#git-status-old` as ordinary prompt text.
- Include bounded failure output when an injection command fails, rather than dropping the tag silently or aborting prompt submission.
- Apply expansion in the shared provider path so print mode, classic shell, and Mission Control use the same behavior.
- Persist/session-replay the effective provider prompt through the existing user input path unless implementation proves a smaller truthful approach.
- Include injected output in existing context budget checks by expanding before provider request construction.
- Add Mission Control autocomplete candidates for `#tree` and `#git-status` using the existing popup navigation, acceptance, dismissal, and token replacement behavior.
- Document supported tags, submission timing, cwd behavior, output bounds, and failure behavior in user-facing docs.
- Add focused automated tests for parsing, expansion, command failure rendering, shared provider behavior, context budget interaction, and TUI autocomplete behavior.

### Out of Scope

- User-defined context injection tags, settings-backed registries, persistent caches, or plugin-style injection discovery.
- Executing context commands while the prompt is being edited or while autocomplete suggestions are displayed.
- Changing slash-command behavior, `@filename` autocomplete behavior, `$skillname` autocomplete behavior, or command registry semantics.
- Supporting arbitrary `#issue`, `#branch`, `#file`, or Markdown heading semantics beyond exact predefined tags.
- Adding a new provider API field, structured session schema, or separate transcript representation for raw prompt versus effective prompt.
- Adding async/background command execution, external dependencies, or new binary targets.
- Guaranteeing `tree` exists on all systems; missing command is represented as bounded failure context.

## Acceptance Criteria

- [x] Submitted prompts containing exact `#tree` append one context injection block containing bounded `tree` command output or bounded failure details.
- [x] Submitted prompts containing exact `#git-status` append one context injection block containing bounded `git status` output or bounded failure details.
- [x] Prompts containing both recognized tags append blocks in first-seen order; duplicate recognized tags inject once.
- [x] Prompts without recognized tags are sent unchanged through the provider path.
- [x] Unknown hash tokens, bare `#`, Markdown headings without exact supported tag tokens, `#40`, and embedded words such as `abc#tree`, `#treehouse`, or `#git-status-old` remain ordinary prompt text and do not trigger command execution.
- [x] Context commands run from active cwd under existing bash/shell cwd preflight, timeout, process cleanup, and output bounds.
- [x] Injection failures are visible in the appended context block and do not panic or silently remove user prompt text.
- [x] Print mode, classic interactive shell, and Mission Control all use the same expansion path before provider request construction.
- [x] Session replay remains truthful to the provider input by persisting or reconstructing the exact effective prompt sent to the provider.
- [x] Context budget estimation sees injected context before request creation and produces existing budget errors if the effective prompt is too large.
- [x] Mission Control autocomplete shows deterministic `#tree` and `#git-status` candidates when typing `#` or matching partial tokens such as `#git`.
- [x] Accepting a Mission Control `#` suggestion replaces only the active hash token, preserves surrounding prompt text, positions the cursor after the inserted tag, and does not submit the prompt.
- [x] Slash-command, file tag, and skill tag autocomplete behavior remains unchanged.
- [x] README and relevant feature docs describe supported tags, autocomplete behavior, after-submit expansion, cwd execution, output bounds, and command failure behavior.
- [x] Automated verification covers parser exact matches, unknown tags, duplicates, no-tag unchanged prompts, prompt formatting, command failure output, provider-path expansion, budget inclusion, and TUI autocomplete coexistence.
- [x] Manual real-TTY Mission Control smoke remains recommended for popup placement and terminal key delivery if not feasible in automated harness.

## Technical Surface

- **Prompt injection module (`src/prompt_injections.rs` or equivalent):** Add a crate-private registry for predefined context tags, token parsing, duplicate suppression, command definitions, and deterministic effective prompt rendering. Do not add public crate exports.
- **Shared agent/provider path (`src/agent/runner.rs`, `src/agent/mod.rs`):** Expand recognized tags after submission and before provider request construction, session persistence/replay input, and context budget accounting.
- **Shell/tool execution (`src/tools/bash.rs`, `src/shell/runtime.rs`, `src/tools/args.rs`):** Reuse existing blocking command bounds, cwd preflight, timeout cleanup, and output capture. Do not bypass shell safety or expose hook diagnostics/raw hook payloads to providers.
- **Mission Control autocomplete (`src/tui/input/autocomplete.rs`, `src/tui/input/autocomplete_sources.rs`, `src/tui/input/mod.rs`, `src/tui/state/mod.rs`):** Add a context-injection autocomplete kind/candidate source for `#tree` and `#git-status`, preserving existing popup behavior and TUI-local display state.
- **Mission Control rendering/help (`src/tui/render/prompt.rs`, `src/tui/input/keybindings.rs`, `docs/features/mission-control-tui.md`):** Label context injection suggestions distinctly from commands, files, and skills; document keyboard behavior.
- **User docs (`README.md`, `docs/features/commands-and-interfaces.md`, `docs/features/tools-and-safety.md` if touched, `CHANGELOG.md`):** Explain supported tags and safety behavior with PRD-0054 reference.
- **Related ADRs:** N/A for current scope. Create or update an ADR only if implementation adds configurable registries, persistent caches/settings/schema, background indexing, new external dependencies, async runtime changes, or a new provider/session middleware architecture.

## UX Notes

- Autocomplete inserts literal prompt text such as `#tree` or `#git-status`; it never runs commands or submits the prompt.
- Token boundaries are final: a recognized tag starts at `#`; the byte before `#` must be start-of-prompt or a non-identifier byte, where identifier is `[A-Za-z0-9_-]`; the byte after the tag must be end-of-prompt or a non-identifier byte. `#tree`, `(#tree)`, `#tree,`, and `see #git-status now` match; `abc#tree`, `#treehouse`, `#git-status-old`, bare `#`, `#40`, unknown hash tags, and Markdown headings such as `# Heading` do not execute.
- Expansion happens after submission. Users should not expect inline editor text to mutate before they press submit.
- Appended provider context should be visibly delimited, deterministic, and machine-readable enough for the model to distinguish user prose from injected command output.
- A suggested prompt format is:

```text
<original user prompt>

<context_injections>
<context_injection name="tree" command="tree">
stdout:
...
stderr:
...
</context_injection>
</context_injections>
```

- Missing `tree`, non-Git directories, or command failures should appear as bounded failure context so the model can reason from the real local state.
- Unknown tags stay quiet. If `#vibes` does nothing, machine is not judging. Much.

## Completion Notes

Implementation completed in commit `ed9b7c488cef6418dcdd61b6355a5da2d86c1826` and PR #42 (`Closes #40`) with a crate-private prompt injection registry/expander for standalone `#tree` and `#git-status`, shared top-level expansion for print mode, classic shell, and Mission Control invocation modes only, provider-truthful session persistence of the effective prompt, context-budget checks after injection, and Mission Control `#` autocomplete sourced from the same registry. Subagent invocation mode remains unexpanded. Automated parser, rendering, provider-path, budget, autocomplete, docs, and changelog coverage was added. Manual real-TTY Mission Control smoke remains recommended for popup placement and terminal key delivery.

## Revision History

- 2026-05-31: Completed implementation for issue #40 in commit `ed9b7c488cef6418dcdd61b6355a5da2d86c1826` and PR #42 (`Closes #40`): standalone `#tree` / `#git-status` expansion, top-level print/classic/Mission Control integration, Mission Control autocomplete, docs, changelog, and automated verification; manual real-TTY Mission Control smoke remains a documented caveat.
- 2026-05-31: Moved PRD-0054 to Active before implementation and resolved token-boundary scope to exact supported standalone hash tags only.
- 2026-05-30: Draft created for issue #40 `#` context injection tags.
