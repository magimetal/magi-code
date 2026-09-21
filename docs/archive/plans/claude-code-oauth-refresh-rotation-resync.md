# Claude Code OAuth Refresh Rotation Re-Sync Plan

## Objective

Add credential-pool-style rotation re-sync to `claude-code` OAuth refresh so magi-code avoids `invalid_grant` when Claude Code CLI or another magi-code process rotates the single-use refresh token concurrently.

## Evidence Snapshot

- **Observed:** `src/providers/claude_code/mod.rs::stream_cancellable` takes a refresh snapshot under `Mutex<ClaudeCodeAuth>`, releases the mutex for blocking token refresh, then re-locks and calls `commit_refreshed_snapshot_if_current`.
- **Observed:** `src/providers/claude_code/auth.rs::ClaudeOAuthCredential::commit_refreshed_snapshot_if_current` only compares in-memory `self` against `snapshot.credential`; it does not re-read `~/.claude/.credentials.json` before refresh or before commit.
- **Observed:** `ClaudeCodeCredentialStore::read_oauth_credential` resolves Keychain first, then file; file source uses `ClaudeCredentialSource::File(path)` and writes through `write_file_credential` with `CrossProcessFileLock` plus `atomic_write_with_permissions(..., Some(0o600))`.
- **Observed:** `write_file_credential` preserves scopes by re-reading the current file while holding the file lock, but it still writes the caller's refreshed access/refresh token over whatever token is currently in memory.
- **Observed:** `src/providers/claude_code/tests.rs::claude_code_concurrent_file_refresh_keeps_newer_persisted_credential` covers two in-process refreshes via shared `Mutex<ClaudeCodeAuth>` but not external file mutation by Claude Code CLI.
- **Inferred:** Failure occurs when magi-code holds stale file-sourced OAuth in memory, Claude Code CLI refreshes first and rotates `refreshToken` on disk, then magi-code calls `/oauth/token` with the old single-use refresh token. Provider returns non-success body containing `invalid_grant`; current code surfaces it from `parse_refresh_http_response` as `Claude Code OAuth refresh failed with status ...`.
- **Inferred:** Existing in-memory current-check prevents stale in-process refresh results from overwriting newer in-memory auth, but cannot see external disk/keychain rotations.
- **Unknown:** Whether Claude Code CLI writes refreshed OAuth back to macOS Keychain in same JSON shape. Current magi-code has read-only Keychain refresh persistence by design, so this plan keeps Keychain behavior conservative.

## Documentation Decisions

- **PRD:** skipped. Bugfix/restoration inside existing `claude-code` provider refresh behavior; no new user-facing feature.
- **RFC:** skipped. One obvious narrow approach from research: re-read external credential source around refresh.
- **ADR:** skipped. No architecture boundary, persistence model, config schema, or provider contract change. File writes keep existing atomic `0600` helper.

## Before / After Flow

### Current flow

1. `stream_cancellable` locks provider `auth` mutex.
2. `ClaudeCodeAuth::refresh_snapshot_if_needed` clones current OAuth credential if expired/near-expired.
3. Mutex is released before network refresh.
4. `ClaudeOAuthRefreshSnapshot::refresh` posts `snapshot.credential.refresh_token`.
5. Mutex is re-acquired.
6. `commit_refreshed_snapshot_if_current` updates in-memory credential and file only if in-memory auth still equals snapshot.
7. External file/keychain rotations between provider construction and step 4 are invisible.

### Target flow

1. Before creating or using an OAuth refresh snapshot, re-read the credential source and sync in-memory auth if the same source now has a different credential.
2. If synced credential is fresh, skip refresh and build request with synced access token.
3. If synced credential still requires refresh, refresh using its latest refresh token.
4. After refresh returns and before commit, re-read the same source again. If another process wrote a different credential while magi-code was refreshing, prefer the source credential and do not apply the stale refresh result.
5. If no external rotation is detected, commit refreshed credential. File-source commits preserve existing atomic `0600` file write behavior. Keychain-source commits remain in-memory only and never write Keychain.
6. Keychain-sourced auth uses the same read-only pre/post refresh detection through the existing bounded Keychain reader; no Keychain write is added.

## Implementation Tasks

### 1. Add source re-read helper on OAuth credentials

