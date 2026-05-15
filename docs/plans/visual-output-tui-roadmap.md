# Visual Output and TUI Roadmap Implementation Plan

## Objective

Implement cleaner structured agent output for `magi-code` in small, reviewable phases. Each phase must be independently useful, preserve existing plain/print behavior, and end with a user checkpoint before implementation continues.

Target UX after the incremental rich-output phases:

```text
magi-code · session abc123 · model gpt-5.5 · cwd /repo

You
  Fix failing parser test.

Assistant
  I’ll inspect failure, patch parser, then verify.

Tool
  ✗ bash cargo test parser_tests
    exit 101 · 4.3s · 214 lines
    failed: parses_nested_blocks

Tool
  ✓ edit src/parser.rs
    changed 1 file · +8 -2

Diff
  src/parser.rs +8 -2

Tool
  ✓ bash cargo test parser_tests
    exit 0 · 6.1s

Assistant
  Fixed parser delimiter handling. Verification passed.
```

## Grounding Evidence

- `src/agent.rs`
  - Defines `AgentOutputSink` with `assistant_delta` and `tool_block`.
  - Executes tools after provider `ToolCall` events, records JSONL session events, preserves raw `ProviderToolResult.output`, and formats visible tool output via `format_tool_block`.
  - `AgentRunOutput.tool_results` already preserves raw tool results.
- `src/tool_display.rs`
  - Contains a pure plain-text tool-block formatter with tool-specific metadata and tests.
  - Current format is useful but not yet a structured transcript/rendering model.
- `src/cli/mod.rs`
  - Selects print mode versus interactive shell mode.
  - `CliOutputSink` writes assistant deltas/tool blocks to stdout and handles line hygiene.
  - `run_provider_once_streaming` is the shared provider/tool entrypoint used by print and interactive flows.
- `src/shell.rs`
  - Implements a line-oriented REPL with `BufRead`/`Write`, basic prompt handling, slash commands, and session/model state.
- `src/sessions/mod.rs` and `src/context/mod.rs`
  - Session continuity depends on JSONL event semantics; UI-only text must not be written into provider/session context.
- `Cargo.toml`
  - Existing dependencies are boring CLI/runtime crates only. New UI dependencies must be phase-gated and justified.
- `tests/foundation.rs` and module tests
  - Existing tests cover public API, config/session behavior, prompt handling, streaming, and tool output seams.

## Non-Negotiable Constraints

- Preserve `--print` / plain stdout behavior and no-duplicate-final-output semantics.
- Preserve TTY and `NO_COLOR` expectations: no color/control sequences in non-TTY, `NO_COLOR`, or explicit plain mode.
- Preserve JSONL session semantics. Display-only labels, wrapping, colors, transcript headers, and future TUI state must not pollute sessions or provider continuation.
- Preserve current two binaries (`mc`, `magi-code`) and their shared `src/cli/mod.rs` entrypoint.
- Prefer Rust-safe, boring, testable design. No `unsafe`; no broad refactors.
- Add dependencies only in the phase that needs them, with justification.
- Stop after each phase for user review before continuing.
- Future PRD/ADR may be warranted before the full ratatui phase, but do not require PRD/ADR for the early implementation phases.

## Phase 1 — Structured Events and Rendering Layer

### Scope

Introduce a small display-domain event model between agent execution and terminal rendering. Keep current visual output effectively unchanged while replacing ad-hoc string blocks as the internal display boundary.

### What

- Add a minimal structured UI event model, likely in a new `src/output.rs` or `src/render.rs` module:
  - `OutputEvent::SessionHeader { session_id, model, cwd }`
  - `OutputEvent::UserPrompt { text }`
  - `OutputEvent::AssistantDelta { text }`
  - `OutputEvent::ToolResult { call, result, summary }` or an owned display-safe equivalent
  - optional `OutputEvent::Diagnostic { level, message }`
- Add a renderer trait separate from session/provider state, for example:
  - `trait OutputRenderer { fn render(&mut self, event: &OutputEvent) -> anyhow::Result<()>; fn finish(&mut self) -> anyhow::Result<()>; }`
