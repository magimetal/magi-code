# Implementation Plan: Project Settings Scopes for Tools, Skills, Subagents Modals

## Objective

Extend Mission Control `/tools`, `/skills`, and `/subagents` modals so users can edit either global settings (`configDir/settings.json`) or exact-cwd project settings (`<cwd>/.magi-code/settings.json`). `[Tab]` toggles active scope while modal is open. All mutations write only active scope.

## Observed Baseline

- `src/config/paths.rs::McPaths::resolve()` sets global root from `MC_HOME` or default `~/.magi-code`, then sets `local_settings_file` only when exact cwd `.magi-code/settings.json` exists.
- `src/config/settings.rs::read_settings()` deep-merges existing local settings over global settings.
- `src/config/settings.rs::update_settings_preserving_unknown_top_level_fields()` and `write_settings()` write only `paths.settings_file` today, using `settings_file_lock`, `CrossProcessFileLock`, and `atomic_write`.
- `/skills` persists disabled skills through `set_skill_disabled(&self.config.paths, ...)` in `src/tui/controller/app/modals.rs`.
- `/tools` and `/subagents` currently mutate in-memory disabled sets in `MissionControlApp`; no durable settings fields exist for those disabled lists.
- Modal key handlers in `src/tui/input/modal.rs` run before global TUI keybindings, so modal-local `[Tab]` can intercept global Activity/Git tab switching.
- Modal render/help text lives in `src/tui/render/mod.rs`; modal state lives in `src/tui/state/modal.rs`.

## Decisions

- Project scope means exact Mission Control/session cwd only: `<cwd>/.magi-code/settings.json`. No parent search, no repo-root discovery, no ambient `env::current_dir()` at mutation time.
- Project settings target path must be captured from app/config cwd at startup or passed from `MissionControlApp.state.cwd`; modal writes never recompute cwd from process global state.
- Add explicit settings scope type in config and TUI state; do not infer scope from path string in UI code.
- Add scoped settings read/update helpers; avoid ad hoc modal writers.
- Preserve settings architecture: local settings overlay global at effective-runtime boundaries, but modal writes target one file only.
- Disabled-list semantics for project scope are replacement overrides after first project write:
  - If project file has no list key, modal rows may inherit effective global disabled state for user clarity.
  - First project mutation writes a complete project list seeded from effective state plus mutation.
  - Later project mutations edit that project list.
  - Explicit empty project lists must be preserved when needed to override global disabled entries.
- Add persisted disabled lists:
  - `tools.disabled: Vec<String>` inside existing `ToolSettings`.
  - `subagents.disabled: Vec<String>` in new top-level `SubagentsSettings`.
- Preserve unknown nested settings in `tools` and new `subagents` objects when updating disabled lists.
- Keep `/mcp` out of this plan. It already has config persistence and was not requested.

## Documentation Decisions

- PRD: `docs/prd/0070-project-settings-scopes-mission-control-modals.md` created, status Draft.
- RFC: skipped. One implementation path fits existing settings overlay and modal architecture; no open design proposal needed.
- ADR: skipped. Change stays inside existing settings/persistence architecture; no new storage backend, async runtime, or resolution model.

## Phase 1 — Config Scope and Scoped Persistence

### Task 1.1 — Add settings scope and project target path

- What: Add `SettingsScope` enum and target path helpers.
- Where: `src/config/settings.rs`, `src/config/paths.rs` if needed.
- Why: Modals need stable typed scope values and local writes must create cwd project settings even when `paths.local_settings_file` is `None` because file does not exist yet.
- Implementation notes:
  - Add `pub enum SettingsScope { Global, Project }` or `Local` if matching existing naming; use one label method for display.
  - Add non-optional project target source. Preferred: extend `McPaths` with `cwd_settings_file: PathBuf` populated during `McPaths::resolve()` from the same cwd used for `local_settings_file`. Alternative: writer APIs accept `cwd: &Path` from `MissionControlApp.state.cwd` and compute `cwd.join(".magi-code/settings.json")`.
  - Do not use `env::current_dir()` inside modal mutation paths after startup.
  - Existing `local_settings_file: Option<PathBuf>` may remain as “file exists for effective reads”; new target path covers writes when missing.
- Acceptance criteria:
  - Code can resolve global target path and exact app-cwd project target path independently of existing file presence.
  - `MC_HOME` still affects only global root, not project path.
  - Tests prove project target remains stable if process cwd changes after app/config setup.
