# PRD-0004: Opt-in Mission Control TUI

- **Status:** Completed
- **Date:** 2026-05-15
- **Author:** Magi Metal
- **Related:** [PRD-0001](0001-magi-code-cli-coding-agent-mvp.md), [PRD-0002](0002-immediate-assistant-token-streaming.md), [PRD-0003](0003-visible-tool-call-output.md), [visual output/TUI roadmap](../plans/visual-output-tui-roadmap.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0009](../adr/0009-reusable-terminal-markdown-and-syntax-highlighting.md)
- **Supersedes:** N/A

## Problem Statement

magi-code now has structured output, richer transcript formatting, and line editing, but complex agent runs can still be hard to monitor in a linear shell. Tool calls, nested `parallel_subagents`, failures, and long-running commands need a live, navigable view that preserves the transcript while making execution state visible at a glance.

This feature introduces an opt-in full-screen Mission Control TUI for interactive terminal users who want richer live observability without changing the default classic shell or script-friendly `--print` behavior.

## User Stories

- As a developer running complex agent tasks, I want `magi-code --tui` to show a live Mission Control view so that I can track transcript, tools, subagents, and details in one place.
- As a developer using parallel subagents, I want nested collapsible sections so that I can expand only the workstream or tool call I care about.
- As a developer debugging tool failures, I want a focused details pane with status and recent output so that I can inspect failures without losing transcript context.
- As a developer relying on scripts or logs, I want classic mode and `--print` to remain unchanged unless I explicitly opt into the TUI.
- As a developer running shell commands, I want live bash stdout/stderr streaming called out as the immediate follow-up after the first TUI MVP so that long commands do not feel opaque.

## Scope

### In Scope

- Add an opt-in full-screen TUI activation path, `magi-code --tui`, only for interactive TTY sessions. Users with a local `mc` shell alias can use the same flag through that alias.
- Implement the recommended Mission Control split view MVP:
  - header with session/model/cwd and live status;
  - transcript pane;
  - run tree pane for tools and nested subagents;
  - details pane for the focused node;
  - prompt/status/help area.
- Render rich Unicode by default in TUI mode, including box drawing, status marks, and expand/collapse indicators.
- Support ASCII/plain fallback or refusal-to-launch behavior for constrained terminals where full TUI is not safe.
- Support collapsible/expandable tool calls with stable focus and selection.
- Support nested collapsible `parallel_subagents` sections with live parallel status updates where lifecycle data is available.
- Preserve classic line mode as the default interactive experience.
- Preserve `--print` and non-TTY behavior as plain, script-compatible output.
- Keep TUI lifecycle state display-only: it must not change provider continuation, tool result payloads, or JSONL session semantics.
- Include terminal restoration and safe fallback handling for initialization failure, normal exit, provider errors, and command errors.
- Treat live bash stdout/stderr streaming for tool calls as the next near-term phase immediately after the initial TUI MVP, with requirements documented here but not required for first-pass completion.

### Out of Scope

- Making the TUI the default startup mode.
- Changing provider APIs, tool authorization rules, cwd scoping, or session persistence semantics.
- Persisting TUI layout, focus, scroll, expansion, or styling state into JSONL sessions.
- Implementing live cancellation/rerun of tools or subagents unless separately approved.
- Building full Diff and Sessions tabs in the first MVP; placeholders are acceptable if clearly disabled.
- Adding a broad plugin/theme/layout framework.
- Replacing the existing classic REPL or `--print` paths.
- Requiring live bash stdout/stderr streaming in the initial TUI MVP; it is the immediate follow-up requirement.

## Acceptance Criteria

