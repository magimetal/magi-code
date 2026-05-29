# PRD-0005: Live TUI Streaming for Assistant and Tool Events

- **Status:** Completed
- **Date:** 2026-05-15
- **Author:** Magi Metal
- **Related:** [PRD-0002](0002-immediate-assistant-token-streaming.md), [PRD-0003](0003-visible-tool-call-output.md), [PRD-0004](0004-opt-in-mission-control-tui.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

The Mission Control TUI should make agent activity visible as soon as it is observable, but assistant text and tool activity can still feel late or batched when events are not pushed through the TUI state/render loop quickly enough. Developers using the TUI need assistant response deltas, tool-call lifecycle events, and safe tool output previews to appear promptly in the transcript, run tree, and details pane while a turn is still running.

This is needed now because classic CLI streaming and visible tool blocks already define the user-facing behavior for plain output, and the opt-in TUI exists as the richer observability surface. The next product step is to make the TUI consume the same runtime events with low latency so users do not have to wait for final assistant messages or completed tool results before understanding what the agent is doing.

## User Stories

- As a developer using `magi-code --tui`, I want assistant text to appear token-by-token or chunk-by-chunk in the transcript so that I can start reading the response immediately.
- As a developer watching an agent use tools, I want each tool to appear in the run tree as soon as it starts so that long-running work does not look stalled.
- As a developer focusing a tool node, I want safe recent output/progress to update in the details pane while the tool is running where runtime data is available.
- As a developer running prompts that include multiple tool iterations, I want assistant text, tool start, tool finish, and continuation text to remain ordered and readable.
- As a developer relying on sessions and provider correctness, I want TUI streaming to be display-only and not change provider auth, tool safety, tool execution semantics, or JSONL transcript semantics.

## Scope

### In Scope

- Stream assistant `OutputEvent::AssistantDelta` events into the TUI transcript with prompt visual updates during an active provider turn.
- Show tool-call lifecycle events in the TUI run tree promptly when tools start and finish, including running/success/failure status.
- Update the details pane for the focused tool/activity with safe metadata and recent output/preview as events arrive.
- Preserve readable ordering across user prompt, assistant deltas, tool starts, tool results, follow-up assistant deltas, diagnostics, and turn completion.
- Cover built-in MVP tools: `read`, `bash`/`shell`, `edit`, `write`, `ffgrep`, and `parallel_subagents` aggregate events.
- Preserve tool execution behavior, bounded subagent task/concurrency/nesting behavior, tool cwd safety, and provider continuation payload semantics.
- Preserve existing session event recording intent for `user_input`, `assistant_chunk`, `assistant_output`, `tool_call`, `tool_result`, diagnostics, context/cache, and compaction.
- Apply backpressure policy appropriate to event importance: critical lifecycle/result events must be delivered or surface an error; high-volume deltas/previews may be best-effort if needed to keep the TUI responsive.
- Maintain classic shell and `--print` behavior unchanged outside the opt-in TUI path.

### Out of Scope

- Making the TUI the default mode.
- Changing provider authentication, provider endpoints, request schemas, or raw provider SSE parsing except to fix defects that block already-defined runtime events.
- Changing which tools can execute, tool authorization semantics, cwd scoping, mutation locking, or provider-facing tool result content.
- Changing provider/tool execution semantics, subagent batch size, subagent concurrency, or subagent nesting depth.
- Streaming hidden reasoning, raw SSE payloads, authorization headers, access tokens, API keys, account ids, or other provider credential material.
- Persisting TUI-only render state, focus state, expansion state, box drawing, or ANSI styling into JSONL sessions.
- Adding cancellation/rerun controls, new tabs, a theme system, or broad TUI layout redesign.
- Redacting arbitrary user file contents or command output beyond existing secret-hygiene boundaries; users remain responsible for what tools are asked to read or print.
- Full child-session transcript streaming for `parallel_subagents`; parent TUI scope is aggregate parent-visible lifecycle/status/output unless a separate PRD expands it.

## Acceptance Criteria

- [ ] In TUI mode, assistant deltas are visible in the transcript during the provider stream before the final assistant output is recorded.
- [ ] Assistant text is not duplicated when the provider turn completes.
- [ ] Tool nodes appear in the run tree when a tool starts, before the final tool result is available.
- [ ] Tool nodes transition from running to success or failure when the tool finishes.
- [ ] The focused details pane updates with relevant tool metadata and safe recent output/preview for running or completed tools where runtime events provide it.
- [ ] `bash`/`shell` tool output has a defined v1 behavior: either live stdout/stderr preview is streamed when technically available, or the UI clearly shows running status until final stdout/stderr is available. The selected behavior must be documented in the implementation plan.
- [ ] `parallel_subagents` shows parent-visible aggregate lifecycle/status without exceeding existing task, concurrency, or nesting limits.
- [ ] Event ordering remains readable for turns containing assistant text before tools, multiple sequential tools, and assistant text after tools.
- [ ] Critical events (`UserPrompt`, tool start/finish, tool result, diagnostics, done/error) are not silently lost; delivery failure surfaces an actionable TUI error.
- [ ] High-volume assistant/tool preview deltas may be coalesced or dropped only in ways that preserve final readable transcript/result state and keep the TUI responsive.
- [ ] Provider-facing continuation payloads remain raw runtime content and never include TUI-rendered text, box drawing, focus markers, or status labels.
- [ ] JSONL session files retain existing event semantics and contain no TUI-only render artifacts.
- [ ] Classic interactive shell, `--print`, trailing prompt mode, and non-TTY behavior remain unchanged.
- [ ] No provider credential, authorization header, access token, API key, or account id is introduced into TUI metadata or diagnostics.
- [ ] Automated tests cover TUI state updates for assistant delta accumulation, tool start/finish transitions, focused details updates, event ordering, and duplicate-output prevention.
- [ ] Automated tests cover TUI event-channel delivery policy for critical events and best-effort high-volume events.
- [ ] Manual TTY verification confirms prompt submission, live assistant transcript updates, tool status transitions, details-pane updates, completion/error handling, and terminal restoration.

## Technical Surface

- **Agent runtime (`src/agent/mod.rs`):** Existing `AgentOutputSink` emits `OutputEvent::AssistantDelta`, `OutputEvent::ToolResult`, and `ActivityEvent` tool lifecycle notifications around tool dispatch. This feature should use those events without changing provider continuation or tool-loop semantics.
- **Provider layer (`src/providers/mod.rs`, `src/providers/stream.rs`, `src/providers/openai.rs`):** Providers already expose streamed `ProviderEvent` values. This PRD does not require auth, endpoint, or request-shape changes.
- **Output contracts (`src/output.rs`):** `OutputEvent`, `ActivityEvent`, `ActivityId`, `ActivityStatus`, `ToolDisplaySummary`, and sender/backpressure policy are the display contract for TUI updates.
- **TUI event sink (`src/tui/events/mod.rs`):** `TuiOutputSink` should deliver assistant deltas, user prompts, tool results, and activity lifecycle events with appropriate critical/best-effort behavior.
- **TUI app loop (`src/tui/mod.rs`):** Event draining and redraw cadence must keep visible updates prompt without blocking provider/tool execution.
- **TUI state reducer (`src/tui/state/mod.rs`):** State must accumulate transcript text, activity tree nodes, focused details, status, and preview updates deterministically under out-of-order-safe lifecycle events.
- **TUI rendering/input (`src/tui/render/mod.rs`, `src/tui/input/mod.rs`, `src/tui/terminal.rs`):** Rendering should reflect live state changes and preserve terminal restoration; input behavior should remain stable while a run is active.
- **Tool runtime (`src/tools/mod.rs`):** Tool behavior remains unchanged. Any live output preview must be display-only and must not alter `ToolResult` content sent to providers or sessions.
- **Subagent runtime (`src/subagents/mod.rs`):** Parent-visible lifecycle/status updates may flow to TUI through existing activity sender paths; child-session internals are out of scope for v1.
- **Sessions (`src/sessions/mod.rs`):** Session recording remains the source for persistence/resume and must not receive TUI-only render artifacts.
- **Documentation (`README.md`):** After implementation, document the TUI live streaming behavior and any v1 limitation for live bash stdout/stderr.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md). A new ADR is only needed if implementation changes architecture or runtime contracts beyond the existing display-event model.

