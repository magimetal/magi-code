# Plan: `/models` Enable/Disable Modal

## Objective
Add Mission Control `/models` command that manages enabled/disabled model catalog entries by global/local settings scope. Mirror `/skills` and `/subagents` modal command pattern. Keep `/setmodel` as active model selector.

## Observed Inputs
- User-facing command: `/models` manages availability; `/setmodel` selects active model.
- Canonical model IDs use `provider/model` strings.
- Disabled selected model allowed; no auto-switch.
- CLI `--model` bypasses disabled list.
- Catalog load stays worker/event based; no blocking network work on TUI input/render path.
- Existing async catalog pattern: `src/tui/controller/app/catalog.rs:65-97`; drain event handling: `src/tui/controller/drain.rs:206-224`.
- Existing command pattern: `/skills`, `/subagents` registration + modal + input + render + state.
- Settings writes must preserve unknown fields and use existing atomic settings persistence.

## Documentation Decision
- PRD: skipped for this planning artifact. Product decisions already supplied and scope is executable implementation handoff.
- ADR: skipped. Uses existing settings/modal/catalog architecture; no new subsystem or runtime architecture.
- RFC: skipped. Approach resolved; no open tradeoff needing proposal review.
- User docs still required in implementation because slash command and settings schema change are user-visible.

## Design Decisions

### Command split
- `/setmodel`: select active model only.
- `/models`: enable/disable catalog model entries only.
- `/models` accepts no args. Args produce usage/status diagnostic.

Why: avoids overloading current selector and mirrors `/skills` + `/subagents` toggle modal.

### Disabled model semantics
- Store disabled canonical IDs only: `provider/model`.
- Disabled models remain visible in `/setmodel` picker with `[disabled]` marker.
- Selecting disabled model through `/setmodel` modal/direct path is blocked with clear status.
- Current selected model may be disabled; next provider run using that model should be handled by existing active model path unless selection attempts to switch. Do not auto-switch.
- CLI `--model` bypasses disabled settings by design.

Why: model availability management must not silently mutate current session choice or CLI override behavior.

### Scope semantics
- `/models` modal defaults to Global.
- `Tab` toggles Global/Local scope.
- Rows reflect disabled state for selected scope using `disabled_names_for_modal_scope(SettingsListKind::Models)`.
- Toggle writes to selected scope only, then refreshes effective disabled settings.

Why: mirrors project-scoped `/skills`/settings modal behavior and keeps local/global precedence visible.

### Catalog loading
- Opening `/models` uses cached catalog rows if available.
- If catalog missing/loading, open modal in loading/empty placeholder state and start existing catalog worker path.
- On `TuiEvent::ModelCatalog`, repopulate `/models` rows if modal is still open.
- Do not fetch catalog from render/input directly.

Why: preserves TUI responsiveness and existing blocking/threaded runtime.

## Phase 1 — Settings layer

### Task 1.1 — Add model settings schema
What:
- Modify `src/config/settings.rs`:
  - Add `SettingsListKind::Models`.
  - Add `ModelsSettings { disabled: Vec<String>, extra }` matching existing list settings style.
  - Add `models: ModelsSettings` field to `Settings` with serde defaults and empty-list omission behavior consistent with skills/subagents/tool lists.
  - Add/extend raw-preservation support in `update_raw_from_settings` for `models`.

Where:
- `src/config/settings.rs::SettingsListKind`
- `src/config/settings.rs::Settings`
- `src/config/settings.rs::update_raw_from_settings`
- Existing helper area for disabled list modal scopes.

Why:
- Adds durable global/local storage for disabled model IDs without creating one-off persistence code.

Acceptance criteria:
- Missing `models` parses as empty/default.
- Empty `models.disabled` omits or serializes exactly like existing disabled-list settings.
- Unknown fields under `models` and unknown top-level settings survive writes.
- Stored values are canonical strings only; no provider payloads, auth, account IDs, or cache contents.

