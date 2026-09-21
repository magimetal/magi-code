# Implementation Plan: `/login` and OpenAI Codex OAuth

## Objective

Implement PRD-0016 and ADR-0012: add a first-class `/login` command in the classic interactive shell and Mission Control TUI, expose an extensible login provider list with OpenAI Codex as the only v1 provider, run a ChatGPT-account OAuth authorization-code + PKCE flow with loopback callback and manual fallback, persist provider-keyed OpenAI Codex OAuth credentials privately under `MC_HOME`/`~/.mc/auth.json`, and refresh credentials before OpenAI Codex provider/model-discovery use.

## Source Evidence and Constraints

- Product requirements: `docs/prd/0016-login-command-and-openai-codex-chatgpt-oauth.md`.
- Architecture decision: `docs/adr/0012-openai-codex-oauth-callback-and-token-lifecycle.md`.
- Observed PI reference evidence: `packages/ai/src/utils/oauth/openai-codex.ts` uses auth-code + PKCE, authorize URL `https://auth.openai.com/oauth/authorize`, token URL `https://auth.openai.com/oauth/token`, redirect `http://localhost:1455/auth/callback` / loopback host default `127.0.0.1`, scope `openid profile email offline_access`, client id `app_EMoamEEZ73f0CkXaXp7hrann`, parameters `id_token_add_organizations=true`, `codex_cli_simplified_flow=true`, `originator=pi`, manual fallback with redirect URL/code and state validation, provider-keyed `auth.json` OAuth storage, `0600` permissions, and refresh of expired tokens.
- Repository guidance read: `src/AGENTS.md`, `src/tui/AGENTS.md`, `src/providers/AGENTS.md`, `src/tools/AGENTS.md`.
- Current code anchors inspected:
  - Commands: `src/commands/mod.rs` currently registers only `/new`, `/model`, `/quit`.
  - Classic shell: `src/shell.rs` parses slash commands and dispatches `handle_builtin`.
  - TUI: `src/tui/mod.rs` has model-catalog event flow and rejects unsupported slash commands except `/new`, `/model`, `/quit`; `src/tui/state.rs`, `src/tui/input.rs`, `src/tui/render.rs` contain existing model-picker modal patterns.
  - Auth/config: `src/config/mod.rs` has `AuthProviderRecord::OAuth { access, refresh, expires, accountId }`, private `read_auth`/`write_auth`, `0600` auth writes, symlink/insecure mode rejection, but runtime `ProviderCredential::OAuth` keeps only `access` and `account_id`.
  - Provider runner: `src/agent_runner.rs` separates `openai` API-key transport from `openai-codex` OAuth transport.
  - Model discovery: `src/model_catalog.rs` uses `AuthState`/runtime credential path and will need refresh-before-use integration.
- Constraints:
  - Plan only. Do not implement in this dispatch.
  - Do not run build, lint, format, or test commands during planning.
  - Keep v1 provider scope to OpenAI Codex while modeling narrow future-provider extensibility.
  - Keep runtime synchronous/blocking; do not introduce Tokio or async runtime.
  - Do not store or display OAuth access tokens, refresh tokens, authorization codes, ID tokens, account ids, bearer headers, raw token responses, or callback URLs containing codes except where a user manually pastes input into a non-persisted flow that is immediately redacted.
  - Preserve ADR-0006 separation: `openai` API keys never authenticate `openai-codex`; Codex OAuth never routes to standard OpenAI Responses API.

## Current Gaps

- `/login` is absent from the command registry and tests explicitly expect it to be absent.
- TUI autocomplete and command submission only handle `/new`, `/model`, `/quit`; unknown slash commands are rejected or treated as unsupported instead of opening login UI.
- Existing modal infrastructure is model-picker-specific and must be generalized or paralleled for login provider selection.
- Durable auth storage already supports the OAuth shape, but there is no safe merge helper dedicated to writing a provider record after login.
- Runtime credentials drop refresh/expires; provider calls and model discovery cannot refresh before use.
- No OAuth domain exists for PKCE, state validation, loopback callback, manual fallback parsing, token exchange, token response normalization, or redaction.
- README documents only current `/new`, `/model`, `/quit` parity and manual provider credentials.

## Proposed File-Level Impact

