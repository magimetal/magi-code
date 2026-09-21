# Real-Time Message Steering in Mission Control TUI — Implementation Plan

## Objective

Allow Mission Control TUI user to type steering messages while assistant run is active. Messages queue locally, collapse into one combined user message, and inject after next safe turn/activity boundary.

Observed current block:
- `src/tui/input/submit_command.rs:82-89` rejects non-empty prompt while active.
- `src/tui/controller/app.rs:856-865` reports `prompt already running; wait for completion`.
- Worker prompt is captured once at `src/tui/controller/app.rs:943-999`; no input channel exists.

## Documentation

- PRD: `docs/prd/0062-real-time-message-steering-mission-control-tui.md` moved to Completed after Phases 1-7 implementation and automated verification.
- ADR: skipped. Existing Mission Control boundary (`ADR-0007`) and tool continuation architecture cover v1. Add ADR only if future work changes provider/tool contracts beyond TUI queue + agent boundary callback.
- RFC: skipped. User supplied hard constraints and primary injection boundary.

## Implementation Completion Notes

- **Phase 1 — Completed:** `src/agent/steering.rs` adds crate-private `AgentSteering` with `Arc<Mutex<SteeringQueue>>`, ordered enqueue/drain, 16-message cap, collapse formatting, and centralized `STEERING_HEADER`.
- **Phase 2 — Completed:** Mission Control worker owns the steering handle and passes it through TUI-only runner/session paths without changing CLI request structs or shell paths.
- **Phase 3 — Completed:** Active-run normal `Enter` submit queues steering; slash commands that require idle still reject while a run is active.
- **Phase 4 — Completed:** Agent drains collapsed steering after tool lifecycle and cancellation check, before next provider request; injected steering persists as one `SessionEventKind::UserInput` and appends one user chat item.
- **Phase 5 — Completed:** Final-assistant continuation remains deferred; pending steering at final break is cleared with `Steering not injected; no continuation boundary` diagnostic and is not persisted.
- **Phase 6 — Completed:** Mission Control shows pending count badge, injected feedback on drain, and not-injected diagnostic without showing queued-only text as transcript user content.
- **Phase 7 — Completed:** Replay treats steering-prefixed `UserInput` as a turn continuation and preserves preceding assistant/tool lifecycle items.
- **Phase 8 — Completed:** PRD, plan, PRD index, ADR cross-link, and Mission Control docs reflect shipped behavior and remaining manual real-TTY smoke caveat.

### Implementation Summary

- Queue uses the planned 16-message cap only; no payload-size cap exists in shipped v1.
- Replay safety uses centralized steering-prefix matching with `STEERING_HEADER`; injected `UserInput` continues the active turn when replay safety conditions pass.
- Submission gesture is normal `Enter` while a run is active; no new keybinding or slash command was added.
- Queued steering is worker-local and does not survive cancellation, `/new`, or session switching.
- Final-assistant continuation stayed deferred; no automatic extra provider request is started after final assistant output.

## Design Decisions

### Queue Plumbing

What: Add crate-private steering queue shared by TUI controller and worker thread.

Where:
- New file: `src/agent/steering.rs`
- Wire module: `src/agent/mod.rs`
- Add TUI-only runner wrapper in `src/agent/runner.rs`, e.g. `run_provider_once_streaming_with_steering(..., steering)`; keep `ProviderRunOptions` unchanged so CLI call sites do not change.
- Add TUI-only AgentSession wrapper in `src/agent/mod.rs`, e.g. `run_print_with_tools_streaming_output_cancellable_with_steering(request, steering)`; keep `AgentRunRequest` unchanged.
- Add to `src/tui/worker.rs:72-78` as `steering: Option<AgentSteering>` or concrete handle type.
- Create queue in `src/tui/controller/app.rs:939-943` beside cancel flag.

Type:
```rust
#[derive(Clone, Debug)]
pub(crate) struct AgentSteering {
    inner: Arc<Mutex<SteeringQueue>>,
}

#[derive(Debug, Default)]
struct SteeringQueue {
    messages: Vec<String>,
}
```

