# /sessions Session Switching Modal Implementation Plan

## Objective

Implement PRD-0025 by adding a Mission Control TUI `/sessions` command that opens an existing-style modal listing persisted sessions most-recent-first, supports keyboard and mouse-wheel navigation with overflow scrolling, and switches the active TUI session on `Enter` without provider submission.

## Source Requirements

- Product scope: `docs/prd/0025-session-switching-modal.md`
- Command registry and slash command tests: `src/commands/mod.rs`
- Classic shell command dispatch: `src/shell.rs`
- TUI command routing/lifecycle/mouse handling: `src/tui/mod.rs`
- TUI display state/reducers: `src/tui/state.rs`
- TUI input actions/viewports: `src/tui/input.rs`
- TUI rendering/modal helpers: `src/tui/render.rs`
- TUI help/autocomplete wording: `src/tui/keybindings.rs`, `src/tui/mod.rs::tui_autocomplete_candidates()`
- Session listing/opening/validation: `src/sessions/mod.rs`
- Provider/session context path: `src/agent.rs`, `src/agent_runner.rs`
- User docs/tests: `README.md`, `tests/foundation.rs` only if public API coverage is needed

## Observed Current State

- `CommandRegistry::mvp()` registers `/login`, `/logout`, `/new`, `/model`, `/system-prompt`, `/skills`, and `/quit` through `BuiltInCommand::ALL`; `/sessions` is absent.
- TUI autocomplete is derived from `tui_autocomplete_candidates()` in `src/tui/mod.rs` using an explicit built-in allowlist.
- `MissionControlApp::submit()` handles built-ins before provider submission; `unsupported_slash_command()` has its own explicit known-command list.
- Existing list modal patterns are `SkillsModalState`, `ModelPickerState`, and `LoginPickerState` in `src/tui/state.rs`, rendered via `overlay_block()`, `render_overlay_fill()`, `List`, and `ListState` in `src/tui/render.rs`.
- `src/tui/input.rs` already has modal-first key handling and a viewport type for skills modal list height.
- `src/tui/mod.rs::handle_mouse_event()` currently suppresses all mouse handling while `skills_modal_visible()` and has wheel handling for system prompt modal only; `/sessions` needs explicit modal wheel behavior.
- `SessionManager::list()` returns valid JSONL sessions sorted oldest-to-newest by latest event timestamp/file mtime; `most_recent()` consumes `.last()`. PRD-0025 needs display order newest-to-oldest.
- `ShellState` owns `session_manager` and `current_session`; `/new` switches by assigning `current_session` and calling `MissionControlState::reset_for_new_session()` plus `apply_footer_context()`.
- There is no current path to hydrate historical TUI transcript/activity display from a resumed session; provider context does use session history through `AgentSession::build_messages()`.

## Implementation Decisions

1. **ADR verdict:** no ADR is needed if implementation stays within existing command registry, TUI modal state, `ShellState.current_session`, and `SessionManager` APIs. Create an ADR only if implementation requires changing session JSONL schema, durable TUI state, cross-runtime session ownership, or a new session hydration architecture.
2. **Ordering:** use existing `SessionManager::list()` for validation and activity-time sorting, then reverse in the TUI/session-picker preparation path to satisfy most-recent-first without changing `most_recent()` semantics.
3. **Row labels:** use non-secret metadata only: shortened session id plus current marker and a conservative timestamp/mtime label if exposed by a helper. Do not parse or display prompt/assistant/tool payload previews.
4. **Switch behavior:** selecting a session should set `ShellState.current_session = Some(session)`, clear queued stale TUI events, reset display state as `/new` does, update footer context, and set a truthful status. If historical hydration is not implemented in the same change, status must say the selected session is active and subsequent prompts continue it; do not show the previous transcript.
5. **Classic shell behavior:** register `/sessions` in the shared command registry, but classic shell should return a clear unsupported diagnostic unless an implementation chooses a simple non-interactive list. PRD does not require an interactive classic-shell picker.
6. **Argument handling:** treat `/sessions` with only trailing whitespace as valid. Treat `/sessions <anything>` as unsupported for this feature: show a clear non-secret diagnostic and do not open the modal, switch sessions, or submit provider input.
7. **Fresh switch validation:** before assigning `ShellState.current_session`, revalidate the selected id against a fresh `SessionManager::list()` result or a dedicated existence-check helper that verifies the backing session file still exists. Do not rely on `SessionManager::open(id)` alone for existence validation because it may construct a handle for a deleted/stale session id.