- `Cargo.toml`: add only minimal dependencies if needed for OAuth implementation (for example `rand` or `url`) after checking std/existing crates first.
- `src/commands/mod.rs`: add `/login` registry metadata and command kind.
- `src/shell.rs`: dispatch classic `/login`, provider argument/status handling, interactive terminal instructions, manual fallback input path, and safe diagnostics.
- `src/cli/interactive.rs`: wire any shell callback/context needed by `/login` without changing print mode semantics.
- `src/login.rs` or `src/auth_login.rs` (new): provider list, login provider trait/enum, OpenAI Codex OAuth flow orchestration, status model, and testable interfaces.
- `src/oauth.rs` or `src/login/oauth.rs` (new): PKCE/state generation, authorization URL construction, callback listener/parser, manual fallback parser, token/refresh exchange types, and redaction helpers.
- `src/config/mod.rs`: expose focused safe auth merge/update helpers and full OAuth lifecycle read access without leaking secrets into `ProviderCredential` debug or logs.
- `src/providers/` and `src/model_catalog.rs`: insert refresh-before-use lifecycle for OpenAI Codex before provider calls and model discovery.
- `src/agent_runner.rs`: call refreshed Codex credential path while preserving transport separation.
- `src/tui/mod.rs`: recognize `/login`, open login provider modal, execute selected login on the existing worker/background path, and surface progress/status events.
- `src/tui/state.rs`: add display-only login modal state, provider status, selection, scroll, progress/error text, cancel behavior.
- `src/tui/input.rs`: handle login modal Up/Down/Enter/Escape and return a login selection action.
- `src/tui/render.rs`: render login provider modal using existing overlay patterns without showing secrets.
- `src/tui/autocomplete.rs` or existing candidate wiring in `src/tui/mod.rs`: include `/login` autocomplete.
- `src/output.rs` / display diagnostics if needed: extend redaction for OAuth codes, bearer headers, account ids, JWT-like strings, and callback URLs with `code`.
- `README.md`: document `/login`, OpenAI Codex scope, browser URL flow, auth location, private-token handling, and limitations.
- Tests: module-local tests in `commands`, `shell`, `config`, `login/oauth`, `providers`/`model_catalog`, and `tui`; integration coverage in `tests/foundation.rs` only where end-to-end command behavior is clearer.

## Phase 0 — Governance and implementation readiness

### Task 0.1: Confirm document status before coding

- **What:** Before implementation starts, confirm `docs/prd/0016-login-command-and-openai-codex-chatgpt-oauth.md` status is acceptable for code execution and `docs/adr/0012-openai-codex-oauth-callback-and-token-lifecycle.md` is Accepted.
- **References:** `docs/prd/0016-login-command-and-openai-codex-chatgpt-oauth.md`, `docs/adr/0012-openai-codex-oauth-callback-and-token-lifecycle.md`.
- **Acceptance criteria:**
  - ADR-0012 is Accepted.
  - If local governance requires PRD Active status before implementation, stop and request a `DOCUMENT_AUTHORING` dispatch to move PRD-0016 to Active.
- **Guardrails:**
  - Do not edit PRD/ADR status in a code execution dispatch unless explicitly assigned `DOCUMENT_AUTHORING`.
  - Do not start code changes if governance blocks execution.
- **Verification:**
  - Manual read of the two documentation files before coding.

### Task 0.2: Re-read local guidance for touched trees

- **What:** Re-read required AGENTS files and any newly discovered child instructions before editing.
- **References:** `AGENTS.md`, `AGENTS_CUSTOM.md`, `src/AGENTS.md`, `src/tui/AGENTS.md`, `src/providers/AGENTS.md`, `src/tools/AGENTS.md`, and child docs in touched directories.
- **Acceptance criteria:**
  - Implementation follows synchronous Rust runtime and TUI display-state-only constraints.
  - No hidden child instruction is missed for modified trees.
- **Guardrails:**
  - Do not mutate provider, TUI, config, or tool-adjacent files without reading their applicable guidance first.
- **Verification:**
  - Evidence in execution notes listing guidance files read.

## Phase 1 — Login provider domain and slash command registration

### Task 1.1: Add `/login` to the command registry

- **What:** Add `BuiltInCommand::Login`, include it in `BuiltInCommand::ALL`, define description text, and update command registry tests.
- **References:** `src/commands/mod.rs`, PRD-0016 acceptance criteria for command recognition.
- **Acceptance criteria:**
  - `CommandRegistry::mvp().get("/login")` returns a built-in login command.
  - Registry list order remains deterministic.
  - Tests no longer assert `/login` is absent.
- **Guardrails:**
  - Do not reintroduce out-of-scope commands such as `/logout`, `/session`, or `/resume`.
  - Do not make skill commands part of this feature.
- **Verification:**
  - `cargo test commands::tests::slash_command_registry_contains_new_model_login_and_quit` or exact updated test name.

### Task 1.2: Create a data-driven login provider list

- **What:** Add a small login-provider domain containing provider id, display label, description, credential type, supported status labels, and handler mapping. Include only `openai-codex` in v1.
- **References:** new `src/login.rs` or `src/login/mod.rs`; `src/providers/mod.rs` constants; `src/config/mod.rs` auth status helpers.
- **Acceptance criteria:**
  - Provider list returns exactly OpenAI Codex in v1 with label `OpenAI Codex` and provider id `openai-codex`.
  - Status derivation distinguishes credential presence/readiness as `configured/refreshable`, `missing`, or `needs re-login` without hard-failing merely because the access token is expired when a refresh token is present.
  - Expired access token plus valid refresh token displays as refreshable/configured and defers refresh failure to the lifecycle service.
  - Adding a future provider would require adding provider metadata and handler wiring, not rewriting slash parsing or TUI state.
