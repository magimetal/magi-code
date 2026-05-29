# PRD-0016: /login Command and OpenAI Codex ChatGPT OAuth

- **Status:** Completed
- **Date:** 2026-05-18
- **Author:** Magi Metal
- **Related:** [PRD-0001](0001-magi-code-cli-coding-agent-mvp.md), [PRD-0013](0013-slash-command-parity-clean-slate.md), [PRD-0015](0015-openai-codex-dynamic-model-discovery-model-selection.md), [ADR-0002](../adr/0002-use-mc-for-configuration-and-caches.md), [ADR-0006](../adr/0006-separate-openai-api-key-and-codex-oauth-transports.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0008](../adr/0008-settings-json-covers-non-secret-environment-configuration.md), [ADR-0011](../adr/0011-dynamic-provider-model-catalog-discovery.md), [ADR-0012](../adr/0012-openai-codex-oauth-callback-and-token-lifecycle.md)
- **Supersedes:** N/A

## Problem Statement

A first-time `magi-code` user can select `openai-codex` as the default provider and can switch Codex models, but they still need to manually obtain or migrate provider-keyed OAuth credentials before the assistant can make Codex backend requests. That setup is fragile, hard to discover, and blocks the intended first-run path: connect a ChatGPT account, then use assistant models through Magi-code.

Users need a `/login` command that is available from the interactive surfaces, exposes an extensible provider list, and implements the first provider path for OpenAI Codex using a ChatGPT account OAuth/SSO-like browser flow. The feature must preserve the existing separation between `openai` API-key auth and `openai-codex` OAuth/Codex backend auth.

## User Stories

- As a first-time Magi-code user, I want to run `/login`, choose OpenAI Codex, and authenticate in my browser so that I can start using Codex-backed assistant models without manually editing `~/.mc/auth.json`.
- As a Mission Control TUI user, I want `/login` to open a modal provider picker so that login feels like the existing TUI command flows instead of a raw configuration task.
- As a classic interactive CLI user, I want `/login` to provide a clear provider selection or usage path and display the browser URL so that I can complete authentication outside the terminal.
- As a security-conscious user, I want Magi-code to persist tokens only in the credential store with private permissions and never print tokens, refresh tokens, account ids, or bearer headers.
- As a maintainer, I want the `/login` provider list modeled for additional providers later while keeping v1 behavior bounded to OpenAI Codex.

## Scope

### In Scope

- Reintroduce `/login` as a supported slash command in classic interactive CLI and Mission Control TUI.
- Add a provider-list abstraction for login UI/command handling, with OpenAI Codex as the only selectable provider in v1 and enough metadata to add future providers without redesigning the command.
- In Mission Control TUI, `/login` opens a modal over the existing UI showing available providers, current auth status, keyboard navigation, confirmation, and cancellation.
- Selecting OpenAI Codex starts a ChatGPT account OAuth/SSO-like browser authentication flow derived from the local reference implementation at `/Users/magimetal/Dev/_third-party/pi-mono/packages` where appropriate.
- During authentication, Magi-code displays a browser URL and concise instructions, then waits for completion via the selected implementation mechanism such as callback capture, pasted redirect/code, polling, or another verified Codex-compatible OAuth exchange.
- Persist OpenAI Codex credentials under the resolved `~/.mc/auth.json` path, respecting `MC_HOME`, provider-keyed credential shape, atomic/private writes where supported, and existing auth/config precedence.
- Store only credential material in `auth.json`; keep non-secret provider/model settings in `settings.json` and model catalog data in cache.
- Preserve unrelated provider credentials and settings when writing the OpenAI Codex credential record.
- After successful login, mark `openai-codex` auth as configured for subsequent provider calls and model discovery without requiring `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key`.
- Provide actionable login failure, cancellation, expired-token, denied-consent, network, and callback/paste diagnostics without exposing secrets.
- Update user-facing command/auth documentation when implemented.
- Add focused automated tests for provider list behavior, slash-command dispatch, TUI modal state/reducer behavior, auth persistence shape/permissions, credential preservation, redaction, and failure/cancel paths.

