# Implementation Plan: `/logout` Provider Auth Removal Command

## Objective

Implement PRD-0017 by adding a first-class `/logout` slash command that mirrors `/login` provider selection for classic interactive CLI and Mission Control TUI, removes only the selected provider's local auth record from the resolved `MC_HOME`/`~/.mc/auth.json`, preserves unrelated state, never exposes credential material, and never masks auth-store safety/read errors before deciding whether logout is safe.

## Source Evidence and Constraints

- Product requirements: `docs/prd/0017-logout-provider-auth-command.md` acceptance criteria and technical surface.
- Existing command registry: `src/commands/mod.rs` registers `Login`, `Model`, `New`, and `Quit`; tests currently assert deterministic registry order.
- Existing classic `/login` flow: `src/shell.rs` routes `BuiltInCommand::Login`, supports `/login openai-codex`, lists providers when no argument is supplied, and refreshes shell auth state after successful login.
- Existing login provider metadata/status: `src/login.rs` exposes `providers()`, `provider_status()`, and `provider_list_text()` for OpenAI Codex. Observed safety gap: `provider_status()` currently converts `config::read_auth()` errors into `NeedsRelogin`, so logout must not blindly reuse it for mutation decisions or failure diagnostics.
- Existing auth persistence: `src/config/mod.rs` provides `read_auth()`, `write_auth()` using private atomic writes, unsafe auth-file validation, and a broad `clear_provider_auth(&EffectiveConfig)` helper that removes the active provider.
- Existing runtime auth state: `src/shell.rs` owns `ShellState.auth_state` and optional `EffectiveConfig`; `src/tui/mod.rs` owns TUI `state.auth_state`, `provider_ready`, and `EffectiveConfig` snapshots used for provider requests/model discovery.
- Existing TUI `/login` surface: `src/tui/mod.rs`, `src/tui/state.rs`, `src/tui/input.rs`, `src/tui/keybindings.rs`, `src/tui/render.rs`, and `src/tui/render_prompt.rs` provide login autocomplete, provider picker state/rendering, keybinding/help text, input actions, worker lifecycle, and success/failure event handling.
- User-facing docs: `README.md` currently documents `/login` parity and TUI suggestions for `/login`, `/model`, `/new`, and `/quit`.
- Guidance read for planning: `AGENTS.md`, `docs/AGENTS.md`, `src/AGENTS.md`, `src/tui/AGENTS.md`, and `src/providers/AGENTS.md`.
- Constraints: no implementation edits in this plan; no new dependencies unless implementation proves unavoidable; stay synchronous/blocking; redact tokens, refresh tokens, auth codes, account ids, bearer headers, raw auth JSON, JWT payloads, and credential-bearing URLs.

## Proposed File-Level Impact

- `src/commands/mod.rs`: add `BuiltInCommand::Logout`, registry metadata, deterministic ordering, and tests.
- `src/login.rs` or new `src/logout.rs`: reuse provider identity metadata, but add strict logout status/listing helpers that propagate `config::read_auth()` errors instead of collapsing them into `needs re-login`.
- `src/config/mod.rs`: replace or supplement `clear_provider_auth(&EffectiveConfig)` with a provider-explicit deletion helper such as `remove_provider_auth(paths: &McPaths, provider_id: &str) -> Result<LogoutAuthRemoval, ConfigError>`, preserving unrelated records and avoiding writes for missing providers.
- `src/shell.rs`: route classic `/logout`, support direct `/logout openai-codex`, provide no-argument provider list/usage, require explicit confirmation for configured providers, update in-memory auth state and `EffectiveConfig.auth` after deletion, and keep command text out of model prompts.
- `src/tui/mod.rs`: recognize `/logout`, open a logout provider picker, confirm deletion, execute auth removal on the existing command/event path without workers/prompts on validation/safety failure, update provider readiness, and emit secret-free statuses.
- `src/tui/state.rs`: add display-only logout modal/confirmation state, or generalize the login picker state into an auth provider picker with mode-specific copy and actions.
- `src/tui/input.rs`: add logout picker/confirmation Up/Down/Enter/Escape actions with cancellation no-op behavior.
- `src/tui/keybindings.rs`: add/adjust keybinding contexts and help text for logout picker/confirmation controls so rendered TUI help matches actual input behavior.
- `src/tui/render.rs` and `src/tui/render_prompt.rs`: render logout picker/confirmation modal, provider status, highlight, cancel affordance, and bounded scroll behavior.
- `README.md`: document `/logout`, local-only credential removal, auth file location, provider selection, cancellation/no-op behavior, and privacy expectations.
- Tests: update/add module-local tests in `commands`, `shell`, `config`, `login/logout`, and `tui`; add `tests/foundation.rs` coverage only where public/integration behavior is clearer.

