# Mission Control Immediate Render Speed — Implementation Plan

## Objective

Make every Mission Control TUI-visible update render on the next available frame with no artificial timer-based throttle, delayed pacing, or chunk-per-loop reveal. Applies to assistant deltas, thinking deltas, activity/tool deltas, lifecycle events, context usage, diagnostics, cancellation/status changes, prompt edits, steering feedback, session/model/login/git/toast state.

Observed baseline:
- `ratatui = 0.30`, `crossterm = 0.29` in `Cargo.toml`.
- Event loop lives in `src/tui/controller/app.rs`.
- Pacing/drain logic lives in `src/tui/controller/pacing.rs` and `src/tui/controller/drain.rs`.
- TUI event delivery/backpressure lives in `src/tui/mod.rs` and `src/tui/events/delivery.rs`.
- Full-frame renderer lives in `src/tui/render/mod.rs`; Ratatui buffer diff remains owner of terminal writes.

## Documentation

- PRD: `docs/prd/0063-mission-control-immediate-render-speed.md` created as Draft for user-facing behavior change.
- ADR: skipped. Existing Mission Control architecture (`docs/adr/0007-opt-in-ratatui-mission-control-tui.md`) covers opt-in TUI. Add ADR only if implementation changes runtime architecture, event contracts, or persistence/config formats.
- RFC: skipped. Requirement is explicit: remove artificial render delay. No unresolved approach tradeoff needs proposal review.

## Throttle / Coalesce / Gate Inventory