- **Guardrails:**
  - Do not implement other providers.
  - Do not make OAuth endpoint/client metadata configurable in `settings.json` for v1.
  - Do not store status in sessions/settings; compute it from auth state/auth file.
- **Verification:**
  - Unit tests for provider list contents, OpenAI Codex metadata, status derivation from missing/valid/expired-refreshable/expired-without-refresh/malformed OAuth records, and secret-free debug/display strings.

### Task 1.3: Route classic shell `/login` without submitting prompt text

- **What:** Update `ShellAction`/`handle_builtin` flow so `/login` is a built-in command, not a model prompt. Support no-argument provider listing/selection for v1 and optional direct `/login openai-codex`.
- **References:** `src/shell.rs`, `src/cli/interactive.rs`, `src/commands/mod.rs`.
- **Acceptance criteria:**
  - `handle_line("/login", commands)` returns a built-in action, not `Prompt`.
  - `handle_line("/login openai-codex", commands)` preserves the argument for the login handler.
  - Unknown `/login something-else` returns an actionable provider error.
  - Shell diagnostics are redacted before recording session diagnostics.
- **Guardrails:**
  - Do not run OAuth from `handle_line`; parsing stays pure/testable.
  - Do not affect print mode or trailing prompt behavior.
  - Do not persist browser URLs, pasted callback URLs, or auth codes to JSONL session events.
- **Verification:**
  - Unit tests for shell parsing, no provider submission, direct provider argument, unsupported provider diagnostic, and diagnostic redaction.

## Phase 2 — OAuth protocol implementation for OpenAI Codex

### Task 2.1: Implement PKCE/state generation and authorization URL construction

- **What:** Add testable OAuth helpers for PKCE verifier/challenge, random state, optional nonce/correlation value, and authorization URL construction using ADR-0012 metadata.
- **References:** new `src/login/oauth.rs`; ADR-0012 Decision; PI evidence in caller context; `Cargo.toml` for any minimal dependency additions.
- **Acceptance criteria:**
  - Authorization URL uses endpoint `https://auth.openai.com/oauth/authorize`.
  - URL includes response type `code`, PKCE S256 challenge, state, redirect URI `http://127.0.0.1:1455/auth/callback`, scope `openid profile email offline_access`, client id `app_EMoamEEZ73f0CkXaXp7hrann`, `id_token_add_organizations=true`, `codex_cli_simplified_flow=true`, and `originator=pi` unless implementation verification proves a metadata adjustment is required.
  - State and verifier are high-entropy per attempt.
  - Debug output for attempt structs redacts verifier/state-sensitive material where appropriate.
- **Guardrails:**
  - Do not copy unverified product requirements from TypeScript beyond ADR/PRD-approved metadata.
  - Do not log PKCE verifier, authorization code, callback URL containing `code`, access token, refresh token, ID token, or account id.
  - Do not use weak deterministic randomness in production code.
- **Verification:**
  - Unit tests for URL parameter presence using sanitized fixture state/challenge.
  - Unit tests proving generated verifier/challenge format and state uniqueness/non-empty behavior.
  - Unit tests proving formatted diagnostics do not include verifier or code-like values.

### Task 2.2: Implement loopback callback capture with timeout/cancel

- **What:** Implement a blocking local loopback listener that binds `127.0.0.1:1455`, accepts `/auth/callback`, parses `code`, `state`, and error parameters, validates state, returns a small browser response page, and supports timeout/cancel.
- **References:** new `src/login/oauth.rs`; `src/shell.rs`; `src/tui/mod.rs`; ADR-0012 callback decision.
- **Acceptance criteria:**
  - Happy path returns an authorization code only after exact state match.
  - Denied consent/provider error returns actionable non-secret diagnostics.
  - Wrong path, missing code, malformed query, and state mismatch are rejected.
  - Bind failure reports a fallback-eligible port conflict diagnostic.
  - Timeout/cancel returns control without writing credentials.
- **Guardrails:**
  - Bind only loopback, not `0.0.0.0`.
  - Do not include raw callback query in logs, errors, transcripts, or TUI state.
  - Do not keep the listener alive after success/cancel/timeout.
- **Verification:**
  - Unit/integration-style local tests using synthetic HTTP callback requests to a test listener where feasible.
  - Tests for bind failure or parser fallback if direct bind conflict is hard to make deterministic.
  - Tests for wrong state/missing code/provider error redaction.

### Task 2.3: Implement manual fallback parsing through sensitive no-history input

- **What:** Add a fallback path that accepts a pasted redirect URL or authorization code through a controlled sensitive input reader, extracts/validates `code` and `state` when URL-shaped, and redacts all pasted input in diagnostics.
- **References:** new `src/login/oauth.rs`; `src/shell.rs`; `src/tui/mod.rs`; ADR-0012 manual fallback.
- **Acceptance criteria:**
  - Pasted redirect URL with matching state is accepted.
  - Pasted redirect URL with mismatched/missing state is rejected.
  - Raw code fallback is accepted only when the UX has clearly scoped it to the active login attempt.
  - Classic shell fallback uses a sensitive/no-history read path where practical, bypassing rustyline history rather than reading fallback input as a normal REPL line.
  - TUI fallback uses transient input state that is cleared immediately after parse/exchange and is excluded from sessions, diagnostics, transcripts, and snapshots.
  - Diagnostics show placeholders such as `<redacted-code>` and never echo full pasted URLs with query strings.
