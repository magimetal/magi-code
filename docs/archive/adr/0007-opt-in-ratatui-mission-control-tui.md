# ADR-0007: Opt-in Ratatui Mission Control TUI

- **Status:** Accepted
- **Date:** 2026-05-15
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0004](../prd/0004-opt-in-mission-control-tui.md); [PRD-0062](../prd/0062-real-time-message-steering-mission-control-tui.md); [PRD-0063](../prd/0063-mission-control-immediate-render-speed.md); [Mission Control TUI Implementation Plan](../plans/mission-control-tui-implementation-plan.md); [Visual Output and TUI Roadmap Implementation Plan](../plans/visual-output-tui-roadmap.md)
- **Supersedes:** None

## Context

`magi-code` has completed the foundational terminal-output phases for structured output, rich transcript rendering, and line editing. [PRD-0004](../prd/0004-opt-in-mission-control-tui.md) defines the Phase 4 product scope: an optional full-screen terminal UI for live agent work with a rich Mission Control view, transcript, activity tree, details pane, prompt, keyboard navigation, and nested tool/subagent status.

This change crosses the ADR trigger threshold because it introduces new terminal UI dependencies, a new TUI subsystem boundary, a display-only lifecycle event model, and an event channel between blocking agent/tool execution and rendering. It must preserve existing CLI behavior: default classic line mode, `--print`, non-TTY output, JSONL session semantics, and provider/tool execution architecture.

The TUI is explicitly an opt-in interface for interactive terminals. It is not the provider state, not the session persistence model, and not a replacement for the plain renderer.

## Decision Drivers

- Provide a live, inspectable view of running tools and nested subagents without losing the transcript narrative.
- Preserve script compatibility and deterministic plain output for `--print`, non-TTY use, and classic line mode.
- Keep provider and tool execution blocking/synchronous for the first TUI pass; avoid a broad Tokio/async-runtime rewrite.
- Prevent UI-only lifecycle, box drawing, focus, expansion state, and progress text from entering JSONL sessions or provider continuation.
- Add only justified terminal UI dependencies and isolate them behind an opt-in launch boundary.
- Keep live state testable through pure reducer/state tests rather than brittle golden terminal snapshots.
- Support live bash stdout/stderr streaming as an immediate follow-up after the TUI MVP.

## Options Considered

### Option A: Opt-in ratatui/crossterm Mission Control TUI with lifecycle events

- Pros: Uses maintained Rust terminal UI crates; supports split panes, trees/lists, details, gauges, popups, focus, and keyboard handling; keeps rich UI isolated behind `--tui`; maps cleanly to a display-only event/reducer architecture.
- Cons: Adds UI dependencies and terminal lifecycle risk; requires careful terminal restoration and event-channel boundaries.

### Option B: Continue only with rich line-mode transcript output

- Pros: Lowest dependency and maintenance cost; preserves simple stdout behavior; avoids alternate-screen terminal risks.
- Cons: Does not provide a good live view for parallel tools/subagents; collapsible nested activity and focused details are awkward in a flat transcript.

### Option C: Rewrite runtime around an async event loop before TUI

- Pros: Could eventually make provider, tool, process output, cancellation, and UI updates more uniform.
- Cons: Large architectural rewrite before the UI need is proven; higher regression risk; not required for an MVP TUI because blocking work can publish display events over a bounded channel.

### Option D: Build a custom terminal UI with manual ANSI/crossterm only

- Pros: One fewer high-level UI abstraction; maximum control over drawing.
- Cons: Reimplements layout, widgets, focus, scrolling, and rendering primitives; higher bug surface for less value.

## Decision

Chosen: **Opt-in ratatui/crossterm Mission Control TUI with lifecycle events**.

Rationale: Phase 4 should use ratatui for the user-facing full-screen UI and crossterm for terminal backend/input/lifecycle handling, but only behind an explicit `--tui` path. The default interactive shell, `--print`, non-TTY behavior, and plain/rich transcript fallback remain supported.

The TUI architecture will use a display-only activity event model with stable IDs and parent IDs. Lifecycle events should include tool/subagent started, progress, delta, finished, and canceled states as observable. A pure reducer, likely under `src/tui/state/mod.rs`, will turn those events into a Mission Control tree containing stable nodes, parent/child relationships, statuses, elapsed time, focus, expansion state, scroll offsets, and selected-detail state.

For communication between blocking execution and rendering, use a bounded `crossbeam-channel` event channel. `crossbeam-channel` is the preferred first dependency for the channel because it is mature, synchronous, runtime-free, supports bounded multi-producer/multi-consumer channels, has selection and timeout ergonomics, and matches the no-Tokio/no-async-runtime constraint. If implementation proves a different channel is materially safer, the change needs an explicit update or superseding ADR before landing.

The first pass must preserve the current blocking provider/tool architecture. It must not rewrite provider streaming, tool dispatch, subagent orchestration, or shell execution around Tokio. Worker threads and synchronous senders may publish UI lifecycle events to the bounded channel; the TUI event loop drains them and applies them through the reducer.

The approved visual direction is the Mission Control split view from the roadmap: transcript pane, run/activity tree, details pane, prompt area, status/help area, and optional disabled/deferred tabs for future diff/session surfaces.

## Consequences