- Guardrails:
  - Do not search parent directories.
  - Do not use auth path or session path.
  - Do not widen cwd/root safety behavior.
- Verification:
  - Unit test in `src/config/paths.rs` or `src/config/settings.rs`: missing local file still yields project target `<cwd>/.magi-code/settings.json` for scoped write.
  - Unit test: changing process cwd after path resolution does not change stored project target.

### Task 1.2 — Add scoped read/update writer preserving unknowns

- What: Add scoped settings APIs.
- Where: `src/config/settings.rs`.
- Why: `/tools`, `/skills`, `/subagents` need same locking, atomic write, validation, and unknown-field preservation for global and local files.
- Implementation notes:
  - Add `read_settings_for_scope(paths, scope) -> anyhow::Result<Settings>` that reads exactly target file only, not merged settings. Missing target = default settings.
  - Add raw-aware helpers for disabled lists, because serde `skip_serializing_if = "Vec::is_empty"` would otherwise erase explicit empty project override lists.
  - Add `update_settings_for_scope_preserving_unknown_top_level_fields(paths, scope, mutate)` using same lock/validation/atomic machinery as `update_settings_preserving_unknown_top_level_fields`, parameterized by target path and target parent directory.
  - Existing `update_settings_preserving_unknown_top_level_fields(paths, ...)` can delegate to scoped helper with `SettingsScope::Global` to avoid duplication.
  - Local scope creates `<cwd>/.magi-code/` with `fs::create_dir_all(parent)` before lock/write, but reject symlinked `.magi-code` directory or settings file if canonical target would escape canonical cwd.
  - Lock by target file path with `settings_file_lock(target)` and `CrossProcessFileLock::acquire(target)`.
  - `$schema`: keep current global behavior. For project files, either omit `$schema` or write a valid absolute/global schema URI/path; do not write broken `./state/settings.schema.json` relative to project cwd unless a project schema file is also created.
- Acceptance criteria:
  - Global scoped update writes only `paths.settings_file`.
  - Project scoped update writes only `<cwd>/.magi-code/settings.json`, creates missing dir/file, preserves unrelated local fields.
  - Explicit local `disabled: []` survives when required to override global disabled entries.
  - Symlink escape attempts under `<cwd>/.magi-code` are rejected or proven safe by canonicalization.
  - Existing global update callers still pass existing tests.
- Guardrails:
  - All writes use `atomic_write`.
  - Do not deep-merge global into scoped file before writing except when seeding a project disabled-list replacement from effective disabled state for first project mutation.
  - Scoped writer must not serialize broad default `tools.*` blocks into project file when only `tools.disabled` changes.
- Verification:
  - Unit tests in `src/config/settings.rs` for global write, local write creation, unknown top-level preservation, unknown nested `tools` preservation, explicit empty local list preservation, symlink escape rejection/safety, local-only read, and existing `read_settings()` merge still works.

### Task 1.3 — Add disabled tool/subagent settings fields

- What: Persist disabled tools/subagent profiles in settings.
- Where: `src/config/settings.rs`.
- Why: `/tools` and `/subagents` cannot manage global/project settings if only in-memory sets exist.
- Implementation notes:
  - Add to `ToolSettings`:
    - `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub disabled: Vec<String>` for normal serialization, plus scoped writer logic that can preserve explicit empty lists in project files when needed.
  - Add `SubagentsSettings { disabled: Vec<String> }` and `Settings.subagents` with default/skip if default, plus same explicit-empty project override handling.
  - For `skills.disabled`, keep existing field but add scoped mutator semantics for project override lists.
  - Add helper readers:
    - `disabled_tool_names_from_settings(&Settings) -> BTreeSet<String>`.
    - `disabled_subagent_profile_names_from_settings(&Settings) -> BTreeSet<String>`.
  - Add raw key detection helpers:
    - `scope_has_disabled_list(paths, scope, SettingsListKind)` to know whether project list exists.
    - `disabled_names_for_modal_scope(paths, scope, kind)` returns effective disabled state when project list absent, otherwise target-file list.
  - Add mutators:
    - `set_tool_disabled(paths, scope, tool_name, disabled) -> BTreeSet<String>`.
    - `set_subagent_profile_disabled(paths, scope, profile_id, disabled) -> BTreeSet<String>`.
    - Update `set_skill_disabled` to accept scope or add `set_skill_disabled_for_scope`; keep old function delegating to global if other callers need it.
  - Project mutator algorithm:
    - If project file already contains corresponding disabled list, mutate that list.
    - If project file lacks corresponding disabled list, seed list from current effective merged disabled set, then apply mutation.
    - Preserve explicit empty list if mutation removes final disabled item.
  - Normalize names: trim, reject empty. Keep existing tool validation in `ToolRuntime::set_tool_enabled`; controller must also verify row membership for dynamic MCP tool names before persisting.
  - Update serialization section in `update_settings...` to insert/remove `tools` with new field and `subagents` with new field without dropping unknown nested objects.