API:
- `try_enqueue(&self, text: String) -> Result<SteeringQueued, SteeringRejected>`
- `drain_collapsed(&self) -> Option<String>`
- `pending_count(&self) -> usize`
- `clear(&self) -> usize`

Threading model:
- TUI main thread enqueues from submit path.
- Worker/agent thread drains synchronously at injection boundary.
- `Mutex` held only for vector push/drain. No provider/tool calls while locked.

Why: cancellation uses `Arc<AtomicBool>` because it is boolean; steering needs ordered payload transfer. `Arc<Mutex<Vec<String>>>` is simpler than channel because agent needs collapse-on-drain and count/status queries, not blocking receive.

Backpressure:
- Use exact v1 cap: `MAX_PENDING_STEERING_MESSAGES = 16`.
- No payload-size cap exists in shipped v1.
- Reject over cap with TUI status/toast; do not block.
- Trim surrounding whitespace; reject empty.

Acceptance:
- Active run has one queue handle in `WorkerState` and the TUI-only runner wrapper passes the same handle into the agent inner loop.
- No globals.
- No CLI/shell path receives steering.

Guardrails:
- Do not use `crossbeam_channel<TuiEvent>` for steering payload; that channel is TUI output/status boundary.
- Do not store queue in `MissionControlState` as provider truth; state can display counts only.
- Do not persist enqueued-only messages.

Verification:
- Unit tests for enqueue, drain, collapse, caps in `src/agent/steering.rs`.

### Collapse Semantics

What: Collapse multiple queued messages into one provider-visible `user` message.

Format:
```text
Steering update from user while current run was active:

1. first message

2. second message
```

Single message format:
```text
Steering update from user while current run was active:

<message>
```

Where:
- `src/agent/steering.rs` function `collapse_steering_messages(messages: Vec<String>) -> String`.

Why: preserves user order, makes origin explicit, satisfies hard constraint to not preserve separate `user_input` events.

Acceptance:
- Three queued messages produce exactly one collapsed string and one `SessionEventKind::UserInput` on injection.
- Separator is readable and deterministic.

Guardrails:
- Do not create one provider item per queued message.
- Do not use `ProviderContextItem`; steering is user input.
- Do not redact before provider injection; existing user prompts are provider-visible raw intent. Display path remains redacted.

Verification:
- Unit tests for single/multiple collapse and whitespace trimming.

## Phased Implementation

### Phase 1 — Agent Steering Queue Type — Completed

What:
- Add `src/agent/steering.rs` with queue, collapse, caps, tests.
- Export crate-private module from `src/agent/mod.rs`.

Where:
- `src/agent/mod.rs:1-9` module list.
- New `src/agent/steering.rs`.

Why: isolates cross-thread payload mechanics from TUI controller and agent loop.

Acceptance criteria:
- `AgentSteering::try_enqueue` accepts ordered non-empty messages.
- `drain_collapsed` atomically empties queue and returns one collapsed message.
- Over-count rejects without mutating queue.

Guardrails:
- No public crate exports in `src/lib.rs`.
- No async primitives; runtime is blocking/synchronous.

Verification:
- `cargo test agent::steering`

### Phase 2 — Wire Queue Through TUI Worker Without CLI Struct Changes — Completed

What:
- Add steering handle to worker state only.
- Add TUI-only runner/AgentSession wrapper functions that accept steering separately from existing request structs.
- Instantiate queue only for normal provider runs in Mission Control.
- Pass no steering to bash-mode and all existing CLI/subagent paths.

Where:
- `src/tui/worker.rs:72-78` add field.
- `src/tui/controller/app.rs:939-999` create `AgentSteering`, clone into `WorkerState`, clone into thread, call new TUI-only runner wrapper.
- `src/agent/runner.rs:350-550` add `run_provider_once_streaming_with_steering(config, instructions, skills, options, steering)` and private shared helper with final parameter `Option<AgentSteering>`.
- `src/agent/mod.rs:500-560` add `run_print_with_tools_streaming_output_cancellable_with_steering(provider, request, steering)` and private inner helper that receives `Option<AgentSteering>`.
- Keep `src/agent/runner.rs:19-29` `ProviderRunOptions` unchanged.
- Keep `src/agent/mod.rs:95-111` `AgentRunRequest` unchanged.

