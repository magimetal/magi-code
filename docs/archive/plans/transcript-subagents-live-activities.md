# Transcript Subagents Live Activity Plan

## Objective

Enhance the TUI transcript entry for an active `parallel_subagents` tool call so the existing tool row is followed by one line per active subagent and up to the three most recent activity updates for each subagent, refreshed as activity events arrive.

## Grounding Evidence

- `Cargo.toml`: Rust 2021, Ratatui `0.30`, Crossterm `0.29`; keep the change compatible with existing immediate-mode rendering.
- `src/tui/AGENTS.md`: `MissionControlState` is display-only; critical tool lifecycle/results must not be lossy; preview deltas may drop; do not increase channel capacity, subagent limits, or event-drain loops for display polish.
- `src/tui/state.rs`: active tool transcript rows are tracked by `active_tool_transcripts: HashMap<ActivityId, ActiveToolTranscript>` and updated by `start_tool_transcript`, `update_tool_transcript`, `finish_tool_transcript`, and `apply_activity_event`.
- `src/tui/state.rs`: current activity handling already receives `SubagentBatch`, `SubagentTask`, child `Tool`, and `Assistant` lifecycle/preview events and updates the active tool row with coarse progress such as `running`, `current: ...`, and child completion counts.
- `src/tui/transcript.rs`: transcript entries can contain newlines, are sanitized through `sanitize_preview`, and are capped by entry count, not visual rows.
- `src/tui/render_transcript.rs`: tool transcript bodies are rendered by splitting body lines and indenting each line, so a multi-line `tool: ...` entry can display nested subagent lines without a new widget.
- `src/subagents/mod.rs`: `run_parallel_subagents` emits a parent `SubagentBatch` using the parent tool activity id and emits each task as `batch_id/gN`; `SubagentActivitySink` emits assistant/tool child activity events under the task id.
- `src/tool_display.rs`: `parallel_subagents` transcript/detail metadata already includes task count, task ids, identities, concurrency, and safe aggregate summary handling; no raw child outputs should be added to the transcript.

## Design Summary

Keep the enhancement inside display-state/event-reducer code. Extend the active transcript tracking for `parallel_subagents` tool calls so the transcript row owns a small display snapshot:

- the existing top line (`⟳ <tool label> · <status/progress>`),
- active/running subagent task rows keyed by activity id (`g1`, `g2`, ...),
- a bounded deque of the three most recent sanitized activity summaries per active subagent.

Use existing `ActivityEvent` delivery to update this snapshot in real time. `Started`, `FinalPreview`, and `Finished` are critical and should drive reliable activity rows; `Delta` can optionally update assistant/tool activity summaries but must remain best-effort and bounded. The transcript entry itself is rewritten in place whenever the active snapshot changes. On `ToolResult`, replace the active multi-line row with the existing final single-line transcript summary so completed tools do not leave stale live-only display state.

Do not change provider payloads, session JSONL, subagent scheduling/concurrency/nesting, tool schemas, or channel capacity. This is a TUI display-only reducer/rendering change.

## Tasks

### Task 1 — Model live subagent transcript state

**What**

- Replace or extend `src/tui/state.rs::ActiveToolTranscript` so active tool entries can optionally hold live `parallel_subagents` display state.
- Add display-only structs such as `ActiveSubagentTranscript` and `RecentActivity` near `ActiveToolTranscript`.
- Store only sanitized display strings, activity ids, status, and a bounded recent-activity list of length three per subagent.
- Mark a tool transcript as subagent-aware only when the started tool call name is `parallel_subagents`; other tools keep current single-line behavior.

**References**

- `src/tui/state.rs`: `ActiveToolTranscript`, `active_tool_transcripts`, `start_tool_transcript`, `retain_valid_active_tool_transcripts`.
- `src/tui/transcript.rs`: `sanitize_preview` and transcript entry format.
- `src/output.rs`: `ActivityId`, `ActivityKind`, `ActivityStatus`.

**Acceptance criteria**

- Active `parallel_subagents` rows can store multiple subagent rows and exactly the three most recent activity summaries per subagent.
- Non-subagent tools preserve current transcript text and update behavior.
- All stored transcript text is sanitized before insertion into `state.transcript`.
- New state remains TUI display-only and is not serialized.

**Guardrails**

- Do not change `ToolResult`, `OutputEvent`, provider messages, JSONL session schemas, or subagent result JSON.
- Do not increase transcript retention limits or event channel capacity.
- Do not store raw tool outputs or child secret-bearing payloads in the transcript snapshot.

**Verification**