- Adapt existing `AgentOutputSink` usage so `assistant_delta` and `tool_block` can be bridged through structured events without changing provider continuation.
- Keep `src/tool_display.rs` as the first plain renderer backend or move its formatting logic behind the renderer with minimal churn.
- Add deterministic formatting helpers for tool summaries needed later:
  - status mark (`✓` / `✗`) for rich mode data, with ASCII fallback available.
  - tool label (`bash cargo test parser_tests`, `edit src/parser.rs`, etc.).
  - compact metadata extraction from current `ToolCall`/`ToolResult`.
- Do not add colors, line editing, or ratatui yet.

### Concrete files

- `src/agent.rs`
- `src/tool_display.rs`
- new `src/output.rs` or `src/render.rs`
- `src/lib.rs` if the new module must be exported internally/publicly
- `src/cli/mod.rs`
- `Cargo.toml` only if module wiring somehow requires feature metadata; no dependency additions expected

### Acceptance criteria

- Existing print and interactive output remains functionally equivalent to today, including visible tool blocks.
- Provider-facing `ProviderToolResult.output` remains raw tool content and never contains display formatting.
- JSONL session events remain unchanged in type, order, and payload intent for assistant chunks, tool calls, tool results, diagnostics, and assistant output.
- Structured output events can be unit-tested without a terminal.
- Tool summary extraction is deterministic and has tests for at least `bash`, `edit`, `read`, and unknown tools.
- No new external dependencies.

### Guardrails

- Do not change provider request construction or session context compaction.
- Do not alter `ToolRuntime::dispatch` behavior.
- Do not emit rich symbols unless the renderer can fall back to plain ASCII later.
- Do not make the event model a general application framework. Small structs/enums only.

### Verification commands

- `cargo test tool_display`
- `cargo test output` or the exact module-test filter chosen for the new renderer/event module
- `cargo test cli::tests::print_mode_streams_without_duplicate_final_output`
- `cargo test agent::tests::streaming_tool_turn_preserves_session_event_order`
- `cargo fmt --check`

### User checkpoint deliverables

- Short demo transcript from tests or a local scripted run showing output is unchanged or only minimally changed.
- Summary of the new event/rendering API and why it does not affect JSONL/provider semantics.
- Explicit ask: approve moving to rich transcript formatting, or request event/API adjustments first.

### Risks

- Over-abstracting before the UI needs it.
- Accidentally making display events borrow data with lifetimes that complicate streaming.
- Duplicating formatting between `tool_display.rs` and the new renderer.

### Rollback / fallback

- Keep `AgentOutputSink` source-compatible.
- If the event model creates churn, retain `format_tool_block` as the only renderer and add only a narrow `ToolDisplaySummary` helper.

### Dependencies

- Depends on current `AgentOutputSink` and `format_tool_block` seams.
- No new crates.

## Phase 2 — Rich Transcript Output for Interactive TTY

### Scope

Render a cleaner transcript in the line-oriented interactive shell while preserving print/plain mode. This phase should produce the target block style for normal TTY interactive use, without full-screen TUI behavior.

### What

- Add terminal capability/style detection:
  - TTY check for stdout.
  - `NO_COLOR` support.
  - explicit plain fallback for non-TTY/captured output.
- Add a rich transcript renderer that uses the Phase 1 event model:
  - header: `magi-code · session <id> · model <model> · cwd <cwd>`.
  - role sections: `You`, `Assistant`, `Tool`, `Diff`.
  - indented assistant text and tool summaries.
  - success/failure marks with ASCII fallback (`OK` / `FAIL` or `+` / `x`) when needed.
- Convert interactive shell prompt handling so each submitted prompt emits a `You` section before the agent run.
- Render assistant deltas under one `Assistant` section per turn instead of raw unlabelled streaming text.
- Render tool results as compact summaries first, with enough metadata to understand success/failure:
  - `bash`: command, exit code, elapsed time if available, output line count if available, and failed test/error hint when safely derivable from current content.
  - `edit`/`write`: changed file count and diffstat if metadata supports it; otherwise path and edit/write status.
  - `read`/`ffgrep`: path/pattern and result size summary.
