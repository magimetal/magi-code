# Implementation Plan: Custom Provider Login and Multi-Provider Model Selection

## Objective

Implement PRD-0021 and ADR-0014: add a `/login` custom provider configuration flow that stores non-secret OpenAI-compatible provider metadata, then make `/model` aggregate and select models across `openai-codex`, standard `openai`, and configured custom providers using stable `provider/model-name` IDs.

## Context and Constraints

- Runtime is blocking/synchronous; keep `reqwest::blocking` and existing worker-thread/channel patterns.
- Preserve ADR-0006: do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
- Custom provider setup captures provider ID/label, base URL, and API-key environment variable name only. Never prompt for, persist, fixture, log, or display API-key values.
- Durable custom provider records must respect `MC_HOME`, preserve unrelated settings/auth records, and use existing atomic write patterns.
- `/model` failures must be provider-isolated: one provider's discovery/auth failure must not block other configured providers from listing/selecting models.
- No production code should be implemented while executing this plan document.

## Current State Summary

- `src/config/mod.rs` has `Settings`, `Auth`, `ProviderCredential`, `EffectiveConfig`, and `McPaths`; settings/auth are separate and atomic writes already exist.
- `src/login.rs` currently lists and executes only `openai-codex` OAuth login/logout providers.
- `src/model_catalog.rs` already parses `provider/model-name` but rejects every provider except `openai-codex`; cache files are keyed by safe lowercase provider IDs.
- `src/providers/openai.rs` has separate `OpenAiResponsesProvider` and `OpenAiCodexProvider`; standard OpenAI responses currently uses fixed `OPENAI_RESPONSES_URL`.
- `src/agent_runner.rs` only permits `openai` and `openai-codex`, and constructs providers directly.
- Classic shell and TUI route `/login`, `/logout`, and `/model` through `src/shell.rs` and `src/tui/mod.rs`; TUI state/render/input already have login and model picker structures.

## Data Model and Persistence Strategy

Add a non-secret custom provider registry under existing settings, unless implementation discovery shows a stronger local pattern:

```rust
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Settings {
    // existing fields
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_providers: BTreeMap<String, CustomProviderConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomProviderConfig {
    pub label: String,
    pub base_url: String,
    pub api_key_env_var: String,
}
```

Implementation notes:

- Provider ID is the map key. Use conservative slug validation compatible with `provider/model-name` and cache filenames: `^[a-z][a-z0-9-]{0,62}$`, no trailing hyphen, and not reserved (`openai`, `openai-codex`, future first-class IDs).
- Label is user-facing, non-empty, trimmed, bounded, and can contain spaces; ID remains stable and typed.
- Base URL v1 contract is API-root only: require `https://host/v1`-style roots, allow `http://localhost/v1`, `http://127.0.0.1/v1`, and `http://[::1]/v1` for local development, trim trailing slashes, persist the normalized root, derive `{base}/responses` and `{base}/models`, and reject ambiguous endpoint URLs such as values ending in `/responses`, `/models`, `/chat/completions`, or bare host roots unless implementation adds explicit docs and tests for a broader contract.
- API-key environment variable name uses safe env rules: `^[A-Z_][A-Z0-9_]*$` unless the implementation intentionally allows lowercase with tests. Reject values that look like pasted secrets (`sk-`, `Bearer `, long high-entropy strings, whitespace, `=`).
- Existing unknown/older `settings.json` top-level fields must survive custom provider registry mutations. Because the current `write_settings` path serializes the typed `Settings` struct, implementation must either introduce a deliberate read-merge-write helper that splices the updated typed `custom_providers` field into the original JSON object while preserving unknown top-level keys, or explicitly document and test a typed-fields-only schema decision. Preferred v1: preserve unknown top-level fields for custom provider mutations.
- Missing `custom_providers` means an empty registry. Do not add unused/dead v1 schema fields such as `catalog_path`; model discovery uses derived `{base}/models` only.
- Do not add custom provider records to `auth.json`; `auth.json` remains for actual provider credentials like Codex OAuth and legacy/standard OpenAI API-key records.
- Distinguish configured from ready: a saved custom provider is configured when registry metadata is valid; it is ready only when its configured environment variable exists and is non-empty at runtime.