| Priority | Point | Where | Observed behavior | Remove/relax? | Risk |
| --- | --- | --- | --- | --- | --- |
| P0 | Assistant visual pacer chunks | `src/tui/controller/pacing.rs::VisualPacer::apply_next_step`, `take_assistant_chunk`; `src/tui/mod.rs::ASSISTANT_VISUAL_PACE_CHARS = 32` | Applies one 32-char assistant chunk per loop iteration. Large queued deltas need multiple frames/polls to become visible. | Remove for assistant deltas. Apply all pending assistant text in one drain cycle. | Bigger per-frame transcript render; mitigated by existing streaming projection bounds and visible-tail rendering. |
| P0 | Activity pacer step | `src/tui/controller/pacing.rs::VisualPacer::apply_next_activity_step` | Applies queued activity events until first visible-node count increase, then stops. | Remove step gate. Apply all pending activity preview/lifecycle events already queued in same drain. | Large tool/subagent preview burst may increase one-frame update work; final events already reconcile. |
| P0 | Activity delta coalescing | `src/tui/controller/pacing.rs::VisualPacer::enqueue_activity` | Consecutive `ActivityEvent::Delta` for same id append into one pending event before state update. | Remove if delta-by-delta visibility is required; otherwise only keep within same already-drained batch if no timer delay. Preferred: no pacer queue, apply each received event immediately during drain. | More state invalidations/renders under preview floods. Channel remains bounded; final previews critical. |
| P0 | Event drain before draw | `src/tui/controller/drain.rs::drain_tui_events_with_pacer` | Drains all currently queued TUI events via `try_recv()` before one draw. This skips intermediate frames for events already queued. | Keep same-drain coalescing. It is non-timer batching and avoids stale frames. Ensure no future-wait occurs. | Exact per-event frame impossible when backlog already exists; acceptable because next available frame means after current drain. |
| P0 | Redraw intent gate | `src/tui/controller/pacing.rs::RedrawIntent`, `should_draw_frame`; `src/tui/controller/app.rs` loop | Draw only when intent is `Immediate` or `ScrollOnly`. Any visible mutation must set intent. | Keep gate but make intent dirty-driven and exhaustive. Add tests for event kinds. | Missed dirty flag = stale UI. Test helper required. |
| P0 | Poll interval delay | `src/tui/mod.rs::LOW_LATENCY_EVENT_POLL_INTERVAL = 5ms`, `IDLE_EVENT_POLL_INTERVAL = 50ms`; `src/tui/controller/pacing.rs::event_poll_interval`; `src/tui/controller/app.rs` `crossterm::event::poll(poll_interval)` | After a draw, loop can block in input poll up to 5ms while active/pacer/toast/blink, 50ms while idle. TUI channel events are only checked at loop top after poll returns. Worker streaming deltas can wait behind input polling. | Replace fixed input-poll wait with unified wake strategy. Preferred: bounded terminal-input bridge thread sends crossterm events into an input channel; main UI loop uses `crossbeam_channel::select!` over TUI events, input events, and next UI timer. | Busy CPU if implemented as tight `Duration::ZERO` loop; input starvation if blocking solely on TUI receiver; terminal cleanup if bridge thread ownership is wrong. |
| P0 | Cancellation join grace blocks redraw | `src/tui/controller/app.rs::cancel_active_worker`; `src/tui/mod.rs::CANCEL_JOIN_GRACE_PERIOD = 50ms`, `CANCEL_JOIN_POLL_INTERVAL = 1ms` | UI thread sets cancel flag, clears steering, then sleeps/polls up to 50ms before returning status/redraw. Cancellation/status feedback can be delayed. | Relax: mutate visible cancel/status state and request redraw before join wait, or make join reconciliation opportunistic after first cancel frame. | Worker outcome reconciliation order; must preserve final state, cleanup, and no duplicate final event. |
| P0 | Experimental TUI fixed poll / unconditional draw | `src/tui2/mod.rs::run_tui` uses `event::poll(Duration::from_millis(100))`, drains `TuiEvent`s only at loop top, and draws every loop. | CLI-exposed experimental Mission Control path can wait up to 100ms for input poll before draining runtime events; also redraws even without visible state change. | Include in implementation if objective covers `--tui-experimental`; otherwise explicitly mark out of scope because workspace content is not full Mission Control yet. Preferred if included: same input-bridge/select wait design. | Broader scope touches incomplete `tui2` path; changing it without full state wiring may distract from production Mission Control latency. |
| P0 | Best-effort streaming drop on full | `src/tui/events/delivery.rs::output_event_delivery`, `activity_event_delivery`; `src/tui/mod.rs::send_best_effort` | Assistant/thinking/activity deltas drop when bounded channel full. | Keep drop-on-full for preview floods unless safety coverage changes. User forbids widening channel without safety; final events reconcile. Do not make preview sends block provider/tool progress. | Some deltas not visible under saturation; acceptable as backpressure safety unless new tests prove bounded blocking safe. |
| P1 | Critical event send timeout | `src/tui/mod.rs::CRITICAL_EVENT_TIMEOUT = 250ms`, `send_critical` | Critical visible events can block worker up to 250ms when channel saturated. Not a render throttle, but affects event arrival. | Keep timeout. It protects final state without deadlock. Do not increase. | Lowering can lose critical events; increasing can block provider/tool progress. |
| P1 | Thinking summary flush gate | `src/tui/controller/drain.rs::output_event_flushes_pending` includes `ThinkingSummaryDelta` | Thinking delta flushes assistant pacer, then applies thinking delta. | After removing pacer, retain ordering logic only where required by transcript consistency. | Assistant/thinking order regression if removed blindly. |
| P1 | Flush-before-final gates | `activity_event_flushes_pending`, `output_event_flushes_pending`, `tui_event_flushes_pending` | Final/lifecycle/control events flush pending visual pacer before applying critical reconciliation. | Remove pacer dependency; preserve final-before-state ordering by direct sequential drain. | Duplicate/reordered assistant text at `AssistantComplete` if state reducer assumptions missed. |
| P1 | Mouse scroll coalescing | `src/tui/controller/pacing.rs::coalesce_mouse_scroll_event`; `src/tui/controller/app.rs` mouse branch uses `RedrawIntent::ScrollOnly` | Consecutive scroll events coalesce with `Duration::ZERO` poll before redraw. | Keep. It only consumes already available terminal input, not timer-delayed future events. Optional: simplify `ScrollOnly` to `Immediate` if redraw gate tests become easier. | Removing can make wheel input choppy/high CPU with many terminal mouse events. |
| P1 | Git refresh request coalescing | `src/tui/controller/git_refresh.rs::GitRefreshCoordinator::{request,queue_latest,complete}` | Active git refresh covers or queues latest requested refresh. | Keep. This is subprocess work coalescing, not frame rendering. UI already shows loading immediately via `refresh_git_pane`. Ensure loading state redraws immediately. | Removing can spawn redundant `git` subprocesses and hurt render responsiveness. |
| P1 | Session switch stale-event drain | `src/tui/sessions/commands.rs::drain_stale_tui_events` | Drops queued stale TUI events during session commands. | Keep. Safety/session isolation, not render throttle for active session. | Removing may apply stale events to wrong session. |
| P2 | Toast expiry timer | `src/tui/toast.rs::TOAST_DURATION = 1800ms`; `state.expire_toast` in app loop | Toast disappears only after duration and poll loop notices. | Keep duration; it is UX lifetime, not update throttle. Ensure expiration redraw uses next timer due, not 50ms arbitrary delay if precise expiry desired. | Too-frequent timer wake if over-optimized. |
| P2 | Cursor blink timer | `src/tui/mod.rs::PROMPT_CURSOR_BLINK_INTERVAL = 500ms`; `prompt_cursor_blink_due` | Empty prompt cursor toggles every 500ms. | Keep. Animation timer, not text/state update throttle. Do not persist blink state. | Lower blink interval raises idle redraws without improving stream updates. |
| P2 | Streaming assistant preview projection bound | `src/tui/transcript_cards.rs::STREAMING_ASSISTANT_MARKDOWN_PREVIEW_BYTES = 24 KiB`, `STREAMING_ASSISTANT_MARKDOWN_PREVIEW_LINES = 240`, `streaming_assistant_render_body` | Large streaming assistant body renders recent bounded suffix until final complete. | Keep. This is renderer-cost guard, not event delay. | Removing can tank heavy transcript render below baseline. |
| P2 | Tool/child preview truncation | `src/tui/transcript_cards.rs::TOOL_PREVIEW_LINES`, `CHILD_PREVIEW_LINES`, `PREVIEW_LINE_MAX_DISPLAY_WIDTH`, `bounded_lines` | Transcript card previews are line/width bounded; detail pane carries richer content. | Keep. Content bounding, not render timing. | Removing increases per-frame allocation/render cost and possible secret exposure surface. |
| P2 | Git diff rendering cache | `src/tui/state/git_state.rs::replace_diff_text` | Diff rendered when text changes; prior research noted diff cloning/allocation per frame elsewhere. | Keep current update-time render. If profiling shows per-frame clone, optimize after P0 latency removal. | Renderer optimization can distract from immediate-render objective. |

