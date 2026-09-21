# Live TUI Streaming for Assistant and Tool Events Implementation Plan

## Objective

Implement PRD-0005: make `mc --tui` show assistant deltas, tool lifecycle/status, and safe focused-detail previews as soon as runtime events are observable, while preserving classic shell, `--print`, provider auth, provider continuation payloads, JSONL session semantics, and existing tool/subagent bounds.

## Architecture Read / Current Baseline

Observed from repository inspection on 2026-05-15:

- `src/agent.rs` already streams provider `ProviderEvent::TextDelta` into `OutputEvent::AssistantDelta`, records `assistant_chunk`, records final `assistant_output`, records `tool_call`/`tool_result`, and emits `ActivityEvent::Started`/`Finished` around tool dispatch without changing provider continuation items.
- `src/output.rs` already defines the display-event contract: `OutputEvent`, `ActivityEvent`, `ActivityId`, `ActivityKind`, `ActivityStatus`, `ActivityMetadata`, `ToolDisplaySummary`, `ActivitySender`, and `ToolDispatchContext`.
- `src/tui/events.rs` already implements `TuiOutputSink`: assistant deltas are best-effort; user prompt/session/tool-result events are critical; activity events are forwarded through the activity sender.
- `src/tui/mod.rs` already uses a bounded `crossbeam-channel`, `send_critical`, `send_best_effort`, a low-latency 5ms event poll interval, a worker thread for provider execution, and a reducer-driven render loop.
- `src/tui/state.rs` already accumulates assistant deltas into a single transcript line, creates/upserts activity nodes, bounds transcript lines to 500, bounds preview text to 4000 chars, strips control sequences, and heuristically redacts long token-like strings.
- `src/tui/render.rs` already has transcript, activity tree, selected-detail, prompt, status, and help regions.
- `src/tools/mod.rs` bash/shell execution currently returns final captured stdout/stderr in `ToolResult`; there is no observed live process-output event stream.
- `docs/adr/0007-opt-in-ratatui-mission-control-tui.md` accepts the existing display-event/channel architecture and explicitly describes live bash stdout/stderr as follow-up scope unless a later implementation changes that architecture.

## PRD Open-Question Decisions for v1

- **Bash/shell stdout/stderr preview:** v1 will not implement true live process stdout/stderr streaming. The TUI will show running status immediately and, when the final `ToolResult` arrives, show a bounded credential-safe preview in the focused details pane. This is the lowest-risk path because live process streaming requires `src/tools/mod.rs` process I/O changes outside the current final-output tool contract.
- **Details preview truncation:** keep a conservative default cap of **4000 displayed chars per activity** using front truncation with an ellipsis, plus control-sequence stripping and token-like redaction. If the implementation adds explicit UI copy, it should label previews as truncated when truncation occurs.
- **Assistant delta coalescing:** coalesce deltas at the TUI event-loop/redraw boundary. Drain all pending events before each redraw and render the accumulated transcript once per poll tick; do not redraw per token.
- **parallel_subagents:** v1 is aggregate-only unless existing parent-visible activity IDs already emit child rows without new orchestration work. Do not increase task count, concurrency, or nesting depth.

## ADR Needed Verdict

No new ADR is required if implementation stays inside the accepted ADR-0007 display-event model: bounded `crossbeam-channel`, display-only `OutputEvent`/`ActivityEvent`, no async runtime rewrite, no provider/tool contract change, and no new dependencies. An ADR update or superseding ADR is required only if the implementation adds live process-output streaming from `src/tools/mod.rs`, changes runtime/channel architecture, changes provider continuation contracts, or introduces new persistence semantics.

## Task 1 — Lock PRD-0005 Event Contract and Delivery Policy

### What

Clarify and tighten the existing display event flow so PRD critical events cannot be silently lost, while high-volume deltas/previews remain best-effort and final state remains readable.

Implementation steps:

1. Review `src/output.rs`, `src/tui/events.rs`, `src/tui/mod.rs`, and `src/agent.rs` for all current `OutputEvent` and `ActivityEvent` paths.
2. Keep critical delivery for `UserPrompt`, `ToolResult`, `ActivityEvent::Started`, `ActivityEvent::Finished`, diagnostics/errors, and `Done` via `send_critical`.
3. Keep high-volume delivery for `AssistantDelta` and `ActivityEvent::Delta` best-effort via `send_best_effort`.
4. If `send_critical` fails in `TuiOutputSink` or the provider worker, surface the error to the run result/status rather than dropping it.
5. Document in code comments near `send_critical`/`send_best_effort` that this policy is PRD-0005 behavior, not a generic queue convenience.