- Add focused reducer tests in `src/tui/state.rs` for state initialization and non-subagent no-op behavior.
- Targeted command: `cargo test tui::state::tests::parallel_subagents_transcript`

### Task 2 — Initialize subagent-aware active rows from tool start

**What**

- Change `MissionControlState::apply_output_event(OutputEvent::ToolStarted { ... })` / `start_tool_transcript` to pass enough call information to identify `parallel_subagents` starts.
- Parse safe task metadata from `ToolCall.arguments.tasks`: task count, generated ids `g1..gN`, optional agent/identity labels if already safe after redaction.
- Render the initial transcript entry as the current line plus placeholder subagent rows, for example:
  - `⟳ parallel_subagents ... · starting`
  - `  ├─ g1 · queued`
  - `  └─ g2 · queued`
- Keep formatting plain text so existing transcript rendering/wrapping handles it.

**References**

- `src/tui/state.rs`: `apply_output_event`, `start_tool_transcript`, `update_tool_transcript`.
- `src/tool_display.rs`: existing task id/identity metadata conventions.
- `src/tui/render_transcript.rs`: `append_transcript_entry_lines` for multi-line tool bodies.

**Acceptance criteria**

- Starting a `parallel_subagents` tool creates one transcript entry containing the existing top row and one row per requested subagent.
- Starting any other tool still creates the existing single active row.
- Placeholder labels are bounded and redacted; long intent/agent/identity text cannot flood the transcript.

**Guardrails**

- Do not expose full subagent task context or child prompt text in the transcript.
- Do not alter the provider-visible tool arguments or tool display summary.
- Do not add a new rendering widget for this scoped behavior.

**Verification**

- Unit test: applying `ToolStarted` for `parallel_subagents` with two tasks yields one multi-line `tool:` transcript entry containing `g1` and `g2`.
- Unit test: applying `ToolStarted` for `read` still yields the old one-line shape.

### Task 3 — Update rows from subagent activity lifecycle events

**What**

- In `MissionControlState::apply_activity_event`, detect activity ids that belong to an active `parallel_subagents` transcript.
- Map child ids using the existing hierarchy: the parent tool activity id is the batch id; subagent tasks are `batch/gN`; descendants live under `batch/gN/...`.
- On `ActivityEvent::Started` for `ActivityKind::SubagentTask`, mark that subagent running and add a recent activity summary based on `metadata.label`.
- On descendant `Started` events, append a concise activity summary under that subagent, such as `tool: read file.txt`, `assistant`, or `current: <label>`.
- On `ActivityEvent::FinalPreview`, append a concise final summary from metadata/detail/status rather than the full preview body.
- On `ActivityEvent::Finished` for a subagent task, mark it success/failed/canceled and append a final status summary.
- After each relevant lifecycle update, rewrite the active transcript entry in place.

**References**

- `src/tui/state.rs`: `apply_activity_event`, `activity_child_progress`, `update_tool_transcript`, `aggregate_parent_status`.
- `src/output.rs`: `ActivityEvent`, `ActivityKind`, `ActivityMetadata`.
- `src/subagents/mod.rs`: task activity id shape and child activity emission.

**Acceptance criteria**

- Active subagent rows update without waiting for the final `parallel_subagents` tool result.
- Each active subagent shows at most three recent activity lines.
- Activity updates for non-active or already-finished tool transcripts are ignored safely.
- Existing activity tree/detail behavior remains unchanged.

**Guardrails**

- Do not make `ActivityEvent::Delta` critical or rely on it for required final state.
- Do not rewrite parent/child relationships in the activity tree to support transcript display.
- Do not duplicate full child tool output, assistant text, hidden reasoning, raw SSE, or credentials into the transcript.

**Verification**

- Unit test: started task plus three descendant activities produces the expected three recent activity lines.
- Unit test: four descendant activities evict the oldest and retain the three newest.
- Unit test: failed subagent task updates its row to failed and preserves bounded recent activity lines.

### Task 4 — Preserve final transcript behavior when the tool completes

**What**

- Keep `finish_tool_transcript` as the point that removes active display tracking and replaces the live multi-line entry with `transcript_tool_row(call, summary)`.
- Ensure `ToolResult` for `parallel_subagents` still stores final detail via `format_tool_block`/safe summary in activity detail, not raw child result JSON.
- Add tests that live subagent rows disappear or are replaced by the final summary when the parent tool result arrives.

**References**

- `src/tui/state.rs`: `apply_output_event(OutputEvent::ToolResult)`, `finish_tool_transcript`, `transcript_tool_row`.
- `src/tool_display.rs`: `parallel_subagents_safe_output` and redaction tests.

**Acceptance criteria**