- Add a `Diff` section only when data exists. If current edit/write metadata cannot support diffstat safely, leave this as a small internal hook and do not fake values.
- Keep `--print` defaulting to current plain/plain-ish output unless the user later requests rich print output.

### Concrete files

- `src/cli/mod.rs`
- `src/shell.rs`
- `src/tool_display.rs`
- Phase 1 output/render module (`src/output.rs` or `src/render.rs`)
- `src/tools/mod.rs` only if existing metadata already supports safe summary improvements; avoid changing tool behavior unless needed
- `Cargo.toml` only if a tiny terminal detection/style crate is justified

### Acceptance criteria

- Interactive TTY mode displays session/model/cwd header once at startup or first turn.
- Each user prompt is shown under `You` exactly once.
- Assistant streaming appears under `Assistant`, remains live, and is not duplicated at turn end.
- Each tool execution appears under `Tool` exactly once and in runtime order.
- Failed tools are visually distinct from successful tools in rich mode and plain fallback.
- `--print` output remains compatible with existing tests and does not unexpectedly add transcript headers.
- Non-TTY or `NO_COLOR` output contains no ANSI escape codes.
- Sessions JSONL contains no `You`, `Assistant`, `Tool`, `Diff`, ANSI, box drawing, or indentation-only UI text beyond existing raw event payloads.

### Guardrails

- Do not require a full-screen alternate screen.
- Do not introduce async runtime or terminal UI framework in this phase.
- Do not parse arbitrary command output aggressively; derive only safe summaries.
- Do not make rich rendering mandatory for scripts.

### Verification commands

- `cargo test shell::tests`
- `cargo test cli::tests`
- `cargo test tool_display`
- targeted new renderer tests for TTY/rich, non-TTY/plain, and `NO_COLOR`
- `cargo test --test foundation`
- `cargo fmt --check`

### User checkpoint deliverables

- Before/after transcript examples for:
  - text-only prompt.
  - prompt with successful tool.
  - prompt with failing `bash` tool.
- Note any metadata gaps, especially whether real diffstat is available yet.
- Explicit ask: approve prompt UX/line editor phase, adjust transcript style, or keep it plain.

### Risks

- ANSI/color behavior causing flaky tests or bad redirected output.
- Rich labels interfering with live assistant token readability.
- Trying to infer too much from tool output.

### Rollback / fallback

- Gate rich renderer behind TTY detection and keep existing plain renderer as default fallback.
- If style detection is problematic, ship structural labels without color first.

### Dependencies

- Depends on Phase 1 structured renderer.
- Dependency additions are optional. If added, prefer a small maintained crate such as `anstyle`/`anstream` for color policy; otherwise use manual ANSI-free rendering first.

## Phase 3 — Prompt UX and Line Editor

### Scope

Improve the interactive prompt experience without entering full-screen TUI. Add line editing/history only for interactive TTY sessions and preserve the existing `BufRead` REPL test path.

### What

- Introduce a line-reader abstraction around `src/shell.rs`:
  - current `BufRead` implementation remains for tests and non-TTY fallback.
  - TTY implementation can use a line editor if justified.
- Add history for submitted prompts and slash commands if supported by the chosen crate.
- Improve prompt rendering around live assistant/tool output:
  - no stale `> ` prompts after streaming.
  - clear turn boundaries.
  - graceful Ctrl-D/Ctrl-C behavior.
- Consider slash-command completion/help only if the selected crate makes it simple.
- Keep command parsing in `handle_line` unchanged unless tests prove a narrow improvement is needed.

### Concrete files

- `src/shell.rs`
- `src/cli/mod.rs`
- `src/commands/mod.rs` if completion metadata needs command list access
- `Cargo.toml` if adding a line editor
- possibly `tests/foundation.rs` for integration coverage of fallback behavior

### Acceptance criteria

