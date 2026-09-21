# Mission Control TUI `/new` Command Execution Plan

## Objective

Implement only real `/new` execution in Mission Control TUI: submitting exactly `/new` after trimming creates and switches to a new session, clears old transcript/activity/detail UI, updates status, and never sends `/new` to the provider or records it as a normal user prompt.

## Constraints and Guardrails

- Keep scope narrow: do not implement a general TUI slash-command executor or change classic shell behavior.
- Preserve existing `/quit` handling in `src/tui/input.rs`.
- Do not send `/new` to `run_provider_once_streaming` and do not append it as a normal prompt/assistant transcript entry.
- Do not persist TUI display-only state to JSONL.
- Reuse existing session semantics from `ShellState` / `handle_builtin(BuiltInCommand::New, ...)` or `SessionManager::create`; do not invent a second session-id lifecycle.
- Do not modify generated `AGENTS.md` files.
- No new dependencies, no async runtime migration, no broad command framework.

## Evidence Read

- `src/AGENTS.md`: session and shell commands are runtime seams; TUI display state must not be persisted.
- `src/tui/AGENTS.md`: TUI owns display/input only; provider work stays on existing blocking worker/channel path.
- `docs/prd/0008-mission-control-tui-new-command-execution.md`: exact `/new` only, clear transcript/activity/detail/autocomplete state, reject while active, document TUI boundary.
- `.agents/skills/rust-dev/SKILL.md`: prefer minimal idiomatic Rust, targeted tests first, then broader verification.
- Relevant files inspected: `src/tui/mod.rs`, `src/tui/state.rs`, `src/tui/input.rs`, `src/sessions/mod.rs`, `src/shell.rs`, `src/commands/mod.rs`, `README.md`, `tests/foundation.rs`.

## Implementation Tasks

### 1. Add a display-state reset operation

**What**
- Add a method on `MissionControlState`, e.g. `reset_for_new_session(&mut self)`, in `src/tui/state.rs`.
- Clear state tied to the previous session view:
  - `nodes`
  - `roots`
  - `children`
  - `expanded`
  - `transcript`
  - `selected` -> `0`
  - `transcript_scroll` -> `0`
  - `activity_scroll` -> `0`
  - `detail_scroll` -> `0`
  - `autocomplete` and `autocomplete_dismissed_token` via `clear_autocomplete()`
- Leave status/focus/help/cursor behavior alone except for prompt/autocomplete fields already cleared by submit handling. If implementation chooses to call this method outside normal submit flow, also call `clear_prompt_input()` first or explicitly reset prompt fields.
- Do not touch `ShellState` fields from this display-state method; in particular, do not clear provider config, auth state, current runtime config, or `pending_skill_context`.

**References**
- `src/tui/state.rs`
- Existing helpers: `clear_prompt_input`, `take_prompt_for_submit`, `clear_autocomplete`, `selected_activity_text`, `transcript_text`

**Acceptance criteria**
- After reset, `transcript_text()` returns `Transcript will appear here.`.
- After reset, `selected_activity_text()` returns `No activity selected.`.
- Activity collections are empty and all activity/detail/transcript scroll offsets are zero.
- Autocomplete is not visible and dismissed-token state is cleared.
- Existing status, focus/help state, provider config, auth state, runtime config, and `pending_skill_context` are not cleared by the reset operation.

**Guardrails**
- Do not serialize or record reset state.
- Do not clear provider/auth/session/runtime config here.
- Do not clear status inside `reset_for_new_session()`; `/new` command execution sets the success status directly after reset.
- Do not reset unrelated user preferences like help visibility unless needed by existing rendering invariants.
- Do not clear `ShellState.pending_skill_context`; `/new` must preserve it for the next real provider prompt.

**Verification**
- Add/extend unit tests in `src/tui/state.rs` that seed transcript, activity node(s), selection, scroll offsets, and autocomplete, then assert all acceptance criteria after `reset_for_new_session()`.
- Targeted command for implementation phase: `cargo test tui::state reset_for_new_session` or, if test names differ, `cargo test tui::state`.

### 2. Add a minimal TUI `/new` recognizer and active-run/stale-event routing

**What**
- In `src/tui/mod.rs`, add a private helper, e.g. `fn is_new_session_command(prompt: &str) -> bool { prompt.trim() == "/new" }`.
- Keep it exact: accept surrounding whitespace, reject `/new please`, `/new\ntext`, `/new-session`, and unknown slash commands.
- Change the submit call site in `MissionControlApp::run` from `self.submit(prompt)` to `self.submit(prompt, &mut state, &receiver)` so command execution can reset the visible UI immediately and can drain already-queued provider events before reset.
- Change `MissionControlApp::submit` signature accordingly. If a narrower helper is preferred, it must receive `&Receiver<TuiEvent>`; the stale drain must happen in the run/submit path where the receiver is available, not in a worker or sender-only helper.
- Add a private stale-drain helper for the `/new` path, e.g. `fn drain_stale_tui_events(receiver: &Receiver<TuiEvent>) -> DrainResult`, that repeatedly `try_recv()`s and discards already-queued `TuiEvent::Output`, `TuiEvent::Activity`, `TuiEvent::Error`, `TuiEvent::Done`, and `TuiEvent::RunFinished` from the previous completed worker instead of applying them to `MissionControlState`.
- At the start of `submit`, before provider-worker setup:
  1. If any worker handle has finished, join it so `active_run` is current before command/active-run decisions.
  2. Ignore empty prompts as today.
  3. If `is_new_session_command(&prompt)` and `active_run` is true, send a status/error event with `cannot start a new session while a prompt is running` and return; do not drain events for a still-running worker.
  4. If `is_new_session_command(&prompt)` and no run is active, drain already-queued stale TUI events for the completed previous worker, then execute Task 3 and return.
  5. For non-command prompts, preserve existing active-run rejection (`prompt already running; wait for completion`) and provider submission behavior.