- **Positive:** Users can opt into a full-screen live view for tools and subagents while scripts and existing workflows remain stable.
- **Positive:** The activity tree gives a clean boundary for nested `parallel_subagents`, tool progress, final status aggregation, and detail inspection.
- **Positive:** Reducer/state tests can validate ordering, parent/child relationships, expansion persistence, unknown IDs, and final aggregation without a real terminal.
- **Positive:** The TUI can be removed or disabled without invalidating provider/session semantics because it is a display subsystem.
- **Negative:** Terminal lifecycle bugs become possible and must be guarded carefully: alternate screen, raw mode, panic/error restore, Ctrl-C/Ctrl-D handling, and initialization failure.
- **Negative:** The dependency surface grows with `ratatui`, `crossterm`, and `crossbeam-channel`.
- **Negative:** Lifecycle event plumbing adds complexity even though final-result rendering remains the compatibility path.
- **Follow-on constraints:** UI-only lifecycle text, Unicode, ANSI, focus markers, expansion state, and progress previews must never be persisted to JSONL sessions or sent back to providers as tool output.
- **Follow-on constraints:** Live bash stdout/stderr streaming is desired immediately after the TUI MVP and likely requires process-output streaming in the tool runtime rather than only final captured output.

## Implementation Impact

- **CLI boundary:** `src/cli/mod.rs` should add an explicit `--tui` launch path. TUI launch must require an interactive TTY and fall back or error clearly without affecting default line mode or `--print`.
- **Shell boundary:** `src/shell/mod.rs` remains the classic line-mode shell. The TUI may reuse prompt/session/provider construction code but must not replace the deterministic `BufRead`/`Write` test path.
- **Output events:** `src/output.rs` should add display-only lifecycle events with stable IDs and optional parent IDs for tools, subagents, batches, progress, deltas, finish, and cancellation.
- **Agent/tool plumbing:** `src/agent/mod.rs` and tool dispatch should emit lifecycle events around blocking tool calls while preserving final `ToolResult` output for plain transcript rendering and provider continuation.
- **Subagents:** `src/subagents/mod.rs` should publish nested batch/subagent lifecycle updates under the parent `parallel_subagents` tool ID without increasing the configured nesting depth or changing subagent safety boundaries.
- **TUI subsystem:** Add isolated modules such as `src/tui/mod.rs`, `src/tui/state/mod.rs`, `src/tui/render/mod.rs`, and `src/tui/input/mod.rs` for event loop, reducer state, ratatui rendering, and keyboard handling.
- **Dependencies:** Add `ratatui`, `crossterm`, and `crossbeam-channel` during Phase 4 implementation, with versions/features/license reviewed at implementation time.
- **Persistence:** No schema migration is expected. Session JSONL semantics must remain unchanged except for existing provider/tool events already persisted today.

## Verification

- **Automated:** Reducer tests for tool/subagent start, progress, finish, failure, cancellation if observable, unknown IDs, out-of-order safe updates, parent/child attachment, expansion persistence, and final status aggregation.
- **Automated:** CLI/shell tests proving `--print`, non-TTY, default interactive line mode, and existing rich transcript behavior remain compatible.
- **Automated:** Session tests proving lifecycle events and TUI-only labels/state are not persisted to JSONL and are not included in provider tool-result payloads.
- **Automated:** Terminal lifecycle/unit tests where practical for initialization failure paths, event draining, and input handling. Avoid brittle golden snapshots as the primary proof.
- **Manual:** In a real TTY, run `magi-code --tui`, verify open/quit/restore, prompt entry, transcript rendering, running/success/failure tool rows, nested subagent rows, expand/collapse, details pane, help overlay, Ctrl-D or `/quit`, and terminal restoration after errors.
- **Manual:** Confirm classic `magi-code` line mode, `magi-code --print`, redirected output, and `NO_COLOR` behavior outside TUI remain plain and free of unintended control sequences.

## Notes

Initial MVP scope is the Mission Control split view: header, transcript pane, run/activity tree, details pane, prompt area, status/help bar, expansion/collapse, focus movement, and clean exit. Diff and sessions tabs may be disabled placeholders or deferred.

Post-MVP clarification: the implemented MVP includes started, delta, and finished activity events plus displayed statuses including a canceled placeholder where observable. Explicit progress and canceled event variants, elapsed timing, and live bash stdout/stderr streaming remain immediate follow-up scope after the MVP; this does not change the accepted decision.

Recommended status marks are Unicode in TUI (`●`, `✓`, `✗`, `◌`, `⊘`) with plain/ASCII fallback outside TUI (`RUN`, `OK`, `FAIL`, `WAIT`, `CANCEL`) where applicable. TUI Unicode rendering must remain display-only.

Live bash stdout/stderr is intentionally called out as the next follow-up after the TUI MVP. The MVP activity model should not block that work: `ToolProgress` should be capable of carrying safe redacted output previews/line counts, but actual process-output streaming likely belongs in the bash tool runtime rather than in the renderer.

Related product scope is tracked in [PRD-0004: Opt-in Mission Control TUI](../prd/0004-opt-in-mission-control-tui.md). TUI-only active-run steering scope is tracked in [PRD-0062: Real-Time Message Steering in Mission Control TUI](../prd/0062-real-time-message-steering-mission-control-tui.md). Immediate render responsiveness scope is tracked in [PRD-0063: Mission Control Immediate Render Speed](../prd/0063-mission-control-immediate-render-speed.md).

## Status History

- 2026-05-15: Clarified implemented MVP versus immediate follow-up scope after implementation audit; decision remains Accepted.
- 2026-05-15: Accepted