Guardrails:
- Do not change selected active model setting semantics.
- Do not store enabled model IDs.
- Do not modify `auth.json`.
- Do not introduce new dependency.

Verification:
- Add tests in `src/config/mod.rs` or `src/config/settings.rs`:
  - default parse,
  - round-trip disabled models,
  - sort/dedupe if existing helper policy does so,
  - unknown field preservation,
  - local/global scope write path.

### Task 1.2 — Add disabled-model helpers
What:
- Modify `src/config/settings.rs`:
  - Add `disabled_model_ids_from_settings(settings: &Settings) -> BTreeSet<String>` or equivalent effective read helper.
  - Add `set_model_disabled_for_scope(paths/config_scope, model_id, disabled, scope)` following existing `set_*_disabled_for_scope` pattern.
  - Extend `disabled_names_for_modal_scope(SettingsListKind::Models, scope)`.
  - Extend `scope_has_disabled_list(SettingsListKind::Models, scope)`.
  - Extend `preserve_explicit_empty_disabled_list(SettingsListKind::Models, scope)`.

Where:
- `src/config/settings.rs` disabled-list helpers.
- Any existing tests around `SettingsListKind::Skills` / `Subagents` / tools.

Why:
- Keeps `/models` persistence path identical to existing enable/disable modal infrastructure.

Acceptance criteria:
- Global toggle writes global settings file only.
- Local toggle writes project/local settings file only.
- Effective disabled set refresh sees configured precedence.
- Invalid empty model IDs are rejected or ignored consistently with existing list helpers.

Guardrails:
- Do not hardcode provider list in settings helper.
- Do not prune unknown disabled model IDs during unrelated settings writes.

Verification:
- Focused tests for `SettingsListKind::Models` in same module as skills/subagents scope tests.

## Phase 2 — Command registration and submit mapping

### Task 2.1 — Register `/models`
What:
- Modify `src/commands/mod.rs`:
  - Add `BuiltInCommand::Models`.
  - Add it to `BuiltInCommand::ALL`.
  - Add `name()` => `"models"`.
  - Add description: `"manage model availability"` or style-matching equivalent.
  - Update tests around `src/commands/mod.rs:214-222` that currently assert `/models` is unknown.

Where:
- `src/commands/mod.rs::BuiltInCommand`
- `src/commands/mod.rs::BuiltInCommand::ALL`
- `src/commands/mod.rs::BuiltInCommand::name`
- `src/commands/mod.rs::BuiltInCommand::description`
- command registry tests.

Why:
- Makes command discoverable and prevents prompt submission of `/models` text.

Acceptance criteria:
- `CommandRegistry::mvp().get("/models")` succeeds.
- Slash autocomplete includes `/models` via registry source.
- Tests no longer expect `/models` unknown.

Guardrails:
- Do not rename `/setmodel`.
- Do not change `/model` or provider/model selection semantics.

Verification:
- `cargo test commands::tests`

### Task 2.2 — Map TUI submit command
What:
- Modify `src/tui/input/submit_command.rs`:
  - Add `TuiSubmitCommand::Models`.
  - Map `BuiltInCommand::Models` in `tui_submit_command()`.
  - Mark idle-required like `/skills` and `/subagents` if existing pattern requires idle.
  - Add active-run message: `cannot manage models while a prompt is running`.
  - Add/adjust tests for command token, arg behavior, and active-run guard.

Where:
- `src/tui/input/submit_command.rs::TuiSubmitCommand`
- `src/tui/input/submit_command.rs::tui_submit_command`
- `src/tui/input/submit_command.rs::requires_idle`
- `src/tui/input/submit_command.rs::active_run_error`

Why:
- Keeps command routing centralized before controller dispatch.

Acceptance criteria:
- `/models` maps to `TuiSubmitCommand::Models`.
- `/models anything` reaches controller as args and is rejected with usage.
- Active run blocks command consistently.