- **Guardrails:**
  - Do not append pasted callback/code input to rustyline history; if the platform/terminal makes true no-history impossible, block the fallback path or require an explicit documented limitation before implementation proceeds.
  - Do not persist fallback input to sessions, diagnostics, TUI state beyond the active transient prompt, transcripts, snapshots, or test golden output.
- **Verification:**
  - Unit tests for valid URL, wrong state, provider error URL, raw code, malformed input, and redacted error strings.
  - Shell tests with a fake sensitive reader proving pasted redirect URLs/auth codes are not added to rustyline history and are not emitted as session diagnostics.
  - TUI reducer/render snapshot tests proving fallback input is cleared/redacted and absent from persistent state, transcripts, and snapshots.

### Task 2.4: Implement token exchange and response normalization

- **What:** Add blocking token endpoint exchange for authorization code and refresh token grant, typed token response parsing, expiration calculation, and account id extraction/validation.
- **References:** new `src/login/oauth.rs`; `src/providers/transport.rs` patterns; `src/config/mod.rs`; ADR-0012.
- **Acceptance criteria:**
  - Authorization code exchange calls `https://auth.openai.com/oauth/token` with client id, redirect URI, grant type, code, and PKCE verifier.
  - Refresh exchange uses refresh token only for the token endpoint.
  - Token response normalizes access token, optional refresh token, `expires` timestamp, and `accountId`/account id source.
  - Missing access token or missing required account id produces actionable failure without writing auth.
  - HTTP errors are redacted and do not include raw response bodies if they may contain secrets.
- **Guardrails:**
  - Do not send refresh token or access token to provider request endpoints during exchange tests.
  - Do not store raw OAuth responses.
  - Do not use `as any` equivalent shortcuts; model response fields explicitly.
- **Verification:**
  - Unit tests with a fake HTTP transport for request method/body/URL and sanitized token responses.
  - Tests for missing fields, network error, provider rejection, refresh-token rotation, and expiration fallback.

## Phase 3 — Auth persistence and refresh lifecycle

### Task 3.1: Add safe provider-auth merge/update helpers

- **What:** Expose focused config helpers to read, merge, and write one provider-keyed auth record while preserving unrelated records and existing private-file policy.
- **References:** `src/config/mod.rs`, `src/persistence.rs`, ADR-0012 storage decision.
- **Acceptance criteria:**
  - Successful login writes only `auth.providers["openai-codex"] = OAuth { ... }`.
  - Unrelated provider records and top-level `api_key` are preserved.
  - `MC_HOME` is respected through `McPaths`.
  - Writes use existing `write_auth` private `0600`/atomic behavior.
  - Insecure/symlinked auth files are rejected through existing read validation before merge.
- **Guardrails:**
  - Do not write OAuth credentials to `settings.json`, sessions, transcript, cache, or TUI state.
  - Do not overwrite `openai` API-key credentials.
  - Do not delete last known credential on failed login/refresh.
- **Verification:**
  - Unit tests for missing auth file, preserving unrelated records, replacing only OpenAI Codex on confirmed re-auth, `MC_HOME` placement, `0600` permissions on Unix, symlink/insecure rejection, and no serialized secrets in non-auth files.

### Task 3.2: Define existing-credential behavior

- **What:** Implement safe behavior when OpenAI Codex credentials already exist: show configured status and require explicit re-auth confirmation before replacement, or define a safe no-op/status display if confirmation UX is deferred.
- **References:** PRD-0016 acceptance criterion for existing credentials; `src/login.rs`; `src/shell.rs`; `src/tui/state.rs`.
- **Acceptance criteria:**
  - `/login` shows OpenAI Codex as configured when a usable OAuth record exists.
  - No credential is overwritten merely by opening the TUI modal or listing providers.
  - Replacement requires an explicit user action in classic shell and TUI, or the command returns a clear no-op with instructions for future replacement.
- **Guardrails:**
  - Do not surprise-overwrite credentials.
  - Do not show account id in status.
- **Verification:**
  - Unit tests for configured provider status, cancel/no-op preserving auth file bytes or parsed records, and explicit replacement path if implemented.

### Task 3.3: Add refresh-before-use lifecycle service