## Implementation Tasks

### Task 1 — Add custom provider config types, validation, and preservation-safe persistence

**What**
- Before editing implementation files, read applicable guidance: root `AGENTS.md`/`AGENTS_CUSTOM.MD`, `src/AGENTS.md`, `src/cli/AGENTS.md` + `src/cli/AGENTS_CUSTOM.MD`, `src/providers/AGENTS.md`, `src/tui/AGENTS.md`, and `docs/AGENTS.md` before README/docs updates.
- Extend `src/config/mod.rs` with `CustomProviderConfig`, provider ID/env/base URL validation helpers, registry read/update helpers, and secret-safe diagnostics.
- Add helpers such as `validate_custom_provider_id`, `validate_env_var_name`, `normalize_custom_provider_base_url`, `looks_like_secret_value`, `read_custom_providers`, `upsert_custom_provider`, and a preservation-safe settings update helper such as `update_settings_preserving_unknown_top_level_fields`.
- Implement custom provider mutations as read original JSON -> deserialize typed `Settings` for known fields -> mutate `custom_providers` -> merge the typed updated known field back into the original top-level object -> atomic write. Preserve unrelated typed settings and unknown top-level fields. If implementation instead chooses typed-fields-only writes, it must explicitly add docs/tests proving that narrower schema contract is intentional.
- Ensure custom provider replacement is explicit at the call site and does not accidentally rewrite unrelated settings/auth records.

**References**
- `src/config/mod.rs`
- `src/providers/mod.rs`
- `src/model_catalog.rs` (`catalog_cache_path` constraints)
- `docs/prd/0021-custom-provider-login-and-multi-provider-model-selection.md`
- `docs/adr/0014-configurable-custom-openai-compatible-providers.md`

**Acceptance criteria**
- Valid custom provider records serialize/deserialize from `settings.json` under resolved `MC_HOME`.
- Invalid IDs, reserved IDs, duplicate IDs without replacement confirmation, invalid URLs, invalid env names, and secret-looking env-name input are rejected before persistence.
- Debug/error output for config types does not include secret-looking input values except safe env var names and base URLs.
- Existing settings fixtures without `custom_providers` still load as before.
- Serialized custom provider records contain exactly the v1 fields `label`, `base_url`, and `api_key_env_var`; no dead `catalog_path` or other unused fields appear.
- Custom provider upsert/removal preserves unrelated typed settings and unknown top-level `settings.json` fields.

**Guardrails**
- Do not store API-key values in `Settings`, `Auth`, tests, docs examples, snapshots, or diagnostics.
- Do not weaken private-file checks for `auth.json`.
- Do not change existing provider/model/no_color/tool settings precedence except where explicit custom provider selection requires it.

**Verification**
- `cargo test config::tests::custom_provider`
- `cargo test config::tests::settings`
- `cargo test config::tests::custom_provider_serialized_schema_has_no_dead_catalog_path`
- `cargo test config::tests::custom_provider_update_preserves_unknown_top_level_settings_fields`
- `cargo test config::tests::credential_debug_output_is_redacted`

### Task 2 — Resolve custom provider auth from configured environment variables

**What**
- Extend `ProviderCredential` or add a provider auth resolution layer so custom providers read `std::env::var(custom.api_key_env_var)` at runtime.
- Make `EffectiveConfig::load` aware of custom provider definitions when resolving auth for the selected provider.
- Update `ProviderCredential::is_supported_for_provider`/`AuthState` so custom providers expose separate states: configured metadata present, ready when configured env var exists and is non-empty, and blocked when configured env var is missing/empty.
- Emit missing-auth diagnostics that name the provider ID and missing env var name but never the variable value. These diagnostics must be command/runtime errors, not prompt submissions.

**References**
- `src/config/mod.rs`
- `src/providers/request.rs`
- `src/cli/interactive.rs`
- `src/agent_runner.rs`