Why: adding required fields to `ProviderRunOptions` or `AgentRunRequest` would force edits across CLI/subagent/test call sites. User explicitly forbids CLI changes.

Acceptance criteria:
- Active provider worker has steering handle.
- Bash-mode worker has no steering injection.
- Existing `run_provider_once_streaming(...)` signature and existing `ProviderRunOptions { ... }` literals compile unchanged.
- `src/cli/interactive.rs`, `src/cli/print.rs`, and `src/shell/` remain untouched.
- Existing cancellation behavior unchanged.

Guardrails:
- No changes to `src/shell/`.
- No changes to `src/cli/interactive.rs`.
- Do not add fields to `ProviderRunOptions` or `AgentRunRequest` for v1 steering.

Verification:
- `rg "ProviderRunOptions \\{" src/cli src/tui src/agent/tests`
- `cargo check` proves CLI call sites compile without edits.

### Phase 3 — Active Submit Queues Steering — Completed

What:
- Change active non-slash prompt submission from reject to queue.
- Keep slash commands requiring idle blocked exactly as today.
- Keep `/help`, `/system-prompt`, `/quit` behavior unchanged.

Where:
- `src/tui/input/submit_command.rs:3-8` add decision variant `QueueSteering` or replace active reject logic.
- `src/tui/input/submit_command.rs:82-89` return queue decision for active non-empty prompts.
- `src/tui/controller/app.rs:856-865` enqueue into `self.worker.as_ref().and_then(|w| w.steering.clone())` instead of sending active-run error.
- `src/tui/state/mod.rs:638-657` add generic toast helper or steering-specific toast.

UX:
- On enqueue: clear prompt input via existing submit flow, status `steering queued for next provider turn (N pending)`.
- Toast optional: `Steering queued` with success severity.
- On reject by caps: keep text in prompt input unchanged; status `steering queue full; message not queued`; no transcript card.

Why: user receives explicit feedback that text is queued, not injected yet.

Acceptance criteria:
- Active normal prompt queues and returns `true`/clears prompt consistently with normal submit.
- Active slash commands requiring idle still reject with existing messages.
- If previous worker is shutting down and no active queue is available, reject with `previous prompt worker still shutting down`.

Guardrails:
- Do not queue unknown slash commands as steering; preserve unknown-command diagnostic path.
- Do not queue while no active worker exists.
- Do not send steering through `TuiEvent::Error` unless rejected.

Verification:
- Add/adjust tests near existing submit tests in `src/tui/mod.rs` or controller test module:
  - active prompt queues steering instead of `prompt already running`.
  - active `/model` still blocked.
  - queue cap rejection keeps status clear.

### Phase 4 — Inject After Tool Lifecycle Before Next Provider Request — Completed

What:
- Drain collapsed steering after full tool lifecycle + `finish_tool_iteration()`, before loop builds next `ProviderRequest`.
- Persist exactly one `SessionEventKind::UserInput` when injected.
- Replay detects injected steering by `STEERING_HEADER` prefix and keeps it inside the active turn when continuation conditions pass.
- Append exactly one `ProviderConversationItem::Message(ChatMessage::user(collapsed))` to `AgentTurnState`.
- Emit `OutputEvent::UserPrompt { text: collapsed }` at injection time so transcript shows provider-visible steering when it becomes real.

Where:
- `src/agent/turn_state.rs:84-89` reuses `append_provider_context_items` for the injected user message.
- `src/agent/mod.rs:806-807` immediately after `turn_state.finish_tool_iteration(); cancellation.check()?;` and before next loop iteration request assembly at `src/agent/mod.rs:655-663`.
- `src/context/mod.rs:164-176` / `finalize_active_turn` replay behavior must be verified and adjusted so mid-run injected `UserInput` does not drop prior assistant/tool lifecycle items.
- Helper in `src/agent/mod.rs`, e.g. `inject_pending_steering(...) -> anyhow::Result<bool>`.