### References

- `docs/prd/0005-live-tui-streaming-assistant-tool-events.md`
- `src/output.rs`
- `src/tui/events.rs`
- `src/tui/mod.rs`
- `src/agent.rs`

### Acceptance Criteria

- Critical events listed in PRD-0005 have blocking/timeout send behavior and return or surface actionable errors on delivery failure.
- Best-effort assistant/tool preview deltas may be dropped only before final transcript/result state is available.
- Provider-facing continuation payloads remain built from raw `ProviderToolResult` and conversation items, not TUI text.

### Guardrails

- Do not add `as any`-style type escapes or suppress Rust errors.
- Do not record TUI lifecycle or render state into sessions.
- Do not change provider auth, request schemas, endpoints, or streaming parsers unless a defect blocks already-defined events.

### Verification

- `cargo test tui::tests::best_effort_drops_when_channel_is_full`
- `cargo test tui::tests::critical_reports_saturation_without_deadlock`
- `cargo test tui::tests::drain_tui_events_applies_all_pending_events`
- `cargo test agent::tests`

## Task 2 — Assistant Delta Transcript Streaming Without Duplication

### What

Ensure assistant text appears during provider streaming in the TUI transcript and is not duplicated when the final assistant output is recorded.

Implementation steps:

1. Inspect `src/agent.rs` provider event handling to confirm every `ProviderEvent::TextDelta` calls `OutputEvent::AssistantDelta` before final `assistant_output` recording.
2. In `src/tui/state.rs`, preserve or strengthen `append_assistant_delta` so consecutive deltas append to the active assistant transcript message.
3. Add turn-boundary logic if needed so `UserPrompt`, `ToolResult`, diagnostics, or a new assistant segment after tool execution starts a readable boundary instead of merging unrelated text.
4. Avoid rendering `assistant_output` as a separate TUI output event unless it is needed only for reconciliation; final output must not duplicate streamed text.
5. If best-effort deltas are dropped under channel pressure, ensure final assistant readable state is still available or add a non-duplicating reconciliation event before `Done`.

### References

- `src/agent.rs`
- `src/tui/events.rs`
- `src/tui/state.rs`
- `src/tui/render.rs`
- `src/sessions/mod.rs`

### Acceptance Criteria

- PRD: assistant deltas are visible in TUI during the provider stream before final assistant output is recorded.
- PRD: assistant text is not duplicated when the provider turn completes.
- PRD: event ordering remains readable for assistant-before-tools and assistant-after-tools turns.
- JSONL keeps existing `assistant_chunk`/`assistant_output` semantics without TUI markers.

### Guardrails

- Do not change classic `PlainOutputRenderer`/`RichTranscriptRenderer` behavior outside `--tui`.
- Do not add final-output transcript events that duplicate streamed deltas.
- Do not persist TUI-only transcript boundaries.

### Verification

- `cargo test tui::state::tests::consecutive_assistant_deltas_append_to_one_transcript_message`
- `cargo test tui::state::tests::user_prompt_starts_new_transcript_boundary_after_assistant_delta`
- Add/maintain a reducer test for assistant-before-tool, tool-result boundary, assistant-after-tool ordering.
- `cargo test output::tests::rich_renderer_outputs_transcript_sections_without_duplicate_assistant`

## Task 3 — Tool Start/Finish Nodes and Final Detail Preview

### What

Make each built-in tool visible in the activity tree when it starts, then transition it to success/failure and populate focused details with safe metadata and bounded final output preview when available.

Implementation steps:

1. In `src/agent.rs`, keep `ActivityEvent::Started` immediately before `execute_tool_call` and `ActivityEvent::Finished` immediately after tool execution.
2. Extend `tool_activity_metadata` or the finish path so completed tool nodes can expose safe final preview text in `ActivityEvent::Delta` or node preview before/at `Finished`.
3. Use `tool_display_summary` metadata from `src/output.rs` for safe labels/fields; avoid raw arguments for sensitive keys.
4. In `src/tui/state.rs`, ensure start upserts are stable, duplicate starts do not reset user expansion, finish-before-start remains safe, and preview remains sanitized/bounded.
5. In `src/tui/render.rs`, show selected details with status, kind, safe metadata fields, and preview. If preview is truncated, include a visible truncation hint.

### References

