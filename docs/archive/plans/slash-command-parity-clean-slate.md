# Slash-Command Parity Clean Slate Implementation Plan

## Objective

Implement PRD-0013 by reducing slash commands to the cross-surface parity set: `/new` and `/quit` only. Remove slash-command-specific dead code, docs, and tests for `/model`, `/login`, `/logout`, `/session`, `/resume`, and `/skill:<name>` while preserving the underlying non-slash-command model/auth/session/skill systems.

## Context and Constraints

- Source requirement: `docs/prd/0013-slash-command-parity-clean-slate.md`.
- Keep production changes minimal and local to command dispatch, TUI command presentation, docs, and affected tests.
- Do not remove non-command capabilities in `src/config/*`, `src/cli/*`, `src/sessions/*`, `src/skills/*`, or agent prompt skill loading.
- Do remove or rewrite helpers and diagnostic strings that exist only for removed slash commands, including `/login <api-key>` guidance in non-user-facing config helpers if it is no longer reachable through a slash command.
- Do not add compatibility shims for removed slash commands. They should use the normal unknown-command path.
- Verification target after implementation: `cargo fmt --check` and `cargo test`.

## Task 1 — Shrink the command registry to the parity set

### What

Update the slash-command registry so it exposes exactly two built-in commands: `/new` and `/quit`. Stop registering skill-backed slash commands.

### References

- `src/commands/mod.rs`
  - `BuiltInCommand`
  - `BuiltInCommand::ALL`
  - `BuiltInCommand::name`
  - `BuiltInCommand::description`
  - `CommandKind`
  - `CommandRegistry::mvp`
  - `slash_command_registry_contains_mvp_and_skill_commands` test
- Callers of `CommandRegistry::mvp` and related function signatures found in:
  - `src/cli/mod.rs`
  - `src/shell.rs`
  - `src/tui/mod.rs`

### Implementation notes

- Remove `Model`, `Login`, `Logout`, `Session`, and `Resume` from `BuiltInCommand`.
- Change `BuiltInCommand::ALL` from seven entries to `[New, Quit]`.
- Remove name/description match arms for removed variants.
- Remove `CommandKind::Skill { skill_name: String }` if no longer used after registry and shell cleanup.
- Change `CommandRegistry::mvp` so its `skills` parameter is no longer used for registration. Prefer removing the parameter entirely if caller churn is small; otherwise rename it to `_skills` only as a temporary compile-clean bridge.
- If the `skills` parameter is removed from `CommandRegistry::mvp`, update shell/CLI/TUI call sites and tests so they no longer construct or thread skill maps purely for command registration.
- Remove the now-unused `use crate::skills::Skill;` if the registry no longer stores skill commands.
- Rename/update the registry unit test to assert:
  - `registry.list()` contains exactly `new` and `quit`.
  - `registry.get("/new")` and `registry.get("/quit")` return built-ins.
  - `registry.get("/model")`, `registry.get("/login")`, `registry.get("/logout")`, `registry.get("/session")`, `registry.get("/resume")`, and `registry.get("/skill:review")` return `None`, even when a discovered skill exists.

### Acceptance criteria

- The registry list has length 2.
- `/new` and `/quit` are the only registered commands.
- Discovered skills do not create `/skill:<name>` command entries.
- No public command enum variants or command kinds remain solely for removed slash commands.

### Guardrails

- Do not delete skill discovery/loading modules or structs.
- Do not change CLI/config/session behavior outside the slash-command registry surface.
- Do not replace this with a new shared command architecture; PRD-0013 is a clean-slate reduction.

### Verification

- Focused during implementation: `cargo test commands`
- Final: `cargo test`

## Task 2 — Remove classic shell dispatch and handlers for removed slash commands

### What

Update the classic shell so `/new` creates/switches sessions, `/quit` exits, normal prompts still route to the provider, and all removed slash commands follow `UnknownCommand`.

### References

- `src/shell.rs`
  - imports from `crate::config`
  - `ShellAction`
  - `handle_line`
  - `run_repl_with_line_reader`
  - `handle_builtin`
  - `write_model_setting`
  - tests beginning around `line_handler_recognizes_mvp_slash_commands_with_args`

### Implementation notes