- While running, transcript shows the live expanded subagent/activity view.
- After completion, transcript shows the existing final tool summary row and no stale `queued`/`running` live rows.
- Final `parallel_subagents` detail remains safe aggregate output and does not leak child output/error JSON.

**Guardrails**

- Do not change the final plain/shell output format outside TUI active transcript behavior.
- Do not persist live transcript expansion state to sessions.
- Do not remove existing `parallel_subagents` safe-output redaction coverage.

**Verification**

- Unit test: start `parallel_subagents`, apply subagent activity, then apply `ToolResult`; assert final transcript entry contains the final summary and omits live child rows.
- Existing safety command: `cargo test tool_display::tests::parallel_subagents_tool_block_does_not_leak_child_secret_payloads`

### Task 5 — Rendering, scrolling, and selection compatibility

**What**

- Confirm existing transcript rendering handles multi-line tool entries without changes; update only if tests show line indentation or selection visual text is wrong.
- If needed, add narrow tests around `transcript_visual_text_with_active_assistant` or transcript rendering helpers to prove multi-line tool entries remain selectable/copyable.
- Avoid render-time state mutation; all real-time updates should be in `MissionControlState` reducers.

**References**

- `src/tui/render_transcript.rs`: `transcript_lines`, `append_transcript_entry_lines`.
- `src/tui/transcript.rs`: `transcript_entry_visual_text_with_label`, `ratatui_wrapped_visual_rows`, selection helpers.
- `src/tui/input.rs`: transcript viewport/scroll behavior if visual row counts need test coverage.

**Acceptance criteria**

- Multi-line active tool entries render under the existing `⚙ Tool` label with readable indentation.
- Transcript scroll overflow and selection/copy text continue to account for all visual rows.
- Small terminal widths wrap rather than panic or corrupt state.

**Guardrails**

- Do not introduce a new Ratatui component or terminal lifecycle changes.
- Do not print ANSI/control sequences into the TUI.
- Do not mutate state from render functions.

**Verification**

- Add a focused helper/render test only if current tests do not cover multi-line transcript entries.
- Manual smoke after implementation: in TUI, trigger `parallel_subagents` with at least two subagents; verify live rows update and scroll/copy still work.

### Task 6 — End-to-end verification and documentation decision

**What**

- Run focused tests first, then broad Rust checks.
- Update README only if existing documentation describes the transcript subagents row in a way that would become inaccurate; otherwise no documentation change is required.
- Do not create a PRD/ADR unless implementation scope expands into durable event schema, provider/tool contract, session persistence, or subagent scheduling changes.

**References**

- `README.md` only if behavior is documented there.
- `docs/prd/README.md` and `docs/adr/README.md` only if governance triggers are reached.
- Project verification commands from `AGENTS.md`.

**Acceptance criteria**

- Focused tests cover initialization, live real-time updates, three-activity bounding, final replacement, redaction, and non-subagent regressions.
- `cargo fmt --check`, `cargo check`, and focused tests pass.
- No changes widen tool safety, provider loops, event channels, subagent limits, or session schemas.

**Guardrails**

- Do not add dependencies.
- Do not run live provider/OAuth smoke tests as default verification.
- Do not document, fixture, or snapshot real credentials or account ids.

**Verification**

```sh
cargo test tui::state::tests::parallel_subagents_transcript
cargo test tool_display::tests::parallel_subagents_tool_block_does_not_leak_child_secret_payloads
cargo fmt --check
cargo check
```

If test names differ after implementation, run the closest focused tests for `src/tui/state.rs`, `src/tui/transcript.rs`, and `src/tool_display.rs`, then run `cargo fmt --check` and `cargo check`.

## Open Risks / Unknowns

- **Observed:** Current TUI state already updates the active tool transcript row from activity events, but only as one coarse status string.
- **Observed:** Existing transcript renderer can display multi-line tool bodies, making a reducer-only implementation plausible.
- **Observed:** `ActivityEvent::Delta` is best-effort; final correctness should come from critical lifecycle/final-preview/finished events, with deltas treated as optional live texture.
- **Inferred:** The smallest safe design is to keep the live activity snapshot in `MissionControlState` and rewrite the active transcript entry in place.
- **Unknown:** Exact desired line wording/icons; implementation should choose terse Matrix-compatible text and keep tests semantic enough to avoid overfitting symbols.

## Self-Review Notes

- Each task includes what, exact references, acceptance criteria, guardrails, and verification.
- The plan is scoped to TUI display state and transcript rendering; it does not change provider execution, tool schemas, session persistence, or subagent safety limits.
- The requested real-time behavior is driven by existing activity events rather than broader channels. Sensible. Less exciting than adding a reactor core, but safer.
