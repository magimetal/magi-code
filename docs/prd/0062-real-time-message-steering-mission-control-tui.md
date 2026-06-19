# PRD-0062: Real-Time Message Steering in Mission Control TUI

- **Status:** Completed
- **Date:** 2026-06-19
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0005](0005-live-tui-streaming-assistant-tool-events.md), [PRD-0031](0031-alt-c-running-prompt-cancellation.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [Implementation Plan](../plans/mission-control-real-time-message-steering.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control TUI users can see an agent turn while it runs, but they cannot steer that turn with new user intent until the current provider/tool continuation finishes and returns to the normal prompt cycle. When long tool chains expose new information, the user has to wait, cancel, or start a later prompt that loses the immediacy of the correction.

Users need a TUI-only way to queue steering messages during an active run and have magi-code inject them at the next safe provider boundary without changing classic CLI behavior.

## User Stories

- As a Mission Control user watching a running turn, I want to type a steering message before the run finishes so that I can correct direction while context is fresh.
- As a user who sends several steering notes quickly, I want them combined into one user input so that the provider receives one coherent intervention instead of fragmented messages.
- As a maintainer, I want steering injected only at safe continuation boundaries so that tool lifecycle, provider replay, and session history stay coherent.
- As a classic CLI user, I want existing interactive shell behavior to remain unchanged.

## Scope

### In Scope

- Add Mission Control TUI support for accepting user steering text while an agent turn is running.
- Queue steering messages locally while provider/tool work is in flight.
- Collapse multiple queued steering messages into one combined user input at injection time.
- Inject the combined user input after tool lifecycle completion and before the next provider request.
- Persist injected steering as normal user conversation content so session replay matches provider-visible history.
- Show TUI feedback that steering was queued, injected, or discarded because no safe injection boundary remained.
- Preserve existing cancellation, prompt editing, transcript, activity, and provider/tool safety behavior.

### Out of Scope

- Classic CLI, `--print`, non-TTY, and `src/shell/` behavior.
- Changes to `src/cli/interactive.rs`.
- Rewriting active tool arguments, active tool results, provider tool-call metadata, or already-sent provider requests.
- Interrupting running tools or provider streams solely to inject steering.
- Separate per-message provider injection for rapid queued messages.
- Configurable steering policies, keybindings, or slash commands in v1.
- Parent/child subagent steering semantics unless explicitly planned later.
- Guaranteed injection after a final assistant response when no next provider request is needed; final-assistant continuation is deferred.

## Acceptance Criteria

- [x] While a Mission Control TUI turn is running, the user can enter steering text without canceling the active turn or corrupting prompt editor state.
- [x] Multiple queued steering messages collapse into one combined provider-visible user message at injection time.
- [x] Steering injection occurs after completed tool lifecycle handling and before the next provider request.
- [x] Injected steering appears in transcript/session history as ordinary user content, and replay matches what the provider saw.
- [x] If no safe next-provider boundary exists, Mission Control reports that queued steering was not injected instead of silently dropping it.
- [x] Classic CLI, `--print`, non-TTY mode, `src/shell/`, and `src/cli/interactive.rs` behavior remain unchanged.
- [x] Steering cannot rewrite tool arguments, tool results, provider tool-call metadata, or already-sent provider input.
- [x] Existing Mission Control prompt editing, Alt-C cancellation, `/new`, `/quit`, transcript scrolling, and activity rendering do not regress.
- [x] Queued-only steering is cleared across cancellation, `/new`, and session switching instead of surviving into a later run/session.
- [x] Tests cover queued steering state, multi-message collapse, injection ordering after tool lifecycle before next provider request, session persistence/replay, and CLI exclusion boundaries.
- [ ] Manual real-TTY smoke confirms queued/injected feedback and continued prompt usability in `magi-code --tui`. Pending; not exercised in API harness.

## Technical Surface

- **Steering queue (`src/agent/steering.rs`):** Crate-private `AgentSteering` uses `Arc<Mutex<SteeringQueue>>`, enforces a 16-message pending cap, applies no byte limit, and centralizes the provider-visible steering header as `STEERING_HEADER`.
- **TUI input/state (`src/tui/input/*`, `src/tui/state/*`):** Accept and track steering text while a run is active; keep prompt editor and queued-steering state distinct.
- **TUI rendering (`src/tui/render/*`):** Display pending count, injected feedback, and not-injected diagnostics without implying provider visibility before injection.
- **Agent turn loop (`src/agent/mod.rs`):** Apply queued steering at the safe continuation point before the next provider request.
- **Tool lifecycle (`src/agent/tool_lifecycle.rs`):** Preserve primary injection boundary after tool lifecycle handling, especially after tool results are appended.
- **Sessions/provider conversation (`src/sessions/*`, `src/providers/*`):** Persist injected steering as standard user conversation content; do not persist TUI-only queue/render state.
- **Excluded files:** Do not modify `src/shell/` or `src/cli/interactive.rs` for v1.
- **Related ADRs:** Existing Mission Control architecture is covered by [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md). No new ADR was created because implementation stayed within the TUI queue plus existing agent continuation boundary.

## UX Notes

- Pending steering must be visually distinct from transcript content the provider has already seen.
- Combined steering should preserve user-entered order and use simple separators so the provider sees one readable intervention.
- Feedback should use explicit states such as `steering queued`, `steering injected`, or `Steering not injected; no continuation boundary`.
- Final-assistant continuation is deferred; v1 reports not-injected steering instead of auto-continuing after a final assistant response.

## Implementation Decisions

- Final-assistant continuation is deferred. Pending steering at a final assistant break is cleared with diagnostic `Steering not injected; no continuation boundary`, is not persisted, and does not continue the loop.
- Normal `Enter` prompt submission is the active-run steering gesture. No new keybinding or slash command was added.
- Queued steering does not survive `/new`, cancellation, or session switching. It is worker-local/pending-only until injected.
- Steering uses one collapsed user message prefixed with `Steering update from user while current run was active:`.
- Replay identifies steering-prefixed `UserInput` records as turn continuation, preserving preceding assistant/tool lifecycle items.

## Completion Notes

Implemented TUI-only real-time steering with `AgentSteering` queue plumbing, 16-message pending cap, no byte limit, active-run submit queueing, post-tool lifecycle injection before the next provider request, final-boundary diagnostic drop, pending-count prompt feedback, injected feedback, not-injected surfacing, and replay-safe session persistence for injected steering.

Classic CLI, `--print`, non-TTY, `src/shell/`, and `src/cli/interactive.rs` behavior remained unchanged. Automated verification reported 1679 passed, 0 failed, 10 ignored. Manual real-TTY smoke remains pending in `magi-code --tui`.

## Revision History

- 2026-06-19: Status changed from Active to Completed after implementation Phases 1-7 passed automated verification; delivered TUI-only steering queue, collapsed post-tool injection, replay-safe persistence, pending/injected/not-injected feedback, CLI exclusion, and final-boundary deferral. Manual real-TTY smoke remains pending.
- 2026-06-19: Active; TUI-only steering implemented with count-only queue cap, post-tool lifecycle injection, final-boundary diagnostic drop, and replay-safe turn completion marker. Manual real-TTY smoke remains pending in API harness.
- 2026-06-19: Draft created.