## Phase List

1. Add `/sessions` command metadata and discovery surfaces.
2. Add session-picker row preparation using existing session listing/opening.
3. Add TUI session modal state and reducers.
4. Add modal input and mouse-wheel behavior.
5. Route `/sessions` and selected-session actions in `MissionControlApp`.
6. Render the modal.
7. Update README/help text and tests.
8. Run verification.

## Task 1 — Add Command Registry Metadata

### What

Add `/sessions` as a built-in slash command and include it in TUI autocomplete/help while preserving classic-shell unsupported behavior unless explicitly implemented as plain text.

### References

- Modify `src/commands/mod.rs`: `BuiltInCommand`, `BuiltInCommand::ALL`, `name()`, `description()`, registry test.
- Modify `src/tui/mod.rs::tui_autocomplete_candidates()` explicit allowlist.
- Modify `src/tui/mod.rs::unsupported_slash_command()` explicit known-command list.
- Modify `src/shell.rs::handle_builtin()` for `BuiltInCommand::Sessions` unsupported diagnostic or simple list behavior, including explicit `/sessions <extra>` handling.
- Modify `src/tui/keybindings.rs::help_text()` slash-command wording.

### Acceptance Criteria

- `CommandRegistry::mvp().get("/sessions")` returns `CommandKind::BuiltIn(BuiltInCommand::Sessions)`.
- Registry list order remains deterministic and tests assert the new command.
- TUI slash-command suggestions include `sessions` with a clear description.
- `/sessions` is no longer reported as an unknown command by TUI command routing.
- Classic shell `/sessions` returns a clear TUI-only unsupported message or a documented plain-text list; no interactive picker is promised outside Mission Control.
- `/sessions <extra>` is deterministic: classic shell reports unsupported arguments or equivalent usage text, and Mission Control reports a non-secret usage/status error without opening the modal or submitting to the provider.

### Guardrails

- Do not add aliases or triggers beyond `/sessions`.
- Do not reintroduce removed `/session`, `/resume`, or skill-prefixed commands.
- Do not make autocomplete the execution authority; `MissionControlApp::submit()` must still own behavior.

### Verification

- `cargo test command_registry_registers_mvp_builtins`
- `cargo test shell_sessions_command_reports_unsupported_or_lists_plain_text`
- `cargo test shell_sessions_command_rejects_extra_arguments`
- `cargo test tui_autocomplete_includes_supported_commands`

## Task 2 — Prepare Safe Session Picker Rows

### What

Create a small TUI-facing row type and preparation helper that lists existing sessions newest-first, marks the active session, and exposes only non-secret display fields.

### References

- Modify `src/tui/state.rs` for row type, e.g. `SessionPickerRow { id, label, is_current }`.
- Modify `src/tui/mod.rs` for row preparation near `open_skills_modal()` or new helper.
- Use `src/sessions/mod.rs::SessionManager::list()` for candidate loading and selected-id freshness validation; use `SessionManager::open()` only after freshness validation passes.
- Consider adding a crate-private session display helper in `src/sessions/mod.rs` only if timestamp/mtime formatting cannot be derived safely from existing `Session` APIs.

### Acceptance Criteria

- Session candidates are loaded from `self.state.session_manager.list()?`.
- Invalid filenames remain excluded by existing `SessionManager::list()` validation behavior.
- Display order is descending recent use by reversing `list()` output or by an equivalent local sort that preserves `most_recent()` behavior.
- Active session row is included and marked `current`/`● current` without preventing cancellation or selection.
- Empty list opens an empty-state modal instead of erroring.
- Row labels do not include transcript payloads, prompt text, tool output, provider auth state, API keys, OAuth tokens, account ids, bearer headers, or raw JSONL content.