**Acceptance criteria**
- Custom provider auth uses only the env var named in its registry record.
- `--api-key`, `MC_API_KEY`, and `OPENAI_API_KEY` do not implicitly satisfy custom provider auth unless the custom provider explicitly names that env var.
- `openai-codex` continues to ignore `--api-key`, `MC_API_KEY`, and `OPENAI_API_KEY`.
- Missing env diagnostics are actionable and secret-free.
- `/login` and `/model` status surfaces can show configured-but-not-ready custom providers without treating them as selectable for execution until the env var is present.

**Guardrails**
- Preserve standard `openai` compatibility behavior unless tests prove a required deliberate change.
- Do not introduce global mutable auth state; use existing config/env resolution patterns and env isolation in tests.

**Verification**
- `cargo test config::tests::custom_provider_auth_reads_named_env_only`
- `cargo test config::tests::openai_codex_resolves_oauth_and_ignores_openai_api_key_env`
- `cargo test providers::request::tests::provider_selection_rejects_codex_api_key`

### Task 3 — Generalize OpenAI-compatible provider construction

**What**
- Add a custom OpenAI-compatible provider path that reuses Responses-compatible request/stream parsing where compatible while accepting provider ID and base URL.
- Refactor `OpenAiResponsesProvider` or add `OpenAiCompatibleProvider` so request URLs are derived from custom base URL without changing Codex transport.
- Implement the settled v1 endpoint contract: input must be an API root ending in `/v1` after trailing-slash trimming; derive responses as `{base}/responses` and model discovery as `GET {base}/models`; reject ambiguous endpoint URLs ending in `/responses`, `/models`, `/chat/completions`, or other non-root API paths unless this plan is revised with docs/tests for the broader behavior.
- Add model-list discovery for OpenAI-compatible providers with sanitized parsing of `{ data: [{ id, ... }] }` into `ModelCatalogEntry`.

**References**
- `src/providers/openai.rs`
- `src/providers/mod.rs`
- `src/providers/transport.rs`
- `src/model_catalog.rs`
- `src/agent_runner.rs`

**Acceptance criteria**
- Custom provider requests target the normalized `{base}/responses` endpoint and carry only `Authorization: Bearer <env value>` plus safe headers.
- Custom model discovery targets the normalized `{base}/models` endpoint and parses model IDs into provider-qualified entries.
- URL normalization trims trailing slashes, persists a single canonical API root, and rejects endpoint URLs as invalid v1 input.
- `openai-codex` still targets `CODEX_RESPONSES_URL`/`CODEX_MODELS_URL` with OAuth/Codex headers.
- Failed HTTP response diagnostics include provider ID/status/endpoint context but no authorization header, key value, raw credential-bearing body, or account ID.

**Guardrails**
- Keep runtime blocking/synchronous.
- Do not add dependencies unless existing crates cannot cover URL parsing/normalization safely.
- Do not force non-OpenAI-compatible auth/body/header variants through the generic custom provider.

**Verification**
- `cargo test providers::tests::custom_provider_request_construction_targets_configured_base_url`
- `cargo test providers::tests::custom_provider_model_catalog_parser_sanitizes_entries`
- `cargo test config::tests::custom_provider_base_url_normalizes_api_root_and_rejects_endpoint_urls`
- `cargo test providers::tests::codex_compatible_request_construction_targets_chatgpt_backend`
- `cargo test providers::tests::codex_model_catalog_request_uses_chatgpt_models_endpoint_and_oauth_headers`

### Task 4 — Implement `/login custom provider` in the classic shell

**What**
- Extend `src/login.rs` provider listing to include `Custom Provider` and configured custom provider status with configured-vs-ready wording: configured when metadata exists, ready when the named env var is set and non-empty, blocked when missing.
- Add a non-secret custom provider setup function that accepts collected fields and persists the registry record.
- Extend `src/shell.rs` interactive login handling to guide field entry: provider ID/display label, base URL, API-key env var name, and duplicate replacement confirmation.
- Support a direct non-interactive-ish command shape if desired by existing patterns, e.g. `/login custom-provider`, then prompts for fields. Keep `/login` no-arg listing discoverable.

**References**
- `src/login.rs`
- `src/shell.rs`
- `src/commands/mod.rs`
- `src/cli/interactive.rs`

