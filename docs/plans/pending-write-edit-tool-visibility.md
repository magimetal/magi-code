# Pending Write/Edit Tool Visibility Implementation Plan

## Objective

Implement PRD-0030 pending/in-progress visibility for `write` and `edit` tool calls so transcript output and Mission Control activity tree show the filesystem mutation as soon as dispatch begins, then reconcile the same operation to success or failure when the tool returns. Keep the change display-only: no tool authorization, cwd/root safety, mutation semantics, provider continuation payloads, or JSONL session contracts change.

## Grounding Evidence

- PRD: `docs/prd/0030-pending-write-edit-tool-visibility.md`
  - Requires immediate pending/running visibility for `write` and `edit`, safe compact metadata, pending-to-final reconciliation without duplicate entries, unchanged provider/session semantics, TUI activity coverage, and no secret/payload exposure.
- Runtime dispatch: `src/agent.rs`
  - The tool loop already has a pre-dispatch boundary before `execute_tool_call(...)` and a post-dispatch final result boundary.
  - It already emits `OutputEvent::ToolStarted` and `ActivityEvent::Started { status: ActivityStatus::Running }` before `execute_tool_call(...)`, then emits `ActivityEvent::Finished` and `OutputEvent::ToolResult` after completion.
  - The default `AgentOutputSink::output_event` and test `CapturingOutputSink` ignore `ToolStarted`, so non-TUI transcript paths can remain invisible until `ToolResult`.
- Tool/activity display contracts: `src/output.rs`, `src/tool_display.rs`, `src/agent/tool_continuation.rs`
  - `OutputEvent::ToolStarted { call, label }` currently carries only a label, not a pending summary/metadata.
  - `ToolDisplaySummary` only represents `Success` and `Failure`; pending/running has no matching transcript-facing summary type.
  - `tool_activity_metadata(call, None)` sets a running label but does not include pending `write` bytes from arguments or pending `edit` edit count fields.
  - `tool_display_summary(...)` and `format_tool_block(...)` already avoid dumping `edit.oldText`/`edit.newText` and can derive `edit` count from arguments; final `write` summary currently uses result metadata bytes.
- Classic transcript renderers: `src/output.rs`
  - `PlainOutputRenderer` and `RichTranscriptRenderer` explicitly ignore `OutputEvent::ToolStarted` and render only final `ToolResult`.
- TUI state: `src/tui/state.rs`
  - `MissionControlState::apply_output_event` starts an active transcript row on `ToolStarted` and updates/removes it on `ToolResult`.
  - `MissionControlState::apply_activity_event` upserts running nodes on `ActivityEvent::Started` and updates the same node on `Finished`/`FinalPreview`.
  - Existing behavior is close, but tests should pin `write`/`edit` pending-to-final transitions, no duplicate transcript rows, no duplicate activity nodes, and safe metadata.
- TUI rendering: `src/tui/render_activity.rs`, `src/tui/render_transcript.rs`, `src/tui/activity.rs`
  - Activity tree/status rendering already consumes `ActivityStatus::Running`; likely no broad rendering architecture change is needed.
- Tool runtime: `src/tools/mod.rs`, `src/tools/fs.rs`
  - `write`/`edit` execution, validation, path scoping, mutation locks, and returned `ToolResult` content/metadata must remain unchanged.
- Sessions: `src/sessions/mod.rs` and `append_tool_call_event` / `execute_tool_call` in `src/agent.rs`
  - Existing JSONL events are `tool_call` before execution and `tool_result` after execution. Pending display state should not add TUI render/focus/style artifacts to sessions.
- Documentation: `README.md`
  - User-visible behavior should describe that mutating `write`/`edit` calls appear while running and resolve after completion.

## Design Summary

Use the existing lifecycle seam rather than moving tool execution or changing filesystem tools. Add a narrow pending display representation for tool starts, scoped to `write` and `edit` for transcript renderers, and enrich existing running activity metadata with safe fields.

