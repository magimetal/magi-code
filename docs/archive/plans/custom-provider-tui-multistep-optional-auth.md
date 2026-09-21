# Implementation Plan: Multi-Step Custom Provider TUI Modal and Optional Auth

## Objective

Replace the Mission Control TUI custom-provider pipe-delimited setup with a readable three-step modal and implement ADR-0015 optional authentication for custom OpenAI-compatible providers. Preserve non-secret persistence, OpenAI Codex isolation, existing duplicate replacement confirmation, and the blocking/synchronous runtime architecture.

## Context Evidence

- `Cargo.toml` uses Rust 2021, `ratatui = 0.30`, `crossterm = 0.29`, blocking `reqwest`.
- `src/tui/state.rs` currently models custom provider replacement confirmation as `provider_id`, `existing_label`, `label`, `base_url`, `api_key_env_var`, and active login as one `fallback_input` string.
- `src/tui/input.rs` currently routes active login text entry through `SubmitLoginFallback(String)`.
- `src/tui/render.rs` currently renders custom provider setup as dense pipe-delimited instructions with placeholder `<id | label | https://host/v1 | API_KEY_ENV_VAR>`.
- `src/tui/mod.rs` currently starts custom setup by setting active login instructions and parses `input.split('|')` into four required parts.
- `src/config/mod.rs` currently requires `CustomProviderConfig.api_key_env_var: String`, validates env var names as non-empty, resolves custom provider credentials by reading that env var, and marks custom providers ready only with configured non-empty API keys.
- `src/providers/openai.rs` currently always stores an API key string and always sends `authorization: Bearer ...` for OpenAI-compatible request/catalog calls.
- `src/model_catalog.rs` currently skips live custom provider discovery when the env var is missing and emits `configured but not ready; set ...`.
- `src/agent_runner.rs` constructs providers for execution and must be checked for credential assumptions when custom providers can be no-auth.
- `README.md` currently documents required custom provider API-key env var behavior.
- `docs/prd/0022-custom-provider-tui-setup-ux-refinement.md` and `docs/adr/0015-optional-auth-for-custom-openai-compatible-providers.md` require multi-step TUI setup and explicit no-auth support.

## Key Assumptions

- Provider ID should be derived automatically from the provider label using a conservative slug compatible with existing `validate_custom_provider_id` rules.
- No separate editable provider-ID step is included for v1.
- Blank API-key env var means explicit no-auth mode for custom providers only: no authorization header and no fallback to `OPENAI_API_KEY`, `MC_API_KEY`, Codex OAuth, or provider-keyed auth.
- Existing classic shell custom-provider prompts may remain sequential prompts, but must accept blank API-key env var for consistency if they currently require one.
- No new dependencies are needed.

## Tasks

### 1. Add optional-auth config representation and label-derived provider ID helper

**What**
- Change custom provider metadata so API-key env var is optional or represented by an explicit auth mode. Prefer a minimally invasive `api_key_env_var: Option<String>` with `#[serde(default, skip_serializing_if = "Option::is_none")]` unless code readability strongly favors an enum.
- Preserve settings schema compatibility:
  - Existing non-empty `api_key_env_var` strings deserialize as env-var-backed providers.
  - Omitted `api_key_env_var` deserializes as no-auth.
  - Empty or whitespace-only `api_key_env_var` from existing/manual settings is normalized or interpreted as no-auth instead of treated as an invalid required env var.
  - Serialization for no-auth providers must omit `api_key_env_var`; it must not write an empty string.
- Add a shared helper such as `derive_custom_provider_id(label: &str) -> anyhow::Result<String>` that lowercases ASCII alphanumerics, converts separator runs to single `-`, trims leading/trailing `-`, validates via `validate_custom_provider_id`, and rejects labels that cannot derive a valid ID.
- Add `validate_optional_env_var_name(input: &str) -> anyhow::Result<Option<String>>`: blank/whitespace returns `Ok(None)`; non-blank reuses `validate_env_var_name` and secret-looking-value checks.
- Update `make_custom_provider_config` and `configure_custom_provider` inputs to support optional env var while preserving no-secret persistence.
- Review every `CustomProviderConfig.api_key_env_var` read/write call site so optional/no-auth semantics are explicit, not accidentally handled by `unwrap_or_default()`.