## Prioritized Implementation

### Phase 1 — Remove VisualPacer timer-driven reveal

What:
- Delete or bypass `VisualPacer` for assistant and activity deltas.
- In `drain_tui_events_with_pacer`, apply `OutputEvent::AssistantDelta` directly to `MissionControlState` as received during drain.
- Apply `ActivityEvent::Delta` directly during drain; do not queue pending activity by visible-node growth.
- Remove `ASSISTANT_VISUAL_PACE_CHARS` if unused.
- Keep same-drain `try_recv()` loop: drain all already queued events, then draw once.

Where:
- `src/tui/controller/pacing.rs` — remove `VisualPacer` pending assistant/activity chunk mechanics or reduce it to no-delay direct flush helper.
- `src/tui/controller/drain.rs` — simplify drain to direct reducer calls; remove `pacer.apply_next_step`.
- `src/tui/controller/app.rs` — remove `pacer` variable, `pending_visual_pacer` context, `submit_with_pacer` dependency, and session-switch flush if no longer needed.
- `src/tui/mod.rs` — remove `ASSISTANT_VISUAL_PACE_CHARS` if dead.

Why:
- Highest impact. Current 32-char/loop reveal creates artificial streaming latency even after deltas already reached TUI channel.
- Activity visible-node gate similarly holds already-received activity events behind future loop iterations.