Guardrails:
- Do not let `/models` fall through to provider prompt submission.

Verification:
- `cargo test tui::input::submit_command`

## Phase 3 — TUI modal state

### Task 3.1 — Add models modal state types
What:
- Modify `src/tui/state/modal.rs`:
  - Add `ModelToggleRow { id: String, provider: String, display_name: String, enabled: bool }`.
  - Add `ModelsModalState { rows: Vec<ModelToggleRow>, selected: usize, scroll: usize, settings_scope, scope_label: String, loading: bool }` if loading flag fits existing modal pattern.
  - Add `Option<ModelsModalState>` to modal root state.
  - Add methods mirroring skills/subagents:
    - `open_models_modal(rows, settings_scope, scope_label, loading, visible_rows)`
    - `close_models_modal()`
    - `models_modal_visible()`
    - `models_modal_up/down(visible_rows)`
    - `toggle_selected_model() -> Option<(String, bool)>`
    - `set_model_row_enabled(id, enabled)`
    - `set_models_rows(rows, loading, visible_rows)`
    - `set_models_scope(scope, label, rows, visible_rows)`

Where:
- `src/tui/state/modal.rs`
- Existing modal tests in same file or `src/tui/input/tests.rs`.

Why:
- Stores UI-only rows, selection, scope, scroll, and loading state without leaking into sessions/provider payload.

Acceptance criteria:
- Empty/loading modal never panics.
- Selection and scroll clamp on row updates and scope changes.
- Toggle returns canonical model ID plus new enabled state.
- Scope label is renderable without recomputing settings in render path.

Guardrails:
- Do not serialize modal state.
- Do not store settings paths or catalog raw payload in state.

Verification:
- Add tests for open/close, empty loading, movement clamp, toggle, row replacement, scope switch.

## Phase 4 — Controller modal and persistence actions

### Task 4.1 — Build rows for selected scope
What:
- Modify `src/tui/controller/app/modals.rs`:
  - Add `model_rows_for_scope(&self, scope) -> Vec<ModelToggleRow>`.
  - Use current model catalog cache/state as row source.
  - Use `config::disabled_names_for_modal_scope(SettingsListKind::Models, scope)` to set `enabled = !disabled.contains(id)`.
  - Sort rows consistently with model picker/catalog order; avoid extra ordering abstraction.

Where:
- `src/tui/controller/app/modals.rs`
- Catalog state fields in `src/tui/controller/app/mod.rs` if needed.

Why:
- Keeps modal rows derived from catalog + scope setting, not persisted UI state.

Acceptance criteria:
- Rows contain canonical `provider/model` ID.
- `provider` and `display_name` support render text.
- Unknown disabled IDs remain in settings but are not shown without catalog row.

Guardrails:
- Do not perform network fetch here.
- Do not read provider credentials here.

Verification:
- App/controller unit test with synthetic catalog and disabled settings.

### Task 4.2 — Open `/models` modal
What:
- Modify `src/tui/controller/app/modals.rs`:
  - Add `open_models_modal(ui_state, terminal_area)`.
  - Default `settings_scope` to Global.
  - If catalog cached: open with rows.
  - If catalog absent: open loading state and call existing catalog loading path used by setmodel picker.
  - Status: `showing models` or `loading models`.

Where:
- `src/tui/controller/app/modals.rs::open_models_modal`
- Existing catalog starter in `src/tui/controller/app/catalog.rs`.

Why:
- User sees immediate modal feedback while catalog worker loads.

Acceptance criteria:
- `/models` never blocks input/render for catalog network work.
- Loading state is visible until `TuiEvent::ModelCatalog` arrives or error status appears.
- Cached catalog opens rows immediately.

Guardrails:
- Do not duplicate catalog worker implementation.
- Do not fetch from render function.

Verification:
- Test open without catalog starts/marks loading.
- Test open with cached catalog shows rows.

