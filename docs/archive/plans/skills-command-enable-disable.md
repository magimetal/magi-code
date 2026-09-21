# Implementation Plan: `/skills` Command Enable/Disable

## Objective

Implement PRD-0024: add a Mission Control TUI `/skills` modal for enabling/disabling discovered assistant skills, persist disabled skill names in config-root `settings.json`, and ensure disabled skills are excluded from assistant-visible prompt context, built-in `skill` tool availability, and subagent inherited skill availability.

## Context and Evidence

- PRD: `docs/prd/0024-skills-command-enable-disable.md`
- Source guidance: `src/AGENTS.md`, `src/tui/AGENTS.md`
- Runtime constraints observed:
  - Rust 2021 crate, blocking/synchronous runtime.
  - Ratatui `0.30`, Crossterm `0.29` in `Cargo.toml`.
  - Skill discovery is deterministic in `src/skills/mod.rs::discover_skills` with precedence already applied before consumers receive `SkillDiscovery`.
  - Startup currently discovers skills in `src/cli/mod.rs::run` and passes `SkillDiscovery` into print mode and TUI.
  - Prompt visibility is derived from `SkillDiscovery` in `src/agent/prompt.rs::render_skills_list`.
  - Tool availability is copied from `SkillDiscovery` in `src/tools/mod.rs::ToolRuntime::with_skills`; `src/tools/skill.rs` rejects absent skill names.
  - Subagents inherit `AgentSession` plus cloned `ToolRuntime` via `src/agent_runner.rs` and `src/subagents/mod.rs`, so filtering before those handoffs should cover child agents.
  - Existing TUI command dispatch is in `src/tui/mod.rs::MissionControlApp::submit`; modal state/key handling/rendering patterns exist in `src/tui/state.rs`, `src/tui/input.rs`, and `src/tui/render.rs`.

## Product Decisions Resolved for V1

1. **Classic shell behavior:** `/skills` is TUI-only. In classic shell, return a clear unsupported diagnostic, matching `/system-prompt` behavior.
2. **Unknown disabled skill names:** preserve unknown names in `settings.json`; ignore them during filtering and modal row construction. This supports future rediscovery and avoids surprising preference loss.
3. **Persistence timing:** persist immediately on every `Enter` toggle. This makes each visible toggle durable without relying on modal close, and toggles are non-secret, reversible preferences.
4. **Persistence schema:** add top-level `disabled_skills: ["skill-name"]` to `settings.json`. Store disabled names only, sorted/deduplicated, with no paths, bodies, auth, account IDs, or file contents.
5. **Filtering point:** apply filtering immediately after discovery and settings load in `src/cli/mod.rs::run`, before print/TUI/agent/tool/subagent wiring. Keep the unfiltered discovered list available to TUI for `/skills` rows.

## Phase 1 — Settings Schema and Skill Filtering

### Task 1.1 — Add disabled-skill settings primitives

**What**
- Extend `src/config/mod.rs::Settings` with `disabled_skills: Vec<String>` using `#[serde(default, skip_serializing_if = "Vec::is_empty")]`.
- Add focused helpers:
  - `pub fn disabled_skill_names(paths: &McPaths) -> anyhow::Result<BTreeSet<String>>`
  - `pub fn set_skill_disabled(paths: &McPaths, skill_name: &str, disabled: bool) -> anyhow::Result<BTreeSet<String>>`
  - optional internal validator/normalizer that trims and rejects empty names for write operations.
- Update `update_settings_preserving_unknown_top_level_fields` so it can also preserve unknown fields while updating `disabled_skills`; either generalize it or add a sibling helper that mutates `disabled_skills` and `custom_providers` safely.

**References**
- `src/config/mod.rs::Settings`
- `src/config/mod.rs::read_settings`
- `src/config/mod.rs::write_settings`
- `src/config/mod.rs::update_settings_preserving_unknown_top_level_fields`
- `src/persistence.rs::atomic_write`