### Guardrails

- Do not change session JSONL format or `validate_session_id()` rules.
- Do not change `SessionManager::most_recent()` semantics.
- Do not add external dependencies for date formatting; `chrono` already exists if needed.
- Do not scan or display secret-bearing payload fields for previews.

### Verification

- `cargo test session_picker_rows_are_newest_first_and_mark_active`
- `cargo test session_picker_rows_empty_when_no_sessions`
- If a session existence helper is added: `cargo test session_exists_rejects_deleted_session_file`
- Preserve existing `cargo test continue_uses_most_recent_session_by_latest_event_timestamp` expectations.

## Task 3 — Add TUI Session Modal State and Reducers

### What

Represent session switching modal state in `MissionControlState` with selected index and scroll offset, reusing the list modal clamp pattern.

### References

- Modify `src/tui/state.rs` near `SkillsModalState`, `ModelPickerState`, and `LoginPickerState`.
- Existing clamp pattern: `SkillsModalState::clamp()` and `MissionControlState::skills_modal_up/down()`.
- Existing reset behavior: `MissionControlState::reset_for_new_session()`.

### Acceptance Criteria

- Add `SessionPickerState { rows: Vec<SessionPickerRow>, selected: usize, scroll: usize }`.
- Add methods: `open_session_picker(rows, visible_rows)`, `close_session_picker()`, `session_picker_visible()`, `session_picker_up()`, `session_picker_down()`, `session_picker_scroll_up/down()` or wheel-specific methods, and `selected_session_id()`.
- Opening modal hides autocomplete and clamps selection/scroll.
- Empty rows keep `selected = 0`, `scroll = 0`, and `selected_session_id() == None`.
- Keyboard/wheel navigation clamps at top/bottom, keeps selected row visible, and does not wrap unexpectedly.
- `reset_for_new_session()` also closes `session_picker` so session switches/new sessions clear stale modal state.

### Guardrails

- Do not persist modal selection, scroll, or row data to JSONL/settings.
- Do not reset prompt/transcript/activity state merely by opening/canceling the modal.
- Keep modal state display-only under `src/tui/state.rs`.

### Verification

- `cargo test session_picker_open_hides_autocomplete_and_clamps_empty_state`
- `cargo test session_picker_keyboard_navigation_keeps_selection_visible`
- `cargo test session_picker_scroll_clamps_at_bounds`
- `cargo test reset_for_new_session_closes_session_picker`

## Task 4 — Add Modal Input and Mouse-Wheel Behavior

### What

Route keys and mouse wheel to the session modal before prompt/activity handling.

### References

- Modify `src/tui/input.rs`: add `SessionsModalViewport`, default viewport, `InputAction::SelectSession(String)`, modal-first branch.
- Modify `src/tui/mod.rs::handle_mouse_event()` for session modal wheel handling.
- Add render area helper in `src/tui/render.rs`, e.g. `sessions_modal_list_area(area) -> Option<Rect>`.
- Existing modal key branches in `src/tui/input.rs` for skills/model/login/system prompt.

### Acceptance Criteria

- While session modal is open, `Up`/`Down` move only the focused session row.
- `Enter` with a focused row returns `InputAction::SelectSession(session_id)` and closes or lets app close the modal deterministically.
- `Enter` on an empty list is a no-op and keeps cancel available.
- `Esc` closes the modal and leaves the active session unchanged.
- Wheel up/down over the modal list moves selection and scroll in the expected direction, remains bounded at top/bottom, and does not affect transcript, prompt, activity tree, detail, or help scroll.
- Mouse wheel outside the modal while it is open is ignored or follows existing modal-overlay convention; it must not scroll underlying panes.

### Guardrails