**Acceptance criteria**
- `/login` lists OpenAI Codex and Custom Provider with statuses, including configured-but-missing-env for custom providers.
- Selecting Custom Provider captures provider ID/label, base URL, and env var name, never key value.
- Duplicate custom provider IDs require explicit confirmation before replacement.
- Successful setup tells the user which environment variable to set/export and to run `/model` next.
- Slash-command routing keeps `/login ...` from being submitted to the active provider as prompt text.

**Guardrails**
- Do not add API-key prompts.
- Do not write `auth.json` for custom provider setup.
- Do not mutate session ID, transcript, tool state, cwd, or Codex OAuth credentials.

**Verification**
- `cargo test login::tests::provider_list_includes_custom_provider`
- `cargo test shell::tests::custom_provider_login_prompts_persist_non_secret_config`
- `cargo test shell::tests::custom_provider_login_replacement_requires_confirmation`
- `cargo test shell::tests::line_handler_supports_parity_slash_commands`

### Task 5 — Add Mission Control TUI custom provider login flow

**What**
- Extend TUI login picker entries to include Custom Provider.
- Add display-only modal state for custom provider setup fields, validation errors, step progression, replacement confirmation, submit/cancel actions, and success status.
- Update TUI input handling to edit fields safely and never treat field content as prompt submission.
- Keep existing active OpenAI Codex OAuth modal behavior unchanged.

**References**
- `src/tui/state.rs`
- `src/tui/input.rs`
- `src/tui/render.rs`
- `src/tui/mod.rs`
- `src/tui/keybindings.rs`

**Acceptance criteria**
- `/login` in TUI opens a provider modal with OpenAI Codex and Custom Provider.
- Selecting Custom Provider opens a modal that captures the same non-secret fields as classic shell.
- Validation errors are visible and actionable; `Esc` cancels without writing config.
- Replacement confirmation is explicit.
- Successful setup updates status/toast and provider listing state without starting a provider prompt.
- TUI state refresh after setup/removal reflects configured-vs-ready custom provider status and does not require process restart.

**Guardrails**
- Do not serialize TUI modal state into sessions/provider messages.
- Do not reuse OAuth fallback sensitive input for API-key values.
- Do not make TUI required for classic shell or print mode.

**Verification**
- `cargo test tui::state::tests::custom_provider_login_state_tracks_fields_without_serialization`
- `cargo test tui::input::tests::custom_provider_login_modal_keys_take_priority_over_prompt`
- `cargo test tui::render::tests::custom_provider_login_modal_shows_fields_and_errors`
- `cargo test tui::tests::tui_custom_provider_login_persists_non_secret_config`
- `cargo test tui::tests::tui_custom_provider_status_refreshes_after_setup_and_env_change`

### Task 6 — Aggregate model catalogs across configured providers

**What**
- Replace `openai-codex`-only catalog APIs with provider-neutral aggregate APIs while keeping wrappers where useful for compatibility.
- Add types such as `ProviderCatalogStatus`, `AggregatedCatalogForUi`, or extend `CatalogForUi` to carry entries plus per-provider notices/errors.
- Catalog providers should include:
  - `openai-codex` when OAuth auth/cache is available.
  - Standard `openai` when API-key auth/cache is available.
  - Each configured custom provider independently, reporting configured-but-not-ready when its env var is missing/empty and using cache only when safe and clearly labeled.
- Use fresh cache immediately where valid; refresh stale/missing catalogs per provider only when that provider is ready; fall back to stale cache per provider; preserve partial results.
- Keep cache files under `~/.mc/cache/model-catalog/<provider>.json` and reject unsafe provider IDs.

**References**
- `src/model_catalog.rs`
- `src/providers/openai.rs`
- `src/config/mod.rs`
- `src/login.rs`
- `src/tui/mod.rs`

