# PRD-0064: Mission Control Immediate Render Speed

- **Status:** Completed
- **Date:** 2026-06-20
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0005](0005-live-tui-streaming-assistant-tool-events.md), [PRD-0059](0059-live-tokenizer-backed-tui-context-usage-projection.md), [PRD-0077](0077-mission-control-interactive-startup-and-queued-prompts.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control already supports live assistant deltas, activity updates, and live context projection, but visible updates can still be delayed by render throttles, redraw cadence choices, event coalescing, sleeps, tick intervals, or buffering that make terminal state feel slower than the underlying agent state. Users running fast-moving or long-running sessions need every renderable change to become visible as soon as practical: any assistant text update, provider streaming delta, tool/activity state transition, prompt/status change, context usage update, hook/subagent visibility event, diagnostic, cancellation, or completion state should request or trigger a prompt redraw without artificial waiting.

This is a user-facing behavior change for the opt-in Mission Control TUI. The product requirement is not a new visual feature; it is a responsiveness contract: when runtime state changes and the TUI can render it safely, Mission Control should render immediately rather than waiting for arbitrary throttle windows.

## User Stories

- As a Mission Control user reading streamed assistant output, I want each text delta to appear as fast as the terminal can reasonably display it so that I can start reacting immediately.
- As a user watching tools or subagents run, I want state transitions to render immediately so that the interface does not look stuck while work is active.
- As a user tracking context pressure, cancellation, diagnostics, or steering state, I want every visible state change to update promptly so that the displayed TUI matches actual runtime state.
- As a maintainer, I want no artificial render delay in the TUI event loop so that future live surfaces inherit an immediate-render default instead of reintroducing hidden batching.

## Scope

### In Scope

- Remove or bypass artificial render throttling, sleeps, minimum frame intervals, delayed redraw ticks, or deferred redraw batching that postpones display of renderable Mission Control changes.
- Render promptly after any event that mutates visible TUI state, including assistant deltas, final assistant output reconciliation, tool/activity lifecycle changes, tool previews, session/status changes, context usage projection, diagnostics, hook visibility, subagent activity, cancellation state, and prompt/run status.
- Preserve safe terminal rendering behavior: redraws may still be bounded by actual terminal I/O, event-channel delivery, and CPU availability, but not by intentionally inserted latency.
- Preserve event ordering and final transcript correctness while reducing visible latency.
- Keep display-only semantics: faster rendering must not change provider continuation payloads, tool results, session JSONL semantics, auth handling, or tool safety rules.
- Add focused automated coverage for render invalidation/redraw scheduling behavior where pure state/event-loop seams permit it.
- Update user-facing documentation after implementation if README or Mission Control docs currently describe throttled/coalesced behavior.

### Out of Scope

- Making Mission Control the default UI.
- Changing provider streaming protocols, raw SSE parsing, provider request schemas, or provider auth behavior.
- Changing tool execution semantics, cwd/root safety, cancellation semantics, or subagent concurrency/nesting limits.
- Persisting TUI-only render timing, focus, layout, scroll, or animation state into session JSONL.
- Adding frame-rate configuration, benchmark dashboards, telemetry collection, animation systems, or broad renderer rewrites unless implementation proves an existing delay cannot be removed surgically.
- Guaranteeing a specific millisecond latency across terminals, operating systems, SSH sessions, or overloaded machines.
- Rendering non-visible or non-renderable internal state changes that have no user-facing TUI representation.

## Acceptance Criteria

- [x] Mission Control requests or performs a redraw immediately after each visible assistant streaming delta that reaches TUI state.
- [x] Mission Control requests or performs a redraw immediately after each visible tool/activity lifecycle state change, including pending/running/success/failure/cancel transitions.
- [x] Mission Control requests or performs a redraw immediately after visible context usage, diagnostic, cancellation, prompt status, session/title, hook, and subagent state changes.
- [x] No intentional sleeps, debounce windows, minimum redraw intervals, or fixed tick delays remain in the path that delays already-received visible updates.
- [x] Any remaining coalescing is limited to same-drain-cycle updates already available before rendering, not timer-based waiting for future events.
- [x] Assistant text is not duplicated or reordered when faster redraws occur during stream completion reconciliation.
- [x] Tool previews/details remain bounded and credential-safe while updating more promptly.
- [x] Provider-facing messages, tool results, hooks, subagents, and session JSONL contain no TUI-rendered text, frame timing metadata, focus markers, or display-only artifacts.
- [x] Classic shell, `--print`, trailing prompt mode, and non-TTY behavior remain unchanged.
- [x] Automated tests or focused harness checks cover redraw invalidation for assistant deltas, activity changes, context usage updates, and completion/error events.
- [x] Automated tests or code inspection checks prove artificial TUI render throttles/delays targeted by this PRD were removed or made non-delaying for visible state updates.
- [ ] Manual real-TTY verification confirms streamed text and state changes visibly update without perceptible artificial delay during an active run. Caveat: not exercised in the API harness; remains follow-up validation only.

## Technical Surface

- **TUI event loop (`src/tui/mod.rs`, `src/tui/events/*`):** Drain incoming output/input/timer events and trigger immediate redraw for visible state mutations without throttle-driven waiting.
- **TUI state reducer (`src/tui/state/*`):** Ensure visible state changes expose enough dirty/invalidation signal for prompt rendering.
- **TUI renderer (`src/tui/render/*`, `src/tui/terminal.rs`):** Preserve deterministic rendering and terminal restoration while allowing immediate redraws.
- **Agent output stream (`src/output.rs`, `src/agent/provider_stream.rs`, `src/agent/mod.rs`):** Existing display events should remain the source of visible updates; faster rendering must not alter provider/tool/session semantics.
- **Mission Control live surfaces:** Assistant transcript, activity tree/details, prompt/status, context usage title, diagnostics, cancellation feedback, hook visibility, and subagent lifecycle displays are all covered by the immediate-render responsiveness contract.
- **Documentation/tests (`README.md`, focused Rust tests):** Update docs when behavior ships and add coverage for redraw scheduling or visible-state invalidation where testable.
- **Related ADRs:** No new ADR required for PRD creation. Existing Mission Control architecture is covered by [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md); implementation should only create an ADR if it materially changes TUI/runtime architecture or event contracts.

### Follow-on startup scope

Follow-on startup behavior is specified by [PRD-0077](0077-mission-control-interactive-startup-and-queued-prompts.md). It reuses this PRD's immediate-render contract for the first interactive frame and adds readiness, startup queue, and input-fence semantics; it does not rewrite this completed PRD's render-speed history. PRD-0077's controlled timing evidence is narrower than physical-terminal latency: the accepted `TestBackend` gate is strict `<50 ms>` through process-side input receipt, post-drain/state projection, and completed Ratatui draw; `<16 ms>` remains a non-gating, unverified physical-terminal target, and no physical TTY test has been performed.

## UX Notes

- Immediate means no deliberate waiting after a renderable state change is received. It does not mean impossible zero-latency terminal I/O.
- Prefer current visual layout and content. The user-facing change is speed and freshness, not new panels or styling.
- If multiple events are already queued in the same drain pass, rendering once after applying them is acceptable because it avoids stale intermediate frames without waiting for future events.
- Status and diagnostics should feel live. A long-running tool should not require a timer tick before the running state appears.
- Terminal CPU use should remain reasonable by avoiding busy-spins; block waiting for new events when idle, render immediately when visible events arrive.

## Open Questions

- Which existing TUI paths currently impose artificial delay: event polling timeout, redraw debounce, channel drain policy, explicit sleeps, or renderer-level throttling?
- Should implementation expose a pure redraw-decision helper to make immediate-render behavior easier to test without an interactive terminal?
- What real-TTY manual scenario best demonstrates the behavior: fast streaming assistant text, long-running bash status, context usage updates, or cancellation feedback?

## Revision History

- 2026-06-20: Marked Completed after implementation passed execution review (fix loop 1 PASS) and automated suite reported 1690 tests passing. Manual real-TTY paint validation remains unexercised in the API harness and should be run as follow-up validation.
- 2026-06-20: Status reverted to Active after execution review found blocking correctness issues and manual real-TTY paint validation remained unexercised.
- 2026-06-20: Implementation removed production visual pacing and fixed poll delays, added unified event wake loop, preserved bounded preview backpressure, and verified automated acceptance suite. Manual real-TTY paint validation not exercised in API harness.
- 2026-06-20: Draft created for Mission Control immediate render speed behavior change.
- 2026-08-23: Added [PRD-0077](0077-mission-control-interactive-startup-and-queued-prompts.md) as the follow-on startup/readiness scope; the completed render-speed record remains unchanged.
