# PRD-0012: Alt-Up/Down Transcript Scrolling While Prompt Focused

- **Status:** Completed
- **Date:** 2026-05-18
- **Author:** Magi Metal
- **Related:** [GitHub issue #1](https://github.com/magimetal/magi-code/issues/1), [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0006](0006-prompt-editor-navigation-scroll-control.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A
> **Current-contract supersession (2026-08-24):** This historical PRD is superseded by the shipped Mission Control contract in [ADR-0059](../adr/0059-use-tui-textarea-2-for-mission-control-prompt-editing.md) and [Mission Control TUI feature documentation](../features/mission-control-tui.md). The current prompt-editor movement, selection, paste, mouse-copy, undo/redo, and size-cap behavior is defined there.

## Problem Statement

Mission Control TUI users can continue typing in the prompt while the transcript is visible, but inspecting earlier transcript content currently requires behavior that can compete with prompt-focused editing and navigation. Users need a dedicated keyboard shortcut that scrolls the transcript without moving focus away from the prompt or damaging the draft prompt text.

This matters for coding-agent workflows because users often need to reference previous assistant output, tool results, or instructions while composing the next prompt. The prompt should stay ready for input while Alt-Up and Alt-Down move the transcript viewport.

## User Stories

- As a developer composing a prompt in Mission Control TUI, I want Alt-Up to scroll the transcript upward while the prompt remains focused so that I can review earlier output without interrupting my draft.
- As a developer composing a prompt in Mission Control TUI, I want Alt-Down to scroll the transcript downward while the prompt remains focused so that I can return toward the latest transcript content without leaving the prompt.
- As a developer relying on existing prompt editing, I want normal prompt cursor movement, text editing, submission, and navigation behavior to remain unchanged except for the explicit Alt-Up/Alt-Down transcript-scroll shortcut.

## Scope

### In Scope

- Prompt-focused handling for Alt-Up Arrow that scrolls the transcript upward.
- Prompt-focused handling for Alt-Down Arrow that scrolls the transcript downward.
- Prompt focus remains active after either shortcut; the prompt cursor, prompt text, autocomplete state, and ability to continue typing are preserved.
- Existing transcript scroll bounds are respected at the top and bottom of the transcript.
- Existing prompt editing/navigation behavior does not regress, including plain arrow-key prompt navigation, character insertion/deletion, Enter submission, and existing non-conflicting shortcuts.
- Tests or manual verification demonstrating the new prompt-focused transcript-scroll behavior and preservation of existing prompt editing/navigation behavior.

### Out of Scope

- Adding new transcript scrolling shortcuts beyond Alt-Up and Alt-Down.
- Changing focus-management rules, making transcript focusable from this shortcut, or introducing a new transcript focus mode.
- Redesigning prompt scrolling, prompt cursor behavior, autocomplete, transcript rendering, or activity/detail navigation.
- Changing provider requests, session persistence, transcript data models, or tool execution behavior.
- Changing behavior outside the Mission Control TUI.

## Acceptance Criteria

- [x] When the prompt is focused and transcript content can scroll upward, pressing Alt-Up Arrow moves the transcript viewport upward.
- [x] When the prompt is focused and transcript content can scroll downward, pressing Alt-Down Arrow moves the transcript viewport downward.
- [x] After Alt-Up Arrow or Alt-Down Arrow, prompt focus remains active and the user can continue typing into the same draft prompt without an extra focus-restoration step.
- [x] Alt-Up Arrow and Alt-Down Arrow do not modify the canonical prompt text, prompt cursor position, submitted prompt payload, or persisted session content.
- [x] Alt-Up Arrow at the top transcript boundary is a stable no-op or clamps to the first available transcript position without error.
- [x] Alt-Down Arrow at the bottom transcript boundary is a stable no-op or clamps to the latest transcript position without error.
- [x] Existing prompt-focused plain Up/Down/Left/Right navigation continues to behave as currently specified for prompt editing.
- [x] Existing prompt text insertion, Backspace/Delete behavior, Enter submission, and non-conflicting prompt shortcuts do not regress.
- [x] Existing transcript scrolling behavior outside prompt focus, if any, is not regressed.
- [x] Verification covers both shortcut directions while prompt-focused and at least one regression check for normal prompt editing/navigation.

## Technical Surface

- **TUI key handling (`src/tui/input/mod.rs`, `src/tui/input/keybindings.rs`, `src/tui/events/mod.rs`):** Recognize prompt-focused Alt-Up and Alt-Down as transcript-scroll commands rather than prompt text-navigation commands.
- **TUI state (`src/tui/state/mod.rs`, `src/tui/transcript.rs`):** Reuse or adjust existing transcript viewport/scroll state so the shortcut moves transcript position while preserving prompt state.
- **TUI rendering (`src/tui/render/transcript.rs`, `src/tui/render/mod.rs`):** Ensure transcript viewport changes are reflected visually without moving prompt focus.
- **Prompt editor (`src/tui/prompt.rs`, `src/tui/render/prompt.rs`):** Preserve existing prompt cursor, text, scroll, autocomplete, and submission behavior except where Alt-Up/Alt-Down are intentionally reserved for transcript scrolling.
- **Sessions/provider runtime (`src/sessions/*`, `src/agent/mod.rs`, `src/providers/*`):** No behavior change expected; verify prompt-only display state is not persisted or sent.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md). A new ADR is not expected unless implementation changes TUI focus architecture or input-routing strategy materially.

## UX Notes

- Alt-Up and Alt-Down should feel like "look back / look forward" transcript controls while the prompt remains live.
- The prompt should not visibly lose focus, clear autocomplete unexpectedly, submit, or move its cursor because of these shortcuts.
- Scroll distance should reuse the existing transcript keyboard-scroll increment if one exists; otherwise choose a small, predictable line-based increment during implementation planning.
- If terminal input backends report Alt-Up/Alt-Down inconsistently on some platforms, document the limitation before completion rather than silently claiming universal support.

## Open Questions

- Should Alt-Up/Alt-Down fully replace any previous prompt-viewport scrolling shortcut from PRD-0006, or should prompt viewport scrolling retain a different keyboard binding in a follow-up? For this PRD, transcript scrolling while prompt-focused takes priority.

## Revision History

- 2026-05-18: Status changed from Active to Completed after implementation review PASS; implementation added prompt-focused Alt-Up/Alt-Down transcript scrolling while preserving prompt focus/text/cursor/autocomplete state. Verification passed: `cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy -- -D warnings`; reviewer also ran `git diff --check`, `cargo test tui::`, `cargo clippy -- -D warnings`, and `cargo fmt --check`. Manual real-TTY smoke was not run.
- 2026-05-18: Status changed from Draft to Active after plan review passed; scope committed for implementation.
- 2026-05-18: Draft created for GitHub issue #1.
