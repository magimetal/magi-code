# Plan: `/subagents` TUI Profile Toggle Modal

## Objective
Add `/subagents` slash command in Mission Control TUI. Command opens modal listing discovered subagent profiles and lets user enable/disable profiles for current session.

## Observed Inputs
- Command registry lives in `src/commands/mod.rs:5-44`; `BuiltInCommand::ALL` count must change from 13 to 14.
- TUI command mapping lives in `src/tui/input/submit_command.rs:10-89`.
- TUI command dispatch opens modals in `src/tui/controller/app/submit.rs:32-195`.
- Shell-only fallback for TUI commands lives in `src/shell/mod.rs:287-379`.
- Toggle modal pattern exists in `src/tui/state/modal.rs:199-250`, `568-734`; input in `src/tui/input/modal.rs:190-275`; rendering in `src/tui/render/mod.rs:488-660`.
- Subagent profiles are discovered in `src/agent/runner.rs:439-449`, passed into `SubagentRunConfig` at `src/agent/runner.rs:562-583`, and resolved by identity in `src/subagents/worker.rs:253-274`.
- Prompt list rendering lives in `src/subagents/profiles.rs:194-240`.

## Design Decisions

### State model
Use session-level disabled set keyed by profile id, stored as `Arc<Mutex<HashSet<String>>>` to match existing `disabled_tools` runtime state.

Where:
- Add `disabled_subagent_profiles: Arc<Mutex<HashSet<String>>>` to `MissionControlApp` at `src/tui/controller/app/mod.rs:24-40`; initialize beside `disabled_tools` at `src/tui/controller/app/mod.rs:80-96`.
- Add `disabled_subagent_profiles: Option<Arc<Mutex<HashSet<String>>>>` to `ProviderRunOptions` at `src/agent/runner.rs:24-35`.
- Pass `Some(Arc::clone(&disabled_subagent_profiles))` from both TUI `ProviderRunOptions` callsites in `src/tui/controller/app/submit.rs:347-382`.
- Pass `None` at non-TUI callsites in `src/cli/print.rs:36-48`, `src/cli/interactive.rs:93-136`, and `src/agent/tests/session_replay.rs:1212,1277,1336`.
- Filter the profile map before assigning `SubagentRunConfig.profiles` at `src/agent/runner.rs:562-583`.

Why:
- Profiles are discovered fresh from `$MC_HOME/subagents` per run outside TUI; TUI will cache one session discovery snapshot. Persisting disabled ids in settings would leave stale ids after file removal/rename.
- Existing tool toggles already use session-level `HashSet` behind `Arc<Mutex<_>>`; subagent profile availability is runtime execution policy, not durable config.

Acceptance:
- Disabling profile affects next parent run in same TUI session.
- Restarting Mission Control re-enables all discovered profiles.
- No writes to settings or other durable files.

### Profile list source
Use TUI session-cached discovery and pass same snapshot into agent runs; non-TUI modes continue current per-run discovery.

Where:
- Add `subagent_profile_discovery: SubagentProfileDiscovery` field to `MissionControlApp` near `discovered_skills` at `src/tui/controller/app/mod.rs:24-40`.
- Populate it in `MissionControlApp::new()` at `src/tui/controller/app/mod.rs:80-96` from `discover_subagent_profiles(&config.config.paths.subagents)`.
- Add `subagent_profile_discovery: Option<SubagentProfileDiscovery>` to `ProviderRunOptions` at `src/agent/runner.rs:24-35`.
- TUI passes `Some(self.subagent_profile_discovery.clone())` to both worker callsites at `src/tui/controller/app/submit.rs:347-382`.
- CLI/shell callsites pass `None`; runner rediscovers only when option is absent.
- `/system-prompt` uses `self.subagent_profile_discovery.clone()` instead of rediscovering at `src/tui/controller/app/submit.rs:103-108`.
- `open_subagents_modal()` builds rows from `self.subagent_profile_discovery.profiles.values()` and `disabled_subagent_profiles`.

