# Persist Selected Primary Agent Settings Plan

## Objective

Implement PRD-0028 and ADR-0019 by persisting the selected Mission Control primary-agent profile id in `~/.mc/settings.json`, restoring it after primary-agent profile discovery on TUI startup, and saving TUI selection changes immediately. Store only the id or `null`/absence; never store prompt bodies, credentials, auth metadata, subagent identities, or TUI layout/focus/render state.

## Source Requirements

- Product scope: `docs/prd/0028-persist-selected-primary-agent.md`
- Architecture decision: `docs/adr/0019-persist-selected-primary-agent-in-settings-json.md`
- Config/settings persistence: `src/config/mod.rs`, `src/persistence.rs`
- Primary-agent discovery/validation: `src/primary_agents.rs`
- TUI state/input/startup/run path: `src/tui/state.rs`, `src/tui/input.rs`, `src/tui/mod.rs`
- Prompt append path and isolation tests: `src/agent_runner.rs`, `src/subagents/mod.rs`
- User docs and integration coverage: `README.md`, `tests/foundation.rs` if module tests are insufficient

## Observed Current State

- `Settings` in `src/config/mod.rs` has provider/model/color/context/tools/custom-provider/disabled-skills fields, with `read_settings`, `write_settings`, and `update_settings_preserving_unknown_top_level_fields` using atomic writes.
- Primary-agent ids are validated in `src/primary_agents.rs::validate_primary_agent_id`; discovered profiles are keyed by id in a deterministic `BTreeMap`.
- TUI startup discovers profiles in `MissionControlApp::run`, calls `MissionControlState::set_primary_agents(...)`, and currently resets `selected_primary_agent` to `None`.
- `Shift-Tab` maps to `TuiAction::CyclePrimaryAgent`, and `handle_action` currently calls `state.cycle_primary_agent()` without persistence.
- Provider prompt inclusion already flows through `ui_state.selected_primary_agent_profile()` into `ProviderRunOptions::selected_primary_agent`; subagent prompt isolation already has regression coverage.
- README currently says Mission Control starts with `Agent: None` and that `Shift-Tab` cycles discovered profiles.

## Implementation Decisions

1. Use JSON key `selected_primary_agent` with `Option<String>` in `Settings`; absent or `null` means no selected primary agent.
2. Add config helpers that preserve unknown top-level settings when updating this key, mirroring disabled-skills/custom-provider behavior.
3. Validate persisted ids with `validate_primary_agent_id` and resolve only against discovered valid profiles; invalid/missing values fall back to `None` with a sanitized diagnostic and need not be auto-cleared.
4. Keep selection state in TUI display state as the current `Option<usize>` index, but add id-based set/get helpers so persistence does not depend on profile ordering.
5. Persist every successful TUI cycle, including returning to `None`, before process exit is required. On write failure, revert or report clearly without corrupting settings.

## Task 1 — Extend Settings Schema and Persistence Helpers

### What
Add an optional selected-primary-agent id field and update helpers that read/write it while preserving unrelated settings and unknown top-level fields.

### References
- `src/config/mod.rs::Settings`
- `src/config/mod.rs::read_settings`, `write_settings`, `update_settings_preserving_unknown_top_level_fields`
- `src/primary_agents.rs::validate_primary_agent_id`
- Existing config tests near `disabled_skill_settings_default_and_preserve_unknown_fields`

### Acceptance Criteria
- `Settings` has `selected_primary_agent: Option<String>` with `#[serde(default, skip_serializing_if = "Option::is_none")]`.
- Absent and `null` settings deserialize as `None`.
- A valid id serializes as a string under `selected_primary_agent`.
- A helper such as `set_selected_primary_agent(paths, Option<&str>)` validates non-`None` ids, writes `null` or removes the key for `None` according to the chosen representation, preserves unrelated and unknown fields, and uses `atomic_write` through the existing settings update path.
- Tests prove prompt bodies, auth fields, OAuth account ids, and credential-like values are not introduced by the helper.