Recommended shape:

1. Extend display summaries with a pending/running state, or add a separate `ToolStartedSummary` generated from `ToolCall` only. Prefer extending the existing summary/status helpers if it keeps renderers small and avoids duplicate metadata logic.
2. Add a pure helper such as `tool_started_summary(call: &ToolCall) -> Option<ToolDisplaySummary>` or `pending_tool_display_summary(call: &ToolCall) -> Option<ToolDisplaySummary>` that returns `Some(...)` only for `write` and `edit`.
3. Pending summary metadata must be derived only from safe arguments:
   - `write`: path label plus `bytes`/`content_bytes` from `content.len()` when available; never print `content`.
   - `edit`: path label plus `edit_count` from `edits.len()` when available; never print `oldText` or `newText`.
4. Render `OutputEvent::ToolStarted` in classic transcript renderers only when a pending summary exists, flush immediately, and later render the existing final `ToolResult`. For terminals that cannot mutate prior text, a concise `RUNNING`/`OK` or `RUNNING`/`FAIL` lifecycle is acceptable if both lines are clearly tied to the same `write <path>` / `edit <path>` operation and not formatted as independent calls.
5. Keep TUI reconciliation as an in-place update: `ToolStarted` creates the active transcript row and `ActivityEvent::Started` creates/updates the node; `ToolResult` / `ActivityEvent::Finished` updates the same call id to final status.
6. Do not send pending text to providers and do not persist pending TUI render state. `ProviderToolResult.output`, `function_call_output_item(...)`, `AgentRunOutput.tool_results`, and existing `tool_call`/`tool_result` JSONL payloads remain raw and unchanged.

No ADR is recommended if implementation remains display-event handling. An ADR would only be needed if the implementation changes provider/tool/session contracts or runtime architecture.

## Tasks

### Task 1 — Add pending display summary helpers for write/edit

**What**

- Add a pure pending-start display helper in `src/output.rs` or `src/tool_display.rs` that accepts `&ToolCall` and returns pending display data for `write` and `edit` only.
- Choose one primary label for pre-completion state; recommend reusing `running` because `ActivityStatus::Running` already exists.
- If extending `ToolStatus`, add `Running` with stable marks such as Unicode `⟳` and ASCII `RUNNING`; update status-color logic without changing success/failure behavior.
- If using a separate start-summary type, keep renderer code explicit and avoid over-generalizing all tools in this PRD.
- Include only safe metadata:
  - `write`: target path in the label via `tool_display_label(call)` plus `bytes` or `content_bytes` from `call.arguments["content"].as_str().len()` when available.
  - `edit`: target path in the label plus `edit_count` from `call.arguments["edits"].as_array().len()` when available.
- Redact labels/metadata with existing `redact_sensitive_text` paths.
- Do not include raw JSON arguments, `write.content`, `edit.oldText`, or `edit.newText` in pending metadata.

**References**

- `docs/prd/0030-pending-write-edit-tool-visibility.md` acceptance criteria for pending metadata and redaction.
- `src/output.rs`: `OutputEvent`, `ToolDisplaySummary`, `ToolStatus`, `tool_display_summary`, `tool_display_label`, `tool_metadata`, renderer status helpers.
- `src/tool_display.rs`: final block metadata behavior for `write` and `edit`.
- `src/agent/tool_continuation.rs`: `tool_activity_metadata(call, None)` for running activity labels.

**Acceptance criteria**

- Pending helper returns display data for `write` and `edit`, and `None` or equivalent no-op for other tools unless the implementer deliberately chooses a reusable internal shape that renderers gate by tool name.
- Pending `write` metadata includes safe byte/size information when content is present and does not contain the content string.
- Pending `edit` metadata includes edit count when edits are present and does not contain replacement payloads.
- Success/failure summaries remain byte-for-byte equivalent in semantics except for intentional shared enum/type changes.

**Guardrails**