**Acceptance criteria**
- Missing `disabled_skills` deserializes to an empty list.
- Empty list is omitted when serializing settings.
- Toggle writes create the config root selected by `McPaths`/`MC_HOME` path resolution.
- Toggle writes preserve unrelated settings and unknown top-level fields.
- Writes never touch `auth.json` and never include skill bodies, paths, credentials, OAuth tokens, or account IDs.
- Unknown persisted disabled skill names remain in settings unless explicitly toggled by exact name.

**Guardrails**
- Must not store enabled skills.
- Must not prune unknown names during ordinary saves.
- Must not change provider/model/auth/settings precedence.
- Must not use `atomic_write_with_permissions` for non-secret settings unless existing settings writes are changed consistently.

**Verification**
- Add unit tests in `src/config/mod.rs` for default parse, round-trip sorting/deduplication, preserving unknown fields, MC_HOME/custom root path behavior via `McPaths::from_root`, and no credential-like fields written.
- Suggested command after implementation: `cargo test config::tests::disabled_skill` (adjust exact filter to implemented test names).

### Task 1.2 — Add an enabled-skill filter while preserving discovery contracts

**What**
- Add a pure filter in `src/skills/mod.rs`, for example:
  - `pub fn filter_enabled_skills(discovery: &SkillDiscovery, disabled: &BTreeSet<String>) -> SkillDiscovery`
- Return a new `SkillDiscovery` whose `skills` map excludes disabled names and whose `diagnostics` are preserved unchanged.
- Keep discovery precedence/collision behavior untouched.

**References**
- `src/skills/mod.rs::SkillDiscovery`
- `src/skills/mod.rs::discover_skills`
- `src/skills/mod.rs` tests

**Acceptance criteria**
- Disabled names matching discovered skill keys are omitted.
- Unknown disabled names are ignored by filtering and do not create diagnostics.
- Diagnostics from discovery remain available.
- The original unfiltered discovery value can still be used by the TUI modal.

**Guardrails**
- Must not mutate `SkillDiscovery` in place where callers still need all discovered skills.
- Must not alter skill root precedence, naming rules, or collision handling.

**Verification**
- Add unit tests in `src/skills/mod.rs` covering default-enabled behavior, filtering one discovered skill, unknown disabled names, and diagnostic preservation.
- Suggested command: `cargo test skills::tests::filter_enabled`.

## Phase 2 — Runtime Wiring for Assistant Visibility and Availability

### Task 2.1 — Load disabled settings and pass both discovered and enabled skill sets

**What**
- In `src/cli/mod.rs::run`, after `discover_skills`, read disabled skill names from `config.paths.settings_file`/`paths.settings_file` and compute:
  - `discovered_skills`: unfiltered, used for `/skills` modal rows.
  - `enabled_skills`: filtered, used for print mode, normal TUI provider runs, `/system-prompt`, tool runtime, and subagents.
- Update `src/tui/mod.rs::TuiSessionConfig` to carry both sets, e.g. `discovered_skills` and `enabled_skills`, or `skills_all` and `skills_enabled`.
- Keep `print::run_print_mode` receiving only enabled skills.

**References**
- `src/cli/mod.rs::run`
- `src/tui/mod.rs::TuiSessionConfig`
- `src/tui/mod.rs::MissionControlApp`
- `src/agent_runner.rs::run_provider_once_streaming`

**Acceptance criteria**
- With no setting, all discovered skills remain visible/available exactly as before.
- With `disabled_skills`, disabled names are omitted from computed system prompts and `ToolRuntime`.
- `/skills` modal can still list all discovered skills and show disabled state.
- Startup does not fail if `disabled_skills` contains unknown names.

**Guardrails**
- Must not filter by modifying files in skill roots.
- Must not pass unfiltered skills to `run_provider_once_streaming` or `AgentSession::new_with_prompt_dir` for provider-facing runs.
- Must not leak disabled skill names into assistant-visible prompt text except if the user explicitly types them.