### Guardrails
- Do not store profile `name`, `description`, `path`, `prompt`, subagent profile ids, auth fields, credentials, or TUI layout/focus/render state.
- Do not route settings writes through non-atomic `fs::write` except test fixture setup.
- Do not break existing settings files with unknown top-level keys.

### Verification
- `cargo test config::` or exact new tests for absent/null/default, valid write, none write, id validation, and unknown-field preservation.

## Task 2 — Resolve Persisted Selection After Profile Discovery

### What
Add a small resolver that turns the optional settings id plus discovered profile map into an effective TUI selection and diagnostics.

### References
- `src/primary_agents.rs::{PrimaryAgentProfileDiscovery, validate_primary_agent_id}`
- `src/tui/mod.rs::record_primary_agent_startup_diagnostics`
- `src/tui/state.rs::set_primary_agents`

### Acceptance Criteria
- Resolver accepts absent/`None` as effective `None` with no warning.
- Resolver accepts a valid discovered id and returns that id/index for startup selection.
- Resolver rejects malformed ids and unknown/unavailable ids, returns effective `None`, and emits a sanitized actionable diagnostic.
- Diagnostics include at most the id label/reason and never profile bodies, file contents, credentials, auth metadata, or secret-like values.

### Guardrails
- Do not change primary-agent profile discovery format, precedence, ordering, or file validation rules.
- Do not remove invalid persisted values automatically unless the user later changes selection.
- Do not make invalid persisted selection fatal.

### Verification
- Unit tests for absent setting, valid restore, malformed id fallback, unknown id fallback, and sanitized diagnostic content.

## Task 3 — Initialize TUI Selection From Settings

### What
Wire startup restore into `MissionControlApp::run` after profile discovery and before first draw.

### References
- `src/tui/mod.rs::MissionControlApp::run`
- `src/tui/state.rs::MissionControlState::set_primary_agents`
- `src/tui/render_prompt.rs` or current prompt-border display if tests need the visible `Agent: ...` label

### Acceptance Criteria
- TUI startup reads `settings.json` once through `config::read_settings(&self.config.paths)`.
- After `state.set_primary_agents(...)`, the restored id selects the matching entry; missing/invalid settings leave `Agent: None`.
- Existing profile diagnostics and invalid persisted-selection diagnostics both surface without overwriting each other silently.
- The first provider run and `/system-prompt` use the restored `selected_primary_agent_profile()`.

### Guardrails
- Do not make print mode or classic interactive shell depend on TUI primary-agent settings unless separately requested.
- Do not serialize the selected index or any TUI state into sessions/provider payloads.
- Do not require provider auth/model readiness to restore the setting.

### Verification
- TUI-focused tests for restored valid id and invalid fallback. If direct `MissionControlApp::run` testing is impractical, test extracted startup helper plus `MissionControlState` selection behavior.

## Task 4 — Persist TUI Selection Changes

### What
Persist `Shift-Tab` primary-agent cycling changes immediately from the TUI input/action path.

### References
- `src/tui/input.rs::handle_action` for `TuiAction::CyclePrimaryAgent`
- `src/tui/mod.rs` event loop branch handling `InputAction::None`
- `src/tui/state.rs::cycle_primary_agent`, new selected-id helper
- `src/config/mod.rs::set_selected_primary_agent`

### Acceptance Criteria
- Cycling from `None` to a profile writes that profile id to `settings.json`.
- Cycling through profiles writes each selected id.
- Cycling back to `None` records a no-selection state (`null` or absent per Task 1 decision) and next launch restores `None`.
- Write failures produce a visible sanitized status/error and do not claim persistence succeeded.
- Existing cycling behavior, status preservation expectations, modal input ownership, and prompt submission behavior remain unchanged.

### Guardrails
- Do not persist on every render/tick; persist only when selection changes.
- Do not store numeric indices; ids are stable, ordering is not.
- Do not write settings while a modal owns `Shift-Tab` and cycling is suppressed.

