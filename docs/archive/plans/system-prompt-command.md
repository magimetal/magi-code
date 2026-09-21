# /system-prompt Command Implementation Plan

## Objective

Implement PRD-0019 by adding a Mission Control TUI-only `/system-prompt` slash command that opens a read-only modal showing the current fully computed provider-facing system prompt in a scrollable panel, without submitting anything to the provider or mutating provider/session/runtime state.

## Source Requirements

- Product scope: `docs/prd/0019-system-prompt-command.md`
- Related prompt template work: `docs/prd/0018-runtime-prompt-template-files.md`, `docs/adr/0013-runtime-markdown-prompt-templates.md`
- TUI architecture: `docs/prd/0004-opt-in-mission-control-tui.md`, `docs/prd/0007-mission-control-tui-slash-command-autocomplete.md`, `docs/prd/0013-slash-command-parity-clean-slate.md`, `docs/adr/0007-opt-in-ratatui-mission-control-tui.md`
- Command registry: `src/commands/mod.rs`
- TUI command handling, hardcoded help, and app state: `src/tui/mod.rs`, `src/tui/input.rs`, `src/tui/keybindings.rs::help_text()`, `src/tui/state.rs`
- TUI rendering/layout: `src/tui/render.rs`, `src/tui/render_header.rs`, `src/tui/layout.rs`
- Prompt assembly/provider path: `src/agent.rs`, `src/agent/prompt.rs`, `src/agent_runner.rs`
- User docs: `README.md`

## Observed Current State

- `CommandRegistry::mvp()` currently registers `/login`, `/logout`, `/new`, `/model`, and `/quit` via `BuiltInCommand::ALL` in `src/commands/mod.rs`.
- TUI autocomplete is derived in `src/tui/mod.rs::tui_autocomplete_candidates()` by filtering built-ins explicitly.
- In-app help text in `src/tui/keybindings.rs::help_text()` hardcodes the supported TUI slash command list and must be updated separately from the command registry/autocomplete.
- TUI submission routing in `MissionControlApp::submit()` handles command strings before provider submission and reports unknown slash commands through `unsupported_slash_command()`.
- Provider requests currently construct `AgentSession` in `src/agent_runner.rs::run_provider_once_streaming()` using `AgentSession::new_with_prompt_dir(Some(&config.paths.prompts), instructions, skills)`.
- The computed system prompt is stored privately in `AgentSession.system_prompt`; no public/read-only accessor is currently visible.
- Existing modal patterns live in `src/tui/render.rs` for model picker, auth picker, logout confirmation, and active login. Help modal scrolling uses `MissionControlState.help_scroll` plus wrapped-line overflow helpers in `src/tui/state.rs`.

## Implementation Decisions for Open Scope Risks

1. **ADR-needed verdict:** no new ADR is needed if implementation exposes the existing prompt assembly result read-only, reuses current command/TUI state patterns, and does not change prompt precedence, persistence, provider request schema, or runtime architecture. Create an ADR only if implementation requires a durable new prompt-inspection architecture, command system redesign, persisted modal state, or prompt assembly order changes.
2. **Computed prompt source:** expose the same assembled string used by provider requests through a small read-only API, preferably by constructing an `AgentSession` with the same `AgentSession::new_with_prompt_dir(...)` inputs used before provider construction and reading its system prompt. Do not create a second prompt builder for display, and do not require an auth/provider object to inspect the prompt.
3. **TUI-only command:** register `/system-prompt` as a command for Mission Control discovery and handling. Do not add classic shell or one-shot output behavior in this PRD.
4. **Read-only modal state:** keep modal content and scroll in `MissionControlState` only. Do not record it in JSONL sessions, provider messages, settings, auth, prompt files, or command history.
5. **Prompt display fidelity:** show the exact assembled prompt text as plain/monospace-like terminal text. Do not add source labels unless already present in the assembled prompt.
6. **Failure handling:** if assembly fails, show a non-secret diagnostic in the modal or status area and return before provider submission. Do not record a provider/tool event.