**Verification**
- Add/adjust tests around `src/agent/prompt.rs` or `src/agent.rs` proving disabled skills are absent from rendered `{{SKILLS_LIST}}` when the filtered set is used.
- Add a `src/tools/skill.rs` or `src/tools/mod.rs` test proving a disabled/filtered skill cannot be loaded by name.
- Add a subagent-focused regression in `src/subagents/mod.rs` or `src/agent_runner.rs` proving inherited agent prompt/tool runtime sees only enabled skills.
- Suggested commands: targeted `cargo test` filters for added prompt/tool/subagent tests.

## Phase 3 — Slash Command Registration and Shell/TUI Dispatch

### Task 3.1 — Register `/skills`

**What**
- Add `Skills` to `src/commands/mod.rs::BuiltInCommand`.
- Update `BuiltInCommand::ALL`, `name`, and `description`.
- Ensure `CommandRegistry::mvp().list()` remains deterministic alphabetical by `BTreeMap` key.
- Update command registry tests to expect `skills`.

**References**
- `src/commands/mod.rs::BuiltInCommand`
- `src/commands/mod.rs::CommandRegistry::mvp`
- `src/tui/mod.rs::tui_autocomplete_candidates`

**Acceptance criteria**
- `/skills` is in command registry and TUI autocomplete candidates.
- Removed commands such as `/skill:review` remain absent.

**Guardrails**
- Must not add dynamic `/skill:<name>` commands.
- Must not make autocomplete the execution authority; dispatch still belongs in shell/TUI command handling.

**Verification**
- Update `slash_command_registry_contains_login_logout_model_new_system_prompt_and_quit` to include `skills` or rename the test.
- Add/adjust TUI autocomplete test if present in `src/tui/mod.rs`.
- Suggested command: `cargo test commands::tests::slash_command_registry`.

### Task 3.2 — Add classic shell diagnostic

**What**
- In `src/shell.rs::handle_builtin`, add `BuiltInCommand::Skills` returning `/skills is only available in Mission Control TUI`.

**References**
- `src/shell.rs::handle_builtin`
- Existing `/system-prompt` unsupported behavior in `src/shell.rs`

**Acceptance criteria**
- Classic shell does not attempt a text toggle flow.
- Diagnostic is clear and non-secret.

**Guardrails**
- Must not start provider runs for `/skills` in shell or TUI.
- Must not write settings from classic shell in V1.

**Verification**
- Add shell unit test near existing built-in command tests.
- Suggested command: `cargo test shell::tests::skills`.

## Phase 4 — TUI State, Input, Persistence Actions, and Rendering

### Task 4.1 — Add skills modal state and reducer methods

**What**
- Add state types in `src/tui/state.rs`, for example:
  - `SkillToggleRow { name: String, enabled: bool }`
  - `SkillsModalState { rows: Vec<SkillToggleRow>, selected: usize, scroll: usize }`
- Add methods:
  - `open_skills_modal(rows, visible_rows)`
  - `close_skills_modal()`
  - `skills_modal_visible()`
  - `move_skills_selection_up/down(visible_rows)`
  - `toggle_selected_skill() -> Option<(String, bool)>` where bool is new enabled state
  - clamping/scroll helper mirroring `ModelPickerState::clamp`/`LoginPickerState::clamp`.

**References**
- `src/tui/state.rs::MissionControlState`
- `src/tui/state.rs::ModelPickerState`
- `src/tui/state.rs::LoginPickerState`

**Acceptance criteria**
- Empty rows render/select safely with selected index `0` and no panic.
- Up/Down are bounded or consistently follow existing picker behavior; use bounded movement to match current model/login picker style unless existing tests reveal wrap semantics.
- Enter toggles only the focused row and keeps modal open.
- Opening the modal hides autocomplete and does not mutate prompt text or transcript scroll state.

**Guardrails**
- Must not serialize TUI state into sessions/provider messages.
- Must not store scroll/focus/modal display state in settings.

**Verification**
- Add unit tests in `src/tui/state.rs` for open/close, empty state, movement clamping, scroll maintenance, and toggle return value.
- Suggested command: `cargo test tui::state::tests::skills_modal`.