- Do not change `ToolCall` provider schema, `ToolResult` shape, or tool argument validation.
- Do not add dependencies.
- Do not broaden pending transcript rendering to all tools unless necessary to keep the type coherent; PRD scope is `write`/`edit`.

**Verification**

- Add focused unit tests near the helper:
  - `pending_write_summary_uses_path_and_content_bytes_without_content`
  - `pending_edit_summary_uses_path_and_edit_count_without_payloads`
  - `pending_summary_redacts_secret_like_path_or_metadata`
  - `non_mutating_tool_has_no_pending_transcript_summary` if the helper is scoped.

### Task 2 — Render pending write/edit starts in classic transcript output

**What**

- Update `PlainOutputRenderer::render` and `RichTranscriptRenderer::render` in `src/output.rs` to handle `OutputEvent::ToolStarted` for `write` and `edit` using the pending helper.
- Plain output should emit a compact visible pending block or line before execution completes, flush immediately, and preserve newline hygiene when assistant text did not end with `\n`.
- Rich output should render a compact `Tool · write` / `Tool · edit` section with `RUNNING`/`running` status and safe metadata, then flush immediately.
- Leave final `OutputEvent::ToolResult` rendering intact so success/failure remains governed by existing final summaries.
- Ensure text-only runs and non-mutating tool starts remain unchanged in classic transcript output.

**References**

- `src/output.rs`: `PlainOutputRenderer`, `RichTranscriptRenderer`, `CliRenderer`, `render_tool`, `render_tool_block`, existing output tests.
- `src/agent.rs`: default `AgentOutputSink::output_event` currently ignores `ToolStarted`; if classic non-CLI sinks rely on this default, update the default only if needed and keep behavior display-only.
- `docs/prd/0030-pending-write-edit-tool-visibility.md` UX notes allowing a two-line lifecycle when terminal text cannot be mutated.

**Acceptance criteria**

- In transcript output, `write` starts produce visible running/pending output before the final write result is rendered.
- In transcript output, `edit` starts produce visible running/pending output before the final edit result is rendered.
- Final success/failure output still appears once and is clearly tied to the same label (`write <path>` / `edit <path>`), with no stale pending-only row at the end of the turn.
- Pending output flushes immediately.
- Assistant text before, between, and after write/edit operations remains readable.

**Guardrails**

- Do not inject pending display text into provider messages, `ProviderToolResult.output`, or JSONL sessions.
- Do not print full file contents or edit replacement payloads.
- Do not alter final tool block content or statuses outside what is needed for pending display.

**Verification**

- Add/adjust `src/output.rs` tests:
  - `plain_renderer_outputs_pending_write_before_final_result`
  - `plain_renderer_outputs_pending_edit_before_final_failure`
  - `rich_renderer_outputs_pending_write_with_safe_metadata`
  - `pending_write_edit_rendering_omits_content_oldtext_newtext`
  - a newline-hygiene assertion for assistant delta immediately followed by pending `write`.

### Task 3 — Enrich and pin Mission Control activity/transcript pending behavior

**What**

- Ensure `tool_activity_metadata(call, None)` includes safe pending fields for `write` and `edit`, matching transcript metadata where practical.
- Keep `ActivityEvent::Started { status: ActivityStatus::Running }` emitted before `execute_tool_call(...)` in `src/agent.rs`.
- Keep `MissionControlState::apply_output_event(OutputEvent::ToolStarted { .. })` creating a single active transcript row keyed by call/activity id.
- Keep `MissionControlState::apply_activity_event(ActivityEvent::Started { .. })` creating/updating a single activity node keyed by the same id.
- Confirm `ToolResult` and `ActivityEvent::Finished` update the existing transcript row/node instead of appending duplicates.
- If a call id is empty, continue using the existing `activity_id_for_call(...)` fallback and `display_call.id = activity_id` behavior so output and activity reconciliation share a stable id.

**References**