**Acceptance criteria**
- `/model` with no args in TUI can show entries from all configured providers, provider-labeled and unambiguous.
- Classic shell `/model` with no args must have explicit provider-aware behavior: either list available provider-qualified models when catalog loading is feasible in shell mode, or print provider-aware usage/help that makes `/model <provider>/<model-name>` discoverable and reports configured-but-not-ready/auth/setup blockers without sending text to the provider. Preferred v1: provider-aware help plus any cached/quick listing already supported by existing shell constraints.
- One provider discovery failure does not prevent other provider entries from displaying or being selectable.
- Stale cache messaging is provider-specific.
- Cache contents contain only sanitized model identifiers/display metadata, never API keys, auth headers, account IDs, OAuth tokens, or raw provider responses.

**Guardrails**
- Do not flatten duplicate model names across providers.
- Do not let custom provider cache path accept unsafe IDs or path traversal.
- Do not require live network in default tests.

**Verification**
- `cargo test model_catalog::tests::aggregated_catalog_preserves_partial_successes`
- `cargo test model_catalog::tests::aggregated_catalog_uses_stale_cache_per_failed_provider`
- `cargo test model_catalog::tests::model_catalog_cache_round_trips_under_mc_cache_without_secrets`
- `cargo test model_catalog::tests::catalog_cache_rejects_unsafe_custom_provider_id`
- `cargo test shell::tests::model_no_arg_reports_provider_qualified_usage_and_custom_provider_blockers`

### Task 7 — Support provider-qualified direct model switching across providers

**What**
- Update `ModelId::parse` to validate shape only, then validate provider existence/configuration separately.
- Update `switch_model` to load the requested provider catalog or aggregate catalog and validate the requested model against that provider.
- Persist both `settings.provider` and `settings.model` when switching to a different provider, preserving unrelated settings.
- Update shell/TUI state to track provider and model, not just model, so visible status and subsequent provider calls use the selected provider.
- After a successful switch, refresh selected-provider auth/catalog state so a custom provider that was configured earlier but became ready after env setup is recognized without stale in-memory status.

**References**
- `src/model_catalog.rs`
- `src/shell.rs`
- `src/tui/state.rs`
- `src/tui/mod.rs`
- `src/tui/render_prompt.rs`
- `src/agent_runner.rs`

**Acceptance criteria**
- `/model openai-codex/<model>` still works.
- `/model <custom-id>/<model>` works after the custom provider is configured and the model exists in live or usable cached catalog.
- Unknown providers, unconfigured providers, malformed IDs, and unavailable models are rejected as command diagnostics, not provider prompts.
- Switching provider/model updates effective runtime provider for subsequent prompts and visible UI/status.
- Selected custom provider state refreshes from persisted settings and current environment before execution/model validation, distinguishing configured from ready.
- Session ID, transcript contents, tool state, cwd, and unrelated config records are not mutated.

**Guardrails**
- Do not persist provider change if model validation fails.
- Do not preserve stale in-memory auth after switching providers; reload/resolve auth for the selected provider or update `EffectiveConfig` consistently.
- Do not route selected custom provider requests through Codex transport.

**Verification**
- `cargo test model_catalog::tests::model_catalog_model_id_accepts_configured_custom_provider_shape`
- `cargo test model_catalog::tests::switch_model_persists_provider_and_model_atomically_enough`
- `cargo test shell::tests::model_builtin_switches_to_custom_provider_from_cache_and_persists`
- `cargo test tui::tests::tui_direct_model_switch_updates_provider_and_model`
- `cargo test shell::tests::custom_provider_switch_refreshes_selected_provider_state_after_env_set`

### Task 8 — Wire custom providers into agent execution

**What**
- Update `ProviderSelection::from_config` and `agent_runner::run_provider_once_streaming` so selected custom providers construct the OpenAI-compatible provider with the configured base URL and env-loaded key.
- Apply cached custom provider context window metadata, if available, using the same pattern as Codex.
- Ensure subagent provider cloning uses the same selected provider instance safely.

**References**
- `src/providers/request.rs`
- `src/agent_runner.rs`
- `src/model_catalog.rs`
- `src/config/mod.rs`
- `src/subagents/` only if direct call-site type changes require it

**Acceptance criteria**
- Prompt execution works with selected custom provider when env var is set.
- Missing/empty env var for selected custom provider fails before HTTP request with a secret-free configured-but-not-ready diagnostic.
- `openai-codex` and `openai` execution behavior remains unchanged.
- Provider support errors list configured custom provider IDs and readiness blockers or describe setup action without implying Codex accepts API keys.

