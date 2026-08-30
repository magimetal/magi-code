# ADR-0012: OpenAI Codex OAuth Callback and Token Lifecycle

- **Status:** Accepted
- **Date:** 2026-05-18
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0016: /login Command and OpenAI Codex ChatGPT OAuth](../prd/0016-login-command-and-openai-codex-chatgpt-oauth.md); [ADR-0002](0002-use-mc-for-configuration-and-caches.md); [ADR-0006](0006-separate-openai-api-key-and-codex-oauth-transports.md); [ADR-0007](0007-opt-in-ratatui-mission-control-tui.md); [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [ADR-0011](0011-dynamic-provider-model-catalog-discovery.md); [`src/config/mod.rs`](../../src/config/mod.rs); [`src/providers/`](../../src/providers/); [`src/tui/`](../../src/tui/)
- **Supersedes:** None

## Context

PRD-0016 introduces `/login` so a first-time `magi-code` user can connect an OpenAI Codex provider through a ChatGPT account OAuth/SSO-like browser flow instead of manually editing `~/.mc/auth.json`. Existing runtime architecture already separates standard `openai` API-key transport from `openai-codex` OAuth/Codex transport per ADR-0006. Existing auth storage also has a provider-keyed OAuth record shape in `src/config/mod.rs`:

```json
{
  "openai-codex": {
    "type": "oauth",
    "access": "<redacted-access-token>",
    "refresh": "<redacted-refresh-token>",
    "expires": 0,
    "accountId": "<redacted-account-id>"
  }
}
```

However, the current resolved runtime credential drops `refresh` and `expires`, and there is no login callback, token exchange, or refresh lifecycle. The `/login` implementation therefore needs an architectural boundary before planning: how the local OAuth callback works, where tokens live, when refresh occurs, and which state must not become durable UI/session state.

The local reference implementation under `/Users/magimetal/Dev/_third-party/pi-mono/packages` uses an OAuth authorization-code flow with PKCE, a loopback callback redirect URI at `http://localhost:1455/auth/callback`, manual redirect/code paste fallback, token endpoint `https://auth.openai.com/oauth/token`, authorization endpoint `https://auth.openai.com/oauth/authorize`, scope `openid profile email offline_access`, a public client identifier, and Codex-specific authorization parameters including `id_token_add_organizations=true`, `codex_cli_simplified_flow=true`, and `originator=pi`.

## Decision Drivers

- Support a terminal-friendly first login without a hosted Magi-code backend or browser automation.
- Preserve ADR-0006 separation between standard `openai` API-key credentials and `openai-codex` OAuth credentials.
- Persist credential material only in the private auth store under `MC_HOME` / `~/.mc`.
- Preserve unrelated provider credentials when writing OpenAI Codex login output.
- Keep refresh tokens available for renewal while preventing them from reaching provider request payloads, logs, transcripts, caches, or UI state.
- Avoid storing TUI modal/render/focus state as durable session/config data.
- Degrade in remote shells, port-conflict cases, and browser callback failures through a manual completion fallback.

## Options Considered

### Option A: Local loopback OAuth callback with PKCE plus manual paste fallback

- Pros: Matches the observed Codex-compatible CLI pattern; avoids a hosted callback service; keeps browser auth familiar; PKCE fits public native clients; manual fallback covers SSH, WSL/container, browser, and port-conflict failures.
- Cons: Requires a temporary local listener, callback timeout/cancel handling, state/PKCE validation, and careful redaction of pasted redirect/code values.

### Option B: Manual paste-only OAuth completion

- Pros: Smaller implementation; no callback port; works in more headless terminal scenarios.
- Cons: Worse first-run UX; greater risk of users pasting secret-bearing callback data into transcripts/logs; leaves happy-path browser redirects unresolved.

### Option C: Hosted Magi-code callback/broker service

- Pros: Can simplify local callback handling and centralize provider metadata changes.
- Cons: Introduces an operated service, remote trust boundary, availability dependency, and credential-transfer risk that does not fit this local CLI project.

### Option D: Store only access tokens and require re-login on expiry

- Pros: Minimal token lifecycle and no refresh concurrency.
- Cons: Poor user experience; contradicts `offline_access`; keeps model discovery/provider calls fragile; leaves existing `refresh`/`expires` fields unused.

### Option E: Route OAuth through the existing `openai` API-key path

- Pros: Reuses API-key configuration surfaces.
- Cons: Violates ADR-0006 and risks sending Codex OAuth tokens to standard OpenAI Responses endpoints.

## Decision

Chosen: **Local loopback OAuth callback with PKCE plus manual paste fallback, provider-keyed auth persistence, and refresh-before-use token lifecycle**.

The `/login` implementation for OpenAI Codex will start an authorization-code + PKCE flow and prefer a temporary local callback listener bound to loopback `127.0.0.1:1455` for the registered redirect URI `http://localhost:1455/auth/callback`. It must generate per-attempt `state`, PKCE verifier/challenge, and nonce-like correlation data, validate the callback before token exchange, and display a browser URL for the user to open. If the listener cannot bind, the callback is not received before timeout, or the environment cannot route the browser back to localhost, the same login attempt must offer a manual redirect/code paste fallback with secret-safe handling.

OpenAI Codex OAuth provider metadata is implementation-owned by the OpenAI Codex login provider, not by TUI rendering or generic settings. Initial metadata should be derived from the verified reference behavior: authorization endpoint `https://auth.openai.com/oauth/authorize`, token endpoint `https://auth.openai.com/oauth/token`, scope `openid profile email offline_access`, loopback redirect URI `http://localhost:1455/auth/callback`, public native-client identifier, and Codex-specific parameters needed for the CLI/Codex flow. If upstream provider metadata changes, update the login provider and tests; do not make users edit settings for secrets or protocol internals in v1.

Successful token exchange writes exactly one provider-keyed record for `openai-codex` in `auth.json` using the existing private/atomic auth-file conventions. The record must include access token, refresh token when supplied, expiration timestamp when supplied or derivable, and ChatGPT account id when supplied or safely derivable. Writes must preserve unrelated `auth.json` provider records, including the standard `openai` API-key record. `settings.json`, sessions, model catalog cache, transcripts, logs, and TUI state must not store OAuth tokens, refresh tokens, auth codes, account ids, bearer headers, raw callback URLs containing codes, or raw token responses.

Provider use of OpenAI Codex credentials must refresh before use when expiry is near or passed. The refresh path should read the full `AuthProviderRecord::OAuth` record, use the refresh token only in the token endpoint exchange, update the same provider-keyed auth record atomically on success, and then pass only the usable access token plus required account id to the Codex provider transport. Runtime request credentials may remain narrower than storage credentials, but the provider/auth boundary must expose enough lifecycle service behavior that provider calls and model discovery do not require manual re-login while a valid refresh token exists.

Refresh failure must be safe: invalid refresh, denied account, missing account id, network failure, malformed token response, and file-write failure should surface actionable diagnostics without persisting partial token responses or deleting the last known credential unless the user explicitly requests replacement/removal. When multiple Magi-code processes race to refresh the same credential, implementations should prefer a conservative read-check-write or lock strategy; if full locking is deferred, the plan must include tests or documented constraints to avoid corrupting `auth.json`.

The Mission Control TUI `/login` modal is a display/control surface only. It may track provider-list selection, configured/unconfigured/expired/needs-re-login status, cancellation, and transient progress messages while the process runs. It must not persist modal state, browser URLs, callback payloads, token response data, or TUI render/focus state to JSONL sessions, settings, caches, or provider payloads.

## Consequences

- **Positive:** First-time users get a browser-based login path that can complete locally without manual `auth.json` edits.
- **Positive:** Manual fallback keeps the flow viable in remote or constrained terminal environments.
- **Positive:** Refresh-before-use turns stored `refresh`/`expires` fields into an explicit lifecycle instead of dead data.
- **Positive:** ADR-0006 remains intact: `openai` API-key auth and `openai-codex` OAuth auth stay separate at storage, readiness, refresh, and transport boundaries.
- **Negative:** Implementation must handle a temporary loopback server, PKCE/state validation, timeout/cancel, fallback parsing, token refresh, and auth-file race/partial-write cases.
- **Negative:** Provider metadata may change upstream, requiring isolated maintenance in the Codex login provider.
- **Follow-on constraints:** Any future OAuth provider added to `/login` must declare its own provider id, credential type, callback/fallback behavior, storage shape, refresh behavior, and redaction rules instead of reusing OpenAI Codex assumptions implicitly.

## Implementation Impact

- **apps/api:** Not applicable; `magi-code` is a local CLI project with no hosted API callback.
- **apps/web:** Not applicable; browser use is limited to the user's external OAuth authorization page.
- **packages/shared:** Not applicable as named; equivalent shared runtime contracts should add provider-login metadata and token-lifecycle result types if needed.
- **packages/utils:** Not applicable as named; equivalent helpers should centralize PKCE/state generation, callback parsing, expiry calculations, redaction, and safe auth-file update behavior.
- **Migration/ops:** Existing provider-keyed `auth.json` shape remains valid. No schema migration is required if `openai-codex` records continue to use `type`, `access`, `refresh`, `expires`, and `accountId`. The lifecycle service must preserve existing records and private auth-file permissions.

Expected source-level impact:

- `src/config/mod.rs`: keep `AuthProviderRecord::OAuth` as the durable credential shape; add safe update/merge helpers if needed; expose lifecycle access to `refresh` and `expires` without leaking them into `ProviderCredential` debug output or provider request logs.
- `src/providers/`: keep Codex transport consuming only the access token/account id it needs; add or call a refresh-before-use credential service before Codex requests and model discovery. Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex` readiness.
- `src/commands/` and classic interactive shell code: recognize `/login`, present provider selection/status, start OpenAI Codex login, print/copy a browser URL, accept manual fallback input when required, and redact all secret-like values.
- `src/tui/`: render the `/login` provider modal and transient auth progress as display state only; no durable TUI render state persistence.
- `src/persistence.rs`: continue using atomic/private writes for `auth.json`; add locking or guarded write strategy if refresh races require it.
- `README.md` and PRD/ADR links: document `/login`, storage location, callback/fallback behavior, limitations, and redaction guarantees when implementation ships.

## Verification

- **Automated:** PKCE/state/callback tests proving authorization URL construction includes required provider metadata without logging code/verifier/token values; callback parsing validates state and rejects malformed or mismatched redirects.
- **Automated:** Manual fallback tests proving pasted redirects/codes are accepted only through the login path and are redacted from diagnostics, transcripts, and fixtures.
- **Automated:** Auth persistence tests proving successful login writes only `openai-codex` OAuth credentials, preserves unrelated provider records, respects `MC_HOME`, rejects unsafe auth files where existing policy requires it, and uses owner-only permissions where supported.
- **Automated:** Refresh lifecycle tests proving expired/nearly expired Codex credentials are refreshed before provider/model-discovery use, refreshed tokens are atomically persisted, refresh failures do not corrupt `auth.json`, and no refresh token reaches provider request headers/bodies.
- **Automated:** Separation tests proving `openai-codex` login/refresh never consumes `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key`, and never constructs standard OpenAI API-key transport requests.
- **Automated:** TUI reducer/render tests proving `/login` modal state can select/cancel providers and show configured/expired status without serializing token, callback, URL-with-code, account id, or modal render state.
- **Manual:** In an isolated `MC_HOME`, run `/login`, complete browser callback, verify `auth.json` contains a provider-keyed `openai-codex` OAuth record with private permissions, then run Codex model discovery or a minimal provider request and confirm no secrets are printed.
- **Manual:** Repeat with the callback port occupied or unreachable and complete through manual fallback; confirm cancellation and timeout paths leave credentials unchanged.

## Notes

Do not include real OAuth tokens, refresh tokens, authorization codes, account ids, bearer headers, ID-token payloads, raw callback URLs containing codes, or raw token responses in documentation, fixtures, snapshots, logs, transcripts, or UI state. Endpoint URLs and public OAuth client metadata are protocol configuration, but examples must still avoid embedding user-specific callback query strings.

If implementation verifies that the observed reference parameters are no longer accepted by OpenAI Codex, update this ADR only for clarifications; material protocol changes that alter the callback model, storage shape, or refresh lifecycle should create a new ADR and supersede this one.

## Status History

- 2026-05-18: Accepted

## Implementation addendum — 2026-08-29

The shipped implementation keeps the provider-keyed OAuth record shape and adds non-secret internal `revision` and provider-scoped `provider_generations` metadata to the auth-store wire format. Older records default missing metadata and remain readable; the extra metadata is backward-compatible and is not user configuration. Provider generations survive logout and advance on every provider mutation, including same-value replacement, to prevent same-provider ABA refreshes. The auth file remains private/owner-only where supported; users must not edit the metadata.

Refresh uses a provider-scoped generation compare-and-swap (CAS). It reads the source record and generation, performs network token exchange outside the auth locks, then reacquires locks in this order: in-process lock, followed by cross-process file lock. It commits only when both the provider generation and full source record still match. A stale response is discarded or reconciled with the current store instead of overwriting login, logout, or another refresh. A refresh error is checked against newer current state as well: a newer usable credential can win, while the original error is retained when it cannot. Competing refreshes therefore cannot overwrite newer auth, and unrelated provider records are preserved.

Codex refresh-before-use covers provider requests and applicable auxiliary workloads such as model discovery. The provider transport also has a forced-refresh path when needed. These boundaries keep network work outside locks while allowing stale and competing results to reconcile safely.