### Task 4.3 — Toggle settings scope
What:
- Modify `src/tui/controller/app/modals.rs`:
  - Add `toggle_models_settings_scope(ui_state, terminal_area)`.
  - Switch Global ↔ Local.
  - Rebuild rows with `model_rows_for_scope()`.
  - Update modal scope label and selection clamp.

Where:
- `src/tui/controller/app/modals.rs::toggle_models_settings_scope`

Why:
- Matches `/skills` and `/subagents` global/local controls.

Acceptance criteria:
- `Tab` changes scope label.
- Row enabled states update for selected scope.
- Selection remains valid after scope switch.

Guardrails:
- Do not write settings when switching scope.

Verification:
- Controller/input test toggles scope and observes row state change.

### Task 4.4 — Persist row toggle
What:
- Modify `src/tui/controller/app/modals.rs`:
  - Add `set_model_enabled(id, enabled, ui_state, terminal_area)`.
  - Call `set_model_disabled_for_scope(..., disabled = !enabled, current_scope)`.
  - Call `refresh_effective_disabled_settings()` after successful write.
  - Update modal row enabled state only after successful write, or reload rows from persisted state on failure.
  - Status: `model enabled: provider/model` or `model disabled: provider/model`.

Where:
- `src/tui/controller/app/modals.rs::set_model_enabled`
- `src/tui/controller/app/mod.rs::refresh_effective_disabled_settings`

Why:
- Makes toggles durable immediately and keeps subsequent `/setmodel` selection policy current.

Acceptance criteria:
- Successful toggle writes selected scope settings.
- Failed write reports user-visible error and does not lie about durable state.
- Effective disabled settings refresh affects `/setmodel` without restart.

Guardrails:
- Do not auto-switch active model if disabled.
- Do not mutate catalog cache.
- Do not write during render.

Verification:
- App test with temp settings root toggles disable/enable and checks settings + modal row.

## Phase 5 — Submit dispatch and catalog event ownership

### Task 5.1 — Dispatch `/models`
What:
- Modify `src/tui/controller/app/submit.rs`:
  - Add `TuiSubmitCommand::Models(None)` arm to call `open_models_modal()`.
  - Add args arm to show `usage: /models`.
  - Preserve idle-only guard from submit command mapping.

Where:
- `src/tui/controller/app/submit.rs::submit`

Why:
- Completes slash command route from prompt to modal.

Acceptance criteria:
- Typing `/models` opens modal and does not create provider worker.
- Typing `/models foo` shows usage and does not open modal or submit provider prompt.

Guardrails:
- Do not implement classic shell management unless already required by command registry pattern; if shell sees command, return TUI-only diagnostic matching `/skills`.

Verification:
- TUI submit test for open, args rejection, no provider submission.

### Task 5.2 — Refactor catalog event ownership for multiple consumers
What:
- Refactor current `TuiEvent::ModelCatalog` flow so catalog results can update either `/setmodel` picker or `/models` modal without hardwired picker opening.
- Modify `src/tui/controller/drain.rs`:
  - Keep request-id validation where it exists.
  - Return validated catalog payload/status through `DrainResult` or equivalent app-level result instead of directly calling `state.open_model_picker(...)` for every catalog event.
- Modify `src/tui/controller/app/mod.rs` or app event coordinator:
  - Own catalog cache/storage field update after `DrainResult` catalog payload.
  - Track pending catalog consumer target: `SetModelPicker` vs `ModelsModal` if current code lacks this state.
  - Route catalog success to the active consumer:
    - `/setmodel` pending/open => populate/open model picker.
    - `/models` pending/open => rebuild settings-aware model rows for current models scope and clear loading.
    - neither consumer active => update cache only; do not open modal.
  - Route catalog failure to matching loading UI/status without opening wrong modal.