Acceptance criteria:
- A single queued `AssistantDelta` of >32 chars becomes visible in state after one drain call, not multiple pacer steps.
- Multiple same-id `ActivityEvent::Delta` events queued before drain all apply before next draw.
- `AssistantComplete` does not duplicate text already applied as deltas.
- No `VisualPacer::take_assistant_chunk`, `ASSISTANT_VISUAL_PACE_CHARS`, or chunk-per-loop tests remain.

Guardrails:
- Do not make best-effort preview sends blocking.
- Do not widen channel capacity.
- Do not change provider stream parsing or session persistence semantics.
- Do not remove final reconciliation events.

Verification:
- Add/adjust unit tests in `src/tui/controller/drain.rs` or `src/tui/mod.rs`:
  - `assistant_delta_drain_applies_full_text_without_visual_pacing`.
  - `activity_delta_drain_applies_all_queued_events_without_visible_node_gate`.
  - `assistant_complete_after_delta_reconciles_without_duplication`.
- Run: `cargo test tui::controller::drain`
- Run: `cargo test tui::tests -- --nocapture` if tests live under `src/tui/mod.rs`.

### Phase 2 — Make TUI event arrival wake render loop without 5/50ms artificial delay

What:
- Rework main loop waiting so incoming `TuiEvent` channel activity and terminal input both wake the UI loop.
- Do not block solely on `Receiver<TuiEvent>::recv_timeout` unless terminal input has its own wake channel; crossterm input will not wake a crossbeam receiver.
- Preferred design:
  1. Spawn a bounded terminal input bridge thread that owns blocking `crossterm::event::read()` / poll behavior and sends `crossterm::event::Event` into a bounded input-event channel.
  2. Main UI loop uses `crossbeam_channel::select!` or equivalent over TUI event receiver, input-event receiver, and next UI timer tick.
  3. On TUI event wake, drain currently available TUI events and draw immediately if visible state changed.
  4. On input event wake, process key/mouse/paste/resize and draw immediately if visible state changed.
  5. On timer wake, handle cursor blink/toast expiry only when due.
- Keep timers for cursor blink/toast expiry, but compute next timeout from actual due time rather than fixed low-latency cadence.

Where:
- `src/tui/controller/app.rs` loop after draw and before input read.
- `src/tui/controller/pacing.rs::PollTimeoutContext` and `event_poll_interval` may be removed/replaced by `next_ui_timer_timeout` helper.
- `src/tui/mod.rs` constants `LOW_LATENCY_EVENT_POLL_INTERVAL` and `IDLE_EVENT_POLL_INTERVAL` should be removed if unused.

Why:
- Current loop can sleep inside crossterm input polling while worker thread has already sent stream deltas. That is artificial render latency: 5ms active, 50ms idle/control.

Acceptance criteria:
- Worker-sent `TuiEvent` wakes loop without waiting for crossterm poll timeout.
- Idle TUI does not busy-spin; CPU remains near prior idle baseline.
- Cursor blink and toast expiry still happen.
- Terminal input remains responsive; paste/mouse/key semantics unchanged.

Guardrails:
- Do not introduce async runtime or Tokio.
- Do not mix incompatible crossterm async `EventStream` with blocking poll/read.
- Do not render in a tight loop when no visible state changed.
- Keep terminal cleanup path unchanged.
- Keep input bridge bounded and shut down on TUI exit; no direct UI-state mutation outside main loop.
- If bridge thread cannot be stopped safely with current crossterm blocking read model, choose a conservative non-blocking poll loop with measured idle CPU rather than an unjoinable thread.

Verification:
- Add pure helper tests in `src/tui/controller/pacing.rs` for next-timeout decisions if helper exists.
- Add controller wait-loop seam test if feasible: TUI event wakes render scheduling while terminal input remains independently deliverable.
- Add input bridge tests for bounded delivery/shutdown if bridge is introduced.
- Run: `cargo test tui::controller::pacing`
- Manual real-TTY: run active streaming prompt and confirm deltas appear continuously without 5ms stepping feel; press keys/mouse during idle and active stream to confirm input is not starved.
- Optional diagnostic: run ignored streaming harness before/after and compare units/sec; target no regression below prior 242.6 units/sec.