- Acceptance criteria:
  - Empty disabled lists serialize as absent for global/default settings, but project scoped writer preserves explicit empty lists when needed to override inherited global disabled entries.
  - Non-empty disabled lists serialize under planned keys.
  - Existing settings with no new keys deserialize unchanged.
  - Project can enable an item disabled globally by writing project override list without that item.
- Guardrails:
  - Do not serialize profile bodies, skill files, tool output, or secrets.
  - Do not remove existing unknown top-level fields.
  - Do not remove unknown nested fields under `tools` or `subagents` when touching disabled lists.
- Verification:
  - Unit tests for serialize/deserialize defaults, set/remove disabled item, explicit empty project override, unknown nested preservation, and local overrides global through effective helper/read path.

## Phase 2 — Runtime Effective State Wiring

### Task 2.1 — Initialize disabled tools/subagents from effective settings

- What: Make app and agent startup use persisted disabled lists from effective `Settings`.
- Where: likely `src/cli/mod.rs`, `src/cli/print.rs`, `src/cli/interactive.rs`, `src/cli/dump_prompt.rs` if present, `src/agent/runner.rs`, `src/tui/controller/app/mod.rs::MissionControlApp::new`, `src/tools/runtime.rs`, `src/subagents/profiles.rs` call sites.
- Why: Saved global/project modal choices must affect provider-visible tools and subagent availability after settings load.
- Implementation notes:
  - Find where `disabled_tools: Option<Arc<Mutex<HashSet<String>>>>` and `disabled_subagent_profiles` are initialized for Mission Control and non-TUI agent runs.
  - Seed these sets from `disabled_tool_names_from_settings(&settings)` and `disabled_subagent_profile_names_from_settings(&settings)` when TUI starts.
  - Ensure print mode, classic shell, `--dump-prompt`, and any direct runner construction respect effective persisted disabled tools/subagents where those surfaces expose provider tool schemas or subagent identities.
  - Skills already flow from settings; verify no stale disabled-skill path bypasses effective settings.
- Acceptance criteria:
  - With global disabled tool in settings, it starts disabled in TUI and non-TUI provider tool schema generation.
  - With project disabled subagent in exact cwd local settings, it starts disabled only in that cwd.
  - With global disabled item and project override enabling it, effective runtime exposes it in that cwd.
- Guardrails:
  - Do not change provider prompt format except intended omission/disablement of unavailable tools/subagents.
  - Do not alter MCP server enablement behavior.
- Verification:
  - Focused tests around existing app config setup or runner construction to assert sets include effective settings values.
  - Provider schema/dump-prompt style tests assert disabled tools/subagents are omitted outside TUI too.

### Task 2.2 — Refresh effective app state after modal writes

- What: After scoped modal mutation, recompute merged settings and update active app state.
- Where: `src/tui/controller/app/modals.rs`.
- Why: User expects changes to take effect immediately in Mission Control even when scope toggles.
- Implementation notes:
  - Add helper `refresh_effective_modal_settings()` or targeted helpers:
    - `refresh_skills_from_effective_settings` updates `self.skills = filter_enabled_skills(...)`.
    - `refresh_disabled_tools_from_effective_settings` updates `self.disabled_tools` lock contents.
    - `refresh_disabled_subagents_from_effective_settings` updates `self.disabled_subagent_profiles` lock contents.
  - After each scoped write, call `read_settings(&self.config.paths)` for effective merged state and refresh relevant sets.
  - Rebuild current modal rows from active scope file state so rows continue to reflect selected scope, not merged effective state.
