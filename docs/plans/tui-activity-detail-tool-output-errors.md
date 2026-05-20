# TUI Activity Detail Tool Output/Error Consistency Implementation Plan

## Objective

Make Magi-code Mission Control activity detail panes consistently show the final, sanitized tool output for every tool activity, including nested/subagent failures, while preserving provider continuation, session JSONL, tool safety, and display-only TUI boundaries.

## Grounding Evidence

- `Cargo.toml`: Ratatui `0.30`, Crossterm `0.29`; keep guidance version-compatible.
- `src/tui/AGENTS.md`: TUI state is display-only; critical tool lifecycle/results must not be lossy; preview deltas may drop; final events must reconstruct readable state.
- `src/tui/mod.rs`: `ActivitySender` currently sends `ActivityEvent::Delta` best-effort and `Started`/`Finished` critical.
- `src/tui/events.rs`: live top-level `OutputEvent::ToolResult` is critical; `ActivityEvent::Delta` is best-effort.
- `src/output.rs`: `OutputEvent::ToolResult` carries final call/result/summary; `ActivityEvent` currently has `Started`, `Delta`, and `Finished` only.
- `src/tool_display.rs`: `format_tool_block(&ToolCall, &ToolResult)` is the existing redaction-aware, consistent display block source, including failure status and safe `parallel_subagents` handling.
- `src/tui/state.rs`: top-level/live and hydrated session tool results currently call `upsert_tool_result_preview(..., result.content.as_str(), ...)`; selected detail text reads `ActivityNode.preview`.
- `src/subagents/mod.rs`: `SubagentActivitySink` forwards child activity events and assistant deltas, but child `OutputEvent::ToolResult` does not reach TUI activity details. Routing final child output through `ActivityEvent::Delta` would be lossy and does not satisfy the consistency requirement.
- `src/agent.rs`: tool lifecycle emits `ActivityEvent::Started`, executes the tool, emits `ActivityEvent::Finished`, then emits `OutputEvent::ToolResult`; the final result is available at output-event time, not at activity-finished time.

## Design Summary

Use `crate::tool_display::format_tool_block(call, result)` as the single source for activity-detail tool output blocks.

For top-level and hydrated tool results, keep using the already-critical `OutputEvent::ToolResult` path, but store the formatted final block in the activity node preview instead of raw `ToolResult.content`.

For nested/subagent tool results, extend the TUI activity event model with a new critical final-preview event, for example:

```rust
ActivityEvent::FinalPreview {
    id: ActivityId,
    preview: String,
    metadata: Option<ActivityMetadata>,
    status: Option<ActivityStatus>,
}
```

`FinalPreview` is a final reconciliation event, not a streaming delta. It must be delivered with the same critical policy as `Started`/`Finished`, must namespace activity ids like other activity events, and must replace the selected node's preview using the existing sanitized/truncated preview boundary. `SubagentActivitySink::output_event(OutputEvent::ToolResult { ... })` should format the block and emit `FinalPreview` for the child tool id. This avoids best-effort `Delta` for final tool output and keeps all changes in display/event plumbing.

Do not change `ToolResult`, provider continuation, session schemas, tool execution, durable session payloads, subagent limits, cwd/tool permissions, or renderer lifecycle.

## Tasks

### Task 1 — Add a critical final-preview activity event

**What**

- Extend `src/output.rs::ActivityEvent` with a final-preview/reconciliation variant for final activity detail content.
- Include the activity id, final preview text, optional final metadata, and optional status so nested tool final details can update an existing child node without relying on a droppable delta.
- Update all exhaustive matches for `ActivityEvent` in TUI and tests.
- Treat the new event as display-only; it must not be serialized to sessions or provider payloads.

**References**

- `src/output.rs`: `ActivityEvent`, `ActivityId`, `ActivityMetadata`, `ActivityStatus`.
- `src/tui/mod.rs`: `ActivitySender` closure delivery policy.
- `src/tui/events.rs`: `namespace_activity_event`, `AgentOutputSink::activity_event` delivery policy.
- `src/tui/state.rs`: `apply_activity_event`, `upsert_tool_result_preview`.