### Task 4.2 — Add input actions for skills modal

**What**
- Extend `src/tui/input.rs::InputAction` with `ToggleSkill { name: String, enabled: bool }` or `SetSkillEnabled(String, bool)`.
- In `handle_key_inner`, handle the skills modal before prompt/autocomplete handling:
  - `Esc` closes modal and returns focus to prompt.
  - `Up`/`Down` move selection and do not edit prompt or transcript scroll.
  - `Enter` toggles focused skill and returns the persistence action.
- Add a `SkillsModalViewport` if needed, or reuse a fixed visible row count from render helper. Keep API consistent with other picker viewports.

**References**
- `src/tui/input.rs::InputAction`
- `src/tui/input.rs::handle_key_inner`
- Existing system prompt/model/login modal key handling in `src/tui/input.rs`

**Acceptance criteria**
- Arrow keys while modal is open affect only modal selection.
- Enter toggles focused row and leaves modal open.
- Esc closes modal without submitting prompt text.
- Release key events are ignored.

**Guardrails**
- Must not let `/skills` modal input fall through to prompt editor, transcript scroll, or provider submission.
- Must not add mouse-only behavior.

**Verification**
- Add tests in `src/tui/input.rs` for Up/Down, Enter, Esc, prompt preservation, and transcript scroll non-interference.
- Suggested command: `cargo test tui::input::tests::skills_modal`.

### Task 4.3 — Persist TUI toggles and update in-memory enabled skill set

**What**
- In `src/tui/mod.rs::MissionControlApp::submit`, handle `/skills` similarly to `/model` and `/system-prompt`:
  - reject/open diagnostic while a provider worker is active if needed, or allow read-only opening; choose safer behavior: allow opening when active but disable toggles during active run only if implementation adds that state. Simpler V1: reject opening while active with `cannot manage skills while a prompt is running` to avoid changing tool availability mid-run.
  - construct rows from unfiltered discovered skills and current disabled names.
  - open modal and set status.
- In the event loop, handle `InputAction::SetSkillEnabled`:
  - call `config::set_skill_disabled(&self.config.paths, &name, !enabled)` immediately.
  - recompute `self.enabled_skills = filter_enabled_skills(&self.discovered_skills, &disabled_names)`.
  - update modal row status if settings write succeeds; on error, revert the row or re-open from persisted state and show error.
  - update status truthfully (`skill disabled: name` / `skill enabled: name`).
- Ensure subsequent provider runs and `/system-prompt` use updated `self.enabled_skills`.

**References**
- `src/tui/mod.rs::MissionControlApp`
- `src/tui/mod.rs::MissionControlApp::submit`
- `src/tui/mod.rs` event loop `match input::InputAction`
- `src/config/mod.rs` helpers from Phase 1
- `src/skills/mod.rs::filter_enabled_skills`

**Acceptance criteria**
- Submitting `/skills` opens modal instead of sending text to provider.
- Disabling writes the name to config-root `settings.json` immediately.
- Re-enabling removes the name from disabled setting or otherwise leaves it absent from the effective disabled set.
- Subsequent `/system-prompt` and prompt submissions omit disabled skills without restarting the TUI.
- Failed settings write produces a user-visible diagnostic and does not falsely show durable state.

**Guardrails**
- Must not mutate settings from render code.
- Must not change skill availability for an already-running provider/tool call; reject while active rather than hot-swapping mid-run.
- Must not record `/skills` modal interactions as provider user prompts.

**Verification**
- Add tests in `src/tui/mod.rs` proving `/skills` opens modal without worker/session prompt submission, toggles persist to temp `settings.json`, and later `/system-prompt` uses the enabled set.
- Suggested command: `cargo test tui::tests::submit_skills`.

### Task 4.4 — Render skills modal