- **What:** Add a small helper that re-reads the current credential source and returns a usable replacement only when it matches the same source kind/path and differs from in-memory credential.
- **Where:** `src/providers/claude_code/auth.rs`: `ClaudeOAuthCredential`, `ClaudeCredentialSource`, `ClaudeCodeCredentialStore::read_oauth_credential` call sites.
- **Why:** Central source-sync logic lets refresh use latest CLI-rotated file credential without widening provider/runtime state.
- **Implementation notes:**
  - Add private method like `ClaudeOAuthCredential::read_current_source_credential(&self) -> anyhow::Result<Option<ClaudeOAuthCredential>>`.
  - For `ClaudeCredentialSource::File(path)`, read exactly that file path, parse with `ClaudeCredentialSource::File(path.clone())`, and reuse `self.store` so test transports remain injectable.
  - Do not call default store for explicit `MC_CLAUDE_CODE_CREDENTIALS_PATH_ENV`; use `self.store` and exact `path`.
  - For `ClaudeCredentialSource::Keychain`, re-read through `self.store.read_oauth_credential()` and accept only a returned `ClaudeCredentialSource::Keychain`. This is read-only, uses the existing bounded Keychain reader, and never writes Keychain.
  - Add focused tests named `claude_code_file_source_resync_reads_exact_path` and `claude_code_keychain_source_resync_accepts_only_keychain_source`.
- **Acceptance criteria:**
  - File helper returns new credential when temp credentials file has different access/refresh/expires values.
  - File helper ignores missing file? No: propagate read/parse errors with path context, matching current file-read behavior.
  - Keychain helper behavior is explicit and tested/documented.
- **Guardrails:**
  - Do not add dependencies.
  - Do not read any path except credential source path already stored in `ClaudeCredentialSource::File`.
  - Do not mutate files in this helper.
- **Verification:** `cargo test claude_code_oauth_source_resync`

### 2. Re-sync before deciding refresh

- **What:** Replace snapshot creation path with a sync-first refresh decision.
- **Where:** `src/providers/claude_code/auth.rs`: `ClaudeCodeAuth::refresh_snapshot_if_needed`, `ClaudeCodeAuth::refresh_if_needed`; `src/providers/claude_code/mod.rs::stream_cancellable` call site.
- **Why:** If Claude Code CLI already rotated the file before magi-code refreshes, magi-code must pick up the latest refresh token instead of sending stale token and receiving `invalid_grant`.
- **Implementation notes:**
  - Add method such as `ClaudeCodeAuth::resync_and_refresh_snapshot_if_needed(&mut self) -> anyhow::Result<Option<ClaudeOAuthRefreshSnapshot>>`.
  - Under the existing provider auth mutex, for OAuth credentials, call source re-read helper before `requires_refresh()`.
  - If external credential differs, assign it into in-memory `self` before evaluating expiration.
  - Keep API-key path returning `Ok(None)`.
  - Update `stream_cancellable` first lock block to acquire mutable auth and call new method.
  - Keep mutex release before `snapshot.refresh(cancellation)` to preserve current no-blocking-IO-under-auth-lock behavior.
- **Acceptance criteria:**
  - File rotated before magi-code stream: provider uses rotated refresh token or skips refresh when rotated credential is fresh.
  - Existing fresh-token no-refresh behavior remains unchanged.
  - Existing in-process `claude_code_refresh_releases_auth_mutex_during_blocking_io` still passes.
- **Guardrails:**
  - Do not hold auth mutex across network refresh.
  - Do not add async or background watchers.
  - Do not widen cwd/root/tool access.
- **Verification:** `cargo test claude_code_file_rotation_before_refresh_uses_latest_refresh_token`

### 3. Re-sync before committing refreshed credentials