Where:
- `src/tui/controller/drain.rs::TuiEvent::ModelCatalog` arm.
- `src/tui/controller/app/mod.rs` app event handling around drain results.
- `src/tui/controller/app/catalog.rs` catalog request starter/consumer tracking if present.
- `src/tui/controller/app/modals.rs` row rebuild helpers.

Why:
- Current drain path opens model picker directly. `/models` needs same async catalog result but settings-aware row construction requires app/config access and must not open `/setmodel` picker.

Acceptance criteria:
- `/models` open → catalog event → models rows populate; model picker does not open.
- `/setmodel` open → catalog event → model picker opens/populates as before.
- `/models` closed before catalog event → no modal opens; cache may update.
- Stale/out-of-date request id is ignored exactly as current model picker path does.
- Existing `/setmodel` async behavior remains functional.

Guardrails:
- Do not duplicate provider/catalog fetch logic.
- Do not rebuild settings-aware rows inside drain if drain lacks app/settings access.
- Do not add async runtime; keep worker-thread/event-channel model.

Verification:
- Add catalog consumer routing tests:
  - `/models` loading then catalog success populates models rows only.
  - `/setmodel` loading then catalog success opens model picker only.
  - closed consumer before event opens neither modal.
  - stale catalog request id ignored.

### Task 5.3 — Populate rows on catalog event
What:
- After Task 5.2 routing exists, implement `/models` consumer update:
  - Rebuild rows for current models scope using `model_rows_for_scope()`.
  - Clear loading flag.
  - Preserve selected row when possible by ID; otherwise clamp.

Where:
- App-level catalog result handler from Task 5.2.
- `src/tui/controller/app/modals.rs` row/state helpers.

Why:
- `/models` modal must handle async catalog load like model picker while applying disabled settings.

Acceptance criteria:
- Opening `/models` before catalog load shows loading then rows after event.
- Catalog failure produces existing actionable error/status and loading clears or remains with clear message per existing model picker convention.

Guardrails:
- Do not start another catalog worker on every drain.
- Do not overwrite selected scope on catalog arrival.

Verification:
- Drain/controller test simulates `TuiEvent::ModelCatalog` and checks modal rows update.

## Phase 6 — TUI input handling

### Task 6.1 — Add models modal key handler
What:
- Modify `src/tui/input/modal.rs`:
  - Add `handle_models_modal_key()`.
  - `Tab` => `InputAction::ToggleModelsSettingsScope` or existing scope action enum.
  - `Up`/`Down` => move selection.
  - `Enter` => `InputAction::SetModelEnabled { id, enabled }` from selected row.
  - `Esc` => close modal.
  - Ignore release events.
  - Add models modal to modal-priority dispatch before prompt/autocomplete/global handlers.
  - Update `ModalKeyViewports` / `KeyViewports` plumbing so visible-row calculations are passed to models modal exactly like skills/subagents.

Where:
- `src/tui/input/modal.rs`
- `src/tui/input/mod.rs::InputAction` if action enum lives there.
- `src/tui/input/mod.rs` paste guard if modals block paste.
- `src/tui/input/mouse.rs` if modal presence blocks mouse fallthrough.
- `src/tui/viewports.rs` and `src/tui/controller/app_support.rs` if modal viewport helpers are centralized.

Why:
- Keyboard behavior mirrors `/skills` and `/subagents`, and modal consumes input safely.

Acceptance criteria:
- Tab toggles scope only while models modal open.
- Enter toggles selected model only when a selectable row exists.
- Esc closes modal without submitting prompt.
- Arrow keys do not scroll transcript or move prompt cursor while modal open.
- Paste/mouse do not fall through if adjacent modal patterns block them.
- Visible-row/scroll behavior uses current viewport plumbing, not hardcoded terminal height.

Guardrails:
- Do not add mouse-only toggle behavior.
- Do not let loading state Enter produce write action.

Verification:
- Input tests for Tab, Up/Down, Enter, Esc, loading/empty Enter no-op, fallthrough prevention, viewport clamp.

