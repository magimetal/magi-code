# PRD-0057: Add tabbed right-column panes to Mission Control TUI

- **Status:** Completed
- **Date:** 2026-05-31
- **Author:** Magi Metal
- **Related:** [Issue #63](https://github.com/magimetal/magi-code/issues/63), [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0037](0037-mission-control-tui-layout-shortcuts.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control currently uses the right column for activity tree/detail behavior. That keeps tool and run activity visible, but it leaves no first-class place to inspect the repository's changed files and diffs while composing or monitoring an agent turn. Users need a right-column tab strip that preserves the existing Activity experience and adds a Git pane for local change review without leaving the TUI.

Issue #63 asks for a focused Mission Control enhancement: add `[Tab] Activity 12 [Tab] Git 3`-style tabs, let `Tab` switch Activity/Git only when autocomplete and modals are not active, keep existing autocomplete `Tab`, modal `Tab`, and `Shift-Tab` primary-agent cycling behavior intact, and render changed files plus selected-file diffs from Git commands collected outside render code.

## User Stories

- As a Mission Control user, I want the right column to expose Activity and Git tabs so that I can switch between run activity and repository changes without changing layout modes.
- As a Mission Control user, I want `Tab` to cycle between Activity and Git only when no modal or autocomplete is active so that existing input workflows keep their current behavior.
- As a Mission Control user, I want to click the Activity or Git tab label so that mouse-driven pane switching works consistently with keyboard switching.
- As a Mission Control user, I want the Git tab to list changed files and show the selected file diff so that I can inspect local edits in the TUI.
- As a maintainer, I want Git data collection separated from deterministic rendering so that render tests stay pure and no Git commands run from render code.

## Scope

### In Scope

- Add a right-column tab strip with Activity and Git tabs, including counts such as `[Tab] Activity 12 [Tab] Git 3`.
- Keep Activity as the default right-column tab and preserve existing activity tree/detail behavior except for the vertical layout offset required by the tab strip.
- Add display-only Mission Control state for the active right-column tab and Git pane selection/scroll positions without serializing that state into sessions or provider payloads.
- Make plain `Tab` cycle Activity/Git only when no modal and no autocomplete popup is active.
- Preserve autocomplete `Tab`, modal `Tab`, and `Shift-Tab` primary-agent cycling behavior exactly.
- Support mouse clicks on Activity/Git tab labels to switch tabs.
- Populate the Git tab from `git status --porcelain` for changed-file discovery.
- Show a clean-repository empty state when Git reports no changed files.
- Show a selected-file diff from `git diff -- <file>` for unstaged changes.
- Include staged diff content when a file has staged changes, using a staged diff command such as `git diff --cached -- <file>` from the input/state update path, not render.
- Support keyboard and/or existing pane scrolling behavior for changed-file lists and selected-file diffs.
- Update Mission Control help/keybinding text so users can discover tab switching and Git pane behavior.
- Add focused automated tests for tab cycling precedence, autocomplete/modal preservation, Git status parsing, diff rendering, right-column tab rendering, mouse tab switching, and help text.

### Out of Scope

- Git mutation actions such as stage, unstage, commit, checkout, reset, branch switch, or stash.
- Background Git watchers, filesystem notifications, polling loops, or async runtime changes.
- Provider-visible Git context injection or prompt mutation; this pane is TUI display only.
- Changing Activity tree semantics, activity selection behavior, tool lifecycle events, or transcript behavior beyond tab-strip layout offset.
- Serializing active tab, Git selection, Git scroll, or any other TUI display state into JSONL sessions or provider payloads.
- Running Git commands from render modules.
- Supporting non-Git version-control systems.

## Acceptance Criteria

- [x] Mission Control right column shows a tab strip with Activity and Git labels and counts.
- [x] Activity tab remains default and existing activity tree/detail behavior remains unchanged apart from tab-strip layout offset.
- [x] Pressing `Tab` with no modal and no autocomplete active cycles between Activity and Git.
- [x] Pressing `Tab` while autocomplete is active preserves existing autocomplete acceptance/navigation behavior and does not switch right-column tabs.
- [x] Pressing `Tab` inside modals preserves existing modal focus behavior and does not switch right-column tabs.
- [x] Pressing `Shift-Tab` preserves existing primary-agent cycling and does not switch right-column tabs.
- [x] Clicking Activity or Git tab labels switches the active right-column tab.
- [x] Git tab lists changed files parsed from `git status --porcelain`.
- [x] Git tab displays a clean-repository empty state when there are no changed files.
- [x] Selecting a changed file displays its `git diff -- <file>` output for unstaged changes.
- [x] Files with staged changes can display staged diff content as needed without hiding unstaged diff content.
- [x] Git file list and selected diff support scrolling without corrupting prompt, transcript, modal, or activity scrolling.
- [x] Render code remains deterministic and does not execute Git commands.
- [x] TUI tab, focus, selection, and scroll state are not serialized into sessions or provider payloads.
- [x] Help/keybinding text documents right-column tab switching and Git pane basics.
- [x] Automated tests cover tab cycling, autocomplete/modal/Shift-Tab precedence, mouse tab switching, Git status parsing, clean state rendering, changed-file list rendering, selected diff rendering, and help text.

## Completion Verification

- 2026-05-31 implementation delivered and execution review returned PASS for Issue #63.
- Automated verification passed: `cargo fmt --check`; `cargo check`; `cargo test --quiet` (1269 passed, 9 ignored); `cargo clippy -- -D warnings`; `cargo run --bin magi-code -- --help`; `git diff --check`; static guardrails.
- Delivered scope: Activity/Git right-column tabs, keyboard `Tab` switching with modal/autocomplete/`Shift-Tab` precedence preserved, mouse tab switching, bounded redacted Git status/diff collection outside render code, deterministic Git pane rendering, help/docs/changelog updates, and focused automated tests.
- No new ADR was created; existing Mission Control TUI display-boundary ADR remained sufficient.

## Technical Surface

- **Mission Control state (`src/tui/state/mod.rs` and related state modules):** Add display-only active right-column tab state plus Git file/diff view state. Keep it out of session JSONL, provider payloads, and durable persistence.
- **Layout (`src/tui/layout.rs`):** Reserve right-column space for the tab strip and pass adjusted content areas to existing Activity rendering and new Git rendering.
- **Activity rendering (`src/tui/render/activity.rs`):** Preserve current activity tree/detail behavior while rendering below the tab strip.
- **Git rendering (`src/tui/render/git.rs` or equivalent):** Render changed-file list, selected-file diff, staged/unstaged labels, clean empty state, and scroll offsets from precomputed state only.
- **Input/keybindings (`src/tui/input/keybindings.rs`, `src/tui/input/mod.rs`):** Route plain `Tab` to right-column tab cycling only after modal and autocomplete handlers decline it; preserve `Shift-Tab` agent cycling.
- **Mouse handling (`src/tui/input/mouse.rs`):** Detect clicks on Activity/Git tab labels and switch tabs without changing unrelated focus or prompt selection behavior.
- **Git data collection (`src/tui/mod.rs` and state/update path):** Run bounded Git commands outside render code, parse `git status --porcelain`, collect selected-file unstaged/staged diffs, and handle non-Git or command-failure states with displayable messages.
- **Rendering helpers (`src/rendering/` and `src/tui/render/`):** Reuse existing diff/plain rendering behavior where practical without introducing provider-visible formatting artifacts.
- **Related ADRs:** [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md) remains the governing TUI display-boundary decision. Create a new ADR only if implementation changes persistence, provider payloads, runtime architecture, or introduces background Git watchers/async behavior.

## UX Notes

- Tab strip should read like compact terminal controls: `[Tab] Activity 12 [Tab] Git 3`, with active tab visually distinct using existing Mission Control theme conventions.
- Activity count should reflect the existing activity tree/run items already visible in the Activity surface. Git count should reflect changed-file count from parsed porcelain status.
- `Tab` switching is a fallback action. Autocomplete and modal handlers keep priority because users already rely on `Tab` there. `Shift-Tab` keeps primary-agent cycling. Simple constraint. Fewer surprises. Crew survives.
- Git tab should show a clear empty message such as `No changed files` for a clean repository.
- For changed files, left side of the Git pane should prioritize file path and status; detail area should show selected-file diff with existing diff styling where possible.
- Non-Git directories or Git command failures should render a bounded, readable message in the Git tab rather than panic or blank the pane.
- No render function should shell out. Render gets data, renders data. Anything else is how terminals become haunted.

## Open Questions

- Should files with both staged and unstaged changes show staged and unstaged diffs in one combined detail view, or use a toggle/section order?
- Which existing scrolling shortcuts should control Git file-list versus diff-detail scrolling when the right column is active?
- Should Git data refresh on every TUI tick, on tab activation, after tool completion, or only after explicit input events?
- What exact Activity count should appear in the tab label: total activity nodes, visible rows, or top-level runs/tools?

## Revision History

- 2026-05-31: Status changed to Completed after implementation review PASS; acceptance criteria checked; Activity/Git right-column tabs, tab/mouse switching, bounded redacted Git collector, tests, docs, and changelog delivered; automated verification passed.
- 2026-05-31: Status changed from Draft to Active after approved plan review; implementation starting for issue #63.
- 2026-05-31: Draft created for issue #63.