## Phase List

1. Add `/system-prompt` command metadata, autocomplete discovery, and in-app help discovery.
2. Add read-only computed system prompt access through the existing assembly path.
3. Add TUI modal state and scroll reducers.
4. Route `/system-prompt` invocation before provider submission.
5. Render bounded scrollable modal and wire modal input handling.
6. Update user-facing documentation.
7. Add focused tests and run verification.

## Task 1 — Add Command Registry Metadata

### What

Add `/system-prompt` as a first-class built-in slash command and include it in TUI discovery/autocomplete/help surfaces.

### References

- Modify `src/commands/mod.rs`
- Modify `src/tui/mod.rs::tui_autocomplete_candidates()` if it keeps explicit built-in filtering
- Modify `src/tui/keybindings.rs::help_text()` because it hardcodes the supported TUI slash command list
- Existing tests in `src/commands/mod.rs`
- README command lists later in Task 6

### Acceptance Criteria

- `BuiltInCommand` includes `SystemPrompt` with name `system-prompt` and a concise description such as `show the current computed system prompt`.
- `BuiltInCommand::ALL` includes the new command in deterministic list order.
- `CommandRegistry::mvp().get("/system-prompt")` returns the built-in command.
- TUI autocomplete candidates include `system-prompt` when the prompt starts with `/` or `/system`.
- `src/tui/keybindings.rs::help_text()` lists `/system-prompt` in the supported TUI slash command enumeration and describes it as read-only prompt inspection.
- Existing command ordering tests are updated deterministically.

### Guardrails

- Do not add skill commands back into the registry.
- Do not change classic shell command semantics for `/login`, `/logout`, `/new`, `/model`, or `/quit`.
- Do not treat autocomplete as execution authority; execution must still route through `MissionControlApp::submit()`.

### Verification

- Focused: `cargo test commands::`
- If module filtering is unavailable: `cargo test slash_command_registry_contains_login_logout_model_new_quit`
- Add or update a focused unit/readback test for `src/tui/keybindings.rs::help_text()` asserting it contains `/system-prompt` and read-only prompt inspection wording.
- Manual readback: inspect `help_text()` and confirm the hardcoded TUI slash command line includes `/system-prompt`.
- Final: `cargo test`

## Task 2 — Expose the Current Computed System Prompt Read-Only

### What

Add a minimal read-only way for TUI code to obtain the exact assembled system prompt from the same path provider requests use.

### References

- Modify `src/agent.rs`
- Inspect/use `src/agent_runner.rs::run_provider_once_streaming()` as the source of provider request construction
- Use existing prompt assembly in `src/agent/prompt.rs`
- Runtime config path: `EffectiveConfig.paths.prompts`
- Existing constructor: `AgentSession::new_with_prompt_dir()`

### Acceptance Criteria

- Add a read-only accessor such as `AgentSession::system_prompt(&self) -> &str`, or a crate-private helper that constructs an `AgentSession` and returns the assembled prompt string.
- `/system-prompt` display uses the same `AgentSession::new_with_prompt_dir(...)` construction inputs used in `run_provider_once_streaming()` before provider construction, or a shared helper equivalent to that provider path.
- Prompt content includes bundled/user override fragments, rendered `TOOLS_LIST`, rendered `SKILLS_LIST`, and dynamic `AGENTS.md` instruction content for the current TUI session context.
- Prompt assembly errors propagate as `anyhow::Result` with existing actionable fragment/path diagnostics.
- No provider object is constructed and no auth refresh/credential requirement is introduced just to view the prompt.

### Guardrails

- Do not duplicate `build_system_prompt*` logic outside `src/agent/prompt.rs`.
- Do not make prompt internals public crate API unless external/import evidence requires it; prefer `pub(crate)` if sufficient.
- Do not alter prompt assembly order, template syntax, instruction discovery precedence, skill discovery precedence, tool list semantics, context cache policy, or provider request schema.
- Do not redact or transform the prompt text beyond terminal-safe rendering already used by ratatui; PRD asks for exact prompt text.