## Task 1 — Register `/logout` as a first-class slash command

- **What:** Add `BuiltInCommand::Logout`, include it in `BuiltInCommand::ALL`, provide description text such as `remove an auth provider`, and update registry tests.
- **References:** `src/commands/mod.rs`; PRD-0017 AC 1, 2, 14.
- **Acceptance criteria:**
  - `CommandRegistry::mvp().get("/logout")` returns `BuiltIn(BuiltInCommand::Logout)`.
  - Registry list order remains deterministic and autocomplete-safe, expected as `login`, `logout`, `model`, `new`, `quit` if BTreeMap ordering is retained.
  - Tests no longer treat `/logout` as absent.
- **Guardrails:**
  - Do not add unrelated commands such as `/session`, `/resume`, or skill commands.
  - Do not make autocomplete execution authority; shell/TUI dispatch still validates commands.
- **Verification:**
  - `cargo test commands::tests::slash_command_registry_contains_login_logout_model_new_and_quit`

## Task 2 — Add provider-explicit auth removal domain with strict read-error propagation

- **What:** Add a narrow helper that removes auth for an explicitly selected provider from `McPaths`, returning whether a record was removed, while preserving all unrelated provider records and legacy/top-level `api_key` except for a future explicit `openai` logout policy. The helper must call `config::read_auth(paths)?` and propagate unreadable/unsafe/auth-parse errors before any mutation, not infer status through `login::provider_status()`.
- **References:** `src/config/mod.rs`, `src/persistence.rs`, `src/login.rs` or new `src/logout.rs`, `src/providers/mod.rs`; PRD-0017 AC 4, 6, 7, 9, 10, 12, 14.
- **Acceptance criteria:**
  - Removing `openai-codex` deletes only the `openai-codex` provider entry from `auth.providers`.
  - Missing/unconfigured `openai-codex` returns a no-op result and does not write `auth.json` unless implementation deliberately documents and tests a harmless normalization.
  - Unreadable, malformed, symlinked, world/group-readable, or otherwise unsafe `auth.json` fails before mutation and before status is reported as merely `not configured`/`needs re-login`.
  - Existing `read_auth()` validation still rejects symlink/unsafe auth files before mutation.
  - Existing `write_auth()`/atomic private permissions are used for actual writes and respect `MC_HOME` through `McPaths`.
  - Return/status messages include provider id/label and outcome, not credential data.
- **Guardrails:**
  - Do not accept a provider from `EffectiveConfig::provider_id()` for logout deletion; logout must remove the user-selected provider.
  - Do not call `login::provider_status()` from code paths that decide whether logout may mutate, skip mutation, or report auth-store safety failure unless it is changed to return `Result` and all callers handle failures explicitly.
  - Do not mutate `settings.json`, sessions, transcripts, model catalog cache, working directory, or provider caches.
  - Do not print or format raw `Auth`, `AuthProviderRecord`, OAuth tokens, refresh tokens, account ids, or JSON contents.
- **Verification:**
  - `cargo test config::tests::remove_provider_auth_removes_only_selected_provider`
  - `cargo test config::tests::remove_provider_auth_missing_provider_is_noop_without_write`
  - `cargo test config::tests::remove_provider_auth_respects_mc_home_paths`
  - `cargo test config::tests::remove_provider_auth_unreadable_auth_fails_without_write`
  - `cargo test config::tests::remove_provider_auth_unsafe_auth_file_fails_without_mutation`
  - Unix-specific existing plus new permission/symlink failure tests where feasible.

## Task 3 — Add strict logout provider metadata/status and listing

- **What:** Add logout provider listing/usage using the same provider identity vocabulary as `/login`, with v1 support for `openai-codex` and non-secret statuses derived by a strict helper such as `logout_provider_status(paths, provider_id) -> Result<LogoutProviderStatus, ConfigError>`. It may share parsing logic with `/login`, but must not hide `config::read_auth()` errors.
- **References:** `src/login.rs` or new `src/logout.rs`; `src/config/mod.rs`; `src/providers/mod.rs`; PRD-0017 AC 2, 3, 4, 5, 9, 10.
- **Acceptance criteria:**
  - `/logout` provider list displays `OpenAI Codex (openai-codex)` and a non-secret status such as `configured`, `not configured`, or `needs re-login` when auth can be safely read.
  - If auth cannot be safely read, `/logout` listing surfaces a secret-free auth read/safety error and does not present the provider as safely removable or unconfigured.
  - Unsupported provider ids produce actionable diagnostics: `unsupported logout provider '<id>'; supported provider: openai-codex`.
  - Provider list parity tests prove login/logout provider ids match for v1.