- [ ] `magi-code --tui` attempts to launch the full-screen TUI only when attached to an interactive TTY.
- [ ] Default interactive mode without `--tui` remains the classic line-oriented shell.
- [ ] `--print`, trailing prompt mode, non-TTY output, and redirected output remain plain and compatible with existing script/log behavior.
- [ ] The TUI displays a Mission Control split view with transcript, run tree, details, prompt/status/help, and session/model/cwd context.
- [ ] Tool calls render as stable run-tree nodes with visible status: running, success, failed, queued/pending, or canceled when observable.
- [ ] Tool nodes can be expanded and collapsed with keyboard controls, and expansion state survives live updates for the same node.
- [ ] `parallel_subagents` renders as an expandable parent with nested subagent rows that can update independently while work is active.
- [ ] The details pane follows the focused node and shows relevant status, elapsed time when available, and recent safe output/summary.
- [ ] Keyboard controls support focus movement, selection movement, expand/collapse, details/help overlay, tab switching if tabs are present, prompt focus, and clean exit.
- [ ] Terminal state is restored after normal exit, initialization failure, provider/tool error, and `/quit` or Ctrl-D exit.
- [ ] JSONL session files contain no TUI-only box drawing, ANSI styling, focus markers, expansion state, or lifecycle display text.
- [ ] Provider-facing tool results and continuation payloads remain raw tool/runtime content, not TUI-rendered content.
- [ ] `NO_COLOR`, non-TTY behavior, and explicit plain/classic modes do not emit TUI control sequences.
- [ ] Automated tests cover the pure TUI state reducer for parent/child relationships, unknown IDs, out-of-order-safe updates, status aggregation, focus, and expansion persistence.
- [ ] Automated tests cover CLI launch gating so TUI mode does not affect classic mode, `--print`, or non-TTY paths.
- [ ] Manual TTY verification confirms launch, rendering, keyboard interaction, clean exit, and terminal restoration.
- [ ] Follow-up implementation scope is documented for live bash stdout/stderr streaming: running bash tools should stream stdout/stderr into the focused details/output view promptly while preserving final tool results and session/provider semantics.

## Technical Surface

- **CLI entrypoint (`src/cli/mod.rs`):** Add `--tui` opt-in routing, TTY checks, and preservation of classic/print paths.
- **Interactive shell (`src/shell/mod.rs`):** Integrate or delegate prompt handling for TUI mode without replacing deterministic classic shell tests.
- **Output/rendering (`src/output.rs`, `src/tool_display.rs`):** Add or consume display-only lifecycle events for tool/subagent start, progress, finish, and cancellation where available.
- **Agent runtime (`src/agent/mod.rs`):** Emit display lifecycle events without changing provider continuation, tool dispatch semantics, or session event payloads.
- **Subagent runtime (`src/subagents/mod.rs`):** Surface parent/child lifecycle updates for `parallel_subagents` without changing configured nesting or child-session semantics.
- **TUI module (`src/tui/*`):** Add isolated ratatui state reducer, renderer, input handling, and terminal lifecycle management.
- **Dependencies (`Cargo.toml`):** Add `ratatui` and a terminal backend such as `crossterm` only for the TUI phase, with version/license/default-feature justification during implementation.
- **Documentation:** Update README/user-facing usage after implementation to document `--tui`, classic fallback, and the follow-up live bash streaming behavior.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md); [ADR-0009: Reusable Terminal Markdown and Syntax Highlighting](../adr/0009-reusable-terminal-markdown-and-syntax-highlighting.md).

## UX Notes

- Preferred layout is the roadmap's Option A: Mission Control Split View.
- Rich TUI default uses Unicode borders and symbols: `● running`, `✓ success`, `✗ failed`, `◌ queued`, `⊘ canceled`, `▸ collapsed`, `▾ expanded`.
- ASCII fallback may use `RUN`, `OK`, `FAIL`, `WAIT`, `CANCEL`, `>`, and `v` where Unicode is unsafe.
- Transcript remains the narrative source of truth; run tree and details provide progressive disclosure, not a replacement for the assistant conversation.
- Details pane should favor concise status and safe recent output over dumping unlimited logs.
- First MVP may show Diff/Sessions tabs as disabled placeholders or omit them; if shown, they must be visibly unavailable.
- Help must be discoverable with `?` or a status hint.
- Live bash stdout/stderr streaming should be designed as the first post-MVP enhancement so long-running commands show incremental output in the relevant details/output pane.

## Open Questions

- Should the first TUI MVP show disabled Diff/Sessions tabs, or omit them until implemented?
- Should live cancellation of running tools/subagents remain out of scope until a separate runtime cancellation design is approved?
- Should the TUI refuse launch on constrained terminals, or launch with an ASCII-only degraded layout?
- What exact redaction/truncation policy should live bash stdout/stderr streaming use for very large or sensitive output?

## Revision History

- 2026-05-15: Status changed to Completed after Phase 4 Mission Control TUI MVP implementation and execution review PASS; delivered opt-in TUI launch path, Mission Control MVP surfaces, lifecycle/state handling, and automated verification. Caveats preserved: manual real-TTY validation was not possible in the API environment, and live bash stdout/stderr streaming remains the immediate follow-up rather than completed scope.
- 2026-05-15: Status changed to Active; implementation started after Phase 4 plan review passed.
- 2026-05-15: Draft created
