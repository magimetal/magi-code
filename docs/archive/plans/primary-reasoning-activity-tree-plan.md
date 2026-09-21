# Primary Reasoning Activity Tree Implementation Plan

## Objective

Show primary transcript reasoning summary line-items in Mission Control Activity tree, matching existing subagent reasoning line-items, without changing provider/session semantics or subagent behavior.

## Documentation Decisions

- PRD: skipped. Bugfix/display parity for existing reasoning summary feature; no new user-facing feature scope.
- RFC: skipped. One obvious implementation path inside existing TUI event plumbing.
- ADR: skipped. No architecture, persistence, provider contract, dependency, or config-format change.

## Current Evidence

- `src/agent/provider_stream.rs` converts `ProviderEvent::ReasoningSummaryDelta/Complete` into `OutputEvent::ThinkingSummaryDelta/Complete` and persists `SessionEventKind::ReasoningSummary`.
- `src/tui/state/mod.rs::apply_output_event` renders primary thinking summaries into transcript rows via `append_thinking_delta` / `reconcile_thinking_summary`, but emits no Activity nodes.
- `src/subagents/mod.rs::SubagentActivitySink::emit_reasoning_summary_lines` already splits complete reasoning summaries into trimmed non-empty lines and emits `ActivityEvent::Started` nodes with `ActivityKind::Assistant`, `ActivityStatus::Success`, label `reasoning: {line}`, and detail `{line}`.
- `src/tui/events/mod.rs::TuiOutputSink` is primary Mission Control output bridge. It can emit both `TuiEvent::Output` and `TuiEvent::Activity`, namespaces Activity IDs per prompt run, and currently forwards `ThinkingSummaryComplete` only as output.
- `src/tui/state/mod.rs` has regression coverage `activity_tree_shows_subagent_reasoning_lines_as_children` proving Activity tree rendering for reasoning nodes works once `ActivityEvent::Started` exists.

## Implementation Tasks

### 1. Add primary reasoning activity emission at TUI output bridge

**What**
- Extend `src/tui/events/mod.rs::TuiOutputSink` with a private `reasoning_summary_count: usize` field.
- Initialize it in `TuiOutputSink::new`.
- In `AgentOutputSink for TuiOutputSink::output_event`, when receiving `OutputEvent::ThinkingSummaryComplete { text }`, emit one `ActivityEvent::Started` per trimmed non-empty line before or after forwarding the output event.
- Use IDs like `reasoning/{n}` before namespace application so existing namespace logic produces `run-N/reasoning/{n}` and prevents cross-run collisions.
- Use `parent_id: None`, `kind: ActivityKind::Assistant`, `status: ActivityStatus::Success`, `metadata.label = "reasoning: {line}"`, `metadata.detail = Some(line.to_string())`, `fields = []`.

**Where**
- `src/tui/events/mod.rs`
  - `struct TuiOutputSink`
  - `TuiOutputSink::new`
  - `impl AgentOutputSink for TuiOutputSink::output_event`
  - add small helper, e.g. `emit_primary_reasoning_summary_lines(&mut self, text: &str) -> anyhow::Result<()>`

**Why**
- Primary reasoning summaries already arrive as output events in Mission Control. Emitting Activity nodes at the TUI bridge mirrors subagent behavior without touching provider parsing, session persistence, or Activity reducer rendering.

**Acceptance criteria**
- Primary `ThinkingSummaryComplete` creates visible Activity tree nodes.
- Multi-line summaries create one Activity node per non-empty trimmed line.
- IDs are unique within prompt run and namespaced across prompt runs.
- Transcript reasoning row still appears exactly as before.

**Guardrails**
- Do not emit Activity nodes for `ThinkingSummaryDelta`; deltas are best-effort and can duplicate/reorder under backpressure.
- Do not modify `src/subagents/mod.rs` behavior.
- Do not change provider events, session event schema, JSONL replay, classic CLI renderers, or output labels.
- Do not add public exports or dependencies.

**Verification**
- Add focused unit test in `src/tui/events/mod.rs` using `TuiOutputSink` and channel receive:
  - call `sink.output_event(OutputEvent::ThinkingSummaryComplete { text: "checked inputs\n\nplanned fix".into() })`;
  - assert received events include two `TuiEvent::Activity(ActivityEvent::Started { kind: ActivityKind::Assistant, status: ActivityStatus::Success, ... })` with IDs `run-1/reasoning/1` and `run-1/reasoning/2`, labels `reasoning: checked inputs` / `reasoning: planned fix`, `parent_id == None`;
  - assert one `TuiEvent::Output(OutputEvent::ThinkingSummaryComplete { .. })` still arrives.
  - assert whitespace-only complete event forwards output but emits zero Activity events.