### Out of Scope

- Implementing OAuth login for providers other than `openai-codex`.
- Implementing `/logout`, account switching, multi-account selection, or provider credential deletion beyond any status display needed by `/login`.
- Changing the standard `openai` provider API-key auth path or routing OpenAI API keys into `openai-codex`.
- Adding web UI, hosted backend services, remote account management, or browser automation.
- Persisting OAuth tokens, refresh tokens, account ids, authorization headers, raw OAuth responses, or bearer-bearing request/response bodies in transcripts, model caches, settings, logs, tests, docs examples, or UI state.
- Guaranteeing live OAuth smoke tests in default CI; live provider validation remains opt-in because it requires user credentials and network access.
- Generalizing provider marketplace/plugin behavior or custom provider OAuth registration.
- Redesigning `/model` selection; this PRD only requires successful login to unblock existing OpenAI Codex model usage/discovery.

## Acceptance Criteria

- [x] `/login` is recognized as a first-class slash command in classic interactive CLI and Mission Control TUI and is not submitted to the model provider as prompt text.
- [x] In Mission Control TUI, typing `/login` and pressing Enter opens a modal over the current UI with a provider list containing OpenAI Codex, current configured/unconfigured status, selection highlight, and cancel affordance.
- [x] The TUI login modal supports Up/Down navigation when multiple providers exist, Enter to select, Escape/cancel to dismiss without credential changes, and scroll behavior when the provider list exceeds the visible pane height.
- [x] The login provider list is data-driven enough that adding a future provider requires adding provider metadata/handler wiring rather than rewriting the `/login` parser or modal state model.
- [x] Selecting OpenAI Codex starts a ChatGPT account browser OAuth/SSO-like flow and displays a URL plus user instructions without displaying access tokens, refresh tokens, authorization codes, account ids, or bearer headers.
- [x] The flow supports completion in a terminal-friendly way: callback capture, manual pasted redirect/code, polling, or equivalent verified implementation behavior; cancellation returns control to the same interactive session.
- [x] On successful OpenAI Codex login, Magi-code writes a provider-keyed `openai-codex` OAuth credential record to the resolved `~/.mc/auth.json` path, respecting `MC_HOME` and owner-only permissions where the platform supports them.
- [x] Auth writes preserve unrelated provider credential records and unrelated settings; no successful login overwrites the `openai` API-key record, selected model, session id, transcript, tool state, or active working directory.
- [x] OAuth access/refresh token handling, expiry metadata, account id handling, and refresh behavior are represented explicitly enough for provider calls to determine whether auth is ready or requires renewal/re-login.
- [x] `openai-codex` provider readiness after login does not depend on `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key`, and Codex OAuth credentials are never routed to the standard OpenAI Responses API endpoint.
- [x] After successful login, a subsequent OpenAI Codex provider request or model discovery call can use the stored credentials through the existing provider/auth boundary without manual `auth.json` editing.
- [x] Failure states for denied consent, closed browser/cancel, timeout, expired/invalid exchange, callback port conflict, malformed pasted redirect/code, missing account id, network failure, and provider rejection surface actionable diagnostics and do not persist partial or secret-bearing artifacts.
- [x] All user-visible diagnostics, logs, transcript entries, tests, fixtures, and docs redact credential-like values including access tokens, refresh tokens, auth codes, account ids, JWT payloads, authorization headers, and raw OAuth responses.
- [x] If a credential already exists for OpenAI Codex, `/login` clearly indicates the provider is configured and either confirms replacement before overwriting or defines a safe no-op/re-auth behavior.
- [x] README or equivalent user-facing documentation explains `/login`, OpenAI Codex-first scope, TUI modal behavior, browser URL flow, auth file location, private-token handling, and limitations.
- [x] Automated verification covers slash-command recognition, non-submission to provider, provider-list rendering/state, TUI modal select/cancel behavior, credential write/read/preserve behavior, `MC_HOME` pathing, permission expectations where testable, redaction, and representative failure paths.
- [x] Optional live smoke documentation describes how a user can authenticate in an isolated `MC_HOME`, run an OpenAI Codex model discovery or minimal provider request, and verify no secrets are printed.