- Do not route `/sessions` itself as prompt text after modal open.
- Do not change global keybindings when modal is absent.
- Do not make mouse the only workflow; keyboard remains complete.

### Verification

- `cargo test session_picker_keys_take_priority_over_prompt_and_autocomplete`
- `cargo test session_picker_enter_selects_focused_row_and_empty_enter_noops`
- `cargo test session_picker_escape_closes_without_selection`
- `cargo test session_picker_mouse_wheel_scrolls_list_and_blocks_fallthrough`
- `cargo test session_picker_mouse_wheel_at_bounds_is_bounded`

## Task 5 — Route `/sessions` and Apply Selected Session

### What

Handle `/sessions` in `MissionControlApp::submit()` and apply `InputAction::SelectSession` to switch active session.

### References

- Modify `src/tui/mod.rs::MissionControlApp::submit()` near `/skills` and `/system-prompt` branches.
- Modify `src/tui/mod.rs::run()` action match for new `InputAction::SelectSession`.
- Add helpers near `execute_new_session_command()`: `open_sessions_modal(...)` and `execute_switch_session_command(...)`.
- Use `ShellState.current_session`, `ShellState.session_manager.list()`, `ShellState.session_manager.open(id)` after freshness validation, `apply_footer_context()`, `drain_stale_tui_events()`, and `MissionControlState::reset_for_new_session()`.

### Acceptance Criteria

- `/sessions` with optional trailing whitespace opens the modal when no provider/login worker is active.
- `/sessions <extra>` reports a non-secret usage/status error, does not open the modal, does not switch sessions, and does not submit provider input.
- If a prompt/login worker is active, `/sessions` reports `cannot switch sessions while a prompt is running` or equivalent and does not open the modal.
- Opening `/sessions` starts no provider worker, performs no auth refresh, and enqueues no provider `UserPrompt`/activity/tool events.
- Selecting a different session first takes a fresh snapshot from `self.state.session_manager.list()?` or a dedicated existence-check helper and verifies the selected id is still present/backed by an existing session file.
- Only after freshness validation passes, selecting a different session updates `self.state.current_session` to `SessionManager::open(id)?`, clears stale queued events, resets display state, updates footer session/cwd/git branch, closes modal, and sets status such as `switched session: <short-id>`.
- Selecting the already-active session closes the modal, does not create a new session, does not mutate session history, and sets a truthful status such as `session unchanged: <short-id>`.
- Cancel leaves `self.state.current_session`, footer session, transcript/activity display, session files, provider/model/auth/cwd/tool boundaries, and worker state unchanged.
- If freshness validation fails because the selected session was deleted/stale, report a non-secret status/error, close or refresh the modal deterministically, and leave `self.state.current_session`, footer, provider/model/auth/cwd/tool boundaries, queued worker/provider state, transcript/activity display, and session files unchanged.
- If session opening fails after freshness validation, report a non-secret error and leave active session unchanged.
- Subsequent prompts use the selected `self.state.current_session` in `run_provider_once_streaming()` and session context.

### Guardrails

- Do not create a new session as part of switching.
- Do not append a diagnostic/session event for successful open, cancel, or already-active selection.
- Do not hydrate stale queued output from a previous run into the newly selected display.
- Do not preserve the previous visible transcript after a successful switch if historical hydration is not implemented.
- Do not alter provider, model, auth state, cwd, tool runtime restrictions, or config settings.

### Verification

- Unit tests in `src/tui/mod.rs` using existing `test_app*` helpers:
  - `/sessions` opens modal, no worker, no queued provider events: `cargo test sessions_command_opens_modal_without_provider_submission`.
  - active-run rejection: `cargo test sessions_command_rejects_while_run_active`.
  - extra-argument rejection: `cargo test sessions_command_rejects_arguments_without_provider_submission`.
  - selecting different session updates `current_session`, footer, status, resets display, drains stale events: `cargo test selecting_session_switches_current_session_and_resets_display`.
  - stale/deleted selected session leaves active session and worker/provider state unchanged: `cargo test selecting_deleted_session_reports_error_and_preserves_active_state`.
  - selecting active session is no-op except close/status: `cargo test selecting_active_session_closes_modal_without_mutating_history`.
  - cancel path leaves active session unchanged: `cargo test cancelling_session_picker_preserves_active_session`.
  - subsequent provider run receives selected session; if direct provider test is too broad, assert `app.state.current_session.id()` before spawn: `cargo test selected_session_is_used_for_next_provider_run`.