**References**
- `src/config/mod.rs`
- `src/login.rs`
- `src/shell.rs`
- `src/tui/mod.rs`
- `docs/adr/0015-optional-auth-for-custom-openai-compatible-providers.md`
- `docs/prd/0022-custom-provider-tui-setup-ux-refinement.md`

**Acceptance criteria**
- Existing configured providers with non-empty `api_key_env_var` still deserialize, serialize, and behave as env-var-backed providers.
- Omitted, empty, or whitespace-only `api_key_env_var` values are treated as no-auth in runtime config.
- No-auth serialization omits `api_key_env_var`; it never writes `"api_key_env_var": ""`.
- Derived IDs satisfy existing slug rules and reject reserved IDs `openai` and `openai-codex`.
- No API-key values are accepted or persisted.

**Guardrails**
- Do not store actual API-key values in `settings.json`, `auth.json`, tests, logs, or docs examples.
- Do not weaken provider ID validation for cache/config path safety.
- Do not introduce fallback from custom providers to global OpenAI credentials.
- Do not allow no-auth for built-in `openai` or `openai-codex`; optional auth applies only to configured custom providers.

**Verification**
- Unit tests in `src/config/mod.rs` for derived ID examples, invalid labels, reserved labels/IDs, optional blank env var, valid non-empty env var, malformed non-empty env var, omitted `api_key_env_var`, whitespace-only `api_key_env_var`, no-auth serialization omitting the field, and serde compatibility with existing non-empty settings.

### 2. Make runtime auth readiness, status, and diagnostics auth-mode-specific

**What**
- Update `resolve_provider_credential`, `AuthState::for_provider_with_custom`, `EffectiveConfig::require_auth`, and `missing_auth_error` so no-auth custom providers are considered configured/ready without `ProviderCredential::ApiKey`.
- If the existing `AuthState::Ready` shape requires a credential, add a safe representation for no-auth custom providers, such as `ProviderCredential::NoAuth`, and ensure `is_supported_for_provider`/`is_configured` semantics remain explicit.
- Update all provider-listing/status diagnostics to show no-auth custom providers as configured/ready with copy such as `API key not required`.
- Preserve missing-env diagnostics for env-var-backed custom providers, including the env var name and excluding the env var value.
- Explicitly reject no-auth for built-in providers: `openai` remains API-key-backed and `openai-codex` remains OAuth/profile-backed.
- Perform an exhaustive match/call-site review for all `ProviderCredential` changes, including stale pattern matches that assume every ready provider has an API key or Codex credentials.

**References**
- `src/config/mod.rs`
- `src/login.rs`
- `src/shell.rs`
- `src/tui/mod.rs`
- `src/providers/mod.rs`
- `src/agent_runner.rs`

**Acceptance criteria**
- No-auth custom provider selection can pass provider-ready checks.
- Provider status/listing copy for no-auth custom providers says configured/ready and `API key not required` or equivalent.
- Env-var-backed custom providers retain current missing-env behavior.
- Built-in `openai` and `openai-codex` auth behavior is unchanged and cannot be made no-auth.
- All `ProviderCredential` match arms compile with explicit no-auth handling; no wildcard arm silently swallows no-auth behavior where provider construction or diagnostics differ.

**Guardrails**
- Do not mark unknown providers ready.
- Do not allow `openai-codex` to use API-key or no-auth behavior.
- Keep diagnostics secret-free.
- Do not convert missing env vars to no-auth for providers that explicitly configured a non-empty env var.