- **What:** Add a lifecycle function that loads the full OpenAI Codex OAuth record, checks expiry with a conservative skew, refreshes when near/past expiry, atomically persists rotated tokens, and returns narrow runtime `ProviderCredential::OAuth { access, account_id }` for provider use.
- **References:** `src/config/mod.rs`, new login/auth lifecycle module, `src/agent_runner.rs`, `src/model_catalog.rs`, ADR-0012.
- **Acceptance criteria:**
  - Valid non-expired credentials are returned without refresh.
  - Expired/nearly expired credentials with refresh token are refreshed before provider/model-discovery use.
  - Refreshed access/refresh/expires/account id are persisted to the same provider-keyed auth record.
  - Refresh failure returns an actionable diagnostic and leaves the previous auth record uncorrupted.
  - Runtime provider receives only access token and account id; refresh token/expires stay inside lifecycle/storage.
- **Guardrails:**
  - Do not add refresh/expires to `ProviderCredential` unless a strong need exists; avoid widening runtime secret exposure.
  - Do not route API-key env vars into OpenAI Codex readiness.
  - Do not send Codex OAuth to standard OpenAI API endpoints.
  - If full file locking is deferred, use conservative read-check-write and document the race limitation; never perform partial writes.
- **Verification:**
  - Unit tests with fake token transport for no-refresh, refresh success, refresh-token rotation, missing refresh token, invalid refresh, network failure, malformed response, file-write failure, and uncorrupted auth after failure.
  - Separation tests proving `OPENAI_API_KEY`, `MC_API_KEY`, and `--api-key` do not satisfy `openai-codex` lifecycle.

### Task 3.4: Wire refresh into provider execution and model discovery

- **What:** Update OpenAI Codex provider call sites to obtain credentials through the lifecycle service before constructing `OpenAiCodexProvider` or discovering models, using `McPaths` so same-session calls read the freshly persisted auth file rather than stale startup config.
- **References:** `src/agent_runner.rs`, `src/model_catalog.rs`, `src/providers/openai.rs`, `src/providers/request.rs`.
- **Acceptance criteria:**
  - Assistant runs for provider `openai-codex` refresh credentials before constructing transport.
  - OpenAI Codex model catalog loading refreshes credentials before live discovery.
  - `openai` provider path remains API-key-only and unchanged except for compile adjustments.
  - Missing OAuth still reports `/login` as the next step in the diagnostic.
  - After `/login openai-codex` succeeds in the same process, the next Codex provider request or `/model` catalog load no longer reports missing auth and does not require restarting the CLI/TUI.
- **Guardrails:**
  - Do not bypass `agent_runner.rs` for provider-driving surfaces.
  - Do not weaken existing `openai`/`openai-codex` mismatch errors.
- **Verification:**
  - Unit tests around lifecycle call behavior where practical.
  - Existing/new tests for provider separation and model catalog auth readiness.
  - Same-session readiness tests using fake login/lifecycle and isolated `McPaths`: write OpenAI Codex auth, immediately run a Codex provider readiness path and model catalog auth path, and assert no stale-config missing-auth diagnostic.

## Phase 4 — Classic shell login UX

### Task 4.1: Implement classic `/login` provider listing and selection

- **What:** In classic interactive mode, make `/login` show provider choices/status and start OpenAI Codex when selected, either through `/login openai-codex` or a simple prompt selection.
- **References:** `src/shell.rs`, `src/cli/interactive.rs`, new `src/login.rs`.
- **Acceptance criteria:**
  - `/login` presents OpenAI Codex with `configured/refreshable`, `missing`, or `needs re-login` status.
  - `/login openai-codex` starts the OpenAI Codex login flow.
  - Unsupported provider names produce actionable diagnostics.
  - Cancellation returns to the same REPL session with no credential changes.
  - Provider status displays `configured/refreshable` when an OAuth record can be refreshed, `missing` when absent, and `needs re-login` only when no refreshable credential remains.
- **Guardrails:**
  - Do not print tokens, auth codes, account ids, bearer headers, or raw token responses.
  - Do not submit `/login` or fallback text to the model provider.
  - Do not change provider/model settings automatically unless a later explicit requirement says to do so.
- **Verification:**
  - Shell unit tests with fake login runner for list/select/cancel/success/failure.
  - Integration-style REPL tests proving `/login` is not sent to `on_prompt`.

### Task 4.2: Display browser URL and terminal-friendly progress

- **What:** Print concise instructions, display the authorization URL, wait for callback, and offer manual fallback through sensitive no-history input when bind/callback/timeout conditions require it.
- **References:** `src/shell.rs`, `src/login/oauth.rs`, README later.
- **Acceptance criteria:**
  - User sees a browser URL and instructions to complete ChatGPT account authentication.
  - Bind failure, callback timeout, remote shell conditions, provider denial, malformed pasted redirect/code, and user cancel surface actionable diagnostics.
  - Successful login reports `OpenAI Codex configured` or equivalent and obvious next steps.
  - Before returning control to the REPL after successful login, update same-session auth readiness by reloading/updating `ShellState.config` and `ShellState.auth_state`, or by routing all subsequent Codex provider/model-catalog auth checks through the lifecycle service with current `McPaths`.
  - After `/login openai-codex` succeeds, the next same-session Codex provider request or `/model` catalog load no longer reports missing auth and requires no restart.