- **Guardrails:**
  - Do not introduce remote revocation, browser logout, marketplace providers, or bulk logout.
  - Do not expose account ids or token-derived metadata in status labels.
  - Do not rely on `login::provider_status()` unless it is refactored to propagate errors for logout callers and existing `/login` behavior is intentionally preserved/tested.
- **Verification:**
  - `cargo test login::tests::logout_provider_list_matches_login_provider_ids`
  - `cargo test login::tests::logout_provider_status_labels_are_secret_free`
  - `cargo test login::tests::logout_provider_status_propagates_auth_read_errors`

## Task 4 — Implement classic interactive shell `/logout`

- **What:** Route `BuiltInCommand::Logout` in `src/shell.rs`. With no provider, list supported logout providers and usage without submitting text to the model. With `/logout openai-codex`, validate provider, strictly read auth, require explicit confirmation if configured, remove local auth on confirmation, and no-op on cancellation/unconfigured state.
- **References:** `src/shell.rs`, `src/cli/interactive.rs`, `src/commands/mod.rs`, `src/config/mod.rs`; PRD-0017 AC 1, 3, 4, 6, 7, 8, 9, 10, 11, 12.
- **Acceptance criteria:**
  - `handle_line("/logout", commands)` and `handle_line("/logout openai-codex", commands)` produce built-in actions, never `Prompt`.
  - No-argument `/logout` returns provider list/usage and does not mutate auth.
  - Direct `/logout openai-codex` confirms before deleting a configured credential.
  - Confirmation semantics are explicit and tested: `yes`/`y` confirms deletion; `no`/`n`, empty input, malformed input, EOF, and interrupted input cancel without mutation; cancellation text is secret-free and leaves the same session active.
  - Unconfigured provider reports a clear safe no-op and avoids writes.
  - Auth read/unsafe-file/write failures report a secret-free error and leave `auth.json`, `ShellState.auth_state`, and `EffectiveConfig.auth` unchanged.
  - Successful logout clears stale in-memory OpenAI Codex auth in `ShellState.auth_state`, clears matching `EffectiveConfig.auth`/API credential material for the active `openai-codex` config, and causes later readiness/model discovery in the same process to require `/login openai-codex`.
- **Guardrails:**
  - Do not send confirmation prompts, command text, or diagnostics to model provider as user prompts.
  - Do not add secrets or raw auth content to JSONL diagnostics.
  - Do not change `/login` OAuth behavior or standard `openai` API-key behavior.
- **Verification:**
  - `cargo test shell::tests::logout_command_is_builtin_not_prompt`
  - `cargo test shell::tests::logout_direct_provider_removes_codex_after_confirmation`
  - `cargo test shell::tests::logout_confirmation_no_empty_malformed_eof_interrupted_cancel`
  - `cargo test shell::tests::logout_cancel_preserves_auth_and_state`
  - `cargo test shell::tests::logout_unknown_provider_is_actionable_and_secret_free`
  - `cargo test shell::tests::logout_auth_read_failure_preserves_auth_and_state`
  - `cargo test shell::tests::logout_success_marks_codex_auth_missing_for_same_process`
  - `cargo test shell::tests::logout_success_clears_effective_config_auth_for_active_codex`

## Task 5 — Implement Mission Control TUI logout picker, confirmation, and help/keybindings