**Verification**
- Config/auth tests for no-auth `AuthState::Ready`, env-var-backed missing/ready states, unchanged built-in provider auth checks, openai/openai-codex rejecting no-auth behavior, provider listing/status copy for no-auth providers, and missing-env diagnostics for env-var-backed providers.

### 3. Update OpenAI-compatible provider construction and agent execution call sites

**What**
- Refactor `OpenAiResponsesProvider` to accept optional bearer credentials for custom providers while preserving required API-key behavior for first-class `openai`.
- Ensure `build_http_request` and `build_model_catalog_request` omit the `authorization` header when the custom provider has no auth.
- Keep response URLs and model URLs derived from configured API-root base URL as today.
- Update `src/agent_runner.rs` provider construction so no-auth custom providers can be instantiated for execution, while `openai` still requires an API key and `openai-codex` still uses its existing backend.
- Review any other provider factory/call site that constructs `OpenAiResponsesProvider` or maps credentials into a provider instance.

**References**
- `src/providers/openai.rs`
- `src/providers/mod.rs`
- `src/config/mod.rs`
- `src/model_catalog.rs`
- `src/agent_runner.rs`

**Acceptance criteria**
- No-auth custom provider requests include content-type/accept/user-agent as appropriate but no `authorization` header.
- Env-var-backed custom provider requests include `authorization: Bearer <runtime value>`.
- Standard `openai` request construction remains API-key-backed and rejects missing/empty credentials.
- `src/agent_runner.rs` can construct and run configured no-auth custom providers without forcing an API-key credential.
- `openai` and `openai-codex` cannot be constructed through the custom no-auth path.

**Guardrails**
- Do not change Codex backend URL/header behavior.
- Do not log or expose bearer values in tests beyond controlled fake strings already used for header assertions.
- Do not add async runtime or transport architecture changes.
- Do not use optional auth as a generic escape hatch for built-in providers.

**Verification**
- Provider unit tests asserting custom no-auth request/catalog headers omit authorization and env-var-backed custom headers include it.
- Agent-runner/provider-construction tests proving a no-auth custom provider constructs successfully and built-in `openai`/`openai-codex` reject no-auth construction paths.

### 4. Update model catalog aggregation and provider readiness for no-auth providers

**What**
- Update custom-provider loop in `load_aggregated_catalog` to attempt live discovery for no-auth providers instead of emitting missing-env readiness notices.
- Preserve stale cache fallback and per-provider failure isolation.
- Update any switch/validation path that requires configured custom provider credentials so no-auth providers with cached/live catalogs can be selected.
- Update catalog/status text so no-auth custom providers are shown as configured/ready and `API key not required`; env-var-backed providers still show missing-env diagnostics when the named env var is absent.

**References**
- `src/model_catalog.rs`
- `src/config/mod.rs`
- `src/providers/openai.rs`
- `src/tui/mod.rs`
- `src/shell.rs`

**Acceptance criteria**
- No-auth custom providers participate in `/models` or equivalent model discovery without missing-env diagnostics.
- Env-var-backed custom providers still produce missing-env notices when their named env var is absent.
- Provider listing/status diagnostics distinguish no-auth (`API key not required`) from env-var-backed missing/ready states.
- Catalog caches remain non-secret and provider-scoped.

**Guardrails**
- Do not let one provider's discovery failure block other providers.
- Do not write raw provider responses or headers into cache.
- Do not change model ID format from `provider/model-name`.

**Verification**
- Model catalog tests for no-auth custom discovery path using a fake/no-network seam where available, env-var-backed missing-env notice, stale cache fallback behavior, and provider status/listing copy for no-auth versus missing-env providers.

### 5. Replace active-login fallback string with multi-step custom provider modal state

**What**
- Add dedicated TUI state for custom provider setup, for example:
  - step enum: `Label`, `BaseUrl`, `ApiKeyEnvVar`
  - `label`, derived `provider_id`, `base_url`, `api_key_env_var`, `error`
  - helpers for advancing, back/cancel if supported, field editing, and completion payload.