- Remove `ShellAction::Skill(String)`.
- Remove the `skills: &SkillDiscovery` parameter from `run_repl`, `run_tty_repl`, and `run_repl_with_line_reader` if it was only needed by `ShellAction::Skill`; update all callers/tests accordingly. If another non-slash path still needs it, keep that path and document the remaining producer.
- In `handle_line`, keep:
  - empty input => `ShellAction::Empty`
  - `/quit` => `ShellAction::Quit`
  - registered built-ins such as `/new` => `ShellAction::BuiltIn { ... }`
  - unknown slash commands => `ShellAction::UnknownCommand(...)`
  - non-slash input => `ShellAction::Prompt(...)`
- Remove the `CommandKind::Skill` branch from shell dispatch.
- Remove the `ShellAction::Skill` handling block from `run_repl_with_line_reader`.
- Audit `ShellState::pending_skill_context` and `take_skill_context`: if slash `/skill:<name>` injection was the only producer, remove the field and method, and replace reads with `None` or with an existing non-slash skill-context source. If a non-slash producer exists, keep the field only with that producer covered by tests.
- Reduce `handle_builtin` to only `BuiltInCommand::New` and `BuiltInCommand::Quit`. `/quit` normally exits before this function, but the match can keep the existing `Quit => "bye"` arm for exhaustiveness and tests.
- Delete `write_model_setting` if it becomes unused after `/model` removal.
- Remove now-unused imports: `clear_provider_auth`, `read_settings`, `write_provider_api_key`, `write_settings`, `ProviderCredential`, `validate_session_id`, `SkillDiscovery`, and any test-only auth/config/skill imports that only supported removed slash commands.
- Inspect `src/config/mod.rs` after removing the shell `/login` arm:
  - If `write_provider_api_key` becomes dead, remove it and its slash-specific error string.
  - If another non-slash auth path still calls it, rewrite the diagnostic so it does not mention `/login <api-key>` and instead points to non-slash auth setup (`--api-key`, environment variables, or provider-keyed auth in `~/.mc/auth.json`).
  - Preserve `read_auth`, `write_auth`, provider credential resolution, and auth validation behavior.
- Update tests:
  - Replace `line_handler_recognizes_mvp_slash_commands_with_args` with a parity-focused test covering `/quit`, `/new`, `/model gpt-next`, `/skill:review`, `/missing`, and normal prompt text.
  - Replace `builtins_update_state_and_reject_missing_resume` with a `/new`-only state test.
  - Delete tests dedicated to slash `/model`, `/login`, `/logout`, `/resume`, and `/skill:<name>` behavior:
    - `model_and_auth_builtins_persist_existing_config_files`
    - `login_status_reports_codex_oauth_as_configured`
    - `logout_preserves_unrelated_provider_auth_and_codex_account_id`
    - `repl_login_and_logout_update_config_seen_by_next_prompt`
    - `repl_loads_skill_context_for_next_prompt`
  - Add/keep REPL coverage that `/model` and `/skill:review` produce `unknown command: ...`, are recorded as diagnostics when a session is active, and are not sent to `on_prompt`.

### Acceptance criteria

- Classic shell supports only `/new` and `/quit` as slash commands.
- Removed slash commands are not sent as prompts and return `unknown command: /...`.
- `/new` still creates and activates a new session.
- `/quit`, EOF, Ctrl-C handling, prompt routing, and streaming output tests continue to pass.

### Guardrails

- Do not delete provider auth/settings/session APIs just because their slash handlers are removed.
- Do not make unknown slash commands fall through to provider prompts.
- Do not remove prompt-level skill support outside the deleted slash-command route unless source inspection proves the field/method is dead.
- Do not leave slash-specific guidance such as `pass /login <api-key>` or `/login <api-key> is supported...` in retained non-slash config/auth code.

### Verification

- Focused during implementation: `cargo test shell`
- Final: `cargo test`

## Task 3 — Simplify TUI autocomplete/help to the same two-command set

### What

Ensure Mission Control presents only `/new` and `/quit` in autocomplete and help, and no longer describes removed classic-shell commands as future TUI work.

### References

- `src/tui/mod.rs`
  - `tui_autocomplete_candidates`
  - `execute_new_session_command`
  - TUI tests around `tui_autocomplete_candidates`
- `src/tui/keybindings.rs`
  - `default_keybindings` or related help text strings containing future-work text
- `src/tui/input.rs`
  - `help_text_is_generated_from_keymap`
  - autocomplete tests using `/model`, `/login`, `/logout` fixtures
- `src/tui/render.rs`
  - tests currently asserting `/model` and `/login` render in autocomplete
- `src/tui/render_prompt.rs`
  - prompt title includes `/quit`
