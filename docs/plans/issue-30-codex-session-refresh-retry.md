# Plan: Issue 30 Codex Session Refresh Retry

## Objective
Fix GitHub issue #30: when `openai-codex` returns the specific ChatGPT backend 401 body `Your ChatGPT session expired before this request finished.` from `https://chatgpt.com/backend-api/codex/responses`, refresh ChatGPT OAuth credentials through existing auth flow and retry the same provider request once. If refresh or retry fails, return actionable login guidance.

## Issue Summary
- **Issue:** #30 — Auto-refresh ChatGPT session and retry expired Codex requests.
- **State/label:** OPEN, `bug`.
- **Impact:** long-running Codex responses can fail after ChatGPT session expiry even when stored refresh credentials may recover the session.
- **Acceptance criteria from issue:** detect exact expired-session 401, refresh auth, retry original request once, avoid retry loops, preserve request semantics, cover success and failure tests.

## Prerequisite Evidence
- `gh auth status`: passed for `github.com` account; token output redacted by `gh`.
- `git rev-parse --is-inside-work-tree`: `true`.
- `gh issue view 30`: fetched title/body/acceptance criteria.
- `git status --short --branch`: `## issue-30...origin/main`, no dirty files before plan creation.

## PRD / ADR Trigger Decision
- **PRD:** skip. `docs/prd/README.md` says skip bugfix restoring existing behavior; issue is labeled `bug` and restores recoverable auth behavior, no new product scope or user-facing surface.
- **ADR:** skip unless implementation discovers a need to alter provider/runtime architecture. `docs/adr/README.md` says skip bugfix within existing patterns; planned fix stays inside existing blocking provider/auth boundaries and adds no dependency or persistence format.

## Current Evidence
- `src/providers/mod.rs` defines `CODEX_RESPONSES_URL` as `https://chatgpt.com/backend-api/codex/responses`.
- `src/providers/openai.rs` builds Codex request headers/body in `OpenAiCodexProvider::build_http_request`, then streams through `stream_with_transport`.
- `src/providers/transport.rs` converts non-success HTTP responses into `ProviderError::http_status(status, message)` after reading a bounded redacted body.
- `src/providers/error.rs` treats 401 as non-retryable; existing generic retry intentionally does not retry normal auth failures.
- `src/agent_runner.rs` refreshes Codex credentials before each top-level run via `login::codex_credential_from_store`, then creates `OpenAiCodexProvider` with a static access token/account id.
- `src/login.rs::codex_credential_from_store` only refreshes when stored token is near expiry. After this issue's in-flight session-expired 401, calling it again may return the same token if `expires` still looks valid; implementation needs a force-refresh path using stored refresh token.

## Tasks

### 1. Add failing provider regression tests first
- **What:** Add tests that prove exact Codex session-expired 401 triggers refresh + one retry only before provider semantic progress, while generic 401 remains terminal.
- **References:**
  - `src/providers/mod.rs` test module (`ScriptedTransport`, `CapturingTransport`, retry tests)
  - `src/providers/openai.rs` (`OpenAiCodexProvider`, `stream_with_transport`)
  - `src/providers/error.rs` (`ProviderError`)
- **Acceptance criteria:**
  - New test `codex_session_expired_401_refreshes_and_retries_once` fails before implementation, passes after.
  - Test scripts first transport attempt as `ProviderError::http_status(401, ...)` containing `CODEX_RESPONSES_URL` and exact message, then success chunk `data: [DONE]\n\n`.
  - Test uses fake refresh callback returning new token/account; no live network or real credentials.
  - Assert exactly two HTTP attempts and exactly one refresh callback invocation.
  - Assert retry request body equals original request body; only auth/account headers change.
  - New test `codex_session_expired_401_refresh_failure_returns_actionable_login_error` covers callback error and confirms no second HTTP attempt.
  - New test `codex_session_expired_401_after_semantic_progress_does_not_refresh_or_retry` scripts one Codex attempt that emits semantic progress (for example `data: {"delta":"partial"}\n\n`) before returning exact expired-session 401; assert exactly one HTTP attempt, zero refresh callback invocations, retained partial event, and no retry success chunk consumed.
  - Existing `provider_does_not_retry_non_retryable_http_status` stays valid for custom/non-Codex 401.