### Phase 3 — Make cancellation/status redraw immediate before worker join grace

What:
- Split visible cancellation state mutation from worker join/reconciliation wait.
- On `cancel_running_prompt` / active-worker cancel, update running prompt status, status line, pending steering count, and redraw intent before any `CANCEL_JOIN_GRACE_PERIOD` wait.
- Reconcile worker outcome opportunistically after first cancel frame or on subsequent loop when handle finishes.
- Keep final event reconciliation exactly once.

Where:
- `src/tui/controller/app.rs::cancel_active_worker`.
- `src/tui/controller/app.rs::cancel_running_prompt`.
- `src/tui/mod.rs::CANCEL_JOIN_GRACE_PERIOD`, `CANCEL_JOIN_POLL_INTERVAL` only if still needed after split.
- `src/tui/worker.rs` if helper state is needed to track cancel requested vs outcome reconciled.

Why:
- Current join grace can delay visible cancellation/status feedback by up to 50ms. User explicitly includes state changes and cancellation/status in immediate-render objective.

Acceptance criteria:
- Cancel key/action changes visible state before any blocking join wait.
- If worker finishes quickly, final outcome still reconciles once.
- If worker is still in blocking provider/tool call, UI shows cancellation requested on next frame and remains responsive.

Guardrails:
- Do not leak canceled prompt text beyond existing sanitized preview behavior.
- Do not drop critical final events.
- Do not join worker while holding UI/event locks.

Verification:
- Add test: `cancel_running_prompt_sets_visible_status_before_worker_join_grace` using worker that sleeps past grace.
- Add test: quick-finished worker reconciliation still clears running prompt exactly once.
- Run: `cargo test cancel_running_prompt`

### Phase 4 — Exhaustive dirty/redraw coverage for visible state changes

What:
- Audit every `apply_*_event_to_state` path and every input action branch to ensure visible mutations call `redraw_intent.request_immediate()` or return `DrainResult.changed = true`.
- Treat `ScrollOnly` as non-throttled or collapse it into `Immediate` if no special behavior remains.
- Add tests around reducer/drain dirty flags for all event categories.

Where:
- `src/tui/controller/drain.rs::apply_output_event_to_state`, `apply_activity_event_to_state`, `apply_control_event_to_state`.
- `src/tui/controller/app.rs` branches for key, paste, mouse, resize, worker completion, git refresh, toast expiry, cursor blink.
- `src/tui/events/delivery.rs` for event category expectations.

Why:
- Removing pacing only helps if every state mutation schedules a draw. Redraw intent is the central gate.

Acceptance criteria:
- `OutputEvent::AssistantDelta`, `ThinkingSummaryDelta`, `ContextUsage`, `Diagnostic`, `HookDiagnostic`, `ToolStarted`, `ToolResult`, `AssistantComplete`, `UserPrompt`, `BashCommand` all mark changed.
- `ActivityEvent::Started`, `Delta`, `UsageUpdate`, `FinalPreview`, `Finished` all mark changed.
- `TuiEvent::Error`, `ModelCatalog`, `LoginInstructions`, `LoginFinished`, `CompactionFinished`, `Done`, `RunCanceled`, `RunFinished`, `SessionTitleUpdated`, `GitRefresh`, `UpdateCheck` if visible all mark changed or deliberately no-op with reason.
- Resize/key/paste/mouse-visible changes request immediate redraw.

Guardrails:
- Do not serialize display-only dirty flags into sessions.
- Do not add global mutable render state.
- Do not change provider/tool/session payloads.

Verification:
- Add `drain_marks_all_visible_output_events_changed`.
- Add `drain_marks_all_visible_activity_events_changed`.
- Add `drain_marks_visible_control_events_changed`.
- Run: `cargo test tui::controller::drain`

