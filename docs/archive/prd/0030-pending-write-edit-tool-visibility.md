# PRD-0030: Pending Write/Edit Tool Visibility

- **Status:** Completed
- **Date:** 2026-05-21
- **Author:** Magi Metal
- **Related:** [PRD-0003](0003-visible-tool-call-output.md), [PRD-0005](0005-live-tui-streaming-assistant-tool-events.md), [ADR-0003](../adr/0003-separate-providers-tools-and-subagents.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

`write` and `edit` are mutating tools, but their user-visible entries can appear only after the operation completes. During a slow write/edit or a failed mutation, the transcript and Mission Control activity tree can look idle even though the agent has already committed to a filesystem-changing action.

Developers need immediate, low-noise observability when a `write` or `edit` tool call starts, with a clear pending/running state that later resolves to success or failure. This should improve trust and debuggability without changing tool authorization, cwd/root safety, file mutation behavior, provider continuation payloads, or session semantics.

## User Stories

- As a developer watching the transcript, I want a `write` or `edit` entry to appear as soon as the tool starts so that filesystem mutations are visible while they are happening.
- As a developer using Mission Control, I want `write` and `edit` nodes to appear in the activity tree as pending/running before completion so that the run does not look stalled.
- As a developer reviewing a completed turn, I want the pending entry to update in place to success or failure rather than creating confusing duplicate tool entries.
- As a developer handling sensitive files, I want pending metadata to identify the operation without dumping full file contents, replacement payloads, credentials, or provider internals.

## Scope

### In Scope

- Show `write` and `edit` tool calls immediately when runtime dispatch begins, before the final `ToolResult` is available.
- Represent the pre-completion state as pending/running/in-progress in transcript surfaces and the Mission Control activity tree.
- Update the same visible operation to success or failure when the tool completes.
- Include safe, compact metadata for pending entries: tool name, target path, and `edit` edit count or `write` content size when available.
- Preserve final visible result behavior already defined by PRD-0003 and PRD-0005.
- Preserve current tool safety, cwd/root scoping, absolute-path settings, mutation semantics, provider continuation content, and JSONL session event intent.
- Apply existing secret redaction and avoid exposing full `write` content, `edit` old/new replacement payloads, API keys, authorization headers, OAuth tokens, account ids, or raw provider payloads.

### Out of Scope

- Changing when `write` or `edit` are authorized, validated, executed, retried, or rolled back.
- Changing filesystem safety boundaries, cwd handling, root guards, absolute-path policy, or mutation locking.
- Adding cancellation, pause/resume, approval prompts, progress bars, spinners, or live byte-by-byte write progress.
- Expanding pending visibility requirements to all tools in this PRD; other tools may keep existing behavior unless needed to preserve shared contracts.
- Persisting TUI-only pending/render state, focus state, layout state, or styling into JSONL sessions.
- Displaying raw file contents or edit replacement payloads in pending entries.
- Changing provider request/response schemas or provider-facing tool result payloads.

## Acceptance Criteria

- [x] When a `write` tool starts, the transcript displays a visible pending/running `write` entry before the write result is available.
- [x] When an `edit` tool starts, the transcript displays a visible pending/running `edit` entry before the edit result is available.
- [x] In Mission Control TUI, `write` and `edit` nodes appear in the activity tree with pending/running status before final completion.
- [x] On success, the existing pending/running transcript/activity entry resolves to a success state with the final summary/result; it does not leave a stale pending row or create a duplicate completed row for the same call.
- [x] On failure, the existing pending/running transcript/activity entry resolves to a failed state with the final safe error summary; it does not leave a stale pending row.
- [x] Pending `write` metadata includes the target path and safe size/byte information when available, but not full file content.
- [x] Pending `edit` metadata includes the target path and edit count when available, but not `oldText`/`newText` payloads.
- [x] Event ordering remains readable for turns with assistant text before a write/edit, multiple sequential write/edit calls, and assistant text after completion.
- [x] Provider-facing continuation payloads remain identical to the final raw tool result behavior; pending display text is never sent back as tool output.
- [x] JSONL session files retain existing `tool_call`/`tool_result` semantics and contain no TUI-only render, focus, or styling artifacts.
- [x] Existing cwd/root safety, absolute-path settings, and mutation behavior for `write` and `edit` remain unchanged.
- [x] No provider credential, authorization header, API key, OAuth token, refresh token, auth code, account id, or secret-like assignment is introduced in pending or final display metadata.
- [x] Automated tests cover pending-to-success and pending-to-failure transitions for both `write` and `edit` in the transcript-facing output path.
- [x] Automated tests cover TUI state reducer/activity tree pending-to-final transitions for `write` and `edit` without duplicate nodes.
- [ ] Manual TTY verification confirms Mission Control shows pending `write`/`edit` activity promptly and resolves it correctly after completion. Manual real-TTY Mission Control smoke was not exercised in this non-interactive agent environment. Automated transcript/TUI reducer/event-order/provider/session verification passed, but actual terminal rendering/timing of pending `write`/`edit` activity remains unverified and should be smoke-tested by a maintainer in `magi-code --tui`.

## Technical Surface

- **Agent runtime (`src/agent/mod.rs`):** Tool dispatch already has a start boundary before `execute_tool_call` and a final result boundary after completion. Implementation should ensure `write`/`edit` start events are delivered to display surfaces before mutation execution and final events reconcile the same call/activity id.
- **Output contracts (`src/output.rs`):** `OutputEvent::ToolStarted`, `OutputEvent::ToolResult`, `ActivityEvent::Started`, `ActivityEvent::Finished`, `ActivityStatus`, and tool display summaries are the likely display contract. Pending status may require renderer support or a narrow status summary extension, but must stay display-only.
- **Tool display (`src/tool_display.rs`, `src/output.rs`):** Pending labels/metadata should reuse existing safe label and redaction behavior. `write` must avoid full content display; `edit` must avoid replacement payload display.
- **Mission Control TUI (`src/tui/events/mod.rs`, `src/tui/state/mod.rs`, `src/tui/render/activity.rs`, `src/tui/render/transcript.rs`):** Event delivery and reducers should create/update a single activity row for each `write`/`edit` lifecycle and keep transcript/detail rendering synchronized.
- **Tool runtime (`src/tools/mod.rs`):** `write` and `edit` execution semantics, validation, cwd/root guards, absolute path handling, and returned `ToolResult` content remain unchanged.
- **Sessions (`src/sessions/mod.rs`):** Session recording remains the durable transcript source; pending UI state must not introduce incompatible persisted events unless a separate ADR/PRD explicitly changes session contracts.
- **Documentation (`README.md`):** After implementation, document that mutating `write`/`edit` calls are visible while running and then resolve to success/failure.
- **Related ADRs:** [ADR-0003: Separate Providers, Tools, and Subagents](../adr/0003-separate-providers-tools-and-subagents.md), [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md). A new ADR is only needed if implementation changes provider/tool/session contracts rather than display-event handling.

## UX Notes

- Use direct language such as `pending`, `running`, or `in progress`; choose one primary label and keep it consistent across transcript and activity tree.
- The pending entry should be visible immediately but compact enough not to dominate the transcript.
- The final state should feel like an update to the same operation, not a second unrelated tool call.
- If a transcript renderer cannot literally mutate prior terminal text, it may append a concise completion line tied to the same call label, provided the output does not look like two independent tool calls.
- Activity tree and selected-detail views should prefer stable labels: `write <path>` and `edit <path>` with redacted metadata.
- Failure presentation should be as visible as success and should preserve safe error text.

## Implementation Decisions

- Classic non-TUI transcript output shows a visible pending/running lifecycle for `write` and `edit`, followed by the existing final success/failure result.
- Mission Control uses the existing running activity status for the pre-completion state and reconciles by call/activity id.
- Pending transcript visibility remains scoped to mutating `write` and `edit` calls for this PRD; broader all-tool pending visibility would require separate product scope.

## Completion Notes

Implemented pending/in-progress visibility for mutating `write` and `edit` calls in transcript output and Mission Control activity state. The shipped behavior uses safe start metadata only, reconciles final success/failure without stale duplicate TUI rows, preserves provider-facing continuation payloads and JSONL `tool_call`/`tool_result` semantics, and leaves filesystem safety/mutation behavior unchanged.

Verification reported by implementation and review included targeted pending visibility, TUI reducer, event-order, provider/session, formatting, full test, and clippy checks. Manual real-TTY Mission Control smoke was not exercised in this non-interactive agent environment. Automated transcript/TUI reducer/event-order/provider/session verification passed, but actual terminal rendering/timing of pending `write`/`edit` activity remains unverified and should be smoke-tested by a maintainer in `magi-code --tui`.

## Revision History

- 2026-05-21: Status changed to Completed after implementation, automated verification, execution review with no code defects, and audit verdict PROCEED_WITH_GUARDRAILS; manual real-TTY Mission Control smoke caveat preserved.
- 2026-05-21: Marked Active after implementation plan review PASS
- 2026-05-21: Draft created