**Acceptance criteria**

- Final-preview activity events are delivered through the critical path, not `send_best_effort`.
- Activity id namespacing applies to final-preview events.
- Reducer behavior creates or updates only display-state activity nodes.
- Existing streaming `Delta` remains best-effort for non-final previews.

**Guardrails**

- Do not make all deltas critical.
- Do not increase channel capacity or event-drain loops to mask lossiness.
- Do not serialize TUI activity previews into JSONL sessions.

**Verification**

- Add/update focused tests in `src/tui/events.rs` or `src/tui/mod.rs` proving `FinalPreview` is namespaced and classified as critical.
- Targeted command: `cargo test tui::events::tests::activity_final_preview`

### Task 2 — Store formatted final tool blocks for top-level TUI tool results

**What**

- In `src/tui/state.rs`, update `MissionControlState::apply_output_event` for `OutputEvent::ToolResult` so `upsert_tool_result_preview` receives `crate::tool_display::format_tool_block(call, result)` instead of `result.content.as_str()`.
- Preserve existing transcript row behavior, metadata label/detail fields, status mapping, and fallback node creation.
- Keep `activity::append_preview` as the sanitization/truncation boundary.

**References**

- `src/tui/state.rs`: `apply_output_event`, `upsert_tool_result_preview`, existing tests.
- `src/tool_display.rs`: `format_tool_block` and `parallel_subagents` safe-output tests.
- `src/tui/activity.rs`: `activity_detail_text`, `append_preview`.

**Acceptance criteria**

- Successful top-level tool details include `--- TOOL START: <tool> ---`, `STATUS: success`, metadata, `OUTPUT:`, final output, and `--- TOOL END: <tool> ---`.
- Failed top-level tool details include `STATUS: failure` and the failure/error content under `OUTPUT:`.
- Secret-like values from result content or arguments do not appear in selected activity detail.
- `parallel_subagents` top-level detail keeps the existing safe aggregate summary behavior.

**Guardrails**

- Do not mutate `ToolResult.content`, `ToolDisplaySummary`, provider-facing output, or session payloads.
- Do not duplicate output if multiple final results arrive for one call; keep clear-and-replace semantics.
- Do not remove preview truncation.

**Verification**

- Add focused reducer tests for success, failure/error detail, and redaction.
- Targeted command: `cargo test tui::state::tests::tool_result_detail`
- Existing safety command: `cargo test tool_display::tests::parallel_subagents_tool_block_does_not_leak_child_secret_payloads`

### Task 3 — Apply final-preview events in TUI state

**What**

- In `src/tui/state.rs::apply_activity_event`, handle the new final-preview event by updating the matching activity node preview through the same helper/path used by final tool results.
- If the node exists, replace preview, reset truncation, and apply provided final metadata/status without changing parentage or kind.
- If the node does not exist, create a diagnostic or tool-like display node using current fallback conventions, then store the final preview.
- Reuse `activity::append_preview` for sanitization/truncation.

**References**

- `src/tui/state.rs`: `apply_activity_event`, `upsert_tool_result_preview`, `attach`, `aggregate_parent_status`.
- `src/tui/activity.rs`: `append_preview`, `MAX_PREVIEW_CHARS` behavior.

**Acceptance criteria**

- Final-preview events replace, rather than append to, stale/incomplete preview text.
- Final-preview events can update a selected child activity node after that node has already received `Started`/`Finished`.
- Parent failure aggregation still runs when status is updated to failed.

**Guardrails**

- Do not mutate render code for state updates.
- Do not infer or rewrite parent-child relationships from final-preview events.
- Do not bypass sanitization/truncation.

**Verification**

- Add a reducer test that starts a parent and child tool activity, finishes the child, applies final-preview with failure output, selects the child, and asserts selected detail includes status/error output.
- Targeted command: `cargo test tui::state::tests::activity_final_preview_updates_selected_child_detail`

### Task 4 — Propagate nested/subagent tool result blocks through the critical final-preview path

**What**