- **Guardrails:**
  - Do not use real OAuth tokens, account ids, or live ChatGPT backend.
  - Do not make all 401 statuses retryable.
  - Do not retry after `stream_attempt` reports `made_semantic_progress`; this preserves existing single-attempt behavior after partial text/tool progress.
  - Do not weaken failed-body redaction tests.
- **Verification:**
  - `cargo test codex_session_expired_401_refreshes_and_retries_once`
  - `cargo test codex_session_expired_401_refresh_failure_returns_actionable_login_error`
  - `cargo test codex_session_expired_401_after_semantic_progress_does_not_refresh_or_retry`
  - `cargo test provider_does_not_retry_non_retryable_http_status`

### 2. Expose typed HTTP-status error details for targeted detection
- **What:** Add narrow `ProviderError` accessors/predicate support so Codex code can detect status 401 without string-only retry classification.
- **References:**
  - `src/providers/error.rs`
  - `src/providers/openai.rs`
  - `src/providers/mod.rs` tests
- **Acceptance criteria:**
  - Add crate-private accessors such as `ProviderError::http_status_code(&self) -> Option<u16>` and `ProviderError::message(&self) -> &str`, or an equivalent predicate helper.
  - Add helper/predicate for exact Codex session-expired 401: status `401`, message contains sanitized `CODEX_RESPONSES_URL`, and message contains exact issue text `Your ChatGPT session expired before this request finished.`.
  - Existing retryability remains unchanged: normal 401 stays non-retryable.
- **Guardrails:**
  - Do not expose sensitive response bodies outside existing redacted error message path.
  - Do not infer expiry from broad substrings like `Unauthorized` alone.
  - Do not affect custom provider auth failures.
- **Verification:**
  - `cargo test provider_http_status_retryability_is_scoped`
  - `cargo test codex_session_expired_401_refreshes_and_retries_once`

### 3. Add forced Codex OAuth refresh helper
- **What:** Add a login/auth helper that refreshes `openai-codex` credentials even when stored access-token expiry still appears valid.
- **References:**
  - `src/login.rs` (`codex_credential_from_store`, `refresh_token`, `persist_token`)
  - `src/config/auth.rs` (`AuthProviderRecord::OAuth`)
  - `src/config/mod.rs` auth readiness tests if helper needs config coverage
- **Acceptance criteria:**
  - Add crate-private function, e.g. `force_refresh_codex_credential_from_store(paths: &McPaths) -> anyhow::Result<ProviderCredential>`.
  - Function reads provider-keyed auth for `openai-codex`, requires non-empty refresh token, calls existing `refresh_token`, persists token through existing `persist_token`, returns `ProviderCredential::OAuth { access, account_id }`.
  - Add shared crate-private login guidance constant, e.g. `OPENAI_CODEX_RELOGIN_GUIDANCE: &str = "openai-codex OAuth credentials need re-login; run /login openai-codex"`, and reuse it for missing refresh token, refresh callback failure wrapping, and no-callback expired-session handling.
  - Add no-network unit test `force_refresh_codex_credential_bypasses_future_expiry_and_persists_returned_identity`: seed temp auth with a still-valid future `expires`, old access token, old account id, and refresh token; inject/stub token exchange returning new access/account; assert exchange was called despite future expiry, returned credential uses new access/account, `auth.json` persists new access/account, and no real network request occurs.
  - Existing near-expiry refresh behavior in `codex_credential_from_store` remains unchanged.