- Non-TTY and tests still use deterministic `BufRead`/`Write` behavior.
- TTY interactive mode supports basic line editing: left/right movement, backspace, history up/down.
- `/quit`, `/model`, `/session`, `/new`, `/resume`, `/compact`, `/login`, `/logout`, and `/skill:*` behavior remains unchanged.
- Submitted prompt appears once under `You`; assistant/tool output remains in rich transcript format from Phase 2.
- Ctrl-D exits cleanly without corrupting the session file.
- Ctrl-C behavior is defined and tested where feasible: either clears current line or exits cleanly.
- `--print` mode is unaffected and does not pull line-editor behavior.

### Guardrails

- Do not replace the whole shell architecture.
- Do not make tests depend on real terminal input.
- Do not add shell command execution or multiline editing unless separately approved.
- Do not persist prompt history with secrets unless the behavior is documented and can be disabled; default to in-memory history if uncertain.

### Verification commands

- `cargo test shell::tests`
- `cargo test cli::tests`
- `cargo test --test foundation`
- manual TTY checks:
  - start `mc` or `magi-code` interactively.
  - verify history arrows and editing.
  - verify `/quit` and Ctrl-D.
  - verify `NO_COLOR=1 mc` still renders without ANSI.
- `cargo fmt --check`
- `cargo clippy --all-targets --all-features`

### User checkpoint deliverables

- Short terminal demo notes for editing/history behavior.
- Any dependency chosen and why.
- Explicit ask: approve optional full TUI exploration, or stop at enhanced transcript shell.

### Risks

- Line editor crate introduces terminal-specific edge cases.
- Prompt history may accidentally retain sensitive text.
- Ctrl-C semantics can conflict with long-running provider/tool operations.

### Rollback / fallback

- Keep `run_repl<R: BufRead, W: Write>` path as stable fallback.
- Feature-gate or TTY-gate the line editor so disabling it returns to Phase 2 behavior.

### Dependencies

- Depends on Phase 2 renderer stability.
- If adding a dependency, justify one small line editor crate. Candidate class: `rustyline` or `reedline`; choose based on maintenance, minimal defaults, license, and simple synchronous API. Do not add ratatui here.

## Phase 4 — Optional Full Ratatui TUI

### Scope

Explore and optionally implement an opt-in full-screen terminal UI after the structured renderer and prompt UX are stable. This phase should use ratatui's native strengths rather than imitating a flat text transcript: split panes, tabs, trees/lists, gauges, styled spans, popups, scroll areas, focus states, and live status updates. Unicode box drawing and symbols are the rich default; ASCII is only a fallback for constrained terminals, `NO_COLOR`, non-TTY output, or explicit plain mode.

The first Phase 4 checkpoint is approval of the layout and interaction model. Do not implement the TUI until the user approves one option or requests a revised option.

### Event Model Gap to Resolve First

Current evidence suggests the implemented output surface is still result-oriented: `OutputEvent::SessionHeader`, `UserPrompt`, `AssistantDelta`, and `ToolResult`; `src/agent.rs` emits tool events after dispatch; `src/subagents/mod.rs` runs parallel subagents and returns a final `parallel_subagents` result. Live expandable/collapsible tool rows and nested live subagent rows require lifecycle events, not only final results.

#### What

- Extend the display-domain event model in `src/output.rs` before wiring ratatui:
  - `ToolStarted { id, name, label, parent_id }`
  - `ToolProgress { id, line/status/metadata }`
  - `ToolFinished { id, result, summary }`
  - `SubagentBatchStarted { id, total, concurrency }`
  - `SubagentStarted { id, parent_id, agent, intent, cwd }`
  - `SubagentDelta { id, text/status }`
  - `SubagentFinished { id, status, changed_files, summary }`
  - `ToolCanceled` / `SubagentCanceled` if cancellation becomes observable.
- Add a pure TUI view-model reducer, likely in `src/tui/state.rs`, that turns lifecycle events into a tree of transcript nodes with stable IDs, focus state, expansion state, status, elapsed time, and scroll offsets.
- Keep final `ToolResult` rendering for plain/rich transcript fallback. Lifecycle events are display-only and must not alter provider continuation or JSONL session semantics.