- Override `SubagentActivitySink::output_event` in `src/subagents/mod.rs` for `OutputEvent::ToolResult`.
- For child tool results, build `format_tool_block(call, result)` and emit the new critical final-preview activity event for `ActivityId::new(call.id.clone())` through `activity_event`/`activity_sender`.
- Include final metadata derived from the `ToolDisplaySummary` and final status derived from `ToolResult.success`.
- Preserve current assistant delta handling and child activity parentage; do not invent new nodes when child tool activity was already started by the child agent.
- Keep non-tool output events intentionally minimal/no-op unless existing child assistant behavior requires otherwise.

**References**

- `src/subagents/mod.rs`: `SubagentActivitySink`, `run_one_subagent`, nested `run_print_with_tools_streaming_output` call.
- `src/agent.rs`: display call id fallback before emitting `OutputEvent::ToolResult`.
- `src/tui/mod.rs` and `src/tui/events.rs`: final-preview critical delivery.

**Acceptance criteria**

- Tool activities inside `parallel_subagents` task nodes receive the same formatted output/error preview as top-level tool activities.
- Failed nested tool details include the error content, not only failed status.
- The nested final output path is not `ActivityEvent::Delta` and is not droppable best-effort delivery.
- No child tool output is written to stdout/stderr or provider messages by this change.

**Guardrails**

- Do not route subagent tool output through `tool_block`; TUI owns activity display events, not terminal writes.
- Do not expose raw `parallel_subagents` child result JSON beyond existing safe formatter behavior.
- Do not widen subagent nesting, concurrency, cwd, or tool permissions.

**Verification**

- Add a `src/subagents/mod.rs` unit test that drives `SubagentActivitySink::output_event(OutputEvent::ToolResult { ... })` with a failed tool result and asserts a final-preview activity event, not a delta, is emitted for the child tool id containing `STATUS: failure` and the error text.
- Add or adjust a TUI-state integration-style unit test proving that emitted final-preview reaches selected child activity detail.
- Targeted command: `cargo test subagents::tests::subagent_activity_sink_tool_result_final_preview`

### Task 5 — Keep hydration/session replay consistent with live TUI behavior

**What**

- Confirm `hydrate_session_history` in `src/tui/mod.rs` continues to reconstruct historical tool calls/results by calling `ui_state.apply_output_event(OutputEvent::ToolResult { ... })`.
- Add a hydration-focused test if existing coverage does not assert selected activity detail content after replay.
- Ensure historical failed tool results show the same formatted output/error detail as live failed tool results.

**References**

- `src/tui/mod.rs`: `hydrate_session_history`, `session_event_tool_call`, `session_event_tool_result`, `history_tool_activity_id`.
- `src/sessions/`: existing JSONL event shapes remain unchanged.

**Acceptance criteria**

- Session replay/hydration displays formatted tool detail blocks for successful and failed historical tool calls.
- No new session event types or payload fields are required.
- Existing session switch/new-session behavior remains unchanged.

**Guardrails**

- Do not serialize activity previews, scroll offsets, selected nodes, or other TUI display state into JSONL.
- Do not backfill or migrate existing session files.

**Verification**

- Targeted existing/new TUI hydration test, for example: `cargo test tui::tests::hydrate_session_history_tool_result_detail`

### Task 6 — Rendering and interaction checks

**What**

- Confirm `src/tui/render_activity.rs::draw_detail` still treats formatted blocks as plain text unless they look like diffs, preserving wrapping and scrolling.
- Confirm `detail_visual_rows` and detail scroll behavior continue to use the final selected activity text.
- Do not add Ratatui widgets, terminal lifecycle changes, or new channels for this display-only enhancement.

**References**

- `src/tui/render_activity.rs`: `draw_detail`, `looks_like_git_diff`.
- `src/tui/state.rs`: detail scrolling helpers.
- Ratatui skill context: immediate-mode render; keep render deterministic and presentation-only.

**Acceptance criteria**

- Long formatted output remains scrollable in the existing detail pane.
- Diff-looking tool output still receives existing diff rendering.
- Small terminal and selection behavior are unaffected.