- **Guardrails:**
  - Do not include secret-bearing URLs in session diagnostics.
  - Do not record manual fallback input in transcript/session events.
- **Verification:**
  - Fake-runner shell tests for success, bind fallback, timeout, denied consent, malformed fallback, and cancel.
  - Fake login/lifecycle shell tests proving same-session provider readiness and `/model` catalog auth readiness after successful login without restarting.
  - Sensitive-reader shell tests proving pasted fallback URLs/codes are absent from rustyline history, session diagnostics, transcripts, and snapshots.

## Phase 5 — Mission Control TUI modal and command flow

### Task 5.1: Add display-only login modal state

- **What:** Add `LoginPickerState`/`LoginModalState` parallel to the model picker, with provider entries, selected index, scroll, status labels, progress/error text, and no credential material.
- **References:** `src/tui/state.rs`, `src/tui/AGENTS.md`, PRD-0016 TUI criteria.
- **Acceptance criteria:**
  - State supports open, close, up/down, selected provider id, status update, and scroll clamp.
  - State contains no access token, refresh token, auth code, account id, raw callback URL, or token response.
  - Opening login modal hides autocomplete and does not serialize/persist modal state.
- **Guardrails:**
  - Do not reuse model picker state in a way that makes model/catalog semantics leak into login.
  - Do not persist focus/scroll/modal state into sessions/settings.
- **Verification:**
  - Unit tests for open/close, navigation, scroll with long provider list, selected provider, cancel, and secret-free state/debug output.

### Task 5.2: Add TUI input actions for login modal

- **What:** Extend `InputAction` and modal-first key handling so Up/Down navigates, Enter selects, and Escape cancels the login modal.
- **References:** `src/tui/input.rs`, `src/tui/keybindings.rs` if help text changes.
- **Acceptance criteria:**
  - Login modal consumes navigation keys while open.
  - Enter returns a selected login provider action.
  - Escape closes modal without credential changes.
  - Existing model picker behavior remains unchanged.
- **Guardrails:**
  - Do not let autocomplete accept `/login` as text when Enter should open the modal.
  - Do not submit `/login` to provider as prompt text.
- **Verification:**
  - Unit tests for modal key behavior and priority versus autocomplete/model picker.

### Task 5.3: Render the login provider modal

- **What:** Add a login modal overlay rendering provider label, descriptor, status, highlight, cancel affordance, progress/error text, and scroll behavior.
- **References:** `src/tui/render.rs`, `src/tui/theme.rs`, existing `draw_model_picker` pattern.
- **Acceptance criteria:**
  - Modal appears over existing UI when `/login` is submitted.
  - It displays OpenAI Codex and status.
  - It supports a visible cancel affordance and list scroll when entries exceed visible rows.
  - No secret values are rendered.
- **Guardrails:**
  - Do not render browser callback URLs containing codes.
  - Authorization URL display, if needed in TUI, must be code-free authorization URL only and may also be mirrored to terminal/status without persistent storage.
- **Verification:**
  - Render/snapshot-style unit tests where existing TUI tests permit, or reducer-level tests plus manual visual smoke.
  - Manual smoke after implementation: run `cargo run --bin magi-code -- --tui`, type `/login`, verify modal layout and controls.

### Task 5.4: Wire `/login` command recognition in TUI app loop

- **What:** Update TUI slash-command handling to open login modal for `/login`, include `/login` in autocomplete, and reject unsupported slash commands without affecting provider submissions.
- **References:** `src/tui/mod.rs`, `src/tui/autocomplete.rs`, `src/commands/mod.rs`.
- **Acceptance criteria:**
  - Typing `/login` and pressing Enter opens the login modal.
  - TUI autocomplete lists `/login` with the command description.
  - `/login` is not sent to `run_provider_once_streaming`.
  - `/new`, `/model`, `/quit` continue to behave as before.
- **Guardrails:**
  - Do not make TUI command support diverge from `CommandRegistry` metadata.
  - Do not block render/input loop while merely opening the modal or reading status.
- **Verification:**
  - Unit tests for `unsupported_slash_command`, autocomplete candidates, submit decision/command routing, and no provider-run invocation for `/login`.

### Task 5.5: Execute selected TUI login without freezing display state unnecessarily

- **What:** Start OpenAI Codex login from the TUI selection using the existing worker/thread/event model or a narrowly scoped background worker; surface progress, success, failure, and cancellation through `TuiEvent` variants.
- **References:** `src/tui/mod.rs`, `src/login.rs`, `src/tui/events.rs` if applicable.
- **Acceptance criteria:**
  - Selecting OpenAI Codex starts login and displays the browser URL/instructions without secrets.
  - TUI remains responsive enough to render progress/cancel/error states.
  - Success updates provider status to configured and leaves provider/model/session/cwd untouched.
  - Before returning control to normal prompt/provider actions after successful login, update the app's effective config/auth status or ensure all provider/model-catalog calls route through the lifecycle service with current `McPaths`, not stale startup config.
  - After `/login openai-codex` succeeds, a same-session Codex provider request or `/model` catalog load no longer reports missing auth and requires no restart.
  - Failure/cancel leaves credentials unchanged and returns control to the prompt.
  - Login background work is gated from active provider runs: selecting login while a provider run is active either queues/rejects with clear status or is disabled until the run completes.