### Verification

- Add/adjust unit tests in `src/agent.rs` or `src/agent/prompt.rs` proving the exposed display source matches the `AgentSession` provider-facing `system_prompt` for representative instructions, skills, and prompt override fragments.
- Focused: `cargo test agent::prompt` and/or exact new test name.
- Final: `cargo test`.

## Task 3 — Add TUI System Prompt Modal State and Reducers

### What

Represent the modal as display-only Mission Control state with content, optional diagnostic state, and scroll offset.

### References

- Modify `src/tui/state.rs`
- Existing fields: `show_help`, `help_scroll`, `model_picker`, `login_picker`, `active_login`, `logout_confirmation`
- Existing scroll helpers: `help_scroll_up()`, `help_scroll_down()`, `help_render_scroll()`, `help_scroll_overflow()`
- Existing wrapping tests near help/modal state tests in `src/tui/state.rs`

### Acceptance Criteria

- Add a state type such as `SystemPromptModalState { content: String, scroll: u16 }` or content plus title/diagnostic as needed.
- Add methods to open, close, and query modal visibility.
- Add scroll methods that clamp to wrapped content overflow for a provided viewport height and wrap width.
- Opening the modal hides autocomplete and starts at scroll `0`.
- Closing the modal preserves transcript, prompt editor input/cursor/scroll, activity tree/detail state, selected model/provider, auth readiness, footer cwd/session, and current active run state.
- Modal state remains display-only and is not persisted.

### Guardrails

- Do not overload `show_help`/`help_scroll` with system prompt content; use distinct state so help and prompt modal behavior stay separable.
- Do not reset transcript/activity/prompt state on open/close.
- Do not serialize modal content, focus, or scroll into sessions.

### Verification

- Unit tests in `src/tui/state.rs` for:
  - open stores content and resets scroll;
  - close removes modal only;
  - scroll clamps at top/bottom with wrapped long content;
  - prompt input/cursor/transcript/detail scroll remain unchanged across open/scroll/close.
- Focused: `cargo test tui::state::system_prompt` or exact test names.

## Task 4 — Route `/system-prompt` Invocation Before Provider Submission

### What

Handle `/system-prompt` in Mission Control TUI submission routing so it opens the modal and never reaches provider execution.

### References

- Modify `src/tui/mod.rs::MissionControlApp::submit()`
- Modify `src/tui/mod.rs::unsupported_slash_command()`
- Use `self.config`, `self.state.model`, `self.instructions`, `self.skills`, and `self.config.paths.prompts`
- Existing command branches for `/login`, `/logout`, `/model`, `/new`, `/quit`

### Acceptance Criteria

- `/system-prompt` is recognized before `unsupported_slash_command()` and before normal prompt submission.
- Invocation constructs/reads the current computed prompt and calls the modal open method.
- Invocation clears the submitted `/system-prompt` command text from the prompt editor only through the existing `InputAction::Submit(prompt)` behavior; it does not submit to provider.
- Modal open/scroll/close preserves unrelated pre-existing state, including any transcript, prompt editor state not consumed by the submitted command, activity/detail state, selected model/provider, auth readiness, footer cwd/session, and current active run state.
- No worker thread is started; `self.active_run` and `self.worker` are unchanged.
- No auth refresh, provider selection requiring credentials, provider request, tool runtime, or session event append is performed.
- If prompt assembly fails, the UI shows a non-secret diagnostic and no provider run starts.
- `/quit` behavior remains unchanged.

### Guardrails

- Do not call `run_provider_once_streaming()` for this command.
- Do not write diagnostics to JSONL for successful `/system-prompt`; PRD says no provider/tool/session mutation. For failure, prefer modal/status diagnostic over session append unless existing policy explicitly requires command diagnostics.
- Do not require provider auth readiness to inspect the prompt.
- Do not allow command arguments to change behavior in v1; ignore or reject extra args with a clear status only if existing command style requires it.

### Verification