- **What:** Add `/logout` TUI command handling, provider picker modal, confirmation/cancel state, auth removal execution, status updates, keybinding/help parity, and provider readiness refresh using existing display-only state and event conventions.
- **References:** `src/tui/mod.rs`, `src/tui/state.rs`, `src/tui/input.rs`, `src/tui/keybindings.rs`, `src/tui/render.rs`, `src/tui/render_prompt.rs`; `src/tui/AGENTS.md`; PRD-0017 AC 1, 2, 3, 5, 6, 7, 8, 9, 10, 11.
- **Acceptance criteria:**
  - TUI `unsupported_slash_command()` treats `/logout` as supported, and `tui_autocomplete_candidates()` includes `/logout`.
  - TUI help/keybinding text includes the actual logout picker/confirmation controls from `src/tui/keybindings.rs`.
  - Submitting `/logout` while idle opens a logout-capable provider picker; submitting `/logout openai-codex` goes directly to confirmation/removal path after strict auth status/read validation.
  - Picker shows provider label/id/status/description, selection highlight, `Enter` action, `Esc` cancel, Up/Down navigation, and bounded scroll for long lists.
  - Configured-provider selection requires confirmation before deletion; Escape/cancel leaves auth and UI session state unchanged.
  - Bad provider, auth read failure, unsafe-file failure, and write failure produce secret-free UI errors, do not spawn a worker, do not submit a prompt, and leave auth plus runtime state unchanged.
  - Successful logout sets `provider_ready = false` when active provider is `openai-codex`, clears stale runtime auth from TUI `state.auth_state` and the active `EffectiveConfig.auth`, and subsequent prompt/model discovery reports existing `/login openai-codex` diagnostics.
- **Guardrails:**
  - Keep TUI logout state display-only; do not serialize modal/confirmation state to sessions or provider messages.
  - Do not start logout while a prompt or login worker is running; report a terse status/error.
  - Do not use active login worker/manual fallback paths for logout.
- **Verification:**
  - `cargo test tui::tests::autocomplete_includes_logout`
  - `cargo test tui::tests::logout_picker_navigation_enter_and_escape`
  - `cargo test tui::tests::logout_modal_scrolls_long_provider_list`
  - `cargo test tui::tests::logout_cancel_does_not_modify_auth`
  - `cargo test tui::tests::logout_bad_provider_does_not_submit_prompt_or_start_worker`
  - `cargo test tui::tests::logout_auth_read_failure_does_not_submit_prompt_or_start_worker`
  - `cargo test tui::tests::logout_unsafe_auth_file_failure_does_not_mutate_or_start_worker`
  - `cargo test tui::tests::logout_success_clears_provider_ready_and_stale_auth`
  - `cargo test tui::tests::logout_success_clears_effective_config_auth_for_active_codex`
  - `cargo test tui::tests::logout_after_success_model_discovery_requires_relogin`
  - `cargo test tui::input::tests::logout_keybindings_match_help_text`
  - `cargo test tui::render::tests::logout_picker_renders_status_and_actions`

## Task 6 — Verify stale-auth readiness and provider request behavior

- **What:** Add focused coverage around post-logout runtime state so removed OpenAI Codex auth cannot be reused in the same process by shell prompt submission, TUI prompt submission, provider request construction, or model discovery.
- **References:** `src/shell.rs`, `src/tui/mod.rs`, `src/providers/request.rs`, `src/model_catalog.rs`, `src/config/mod.rs`; PRD-0017 AC 11, 12, 14.
- **Acceptance criteria:**
  - After confirmed `openai-codex` logout, `ShellState.auth_state` is `Missing`/not ready for `openai-codex` and any held `EffectiveConfig.auth` credential is cleared for that active provider.
  - After confirmed TUI logout, `state.auth_state.is_ready()` is false, `ui_state.provider_ready` is false, active `EffectiveConfig.auth` is cleared, and no old bearer/access token can be used to construct `ProviderRequestConfig`.
  - Model discovery/readiness for OpenAI Codex reuses the existing missing-auth diagnostic path and suggests `/login openai-codex`; it does not use stale in-memory credentials or silently fall back to standard `openai` API-key behavior.
  - Standard `openai` API-key behavior remains unchanged when logging out `openai-codex`.
- **Guardrails:**
  - Do not clear unrelated providers or standard `openai` API keys.
  - Do not add live network tests or credential-bearing fixtures.
- **Verification:**
  - `cargo test providers::request::tests::codex_request_after_logout_requires_relogin`
  - `cargo test model_catalog::tests::codex_model_discovery_after_logout_requires_relogin`
  - Shell/TUI stale-auth tests listed in Tasks 4 and 5.

## Task 7 — Update docs and user-facing help

- **What:** Document `/logout` anywhere `/login` command parity is described, including command list, OpenAI Codex auth section, TUI prompt controls, troubleshooting, local-only behavior, auth path, cancellation/no-op behavior, confirmation semantics, and redaction expectations.
- **References:** `README.md`; command/provider help text in `src/commands/mod.rs`, `src/tui/keybindings.rs`, and provider list text in `src/login.rs` or `src/logout.rs`; PRD-0017 AC 2, 10, 13.
- **Acceptance criteria:**
  - README command list includes `/logout` and `/logout openai-codex`.
  - README states logout removes local Magi-code auth only and does not revoke remote provider/browser sessions.
  - README states `auth.json` path resolution via `~/.mc/auth.json` or `$MC_HOME/auth.json` and that unrelated settings/sessions/caches remain untouched.
  - README documents confirmation outcomes: `yes`/`y` deletes; `no`/`n`, malformed input, empty input, EOF, interrupted input, and Escape/TUI cancel preserve auth.
  - README states success/failure messages avoid credential material.