**Guardrails**
- Keep provider construction in `agent_runner.rs`/provider boundary, not CLI/TUI render/input code.
- Do not add public crate exports unless integration tests or external consumers require them.
- Do not add async runtime.

**Verification**
- `cargo test providers::request::tests::provider_selection_accepts_ready_custom_provider`
- `cargo test cli::tests::print_mode_custom_provider_missing_env_returns_actionable_diagnostic`
- `cargo test agent_runner::tests::custom_provider_construction_uses_registry_base_url` if an agent-runner test seam exists; otherwise cover through provider/request tests.

### Task 9 — Update logout/provider-management behavior for v1

**What**
- Decide v1 behavior per PRD acceptance: either support `/logout <custom-id>` as removing the custom provider registry record, or explicitly document that custom provider removal is not included in v1.
- Safer v1 recommendation: support local removal for configured custom providers via `/logout <custom-id>` with confirmation, because it mirrors local-only semantics and avoids stranded config.
- Ensure removal deletes only that custom provider metadata and optionally its sanitized cache, but never unrelated auth/settings/session records.

**References**
- `src/login.rs`
- `src/shell.rs`
- `src/tui/mod.rs`
- `src/config/mod.rs`
- `src/model_catalog.rs`
- `README.md`

**Acceptance criteria**
- `/logout` behavior for custom providers is either implemented and tested or explicitly documented as out of scope for v1.
- If implemented, removing a custom provider preserves unrelated providers, `auth.json`, sessions, tools settings, and Codex OAuth.
- Runtime state is updated if the active provider is removed.

**Guardrails**
- Do not delete `auth.json` entries for unrelated providers.
- Do not silently remove provider caches unless documented; if cache deletion is implemented, make it provider-scoped and best-effort.

**Verification**
- If implemented: `cargo test shell::tests::logout_custom_provider_removes_only_registry_record`
- If documented-only: `cargo test login::tests::logout_provider_list_documents_custom_provider_limit`
- Always run existing logout tests: `cargo test logout`

### Task 10 — Update documentation and user-facing help

**What**
- Update README to describe custom provider setup, the settled base URL shape (`https://host/v1` API root; trailing slashes trimmed; `/responses` and `/models` derived; endpoint URLs rejected), env var naming, secret handling, provider-qualified `/model`, multi-provider listing, cache/failure behavior, configured-vs-ready status, and live smoke testing.
- Update slash command descriptions/help text from `openai-codex`-specific language to multi-provider language.
- Ensure docs consistently say `magi-code`, not an in-repo `mc` binary.

**References**
- `README.md`
- `src/commands/mod.rs`
- `src/tui/keybindings.rs`
- `src/tui/render.rs`
- `src/model_catalog.rs`
- `docs/prd/0021-custom-provider-login-and-multi-provider-model-selection.md`
- `docs/adr/0014-configurable-custom-openai-compatible-providers.md`

**Acceptance criteria**
- README explains that Magi-code stores env var names, never custom provider API-key values.
- README examples avoid real/secret-looking keys.
- Help text makes `/model <provider>/<model-name>` discoverable for all configured providers, including classic shell `/model` no-arg help/listing behavior.
- Limitations and live smoke requirements are explicit.

**Guardrails**
- Do not document behavior not implemented.
- Do not include real API keys, OAuth tokens, account IDs, bearer headers, or credential-bearing responses.

**Verification**
- `cargo test commands::tests::slash_command_registry_contains_login_logout_model_new_system_prompt_and_quit`
- `cargo test tui::input::tests::slash_command_help_mentions_custom_provider_and_provider_qualified_model`
- Manual doc review against PRD-0021 acceptance criteria.

### Task 11 — End-to-end regression and safety verification

**What**
- Add focused unit and integration coverage before broad verification.
- Prefer module tests for config/provider/catalog parsing and `tests/foundation.rs` only for public crate/API behavior if needed.
- Run targeted tests first, then broader checks.