## Task 6 — Render the Session Modal

### What

Draw a centered `Sessions` modal using existing Mission Control overlay/list styling.

### References

- Modify `src/tui/render.rs`: add `draw_sessions_modal()` and `sessions_modal_list_area()`.
- Existing helpers: `overlay_block()`, `render_overlay_fill()`, `List`, `ListItem`, `ListState`, `MATRIX_GREEN.selection()`.
- Existing render tests for `skills_modal_renders_title_toggles_help_selection_and_empty_state()`.

### Acceptance Criteria

- Modal title is `Sessions`.
- Help line includes `Up/Down move • Mouse wheel scroll • Enter switch • Esc close` or equivalent.
- Rows show non-secret label and a visual current-session marker.
- Highlight/focus style matches existing list modals.
- Visible rows are `rows.iter().skip(scroll).take(list_height)` with selected offset `selected - scroll`.
- Empty state renders `No saved sessions found` and still shows `Esc` close guidance.
- Small terminal sizes do not panic or produce arithmetic overflow.
- Drawing order places session modal with other overlays and above normal panes/autocomplete.

### Guardrails

- Do not display raw JSONL payloads, prompt summaries, tool output, auth state, or credential-derived data.
- Do not introduce a new theme/style system.
- Do not add search/delete/rename/pin/archive UI.

### Verification

- `cargo test sessions_modal_renders_title_help_current_marker_and_selection`
- `cargo test sessions_modal_empty_state_and_small_terminal_do_not_panic`
- `cargo test sessions_modal_does_not_render_secret_payload_fixture_strings`

## Task 7 — Update README and Focused Tests

### What

Document `/sessions` behavior and ensure acceptance coverage exists in the smallest relevant test topology.

### References

- Modify `README.md` slash-command and Mission Control sections.
- Modify tests in `src/commands/mod.rs`, `src/shell.rs`, `src/tui/state.rs`, `src/tui/input.rs`, `src/tui/render.rs`, `src/tui/mod.rs`.
- Use `tests/foundation.rs` only if a public crate export changes; avoid new public exports for this feature.

### Acceptance Criteria

- README lists `/sessions` as Mission Control session switcher, with most-recent-first ordering, `Up`/`Down`, mouse wheel, `Enter`, and `Esc` controls.
- README states classic shell behavior accurately if unsupported or plain-list only.
- README states selecting a session changes subsequent prompt persistence/context to that session and that visible display is refreshed/cleared unless historical hydration is implemented.
- Automated tests cover command registration, modal open/cancel/select flows, descending recent-use ordering, keyboard overflow scrolling, mouse wheel selection/scrolling, empty state, and no provider submission.

### Guardrails

- Do not document an `mc` binary target.
- Do not promise delete/rename/search/session preview functionality.
- Do not claim historical transcript hydration if implementation only clears display and switches context.
- Do not add public exports unless integration tests or external API needs require them.

### Verification

- Manual README readback.
- `rg "sessions|/sessions|Mission Control" README.md src/tui/keybindings.rs src/commands/mod.rs`
- Relevant focused test commands from Tasks 1–6; use exact test-name filters listed there, not broad zero-test-prone module filters.

## Task 8 — Final Verification

### What

Run focused checks during implementation, then broad Rust checks before handoff.

### References

- `Cargo.toml` uses Rust 2021, `ratatui = 0.30`, `crossterm = 0.29`; use compatible APIs.
- Existing project commands from `AGENTS.md`.

### Acceptance Criteria