- **Guardrails:**
  - Do not add new credential fields or change `auth.json` format.
  - Do not read OAuth credentials from `settings.json`, `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key`.
  - Do not log or fixture real access/refresh tokens.
  - Do not let the forced-refresh test call `https://auth.openai.com` or any live endpoint; use a small injectable token-exchange helper only inside login tests if needed.
- **Verification:**
  - `cargo test provider_status_expired_without_refresh_needs_relogin`
  - `cargo test persist_token_preserves_previous_refresh_when_response_omits_replacement`
  - `cargo test force_refresh_codex_credential_bypasses_future_expiry_and_persists_returned_identity`
  - Add a small no-network unit test for missing refresh-token fallback if feasible without refactoring token exchange.

### 4. Inject one-shot refresh into Codex provider construction
- **What:** Give `OpenAiCodexProvider` a Codex-only refresh callback supplied by `agent_runner`, while preserving the existing `new(...)` constructor for tests and non-refresh use.
- **References:**
  - `src/providers/openai.rs` (`OpenAiCodexProvider` fields/constructors, `build_http_request`, `stream_cancellable`)
  - `src/agent_runner.rs` (`provider_from_selection`, `run_provider_once_streaming`)
  - `src/providers/mod.rs` tests constructing `OpenAiCodexProvider::new`
- **Acceptance criteria:**
  - Existing `OpenAiCodexProvider::new(model, access, account_id, transport)` remains source-compatible.
  - Add method/constructor such as `with_auth_refresh(...)` accepting a `Send + Sync + 'static` callback returning refreshed access token and account id.
  - Preserve `OpenAiCodexProvider<T>` `Clone` and `Debug` safety: do not require callback closures to implement `Clone` or `Debug`; store them behind a small cloneable wrapper such as `Option<Arc<dyn Fn() -> anyhow::Result<CodexRefreshedAuth> + Send + Sync>>` with custom/redacted `Debug`, or write a manual `Debug` impl that omits callback internals.
  - `agent_runner.rs` passes a callback only for `OPENAI_CODEX_PROVIDER` that calls the forced refresh helper with cloned `config.paths`.
  - Custom providers continue using `OpenAiCompatibleProvider`; no custom provider receives Codex OAuth refresh behavior.
- **Guardrails:**
  - Keep runtime blocking/synchronous.
  - Do not couple generic custom provider transport to Codex OAuth.
  - Do not store refresh callbacks in serialized session/provider request structures.
  - Do not make callback trait objects leak secrets through derived `Debug`; debug output must show only provider/model/callback-present metadata, never tokens/account ids.
- **Verification:**
  - `cargo test codex_compatible_request_construction_targets_chatgpt_backend`
  - `cargo test codex_token_is_not_routed_to_standard_openai_endpoint`
  - `cargo test custom_provider_from_config_uses_selected_endpoint_mode`

### 5. Implement bounded refresh + retry semantics
- **What:** On exact Codex session-expired 401 before streamed events, force-refresh auth and retry the same request once.
- **References:**
  - `src/providers/openai.rs` (`OpenAiCodexProvider::stream_cancellable`, `stream_with_transport`, `build_http_request`)
  - `src/providers/error.rs`
  - `src/providers/transport.rs` for error body shape/redaction
- **Acceptance criteria:**
  - First Codex attempt builds request with current token/account id.
  - If attempt fails with exact session-expired 401, call refresh callback once.
  - Retry builds a new `HttpRequest` from the same `ProviderRequest` and refreshed token/account id; request body and model/tool/conversation semantics remain identical.
  - No second refresh occurs if retry also fails; returned error says automatic refresh/retry failed and includes the shared `OPENAI_CODEX_RELOGIN_GUIDANCE` text.
  - If no refresh callback exists, exact error returns shared actionable manual login guidance without looping.
  - Exact expired-session 401 after any semantic progress returns without refresh/retry, preserving existing single-attempt partial-progress behavior.
  - Generic retry behavior for 408/429/5xx remains unchanged and still bounded by `PROVIDER_STREAM_MAX_ATTEMPTS`.