**References**
- `tests/foundation.rs`
- `src/config/mod.rs`
- `src/login.rs`
- `src/model_catalog.rs`
- `src/providers/`
- `src/shell.rs`
- `src/tui/`
- `README.md`

**Acceptance criteria**
- Automated tests cover validation, persistence, redaction, provider-qualified parsing, multi-provider listing/merging, per-provider discovery failure isolation, selected custom provider state refresh, serialized schema no-dead-field behavior, preservation of unknown top-level settings fields, URL normalization/rejection, classic shell `/model` no-arg behavior, and representative TUI state transitions.
- Existing OpenAI Codex OAuth/model tests still pass.
- No verification requires live credentials or network by default.

**Guardrails**
- Do not use `as any`, `#[allow]`, `@ts-ignore`-style suppression equivalents, or panic-based production validation to hide failures.
- Do not add broad refactors unrelated to provider registry/catalog integration.
- Do not commit, branch, stash, or run destructive operations.

**Verification**
- Targeted suites while implementing:
  - `cargo test config::tests::custom_provider`
  - `cargo test login::tests::custom_provider`
  - `cargo test model_catalog::tests::aggregated_catalog`
  - `cargo test providers::tests::custom_provider`
  - `cargo test shell::tests::custom_provider`
  - `cargo test tui::tests::custom_provider`
- Final local verification:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`
  - `cargo run --bin magi-code -- --help`
- Optional live smoke with user-provided endpoint and fake-safe env var name documented in README; do not run in default CI.

## Recommended Sequencing

1. Config model/validation/persistence (Task 1).
2. Custom env auth resolution (Task 2).
3. Provider construction and custom model discovery primitives (Task 3).
4. Aggregate model catalog service and cache isolation (Task 6).
5. Direct provider-qualified switching and runtime state persistence (Task 7).
6. Agent execution wiring for custom providers (Task 8).
7. Classic shell `/login custom provider` UX (Task 4).
8. TUI custom provider login and multi-provider model picker UX (Task 5).
9. Logout/removal decision and implementation or docs (Task 9).
10. README/help updates and final regression pass (Tasks 10–11).

This order keeps the domain model and safety boundaries testable before UI flows depend on them. Minor UI/help text can be updated earlier if tests require it.

## Risk Controls

- **Secret leakage:** centralize redaction and test serialized config/cache/debug output for absence of key-like values, `authorization`, `Bearer`, OAuth token fields, and account IDs.
- **Provider confusion:** keep explicit provider classes; never treat `openai-codex` as a base URL override.
- **Cache path traversal:** validate provider IDs once and re-check in `catalog_cache_path`.
- **Partial discovery failures:** model aggregation should return entries plus provider-specific diagnostics instead of a single all-or-nothing error.
- **State mismatch after switching providers:** update `settings.provider`, `settings.model`, shell state, TUI state, and effective auth/config together; add tests for failed switch preserving prior state.
- **OpenAI-compatible variance:** keep v1 catalog parser conservative and diagnostics precise; document endpoint assumptions.

## Open Questions / Non-Blocking Decisions

1. Should `http://` be limited to localhost/loopback only? Recommendation: yes for v1; require HTTPS otherwise.
2. Should `/logout <custom-id>` remove custom provider configuration in v1? Recommendation: yes, local-only and confirmation-gated.
3. Should standard first-class `openai` appear in `/login` as configured via `OPENAI_API_KEY`/auth status, or only in `/model` when auth is available? Recommendation: include it in status/listing as non-OAuth/API-key-configurable without prompting for a key value.

No current review blocker remains open. Settled v1 decision: custom provider base URL must be an API root ending in `/v1` after trailing-slash normalization; derive `{base}/responses` and `{base}/models`; reject endpoint URLs unless a future revision adds documented/tested broader support.

## Plan Self-Review

- Each task names exact files or directories.
- Each task includes acceptance criteria, guardrails, and verification commands/manual checks.
- The plan covers data model, migration/config compatibility, tests, docs, TUI, shell, provider runtime, cache behavior, and risk controls.
- The plan does not implement code and does not require build/lint/format commands during planning.