- **Guardrails:**
  - Do not include real or realistic OAuth tokens, refresh tokens, account ids, bearer headers, JWTs, auth JSON dumps, or credential-bearing URLs.
  - Do not imply remote provider revocation or account sign-out.
- **Verification:**
  - Manual README diff review.
  - `grep -n "/logout" README.md` during implementation verification.

## Task 8 — Regression and acceptance verification

- **What:** Run targeted tests first, then full Rust verification after implementation stabilizes.
- **References:** `Cargo.toml`, module-local tests, `tests/foundation.rs`, PRD-0017 acceptance criteria.
- **Acceptance criteria:**
  - Command recognition/non-submission, help/autocomplete/keybindings, provider-list parity, strict auth-read failure handling, classic direct provider handling, confirmation semantics, TUI select/cancel, TUI bad-provider/failure no-worker/no-prompt behavior, credential delete/preserve, `MC_HOME`, no-op, redaction, stale-readiness, and representative persistence failures all have automated coverage.
  - Full verification passes without credential-bearing live tests.
- **Guardrails:**
  - Do not require real OpenAI/ChatGPT credentials or network for default CI.
  - Use synthetic placeholders only; do not snapshot raw auth JSON containing realistic secrets.
- **Verification:**
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`

## PRD-0017 Acceptance Mapping

- AC 1: Tasks 1, 4, 5, 8.
- AC 2: Tasks 1, 3, 5, 7, 8.
- AC 3: Tasks 3, 4, 5.
- AC 4: Tasks 3, 4.
- AC 5: Task 5.
- AC 6: Tasks 2, 4, 5.
- AC 7: Tasks 2, 4, 5.
- AC 8: Tasks 4, 5, 7.
- AC 9: Tasks 2, 3, 4, 5, 8.
- AC 10: Tasks 2, 3, 4, 5, 7.
- AC 11: Tasks 4, 5, 6.
- AC 12: Tasks 2, 4, 6, 7.
- AC 13: Task 7.
- AC 14: Tasks 2, 4, 5, 6, 8.

## Risks and Decisions

- **Auth status safety:** Existing `login::provider_status()` masks `config::read_auth()` failures as `NeedsRelogin`. Logout must use a strict `Result`-returning status/removal path so unsafe or unreadable `auth.json` cannot be mistaken for a safe no-op. This is a safety requirement inside PRD-0017, not a new architecture decision.
- **Classic confirmation UX:** PRD-0017 leaves open whether direct `/logout openai-codex` is sufficient confirmation. Safer implementation requires explicit `yes`/`y` confirmation for configured credentials and treats every other response, EOF, or interruption as cancellation; no ADR needed because this is product UX within PRD scope.
- **Existing `clear_provider_auth(&EffectiveConfig)`:** It is too broad for provider-selected logout because it deletes the active provider, not necessarily the selected provider. Prefer a new provider-explicit helper and migrate internal use if any.
- **Status vocabulary mismatch:** Existing login labels are `missing`, `configured/refreshable`, and `needs re-login`; PRD examples prefer `configured`/`not configured`. Implementation should map labels for logout through the strict helper or rename shared labels with test updates.
- **Stale in-memory credentials:** Shell and TUI currently refresh auth after login; logout must actively clear matching `AuthState`, `EffectiveConfig.auth`, provider readiness, and same-process request/model-discovery paths to prevent reuse.
- **TUI state duplication:** Reusing/generalizing login picker code lowers risk but must keep mode-specific confirmation/copy/keybindings so logout cannot inherit OAuth URL behavior.

## ADR Need

No new ADR is needed if implementation stays within PRD-0017: local provider-keyed credential deletion using existing `MC_HOME` auth storage, synchronous runtime, existing TUI modal/keybinding patterns, strict auth-store error propagation, and no remote revocation. If implementation proposes remote provider revocation, multi-account semantics, a new auth storage architecture, or broader transport/auth routing changes, stop and request ADR work in `DOCUMENT_AUTHORING` mode.