### Task 6.2 — Handle new input actions in app loop
What:
- Modify controller input-action match in `src/tui/controller/app/mod.rs` or current action handler file:
  - `ToggleModelsSettingsScope` => `self.toggle_models_settings_scope(...)`.
  - `SetModelEnabled { id, enabled }` => `self.set_model_enabled(...)`.

Where:
- `src/tui/controller/app/mod.rs` input action match.

Why:
- Connects reducer key output to controller persistence methods.

Acceptance criteria:
- Input actions are handled exactly once.
- Errors produce status/diagnostic and do not panic.

Guardrails:
- Do not mutate settings directly in input module.

Verification:
- App/input integration test toggles through Enter and inspects settings.

## Phase 7 — Rendering

### Task 7.1 — Add models modal renderer
What:
- Add `src/tui/render/modals/models.rs`:
  - Implement `draw_models_modal(frame, area, state)` or module-style equivalent.
  - Title: `Models`.
  - Scope line: `Scope: Global` / `Scope: Local`.
  - Help: `Tab scope • Up/Down move • Enter toggle • Esc close`.
  - Loading text: `Loading models...`.
  - Empty text: `No models discovered`.
  - Row format: `[x] provider/model` or `[ ] provider/model`; disabled rows can also show `[disabled]` if matching nearby style.
  - Highlight selected row using existing modal/list theme.
- Wire module in `src/tui/render/modals/mod.rs` and top-level modal draw order.
- Add list-area helper if input viewport requires it.

Where:
- `src/tui/render/modals/models.rs`
- `src/tui/render/modals/mod.rs`
- `src/tui/render/mod.rs` or existing modal dispatch.
- `src/tui/viewports.rs` / `src/tui/controller/app_support.rs` if visible row calculations are centralized.

Why:
- Provides visible management UI matching other command modals.

Acceptance criteria:
- Modal shows title, scope, help, rows, enabled marker, selected highlight.
- Loading and empty states render without panic.
- Small terminal render degrades safely.

Guardrails:
- Do not fetch catalog, read settings, or write settings from render code.
- Do not display raw provider API payload, account IDs, tokens, or cache JSON.

Verification:
- Ratatui `TestBackend` render tests for title/help/scope, enabled/disabled row markers, loading, empty.

## Phase 8 — `/setmodel` integration

### Task 8.1 — Mark disabled models in picker state
What:
- Modify current setmodel/model picker row builder:
  - Include `enabled`/`disabled` marker per row using effective disabled model set.
  - Display disabled rows with `[disabled]` suffix or existing disabled-row styling.
  - Preserve current selected model marker even if disabled.

Where:
- `src/tui/controller/app/modals.rs` or current model picker builder.
- `src/tui/state/modal.rs` model picker row state if row type needs `enabled`/`disabled`.
- `src/tui/render/modals/*` model picker renderer.

Why:
- User can see disabled status before attempting selection.

Acceptance criteria:
- `/setmodel` picker lists disabled models and marks them.
- Current active model marker remains visible even when disabled.
- Disabled row can be highlighted but not selected.

Guardrails:
- Do not remove disabled models from picker.
- Do not auto-switch if current model is disabled.

Verification:
- Render/state test for disabled marker and current marker coexistence.

### Task 8.2 — Block disabled model selection
What:
- Modify model switch path:
  - Prefer a shared command/runtime helper for `/setmodel` validation if both shell and TUI use `/setmodel` selection. Observed shell path may be `src/commands/runtime.rs::switch_shell_model`; TUI path may be `MissionControlApp::select_model`.
  - In TUI direct/modal selection, check requested `provider/model` against effective disabled model set before persisting selection.
  - In shell `/setmodel`, either use same disabled helper and block disabled selection, or explicitly document/test shell `/setmodel` bypass if current product owner wants only TUI enforcement. Default plan: block shell `/setmodel` too because product says disabled models are blocked in `/setmodel` selection.
  - If disabled: reject with status/diagnostic `cannot select disabled model: provider/model`.
  - Do not persist active model setting on rejection.
  - CLI `--model` path remains unaffected; do not add disabled check to config load/CLI override path.

