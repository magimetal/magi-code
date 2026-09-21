# Alt-C Running Prompt Cancellation Implementation Plan

## Scope

Implement PRD-0031 for Mission Control TUI only: Alt-C requests cancellation of the active prompt, the transcript border shows the active user prompt plus a darker-green non-bold `(alt-c to cancel)` hint only while actionable, and TUI-only running/canceling render state is not persisted.

## Observed Current State

- `Cargo.toml` uses Rust 2021 with `ratatui = 0.30` and `crossterm = 0.29`.
- `src/tui/mod.rs` already runs prompt work on a blocking worker thread and has `WorkerState { handle, cancel: Arc<AtomicBool>, login_manual }` plus `cancel_active_worker()`.
- The existing cancel flag is only checked before and after `run_provider_once_streaming`; it does not currently interrupt provider streaming callbacks or stop tool/continuation work at safe boundaries.
- `src/tui/keybindings.rs` already maps `Alt-C` in the Activity context to `CollapseAll`; cancellation must take priority only while a prompt is cancelable so non-running activity behavior is preserved.
- `src/tui/render_transcript.rs` owns the transcript border title and already supports styled Ratatui `Line` titles.
- `ActivityStatus::Canceled` already exists in `src/output.rs` and has TUI render styling/marks.

## Task 1 — Add display-only running prompt state

### What
Add explicit TUI state for the active prompt lifecycle, without changing session/provider schemas.

Proposed shape:

```rust
pub(crate) enum RunningPromptStatus {
    Running,
    Canceling,
    Canceled,
}

pub(crate) struct RunningPromptState {
    pub(crate) text: String,
    pub(crate) status: RunningPromptStatus,
}
```

Add `MissionControlState` methods such as:
- `start_running_prompt(text: String)`
- `request_running_prompt_cancel()`
- `finish_running_prompt()` / `clear_running_prompt()`
- `running_prompt_cancelable() -> bool`

### References
- `src/tui/state.rs`
- `src/tui/mod.rs` (`submit`, `drain_tui_events`, `RunFinished` handling)

### Acceptance Criteria
- Starting a normal prompt stores the submitted prompt text as display-only state.
- Cancellation request changes state to non-cancelable/canceling.
- `RunFinished`, successful completion, failed completion, session switch, and `/new` clear stale running prompt state.
- Running prompt state is not read from or written to JSONL session events.

### Guardrails
- Do not serialize running prompt border/hint/focus/layout state.
- Do not use provider/system/developer prompt text for the border; use the exact submitted user prompt.
- Keep state transitions in reducer/app logic, not render code.

### Verification
- Add focused `src/tui/state.rs` unit tests for start → canceling → clear and reset/session-clear behavior.

## Task 2 — Route Alt-C as cancel while a prompt is cancelable

### What
Add `InputAction::CancelRunningPrompt`. In `handle_key_inner`, check for `Alt-C` before context keybinding resolution only when `state.running_prompt_cancelable()` is true. If no prompt is running/cancelable, preserve existing behavior: in Activity context `Alt-C` still collapses all; in Prompt context it remains a no-op/editor-safe.

### References
- `src/tui/input.rs`
- `src/tui/keybindings.rs`
- Existing tests in `src/tui/input.rs` around modifier bindings and `collapse_all_clamps_child_selection...`

### Acceptance Criteria
- Pressing Alt-C while running returns `InputAction::CancelRunningPrompt` and does not submit or mutate editor text.
- Pressing Alt-C when not running is stable and preserves existing Activity `CollapseAll` behavior.
- Release events do not trigger cancellation.
- Modal/login/setup handling retains its current priority unless a product decision explicitly says global cancellation should cut through modals.

### Guardrails
- Do not remove Activity `Alt-C` collapse-all behavior except while cancellation is actionable.
- Do not route Alt-C through prompt submission paths.
- Do not add configurable keybinding machinery.

### Verification
- Add `src/tui/input.rs` unit tests for:
  - running/cancelable + prompt focused + Alt-C => `CancelRunningPrompt`, input unchanged;
  - running/cancelable + activity focused + Alt-C => `CancelRunningPrompt`, not collapse all;
  - not running + activity focused + Alt-C => existing collapse-all behavior;
  - not running + prompt focused + Alt-C => no prompt mutation/submission.

## Task 3 — Make cancellation effective at existing safe boundaries

### What
Thread a cancellation signal through the TUI worker path so cancellation stops as soon as the blocking architecture safely permits.