- `src/agent.rs`: tool dispatch loop around `OutputEvent::ToolStarted`, `ActivityEvent::Started`, `execute_tool_call`, `ActivityEvent::Finished`, and `OutputEvent::ToolResult`.
- `src/agent/tool_continuation.rs`: `activity_id_for_call`, `tool_activity_metadata`.
- `src/tui/state.rs`: `apply_output_event`, `start_tool_transcript`, `finish_tool_transcript`, `apply_activity_event`, `upsert_tool_result_preview`.
- `src/tui/activity.rs`, `src/tui/render_activity.rs`, `src/tui/render_transcript.rs`: display of running status and compact metadata.

**Acceptance criteria**

- TUI state has exactly one activity node for a pending-to-success `write` call and exactly one for a pending-to-failure `write` call.
- TUI state has exactly one activity node for a pending-to-success `edit` call and exactly one for a pending-to-failure `edit` call.
- TUI transcript active row is replaced by final success/failure text for the same id; no duplicate completed row is appended when the pending row exists.
- Running activity metadata includes safe `write` bytes when available and safe `edit` edit count when available.
- No TUI focus/layout/render state is serialized or routed back to providers.

**Guardrails**

- Do not increase channel capacities, event-drain loops, or alter TUI worker threading for this display-only feature.
- Do not make TUI required for print/shell/session behavior.
- Do not persist TUI-only pending state.

**Verification**

- Add `src/tui/state.rs` reducer tests:
  - `write_tool_transcript_pending_row_resolves_to_success_without_duplicate`
  - `edit_tool_transcript_pending_row_resolves_to_failure_without_duplicate`
  - `write_activity_node_starts_running_and_finishes_success_with_same_id`
  - `edit_activity_node_starts_running_and_finishes_failed_with_same_id`
  - metadata assertion that pending fields omit `content`, `oldText`, and `newText`.
- Add/adjust `src/agent/tool_continuation.rs` tests for `tool_activity_metadata(call, None)` write/edit pending metadata.

### Task 4 — Preserve provider/session/tool semantics with lifecycle tests

**What**

- Add or adjust agent-level tests to prove event ordering and raw payload preservation:
  - `OutputEvent::ToolStarted` occurs before `ToolResult` for `write` and `edit`.
  - `ActivityEvent::Started` occurs before `execute_tool_call` result handling and `ActivityEvent::Finished`.
  - Provider continuation output remains raw `ToolResult.content` and never contains pending display labels, `RUNNING`, or transcript block text.
  - Session events remain `tool_call` then `tool_result` with no new TUI styling/focus/render event.
- Use existing fake providers/tool runtimes where possible. If proving pre-completion ordering needs a slow operation, prefer a deterministic test double or sink observation over sleeping on filesystem I/O.
- Keep write/edit filesystem safety tests in `src/tools` unchanged unless an implementation accidentally affects them.

**References**

- `src/agent.rs`: existing tests around streaming tool turns, duplicate suppression, continuation, and session event order.
- `src/tools/mod.rs`, `src/tools/fs.rs`: mutation semantics to preserve.
- `src/sessions/mod.rs`: JSONL event intent.
- `tests/foundation.rs`: integration regressions if public behavior needs one broad smoke.

**Acceptance criteria**

- Automated tests demonstrate pending start events precede final result events for both `write` and `edit`.
- Automated tests demonstrate provider-facing continuation payloads are unchanged raw tool output.
- Automated tests demonstrate JSONL/session semantics are unchanged except existing `tool_call`/`tool_result` contents.
- Existing cwd/root safety and write/edit mutation tests pass unchanged.

**Guardrails**

- Do not make `write`/`edit` execute earlier than they do today relative to provider tool-call completion.
- Do not add cancellation, rollback, progress bars, approval prompts, async conversion, or mutation-lock changes.
- Do not hide failures by weakening assertions that protect provider/session behavior.

**Verification**