- Unit tests in `src/tui/mod.rs` around submit routing, using existing test harness patterns, proving:
  - `/system-prompt` opens modal with expected prompt content;
  - no worker starts and no provider events are enqueued;
  - unsupported slash command behavior still reports unknown command;
  - assembly failure surfaces a diagnostic without starting a run.
- Focused: `cargo test tui::system_prompt` or exact test names.

## Task 5 — Render and Control the Scrollable Modal

### What

Draw a bounded modal titled `Current System Prompt` with read-only scrollable content and visible close/scroll guidance; route keys to modal scrolling/closing while modal is active.

### References

- Modify `src/tui/render.rs`
- Modify `src/tui/input.rs`
- Modify `src/tui/keybindings.rs` for modal-specific keybinding/help wording if needed; Task 1 already requires updating `help_text()` for slash-command discovery
- Existing help modal rendering in `src/tui/render_header.rs::draw_help()`
- Existing modal rendering helpers in `src/tui/render.rs`: `overlay_block()`, `render_overlay_fill()`
- Existing layout helper in `src/tui/layout.rs::centered_rect()` if it should be generalized

### Acceptance Criteria

- Modal is centered/bounded and remains usable on small terminals, preserving a visible title and close affordance when dimensions allow.
- Content uses `Paragraph` with `Wrap { trim: false }` and scroll based on modal state.
- Footer or first line documents close and scroll controls, e.g. `Esc/q: close  Up/Down/PgUp/PgDn/Home/End: scroll`.
- While modal is active:
  - `Esc` and `q` close it;
  - `Up`/`Down` scroll by a small row count;
  - `PageUp`/`PageDown` scroll by roughly one viewport;
  - `Home`/`End` jump to top/bottom;
  - handled keys do not move prompt cursor, transcript scroll, activity selection, or submit prompt text.
- Mouse wheel behavior may remain unchanged unless current TUI modal conventions support wheel scrolling; if added, it must affect only the modal when the pointer/wheel is over the modal.
- Drawing order places the system prompt modal above normal panes/autocomplete/help and below transient toast only if consistent with existing overlay conventions.

### Guardrails

- Do not make the modal editable.
- Do not add copy/export/diff/source-label features.
- Do not change global prompt/navigation key semantics when the modal is not active.
- Do not leak control sequences or credential material from unrelated runtime state; render only the assembled prompt or sanitized assembly error.

### Verification

- Unit/input tests in `src/tui/input.rs` for close, scroll, page scroll, home/end, and suppression of prompt/transcript actions while modal is active.
- Render tests in `src/tui/render.rs` using `TestBackend` proving title, prompt content, close guidance, scroll offset behavior, and small-terminal bounds.
- Focused: `cargo test tui::input::system_prompt` and `cargo test tui::render::system_prompt` or exact test names.

## Task 6 — Update User-Facing Documentation

### What

Document `/system-prompt` as a Mission Control read-only inspection command.

### References

- Modify `README.md`
- Reference `docs/prd/0019-system-prompt-command.md` in implementation notes only if the README convention warrants it
- Do not modify PRD status in this implementation plan; PRD-0019 is Draft until implementation begins/completes under governance workflow

### Acceptance Criteria

- Feature/command list mentions `/system-prompt` accurately without claiming classic shell parity.
- In-app help from `src/tui/keybindings.rs::help_text()` has already been updated in Task 1; README wording must remain consistent with that read-only TUI-only description.
- Mission Control controls section describes `/system-prompt`, the modal purpose, scroll keys, and close keys.
- Docs state it does not edit, reload, save, export, or mutate prompt templates/provider/session/auth state.
- Existing statement that slash commands are a parity set is revised carefully because `/system-prompt` is TUI-only in PRD-0019.

### Guardrails

- Do not document an `mc` binary target.
- Do not claim `/system-prompt` works in `--print`, one-shot, or classic shell unless separately implemented.
- Do not expose real prompt examples containing local secrets or credentials.

### Verification