### Phase 5 — Preserve backpressure safety while documenting remaining non-render throttles

What:
- Keep `send_best_effort` drop-on-full for preview floods and `send_critical` bounded timeout.
- Update comments to distinguish event backpressure from artificial render throttling.
- Keep channel capacity at 1024 unless separate safety work proves change needed.

Where:
- `src/tui/events/delivery.rs`.
- `src/tui/mod.rs::send_critical`, `send_best_effort`.
- `src/tui/AGENTS.md` only if generated-doc workflow is explicitly requested later; do not edit generated docs manually.

Why:
- User wants render path fast, but provider/tool progress must not be blocked by preview floods. Final events reconstruct state.

Acceptance criteria:
- Critical final events remain critical.
- Preview deltas remain best-effort unless implementation includes explicit saturation tests and no provider blockage.
- Comments no longer imply visual pacing is intentional if it has been removed.

Guardrails:
- Do not widen cwd/root access, shell execution, subagent limits, or channel capacity without safety coverage.
- Do not make assistant/tool preview events block indefinitely.

Verification:
- Existing tests in `src/tui/events/delivery.rs` continue passing.
- Add test if comments/behavior change: `streaming_preview_delivery_remains_best_effort_under_pressure`.
- Run: `cargo test tui::events::delivery`

### Phase 6 — Render-cost guardrails after latency removal

What:
- Keep full-frame Ratatui draw model.
- Do not remove streaming preview bounds or tool preview bounds.
- If immediate rendering exposes CPU/render bottlenecks, optimize update-time caches only:
  - transcript visible-tail cache in `src/tui/state/mod.rs` / `src/tui/transcript_cards.rs`.
  - activity detail/tree cache in `src/tui/state/mod.rs` / `src/tui/render/activity.rs`.
  - git diff display-line cache in `src/tui/state/git_state.rs`.

Where:
- `src/tui/render/mod.rs` draws whole frame; keep deterministic order.
- `src/tui/state/mod.rs::visible_transcript_lines`, `cached_transcript_lines`.
- `src/tui/transcript_cards.rs::streaming_assistant_render_body`, `bounded_lines`.
- `src/tui/render/activity.rs` ignored optimization harness.

Why:
- Faster redraws increase render frequency. Existing bounding/caching prevents immediate render from degrading into flicker or CPU burn.

Acceptance criteria:
- No disk/network/subprocess work in render path.
- Large streaming assistant projection remains bounded while final message renders fully.
- Heavy transcript render does not regress below prior measured baseline without explicit explanation.

Guardrails:
- Do not broad-rewrite renderer.
- Do not add animation/effects dependency.
- Do not persist render cache state.

Verification:
- Run focused tests:
  - `cargo test tui::state::tests::transcript`
  - `cargo test tui::render::activity`
- Optional ignored harness:
  - `cargo test optimization_harness -- --ignored --nocapture`

### Phase 7 — Experimental `tui2` scope decision

What:
- Decide whether `src/tui2` is included in this implementation.
- If included: replace its 100ms `event::poll` loop with the same unified input/TUI/timer wake strategy, and avoid unconditional draw when no visible state changed.
- If excluded: document in PRD/plan or implementation notes that `tui2` is experimental workspace shell, not current production Mission Control render path.

Where:
- `src/tui2/mod.rs::run_tui`.
- CLI flag/help docs if `--tui-experimental` behavior is mentioned.

Why:
- Review found a CLI-exposed experimental TUI path with fixed 100ms poll. User asked every render throttle/coalesce/gate; implementation must either cover it or explicitly exclude it.

Acceptance criteria:
- Included path: no fixed 100ms poll delays event drain; no unconditional redraw loop.
- Excluded path: implementation handoff states `tui2` non-goal with reason and leaves production Mission Control behavior complete.

Guardrails:
- Do not wire incomplete workspace UI into provider/session state just to satisfy render-speed work.
- Do not broaden scope into `tui2` redesign.