Where:
- Shared command runtime: `src/commands/runtime.rs::switch_shell_model` or adjacent model-switch helper if present.
- `src/tui/controller/app/submit.rs` direct `/setmodel` handling.
- `src/tui/controller/app/modals.rs` modal selection handler.
- `src/tui/controller/app/mod.rs::refresh_effective_disabled_settings` state source.
- `src/shell/mod.rs` only for wiring disabled settings into shell `/setmodel` if helper requires caller context.

Why:
- Disabled list must enforce `/setmodel` policy while preserving explicit CLI override contract.

Acceptance criteria:
- TUI `/setmodel provider/model` fails if disabled.
- Shell `/setmodel provider/model` fails if disabled, unless implementation documents and tests intentional bypass.
- Pressing Enter on disabled picker row fails and leaves modal/session model unchanged.
- Enabled selection still works and persists exactly as before.
- `--model provider/model` can still start with disabled model.

Guardrails:
- Do not block provider execution solely because current active model later becomes disabled.
- Do not change provider credentials/auth flow.
- Do not put disabled check in global config load path.

Verification:
- Tests for direct TUI `/setmodel` disabled rejection, shell `/setmodel` disabled rejection or documented bypass, modal disabled rejection, enabled success unchanged, CLI override unaffected if existing integration topology can cover it.

## Phase 9 — Shell and docs

### Task 9.1 — Classic shell diagnostic
What:
- If command registry exposes `/models` to classic shell, modify `src/shell/mod.rs` command handling:
  - Return `/models is only available in Mission Control TUI`.

Where:
- `src/shell/mod.rs::handle_builtin` or current shell built-in dispatcher.

Why:
- Prevents accidental provider prompt submission and avoids inventing shell toggle UX.

Acceptance criteria:
- Classic interactive `/models` prints clear TUI-only diagnostic.
- No settings write occurs from shell `/models`.

Guardrails:
- Do not add shell enable/disable management in this change.

Verification:
- Shell unit test near `/skills` or `/subagents` TUI-only cases.

### Task 9.2 — Update user docs
What:
- Update `README.md` and/or focused feature doc listing slash commands:
  - Add `/models` command.
  - Explain `/models` vs `/setmodel` split.
  - Document Global/Local scope, Tab, Enter, Esc.
  - Document disabled models marked and blocked in `/setmodel`.
  - Document CLI `--model` bypass.
  - Document `settings.json` field shape: `models.disabled` with canonical `provider/model` strings if exact schema lands that way.

Where:
- `README.md`
- Existing `docs/features/*` if slash commands/settings docs live there.

Why:
- Command and settings schema are user-visible.

Acceptance criteria:
- Docs match implemented command names and settings schema.
- Examples use placeholder model IDs only.
- Docs contain no credentials/account IDs/raw provider responses.

Guardrails:
- Do not mark PRD/ADR status from code-writing subagent.

Verification:
- `grep -n "/models\|models.disabled\|/setmodel" README.md docs/features/*`

## Phase 10 — Tests and final verification

### Task 10.1 — Focused test map
What:
Add/update tests across touched layers:
1. `src/config/settings.rs` / `src/config/mod.rs`
   - `SettingsListKind::Models` parse/write/scope/preserve tests.
   - Settings JSON schema generation test if schema snapshots/assertions cover `Settings` fields.
2. `src/commands/mod.rs`
   - Registry includes `/models`; unknown assertion updated.
3. `src/tui/input/submit_command.rs`
   - Mapping, idle guard, usage/arg behavior.
4. `src/tui/state/modal.rs`
   - Models modal open/close/loading/empty/move/toggle/scope row replacement.