- Start this state when `/login custom-provider` or `Custom Provider` is selected instead of using `ActiveLoginState.fallback_input`.
- Define state transitions:
  1. `Label`: characters edit label; `Enter` validates non-empty label and derived ID; preview provider ID; if invalid, stay with error.
  2. `BaseUrl`: characters edit base URL; `Enter` normalizes/validates via config helper; invalid stays with error.
  3. `ApiKeyEnvVar`: characters edit env var; `Enter` accepts blank as no-auth or validates non-empty env var; then checks duplicate derived ID and either opens replacement confirmation or persists.
  4. `Esc`: cancels without writing settings.
  5. Optional back key, if consistent with existing modal conventions: `Backspace` on empty field or `Shift-Tab` can move to the prior step; otherwise omit and document cancel/restart.
- Update `InputAction` with explicit custom-provider actions if needed, avoiding reuse of OAuth fallback semantics.
- After successful save, show confirmation copy containing label, derived provider ID, auth mode, and next step. For no-auth providers, do not show export instructions; for env-var-backed providers, show only the env var name and appropriate export/next-step guidance without secret values.

**References**
- `src/tui/state.rs`
- `src/tui/input.rs`
- `src/tui/mod.rs`
- `src/login.rs`
- `src/config/mod.rs`

**Acceptance criteria**
- TUI no longer asks users to type pipes or provider IDs for custom setup.
- Enter advances one valid field at a time in label → base URL → optional API-key env var order.
- Validation errors stay attached to the current step and do not persist partial config.
- Duplicate replacement confirmation still appears for the derived ID before overwrite.
- Success confirmation includes label, derived provider ID, auth mode (`API key not required` or env-var-backed), and next step.
- No-auth success confirmation omits `export ...` instructions.

**Guardrails**
- Do not mutate settings until all steps are valid and duplicate replacement is confirmed when applicable.
- Do not route custom setup text to the provider prompt or OAuth fallback path.
- Do not serialize TUI modal state into sessions.
- Do not display or request actual API-key values.

**Verification**
- TUI state/input unit tests for step advancement, validation failure staying on step, cancel, optional blank API-key step, provided env var validation, duplicate confirmation handoff, no-auth success message without export instructions, and env-var-backed success message with env var name only.

### 6. Render the readable multi-step TUI modal

**What**
- Add a dedicated renderer for custom provider setup instead of the current dense active-login text block.
- Use Ratatui 0.30-compatible deterministic rendering with `Clear`, overlay block, full-frame immutable state rendering, and explicit cursor placement if the modal field is editable.
- Include:
  - title: `Set up custom provider`
  - step counter and label: `1/3 Provider label`, `2/3 Base URL`, `3/3 API key environment variable`
  - focused prompt and current input
  - helper text for each step
  - derived provider ID preview after label entry, e.g. `Provider ID: local-llama`
  - validation error area
  - save/cancel affordances, e.g. `Enter: continue/save  Esc: cancel`
  - no-auth explanation on step 3: `Optional. Leave blank if this provider does not require an API key.`
- Update replacement confirmation render text to handle no-auth display, e.g. `API key: not required` instead of empty env var.
- Update any provider status/listing render copy to distinguish no-auth from env-var-backed providers.

**References**
- `src/tui/render.rs`
- `src/tui/state.rs`
- `src/tui/theme.rs`
- `.agents/skills/ratatui-rust-development/references/rendering-layout-widgets.md`

**Acceptance criteria**
- Modal is readable at normal terminal sizes and avoids pipe-delimited copy.
- Render output includes step counter, prompt, help, preview, errors, and cancel/save instructions.
- No-auth providers render as `API key not required` in setup, replacement, and status/listing surfaces.
- Small terminal behavior remains safe: no panics, no invalid rect math.

**Guardrails**
- Do not perform IO, config writes, network calls, or validation with side effects from render code.
- Do not print direct ANSI/stdout output from TUI render paths.
- Keep rendering deterministic and testable.