Why:
- Modal, `/system-prompt`, and next TUI run should agree on exact discovered profile set.
- Avoid disk reads during every draw; follow skills modal pattern where app owns discovered set and modal owns display rows.

Acceptance:
- Modal opens with one row per session-discovered profile, sorted by profile id via `BTreeMap` iteration.
- Empty discovery displays `No subagent profiles discovered`.
- TUI `/system-prompt` and actual run use same discovery snapshot.

### Filtering
Filter disabled profiles at both prompt render and dispatch identity resolution.

Where:
1. `src/agent/runner.rs:439-449`: read disabled profile set from TUI/runtime option, create `enabled_subagent_profile_discovery` before `render_subagent_profiles_prompt()`.
2. `src/agent/runner.rs:562-583`: pass only enabled profiles into `SubagentRunConfig.profiles`.
3. `src/subagents/profiles.rs:194-240`: no global disabled state; keep renderer pure by giving it already-filtered discovery, or add explicit `disabled: &BTreeSet<String>` parameter if less invasive.
4. `src/subagents/worker.rs:253-274`: unchanged behavior becomes disabled-safe because `config.profiles` excludes disabled ids; error says unavailable.

Why:
- Prompt must not advertise disabled identities.
- Worker must reject stale/manually provided disabled identities even if model saw old context or user steered tool args.
- Single source of execution truth is `SubagentRunConfig.profiles`.

Acceptance:
- Disabled profile absent from `/system-prompt` subagent list.
- `parallel_subagents` call with disabled `identity` fails with unavailable-profile error.

## Phased Implementation

### Phase 1 — Command plumbing
What:
- Add `Subagents` variant to `BuiltInCommand` in `src/commands/mod.rs:5-18`.
- Update `BuiltInCommand::ALL` count and entries in `src/commands/mod.rs:20-36`.
- Add name `"subagents"` and description `"manage subagent profile availability"` in `src/commands/mod.rs:38-69`.
- Add `TuiSubmitCommand::Subagents` in `src/tui/input/submit_command.rs:10-29`.
- Mark it idle-only in `requires_idle()` and add `"cannot manage subagents while a prompt is running"` in `active_run_error()`.
- Map `BuiltInCommand::Subagents` in `tui_submit_command()` and test helper `slash_command_token()`.
- Add shell bail in `src/shell/mod.rs:287-379`: `"/subagents is only available in Mission Control TUI"`.

Where:
- `src/commands/mod.rs`
- `src/tui/input/submit_command.rs`
- `src/tui/controller/app/submit.rs`
- `src/shell/mod.rs`

Why:
- Makes `/subagents` parse/autocomplete consistently across shell and TUI while keeping behavior TUI-only.

Acceptance criteria:
- `CommandRegistry::mvp().get("/subagents")` returns command.
- Shell `/subagents` returns TUI-only error.
- TUI active-run guard blocks command with subagent-specific status/error.

Guardrails:
- Do not rename existing slash commands.
- Do not add shell management behavior.

Verification:
- Update registry tests in `src/commands/mod.rs:222-284`.
- Add/adjust submit command tests under `src/tui/input/tests.rs`.
- Add shell test near existing TUI-only command cases in `src/shell/mod.rs` tests.

### Phase 2 — Runtime disabled-profile state
What:
- Add shared disabled profile set to runtime option path so TUI can mutate it and agent runs can read it.
- Match existing runtime set pattern used by `disabled_tools`: `Arc<Mutex<HashSet<String>>>` on `MissionControlApp` and `ProviderRunOptions`.
- Add helper methods:
  - `MissionControlApp::set_subagent_profile_enabled(&mut self, id: &str, enabled: bool, ui_state: &mut MissionControlState)`.
  - On enable: remove id from set. On disable: insert id.
  - Update visible modal row back if lock poisoned or profile missing.