- **Guardrails:**
  - Do not store browser URLs or OAuth attempt details in `MissionControlState` beyond transient code-free status text if avoidable.
  - Do not make provider request worker and login worker race on the same active-run state without clear gating; implement an explicit `active_provider_run`/`login_in_progress` policy before starting login work.
  - Do not persist TUI progress into JSONL session data.
- **Verification:**
  - Unit tests with fake login runner for TUI events: start, success, failure, cancel.
  - Fake login/lifecycle TUI tests proving same-session provider readiness and `/model` catalog auth readiness after successful login without app restart.
  - TUI state/event tests proving login cannot start during an active provider run unless the implemented policy intentionally supports and verifies concurrent operation.
  - Manual smoke for callback path and fallback path after implementation.

## Phase 6 — Redaction and diagnostics

### Task 6.1: Centralize OAuth redaction rules

- **What:** Add or extend redaction helpers so diagnostics, transport errors, shell output, TUI status, tests, and docs examples never expose credential-like OAuth values.
- **References:** `src/output.rs`, `src/providers/transport.rs`, new `src/login/oauth.rs`, `src/shell.rs`, `src/tui/mod.rs`.
- **Acceptance criteria:**
  - Redaction covers `access_token`, `refresh_token`, `id_token`, `code`, `accountId`, `chatgpt-account-id`, `Authorization: Bearer ...`, JWT-like payloads, and callback URLs with query secrets.
  - All login/OAuth errors pass through redaction before user-visible display or session diagnostic recording.
  - Tests/fixtures use placeholders only.
- **Guardrails:**
  - Do not over-redact harmless provider endpoint URLs or public client id unless it harms usability; endpoint/public metadata is allowed.
  - Do not rely solely on `Debug` redaction if `Display`/error strings can leak values.
- **Verification:**
  - Unit tests with representative OAuth/token/header/callback strings proving redaction.
  - Grep-style manual check before finalizing: search changed files/tests/docs for token-like fixture accidents.

### Task 6.2: Improve missing-auth diagnostics for OpenAI Codex

- **What:** Update missing-auth messages to point users to `/login` instead of manual auth import as the primary path.
- **References:** `src/config/mod.rs`, README.
- **Acceptance criteria:**
  - Missing `openai-codex` auth says to run `/login` and clarifies API keys/env vars are unsupported for Codex.
  - Missing `openai` API key message remains API-key-specific.
- **Guardrails:**
  - Do not imply `/login` supports standard `openai` provider in v1.
- **Verification:**
  - Unit tests for `ConfigError::MissingAuth` message for both providers.

## Phase 7 — Documentation

### Task 7.1: Update README user-facing auth documentation

- **What:** Document `/login`, OpenAI Codex-first provider scope, classic shell and TUI behavior, browser URL/callback/fallback flow, auth file path, `MC_HOME`, private token handling, current limitations, and optional live smoke steps.
- **References:** `README.md`, PRD-0016 docs acceptance criterion.
- **Acceptance criteria:**
  - README lists `/login` alongside `/new`, `/model`, `/quit` where slash commands are described.
  - Auth setup section explains `openai-codex` via `/login` and `openai` via API key separately.
  - Documentation uses placeholders only and no real callback URLs containing codes.
  - Optional live smoke uses isolated `MC_HOME` and verifies no secrets printed.
- **Guardrails:**
  - Do not document unsupported providers or `/logout`.
  - Do not include real tokens, account ids, codes, ID-token payloads, or raw OAuth responses.
- **Verification:**
  - Manual README review.
  - Optional command after implementation: `grep -R "access_token\|refresh_token\|accountId\|Authorization: Bearer\|code=" README.md docs/plans/login-openai-codex-oauth.md` and confirm only redacted/example-safe text exists.

## Phase 8 — Verification matrix

### Task 8.1: Run targeted automated tests during implementation

- **What:** After each major phase, run the lightest targeted tests for changed modules.
- **References:** `Cargo.toml`; module tests in `src/commands/mod.rs`, `src/shell.rs`, `src/config/mod.rs`, new `src/login/*`, `src/tui/*`, `src/model_catalog.rs`, `src/providers/*`.
- **Acceptance criteria:**
  - Command registry tests pass.
  - Shell parsing/REPL tests pass.
  - OAuth URL/parser/token tests pass with fake transports.
  - Auth persistence and lifecycle tests pass.
  - TUI state/input/render command-routing tests pass.
  - Provider separation/refresh tests pass.
- **Guardrails:**
  - Do not use live OAuth credentials in automated tests.
  - Do not add tests that depend on external network by default.