- Add/adjust targeted tests in `src/agent.rs`:
  - `write_tool_start_event_precedes_result_and_provider_gets_raw_output`
  - `edit_tool_start_event_precedes_failure_result_and_provider_gets_raw_error`
  - `write_edit_pending_events_do_not_change_session_tool_call_result_order`
- Run targeted tests first, then broader checks listed below.

### Task 5 — Update README and perform manual Mission Control smoke

**What**

- Update `README.md` user-facing tool/transcript documentation to state that mutating `write` and `edit` calls appear while running and resolve to success/failure.
- Keep wording concise and avoid promising progress bars, cancellation, approvals, rollback, or pending visibility for all tools.
- Manually verify Mission Control in a real TTY after implementation with prompts that trigger successful and failing `write`/`edit` calls.

**References**

- `README.md`: current user-visible CLI/tool transcript behavior.
- `docs/prd/0030-pending-write-edit-tool-visibility.md`: acceptance criteria and UX notes.
- `src/tui/AGENTS.md`: TUI behavior is display-only; critical tool lifecycle events must not be lossy.

**Acceptance criteria**

- README accurately documents the shipped write/edit pending visibility behavior.
- Manual TTY verification confirms Mission Control shows running `write`/`edit` activity promptly and resolves correctly.
- Documentation does not imply changed filesystem safety, approvals, provider payloads, or all-tool pending visibility.

**Guardrails**

- Do not update PRD status as part of implementation unless explicitly dispatched for documentation governance.
- Do not document an `mc` Cargo binary; the shipped binary remains `magi-code`.

**Verification**

- Manual TTY smoke after implementation:
  - `cargo run --bin magi-code -- --tui` with a prompt that performs a small `write`, then observe activity row running before completion and success after completion.
  - Repeat with an `edit` failure scenario, e.g. missing `oldText`, and observe failed final state without stale running row.

## Recommended Verification Commands

Run targeted tests first:

```bash
cargo test output::tests::pending
cargo test tui::state::tests::write_tool_transcript_pending_row_resolves_to_success_without_duplicate
cargo test tui::state::tests::edit_tool_transcript_pending_row_resolves_to_failure_without_duplicate
cargo test agent::tool_continuation::tests::tool_activity_metadata
cargo test agent::tests::write_tool_start_event_precedes_result_and_provider_gets_raw_output
cargo test agent::tests::edit_tool_start_event_precedes_failure_result_and_provider_gets_raw_error
```

Then run broader repository checks:

```bash
cargo fmt --check
cargo test
cargo clippy -- -D warnings
```

Manual TUI verification remains required for PRD-0030's real-terminal Mission Control acceptance criterion.

## Risks and Controls

- **Duplicate transcript entries:** Classic terminals cannot mutate old text; control by making pending and final lines use the same label/status lifecycle, and by testing TUI in-place replacement separately.
- **Secret or payload exposure:** Pending helpers must whitelist only path, byte count, and edit count; never serialize raw argument JSON.
- **Provider/session contamination:** Keep pending summaries only in `OutputEvent` rendering and `ActivityEvent` metadata; assert provider continuation/session payloads do not contain running labels or display blocks.
- **False TUI confidence:** Existing TUI already has lifecycle support; add reducer tests and manual TTY smoke to prove write/edit-specific behavior.
- **Over-broad observability change:** Gate classic transcript pending rendering to `write`/`edit` for this PRD unless a future PRD expands all tools.

## Out of Scope for Implementation

- Async runtime conversion or changing the blocking tool runtime.
- File mutation safety, cwd/root handling, absolute path policy, symlink behavior, or mutation locks.
- Cancellation, pause/resume, approvals, progress bars, byte-by-byte progress, rollback, or retries.
- New JSONL event types or persisted TUI display state.
- Pending visibility for every tool call.

## ADR Assessment

No ADR is needed for the recommended approach because it uses existing display lifecycle events and leaves provider/tool/session architecture unchanged. Create an ADR only if implementation proposes changing durable session schemas, provider-facing tool schemas, tool execution ordering, or the blocking runtime architecture.