- Wire exact callsites:
  - `src/agent/runner.rs:24-35`: add `disabled_subagent_profiles` and `subagent_profile_discovery` options.
  - `src/tui/controller/app/mod.rs:24-40`, `:80-96`: app fields/init for `disabled_subagent_profiles` and `subagent_profile_discovery`.
  - `src/tui/controller/app/submit.rs:347-382`: pass both into worker options.
  - `src/cli/print.rs:36-48`, `src/cli/interactive.rs:93-136`, `src/agent/tests/session_replay.rs:1212,1277,1336`: pass `None` for both.
  - `src/agent/runner.rs:439-449`: use provided discovery if present; otherwise rediscover.

Where:
- `src/tui/controller/app/mod.rs`
- `src/tui/controller/app/modals.rs`
- `src/tui/controller/app/submit.rs`
- `src/agent/runner.rs`
- `src/cli/print.rs`
- `src/cli/interactive.rs`

Why:
- Keeps profile toggles session-scoped and available to next agent run without durable writes.
- Prevents modal/run prompt drift by feeding same discovery snapshot and disabled set into the runner.

Acceptance criteria:
- Toggling row updates shared disabled set.
- Subsequent run uses updated disabled set.
- Lock poison produces status and reverts row, matching tools modal error style.

Guardrails:
- No settings schema change.
- No persistence writes.
- No global static mutable state.
- No new dependencies, no async runtime, keep blocking/threaded runtime.

Verification:
- Unit test app method by toggling profile id and reopening modal.

### Phase 3 — Modal state, input, viewport, mouse blocking
What:
- Add `SubagentProfileToggleRow { id, name, description, enabled }` or minimal `{ id, description, enabled }` to `src/tui/state/modal.rs` near existing `SkillToggleRow`.
- Add `SubagentsModalState` and `Option<SubagentsModalState>` to `ModalState`.
- Add state methods mirroring skills/tools:
  - `open_subagents_modal(rows, visible_rows)`
  - `close_subagents_modal()`
  - `subagents_modal_visible()`
  - `subagents_modal_up/down()`
  - `toggle_selected_subagent_profile() -> Option<(String, bool)>`
  - `set_subagent_profile_row_enabled(id, enabled)`
- Add viewport helpers:
  - `src/tui/render/mod.rs`: `subagents_modal_list_area()` using `picker_modal_list_area(area, "Subagents", 1)`.
  - `src/tui/controller/app_support.rs`: `subagents_modal_visible_rows()`.
  - `src/tui/viewports.rs`: add `subagents_modal` picker viewport.
  - `src/tui/input/modal.rs`: add `subagents_modal` to `ModalKeyViewports` and dispatch before global keys.
- Add mouse fallthrough block in `src/tui/input/mouse.rs` matching skills modal block at `:196-198`.
- Add paste guard in `src/tui/input/mod.rs:305-311`.

Where:
- `src/tui/state/modal.rs`
- `src/tui/input/modal.rs`
- `src/tui/input/mod.rs`
- `src/tui/input/mouse.rs`
- `src/tui/render/mod.rs`
- `src/tui/controller/app_support.rs`
- `src/tui/viewports.rs`

Why:
- Keeps modal behavior identical to skills/MCP/tools: keyboard-first picker, Enter toggles, Esc closes, modal blocks underlying input.

Acceptance criteria:
- `/subagents` opens modal.
- Up/Down changes selection with scroll clamp.
- Enter toggles enabled marker and returns `InputAction::SetSubagentProfileEnabled { id, enabled }`.
- Esc closes modal.
- Mouse/paste does not fall through while modal visible.

Guardrails:
- Do not add search/filter UI.
- Do not add mouse toggle unless already supported by adjacent modals.

Verification:
- Add input tests mirroring skills modal tests around `src/tui/input/tests.rs:2991-3007`.
- Add state clamp/toggle tests if existing modal state tests exist; otherwise cover through input tests.

### Phase 4 — Modal rendering
What:
- Add `draw_subagents_modal()` in `src/tui/render/mod.rs` next to `draw_skills_modal()`.
- Call it from `draw_ui()` after `draw_skills_modal()` or near other toggle modals at `src/tui/render/mod.rs:45-49`.
- Render header: `[Up]/[Down] move • [Enter] toggle • [Esc] close`.
- Render rows as `[x] id — description` or `[x] id` if width is tight. Keep no wrapping in first pass, matching adjacent list modals.
- Empty text: `No subagent profiles discovered`.