**Guardrails**

- Do not print ANSI escape sequences or raw control characters into the TUI.
- Do not mutate application state from render code.
- Do not introduce a new renderer subsystem for this scoped change.

**Verification**

- Existing detail scroll/render tests if present; otherwise rely on reducer tests plus manual smoke below.
- Manual smoke after implementation, if credentials/tool flow are available: run TUI, execute a successful `read`/`ffgrep`, a failing `bash`, and a `parallel_subagents` task with a failing child tool; select each activity node and verify final output/error details appear.

### Task 7 — Final verification and documentation/governance decision

**What**

- Run focused tests first, then broader Rust verification.
- Update README only if implementation changes documented user-visible guarantees; this request is a TUI behavior consistency fix and may not need README if existing docs do not enumerate activity-detail content.
- Do not create PRD/ADR unless implementation scope expands beyond display consistency.

**References**

- `README.md` only if current text describes TUI activity detail behavior inaccurately.
- `docs/prd/README.md` and `docs/adr/README.md` trigger rubrics if scope expands.

**Acceptance criteria**

- Focused tests cover top-level live state, failed/error details, redaction, final-preview event critical classification, nested subagent tool detail propagation, and hydration if applicable.
- `cargo fmt --check` and `cargo test` pass, or failures are reported with exact blockers.
- No provider/session/tool schema changes are present in the diff.

**Guardrails**

- Do not add dependencies.
- Do not change provider request construction, `ProviderToolResult.output`, `ToolResult` serialization, or JSONL session schema.
- Do not expose secrets in tests, fixtures, docs, or assertions.

**Verification**

```sh
cargo test tui::events::tests::activity_final_preview
cargo test tui::state::tests::tool_result_detail
cargo test tui::state::tests::activity_final_preview_updates_selected_child_detail
cargo test subagents::tests::subagent_activity_sink_tool_result_final_preview
cargo test tui::tests::hydrate_session_history_tool_result_detail
cargo test tool_display::tests::parallel_subagents_tool_block_does_not_leak_child_secret_payloads
cargo fmt --check
cargo test
```

If exact test names differ after implementation, run the closest focused tests for `src/tui/events.rs`, `src/tui/state.rs`, `src/subagents/mod.rs`, and `src/tui/mod.rs`, then run the broad commands above.

## PRD/ADR Assessment

- **PRD:** likely not necessary for this scoped implementation plan. The request is a consistency improvement to an existing TUI surface, not a new command, provider contract, session feature, or shipped policy. Create a PRD only if maintainers want formal acceptance criteria for TUI activity detail behavior or if README/user contract changes become substantial.
- **ADR:** likely not necessary if the implementation only adds a display-only `ActivityEvent` variant and uses existing channel semantics. Create an ADR only if implementation introduces a durable event schema, new renderer subsystem boundary, persistent session changes, or provider/tool contract changes.

## Open Risks / Unknowns

- **Observed:** Top-level TUI and session hydration already receive critical `OutputEvent::ToolResult`; nested subagent tool output currently does not reach activity details.
- **Observed:** `ActivityEvent::Delta` is best-effort and droppable, so it is not acceptable for nested/subagent final tool output/error details.
- **Observed:** Tool result data is available after `ActivityEvent::Finished`, so a separate critical final-preview event is less invasive than moving tool result data into `Finished` or changing agent tool lifecycle ordering.
- **Inferred:** Adding one display-only final-preview event is the smallest reliable path that satisfies consistency for nested/subagent tools without changing provider/session/tool execution behavior.
- **Unknown:** Whether README currently promises enough TUI activity-detail behavior to require documentation update; inspect during implementation.

## Self-Review Notes

- The revised plan removes the prior lossy `ActivityEvent::Delta` nested-output design and explicitly requires a critical final-preview event path.
- The plan remains scoped to display state and event plumbing; it does not alter tool execution, safety guards, provider continuation, subagent limits, or session persistence.
- Each task includes references, verifiable acceptance criteria, guardrails, and verification. Dry humor module left idle. Mostly.