- `src/agent.rs`
- `src/output.rs`
- `src/tui/state.rs`
- `src/tui/render.rs`
- `src/tools/mod.rs`
- `src/tool_display.rs`

### Acceptance Criteria

- PRD: tool nodes appear when a tool starts, before final result is available.
- PRD: tool nodes transition from running to success/failure when the tool finishes.
- PRD: focused details pane updates with relevant metadata and safe recent output/preview where runtime events provide it.
- PRD: `read`, `bash`/`shell`, `edit`, `write`, `ffgrep`, and `parallel_subagents` aggregate results are covered.
- Preview is bounded, control-sequence-safe, and credential-safe under the project’s existing best-effort secret hygiene.

### Guardrails

- Do not alter `ToolResult.content` sent to providers or recorded in JSONL.
- Do not stream hidden reasoning, raw SSE payloads, auth headers, access tokens, API keys, or account ids.
- Do not broaden tool permissions, cwd scoping, mutation locks, or dispatch names.

### Verification

- `cargo test tui::state::tests::lifecycle_expansion_and_duplicate_start_are_stable`
- `cargo test tui::state::tests::finish_before_start_creates_minimal_node`
- `cargo test tui::state::tests::preview_is_sanitized_and_bounded`
- Add/maintain reducer tests for final tool preview appearing in selected details and metadata fields rendering safely.
- `cargo test output::tests::bash_summary_is_deterministic`
- `cargo test output::tests::edit_summary_uses_path_and_edit_count_without_payloads`
- `cargo test output::tests::write_and_ffgrep_summaries_use_safe_metadata`

## Task 4 — Bash/Shell v1 Running Status and Final Preview

### What

Document and implement the v1 bash/shell behavior selected above: running status while the command executes, then bounded final stdout/stderr preview when the final `ToolResult` arrives.

Implementation steps:

1. Keep `src/tools/mod.rs` bash/shell command execution contract unchanged: final captured content and metadata only.
2. Ensure `src/agent.rs` emits `ActivityEvent::Started` before bash/shell dispatch and `Finished` plus final preview after dispatch.
3. In `src/tui/render.rs`, keep explicit UI copy/status that live bash stdout/stderr is deferred/follow-up, or replace it with clearer wording: `bash preview: final output only`.
4. Ensure details preview is sourced from sanitized display state, not from provider continuation rendering.
5. Document the v1 limitation after implementation in `README.md` if the implementation task includes docs updates.

### References

- `src/tools/mod.rs`
- `src/agent.rs`
- `src/tui/mod.rs`
- `src/tui/render.rs`
- `README.md`
- `docs/adr/0007-opt-in-ratatui-mission-control-tui.md`

### Acceptance Criteria

- PRD: bash/shell v1 behavior is defined in this plan.
- During bash/shell execution, the activity tree shows running status promptly.
- After bash/shell completion, details show bounded final output preview and status.
- Classic shell and `--print` bash output behavior are unchanged.

### Guardrails

- Do not change process spawning/I/O architecture in this implementation slice.
- Do not add live stdout/stderr threads unless a separate ADR/update approves the runtime contract change.
- Do not redact arbitrary user file contents beyond existing secret-hygiene boundaries; only strip controls and token-like credential material for display preview.

### Verification

- Add/maintain state/render tests proving bash node shows running before completion and final preview after completion.
- `cargo test tools::tests`
- `cargo test shell::tests`
- Manual TTY: run `mc --tui`, submit a prompt that triggers `bash`/`shell`, verify running status appears before final result and final preview appears after completion.

## Task 5 — Event Ordering, Redraw Coalescing, and Responsiveness

### What

Keep visible updates fast without excessive redraw or provider/tool starvation.

Implementation steps:

1. Preserve `LOW_LATENCY_EVENT_POLL_INTERVAL` at <= 10ms unless measurements justify another value.
2. Drain all pending TUI events before each redraw so assistant deltas coalesce naturally per tick.
3. Do not block provider/tool execution on best-effort high-volume deltas.
4. Keep the bounded channel size explicit and document why critical events use timeout send.
5. Add tests that apply interleaved events: user prompt, assistant delta, tool start, tool finish/result, continuation assistant delta, done/error.

### References

- `src/tui/mod.rs`
- `src/tui/events.rs`
- `src/tui/state.rs`
- `src/tui/render.rs`

### Acceptance Criteria

- PRD: ordering remains readable for assistant text before tools, multiple sequential tools, and assistant text after tools.
- PRD: high-volume deltas may be coalesced/dropped only in ways that preserve final readable state and keep TUI responsive.
- Redraws happen after event drain, not once per token.