**References**
- `src/tui/mod.rs`
- `submit_decision`
- `MissionControlApp::run`
- `MissionControlApp::submit`
- `run_provider_once_streaming` call site

**Acceptance criteria**
- `/new` takes the command path before `run_provider_once_streaming` setup.
- `/new please` remains a normal prompt unless future command handling changes it.
- Active provider run blocks `/new` with the PRD status and no session switch.
- If a previous provider worker has already completed but its `Output`/`Activity`/`Done`/`RunFinished` events are still queued, `/new` joins the worker and drains those stale events before resetting the UI.
- Drained stale events are discarded and cannot repopulate transcript/activity/detail state or overwrite the `/new` success status after reset.
- Existing empty prompt and normal prompt behavior is not regressed.

**Guardrails**
- Do not use `CommandRegistry` to execute every command. This task is `/new` only.
- Do not change `/quit` input behavior except tests/documentation as needed.
- Do not create a worker thread for `/new`.
- Do not call the normal `drain_tui_events()` applying helper after reset to handle old events; queued old provider events must be removed before reset/status.

**Verification**
- Add unit tests in `src/tui/mod.rs` for the recognizer, active-run rejection helper/path, and stale-event drain helper.
- Include a test that `/new please` is not recognized.

### 3. Reuse existing session creation semantics for TUI `/new`

**What**
- Add a small private helper in `src/tui/mod.rs`, e.g. `fn execute_new_session_command(shell_state: &mut ShellState, ui_state: &mut state::MissionControlState) -> anyhow::Result<String>`.
- Prefer calling `crate::shell::handle_builtin(crate::commands::BuiltInCommand::New, None, shell_state)` to reuse the classic shell semantics:
  - `SessionManager::create()`
  - update `ShellState.current_session`
  - return `new session: <id>`
- On success:
  - only after Task 2 has joined any completed worker and drained queued stale events, call `ui_state.reset_for_new_session()`
  - set `ui_state.status` directly to the returned message (`new session: <id>`); do not enqueue the success status through `TuiEvent`, because stale queued events must not be able to overwrite it after reset
  - leave prompt cleared by the existing `take_prompt_for_submit` path
- On failure:
  - surface the error through the existing status event path (`TuiEvent::Error(error.to_string())`)
  - do not clear old transcript/activity state beyond the prompt already consumed by existing submit behavior
  - do not call provider

**References**
- `src/tui/mod.rs`
- `src/shell.rs` (`ShellState`, `handle_builtin`, `BuiltInCommand::New` branch)
- `src/sessions/mod.rs` (`SessionManager::create`, `Session`)

**Acceptance criteria**
- `self.state.current_session` changes to the new session after `/new` success.
- Success status contains the new session id and is set directly on `MissionControlState`.
- Old transcript/activity/detail UI is cleared on success.
- Already-queued events from the completed previous worker cannot add transcript lines, activity nodes, selected detail, or `run complete` status after `/new` succeeds.
- No provider worker is spawned and no `OutputEvent::UserPrompt { text: "/new" }` appears.

**Guardrails**
- Do not record a diagnostic/session event for successful `/new` unless existing shell semantics already do so.
- Do not create the session JSONL file until first event append; preserve `SessionManager::create()` behavior.
- Do not alter provider auth/model/skill context except keeping existing `ShellState` fields intact.
- Do not drain events after setting the `/new` success status; stale old events must be drained before reset/status.

**Verification**
- Add a unit test with a temporary session root that calls the helper, asserts a new active session id exists, asserts the returned status starts with `new session: `, and asserts reset UI empty states.
- Add a submit-path regression test that seeds the receiver with stale old `Output`, `Activity`, `Done`, and `RunFinished` events from a completed prior worker, submits `/new` with no active run, and asserts after submit plus a normal event-drain tick that transcript/activity/detail remain empty and status is still `new session: <id>`.
- Add a test around the submit command path if practical by setting `active_run = false` and verifying no worker is created after `/new`.

### 4. Preserve provider-submission behavior for all non-`/new` prompts

