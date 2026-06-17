# GLM5.2 Activity / Transcript Turn Parsing Optimization Plan

## Objective

Reduce Mission Control activity/transcript visual churn for GLM5.2 multi-step turns by grouping primary reasoning into one turn-scoped activity track, preserving tool/activity ordering, and deferring higher-risk pacing/provider metadata changes unless tests prove they are still needed.

## Documentation Decisions

- PRD: skipped. Bugfix/display-quality repair for existing reasoning/tool activity behavior; no new user-facing product surface.
- RFC: skipped. Root causes and design direction are already confirmed; one surgical path fits current TUI/runtime architecture.
- ADR: skipped. No persistence schema, provider contract, public API, dependency, or runtime architecture change.

## Current Evidence

Observed:
- `src/tui/events/mod.rs::TuiOutputSink` currently turns each non-empty `ThinkingSummaryComplete` line into a separate root `ActivityKind::Assistant` node with IDs `reasoning/{count}`.
- `src/subagents/activity.rs::emit_reasoning_summary_lines` groups multiple reasoning lines into one node labelled `reasoning summaries ×N` and updates the same node in place.
- `src/tui/state/mod.rs::append_thinking_delta` / `reconcile_thinking_summary` already keep transcript thinking rows in one active row until completion.
- `src/agent/tool_lifecycle.rs::emit_tool_started` currently emits `OutputEvent::ToolStarted` before `ActivityEvent::Started`, so TUI transcript row can appear before matching activity node.
- `src/tui/controller/drain.rs` flushes pending visual pacer state on `ThinkingSummary*`, `ToolStarted`, `ToolResult`, `ActivityEvent::Started`, `FinalPreview`, and `Finished`.
- `src/tui/state/activity_state.rs` preserves insertion order and updates duplicate `Started` IDs in place, so a stable reasoning ID can update without root reorder.
- `src/tui/sessions/history.rs` replays `reasoning_summary` events into transcript only; JSONL event shape need not change to improve replay display.

Inferred:
- GLM5.2's repeated per-tool-iteration `reasoning_content` should be treated as multiple summary chunks for the same user turn, not separate root activities.
- Ordering pop is mostly event sequencing and node creation timing, not DFS sorting; changing Activity tree sorting is wrong fix.

## Implementation Tasks

### 1. Replace primary reasoning line roots with one turn-scoped grouped activity

**What**
- Replace `TuiOutputSink.reasoning_summary_count: usize` and `emit_primary_reasoning_summary_lines` with primary reasoning group state.
- On `OutputEvent::ThinkingSummaryComplete { text }`, collect trimmed non-empty lines.
- If no active primary reasoning group exists for current prompt run, create group ID `reasoning/1` before namespace application.
- Append new lines to group, then emit `ActivityEvent::Started` with same group ID on every complete summary.
- Use metadata matching existing grouped detail rendering:
  - `label = "reasoning summaries ×{line_count}"`
  - `detail = Some(numbered lines)`
  - `kind = ActivityKind::Assistant`
  - `status = ActivityStatus::Success`
  - `parent_id = None`
- Do not close group on `ToolStarted` / `ToolResult`; GLM5.2 reasoning before each tool iteration is still same user turn.
- Close/reset only when a new `TuiOutputSink` is created for next prompt run, or if implementation needs a defensive close after assistant text starts.

**Where**
- `src/tui/events/mod.rs`
  - `TuiOutputSink`
  - `TuiOutputSink::new`
  - primary reasoning helper
  - existing tests for `ThinkingSummaryComplete`
- Optional small shared helper in `src/tui/activity.rs` only if Task 2 reuses it for session history.

**Why**
- One stable node eliminates N reasoning roots for GLM5.2 tool loops. Repeated `Started` with same ID updates metadata in place; Activity tree order stays stable.

**Acceptance criteria**
- Three `ThinkingSummaryComplete` events in one prompt run create exactly one visible primary reasoning root.
- Root label updates from `reasoning summaries ×1` to `×N`; detail contains all lines in arrival order.
- Existing transcript thinking row behavior remains unchanged.
- Whitespace-only summaries forward output and emit/update no activity.
- Activity IDs remain namespaced for live prompt runs, e.g. `run-1/reasoning/1`.

**Guardrails**
- Do not emit Activity nodes for `ThinkingSummaryDelta`.
- Do not change `OutputEvent`, `ProviderEvent`, session JSONL, provider payloads, or `StreamParser` request isolation.
- Do not change subagent reasoning behavior except shared helper extraction if strictly needed.

**Verification**
- Update `src/tui/events/mod.rs` tests:
  - `thinking_summary_complete_emits_primary_reasoning_activity_lines` becomes grouped update assertion.
  - Add multi-complete test proving one stable ID and accumulated detail.
  - Keep whitespace-only test.