Pseudo-flow:
```rust
turn_state.finish_tool_iteration();
cancellation.check()?;
if let Some(steering) = steering.as_ref()
    && let Some(text) = steering.drain_collapsed()
{
    session_persistence.record_required(SessionEventKind::UserInput, json!({"text": text}))?;
    if let Some(sink) = run.output_sink.as_deref_mut() {
        sink.output_event(OutputEvent::UserPrompt { text: text.clone() })?;
    }
    turn_state.append_provider_context_items([ProviderConversationItem::Message(
        ChatMessage::user(text),
    )]);
}
```

Replay behavior:
- `src/context/mod.rs` imports `STEERING_HEADER` from `src/agent/steering.rs`.
- Replay uses prefix match on `STEERING_HEADER` to detect injected steering `UserInput` events.
- Matching steering input continues the active turn only when provider activity exists and no assistant/provider failure/completion boundary was already seen.

Why: this is after tool result append at `src/agent/tool_lifecycle.rs:422-429` and before provider request construction at `src/agent/mod.rs:657-663`. Replay no longer treats steering-prefixed `UserInput` as a new turn boundary when active-turn continuation conditions hold; prefix match preserves pre-steering tool context.

Acceptance criteria:
- Provider request order: initial user → assistant/tool items → tool result → collapsed steering user → next provider request.
- Session JSONL order mirrors provider-visible order.
- Replay order matches live provider-visible order after process restart.
- No injection into in-flight stream.

Guardrails:
- Do not drain before `run_tool_lifecycle` completes.
- Do not persist if `cancellation.check()` fails before injection.
- Use `record_required` for injected user input; persistence failure must stop before provider sees unpersisted steering.
- Do not include TUI-only queue status in provider messages.
- Do not rely on uncommitted-turn EOF recovery for mid-run steering replay.

Verification:
- Agent loop test with fake provider:
  - first provider response calls a tool.
  - test enqueues steering while tool/continuation boundary is reachable.
  - second provider request includes one collapsed user message after tool result.
  - session has one additional `user_input`, not multiple.
- Replay regression:
  - persist session with initial user, assistant/tool call/result, injected steering `user_input`, final assistant.
  - `build_conversation_replay` returns all items in same provider-visible order.

### Phase 5 — Final Assistant Boundary Policy — Completed

Decision: defer Rank 2 final-assistant continuation for v1.

What:
- Do not continue same run after final assistant just because steering is queued.
- If `tool_calls.is_empty()` path reaches final break and queue still has pending messages, clear queue and notify TUI that steering was not injected because no continuation boundary remained.
- Optional: restore collapsed text to prompt input is hard from worker thread; instead show transcript diagnostic/status. User can resubmit if needed.

Where:
- `src/agent/mod.rs:727-775` final assistant path before `break`.
- Use existing `OutputEvent::Diagnostic` through TUI sink with critical delivery; avoid new `TuiEvent` unless implementation proves existing output path insufficient.

Why: avoids surprising auto-run after final answer and avoids multiple assistant cards/run lifecycle ambiguity.

Acceptance criteria:
- Pending steering at final assistant completion is not persisted.
- User sees `steering not injected; run completed before next provider turn`.
- Run still completes normally.

Guardrails:
- Do not auto-start a new provider run.
- Do not persist final-uninjected queued text.
- Do not silently drop pending queue.

Verification:
- Agent test: queued steering + provider final with no tools yields no extra `user_input` and emits diagnostic/not-injected event.

Open user decision:
- Include Rank 2 later? If yes, separate plan required for assistant card segmentation, run lifecycle semantics, and continuation status.

### Phase 6 — TUI Feedback and Display — Completed

What:
- Show three states clearly: queued, injected, not injected.