**What**
- Keep existing provider path unchanged for normal prompts and unsupported slash text.
- Unknown slash commands should continue to be submitted as prompts in TUI mode for this narrow implementation, except `/quit` which is still handled by input.
- Ensure the `/new` branch returns before `skill_context = self.state.take_skill_context()` so a pending skill context is preserved and not consumed by `/new`.

**References**
- `src/tui/mod.rs`
- `src/tui/input.rs`
- `src/commands/mod.rs`

**Acceptance criteria**
- `/model`, `/login`, `/skill:<name>`, and unknown slash text are not executed by the TUI in this change.
- Pending skill context is preserved and not consumed by `/new`.
- Existing provider worker setup remains byte-for-byte or logically unchanged outside the new early return.

**Guardrails**
- Do not introduce broad `ShellAction` handling in TUI.
- Do not route unsupported slash commands through `handle_builtin`.

**Verification**
- Add/maintain tests that show `/quit` still exits from input before app submit.
- For `/new`, assert no worker is created; for other prompts, rely on existing submit path tests or add helper-level tests if needed.

### 5. Update TUI help and README text

**What**
- Update `src/tui/input.rs::help_text()` final slash-command line to state that `/new` starts a fresh session and `/quit` exits; other slash commands are only suggested/not executed in TUI mode.
- Update the Mission Control TUI section in `README.md` to say:
  - `/new` executes in TUI mode and clears transcript/activity/detail UI.
  - `/quit` exits in TUI mode.
  - Broader classic-shell slash commands remain future work in TUI mode.

**References**
- `src/tui/input.rs`
- `README.md`

**Acceptance criteria**
- User-facing text no longer says all non-`/quit` slash commands are unprocessed.
- Documentation does not imply `/model`, `/login`, `/resume`, `/compact`, or `/skill:<name>` execute in TUI mode.

**Guardrails**
- Keep wording short and accurate.
- Do not update PRD/ADR status as part of implementation unless separately requested.

**Verification**
- Existing/help-related tests in `src/tui/input.rs` should pass.
- `cargo test tui` covers TUI help/render/input tests.

### 6. Add/adjust foundation coverage only if needed

**What**
- `tests/foundation.rs` already verifies `/new` exists in the command registry. Keep this test intact.
- Only adjust foundation tests if documentation/registry expectations require it; no registry change is expected.

**References**
- `tests/foundation.rs`
- `src/commands/mod.rs`

**Acceptance criteria**
- Registry still contains `/new` as `BuiltInCommand::New`.
- No new public export is added solely for testing unless there is an integration-test reason.

**Guardrails**
- Do not change command registry semantics for TUI execution.

**Verification**
- `cargo test --test foundation slash_command_registry_contains_mvp_and_skill_commands` if this file changes.

## Recommended Implementation Order

1. Add `MissionControlState::reset_for_new_session()` and focused state test.
2. Add `is_new_session_command()` tests in `src/tui/mod.rs`.
3. Change `MissionControlApp::run` / `submit` signature to pass mutable UI state.
4. Add `execute_new_session_command()` using existing shell `/new` semantics.
5. Add active-run rejection path for `/new` before provider setup.
6. Add submit/helper tests proving `/new` updates session/UI status, drains stale queued old events before reset, and creates no worker.
7. Update `src/tui/input.rs::help_text()` and `README.md` TUI wording.
8. Run targeted checks, then full test suite.

## Verification Plan for Implementation

Smallest relevant checks first:

```sh
cargo fmt --check
cargo test tui::state
cargo test tui
```

If `tests/foundation.rs` changes:

```sh
cargo test --test foundation slash_command_registry_contains_mvp_and_skill_commands
```

Final full verification:

```sh
cargo test
```

Do not claim verification unless these commands are actually run by the implementation pass and results are captured.

## Risks and Mitigations

- **Risk:** Current input handling clears the prompt before `MissionControlApp::submit` knows whether active-run rejection will happen.  
  **Mitigation:** Accept existing submit semantics unless product explicitly requires preserving rejected `/new` text; status must still be clear and no session switch/provider call may occur.
- **Risk:** Calling `handle_builtin` from TUI could tempt broad command execution.  
  **Mitigation:** Only call it inside the exact `/new` branch with `BuiltInCommand::New`.
- **Risk:** Resetting too much display state could surprise users.  
  **Mitigation:** Clear only old session display artifacts required by PRD; preserve focus/help/runtime state.
- **Risk:** Worker completion race leaves `active_run` stale.  
  **Mitigation:** Join finished worker before command decision when possible, then reject only truly active runs.
- **Risk:** Stale queued provider events from a completed previous run repopulate transcript/activity UI or overwrite `/new` success status after reset.  
  **Mitigation:** In the submit path where the receiver is available, join the completed worker and drain/discard queued old TUI events before executing `/new`, then set success status directly on `MissionControlState`.

## Open Questions / Unknowns

- **Observed:** PRD recommends accepting `/new` after trimming surrounding whitespace; plan follows that.
- **Observed:** Existing input consumes prompt text on submit before app-level routing.
- **Unknown:** Whether product wants rejected active-run `/new` text restored in the prompt. This plan does not restore it to avoid broad prompt-submit refactoring.