## Technical Surface

- **Command registry and interactive shell (`src/commands/mod.rs`, `src/shell/mod.rs`, `src/cli/interactive.rs`):** Reintroduce `/login`, parse/dispatch it as a command, route classic interactive behavior, and ensure command text is never sent to the provider.
- **Mission Control TUI (`src/tui/mod.rs`, `src/tui/state/mod.rs`, `src/tui/input/mod.rs`, `src/tui/input/keybindings.rs`, `src/tui/render/mod.rs`, related render modules):** Add display-only login modal state, provider-list rendering, navigation, selection, cancellation, status/toast messages, and handoff to auth execution without persisting TUI layout/focus state.
- **Auth/config (`src/config/mod.rs`, `~/.mc/auth.json`, `~/.mc/settings.json` behavior, `persistence` helpers):** Add or extend credential write/read paths for OAuth login output, private/atomic writes, `MC_HOME` resolution, preservation of unrelated records, and secret-safe diagnostics.
- **Providers (`src/providers/`, especially `src/providers/openai.rs`, `src/providers/request.rs`, `src/providers/transport.rs`):** Consume the stored `openai-codex` OAuth credentials through the existing Codex auth/transport boundary; do not collapse into `openai` API-key transport.
- **Reference implementation (`/Users/magimetal/Dev/_third-party/pi-mono/packages`):** Use as implementation research input for provider list UX, OAuth callbacks/prompts, auth storage, token refresh/expiry handling, and terminal-friendly URL/manual completion patterns. Do not copy secrets or assume TypeScript implementation details are product requirements unless verified for Magi-code.
- **Docs (`README.md`, `docs/prd/README.md`):** Document the new PRD now and update user-facing `/login` behavior when implemented.
- **Tests (`tests/foundation.rs`, module-local Rust tests under commands/config/tui/providers as appropriate):** Cover command routing, modal reducer/state, auth persistence, credential preservation, secret redaction, and failure/cancellation cases.
- **Related ADRs:** [ADR-0002](../adr/0002-use-mc-for-configuration-and-caches.md), [ADR-0006](../adr/0006-separate-openai-api-key-and-codex-oauth-transports.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0008](../adr/0008-settings-json-covers-non-secret-environment-configuration.md), [ADR-0011](../adr/0011-dynamic-provider-model-catalog-discovery.md), [ADR-0012](../adr/0012-openai-codex-oauth-callback-and-token-lifecycle.md). ADR-0012 records the OAuth callback, fallback, storage, refresh-before-use, and TUI persistence boundaries for this work.

## UX Notes

- `/login` should be calm and explicit: choose provider, open/copy URL, complete browser auth, return to terminal, receive configured status.
- The first provider should be labeled for users as `OpenAI Codex` and may include a short descriptor such as `ChatGPT account` or `subscription OAuth` if space allows.
- The TUI modal should not expose raw credential state. Status labels should stay at the level of `configured`, `unconfigured`, `expired`, or `needs re-login`.
- The browser URL should be copyable/readable in terminal output, but any secret-like callback code or resulting token must not be shown unless the protocol explicitly requires a user to paste a redirect/code; even then, persistence/logging must redact it.
- A successful login should produce a terse confirmation and make the next step obvious, for example running a prompt or using `/model` if model selection is needed.
- If login cannot continue because auth is already configured, the UI should either offer a deliberate re-auth confirmation or tell the user what command/future flow will replace credentials. Surprise overwrites are how crews lose oxygen.