#### References

- `src/output.rs`
- `src/agent.rs`
- `src/subagents/mod.rs`
- new `src/tui/state.rs`
- `src/tool_display.rs`

#### Acceptance criteria

- Running tools appear immediately as `running`, update while work is active, and transition to `success`, `failed`, or `canceled` without duplicate final rows.
- `parallel_subagents` appears as one expandable parent tool with nested subagent rows that update independently while worker threads run.
- Plain transcript and `--print` can ignore lifecycle events and still render final tool results exactly once.
- JSONL sessions and provider tool-result payloads contain no UI-only lifecycle text, box drawing, colors, focus markers, or expansion state.
- View-model reducer tests cover out-of-order safe updates, unknown IDs, parent/child relationships, expanded/collapsed persistence, and final status aggregation.

#### Guardrails

- Do not add a general app framework. Keep events and reducer data small and serially testable.
- Do not expose secrets in progress lines; redact arguments/output consistently with existing tool display behavior.
- Do not rewrite provider/tool execution around async unless a separate design is approved. Threaded or channel-based UI updates are acceptable if isolated.
- Do not make subagent nesting deeper than the current configured limit unless separately approved.

#### Verification

- `cargo test output`
- `cargo test tui::state` or the exact reducer module filter
- `cargo test subagents`
- `cargo test cli::tests`
- `cargo fmt --check`

### Layout Options for Approval

#### Option A — Mission Control Split View (recommended)

Best fit for an agent tool: transcript remains primary, execution state is always visible, and details are one keystroke away without drowning the prompt.

```text
╭─ magi-code ─ session abc123 ─ gpt-5.5 ─ /repo ───────────────────── 14:32:09 ╮
│ Tabs:  [1 Transcript]  2 Tools  3 Diff  4 Sessions       Mode: TUI  ● live   │
├──────────────────────────────────────┬───────────────────────────────────────┤
│ Transcript                           │ Run tree                              │
│                                      │ ▾ ● parallel_subagents  2/4 running   │
│ You                                  │   ▾ ● g1 rust-dev     cargo tests     │
│   Fix failing parser test.           │     ▸ ● bash cargo test parser  00:12 │
│                                      │     ▾ ◌ edit src/parser.rs            │
│ Assistant                            │       + pending diff                  │
│   I’ll inspect, patch, then verify.  │   ▸ ● g2 docs-agent    update plan    │
│                                      │   ▸ ✓ g3 reviewer      complete 01:04 │
│ Tool ▾ ● bash cargo test parser      │   ▸ ✗ g4 auditor       failed  00:38 │
│   running · 128 lines · 00:12        │                                       │
│   test parser::nested ... FAILED     │ Focus: g1 / bash cargo test parser    │
│                                      │ Press Enter to expand, d for details  │
├──────────────────────────────────────┴───────────────────────────────────────┤
│ Details: bash cargo test parser_tests                                        │
│ ▓▓▓▓▓▓▓░░░ running 00:12 · last output: parses_nested_blocks FAILED          │
│ stdout/stderr preview                                                        │
│   thread 'parser::nested' panicked at src/parser.rs:88                       │
├──────────────────────────────────────────────────────────────────────────────┤
│ > Ask follow-up or type /quit                                      Ctrl-h help│
╰──────────────────────────────────────────────────────────────────────────────╯
```