- `src/tui/state.rs`
  - autocomplete state tests using `/model café`
- Cross-cutting string cleanup in source/tests:
  - stale `/login <api-key>` guidance
  - stale `/skill:<name>`/`/skill:review` positive-flow text

### Implementation notes

- Keep `tui_autocomplete_candidates` behavior aligned with the reduced registry. After Task 1 the filter for `BuiltInCommand::New | BuiltInCommand::Quit` may become redundant but is safe to keep.
- Remove the help line: `Classic-shell slash commands such as /model, /login, /resume, and /skill:<name> are future work in TUI mode.`
- Update TUI autocomplete test fixtures to use `new` and `quit` instead of `model`, `login`, and `logout` where the test is about generic autocomplete behavior.
- Update render tests that assert specific autocomplete labels so selected/unselected examples use `/new` and `/quit`.
- Update state/input tests that assert accepted completion text from `/mo` to use parity prefixes such as `/n` or `/q`.
- Keep existing `/new` execution tests and `/quit` exit tests intact.

### Acceptance criteria

- TUI autocomplete candidates are exactly `/new` and `/quit`.
- TUI help text mentions `/new` and `/quit` only for slash commands.
- No TUI source or tests describe removed commands as future TUI work, valid candidates, or auth/skill usage guidance.
- Existing `/new` behavior from PRD-0008 remains covered.

### Guardrails

- Do not change TUI layout, terminal guard behavior, provider worker flow, or session persistence.
- Do not broaden command execution in TUI beyond `/new` and `/quit`.
- Do not remove generic autocomplete mechanics; only reduce the candidate set and stale command text.

### Verification

- Focused during implementation: `cargo test tui`
- Final: `cargo test`

## Task 4 — Update user-facing documentation and stale historical notes only where needed

### What

Update docs so current behavior advertises slash-command parity: `/new` and `/quit` only.

### References

- `README.md`
  - feature bullets near top mentioning `/skill:<name>`
  - auth examples and troubleshooting references to `/login <api-key>`
  - `Interactive slash commands` section
  - `Mission Control TUI` prompt controls paragraph
  - skill usage section around `/skill:<skill-name>`
- Optional historical note if needed:
  - `docs/prd/0001-magi-code-cli-coding-agent-mvp.md`
  - `docs/prd/0007-mission-control-tui-slash-command-autocomplete.md`
  - `docs/prd/0008-mission-control-tui-new-command-execution.md`

### Implementation notes

- Replace README interactive slash command list with only:
  - `/new` — create and switch to a new session.
  - `/quit` — exit the shell/TUI.
- Retain unknown-command documentation.
- Rewrite Mission Control prompt controls to say slash-command suggestions contain only `/new` and `/quit`; remove future-work exception text.
- Remove `/login` from auth setup/troubleshooting guidance and point to CLI flags, environment variables, settings/auth import, or existing provider-keyed auth mechanisms instead.
- Remove or rewrite README language claiming skill invocation through `/skill:<name>`. Preserve skill discovery/loading docs only if they refer to non-slash prompt/context mechanisms that still exist.
- Add a short compatibility note to completed historical PRDs only if maintainers want explicit supersession context; do not rewrite old acceptance history. If added, keep it minimal and point to PRD-0013.

### Acceptance criteria

- README no longer documents `/model`, `/login`, `/logout`, `/session`, `/resume`, or `/skill:<name>` as available slash commands.
- README and TUI help consistently frame slash commands as a two-command parity set.
- Historical PRDs are not rewritten to pretend prior shipped behavior never existed.

### Guardrails

- Do not change PRD-0013 status in this implementation plan.
- Do not alter PRD/ADR index tables unless a deliberate governance status update is separately requested.
- Do not remove documentation for non-slash auth/model/session configuration surfaces.

### Verification

- Documentation readback checks:
  - `grep -R "/model\|/login\|/logout\|/session\|/resume\|/skill:" -n README.md src/tui src/shell.rs src/commands/mod.rs src/config/mod.rs tests`
  - Confirm remaining matches are either unknown-command rejection tests, historical PRD text, or non-user-facing explanatory notes that are still accurate and not slash-command guidance.
  - Specifically confirm no remaining `/login <api-key>` guidance outside historical PRD text.

## Task 5 — Clean affected integration/foundation tests

### What

Update broader tests that assert the old MVP slash-command set or README/help strings.

### References