## UX Notes

- The transcript should append assistant text continuously without adding artificial token markers.
- The run tree should prefer stable, short labels: tool name plus path/command/pattern where safe and already available.
- Status should be visually distinct: running, success, failed, queued/pending, or canceled when observable.
- The details pane should prioritize recent relevant output and metadata over dumping unlimited logs.
- If output must be truncated or coalesced for responsiveness, the UI should make that clear without altering persisted or provider-facing content.
- Diagnostics should be concise, actionable, and credential-safe.
- Terminal redraws should feel fast without busy-spinning or starving provider/tool work. Machine has standards. Fans also have limits.

## Open Questions

- Should v1 implement true live `bash` stdout/stderr preview, or explicitly show running status until the final `ToolResult` lands and defer stdout/stderr streaming to a follow-up?
- What preview truncation size should the TUI use for details-pane output during long-running or high-volume tools?
- Should assistant deltas be coalesced per redraw tick to reduce flicker, or rendered one event at a time when the terminal can keep up?
- Should `parallel_subagents` v1 show only aggregate batch status, or individual child rows when parent-visible activity IDs are already available?

## Revision History

- 2026-05-15: Status changed to Completed after implementation and execution review PASS; delivered live assistant deltas, critical assistant-complete reconciliation for readable final transcripts, live tool lifecycle/detail updates, bounded/sanitized previews, `parallel_subagents` aggregate metadata, preserved classic `--print`/shell/provider/session semantics, and documented v1 no-live-bash-stdout/stderr behavior. Caveat preserved: manual real-TTY validation was not possible in the API environment.
- 2026-05-15: Status changed from Draft to Active after implementation plan review passed
- 2026-05-15: Draft created