- **What:** Extend commit path so file- and Keychain-sourced snapshots check their source again before applying refreshed token.
- **Where:** `src/providers/claude_code/auth.rs`: `ClaudeCodeAuth::commit_refreshed_snapshot_if_current`, `ClaudeOAuthCredential::commit_refreshed_snapshot_if_current`, `write_file_if_file_sourced`.
- **Why:** If Claude Code CLI rotates credentials while magi-code's refresh HTTP request is in flight, magi-code must not overwrite or keep using older refresh results.
- **Implementation notes:**
  - After in-memory equality check passes and before building `updated` / calling `updated.write_file_if_file_sourced()`, re-read the exact same source as `snapshot.credential`.
  - For `ClaudeCredentialSource::File(path)`, read exact `path` and parse with `ClaudeCredentialSource::File(path.clone())`; do not use `store.read_oauth_credential()` because Keychain priority could mask the file being committed.
  - For `ClaudeCredentialSource::Keychain`, call `store.read_oauth_credential()` and accept only a returned `ClaudeCredentialSource::Keychain`.
  - If source credential differs from `snapshot.credential`, set `*self = source_credential` and return `Ok(None)` without applying refresh response or writing file. This means refreshed snapshot was not committed because a newer external source won.
  - If file still equals snapshot or is missing? Missing should follow current strict file-read behavior unless implementation chooses to allow commit after NotFound; prefer strict error to avoid silently recreating potentially moved credentials.
  - Preserve `write_file_credential` unchanged so writes remain `CrossProcessFileLock` + `atomic_write_with_permissions(..., Some(0o600))` and preserve scopes.
  - Keep existing in-memory stale snapshot check first so current in-process race test still protects newer memory.
- **Acceptance criteria:**
  - File rotated during magi-code refresh: commit prefers file credential and does not overwrite rotated access/refresh token.
  - Keychain rotated during magi-code refresh: commit prefers latest Keychain credential in memory and does not apply stale refresh response.
  - File unchanged during magi-code refresh: refreshed credential persists with `0600`, scopes preserved.
  - Existing `claude_code_concurrent_file_refresh_keeps_newer_persisted_credential` remains valid.
- **Guardrails:**
  - Do not remove file lock or atomic write helper.
  - Do not compare/redact/log raw token values in failure messages.
  - Do not make unbounded retry loops after detecting rotation.
- **Verification:** `cargo test claude_code_file_rotation_during_refresh_keeps_external_credential claude_code_keychain_rotation_during_refresh_keeps_external_credential`

### 4. Define Keychain-sourced behavior

- **What:** Keep Keychain refresh safe and explicit.
- **Where:** `src/providers/claude_code/auth.rs` tests/comments; user docs only if existing docs mention refresh behavior.
- **Why:** Keychain read uses `security find-generic-password`; current code does not write refreshed tokens back to Keychain to avoid secret exposure via CLI argv or new dependency. Rotation re-sync must not accidentally introduce unsafe Keychain writes.
- **Implementation notes:**
  - Pre-refresh re-read Keychain using existing `ClaudeKeychainReader` because it is read-only and bounded by `KEYCHAIN_READ_TIMEOUT` on macOS.
  - Post-refresh commit re-reads Keychain through the same helper; if returned Keychain credential differs from the snapshot, update in-memory auth to that credential and skip the stale refresh result.
  - Post-refresh commit still must not write Keychain. Existing in-memory update remains only when no external Keychain rotation is detected.
  - If re-read Keychain returns a different fresh credential before refresh, update in-memory and skip refresh.
  - If re-read Keychain returns a different expired credential, refresh with latest Keychain refresh token.
  - If Keychain changes during refresh, prefer latest Keychain credential in memory and do not apply older refreshed snapshot.
- **Acceptance criteria:**
  - Test with scripted keychain reader proves pre-refresh re-read can switch to new credential.
  - Test with scripted keychain reader proves during-refresh re-read can prefer external Keychain credential over stale refresh result.
  - No code path writes Keychain.
  - Missing/errored Keychain read errors remain redacted.
- **Guardrails:**
  - Do not use `security add-generic-password`.
  - Do not add Keychain framework crate.
  - Do not fall back from failed OAuth refresh to API key when OAuth existed.
- **Verification:** `cargo test claude_code_keychain_rotation_before_refresh_uses_latest_credential claude_code_keychain_rotation_during_refresh_keeps_external_credential`

### 5. Add focused test transport support