### Guardrails

- Do not busy-spin the TUI loop.
- Do not make critical events best-effort.
- Do not introduce async runtime or broad concurrency refactors.

### Verification

- `cargo test tui::tests::input_poll_interval_keeps_output_latency_bounded`
- Add/maintain ordering reducer tests for multi-tool and assistant-after-tool scenarios.
- Add/maintain event-drain tests proving multiple pending events produce one changed state before redraw.

## Task 6 — parallel_subagents Aggregate Lifecycle Only

### What

Show parent-visible aggregate lifecycle/status for `parallel_subagents` without increasing task, concurrency, or nesting limits.

Implementation steps:

1. Inspect `src/subagents/mod.rs`, `src/tools/mod.rs`, and current `ToolDispatchContext` use for parent-visible activity sender paths.
2. Keep the parent `parallel_subagents` tool row as the required v1 aggregate status.
3. Add child rows only if existing parent-visible IDs and activity events already make this cheap and do not require child-session transcript streaming.
4. Preserve existing subagent task count, concurrency, cwd safety, model/auth parity, and nesting depth behavior.
5. Ensure aggregate result preview is bounded and sanitized like other tool previews.

### References

- `src/subagents/mod.rs`
- `src/tools/mod.rs`
- `src/agent.rs`
- `src/output.rs`
- `src/tui/state.rs`

### Acceptance Criteria

- PRD: `parallel_subagents` shows parent-visible aggregate lifecycle/status.
- Existing task/concurrency/nesting limits are not exceeded or relaxed.
- Child-session internals are not streamed into the parent TUI in v1.

### Guardrails

- Do not increase max subagent tasks or concurrency.
- Do not bypass subagent cwd/auth/tool safety boundaries.
- Do not persist child UI render state in parent JSONL.

### Verification

- `cargo test subagents::tests`
- Add/maintain a TUI state test for aggregate `SubagentBatch` or parent tool lifecycle if existing activity events expose that kind.
- Manual TTY: run a prompt that triggers `parallel_subagents`; verify parent-visible aggregate status/result only.

## Task 7 — Session, Provider, and Classic CLI Preservation

### What

Prove the TUI feature is display-only and does not regress non-TUI behavior.

Implementation steps:

1. Re-check `src/sessions/mod.rs` recording call sites for `user_input`, `assistant_chunk`, `assistant_output`, `tool_call`, `tool_result`, diagnostics, context/cache, and compaction.
2. Confirm no TUI-only labels, box drawing, focus state, expansion state, status marks, or preview truncation markers enter JSONL.
3. Confirm provider continuation still uses `ProviderToolResult.output = ToolResult.content` and raw conversation items from `src/agent.rs`.
4. Confirm `src/shell.rs` classic REPL and `src/cli/mod.rs` `--print`/trailing prompt paths do not instantiate the TUI sink.

### References

- `src/agent.rs`
- `src/providers/mod.rs`
- `src/providers/request.rs`
- `src/sessions/mod.rs`
- `src/shell.rs`
- `src/cli/mod.rs`
- `tests/foundation.rs`

### Acceptance Criteria

- PRD: provider-facing continuation payloads remain raw runtime content.
- PRD: JSONL session files retain existing semantics and contain no TUI-only render artifacts.
- PRD: classic interactive shell, `--print`, trailing prompt mode, and non-TTY behavior remain unchanged.
- PRD: no provider credential/account material is introduced into TUI metadata or diagnostics.

### Guardrails

- Do not touch provider auth precedence or credential loading except to fix a directly observed bug.
- Do not modify public session schema for TUI state.
- Do not route non-TUI output through ratatui/crossterm.

### Verification

- `cargo test foundation`
- `cargo test sessions::tests`
- `cargo test cli::tests`
- `cargo test shell::tests`
- `cargo test output::tests`
- Manual: compare `mc`, `mc --print "hello"`, `mc "hello"`, and redirected output before/after implementation for absence of TUI control sequences.

## Task 8 — Documentation and Manual TTY Verification

### What

Document shipped behavior and execute real-terminal checks that automated reducer tests cannot prove.

Implementation steps:

1. Update `README.md` after implementation with: `mc --tui` live assistant deltas, tool start/finish statuses, final details preview, and v1 bash/shell final-preview-only limitation.
2. Cross-reference PRD-0005 and ADR-0007 in the implementation summary.
3. Perform manual TTY checks for prompt submission, live assistant transcript updates, tool status transitions, details pane updates, completion/error handling, and terminal restoration.
4. Record whether ADR-0007 remains sufficient or an ADR update became necessary.