## Security & Privacy Notes

- `auth.json` is the only durable store for OpenAI Codex OAuth credential material; `settings.json`, sessions, model cache, transcripts, and TUI state must remain credential-free.
- Credential writes should use existing private/atomic persistence conventions and reject unsafe auth-file situations where the project already does so, such as symlinked credential files if applicable.
- Secret redaction must cover OAuth access tokens, refresh tokens, authorization codes, ID tokens, JWT payloads/claims, account ids, bearer headers, raw OAuth responses, and credential-bearing URLs.
- The standard `openai` API-key provider and `openai-codex` OAuth provider remain separate. `OPENAI_API_KEY`, `MC_API_KEY`, and `--api-key` are not substitutes for OpenAI Codex ChatGPT OAuth.
- Tests and documentation must use placeholders only; no real URLs containing codes, tokens, account ids, or copied browser callback output.

## Risks

- The exact ChatGPT/Codex OAuth flow, scopes, callback behavior, expiry shape, and refresh semantics may differ from the local reference implementation or change upstream.
- Browser callback capture can fail in terminal environments because of port conflicts, remote SSH sessions, WSL/container networking, or corporate browser restrictions.
- Manual paste fallback can leak codes if transcripts/logging are not redacted aggressively.
- Token refresh introduces concurrency and partial-write risks if multiple Magi-code processes use the same `MC_HOME`.
- Provider-list extensibility can expand too far if v1 tries to support every auth type instead of only modeling future providers.

## Implementation Summary

Completed implementation reintroduced `/login` in the command registry, classic interactive shell, and Mission Control TUI without submitting command text to the provider. The OpenAI Codex login provider uses a ChatGPT account OAuth authorization-code flow with PKCE, a loopback callback at `127.0.0.1:1455/auth/callback`, and transient manual redirect/code fallback for terminal environments where loopback cannot complete.

OpenAI Codex credentials are persisted as provider-keyed OAuth records in `auth.json`, preserving unrelated provider records and separating credential material from `settings.json`, sessions, transcripts, TUI state, and model-catalog cache data. Runtime Codex readiness uses the stored OAuth record, refreshes expired or near-expired tokens before provider/model-discovery use when a refresh token is available, and refuses to route `--api-key`, `MC_API_KEY`, or `OPENAI_API_KEY` into the Codex transport.

Mission Control TUI now presents a provider picker modal for `/login`, displays the browser URL/instructions in an active login modal, supports cancellation and manual fallback input, clears transient fallback state after submit/cancel, and keeps tokens, account ids, auth codes, and bearer-bearing payloads out of durable UI/session state. User-facing README documentation covers the login command, browser URL flow, auth-file location, token privacy, limitations, and opt-in live smoke procedure.

Verification completed by implementation review: `cargo fmt --check`, `cargo check`, `cargo test` (425 tests), and `cargo clippy -- -D warnings` passed. Live OAuth smoke was not run because it requires browser access, network access, and user credentials.

## Resolved Questions

- OAuth provider metadata, scopes, client identifier, callback URL shape, and token endpoint were derived from the verified OpenAI Codex-compatible reference behavior and isolated in the login provider implementation.
- V1 implements refresh-before-use for expired or near-expired access tokens when a refresh token is available.
- Existing credentials are surfaced through provider status; `/login openai-codex` performs deliberate re-auth/replacement only when the user starts that provider login flow.
- Successful login configures credentials only; it does not mutate durable provider/model selection settings.
- The loopback/manual completion wait uses a bounded timeout and reports retry/manual fallback diagnostics.

## Revision History

- 2026-05-18: Completed after implementation review PASS; recorded implementation summary, verification evidence, and live OAuth smoke caveat.
- 2026-05-18: Draft created for `/login` command and OpenAI Codex ChatGPT OAuth authentication scope.