Minimal approach:
1. Extend `ProviderRunOptions` with an optional cancellation flag/token.
2. Pass the existing `WorkerState.cancel` `Arc<AtomicBool>` from `src/tui/mod.rs` into `run_provider_once_streaming`.
3. Add cancellation checks in `src/agent_runner.rs` before constructing/starting the provider run and before returning after it.
4. Add cancellation-aware checks in `src/agent.rs` at safe boundaries:
   - before each provider request iteration;
   - from the provider stream callback before forwarding events;
   - after provider stream returns and before dispatching tools;
   - before each tool call and before each provider continuation.
5. Return a distinct internal cancellation error/status so the TUI can render `canceled` instead of a generic provider failure.

This does not need to kill an already-blocking reqwest call or already-started child process in v1; it must prevent additional tool calls/provider continuations after cancellation is observed.

### References
- `src/tui/mod.rs` (`WorkerState`, `cancel_active_worker`, worker spawn in `submit`)
- `src/tui/events.rs` (`TuiOutputSink` can also check the cancellation flag before critical/best-effort sends if that is the smallest seam)
- `src/agent_runner.rs` (`ProviderRunOptions`, `run_provider_once_streaming`)
- `src/agent.rs` (`run_print_with_tools_streaming_output`, tool loop, provider loop)
- `src/tools/` only if a pre-dispatch cancellation check needs to live beside tool dispatch context

### Acceptance Criteria
- Alt-C sets the worker cancellation flag.
- If cancellation is requested before provider work starts, the run exits canceled without provider/tool work.
- If cancellation is requested during streaming and the provider yields another event, the run exits canceled promptly.
- If cancellation is requested after provider returns tool calls, no new tool call starts after cancellation is observed.
- If a blocking provider call or already-running tool cannot be interrupted immediately, the UI reports canceling and does not advertise `(alt-c to cancel)` again.
- After the worker settles, `active_run` is false and a new prompt can be submitted.

### Guardrails
- Preserve blocking/synchronous architecture; do not introduce Tokio or async runtimes.
- Do not widen tool cwd/root/shell/provider safety boundaries.
- Do not send UI-only hint text to providers or sessions.
- Do not treat cancellation as a successful assistant response.

### Verification
- Add targeted agent/runner unit tests with scripted providers to prove:
  - pre-start cancellation returns canceled and records no unexpected provider requests;
  - cancellation during provider callback stops before tool dispatch/continuation;
  - cancellation after first tool result stops before next provider continuation when checked.

## Task 4 — Surface canceling/canceled status in TUI

### What
Handle `InputAction::CancelRunningPrompt` in `MissionControlApp::run` by marking state canceling, calling the worker cancellation path, and surfacing a calm status/transcript/activity indication.

Recommended event additions:
- `TuiEvent::RunCancelRequested { prompt: String }` or direct state mutation on key handling for immediate UI feedback.
- `TuiEvent::RunCanceled { prompt: String }` from the worker when cancellation is observed.

Use existing `ActivityStatus::Canceled` for an activity/diagnostic item if practical; otherwise record a sanitized transcript line such as `canceled: <bounded prompt preview>` through TUI display logic, not as a provider payload.

### References
- `src/tui/mod.rs`
- `src/tui/events.rs`
- `src/tui/state.rs`
- `src/output.rs` (`ActivityStatus::Canceled` already exists)
- `src/tui/activity.rs`, `src/tui/theme.rs` for existing canceled rendering

### Acceptance Criteria
- Pressing Alt-C while running updates status immediately to canceling/canceled.
- The transcript/activity view clearly indicates cancellation without credentials/raw request payloads.
- The hint disappears once cancellation has been requested.
- Final `RunFinished` clears running prompt state and joins/cleans worker state.
- New prompt submission is allowed after cancellation settles; while a worker is still shutting down, existing “previous prompt worker still shutting down” protection may remain.

### Guardrails
- Avoid labeling user cancellation as an error unless an actual failure occurred.
- Sanitize/truncate any prompt preview used in transcript/activity status.
- Do not persist display-only status unless a deliberate durable cancellation event is added and schema-compatible.

### Verification
- Add `src/tui/mod.rs` unit tests where feasible around event draining/state transitions.
- Add state tests for canceled transcript/activity display and clearing.

## Task 5 — Render running prompt and Alt-C hint on the transcript border