### References

- `README.md`
- `docs/prd/0005-live-tui-streaming-assistant-tool-events.md`
- `docs/adr/0007-opt-in-ratatui-mission-control-tui.md`
- `src/tui/terminal.rs`
- `src/tui/input.rs`
- `src/tui/render.rs`

### Acceptance Criteria

- README describes TUI live streaming behavior and bash/shell v1 limitation accurately.
- Manual TTY verification confirms terminal restoration on normal exit and error handling.
- ADR-needed verdict is explicitly included in the implementation report.

### Guardrails

- Do not over-document unimplemented live bash stdout/stderr streaming.
- Do not claim manual verification without real terminal evidence.
- Do not change documentation governance artifacts under `docs/prd/` or `docs/adr/` in implementation mode unless separately dispatched under document-authoring rules.

### Verification

- `cargo test tui::tests`
- `cargo test tui::state::tests`
- `cargo test tui::render::tests`
- Manual TTY checklist:
  - `mc --tui` launches and exits cleanly.
  - Prompt submission shows user prompt and live assistant deltas.
  - Tool start appears before final result.
  - Tool finish updates success/failure.
  - Details pane updates with metadata and bounded safe preview.
  - Error status is actionable and terminal is restored.

## Recommended Implementation Sequence

1. Delivery policy and event-contract comments/tests (`src/tui/events.rs`, `src/tui/mod.rs`).
2. Assistant delta reducer ordering/deduplication tests (`src/tui/state.rs`).
3. Tool final-preview state plumbing and rendering (`src/agent.rs`, `src/tui/state.rs`, `src/tui/render.rs`).
4. Bash/shell v1 status/final-preview copy (`src/tui/mod.rs`, `src/tui/render.rs`, optional `README.md`).
5. Interleaved ordering/coalescing tests (`src/tui/mod.rs`, `src/tui/state.rs`).
6. `parallel_subagents` aggregate confirmation/tests (`src/subagents/mod.rs`, `src/tools/mod.rs`, `src/tui/state.rs`).
7. Preservation tests for sessions/provider/classic CLI.
8. Full automated verification and manual TTY checklist.

## Impacted Files

Likely implementation files:

- `src/agent.rs`
- `src/output.rs`
- `src/tui/events.rs`
- `src/tui/mod.rs`
- `src/tui/state.rs`
- `src/tui/render.rs`
- `src/tools/mod.rs` (inspection only unless a defect blocks final preview)
- `src/subagents/mod.rs` (inspection or aggregate-status tests)
- `src/sessions/mod.rs` (inspection/tests only)
- `src/shell.rs` (preservation tests only)
- `src/cli/mod.rs` (preservation tests only)
- `tests/foundation.rs`
- `README.md` (post-implementation behavior documentation)

## Full Implementation Verification Command Set

Run targeted checks first, then broader Rust checks:

```bash
cargo test tui::tests
cargo test tui::state::tests
cargo test tui::render::tests
cargo test output::tests
cargo test agent::tests
cargo test tools::tests
cargo test subagents::tests
cargo test sessions::tests
cargo test shell::tests
cargo test cli::tests
cargo test foundation
cargo test
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

Manual TTY verification is required after automated checks because PRD-0005 includes live redraw, prompt submission, terminal restoration, and runtime visual behavior.

## Key Assumptions

- Existing TUI modules are the intended implementation surface for PRD-0005 and should be extended rather than replaced.
- PRD-0005 can be satisfied in v1 without changing provider auth, provider streaming parsers, or process I/O architecture.
- Final `ToolResult.content` is acceptable as the source for completed tool preview after sanitization/truncation.
- Existing `ActivityEvent::Started`/`Finished` around tool dispatch is close enough to the desired runtime event model; missing detail-preview plumbing is the main gap.

## Open Risks / Unknowns

- Best-effort assistant delta drops can make transcript text incomplete unless a non-duplicating final reconciliation mechanism exists; implementation should decide based on current channel behavior and tests.
- The current redaction heuristic is not full secret detection. It reduces accidental credential exposure but cannot guarantee arbitrary command/file output redaction.
- If `parallel_subagents` already emits child activity in a way not seen from the high-level inspection, implementation may choose cheap child rows, but aggregate-only remains the default.
- Real TTY behavior may expose redraw/focus/scroll issues that reducer tests will not catch.