**Verification**
- Render tests with `TestBackend`/buffer assertions for all three steps, validation error display, no-auth optional text, duplicate confirmation no-auth wording, status/listing no-auth copy, and success confirmation copy.

### 7. Preserve duplicate replacement flow with optional auth payloads

**What**
- Update `CustomProviderReplacementConfirmationState` to store optional env var/no-auth mode.
- On completion, if derived ID already exists, show existing replacement confirmation with derived ID and new metadata.
- On confirm, persist via updated `configure_custom_provider`; on cancel, close confirmation and clear custom provider modal state without changing existing provider.
- Ensure replacement confirmation and post-confirm success copy accurately report auth mode and never render an empty env var as if it were required.

**References**
- `src/tui/state.rs`
- `src/tui/input.rs`
- `src/tui/mod.rs`
- `src/tui/render.rs`
- `src/config/mod.rs`

**Acceptance criteria**
- Existing provider is not overwritten until user presses Enter on replacement confirmation.
- Replacement can save either env-var-backed or no-auth metadata.
- Cancel leaves existing provider unchanged and clears transient input.
- Confirmation text displays `API key not required` for no-auth and env var name for env-var-backed providers.

**Guardrails**
- Do not lose current replacement confirmation behavior for env-var-backed providers.
- Do not keep stale modal state after confirm/cancel.

**Verification**
- TUI/app tests for duplicate derived ID opening confirmation, confirm overwrite, cancel preserving existing settings, no-auth display/persistence, and env-var-backed replacement display.

### 8. Align classic shell custom-provider setup with optional env var if needed

**What**
- Inspect current classic interactive setup path for `/login custom-provider` prompts.
- If it requires non-empty API-key env var, change only the API-key env var prompt/validation to allow blank as no-auth while keeping provider ID/label/base URL behavior intact.
- If no classic prompt path exists beyond TUI/custom internals, ensure shell error/documentation remains truthful.
- Update shell success/status copy to include label, derived or provided provider ID, auth mode, and next step; omit export instructions for no-auth providers.

**References**
- `src/shell.rs`
- `src/login.rs`
- `src/config/mod.rs`
- `README.md`

**Acceptance criteria**
- Shell and TUI write the same config shape for env-var-backed and no-auth custom providers.
- Shell flow does not ask for or store API-key values.
- Shell success copy does not instruct users to export an env var for no-auth providers.

**Guardrails**
- Do not broaden classic shell UX beyond optional-auth consistency.
- Avoid changing unrelated slash-command behavior.

**Verification**
- Shell/login tests for blank env var no-auth setup if classic prompt code exists; otherwise tests around shared `configure_custom_provider` cover consistency.
- Tests/assertions for shell success copy for no-auth and env-var-backed paths.

### 9. Update user-facing documentation and stale text

**What**
- Update README custom-provider sections to describe:
  - TUI multi-step flow: label, base URL, optional API-key env var
  - provider ID derived from label
  - blank API-key env var means no Authorization header
  - env-var-backed custom providers still read only the named var at runtime
  - no-auth providers are configured/ready without an API key
  - no secret persistence guarantee
  - duplicate/replacement behavior if documented
- Update examples to show at least one no-auth local provider and one env-var-backed provider without storing secret values.
- Search for and update stale user-facing strings/tests that still mention pipe-delimited setup, required custom-provider env vars, or export instructions for no-auth providers.

**References**
- `README.md`
- `src/tui/render.rs`
- `src/tui/mod.rs`
- `src/shell.rs`
- `src/model_catalog.rs`
- `docs/prd/0022-custom-provider-tui-setup-ux-refinement.md`
- `docs/adr/0015-optional-auth-for-custom-openai-compatible-providers.md`

**Acceptance criteria**
- README no longer says custom providers are ready only when the env var exists.
- Docs explain when to leave the API-key env var blank.
- Docs preserve OpenAI Codex OAuth isolation and no-secret warnings.
- Repository-wide stale-text search finds no remaining pipe-delimited custom-provider setup instructions and no no-auth path that tells users to export an API-key env var.