Where:
- `src/tui/controller/app.rs:856-872` queued/rejected status.
- `src/tui/worker.rs:101-121` final event handling if status needs cleanup.
- `src/tui/state/mod.rs:638-657` toast helper.
- `src/tui/state/mod.rs:1381-1450` existing `OutputEvent::UserPrompt` and `Diagnostic` transcript handling.
- `src/tui/events/delivery.rs:13-30` if adding new `OutputEvent`; otherwise existing `UserPrompt`/`Diagnostic` are already critical.

UX contract:
- Queued text is not transcript user card yet.
- Injected text appears as normal `you:` card when provider will see it.
- Not-injected appears as diagnostic/error/status, not as `you:` card.

Why: avoids false “model saw it” UX.

Acceptance criteria:
- User can distinguish pending queue from provider-visible history.
- Queued messages never appear as normal transcript user cards until injected.

Guardrails:
- Do not persist toast/status state.
- Do not add raw control sequences or unsanitized content to diagnostic output.

Verification:
- Reducer tests for `OutputEvent::UserPrompt` continue to render injected steering as normal user card.
- Manual real-TTY smoke: active run, type steering, observe queued status; after tool boundary observe `you:` card.

### Phase 7 — Persistence and Replay — Completed

What:
- Reuse `SessionEventKind::UserInput` for injected steering.
- Make mid-run steering replay-safe: `src/context/mod.rs` detects `UserInput` text that starts with `STEERING_HEADER` and keeps it in the active turn when provider activity exists and no completion/failure boundary has been seen.
- Replay must preserve the tool lifecycle before injected steering, not summarize/drop it as uncommitted provider activity.

Where:
- `src/agent/mod.rs:602-609` initial persistence pattern to mirror.
- `src/agent/mod.rs:806-807` inject helper writes steering `UserInput` before appending provider-visible user item.
- `src/context/mod.rs:164-176` and `src/context/mod.rs:250-315` replay boundary/finalization logic.
- `src/context/mod.rs` imports `STEERING_HEADER` from `src/agent/steering.rs`; replay detection uses `text.starts_with(STEERING_HEADER)`.

Why: session history must match provider-visible history. Enqueue-only is TUI-local and must not survive cancel/error.

Acceptance criteria:
- Canceled before boundary: no steering `user_input` persisted.
- Injected at boundary: exactly one steering `user_input` persisted.
- Replay builds one user message for collapsed steering.
- Replay preserves preceding assistant/tool call/tool result items before steering.

Guardrails:
- Do not create steering-specific session event for provider-visible input.
- Do not record queued-only messages as diagnostics containing full user text.
- Do not let `UserInput` boundary cause prior tool lifecycle loss.

Verification:
- Session replay test in `src/agent/tests/session_replay.rs` or `src/context/mod.rs` tests validates collapsed steering replay as one user message and validates preceding tool items survive.

### Phase 8 — Documentation and PRD Activation — Completed

What:
- Update user docs if implementation changes visible Mission Control behavior.
- Move PRD from Draft to Active when implementation starts; Completed after acceptance criteria pass.

Where:
- `docs/prd/0062-real-time-message-steering-mission-control-tui.md`
- `docs/prd/README.md`
- Likely `README.md` and `docs/features/*` Mission Control docs if present.

Why: user-visible TUI behavior must be documented and PRD index must match status.

Acceptance criteria:
- Docs explain “queued for next provider turn,” not in-flight stream injection.
- Docs state CLI excluded.

Guardrails:
- No prompt template changes unless implementation adds provider-visible steering wrapper text that needs policy explanation. If prompts change, update both `prompts/tools.md` and `src/agent/prompt.rs` per repo convention.

Verification:
- Readback PRD/index after status updates.

## Tests Required

Unit:
- `src/agent/steering.rs`
  - trims/rejects empty.
  - preserves order.
  - collapse single vs multiple.
  - drains atomically and empties queue.
  - count cap rejects without mutation.
- `src/tui/input/submit_command.rs`
  - active non-empty prompt returns queue decision.
  - empty still ignored.
  - idle prompt accepted.

TUI/controller:
- `src/tui/mod.rs` or controller test module:
  - active normal prompt enqueues and no longer sends `prompt already running`.
  - active idle-required slash commands remain rejected.
  - unknown slash commands remain diagnostics, not steering text.
  - previous worker shutting down still rejected.
  - cancellation clears pending queue and does not persist.