- **What:** Make test refresh transports record the refresh token used and optionally mutate the credentials file during refresh.
- **Where:** `src/providers/claude_code/auth.rs::test_support`, `src/providers/claude_code/tests.rs` or auth module tests.
- **Why:** Need deterministic coverage for before-refresh and during-refresh external rotations without live credentials/network.
- **Implementation notes:**
  - Extend or add test-only refresh transport with `tokens_seen: Arc<Mutex<Vec<String>>>`.
  - For during-refresh test, transport can write new JSON to temp file before returning old refresh response.
  - Keep fake tokens plainly fake (`cc-old`, `cc-refresh-old`) and no snapshots of real secret formats beyond existing fake prefixes.
- **Acceptance criteria:**
  - Test (a): stale in-memory credential loaded, temp file replaced with newer expired credential before `stream`; refresh transport sees newer refresh token.
  - Test (b): temp file replaced during refresh; final file contains external newer credential, not magi-code's returned older credential.
  - Existing `claude_code_expired_file_token_refreshes_and_persists_0600`, scope-preservation, fresh-token skip, and in-process race tests still pass.
- **Guardrails:**
  - No network.
  - No real `~/.claude`.
  - No sleeps unless needed; prefer channels/closures for ordering.
- **Verification:** `cargo test claude_code_file_rotation`

### 6. Error behavior and redaction check

- **What:** Keep `invalid_grant` actionable but redacted; do not retry blindly after a failed refresh with stale token.
- **Where:** `src/providers/claude_code/auth.rs`: `parse_refresh_http_response`, refresh call site error context if changed.
- **Why:** Re-sync should prevent common stale-token race before request; if upstream still returns `invalid_grant`, repeated retries can consume newer tokens or hide auth failure.
- **Implementation notes:**
  - No automatic retry on `invalid_grant` after failed refresh unless implementation can prove a source re-read produced a different token after failure. Minimal plan: no retry; rely on pre-refresh sync and post-refresh commit sync.
  - Preserve `redacted_snippet` on response body.
  - Optionally improve error message with source-neutral hint: `Claude Code OAuth refresh failed; run Claude Code login if credentials were rotated externally and retry`.
- **Acceptance criteria:**
  - Refresh failure still returns bounded redacted status/body.
  - No token values appear in errors.
  - Fallback endpoint behavior remains unchanged.
- **Guardrails:**
  - Do not log refresh token or full credential JSON.
  - Do not add broad retries.
- **Verification:** existing refresh body redaction tests plus `cargo test claude_code_oauth_refresh_body_read_error_keeps_context_and_redacts`.

### 7. Full verification pass

- **What:** Run focused and full repo verification.
- **Where:** repository root.
- **Why:** Auth refresh touches provider runtime and tests; Rust warnings/dead imports must be cleared.
- **Acceptance criteria:** all commands pass or failures are unrelated and documented with evidence.
- **Verification commands:**
  ```sh
  cargo fmt --check
  cargo check
  cargo test claude_code
  cargo test --quiet
  cargo clippy -- -D warnings
  ```
- **Guardrails:**
  - Do not use live Claude credentials in default tests.
  - Do not commit generated credential files.

## Minimal Design Summary

- Add sync-first snapshot creation under existing `Mutex<ClaudeCodeAuth>`.
- Keep network refresh outside mutex.
- Add source re-read before file/keychain commit to avoid applying or overwriting external rotations.
- Preserve `write_file_credential` and `atomic_write_with_permissions(..., Some(0o600))` unchanged.
- Keep Keychain write behavior read-only; re-read only.
- Add two focused file-rotation tests required by acceptance criteria.

## Risks / Unknowns

- **Risk:** Re-reading Keychain before every near-expired stream adds one bounded `security` call. Mitigation: only occurs when OAuth requires refresh and uses existing timeout.
- **Risk:** File changes to an expired but invalid credential still fail refresh. Mitigation: this plan only fixes stale single-use token races; invalid stored credentials still need `claude auth login`.
- **Risk:** Strict file-read errors during post-refresh commit can fail a refresh if file is deleted mid-flight. Mitigation: safer than recreating/overwriting unknown external state.
- **Unknown:** Exact Claude Code CLI write ordering under Keychain-backed auth. Mitigation: no Keychain writes, read-only re-sync, file-source tests cover known `.credentials.json` pool behavior.

## Ready For Implementation

YES. Scope is limited to `src/providers/claude_code/auth.rs` plus focused provider/auth tests. No production code outside `src/providers/claude_code/` expected unless tests reveal call-site signature fallout.