- **Verification commands:**
  - `cargo test commands`
  - `cargo test shell`
  - `cargo test config`
  - `cargo test login` or exact new module path
  - `cargo test oauth` or exact new module path
  - `cargo test tui`
  - `cargo test model_catalog`
  - `cargo test providers`

### Task 8.2: Run full local verification before completion

- **What:** Run full repository verification after targeted tests pass.
- **References:** `Cargo.toml`, README verification guidance.
- **Acceptance criteria:**
  - Formatting check passes.
  - Type/check passes.
  - Full test suite passes.
  - Clippy passes without suppressing warnings.
- **Guardrails:**
  - Do not hide type errors with broad casts or `allow` attributes.
  - Do not claim verification without command output.
- **Verification commands:**
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`

### Task 8.3: Manual non-secret UX smoke tests

- **What:** Manually validate the interactive flows using isolated `MC_HOME`; live provider smoke is opt-in because it requires user credentials/network.
- **References:** README live smoke docs; `src/shell.rs`; `src/tui/mod.rs`.
- **Acceptance criteria:**
  - Classic shell: `/login` lists OpenAI Codex and `/login openai-codex` displays a browser URL without secrets.
  - TUI: typing `/login` opens the provider modal, Enter starts login, Escape cancels with no auth write.
  - Callback port conflict or timeout offers manual fallback and cancel path.
  - Successful live login writes `auth.json` with provider-keyed `openai-codex` OAuth shape and private permissions.
  - Subsequent Codex model discovery or minimal provider request uses stored/refreshed credentials and prints no secrets.
- **Guardrails:**
  - Use isolated `MC_HOME` for live smoke, for example `MC_HOME=$(mktemp -d)`.
  - Do not paste real callback URLs/tokens into issue reports, commits, docs, or test fixtures.
- **Verification commands/manual checks:**
  - `MC_HOME=$(mktemp -d) cargo run --bin magi-code`
  - `MC_HOME=$(mktemp -d) cargo run --bin magi-code -- --tui`
  - Unix permission check after live login: `ls -l "$MC_HOME/auth.json"` should show owner-only permissions.

## Acceptance Mapping

- `/login` recognized and not submitted to provider: Tasks 1.1, 1.3, 4.1, 5.4, 8.1.
- TUI modal provider list/status/navigation/cancel/scroll: Tasks 5.1, 5.2, 5.3.
- Data-driven provider list with OpenAI Codex only: Task 1.2.
- OpenAI Codex ChatGPT OAuth browser flow and URL instructions: Tasks 2.1, 2.2, 4.2, 5.5.
- Terminal-friendly callback/manual fallback/cancel: Tasks 2.2, 2.3, 4.2, 5.5.
- Provider-keyed private auth write respecting `MC_HOME`: Task 3.1.
- Preserve unrelated auth/settings/session/model/cwd: Tasks 3.1, 3.2, 4.1, 5.5.
- Explicit access/refresh/expires/account id lifecycle and refresh: Tasks 2.4, 3.3, 3.4.
- API-key/OAuth transport separation: Tasks 3.3, 3.4, 8.1.
- Same-session provider/model discovery use freshly stored credentials without restart: Tasks 3.3, 3.4, 4.2, 5.5, 8.3.
- Failure diagnostics without partial/secret artifacts: Tasks 2.2, 2.3, 2.4, 3.1, 3.3, 6.1.
- Existing credential safe behavior: Task 3.2.
- README/user docs and optional live smoke: Task 7.1, 8.3.
- Automated verification coverage: Tasks 8.1, 8.2.

## Key Risks and Mitigations

- **OAuth metadata drift:** Keep endpoint/client/scope/Codex params isolated in OpenAI Codex login provider; add URL-construction tests and document source evidence.
- **Remote shell/callback failures:** Implement manual fallback and actionable timeout/bind diagnostics.
- **Secret leakage through diagnostics/history/TUI state:** Centralize redaction, use sensitive no-history fallback input, add explicit history/session/transcript/snapshot absence tests, keep TUI state display-only.
- **Refresh races between processes:** Use atomic writes and conservative read-check-write; consider file locking if implementation reveals corruption risk.
- **Scope creep to generic OAuth marketplace:** Keep provider list generic only at metadata/handler seam; implement only OpenAI Codex.
- **TUI blocking/races:** Use existing event/worker patterns; avoid network/blocking work on render/input loop; gate login background work from active provider runs unless intentional concurrency is designed and tested.

## Open Questions / Blockers

- PRD-0016 is currently observed as Draft. **Unknown:** whether local governance requires Active status before code execution. If yes, dispatch `DOCUMENT_AUTHORING` first.
- **Unknown:** exact account id source in OpenAI token response for Magi-code should be confirmed during implementation against sanitized reference behavior; do not store raw ID-token payloads in tests/docs.
- **Unknown:** whether existing dependencies are sufficient for safe URL parsing/randomness. Add minimal crates only if necessary and with tests.
- **Inferred:** refresh locking can likely start with atomic read-check-write, but full inter-process locking may be needed if race tests or review identify corruption risk.