Agent/integration:
- Fake provider/tool continuation test in `src/agent/tests/tools_continuation.rs`:
  - queued messages collapse into one user message after tool result before next provider call.
  - persistence writes exactly one steering `user_input`.
  - provider request contains steering after tool result.
- Final no-tool test:
  - queued steering not injected; no persistence; diagnostic emitted.
- Replay test in `src/agent/tests/session_replay.rs` or `src/context/mod.rs`:
  - injected collapsed `user_input` replays as one user message.
  - preceding assistant/tool call/tool result items survive before injected steering.

Regression:
- Existing Alt-C cancellation test still passes.
- Existing TUI event delivery tests still mark `UserPrompt`, `AssistantComplete`, `Diagnostic`, and final events critical.

Manual:
- 2026-06-19: Implementation complete. Automated verification reported 1679 passed, 0 failed, 10 ignored. Manual real-TTY Mission Control smoke remains pending.

## Risks Ranked

1. False real-time UX. Impact: user thinks provider saw queued text during current stream. Mitigation: wording `queued for next provider turn`; transcript only on injection.
2. Final-answer lost intent. Impact: no tool continuation means no primary boundary. Mitigation: v1 defers Rank 2 and emits not-injected diagnostic.
3. Persistence/order mismatch. Impact: replay sends stale/duplicated steering. Mitigation: persist only in same helper that appends provider user item; `record_required` before append/request.
4. Race around request construction. Impact: steering waits one extra cycle. Mitigation: drain only before request assembly after `finish_tool_iteration`, never after request is built.
5. Slash command leakage. Impact: `/model` becomes provider text. Mitigation: command dispatch remains before submit decision; active idle-required commands reject.
6. Queue overload. Impact: many queued interventions can create one large user input. Mitigation: 16-message cap only in shipped v1.
7. Cancel/shutdown stale queue. Impact: canceled steering injected later. Mitigation: queue owned by worker; clear/drop on cancel/end; no globals.
8. Visual duplication. Impact: queued and injected appear as duplicate user cards. Mitigation: queued status/toast only; `UserPrompt` only on injection.

## Verification Commands

Run after implementation:

```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```

Focused first pass:

```bash
cargo test agent::steering
cargo test tui::
cargo test agent::tests::tools_continuation
cargo test agent::tests::session_replay
```

## Resolved Decisions

1. Rank 2 final-assistant continuation: deferred; future support needs separate UX/run-lifecycle plan.
2. Queue cap values: implemented as 16 messages only.
3. Not-injected recovery: diagnostic/status only; collapsed text is not returned to prompt editor.
4. Wrapper text: implemented as `Steering update from user while current run was active:`.

## Implementation Status

COMPLETED on 2026-06-19. Phases 1-8 are complete except manual real-TTY smoke, which remains an explicit verification caveat. PRD-0062 is Completed with the manual smoke acceptance criterion left unchecked.

## Deviations from Original Plan

- Replay detection shipped as text prefix match on `STEERING_HEADER` (`Steering update from user while current run was active:`), imported by `src/context/mod.rs` from `src/agent/steering.rs`.
- No separate replay event shipped for steering replay. `UserInput` with matching steering prefix continues the active turn when replay safety conditions pass.
- Injection shipped at the tool-continuation boundary in `src/agent/mod.rs`: after `turn_state.finish_tool_iteration()` and `cancellation.check()?`, before the next provider request.
- Injection persists one `SessionEventKind::UserInput`, emits `OutputEvent::UserPrompt` so transcript shows a `you:` card when provider will see it, and appends one `ChatMessage::user(...)` through turn state provider context items.
- Final-assistant boundary does not continue the loop. Pending steering is cleared and `OutputEvent::Diagnostic` emits `Steering not injected; no continuation boundary`; nothing is persisted.
- Queue cap shipped as `MAX_PENDING_STEERING_MESSAGES = 16` messages only.
