# src Maintainability Refactor Plan

## Objective

Refactor the highest-maintenance areas under `src/` in small, behavior-preserving phases. Each phase must be independently reviewable, verified, and stopped at a gate before the next phase begins.

## Scope

**In scope**
- Normalize TUI picker/modal viewport handling.
- Extract focused TUI support modules from `src/tui/mod.rs`.
- Split `MissionControlState` domains from `src/tui/state.rs` without serializing display state.
- Split `src/config/mod.rs` by responsibility while preserving existing public imports through re-export shims.
- Extract agent turn-loop helpers from `src/agent.rs` where current seams are still dense.

**Out of scope**
- User-facing feature changes.
- Async migration.
- Provider protocol changes.
- TUI layout redesign.
- Broad rewrites or dependency additions.
- PRD/ADR creation; this is refactor-only unless later work changes user-visible behavior or architecture promises.

## Evidence Snapshot

- **Observed:** `wc -l` reports `src/tui/mod.rs` 5,419 lines, `src/tui/state.rs` 5,444 lines, `src/tui/input.rs` 2,604 lines, `src/config/mod.rs` 2,330 lines, and `src/agent.rs` 3,579 lines.
- **Observed:** `src/tui/mod.rs` currently hardcodes `10` when opening the model picker, skills modal, and session modal, while `src/tui/input.rs` already has viewport types for sessions and skills and default modal viewport constants.
- **Observed:** `src/tui/mod.rs` currently owns TUI app lifecycle, event draining, autocomplete collection, session hydration, mouse handling, worker management, login/logout/model/session/skills command handling, and tests.
- **Observed:** `src/tui/state.rs` currently stores activity tree state, transcript state/cache, prompt/input state, modal/picker state, auth/model footer state, toast/selection state, primary-agent state, and reducers in one struct/module.
- **Observed:** `src/config/mod.rs` mixes path resolution, settings schema, hooks schema, auth records/credentials, effective config loading, custom provider re-exports, settings mutation, auth file I/O, and tests. `src/config/custom_provider_config.rs` already exists and should remain a precedent for responsibility split.
- **Observed:** `src/agent.rs` already has `src/agent/prompt.rs`, `src/agent/tool_continuation.rs`, and `src/agent/util.rs`; the main turn loop still owns request construction, context cache recording, stream callbacks, tool dispatch sequencing, sink events, hook diagnostics, and session persistence.

## Global Guardrails

- Preserve observable CLI/TUI/provider/session behavior unless a phase explicitly adds characterization tests proving unchanged semantics.
- Preserve public compatibility surface unless a phase names the export, proves it is unused outside the defining file, and updates tests.
- Keep runtime blocking/synchronous. Do not add async runtime dependencies.
- Move code mechanically before renaming or redesigning. No broad rewrites.
- Add or keep characterization tests before moving behavior.
- Do not leak API keys, OAuth tokens, auth codes, bearer headers, account ids, raw tool payloads, or secret-like test fixtures.
- Do not hide failures with broad `allow` attributes or panic shortcuts.
- Remove dead imports/exports after each phase; if deleting a file, verify no references remain with `rg`.
- Stop after each phase gate. Do not start next phase until reviewer accepts phase output.

## Phase 0 — Baseline and Characterization Inventory

### What
Establish clean baseline and identify existing tests that pin behavior before code movement.

### References
- `Cargo.toml`
- `tests/foundation.rs`
- `src/tui/mod.rs`
- `src/tui/state.rs`
- `src/tui/input.rs`
- `src/config/mod.rs`
- `src/agent.rs`

### Acceptance Criteria
- Baseline command results are recorded before implementation edits.
- Existing tests covering TUI input/state, config/auth precedence, and agent continuation are identified.
- Any failing baseline command is recorded as pre-existing and isolated before refactor work proceeds.
- No production code is changed in this phase unless adding characterization tests is explicitly needed because a target behavior is uncovered.

### Guardrails
- Do not refactor through a red baseline without documenting exact failing command and why it is unrelated.
- Do not modify user-facing docs for refactor-only work unless behavior changes are discovered.