### Verification
- Unit tests for input/action path or extracted persistence handler covering profile selection, `None`, write failure, and modal suppression.

## Task 5 — Preserve Prompt Isolation and Main-Prompt Behavior

### What
Ensure restored selections feed only the existing main assistant prompt append path and never subagent identity prompts.

### References
- `src/agent_runner.rs::append_primary_agent_to_main_prompt`, `ProviderRunOptions::selected_primary_agent`
- `src/subagents/mod.rs` existing `selected_primary_agent_is_excluded_from_subagent_identity_child_prompt`
- `src/tui/mod.rs` provider-run construction

### Acceptance Criteria
- A restored valid primary-agent id causes main provider prompt construction to include that profile body.
- Subagent prompts remain unaffected unless selected through existing subagent identity mechanisms.
- No new public exports are introduced unless a real external import/test need exists.

### Guardrails
- Do not alter prompt append text format or subagent isolation semantics.
- Do not persist prompt bodies in `settings.json`, sessions, diagnostics, or tests.

### Verification
- Keep/update existing agent-runner and subagent isolation tests; add a restore-path regression if coverage does not connect settings restore to selected profile used for provider runs.

## Task 6 — Update README User Contract

### What
Document the new non-secret setting and updated Mission Control startup/cycling behavior.

### References
- `README.md` settings table/example around `~/.mc/settings.json`
- Primary-agent profile section around `Shift-Tab` behavior
- Settings/env/auth classification table

### Acceptance Criteria
- Example settings includes or notes `selected_primary_agent` without implying it is required.
- Primary-agent docs say Mission Control restores a valid saved id, otherwise starts with `Agent: None` and warns diagnostically.
- Docs state `Shift-Tab` persists the selected id or no-selection state.
- Security note explicitly says only the id is stored; profile bodies, credentials, OAuth tokens, account ids, and auth metadata do not belong in settings.

### Guardrails
- Do not document an `mc` Cargo binary.
- Do not promise per-project/per-session preferences or classic shell/print-mode primary-agent persistence.
- Do not include real secrets or local prompt bodies in examples.

### Verification
- Manual README readback and `rg "selected_primary_agent|primary-agent|settings.json" README.md`.

## Task 7 — Final Verification

### What
Run focused tests during implementation, then repository-standard verification.

### Acceptance Criteria
- Focused settings, primary-agent restore, TUI selection persistence, prompt isolation, and README checks pass.
- `cargo fmt --check` passes.
- Relevant targeted tests pass; run full `cargo test` if targeted coverage is incomplete or changes cross module boundaries broadly.

### Verification Commands

```sh
cargo fmt --check
cargo test config::
cargo test primary_agent
cargo test tui::input
cargo test tui::state
cargo test subagents::selected_primary_agent_is_excluded_from_subagent_identity_child_prompt
cargo test
```

If private module filters do not match, run exact new test names or fall back to `cargo test selected_primary_agent` plus full `cargo test`.

## Risks and Mitigations

- **Risk:** settings helper drops unknown fields. **Mitigation:** build on `update_settings_preserving_unknown_top_level_fields` and add regression tests.
- **Risk:** persisted index becomes stale after profile reorder. **Mitigation:** store only ids and resolve after discovery.
- **Risk:** diagnostics leak profile bodies or secrets. **Mitigation:** reuse/scope sanitized diagnostic helpers and test against secret-like strings.
- **Risk:** TUI selection changes are display-only and not saved. **Mitigation:** route persistence at the actual cycle action boundary, not render time.
- **Risk:** prompt isolation regresses. **Mitigation:** keep restored selection feeding only `ProviderRunOptions::selected_primary_agent` and retain subagent isolation tests.

## Out of Scope

- Per-project, per-session, repository-local, or print/classic-shell primary-agent preferences.
- Profile create/edit/delete UI.
- Persisting profile bodies, prompt metadata beyond id, provider/auth state, subagent identities, or TUI focus/layout/render state.
- Changing primary-agent discovery, prompt append format, or subagent isolation semantics.