- Add/keep state test proving duplicate `ActivityEvent::Started` with same ID updates metadata and preserves one root.

### 2. Keep session replay display aligned without changing replay schema

**What**
- Reuse the grouped primary reasoning helper during `src/tui/sessions/history.rs::hydrate_session_history` when processing `SessionEventKind::ReasoningSummary`.
- Reset the history reasoning group on `SessionEventKind::UserInput` so each replayed user turn gets its own group.
- Apply generated `ActivityEvent::Started` directly to `MissionControlState` before or after existing `ThinkingSummaryComplete`; keep transcript output path unchanged.
- Use history-safe IDs such as `history/reasoning/{n}` to avoid collisions with tool IDs and live namespaces.

**Where**
- `src/tui/sessions/history.rs`
- Shared helper in `src/tui/activity.rs` if avoiding duplicate grouping logic.
- Tests near existing session history tests if present; otherwise focused module test in `src/tui/sessions/history.rs`.

**Why**
- Session replay should show same one-track reasoning model as live turns while preserving existing `reasoning_summary` JSONL events.

**Acceptance criteria**
- Replayed turn with multiple `reasoning_summary` events shows one reasoning activity group for that turn.
- Replayed multiple user turns get separate reasoning groups.
- Transcript replay still shows `thinking:` rows as before.
- Existing reasoning-summary session replay tests pass unchanged or with only display assertions added.

**Guardrails**
- Do not add, remove, rename, or reorder persisted session event kinds.
- Do not serialize Activity tree state into JSONL.
- Do not inject reasoning summaries into provider-visible conversation replay.

**Verification**
- Add focused replay test with `user_input`, two `reasoning_summary`, `tool_call`, `tool_result`, final assistant output.
- Assert one reasoning activity group for first turn and stable transcript order.
- Run existing reasoning summary/session replay tests.

### 3. Emit tool activity start before tool transcript start

**What**
- In `src/agent/tool_lifecycle.rs::emit_tool_started`, emit `ActivityEvent::Started` before `OutputEvent::ToolStarted` for same display call.
- Preserve current session order in `run_tool_lifecycle`: `ToolCall` session event still persists before local lifecycle display, and `ToolResult` persistence remains unchanged.
- Keep `display_call.id` fill-in behavior for empty provider IDs before both emissions.

**Where**
- `src/agent/tool_lifecycle.rs::emit_tool_started`
- Existing lifecycle/session tests in `src/agent/tests/session_replay.rs` or `src/agent/tool_lifecycle.rs` tests.
- TUI drain/state tests if sequence-specific behavior needs direct coverage.

**Why**
- Tool transcript row currently can appear before matching activity node. Emitting activity first gives TUI state an existing node before transcript link/card creation and reduces lazy fallback/pop.

**Acceptance criteria**
- Capturing sink observes `ActivityEvent::Started` before `OutputEvent::ToolStarted` for same tool ID.
- File mutation still happens after `ActivityEvent::Started`.
- Session JSONL order remains `user_input`, `tool_call`, `tool_result`, `assistant_output` for existing lifecycle test.
- Mission Control tool transcript link points at existing Activity node in normal live order.

**Guardrails**
- Do not change provider-visible tool call/result ordering.
- Do not move tool execution before lifecycle start.
- Do not widen tool cwd/root/shell/hook/subagent safety surfaces.

**Verification**
- Update/add lifecycle test with unified event capture enum, not separate output/activity vectors.
- Re-run existing `write_start_activity_happens_before_file_mutation_and_session_order_is_unchanged`.

### 4. Preserve Activity reducer fallbacks; add order-regression coverage

**What**
- Keep lazy fallback node creation in `src/tui/state/activity_state.rs` for replay/out-of-order resilience.
- Add tests proving normal live sequence no longer depends on fallback:
  1. reasoning group Started repeated with same ID keeps one root and stable visible order;
  2. tool Activity Started before ToolStarted before ToolResult keeps tool row linked and Activity node status/detail stable;
  3. ToolResult still upserts final preview without creating duplicate root.
- Only change reducer code if tests reveal duplicate invalidation or unnecessary visible-node changes.

**Where**
- `src/tui/state/activity_state.rs` if needed.
- `src/tui/state/tests/activity.rs`
- `src/tui/state/tests/transcript.rs`

**Why**
- Root cause 3 is visual pop from status transitions plus fallback/lazy creation. Ordering fixes should make fallback exceptional; tests prevent regression.

**Acceptance criteria**
- Repeated reasoning updates do not increase root count.
- Tool started/result sequence keeps one tool root and one transcript tool row.
- Final preview/status update does not reorder visible nodes.