**What**
- Add `draw_skills_modal` in `src/tui/render.rs` and call it from `draw` before toast rendering and with a stacking order consistent with other modals.
- Suggested UI:
  - title `Skills`
  - help `Up/Down move • Enter toggle • Esc close`
  - rows `[x] skill-name` or `[ ] skill-name`
  - selected row highlight via existing `MATRIX_GREEN.selection()` and `ListState`
  - empty state `No skills discovered`
- Add a helper for modal/list text area if input needs viewport dimensions.

**References**
- `src/tui/render.rs::draw`
- `src/tui/render.rs::draw_model_picker`
- `src/tui/render.rs::draw_login_picker`
- `src/tui/theme.rs::MATRIX_GREEN`

**Acceptance criteria**
- Enabled/disabled rows and focused row are visually distinguished.
- Empty discovery state is clear and closable.
- Rendering handles small terminal sizes without panic.

**Guardrails**
- Must not compute or write settings during render.
- Must not expose skill paths or bodies in the modal.

**Verification**
- Add render tests using Ratatui `TestBackend` pattern already present in `src/tui/render.rs` to assert title/help/rows/empty state appear.
- Suggested command: `cargo test tui::render::tests::render_skills`.

### Task 4.5 — Mouse/event fallthrough containment

**What**
- Update `src/tui/mod.rs::handle_mouse_event` so an open skills modal blocks underlying prompt/transcript/activity mouse effects. No mouse toggle behavior is required for V1.

**References**
- `src/tui/mod.rs::handle_mouse_event`
- Existing system-prompt modal scroll blocker in `src/tui/mod.rs`

**Acceptance criteria**
- Mouse events over/around the skills modal do not mutate transcript scroll, activity selection, prompt cursor, or selection state.

**Guardrails**
- Must not introduce mouse-only workflows.

**Verification**
- Add a unit test near existing modal mouse tests proving skills modal blocks fallthrough.
- Suggested command: `cargo test tui::tests::skills_modal_mouse`.

## Phase 5 — Documentation and User-Facing Text

### Task 5.1 — Update README command documentation

**What**
- Update `README.md` Mission Control command/control sections to include `/skills`.
- Document:
  - all discovered skills start enabled by default,
  - controls: Up/Down, Enter, Esc,
  - persistence in config directory `settings.json` field `disabled_skills`,
  - disabled skills are hidden from assistant-visible prompt context, built-in `skill` tool availability, and subagents.

**References**
- `README.md` around current slash command/TUI controls sections (`/system-prompt`, `/model`, `/login`, `/logout`).
- `docs/prd/0024-skills-command-enable-disable.md` acceptance criteria.

**Acceptance criteria**
- README accurately describes TUI-only behavior and classic shell diagnostic if mentioned.
- README does not imply skill files are edited or deleted.

**Guardrails**
- Must not update PRD status to Completed during implementation unless separately dispatched under document governance.
- Must not add ADR unless implementation introduces broader configuration architecture beyond this plan.

**Verification**
- Manual readback of README updated paragraphs.
- Grep check: `grep -n "/skills\|disabled_skills" README.md`.

## Phase 6 — Focused Test Strategy and Final Checks

### Task 6.1 — Automated coverage map

**What**
Add or update tests covering PRD acceptance criteria:

- Command registration/autocomplete: `src/commands/mod.rs`, `src/tui/mod.rs`.
- Settings parsing/persistence: `src/config/mod.rs`.
- Discovery filtering/default-enabled/unknown names: `src/skills/mod.rs`.
- Prompt visibility: `src/agent/prompt.rs` or `src/agent.rs`.
- Built-in `skill` tool unavailability for disabled skills: `src/tools/skill.rs` or `src/tools/mod.rs`.
- Subagent inherited availability: `src/subagents/mod.rs` or `src/agent_runner.rs`.
- TUI state/key handling/rendering: `src/tui/state.rs`, `src/tui/input.rs`, `src/tui/render.rs`, `src/tui/mod.rs`.
- Public crate/integration surface if needed: `tests/foundation.rs` only if new public exports are required; otherwise avoid public exports.