- Acceptance criteria:
  - Toggling a project value updates runtime effective disabled set when project overrides apply.
  - Toggling back to global scope shows global file values, not local/effective merged values.
- Guardrails:
  - Do not restart sessions, workers, or provider streams.
  - Active run behavior remains current modal behavior; no hot patch of in-flight provider request.
- Verification:
  - TUI controller tests: global row differs from local row, scope toggle swaps rows, write refreshes runtime set.

## Phase 3 — Modal State, Input, and Actions

### Task 3.1 — Add active settings scope to modal state

- What: Store active scope for skills/tools/subagents modals.
- Where: `src/tui/state/modal.rs`.
- Why: Render/input/controller need shared scope truth.
- Implementation notes:
  - Add `settings_scope: SettingsScope` or TUI-local mirror enum to `SkillsModalState`, `ToolsModalState`, `SubagentsModalState`.
  - Prefer reusing config `SettingsScope` if crate visibility allows without layering pain.
  - Update `open_*_modal(rows, visible_rows, scope)` signatures. Default to `Global` on open unless product decides last-used scope; v1 should be deterministic global to preserve existing behavior.
  - Add methods:
    - `skills_modal_scope()`, `tools_modal_scope()`, `subagents_modal_scope()`.
    - `set_*_modal_scope(scope, rows, visible_rows)` or `replace_*_modal_rows_preserving_selection`.
- Acceptance criteria:
  - Opening any target modal starts in Global scope.
  - Scope can be stored and read without affecting selected row unless row count changes.
- Guardrails:
  - Do not add scope state to unrelated modals.
- Verification:
  - Update `src/tui/state/tests/modals.rs` for scope default and row replacement preserving/clamping selection.

### Task 3.2 — Intercept Tab in target modal key handlers

- What: Add Tab key actions.
- Where: `src/tui/input/modal.rs`, `src/tui/input/mod.rs` `InputAction` enum and action dispatch.
- Why: `[Tab]` must toggle scope while modal is open, before global right-column tab behavior.
- Implementation notes:
  - Add `InputAction` variants:
    - `ToggleSkillsSettingsScope`
    - `ToggleToolsSettingsScope`
    - `ToggleSubagentsSettingsScope`
    - Or one variant with modal kind if existing action pattern supports it.
  - In `handle_skills_modal_key`, `handle_tools_modal_key`, `handle_subagents_modal_key`, match `(KeyCode::Tab, KeyModifiers::NONE)` and return action.
  - Do not treat `BackTab` as required unless adding it costs no complexity; user only asked `[Tab]`.
  - Dispatch actions in controller to toggle scope, reload rows from target scope, and set status.
- Acceptance criteria:
  - Tab inside target modals does not switch Activity/Git panes.
  - Tab does not close modal or toggle selected row.
- Guardrails:
  - Do not change session picker Tab focus behavior.
  - Do not change global Tab when no modal is open.
- Verification:
  - Input unit tests for Tab in each modal returning expected action.
  - Existing Tab/global tests still pass.

### Task 3.3 — Build rows from active scope file state

- What: Parameterize modal row builders by scope.
- Where: `src/tui/controller/app/modals.rs`.
- Why: UI must edit target file, not merged state, so user can see what local file contains.
- Implementation notes:
  - Extract builders:
    - `skill_rows_for_scope(scope)` using `disabled_names_for_modal_scope` for skills.
    - `tool_rows_for_scope(scope)` using `disabled_names_for_modal_scope` for tools plus `MVP_TOOL_CAPABILITIES` and MCP list.
    - `subagent_rows_for_scope(scope)` using `disabled_names_for_modal_scope` for subagents.
  - For project scope with no explicit list, rows display inherited effective disabled state so user can intentionally override global disables. First mutation writes full project replacement list.
  - For project scope with explicit list, rows display project list only.
  - `open_*_modal` uses Global scope.
  - `toggle_*_settings_scope` flips scope and rebuilds rows for new scope.
  - Status examples:
    - `showing skills: global settings`
    - `showing tools: project settings (<cwd>/.magi-code/settings.json)`.
- Acceptance criteria:
  - Local scope shows inherited effective disabled state when local settings file/list is absent.
  - Switching between scopes reflects separate disabled lists once local list exists.
  - Project can enable an item disabled globally by removing it from explicit project replacement list.
- Guardrails:
  - Do not create project settings file on mere open/scope toggle. Create only when mutation happens.