- Status marks: `● running`, `✓ success`, `✗ failed`, `◌ queued/pending`, `⊘ canceled`. ASCII fallback: `RUN`, `OK`, `FAIL`, `WAIT`, `CANCEL`.
- Ratatui widgets: vertical/horizontal `Layout`, `Tabs`, `Paragraph` transcript, `List` or `Tree`-style custom list for run tree, `Gauge`, detail `Paragraph`, prompt editor area, optional `Clear` + bordered popup.
- Expansion model: `▸` collapsed, `▾` expanded. Tool output preview is hidden when collapsed; subagents can be expanded inside the parent `parallel_subagents` tool.
- Live behavior: tool/subagent rows update in place as lifecycle events arrive; transcript scrollback receives compact milestones; details pane follows the focused row unless pinned.
- Keyboard:
  - `Tab` / `Shift-Tab`: cycle focus across transcript, run tree, details, prompt.
  - `↑`/`↓` or `j`/`k`: move selection in focused list.
  - `Enter` or `Space`: expand/collapse selected tool or subagent.
  - `a`: expand/collapse all under selected node.
  - `d`: open details popup for selected node.
  - `[` / `]`: previous/next tab.
  - `/`: focus prompt or command palette.
  - `Esc`: close popup, unpin details, or return focus to prompt.
  - `Ctrl-c`: cancel current input first; cancellation of running provider/tools requires separate approval if not already supported.
- MVP containment: implement Transcript + Run tree + Details + Prompt first; Diff and Sessions tabs can exist as disabled placeholders or be deferred.

#### Option B — Timeline First with Inline Expanders

Best if the user wants a readable story of the run with all live controls in one scrollable lane. Lower layout complexity, but parallel subagents are less glanceable than in Option A.

```text
╭─ magi-code · live transcript ────────────────────────────────────────────────╮
│ You                                                                          │
│   Fix parser and update docs.                                                │
│                                                                              │
│ Assistant                                                                    │
│   I’ll split this into parallel work.                                        │
│                                                                              │
│ ▾ ● Tool parallel_subagents · 2/3 running · elapsed 00:42                    │
│   ▾ ● g1 rust-dev · Fix parser                                               │
│     ▾ ● bash cargo test parser_tests                                         │
│       ├─ elapsed 00:12 · 128 lines                                           │
│       └─ latest: test parser::nested ... FAILED                              │
│     ▸ ◌ edit src/parser.rs                                                   │
│   ▸ ● g2 docs-agent · Update docs                                            │
│   ▸ ✓ g3 review · Complete · no changes                                      │
│                                                                              │
│ Assistant                                                                    │
│   Parser fix is still running.                                               │
├──────────────────────────────────────────────────────────────────────────────┤
│ Focus: parallel_subagents  Enter expand/collapse  d details  ? help          │
├──────────────────────────────────────────────────────────────────────────────┤
│ >                                                                            │
╰──────────────────────────────────────────────────────────────────────────────╯
```

- Ratatui widgets: one scrollable transcript `Paragraph`/custom line buffer, inline tree rows, sticky status/help bar, prompt editor.
- Expansion model: tree state lives in transcript nodes; collapsing a parent removes child rows from the visible scroll calculation.
- Live behavior: visible rows are patched in place where possible; if the selected row moves due to updates, focus follows stable node ID.
- Keyboard: same core keys as Option A, with fewer focus targets. `Home`/`End` and `PgUp`/`PgDn` become more important.
- MVP containment: easiest first TUI because it avoids multi-pane resizing, but details/diff inspection requires popups more often.

#### Option C — Workbench Tabs with Dedicated Tools Tree

Best if the workflow is tool-heavy and the user wants a denser control surface. More powerful, but easier to overbuild for Phase 4 MVP.

```text
╭─ magi-code workbench ────────────────────────────────────────────────────────╮
│ [Transcript] [Tools*] [Subagents*] [Diff] [Logs]          abc123 · gpt-5.5   │
├──────────────────────────────────────────────────────────────────────────────┤
│ Tools                                                                        │
│ Filter: all  Sort: runtime  Running: 3  Failed: 1                            │
│                                                                              │
│ ▾ ● parallel_subagents                                            00:42      │
│   ▾ ● g1 rust-dev                                                   00:31    │
│     ▸ ✓ read src/parser.rs                                      214 lines    │
│     ▾ ✗ bash cargo test parser_tests                            exit 101    │
│       stderr preview: parses_nested_blocks FAILED                           │
│   ▸ ● g2 docs-agent                                                 00:27    │
│   ▸ ⊘ g3 auditor                                                   canceled  │
│ ▸ ✓ read Cargo.toml                                                 00:01    │
│ ▸ ◌ edit src/parser.rs                                              queued   │
├──────────────────────────────────────────────────────────────────────────────┤
│ Preview: selected node · press d for full popup · press t for transcript     │
├──────────────────────────────────────────────────────────────────────────────┤
│ >                                                                            │
╰──────────────────────────────────────────────────────────────────────────────╯
```