5. `src/tui/input/modal.rs`
   - Tab, arrows, Enter, Esc, no fallthrough.
6. `src/tui/controller/app/modals.rs`
   - Open modal cached/loading, scope toggle, persist enable/disable.
7. `src/tui/controller/drain.rs`
   - `TuiEvent::ModelCatalog` populates open models modal.
8. `src/tui/render/modals/models.rs`
   - Render title/help/scope/loading/empty/enabled/disabled rows.
9. `/setmodel` tests
   - Disabled marker, disabled selection block, enabled selection unchanged, CLI override bypass if covered.
10. `src/shell/mod.rs`
   - TUI-only diagnostic if shell sees command.

Why:
- Covers every layer where `/models` can regress existing model selection.

Acceptance criteria:
- Every new branch has focused unit/controller coverage or explicit comment if current topology prevents it.
- Tests use temp settings roots and synthetic catalog entries.
- Tests require no network or credentials.

Guardrails:
- Do not add broad integration harness if module tests cover behavior.
- Do not use `#[allow(dead_code)]` to silence unused helpers.

Verification:
- Targeted tests first, then full suite.

### Task 10.2 — Required verification commands
Run after implementation:
```bash
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test --quiet
cargo run --bin magi-code -- --help
```
User requested `cargo test`; repo guidance prefers `cargo test --quiet` to avoid bounded-output broken pipe. If harness can handle full output, also run:
```bash
cargo test
```

### Task 10.3 — Dead-code and scope cleanup
What:
- Inspect diff for unused imports/helpers/exports.
- Remove stale tests asserting `/models` unknown.
- Confirm no new dependency and no unrelated refactor.

Where:
- `Cargo.toml`
- `src/commands/mod.rs`
- `src/config/settings.rs`
- `src/tui/**`
- `src/shell/mod.rs`
- `README.md` / docs.

Why:
- Keeps change surgical and prevents dead modal/action code.

Acceptance criteria:
- `cargo clippy -- -D warnings` clean.
- No unused public exports.
- No unrelated command/provider/session behavior changed.

Guardrails:
- Do not commit, branch, stash, or run destructive commands.

Verification:
```bash
git diff -- src README.md docs Cargo.toml
grep -R "ModelsModal\|ModelToggleRow\|SettingsListKind::Models\|/models" -n src README.md docs
```

## Implementation Ready Checklist
- [ ] Settings schema/helper support for `models.disabled` global/local scopes.
- [ ] `/models` command registered and autocomplete-visible.
- [ ] TUI submit mapping and idle guard added.
- [ ] Modal state rows/scope/loading behavior added.
- [ ] Controller open/scope/toggle persistence methods added.
- [ ] Catalog event repopulates open modal.
- [ ] Input key handling consumes Tab/arrows/Enter/Esc.
- [ ] Renderer displays title/scope/help/loading/empty/rows.
- [ ] `/setmodel` marks disabled and blocks disabled selection.
- [ ] Shell diagnostic added if applicable.
- [ ] README/features docs updated.
- [ ] Focused tests pass.
- [ ] Final verification commands pass.

## Risks / Mitigations
- Risk: `/models` blocks TUI during catalog fetch. Mitigation: reuse catalog worker + `TuiEvent::ModelCatalog`; test loading-to-populated path.
- Risk: disabled active model auto-switches unexpectedly. Mitigation: only block selection attempts; no auto-switch code; test current marker with disabled row.
- Risk: CLI override accidentally blocked. Mitigation: disabled check only in `/setmodel` TUI/controller path, not config load or CLI arg path.
- Risk: local/global settings drift from modal label. Mitigation: rows rebuilt from `disabled_names_for_modal_scope(SettingsListKind::Models)` on each scope switch and successful write.
- Risk: unknown disabled IDs lost. Mitigation: settings helper preserves unknown IDs and unknown fields; tests cover preservation.