Verification:
- Included: focused tests/manual smoke for `--tui-experimental` input and event drain if feasible.
- Excluded: `rg "from_millis\(100\)|event::poll" src/tui2/mod.rs` documented as intentional non-goal.

### Phase 8 — Documentation and manual real-TTY validation

What:
- After implementation, update user-facing docs if README or feature docs describe live TUI streaming cadence.
- Move PRD-0063 Draft to Active when implementation begins; Completed only after acceptance criteria pass.
- Record manual validation caveat if real TTY cannot be exercised.

Where:
- `docs/prd/0063-mission-control-immediate-render-speed.md`.
- `docs/prd/README.md` status row.
- `README.md` or `docs/features/*` only if existing text needs alignment.

Why:
- This is user-facing behavior: immediate stream/render freshness.

Acceptance criteria:
- PRD status matches implementation state.
- Docs do not promise impossible zero-latency; say no artificial delay after event reaches TUI.
- Verification section records exact commands/manual checks.

Guardrails:
- Do not edit generated `AGENTS.md` manually.
- Do not claim manual TTY validation without running it.

Verification:
- `rg "Mission Control|stream|throttle|delay|TUI" README.md docs/features docs/prd/0063-mission-control-immediate-render-speed.md`
- Manual real-TTY checklist:
  1. Start `magi-code --tui` in real terminal.
  2. Submit prompt that streams long text quickly.
  3. Observe assistant text appears continuously, not 32 chars per frame.
  4. Run tool-producing prompt; observe tool started/delta/final state immediately.
  5. Trigger cancellation/status/toast; observe next-frame update.

## Global Acceptance Criteria

- Any visible TUI event already received by the UI loop is applied before the next draw.
- Any visible TUI event arriving while loop waits wakes the loop without fixed 5ms/50ms render delay and without starving keyboard/mouse/paste input.
- No assistant text chunk-per-loop pacing remains.
- No activity visible-node growth gate delays already queued activity events.
- Cancellation/status updates render before worker join grace waits or blocking provider shutdown reconciliation.
- No new busy-spin: idle CPU remains near prior 0.1–0.4% baseline or is explicitly measured and accepted.
- `src/tui2` 100ms fixed poll is either removed/relaxed or explicitly documented as out of scope for current production Mission Control.
- Final reconciliation still reconstructs readable state when best-effort previews drop.

## Verification Command Set

Run from repo root:

```bash
cargo fmt --check
cargo test tui::controller::drain
cargo test tui::controller::pacing
cargo test cancel_running_prompt
cargo test tui::events::delivery
cargo test tui::state::tests::transcript
cargo test tui::render::activity
cargo test
```

Optional performance diagnostics:

```bash
cargo test optimization_harness -- --ignored --nocapture
```

Manual real-TTY validation required for final confidence because API harness cannot observe actual terminal paint latency.

Post-change grep checks:

```bash
rg "ASSISTANT_VISUAL_PACE_CHARS|LOW_LATENCY_EVENT_POLL_INTERVAL|IDLE_EVENT_POLL_INTERVAL|from_millis\(100\)|event::poll" src/tui src/tui2
rg "VisualPacer|apply_next_step|take_assistant_chunk|apply_next_activity_step" src/tui
```

Interpret any remaining matches as either removed from production render path, timer-only UX behavior, or explicitly documented `tui2` non-goal.

## Risks / Unknowns

- Observed: current visual pacer imposes deterministic assistant and activity delay. Removing it is low architectural risk and high impact.
- Observed: current input poll timeout can delay TUI-channel processing. Reworking wait semantics is highest implementation risk because terminal input and channel wakeups share one blocking loop.
- Inferred: same-drain event batching is acceptable because it waits for no future events and avoids stale intermediate frames.
- Inferred: preview drop-on-full should remain because blocking provider/tool progress is worse than losing non-final previews.
- Unknown: exact post-change CPU impact under pathological provider delta rates until measured in real TTY or ignored harness.

## Ready For Implementation

YES, after PRD-0063 moves from Draft to Active at implementation start. Plan reviewed once, revised for missing `tui2`, cancellation, and wait-loop risks.