- **Guardrails:**
  - Do not retry after partial provider semantic progress; check `made_semantic_progress == false` before invoking Codex auth refresh.
  - Do not retry normal 401/403 auth failures or custom-provider failures.
  - Do not mutate `ProviderRequest` between attempts.
  - Do not include bearer tokens, refresh tokens, or account ids in errors/tests.
- **Verification:**
  - `cargo test codex_session_expired_401_refreshes_and_retries_once`
  - `cargo test codex_session_expired_401_refresh_failure_returns_actionable_login_error`
  - `cargo test codex_session_expired_401_after_semantic_progress_does_not_refresh_or_retry`
  - `cargo test provider_retries_retryable_http_status_before_events`
  - `cargo test provider_does_not_retry_non_retryable_http_status`
  - `cargo test custom_responses_failure_diagnostic_redacts_secrets`

### 6. Update changelog and PR material
- **What:** Document bugfix and prepare PR text linked to issue #30.
- **References:**
  - `CHANGELOG.md`
  - GitHub issue #30
- **Acceptance criteria:**
  - Add concise bugfix entry matching nearby changelog style, no secrets or raw credential payloads.
  - PR body includes `Closes #30`, summary, tests run, and risk note for auth-refresh path.
  - Commit message follows recent repository pattern after inspecting `git log --oneline -5`.
- **Guardrails:**
  - Do not mention `mc` as in-repo binary; shipped binary is `magi-code`.
  - Do not paste full auth error bodies if they could include secrets; use redacted messages.
- **Verification:**
  - `git diff -- CHANGELOG.md`
  - `gh pr create --fill` or explicit title/body with `Closes #30` after tests pass and branch is pushed.

## Final Verification Plan
Run after implementation:

```bash
cargo fmt --check
cargo test codex_session_expired_401_refreshes_and_retries_once
cargo test codex_session_expired_401_refresh_failure_returns_actionable_login_error
cargo test codex_session_expired_401_after_semantic_progress_does_not_refresh_or_retry
cargo test force_refresh_codex_credential_bypasses_future_expiry_and_persists_returned_identity
cargo test provider_does_not_retry_non_retryable_http_status
cargo test provider_retries_retryable_http_status_before_events
cargo test custom_responses_failure_diagnostic_redacts_secrets
cargo test provider_http_status_retryability_is_scoped
cargo test
cargo clippy -- -D warnings
```

Optional smoke check if credentials available and maintainer wants live validation:

```bash
cargo run --bin magi-code -- --help
```

Do not run live Codex auth refresh smoke test in automation unless using a disposable authenticated test account; unit coverage should prove retry contract without network.

## PR / Commit Plan
1. Implement tests first and confirm targeted tests fail for expected reason.
2. Implement helper/accessor/shared login guidance/refresh callback/retry path.
3. Re-run targeted tests, then full verification plan.
4. Review diff for dead imports/unused exports; remove any unused helper or export.
5. Commit with focused message, e.g. `fix: retry expired codex sessions after refresh`.
6. Push branch and open PR with `Closes #30` in body.

## Risks / Blockers
- **Observed:** current auth refresh helper may return same access token when expiry is still valid; force refresh is required for this issue.
- **Inferred:** backend session expiry can happen independently of JWT `expires`, so expiry-time-only refresh is insufficient.
- **Unknown:** exact OAuth refresh failure body from OpenAI auth endpoint; plan should keep current bounded/actionable token exchange error and avoid body logging.
- **Risk:** adding refresh callback to public-ish provider struct can break tests or derives if constructor compatibility and `Clone`/`Debug` behavior are not preserved; keep `new(...)` unchanged and hide callback internals from debug output.
- **Risk:** over-broad 401 detection could hide real auth failures; match status + Codex endpoint + exact message only.