Where:
- `src/tui/render/mod.rs:45-56`, `:323-333`, `:488-660`.

Why:
- Users need visible enabled/disabled status and profile descriptions.

Acceptance criteria:
- TestBackend render test shows modal title `Subagents`, hotkeys, rows, and enabled marker.
- Existing modal draw order remains stable.

Guardrails:
- Do not display full prompt body; descriptions only.
- Sanitize/avoid control characters if row description can come from file content; use existing text sanitization if available, otherwise display raw only if existing profile descriptions already trusted elsewhere.

Verification:
- Add render snapshot/assertion test under `src/tui/tests.rs` or existing render tests.

### Phase 5 — Command dispatch and app integration
What:
- Add `MissionControlApp::open_subagents_modal()` in `src/tui/controller/app/modals.rs`.
- Build rows from discovered profiles and disabled set.
- Add `TuiSubmitCommand::Subagents` arm in `src/tui/controller/app/submit.rs`:
  - With arg: status `usage: /subagents` if command permits arg shape, or map command as no-arg like skills and ignore arg by parser shape decision.
  - No arg: `self.open_subagents_modal(ui_state, terminal_area)`.
- Add `InputAction::SetSubagentProfileEnabled { id, enabled }` in `src/tui/input/mod.rs` and handle it in `src/tui/controller/app/mod.rs:315-352`.

Where:
- `src/tui/controller/app/modals.rs`
- `src/tui/controller/app/submit.rs`
- `src/tui/controller/app/mod.rs`
- `src/tui/input/mod.rs`

Why:
- Completes user-visible command path and connects modal toggle to runtime state.

Acceptance criteria:
- Typing `/subagents` clears/keeps prompt consistent with other modal commands and opens modal.
- Status becomes `showing subagents`.
- Toggling status becomes `subagent enabled: <id>` / `subagent disabled: <id>`.

Guardrails:
- Keep command idle-only. Do not mutate active run mid-flight.
- Do not rediscover profiles on every toggle.

Verification:
- TUI app test like existing skills test at `src/tui/tests.rs:3495-3511`.

### Phase 6 — Prompt and worker filtering
What:
- Add helper in `src/subagents/profiles.rs`:
  - `filter_enabled_profiles(discovery: &SubagentProfileDiscovery, disabled: &HashSet<String>) -> SubagentProfileDiscovery`, cloning diagnostics and only enabled `profiles`.
- In `src/agent/runner.rs:439-449`, choose discovery source:
  - `options.subagent_profile_discovery.clone().unwrap_or_else(|| discover_subagent_profiles(&config.paths.subagents))`.
  - Read `options.disabled_subagent_profiles` lock; on poison, fail closed by treating all profiles disabled or return explicit error consistent with tool lock handling.
  - Apply helper before `render_subagent_profiles_prompt()`.
- In `src/agent/runner.rs:562-583`, pass enabled profiles map into `SubagentRunConfig`.
- In `/system-prompt` handling at `src/tui/controller/app/submit.rs:103-146`, use same cached discovery and disabled set before `render_subagent_profiles_prompt()`.
- In `src/subagents/worker.rs:253-274`, keep identity lookup unchanged; disabled identities are absent from `config.profiles`, so worker rejects them as unavailable.

Where:
- `src/subagents/profiles.rs`
- `src/agent/runner.rs`
- `src/tui/controller/app/submit.rs`
- `src/subagents/config.rs` only if adding `disabled_profiles` field instead of pre-filtering.

Why:
- Prompt and execution must agree. Disabled profile should not be advertised and should not be invokable.

Acceptance criteria:
- Rendered subagent prompt omits disabled id.
- `SubagentRunConfig.profiles` omits disabled id.
- Diagnostics remain visible because they are not selectable profiles.
- Test proves cached discovery/run coherence: disable profile shown in `/subagents`, compute `/system-prompt`, start next TUI run path, and assert same id is omitted from prompt and `SubagentRunConfig.profiles`.