### What
Update transcript block title construction to include the running prompt text and cancel hint while actionable.

Recommended rendering:
- Base title remains `Transcript`.
- Add a left-aligned title segment such as: `Transcript · <truncated prompt> (alt-c to cancel)`.
- Render the prompt text with existing title/accent style or a distinct non-secret normal style.
- Render `(alt-c to cancel)` with `Style::new().fg(MATRIX_GREEN.green_dim).bg(MATRIX_GREEN.background)` and no `Modifier::BOLD`.
- When canceling, either show `canceling: <prompt>` without the Alt-C hint or omit the running prompt based on what fits best; do not show a stale actionable hint.

### References
- `src/tui/render_transcript.rs`
- `src/tui/render.rs` (`padded_title_text`, `themed_block` patterns)
- `src/tui/theme.rs`
- `src/tui/transcript.rs` for existing sanitization/truncation helpers

### Acceptance Criteria
- Running prompt text appears on the transcript border while a prompt is running.
- `(alt-c to cancel)` appears immediately next to it only while cancelable.
- Hint style is darker green and non-bold.
- Very long/multiline prompts are sanitized and predictably elided, not wrapped into unusable border text.
- No stale prompt/hint appears after completion/cancellation/reset.

### Guardrails
- Do not allocate or do heavy parsing in render beyond small bounded title construction.
- Do not put ANSI escape sequences into Ratatui text.
- Handle narrow terminal widths gracefully.

### Verification
- Add Ratatui `TestBackend` render tests in `src/tui/render.rs` or `src/tui/render_transcript.rs` for:
  - running prompt title contains prompt and hint;
  - hint cells have `green_dim` foreground and no bold modifier;
  - canceling/non-running state hides the hint;
  - long/multiline prompt is elided/sanitized.

## Task 6 — Update help/README after behavior exists

### What
Document the TUI shortcut and v1 cancellation limit.

### References
- `src/tui/keybindings.rs` help text
- `README.md`

### Acceptance Criteria
- TUI help mentions Alt-C cancellation while a prompt is running.
- README documents `magi-code --tui` Alt-C behavior and notes that already-started blocking provider/tool work may finish its current safe boundary before cancellation settles.

### Guardrails
- Do not document `mc` as an in-repo binary.
- Do not overpromise immediate provider socket or child-process termination.

### Verification
- Existing help-text unit test is updated.
- README text is manually reviewed for accuracy.

## Suggested Implementation Sequence

1. Add state model/methods and tests.
2. Add Alt-C input action/routing and tests, preserving non-running collapse-all behavior.
3. Add cancellation token plumbing through TUI → runner → agent safe boundaries and tests.
4. Add TUI cancel requested/canceled events/status and lifecycle cleanup tests.
5. Add transcript border rendering and render/style tests.
6. Update help and README.
7. Run targeted tests, then broader Rust checks.

## Verification Commands

Run the smallest relevant checks first:

```bash
cargo test tui::input::tests::alt_c
cargo test tui::state::tests::running_prompt
cargo test tui::render
cargo test agent::tests::cancellation
cargo fmt --check
cargo check
```

If exact test filters differ after implementation, use the nearest module filters:

```bash
cargo test tui::input
cargo test tui::state
cargo test tui::render
cargo test agent
```

Manual real-TTY smoke after automated checks:

```bash
cargo run --bin magi-code -- --tui
```

Manual checks:
- submit a long prompt and confirm border shows sanitized/elided prompt plus non-bold darker green `(alt-c to cancel)`;
- press Alt-C and confirm it does not submit editor text;
- confirm canceling/canceled feedback appears and hint disappears;
- after cancellation settles, enter and submit another prompt;
- confirm `/new`, `/quit`, prompt editing, Alt-Up/Alt-Down transcript scrolling, and Activity Alt-C collapse-all when idle still work.

## Risks / Unknowns

- **Observed:** Existing cancellation cannot interrupt a blocking provider request immediately; v1 should state and test safe-boundary cancellation rather than overpromise hard interruption.
- **Observed:** Activity `Alt-C` is already used for collapse-all; priority must be conditional on active cancelability.
- **Unknown:** Exact durable representation for canceled turns is unresolved in PRD-0031. This plan avoids session schema changes unless implementation chooses an explicit schema-compatible diagnostic.
- **Inferred:** Adding a general provider transport abort mechanism may need an ADR; avoid that unless safe-boundary cancellation proves insufficient for PRD acceptance.