- Ratatui widgets: `Tabs`, tree/list view, filter input, preview pane, popup detail viewer.
- Expansion model: Tools and Subagents tabs share the same tree state with different filters.
- Live behavior: badges in tab titles (`Tools*`, `Subagents*`) indicate unseen updates outside the active tab.
- Keyboard: adds `f` filter, `s` sort, `t` jump to transcript reference, and `r` rerun only if rerun is separately implemented later.
- MVP containment: defer filter/sort/rerun for first release unless user explicitly chooses this denser workbench.

### Recommended Direction

Choose Option A: Mission Control Split View.

Why: it uses ratatui's full value without turning the MVP into a dashboard vanity project. The transcript preserves trust and narrative context; the run tree gives live control over parallel tools and nested subagents; the details pane provides progressive disclosure. It also maps cleanly to the likely implementation model: lifecycle events feed a tree reducer, and ratatui renders three bounded regions from that state.

### Phase 4 Implementation Tasks After Layout Approval

#### Task 4.1 — TUI dependency and launch boundary

- What: Add opt-in TUI launch plumbing behind `--tui` and terminal capability checks.
- References: `Cargo.toml`, `src/cli/mod.rs`, `src/shell.rs`, new `src/tui/mod.rs`.
- Acceptance criteria: `mc --tui` attempts full-screen TUI only on TTY; `--print`, non-TTY, tests, and default interactive mode preserve current behavior; terminal restores on normal exit and initialization failure.
- Guardrails: do not make TUI default; do not remove classic line mode; do not emit ANSI/control sequences in plain output.
- Verification: `cargo test cli::tests`; `cargo test shell::tests`; manual `mc --print "hello"`; manual `mc --tui` open/quit/restore.

#### Task 4.2 — Lifecycle events and live run tree state

- What: Add display-only lifecycle events and a pure reducer for transcript/tool/subagent tree state.
- References: `src/output.rs`, `src/agent.rs`, `src/subagents/mod.rs`, `src/tool_display.rs`, new `src/tui/state.rs`.
- Acceptance criteria: tools and subagents transition through queued/running/success/failed/canceled states; nested subagents are children of the `parallel_subagents` call; expansion state survives live updates; final result rows are not duplicated.
- Guardrails: do not alter JSONL/provider semantics; redact secrets; do not introduce deeper subagent nesting; do not require async runtime.
- Verification: `cargo test output`; `cargo test tui::state`; `cargo test subagents`; `cargo test agent::tests::streaming_tool_turn_preserves_session_event_order`.

#### Task 4.3 — Ratatui renderer for approved layout

- What: Implement the approved layout, starting with Option A unless user chooses otherwise: header, tabs, transcript pane, run tree pane, details pane, prompt area, status/help bar.
- References: new `src/tui/mod.rs`, `src/tui/state.rs`, `src/tui/render.rs`, `src/cli/mod.rs`.
- Acceptance criteria: expanded/collapsed tools render with `▸`/`▾`; focused node is visibly distinct; running rows update live; details pane tracks selected node; prompt remains usable while output updates; ASCII/plain fallback remains outside TUI path.
- Guardrails: avoid brittle golden terminal snapshots; avoid complex diff editor; keep disabled tabs visibly disabled if not implemented.
- Verification: `cargo test tui`; manual TTY scenario with successful tool, failing tool, and parallel subagents.

#### Task 4.4 — Keyboard interaction and help overlay