- Manual readback of changed README sections.
- Manual readback of `src/tui/keybindings.rs::help_text()` confirming `/system-prompt` is present where supported TUI slash commands are enumerated and described as read-only prompt inspection.
- Optional focused text search: `rg "system-prompt|Parity slash|Mission Control" README.md src/tui/keybindings.rs`.
- Final doc-inclusive checks are covered by `cargo test` only where docs are tested; otherwise manual review is sufficient.

## Task 7 — Final Verification and Cleanup

### What

Run the smallest relevant checks during implementation, then the full repository checks expected for a user-visible TUI command change.

### References

- `src/commands/mod.rs` tests
- `src/agent.rs` / `src/agent/prompt.rs` tests
- `src/tui/state.rs`, `src/tui/input.rs`, `src/tui/render.rs`, `src/tui/mod.rs` tests
- `README.md`

### Acceptance Criteria

- Focused tests pass for command registration/autocomplete, prompt source, TUI routing, modal state, input scrolling/closing, rendering, and non-mutation guarantees.
- Full formatting/check/test commands pass before final implementation handoff.
- Any unused exports introduced for prompt inspection are either used by TUI/tests or removed.

### Guardrails

- Do not hide type errors with `as any`, `@ts-ignore`, or Rust equivalents like broad unchecked transmute patterns. Use typed Rust APIs.
- Do not run credentialed/network smoke tests by default.
- Do not run destructive commands, alter sessions/auth/settings, or commit changes as part of verification.

### Verification

Smallest relevant subset while developing:

```sh
cargo test commands::
cargo test agent::prompt
cargo test tui::state
cargo test tui::input
cargo test tui::render
```

If exact module filters do not match private module paths, run exact new test names or fall back to:

```sh
cargo test system_prompt
```

Final required checks:

```sh
cargo fmt --check
cargo check
cargo test
```

## Non-Mutation Test Strategy

Add tests that capture representative pre-state, invoke/open/scroll/close `/system-prompt`, and assert unchanged values for:

- `MissionControlState.input`, `prompt_cursor`, `prompt_scroll`, `transcript`, `transcript_scroll`, `activity_scroll`, `detail_scroll`, `provider`, `model`, `provider_ready`, `footer_session`, and `footer_cwd`.
- `MissionControlApp.active_run` and `worker` after command handling.
- Absence of `OutputEvent::UserPrompt`, provider-run start status, and tool/activity events for the command path.
- No call to `record_session_event()` on successful open. If this is hard to assert directly, structure command handling so success path does not receive a session handle or event recorder.

## Risks and Mitigations

- **Risk:** adding a prompt accessor widens API surface. **Mitigation:** keep it `pub(crate)` unless integration tests or external callers require public visibility.
- **Risk:** display prompt diverges from provider prompt. **Mitigation:** construct `AgentSession` through the same `new_with_prompt_dir()` path used by `run_provider_once_streaming()` and add equality tests.
- **Risk:** command is registered but still treated as unsupported in TUI routing. **Mitigation:** update both `unsupported_slash_command()` and `MissionControlApp::submit()` tests.
- **Risk:** modal key handling steals normal keys after close. **Mitigation:** put modal handling in the top-priority branch only while modal state is `Some`, with tests for post-close prompt editing.
- **Risk:** long prompts produce unusable UI on small terminals. **Mitigation:** bound modal dimensions, reserve title/footer rows, clamp scroll against wrapped overflow, and add small `TestBackend` render coverage.
- **Risk:** prompt assembly failures accidentally start provider flow. **Mitigation:** compute prompt before submit decision starts workers/auth refresh/provider construction and return immediately on error.

## Out of Scope for This Implementation

- Classic shell paged output for `/system-prompt`.
- Prompt editing, saving, reloading, reset, validation, copy/export, diffing, or source-label inspection.
- Prompt assembly order/template semantics changes.
- Provider/session schema changes.
- Persisting modal state or scroll offsets.
- New ADR unless the implementation crosses the architecture boundaries listed above.