Guardrails:
- Do not filter diagnostics unless diagnostic id matches disabled profile and current behavior demands it; diagnostics explain broken files and are not selectable.
- Do not disable whole `parallel_subagents` tool unless all profiles disabled; no-identity subagents still use parent agent and remain valid.

Verification:
- Add focused unit test in `src/subagents/profiles.rs`: disabled id excluded from rendered list; diagnostics preserved.
- Add worker/unit test if existing child-agent tests can assert disabled identity returns unavailable.

### Phase 7 — User docs and autocomplete
What:
- Autocomplete should work automatically via `CommandRegistry::list()` in `src/tui/input/autocomplete_sources.rs`; verify no hard-coded command count elsewhere.
- Update README or focused feature doc where slash commands are listed.

Where:
- `README.md` or existing feature doc listing slash commands.
- Tests around command registry/autocomplete if command list is asserted.

Why:
- User-visible slash command must be discoverable outside implementation.

Acceptance criteria:
- `/subagents` appears in slash autocomplete with description.
- Docs mention TUI-only behavior and session-level scope.

Guardrails:
- Do not document persistence; toggles reset on restart.

Verification:
- Existing autocomplete tests should pass after registry update.

## Test Strategy

Focused tests to add/update:
1. `src/commands/mod.rs`
   - Registry includes `/subagents`; `BuiltInCommand::ALL` test expected count updated.
2. `src/tui/input/submit_command.rs` / `src/tui/input/tests.rs`
   - `/subagents` maps to `TuiSubmitCommand::Subagents`.
   - Active run error is subagent-specific.
3. `src/shell/mod.rs`
   - `/subagents` bails with TUI-only message.
4. `src/tui/state/modal.rs` or input tests
   - Open/toggle/clamp/close subagents modal.
5. `src/tui/tests.rs`
   - Subagents modal opens from command.
   - Toggle disables row, reopening preserves disabled state in same app session.
6. `src/subagents/profiles.rs`
   - Disabled profile omitted from prompt list; enabled profile remains; diagnostics preserved.
7. `src/subagents/worker.rs` if practical
   - Disabled identity unavailable because filtered `config.profiles` lacks id.

Required final verification:
```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```
Note: repo guidance says `cargo test --quiet` avoids broken pipe from large plain `cargo test` output; user requested `cargo test`, so full verification can run `cargo test --quiet` and state reason.

## Risk Assessment

### Risk: TUI state and agent-run state drift
Impact: modal says disabled but prompt still advertises profile.
Mitigation: use one shared disabled set read during runner construction and `/system-prompt` construction; test both modal state and prompt render.

### Risk: Model invokes disabled identity from old prompt/context
Impact: disabled profile still runs.
Mitigation: pass filtered profiles into `SubagentRunConfig`; worker lookup rejects missing id.

### Risk: Profile rediscovery surprises user
Impact: files added after app start do not appear until restart if app caches discovery.
Mitigation: acceptable for session-level design; status/docs can say profiles discovered at session start. If app already rediscover skills on startup only, follow same convention.

### Risk: Command accepts arguments inconsistently
Impact: `/subagents foo` may open modal or emit unclear usage.
Mitigation: follow `/tools`, `/mcp`, `/sessions` pattern: if mapped with `Option<&str>`, show `usage: /subagents` when arg exists.

### Risk: Rendering long descriptions overflows visually
Impact: modal row truncation is terminal-renderer dependent.
Mitigation: use existing `ListItem` behavior; no wrapping. Future polish can truncate, not needed for correctness.

## Implementation Ready Checklist
- [ ] Command enum/registry updated.
- [ ] TUI submit mapping and idle guard updated.
- [ ] Shell TUI-only bail added.
- [ ] Disabled profile set wired into app and runner.
- [ ] Modal state/input/render/viewports/mouse/paste paths added.
- [ ] Prompt and `SubagentRunConfig.profiles` filter disabled ids.
- [ ] `/system-prompt` uses same filter.
- [ ] Tests and docs updated.
- [ ] Final verification commands pass.