- What: Implement focus movement, expand/collapse, navigation, details popup, tab switching, help overlay, and clean exit behavior.
- References: `src/tui/mod.rs`, `src/tui/input.rs`, `src/tui/state.rs`.
- Acceptance criteria: documented keys work; `?` shows concise help; `Esc` unwinds popups/focus safely; Ctrl-D or `/quit` exits and restores terminal; Ctrl-C behavior is explicit and safe.
- Guardrails: do not implement rerun/cancel unless cancellation semantics are separately approved; do not persist prompt history containing secrets by default.
- Verification: `cargo test tui::input`; manual keyboard checklist in a real TTY.

#### Task 4.5 — Fallback and compatibility verification

- What: Prove Phase 4 did not regress classic line mode, `--print`, sessions, or non-TTY behavior.
- References: `src/cli/mod.rs`, `src/shell.rs`, `src/output.rs`, `src/sessions/mod.rs`.
- Acceptance criteria: no UI-only text in JSONL; `--print` remains plain; `NO_COLOR` respected outside TUI; terminal restored after provider errors; line-mode tests still pass.
- Guardrails: do not hide failures with broad error swallowing; do not claim browser-style visual verification without real TTY evidence.
- Verification: `cargo test`; `cargo clippy --all-targets --all-features`; `cargo fmt --check`; manual non-TTY redirection check; inspect a session JSONL after a TUI run.

### User Checkpoint Questions Before Implementation

1. Approve Option A as the Phase 4 target layout, or choose Option B/C?
2. Should the first TUI MVP show disabled tabs for future Diff/Sessions, or omit them until implemented?
3. Is live cancellation of running tools/subagents required in Phase 4, or should it remain out of scope until the event/runtime cancellation model is designed?
4. Should `--tui` be the only activation path initially, with classic line mode remaining the default?

### Risks

- Live nested collapsibles require lifecycle events, which expands Phase 4 beyond a renderer-only task.
- Full-screen TUI can consume disproportionate maintenance for an MVP.
- Terminal restoration bugs are user-hostile.
- Parallel worker updates can race with rendering unless the TUI owns a clear event channel and reducer boundary.
- Capturing live subagent deltas may require additional sink plumbing inside `src/subagents/mod.rs`.

### Rollback / fallback

- Keep TUI isolated behind a CLI flag and module boundary.
- If TUI proves unstable, remove the flag/module without affecting Phases 1–3.
- Always retain line mode as the supported fallback.
- Keep final-result `ToolResult` rendering as the compatibility path if lifecycle updates are disabled.

### Dependencies

- Depends on Phases 1–3.
- Add `ratatui` plus a terminal backend such as `crossterm` only in this phase. Justify versions, default features, license, and binary impact.
- Avoid an async runtime unless a separate event-loop design proves it necessary.

## Cross-Phase Test Strategy

- Unit-test pure formatting, summary extraction, and render-policy logic.
- Keep existing `BufRead`/`Write` REPL tests deterministic.
- Add integration-style CLI tests only where they can avoid real provider/network calls.
- Use scripted providers already present in `src/cli/mod.rs` tests for streaming/tool scenarios.
- Treat JSONL session files as invariants: inspect events after rich output to confirm no UI-only transcript text was persisted.

## Implementation Sequencing Rule

After each phase:

1. Run the phase verification commands.
2. Capture a short before/after transcript or behavior note.
3. Report what changed, what remains plain/fallback, and any metadata/dependency gaps.
4. Wait for user review and approval before starting the next phase.

## Key Assumptions

- The existing `AgentOutputSink` seam is sufficient to introduce structured output without changing provider semantics.
- Early value comes from rich line-mode transcript output; full ratatui should remain optional.
- Current tool metadata is enough for useful summaries, but exact diffstat may require a later tool metadata enhancement.
- The user prefers review checkpoints and incremental UX improvement over a large UI rewrite.

## Open Risks / Unknowns

- Exact elapsed-time and line-count metadata availability for every tool result is not confirmed from the inspected files.
- Terminal color policy may need a small crate if manual TTY/`NO_COLOR` handling becomes messy.
- Best line-editor dependency should be chosen during Phase 3 after checking maintenance/license/default features.
- Full TUI may deserve a PRD/ADR before implementation because it affects dependencies, terminal lifecycle, and UX scope.