- Verification:
  - Controller tests with temp cwd/global: open global, switch local, ensure no local file until Enter/mutation.
  - Test global disables `bash`/skill/subagent, switch project, press Enter to enable, project file contains explicit replacement list and effective runtime no longer disables that item.

### Task 3.4 — Persist active-scope mutations

- What: Route Enter toggles to active scope.
- Where: `src/tui/controller/app/modals.rs`; action dispatch in `src/tui/controller/app/*` or `src/tui/input/mod.rs` depending current structure.
- Why: User intent is current scope.
- Implementation notes:
  - `set_skill_enabled` obtains scope from `ui_state.modals.skills_modal` and calls scoped skill setter.
  - `set_tool_enabled` obtains scope from `tools_modal` and calls scoped tool setter, then refreshes `disabled_tools` from effective settings. Continue using `ToolRuntime::set_tool_enabled` only if it remains validation/in-memory helper; do not let it be sole persistence source.
  - `set_subagent_profile_enabled` obtains scope from `subagents_modal` and calls scoped subagent setter, then refreshes effective disabled profiles.
  - On error, revert row enabled state as current code does.
- Acceptance criteria:
  - Global active writes global file only.
  - Project active writes local file only.
  - Status includes scope and item name.
- Guardrails:
  - Do not copy effective merged settings wholesale into local file.
  - Do not accept unknown subagent profile IDs.
- Verification:
  - TUI controller tests for each modal and each scope.

## Phase 4 — Render UX

### Task 4.1 — Show active scope in modal header/help

- What: Render clear active scope label and Tab help.
- Where: `src/tui/render/mod.rs` and any helper functions for modal title/list area.
- Why: User must know whether changes target global or project settings.
- Implementation notes:
  - Current `skills_modal_list_area`, `tools_modal_list_area`, `subagents_modal_list_area` call `picker_modal_list_area(area, "Skills", 1)`. Keep area calculation stable or increase header rows only if needed.
  - In draw functions, title can remain generic if help line includes `Scope: Global (...)` / `Scope: Project (...)` and `[Tab] scope`.
  - Example help line: `Scope: Project .magi-code/settings.json • [Tab] switch • [Up]/[Down] move • [Enter] toggle • [Esc] close`.
  - Show global path using `self.config.paths.settings_file` if render state has it; if not, add scope display string to modal state when controller opens/toggles. Simpler: store `scope_label: String` in modal state, set by controller.
- Acceptance criteria:
  - Rendered modal text includes `Scope: Global` or `Scope: Project` and `[Tab] switch`.
  - Project label identifies exact cwd local path or `.magi-code/settings.json` clearly.
- Guardrails:
  - Do not overflow/panic on narrow terminals; existing clipping is acceptable.
- Verification:
  - Existing render tests or new ratatui buffer tests assert scope/help text appears.

## Phase 5 — Docs and Tests

### Task 5.1 — Update user docs

- What: Document scope toggle behavior, paths, and precedence.
- Where: `README.md`; if present or created by prior PRDs, `docs/features/configuration.md` and `docs/features/commands-and-interfaces.md`.
- Why: User-visible slash-command behavior and settings schema changed.
- Implementation notes:
  - Add `/tools`, `/skills`, `/subagents` modal note: `[Tab]` switches Global/Project scope.
  - Add settings examples:
    - Global `tools.disabled`.
    - Project `.magi-code/settings.json` `skills.disabled`.
    - `subagents.disabled`.
  - State exact cwd only; no parent traversal.
  - State project settings non-secret; auth remains global protected `auth.json`.
- Acceptance criteria:
  - README mentions paths and Tab behavior.
  - Docs do not include secrets.
- Guardrails:
  - Do not document behavior not implemented.
- Verification:
  - Manual readback/grep for `/tools`, `/skills`, `/subagents`, `.magi-code/settings.json`, `[Tab]`.

### Task 5.2 — Add focused automated tests

- What: Cover config, controller, input, state, rendering.
- Where: Existing test modules:
  - `src/config/settings.rs` tests.
  - `src/config/paths.rs` tests if path helper added.
  - `src/tui/state/tests/modals.rs`.
  - `src/tui/tests.rs`.
  - `src/tui/input/*` tests if present; otherwise TUI tests around key handling.