### Verification
```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

### Stop / Review Gate
STOP after baseline. Reviewer confirms baseline status and approves Phase 1 only.

### Rollback / Risk Notes
No rollback expected if this phase only records command output. If characterization tests are added, revert only those tests if they encode incorrect current behavior.

---

## Phase 1 — Normalize TUI Picker and Modal Viewport Handling

### What
Remove duplicated/hardcoded viewport behavior for picker-like TUI components. Introduce one small shared viewport value or helper path for login, logout, model, sessions, and skills pickers/modals so open and navigation code uses real rendered viewport dimensions where available and a single default only where no layout exists yet.

Recommended sequence:
1. Add characterization tests for model picker, login/logout picker, skills modal, and session picker scroll/clamp behavior with visible rows smaller than 10.
2. Add a focused `PickerViewport` or equivalent helper in `src/tui/input.rs` or a new `src/tui/picker.rs` if it removes duplication cleanly.
3. Update `src/tui/state.rs` picker open/up/down methods to take the shared viewport helper or consistently typed visible row value.
4. Update `src/tui/mod.rs` so opening model/session/skills/login/logout uses current rendered modal list area where available, and a single named fallback constant where not.
5. Remove dead viewport constants or unused wrapper types after references are migrated.

### References
- `src/tui/input.rs`
  - `SessionsModalViewport`
  - `SkillsModalViewport`
  - `KeyViewports`
  - default modal viewport constants
- `src/tui/state.rs`
  - `clamp_picker_window`
  - `LoginPickerState::clamp`
  - `ModelPickerState::clamp`
  - `SessionPickerState::clamp`
  - `SkillsModalState::clamp`
  - `open_model_picker`, `open_session_picker`, `open_skills_modal`
- `src/tui/mod.rs`
  - `drain_tui_events`
  - `MissionControlApp::open_skills_modal`
  - `MissionControlApp::open_sessions_modal`
  - rendered viewport construction inside `MissionControlApp::run`
- `src/tui/render.rs`
  - modal list area helpers used by input viewport creation

### Acceptance Criteria
- No hardcoded bare `10` remains for model/session/skills/login/logout picker visible rows; any fallback is a named constant with tests.
- Sessions and skills continue to use actual modal list viewport during keyboard navigation.
- Model/login/logout picker opening and navigation use the same viewport policy as other pickers.
- Existing picker selection and scroll behavior is unchanged except for dynamic viewport sizing where tests prove the intended current layout-driven behavior.
- No TUI state is persisted to sessions or provider payloads.

### Guardrails
- Do not redesign modal layout or visual styling.
- Do not change command semantics for `/model`, `/login`, `/logout`, `/sessions`, or `/skills`.
- Do not make TUI assumptions affect print or interactive shell mode.

### Verification
```sh
cargo fmt --check
cargo test tui::input::tests
cargo test tui::state::tests
cargo test tui::tests
cargo test
cargo clippy -- -D warnings
```

### Stop / Review Gate
STOP after Phase 1. Reviewer checks diff is viewport-only plus characterization coverage. Do not start TUI module extraction until accepted.

### Rollback / Risk Notes
Rollback by reverting viewport helper and call-site changes. Highest risk is off-by-one scroll behavior in small terminals; tests must cover fewer visible rows than selected index.

---

## Phase 2 — Extract Focused TUI Support Modules from `src/tui/mod.rs`

### What
Mechanically split non-core helpers out of the `src/tui/mod.rs` monolith while keeping `run_tui` and `MissionControlApp` behavior unchanged.

Recommended extraction order:
1. Move autocomplete candidate builders to `src/tui/autocomplete_sources.rs` or extend existing `src/tui/autocomplete.rs` if ownership stays clear.
2. Move session history hydration helpers to `src/tui/session_history.rs`.
3. Move session picker row/switch/new-session helpers to `src/tui/session_commands.rs`.
4. Move mouse handling helpers to `src/tui/mouse.rs`.
5. Move worker lifecycle helpers only if that creates a clear seam; otherwise leave worker lifecycle with `MissionControlApp` until Phase 3.

### References
- Primary: `src/tui/mod.rs`
  - `tui_autocomplete_candidates`
  - `tui_skill_autocomplete_candidates`
  - `refresh_skill_autocomplete_candidates`
  - `tui_file_autocomplete_candidates*`
  - `session_picker_rows`
  - `execute_switch_session_command`
  - `hydrate_session_history`
  - `flush_pending_assistant_history`
  - `handle_mouse_event`
  - `apply_copy_request`
- Existing modules:
  - `src/tui/autocomplete.rs`
  - `src/tui/selection.rs`
  - `src/tui/transcript.rs`
  - `src/tui/clipboard.rs`

### Acceptance Criteria
- `src/tui/mod.rs` loses unrelated helper blocks but keeps public behavior and `run_tui` entrypoint unchanged.
- Extracted helpers remain `pub(crate)` only where cross-module access requires it.
- Tests move with their extracted helpers or remain in `mod.rs` only when they test `MissionControlApp` integration.
- File autocomplete limits, gitignore behavior, session hydration event ordering, and mouse selection/copy behavior remain unchanged.

### Guardrails
- Move code first. Do not rename logic, alter limits, or combine with state-domain split.
- Do not increase channel capacity or change critical/best-effort event behavior.
- Do not touch provider or session persistence semantics beyond imports needed for moved helpers.

### Verification
```sh
cargo fmt --check
cargo check
cargo test tui::tests
cargo test tui::autocomplete::tests
cargo test tui::selection::tests
cargo test
cargo clippy -- -D warnings
```

### Stop / Review Gate
STOP after Phase 2. Reviewer confirms extraction is mechanical and module seams are coherent. Do not start `MissionControlState` split until accepted.

### Rollback / Risk Notes
Rollback by moving helper code back into `src/tui/mod.rs` and restoring module declarations/imports. Main risk is changed visibility causing accidental wider API; check no unnecessary `pub` exports remain.

---

## Phase 3 — Split `MissionControlState` Domains from `src/tui/state.rs`

### What
Split state structs and reducers into domain modules while keeping `MissionControlState` as the integration struct used by render/input code.

Recommended extraction order:
1. Move picker/modal structs and clamp helpers into `src/tui/state/pickers.rs` or `src/tui/pickers.rs`.
2. Move activity tree structs/reducers into `src/tui/state/activity.rs`, avoiding conflict with existing `src/tui/activity.rs` by choosing a clear name such as `activity_state.rs` if using flat files.
3. Move transcript/cache reducers into `src/tui/state/transcript_state.rs`.
4. Move prompt/autocomplete/selection/toast state helpers only after tests pass for the earlier splits.
5. Keep `MissionControlState` in `src/tui/state.rs` or convert to `src/tui/state/mod.rs` with re-exports, whichever produces smaller import churn.

### References
- Primary: `src/tui/state.rs`
  - `MissionControlState`
  - picker structs: `LoginPickerState`, `ModelPickerState`, `SessionPickerState`, `SkillsModalState`
  - activity structs: `ActivityNode`, `ActiveToolTranscript`, `ActiveSubagentTranscript`
  - transcript/cache helpers
  - reducers: `apply_output_event`, `apply_activity_event`, modal open/close/up/down functions
- Call sites:
  - `src/tui/input.rs`
  - `src/tui/render.rs`
  - `src/tui/render_activity.rs`
  - `src/tui/render_transcript.rs`
  - `src/tui/mod.rs`

### Acceptance Criteria
- `MissionControlState` remains the single display-state object passed through input/render/app code.
- Extracted domain types are re-exported only where existing call sites require them.
- No TUI focus/layout/render state is serialized into JSONL sessions or provider messages.
- Existing reducer tests pass after moving with minimal import changes.
- `src/tui/state.rs` or `src/tui/state/mod.rs` becomes an integration layer rather than another monolith.

### Guardrails
- Do not redesign the reducer model.
- Do not make render modules mutate state beyond existing behavior.
- Do not mix this phase with command execution, provider, or session changes.

### Verification
```sh
cargo fmt --check
cargo check
cargo test tui::state::tests
cargo test tui::input::tests
cargo test tui::render_transcript::tests
cargo test tui::render_activity::tests
cargo test
cargo clippy -- -D warnings
```

### Stop / Review Gate
STOP after Phase 3. Reviewer checks no state is persisted and split improves ownership. Do not start config split until accepted.

### Rollback / Risk Notes
Rollback by restoring `src/tui/state.rs` and imports. Main risk is circular module dependencies; prefer small data-only modules and keep integration methods near `MissionControlState` until a clean dependency direction is proven.

---

## Phase 4 — Split Config by Responsibility with Re-export Shims

### What
Split `src/config/mod.rs` into focused modules while preserving existing public imports through `src/config/mod.rs` re-exports.

Recommended extraction order:
1. Move path resolution to `src/config/paths.rs`.
2. Move settings schema and settings read/write/update helpers to `src/config/settings.rs`.
3. Move auth records, credentials, auth state, and auth file I/O to `src/config/auth.rs`.
4. Move hook settings schema to `src/config/hooks.rs`.
5. Keep custom provider logic in existing `src/config/custom_provider_config.rs` and expose through `mod.rs` as today.
6. Move tests with the modules they primarily cover; keep integration-style config precedence tests where `EffectiveConfig` lives.

### References
- Primary: `src/config/mod.rs`
  - `McPaths`
  - `Settings`
  - `HookSettings`, `HookDefinition`, `HookPayloadMode`, `HookFailurePolicy`
  - `Auth`, `AuthProviderRecord`, `ProviderCredential`, `AuthState`
  - `CliConfigOverrides`, `EffectiveConfig`
  - `read_settings`, `write_settings`, `read_auth`, `write_auth`
  - `set_skill_disabled`, `set_selected_primary_agent`, `set_thinking_level`
  - `load_context_budget`
- Existing split precedent:
  - `src/config/custom_provider_config.rs`
- Call sites:
  - `src/cli/mod.rs`
  - `src/login.rs`
  - `src/model_catalog.rs`
  - `src/providers/openai.rs`
  - `src/shell.rs`
  - `src/tui/mod.rs`
  - `tests/foundation.rs`

### Acceptance Criteria
- Existing imports from `crate::config::*` continue to compile unless intentionally narrowed with proof and tests.
- `EffectiveConfig::load`, `require_auth`, `auth_state`, and provider precedence behavior remain unchanged.
- Settings writes still preserve unknown top-level fields.
- Auth debug output still redacts secret material.
- `openai-codex` still ignores `OPENAI_API_KEY`, `MC_API_KEY`, and `--api-key` readiness.
- No real credentials appear in tests, fixtures, docs, or diagnostics.

### Guardrails
- Do not change auth precedence, provider readiness rules, or custom-provider fallback behavior.
- Do not move `OPENAI_API_KEY` compatibility into Codex paths.
- Do not convert recoverable config diagnostics into panics.

### Verification
```sh
cargo fmt --check
cargo check
cargo test config::tests
cargo test config_precedence_cli_over_env_over_files
cargo test openai_env_and_legacy_api_keys_do_not_create_builtin_auth
cargo test legacy_flat_api_key_is_openai_compatibility_only
cargo test openai_codex_resolves_oauth_and_ignores_openai_api_key_env
cargo test
cargo clippy -- -D warnings
```

### Stop / Review Gate
STOP after Phase 4. Reviewer confirms public compatibility and auth isolation. Do not start agent loop split until accepted.

### Rollback / Risk Notes
Rollback by restoring `src/config/mod.rs` and removing new config module files. Main risk is re-export churn breaking downstream imports; mitigate with `cargo check`, `tests/foundation.rs`, and targeted config tests.

---

## Phase 5 — Extract Agent Turn-Loop State Helpers

### What
Reduce `src/agent.rs` loop complexity by extracting private helper types/functions around turn state, sink emission, and context cache without changing provider continuation semantics.

Recommended sequence:
1. Add or confirm tests for stream-to-tool-to-continuation event ordering, sink failure stopping behavior, duplicate tool-call suppression, conflicting duplicate IDs, context cache status, and cancellation paths.
2. Extract a private `AgentTurnState` or equivalent that owns `current_turn_items`, `current_request_tool_results`, assistant replay buffers, seen tool calls, and iteration count.
3. Extract sink event helpers that preserve exact ordering for `ToolStarted`, `ActivityEvent::Started`, `ActivityEvent::Finished`, `ToolResult`, and `AssistantComplete`.
4. Move context cache recording to `src/agent/context_cache.rs` only if it removes dependencies cleanly; otherwise keep function private in `agent.rs`.
5. Leave `run_print_with_tools_streaming_output_inner` as orchestration glue that reads linearly: build request, stream provider, process tool calls, continue or complete.

### References
- Primary: `src/agent.rs`
  - `AgentSession::run_print_with_tools_streaming_output_inner`
  - `record_context_cache`
  - `execute_tool_call`
  - `append_tool_call_event`
  - `emit_hook_diagnostics`
- Existing helper modules:
  - `src/agent/prompt.rs`
  - `src/agent/tool_continuation.rs`
  - `src/agent/util.rs`
- Tests in `src/agent.rs`
  - cancellation tests
  - hook tests
  - context cache tests
  - tool continuation tests

### Acceptance Criteria
- Provider request sequence and continuation payload order remain unchanged.
- Duplicate tool-call fingerprinting still happens before session persistence, activity emission, and dispatch.
- Sink failures still stop before unintended provider continuation or tool dispatch.
- Context cache events still distinguish hit, miss/write, read error, and write error with safe metadata only.
- No static max tool-loop cap is introduced.
- Remaining clones in the loop have obvious ownership reasons or are reduced without lifetime-heavy abstractions.

### Guardrails
- Do not change provider APIs, stream parsing, or tool runtime dispatch.
- Do not move to async.
- Do not log raw tool args/results in errors or diagnostics.
- Do not make tests depend on wall-clock timing.

### Verification
```sh
cargo fmt --check
cargo check
cargo test agent::tests
cargo test agent::tool_continuation::tests
cargo test
cargo clippy -- -D warnings
```

### Stop / Review Gate
STOP after Phase 5. Reviewer confirms loop is clearer and behavior-preserving. Do not start final cleanup until accepted.

### Rollback / Risk Notes
Rollback by inlining helper state back into `src/agent.rs`. Main risk is subtle event-order regression; targeted tests must assert ordering before extraction.

---

## Phase 6 — Final Hygiene and Compatibility Audit

### What
Run full cleanup after phased extractions. Remove dead imports, unused exports, stale helper files, and broad visibility introduced during refactor.

### References
- `src/lib.rs`
- `src/tui/**`
- `src/config/**`
- `src/agent.rs`
- `src/agent/**`
- `tests/foundation.rs`
- `README.md` only if any user-visible command/output changed unexpectedly

### Acceptance Criteria
- No dead imports, dead helper modules, or unnecessary `pub`/`pub(crate)` exports remain.
- Public crate exports in `src/lib.rs` are unchanged unless backed by tests and explicitly reviewed.
- Generated behavior promises in README and docs still match source.
- Full verification is green.
- Each phase has recorded command evidence and review gate approval.

### Guardrails
- Do not opportunistically refactor unrelated modules.
- Do not update PRD/ADR/README for internal-only changes unless verification shows user-visible behavior changed.
- Do not delete files without `rg` reference checks.

### Verification
```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
rg "TODO|HACK|allow\(|dead_code" src tests
```

### Stop / Review Gate
STOP after Phase 6. Reviewer confirms maintainability refactor complete and no next phase is implied.

### Rollback / Risk Notes
Rollback individual cleanup commits only. Main risk is removing compatibility exports that external users rely on; require import evidence before removal.

---

## Recommended First Phase

Start with **Phase 0**, then **Phase 1**. Phase 1 is first implementation work because picker viewport normalization is the smallest behavior-preserving slice, has concrete evidence, and lowers risk before larger TUI module movement.

## Key Assumptions

- Prior audit findings are accepted as scope input, but implementation must still verify current code before each phase.
- Refactor commits will be reviewed one phase at a time.
- Existing tests are allowed to move with modules during mechanical extraction.
- New module names may be adjusted during implementation if they reduce import churn while preserving phase intent.

## Open Risks / Unknowns

- **Observed:** Some recommended agent/config audit work is already partially implemented (`src/agent/tool_continuation.rs`, `AuthState`, `src/config/custom_provider_config.rs`). Phase work must avoid redoing completed seams and should refine only remaining dense areas.
- **Inferred:** TUI extraction may expose hidden coupling between render, input, and state modules. Keep early splits data-only to avoid circular dependencies.
- **Unknown:** Current full baseline status until Phase 0 verification runs.
- **Unknown:** Exact test names that should be added for Phase 1 viewport behavior until existing test coverage is inspected immediately before implementation.