**References**
- Files listed above.

**Acceptance criteria**
- Every PRD automated coverage item has at least one focused test or an explicit justification if existing topology cannot test it directly.
- Tests use temp directories for settings and skill roots.
- Tests do not rely on real home directories, credentials, or network.

**Guardrails**
- Must not use `as any`, `@ts-ignore`, or similar suppression; not applicable to Rust but do not suppress Rust errors with broad `allow` attributes.
- Must not add unused public exports to satisfy tests.

**Verification**
- Suggested focused sequence after implementation:
  - `cargo test config::tests::disabled_skill`
  - `cargo test skills::tests::filter_enabled`
  - `cargo test commands::tests::slash_command_registry`
  - `cargo test tui::state::tests::skills_modal`
  - `cargo test tui::input::tests::skills_modal`
  - `cargo test tui::render::tests::render_skills`
  - `cargo test tui::tests::submit_skills`
  - `cargo test skill::tests::skill_unknown_name_rejects_without_path_fallback` plus new disabled-skill tool test filter
  - `cargo test subagents::tests::` with the new filter-specific test name

### Task 6.2 — Dead-code and scope cleanup inspection

**What**
- After implementation, inspect for unused helpers, unnecessary public exports, stale imports, and duplicated skill filtering logic.
- Confirm no new dependencies, no runtime architecture shift, and no broad refactors.

**References**
- `Cargo.toml`
- `src/config/mod.rs`
- `src/skills/mod.rs`
- `src/tui/*.rs`
- `src/agent_runner.rs`
- `src/tools/*.rs`
- `src/subagents/mod.rs`

**Acceptance criteria**
- No new dependency is added unless implementation proves it necessary; expected dependency addition: none.
- Skill filtering is centralized in `src/skills/mod.rs` or a single obvious helper.
- Any new export has an import/use outside its defining file; otherwise keep it `pub(crate)` or private.
- No unrelated slash-command, skill-root, auth, provider, session, or TUI lifecycle behavior changes.

**Guardrails**
- Must not commit, branch, stash, or run destructive operations.
- Must not use broad refactors to tidy unrelated TUI or config code.

**Verification**
- Inspection commands after implementation:
  - `grep -R "disabled_skills\|filter_enabled_skills\|SkillsModal" -n src README.md`
  - `grep -R "pub fn .*skill\|pub(crate) fn .*skill" -n src/config src/skills src/tui`
  - `git diff -- src Cargo.toml README.md`

## Risks and Mitigations

- **Risk:** Unfiltered skills accidentally reach prompt/tool/subagent paths.
  - **Mitigation:** Name variables explicitly (`discovered_skills` vs `enabled_skills`) and add prompt/tool/subagent tests.
- **Risk:** Settings helper drops unknown top-level fields.
  - **Mitigation:** Reuse/generalize existing unknown-field preservation and test with a `future_setting` fixture.
- **Risk:** TUI toggles during a running prompt create inconsistent tool availability.
  - **Mitigation:** Reject `/skills` while a provider worker is active for V1.
- **Risk:** Modal key handling falls through to prompt/transcript state.
  - **Mitigation:** Handle skills modal before other modal/prompt branches and add key/mouse fallthrough tests.
- **Risk:** Disabled names are stored with invalid/empty values.
  - **Mitigation:** Normalize on read for effective sets, validate on write, sort/deduplicate, ignore empty persisted strings.

## Implementation Exit Criteria

- `/skills` appears in Mission Control slash autocomplete and opens a modal from TUI prompt submission.
- Modal lists all currently discovered skills after existing precedence/collision rules, with default enabled state when no setting exists.
- Up/Down, Enter, and Esc behave as specified without provider submission.
- `settings.json` persists disabled names under `disabled_skills`, preserves unrelated fields, and omits secrets/skill contents.
- Disabled skills are absent from system prompt skill list, built-in `skill` tool availability, and subagent inherited availability.
- README documents the feature.
- Focused tests cover PRD-0024 acceptance criteria.