- Why: Scope writes and modal input are regression-prone.
- Required test cases:
  - Scoped writer creates missing `<cwd>/.magi-code/settings.json` only on mutation.
  - Scoped writer uses stable app/session cwd, not mutated process cwd.
  - Scoped writer rejects or safely canonicalizes symlinked project `.magi-code` escape paths.
  - Scoped writer preserves unknown top-level and nested `tools`/`subagents` fields.
  - Local setting overrides global for disabled skills/tools/subagents in effective runtime.
  - Global disables item; project enables it; effective local runtime exposes item.
  - Project update of `tools.disabled` does not serialize full default `tools.*` block.
  - Modal opens global by default.
  - Tab toggles scope and rebuilds rows without changing selection unexpectedly.
  - Enter writes active scope for skills/tools/subagents.
  - Render output includes scope label and Tab help.
  - Global Tab behavior remains when no modal is active.
- Guardrails:
  - Use temp dirs and isolated `MC_HOME`; do not touch real user config.
  - Use `cargo test --quiet` for full-suite check to avoid harness output broken pipe noted in `AGENTS_CUSTOM.MD`.
- Verification:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo clippy -- -D warnings`
  - `cargo test --quiet`

## Phase 0 — PRD Status Update (First Implementation Step)

### Task 0.1 — Mark PRD active before code changes

- What: Update PRD-0070 from Draft to Active.
- Where: `docs/prd/0070-project-settings-scopes-mission-control-modals.md`, `docs/prd/README.md`.
- Why: PRD lifecycle says implementation begins from Active scope. Do this before production code edits.
- Acceptance criteria:
  - Resolve PRD-0070 open questions while marking Active:
    - Project scope rows inherit global state until local list exists; first project mutation writes replacement list.
    - `/subagents` uses new `subagents.disabled`.
    - `/tools` rows remain toggleable only for rows already exposed in current modal.
  - PRD status and index both say Active.
- Guardrails:
  - Do not mark Completed until implementation and docs/tests pass.
- Verification:
  - Read both files and confirm status/index.

## Risk Controls

- Scoped write risk: copying merged global settings into project file would make local file unexpectedly broad. Mitigation: scoped modal rows use disabled-list inheritance only to seed first project replacement list, and writer updates only intended disabled-list key while preserving unknowns.
- Disabled override risk: local empty disabled lists can be dropped by serde default skipping, leaving global disable effective. Mitigation: raw-aware scoped writer preserves explicit empty project lists when required; tests prove project can enable a globally-disabled item.
- Path risk: `paths.local_settings_file` is `None` when file absent and process cwd may drift. Mitigation: dedicated stable project target path from app/session cwd independent of ambient `env::current_dir()` at mutation time.
- Symlink risk: project `.magi-code` symlink can escape cwd. Mitigation: reject or canonicalize and assert target stays under canonical cwd before write.
- Runtime drift risk: TUI in-memory disabled sets can diverge from settings. Mitigation: refresh effective state after every scoped write.
- UI ambiguity risk: rows alone cannot communicate target file. Mitigation: scope label plus Tab help rendered in all three modals.
- Settings schema risk: new keys need default/skip serialization and schema update; project `$schema` relative path can be invalid. Mitigation: add focused serde/schema tests and omit or use valid project schema ref.
- Active run risk: changing tools/subagents during an in-flight turn may not affect already-sent provider payload. Mitigation: preserve existing modal semantics; document changes affect next effective runtime boundary if current code does.

## Verification Command Set

```bash
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test --quiet
```

## Ready Checklist

- [ ] Config scoped writer exists and is tested.
- [ ] Project file creation happens only on mutation.
- [ ] Project `.magi-code` symlink escape is rejected or canonicalized under cwd before write.
- [ ] `tools.disabled`, `skills.disabled`, `subagents.disabled` all work in global/local scopes.
- [ ] Project can enable item disabled globally by writing explicit replacement/empty disabled list.
- [ ] Scoped writer preserves unknown top-level and unknown nested `tools`/`subagents` fields.
- [ ] Project scoped `tools.disabled` update does not serialize broad default `tools.*` blocks.
- [ ] `/tools`, `/skills`, `/subagents` start in Global scope.
- [ ] `[Tab]` toggles scope in those modals only.
- [ ] Scope label visible in all three modals.
- [ ] README/docs updated.
- [ ] PRD-0070 moved to Active before production code edits.
- [ ] Full verification command set passes.