- `tests/foundation.rs`
- `src/cli/mod.rs` tests that construct `CommandRegistry::mvp`
- Any module tests found by searching:
  - `grep -R "MVP slash\|/model\|/login\|/logout\|/session\|/resume\|/skill:" -n tests src README.md`

### Implementation notes

- Replace old command-set expectations with `/new` and `/quit` parity expectations.
- Keep tests for non-slash config/auth/session behavior where they exist outside `src/shell.rs` slash handlers.
- Update or remove config/helper tests only if they directly target helper behavior that existed solely for `/login`; retain auth-file permission, provider credential resolution, and missing-auth diagnostics tests.
- Add representative negative coverage if not already covered in Task 2:
  - `/model` => unknown command
  - `/skill:review` => unknown command even when a `review` skill is discovered
- Ensure CLI tests that only instantiate the command registry continue to compile after any signature/import cleanup.

### Acceptance criteria

- No tests expect removed slash commands to work.
- At least one focused test proves a removed built-in command is rejected.
- At least one focused test proves a removed skill-backed command is rejected.
- Non-slash behavior tests for config/auth/session/skills remain in place outside the deleted shell-command path.

### Guardrails

- Do not delete broad regression tests just to reduce failures; rewrite them to the new acceptance criteria where behavior is still relevant.
- Do not remove tests for provider/session correctness unrelated to slash commands.

### Verification

- Focused during implementation as needed:
  - `cargo test commands`
  - `cargo test shell`
  - `cargo test tui`
- Final: `cargo test`

## Final Verification Checklist

Run after implementation:

1. `cargo fmt --check`
   - Expected: passes with no formatting diff.
2. `cargo test`
   - Expected: passes.
3. Readback/grep checks:
   - `grep -R "/model\|/login\|/logout\|/session\|/resume\|/skill:" -n README.md src tests`
   - `grep -R "/login <api-key>\|pass /login" -n README.md src tests`
   - Expected: no user-facing support remains; remaining matches are negative tests, non-slash configuration text that does not advertise slash commands, or intentionally historical references.
4. Manual source readback:
   - `src/commands/mod.rs` exposes only `BuiltInCommand::New` and `BuiltInCommand::Quit`.
   - `src/shell.rs` has no removed command handler arms, no `ShellAction::Skill`, and no slash-only pending skill context producer.
   - `src/config/mod.rs` has no dead `write_provider_api_key` helper or retained helper diagnostics that mention `/login <api-key>`.
   - Shell/CLI/TUI function signatures no longer thread skill-discovery parameters solely for removed slash skill dispatch.
   - TUI help/autocomplete labels contain only `/new` and `/quit`.

## Risks and Mitigations

- **Risk:** Removing `/skill:<name>` slash dispatch accidentally removes all skill functionality.
  - **Mitigation:** Only delete registry/shell command dispatch; preserve `src/skills/*`, skill discovery, and any non-slash prompt assembly paths.
- **Risk:** Auth/model/session config code is removed as collateral damage.
  - **Mitigation:** Limit deletion to `handle_builtin` slash arms and imports/tests that only exercise those arms; keep CLI/config modules intact except for helpers and strings proven to exist solely for removed slash commands.
- **Risk:** Unknown slash commands get sent to the provider after dispatch simplification.
  - **Mitigation:** Add shell tests proving `/model` and `/skill:review` return `UnknownCommand` and do not call `on_prompt`.
- **Risk:** Slash-specific auth or skill dead code survives in helpers after handlers are deleted.
  - **Mitigation:** Include `src/config/mod.rs`, shell signatures, and `pending_skill_context` in source readback; grep for `/login <api-key>`, `ShellAction::Skill`, and `/skill:` positive-flow strings.
- **Risk:** TUI generic autocomplete tests become too coupled to the two-command set.
  - **Mitigation:** Use local fixture candidates for generic autocomplete mechanics and registry-derived candidates only for parity assertions.

## Open Questions / Assumptions

- **Assumption:** `CommandRegistry::mvp` and shell REPL signatures should stop accepting skill inputs when those inputs only served slash-command registration/dispatch; retaining an unused `_skills` parameter is acceptable only if source inspection shows removing it would create disproportionate unrelated churn.
- **Assumption:** PRD-0013 remains Draft during code implementation unless a separate documentation-governance task changes status.
- **Open question:** Whether to add a small historical supersession note to PRD-0001/0007 after implementation, or leave PRD-0013 as the forward-looking source of truth.