**Guardrails**
- Do not modify PRD/ADR status as part of implementation unless separately requested.
- Do not include real-looking secrets in examples.
- Do not make no-auth sound available for built-in OpenAI or OpenAI Codex providers.

**Verification**
- Manual doc review plus repository-wide textual checks, for example:
  - `rg "pipe|\|.*API_KEY|api_key_env_var|export .*API|not ready|set .*API" README.md src tests`
  - Confirm remaining matches are either intentional env-var-backed documentation/tests or internal schema names.

### 10. Final focused verification

**What**
- Re-read modified files and run targeted then broad Rust checks.
- Manually smoke the TUI flow in an isolated `MC_HOME` if terminal access is practical.
- Include targeted test coverage for schema compatibility, agent-runner no-auth construction, provider status/listing copy, success messages, TUI transitions, and no-auth request/catalog headers before broad checks.

**References**
- All modified files above
- `Cargo.toml`
- `README.md`

**Acceptance criteria**
- Formatting, compile checks, tests, and clippy pass.
- Automated coverage includes config/auth, serde compatibility, agent-runner construction, provider headers, model catalog, provider status/listing diagnostics, TUI state/input/render transitions, success messages, duplicate confirmation, docs-sensitive behavior where practical, and README updates.
- Any unverified live network behavior is explicitly reported.

**Guardrails**
- Do not run live provider/network smoke tests by default unless credentials/endpoints are intentionally supplied.
- Do not use `cargo run --bin mc`; the shipped binary is `magi-code`.

**Verification commands**
```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

Optional manual smoke:
```sh
MC_HOME=$(mktemp -d) cargo run --bin magi-code -- --tui
# In TUI: /login → Custom Provider → label "Local Llama" → http://localhost:11434/v1 → blank API-key env var → confirm.
# Then inspect $MC_HOME/settings.json for no API-key value and no api_key_env_var string when blank/no-auth is saved.
```

## Required Blocker Checklist

- [x] Plan includes `src/agent_runner.rs` updates for no-auth custom provider construction.
- [x] Plan explicitly accepts no-auth only for existing/configured custom providers and rejects it for `openai`/`openai-codex`.
- [x] Plan specifies schema compatibility: non-empty env var remains env-var-backed; omitted field means no-auth; empty/whitespace settings field is normalized/interpreted as no-auth; serialization omits empty strings for no-auth.
- [x] Plan includes provider listing/status diagnostics for no-auth providers: configured/ready/API key not required, while env-var-backed providers retain missing-env diagnostics.
- [x] Plan includes success confirmation copy: label, derived provider ID, auth mode, next step; no export instructions for no-auth.
- [x] Plan requires exhaustive `ProviderCredential` match/call-site review and stale-text searches.
- [x] Plan requires targeted tests for serde compatibility, agent-runner no-auth provider construction, provider status/listing copy, success messages, TUI transitions, and no-auth request/catalog headers.

## Open Risks / Unknowns

- Existing `AuthState::Ready` currently carries a credential; adding `ProviderCredential::NoAuth` may be cleaner than special-casing `None`, but it touches more match arms and requires exhaustive call-site updates.
- Provider catalog discovery for no-auth local endpoints may fail if the endpoint does not implement `/v1/models`; stale-cache/error isolation should handle this, but live compatibility remains endpoint-specific.
- Exact back-navigation key is not established in existing modals; safest v1 is `Esc` cancel and restart unless a consistent keybinding is already available.
- Option-based serde compatibility should be tested carefully because older settings have a required string field and manual configs may contain empty strings.

## Readiness for Review

This plan is ready for a second implementation-plan review. It is scoped to the TUI custom-provider setup UX, optional custom-provider auth semantics, focused tests, and README updates. It now covers optional-auth execution call sites, schema/status compatibility, success copy, stale-text cleanup, and targeted verification for the previously identified blockers.