- Import `ActivityKind`, `ActivityMetadata`, and `ActivityStatus` in the existing `src/tui/events/mod.rs` test module if helper assertions need them.

### 2. Reuse/redaction-safe Activity metadata pattern

**What**
- Match subagent line metadata shape exactly, but rely on existing Activity detail redaction in `src/tui/activity.rs::activity_detail_text` for credential-like content.
- Keep raw line only in in-memory `ActivityMetadata`; Activity rendering redacts `metadata.label` and `metadata.detail` before display.
- Do not claim broader control-sequence stripping for Activity labels/details unless implementation deliberately adds it to `src/tui/activity.rs` / `src/tui/render/activity.rs` with focused tests.

**Where**
- `src/tui/events/mod.rs` helper from Task 1.
- Existing credential redaction remains in `src/tui/activity.rs::activity_detail_text`.

**Why**
- Same line-item semantics as subagents while preserving existing Activity detail redaction behavior.

**Acceptance criteria**
- Activity detail for primary reasoning shows `label: reasoning: ...` and `summary: ...`.
- Credential-like values are displayed redacted in Activity detail through existing Activity render paths.
- Whitespace-only `ThinkingSummaryComplete` emits no Activity nodes but still forwards the output event.

**Guardrails**
- Do not pre-sanitize into IDs or labels in ways that change transcript text; only trim/split and let display redaction do its existing job.
- Do not expose hidden reasoning/encrypted content; only provider-authored summary text from existing `ThinkingSummaryComplete`.
- Do not broaden Activity label/detail sanitization unless tests explicitly cover the new behavior.

**Verification**
- Extend/add state-level test in `src/tui/state/mod.rs` only if event bridge test does not cover final visible detail:
  - apply primary reasoning Activity `Started` event;
  - assert visible root node exists and `selected_activity_text()` includes redacted label/summary.

### 3. Preserve event pacing and Activity tree movement behavior

**What**
- Let reasoning `ActivityEvent::Started` flow through existing `activity_event_flushes_pending` critical path.
- Keep `OutputEvent::ThinkingSummaryComplete` critical in `output_event_flushes_pending` and transcript-card trigger behavior unchanged.

**Where**
- Existing logic in `src/tui/mod.rs::activity_event_flushes_pending`, `output_event_flushes_pending`, and `apply_output_event_to_state` should not need change.

**Why**
- Started Activity nodes are already critical events, so TUI can reconstruct visible tree state even if deltas are dropped.

**Acceptance criteria**
- New reasoning Activity nodes show up promptly and Activity selection follows tail when user is following tail, same as other Started nodes.
- No regression to transcript card arrival for thinking summaries.

**Guardrails**
- Do not widen TUI channel capacity or change delivery/backpressure policy.
- Do not modify `src/tui/events/delivery.rs` unless tests prove event classification is wrong.

**Verification**
- Existing event bridge test should prove `TuiEvent::Activity` is sent.
- Run existing TUI state tests to catch Activity tail/detail regressions.

## Suggested Test Commands

- `cargo test tui::events`
- `cargo test activity_tree_shows_subagent_reasoning_lines_as_children thinking_summary_event_appends_distinct_transcript_entry thinking_summary_deltas_are_reconciled_with_complete_event`
- If implementation touches Activity state/rendering beyond bridge: `cargo test tui::state`
- Final focused check: `cargo check`

## Risks / Unknowns

- Observed: primary TUI bridge has no current parent Activity ID, so primary reasoning line-items should be root Activity nodes. If UX requires grouping under a primary assistant parent, that is a broader Activity model change and should be explicitly approved.
- Observed: subagent sink only emits line-items on `ThinkingSummaryComplete`, not deltas. Primary should follow that to avoid duplicate streaming line-items.
- Inferred: Event send order (`Activity` before `Output` vs `Output` before `Activity`) is not semantically important; prefer output first if preserving transcript-first ordering feels safer, but tests should assert both arrive, not brittle global ordering unless product wants it.

## Ready For Implementation

YES