- Formatting, type checking, and tests pass.
- No new dependencies, unsafe code, public exports, or persisted TUI state unless explicitly justified.
- Any verification failure is fixed or reported with exact command output.

### Guardrails

- Do not run credentialed/network OAuth or provider smoke tests by default.
- Do not commit, branch, stash, or run destructive commands.
- Do not hide compiler/clippy errors with suppressions.

### Verification

Focused while developing:

```sh
cargo test command_registry_registers_mvp_builtins
cargo test shell_sessions_command_reports_unsupported_or_lists_plain_text
cargo test shell_sessions_command_rejects_extra_arguments
cargo test tui_autocomplete_includes_supported_commands
cargo test session_picker_rows_are_newest_first_and_mark_active
cargo test session_picker_rows_empty_when_no_sessions
cargo test session_picker_open_hides_autocomplete_and_clamps_empty_state
cargo test session_picker_keyboard_navigation_keeps_selection_visible
cargo test session_picker_scroll_clamps_at_bounds
cargo test reset_for_new_session_closes_session_picker
cargo test session_picker_keys_take_priority_over_prompt_and_autocomplete
cargo test session_picker_enter_selects_focused_row_and_empty_enter_noops
cargo test session_picker_escape_closes_without_selection
cargo test session_picker_mouse_wheel_scrolls_list_and_blocks_fallthrough
cargo test session_picker_mouse_wheel_at_bounds_is_bounded
cargo test sessions_command_opens_modal_without_provider_submission
cargo test sessions_command_rejects_while_run_active
cargo test sessions_command_rejects_arguments_without_provider_submission
cargo test selecting_session_switches_current_session_and_resets_display
cargo test selecting_deleted_session_reports_error_and_preserves_active_state
cargo test selecting_active_session_closes_modal_without_mutating_history
cargo test cancelling_session_picker_preserves_active_session
cargo test selected_session_is_used_for_next_provider_run
cargo test sessions_modal_renders_title_help_current_marker_and_selection
cargo test sessions_modal_empty_state_and_small_terminal_do_not_panic
cargo test sessions_modal_does_not_render_secret_payload_fixture_strings
cargo test continue_uses_most_recent_session_by_latest_event_timestamp
```

If any exact new test name is renamed during implementation, update this verification list before handoff and run the final adopted exact test name. Avoid module filters that can silently match zero tests.

Final required checks:

```sh
cargo fmt --check
cargo check
cargo test
```

Optional if time permits and warnings are expected to stay clean:

```sh
cargo clippy -- -D warnings
```

## Risks and Mitigations

- **Risk:** session list order conflicts with `SessionManager::most_recent()`. **Mitigation:** reverse only for UI display; keep manager ordering tests intact.
- **Risk:** switching sessions shows old transcript with new session id. **Mitigation:** reset display state on successful switch unless a real hydration path is implemented and tested.
- **Risk:** modal wheel scrolls underlying panes. **Mitigation:** handle session modal before layout pane dispatch in `handle_mouse_event()`.
- **Risk:** row labels leak prompt/tool secrets. **Mitigation:** labels use only session id/current marker/timestamps, never JSONL payload content.
- **Risk:** `/sessions` registered but unsupported list misses it. **Mitigation:** update `unsupported_slash_command()` and add routing tests.
- **Risk:** switching while provider worker active races stale events. **Mitigation:** reject while `active_run || worker.is_some()` and drain stale events before display reset on successful switch.
- **Risk:** selected row becomes stale because the session file is deleted after modal population. **Mitigation:** revalidate selected id against fresh `SessionManager::list()` or an existence-check helper before `ShellState.current_session` assignment; on stale selection, preserve active session and worker/provider state unchanged and show only a non-secret error/status.

## Out of Scope

- Session create/delete/rename/archive/pin/search/filter/tag/import/export/merge.
- Classic-shell interactive picker.
- Session JSONL schema changes.
- Persisting modal focus, scroll, or TUI display state.
- Showing prompt/assistant/tool previews in rows.
- Changing provider/model/auth/cwd/tool safety behavior during switch.