**Guardrails**
- Do not sort Activity roots dynamically.
- Do not remove lazy fallback paths; they protect replay/out-of-order events.
- Do not stop status updates; lifecycle truth still matters.

**Verification**
- Add focused tests with `MissionControlState::visible_nodes()` and transcript link assertions.

### 5. Defer `pacing.rs` behavior changes unless grouping/order tests still fail

**What**
- Leave `src/tui/controller/pacing.rs` logic unchanged in initial implementation.
- Add/adjust drain-level test only if needed to prove structural events still flush pending assistant/activity deltas safely.
- If visual jump remains after Tasks 1–4, create a follow-up plan for pacing-specific smoothing.

**Where**
- `src/tui/controller/drain.rs` tests or existing TUI controller tests only if current coverage is insufficient.
- `src/tui/controller/pacing.rs` deferred.

**Why**
- Pacer changes affect all TUI streaming, scrolling, redraw cadence, and final-event reconciliation. Confirmed roots can be fixed upstream with lower blast radius.

**Acceptance criteria**
- No production changes to `pacing.rs` for this batch.
- Tests still prove final/critical events flush and reconcile state.

**Guardrails**
- Do not make final events best-effort.
- Do not change TUI channel capacity/backpressure policy.
- Do not delay tool lifecycle/status events to hide churn.

**Verification**
- Existing controller drain tests pass.
- Manual TUI smoke after implementation can validate subjective smoothing.

### 6. Defer `provider_stream.rs` reasoning metadata changes

**What**
- Do not add turn/iteration metadata to `OutputEvent::ThinkingSummary*` or `ProviderEvent::ReasoningSummary*`.
- Keep `src/agent/provider_stream.rs` handling of reasoning summaries and session persistence unchanged.
- Document repeated `delta.role: "assistant"` as parser-compatible behavior in code comments/tests only if touched by implementation.

**Where**
- `src/agent/provider_stream.rs` deferred.
- Provider parser tests untouched unless current GLM5.2 fixture coverage is added separately.

**Why**
- TUI sink lifetime and session `UserInput` boundaries are enough to group per turn. Provider metadata would widen internal contracts and risk replay/provider-visible behavior without need.

**Acceptance criteria**
- No `OutputEvent` or session payload schema changes.
- Existing reasoning-summary session persistence tests pass.
- `AgentRunOutput.text` remains assistant answer only.

**Guardrails**
- Do not serialize reasoning into provider payloads differently.
- Do not change `StreamParser` per-request isolation.
- Do not conflate reasoning summary with assistant text.

**Verification**
- Existing provider stream/session replay tests pass.

## Verification Plan

Run targeted checks first:

```bash
cargo test thinking_summary_complete_emits_primary_reasoning_activity_lines
cargo test whitespace_only_thinking_summary_complete_forwards_output_without_activity
cargo test thinking_summary_deltas_update_one_active_transcript_entry
cargo test write_start_activity_happens_before_file_mutation_and_session_order_is_unchanged
cargo test agent::tests::session_replay
cargo test tui::events
cargo test tui::state
```

Then broad checks:

```bash
cargo fmt --check
cargo test --quiet
cargo clippy --all-targets --all-features -- -D warnings
```

## Risks / Unknowns

- Risk: Moving tool `ActivityEvent::Started` before `OutputEvent::ToolStarted` may change assumptions in tests that captured outputs and activities separately. Mitigation: add unified event-order test and preserve session persistence order.
- Risk: Session history reasoning Activity nodes are new display-only replay state. Mitigation: no JSONL schema change; use history-prefixed IDs and focused replay assertions.
- Risk: Grouping all GLM5.2 summaries across a prompt run may hide provider phases that some users might expect as separate roots. Mitigation: detail preserves every line in arrival order with count label.
- Risk: Pacing pop may still be perceptible from status/preview height changes. Mitigation: defer `pacing.rs` behavior until after lower-risk grouping/order fixes are verified.
- Unknown: Exact existing test module paths for session history may require bare test-name invocation because several repo tests are included through nested modules.

## Pacing Scope Decision

Deferred for implementation batch. `pacing.rs` is in scope for test observation only. Production pacing changes should wait until grouped reasoning and tool start ordering are verified, because current confirmed causes can be fixed without changing redraw cadence/backpressure behavior.

## Provider Stream Metadata Scope Decision

Deferred. No `provider_stream.rs` metadata change is needed for turn grouping. TUI prompt-run namespace and session `UserInput` boundaries provide sufficient grouping keys while preserving provider-visible payloads and session replay schema.

## Ready For Implementation

YES
