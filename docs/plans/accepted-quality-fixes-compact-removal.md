# Accepted Quality Fixes and `/compact` Removal Implementation Plan

## Objective

Implement the accepted Rust quality fixes and remove the user-facing `/compact` command entirely, while preserving the synchronous Rust 2021 runtime and automatic context budget behavior.

Accepted fixes:
1. Provider SSE idle timeout/cancellation without introducing an async runtime.
2. Auth file read permission enforcement, at least on Unix.
3. Filesystem TOCTOU decision/hardening with minimal safe alignment.
4. Stronger, longer context cache key.
5. CI/dependency audit policy.
6. Full `/compact` command removal.

PRD/ADR work is not needed: this is bounded quality hardening plus removal of a user command the product owner explicitly deferred. If implementation changes the documented MVP slash-command requirements in PRD-0001, leave governance reconciliation for a separate document-authoring dispatch rather than mixing it into this implementation.

## Key Assumptions

- Runtime remains synchronous/blocking; no Tokio or async runtime is introduced.
- Automatic context budget behavior remains desired. Remove `/compact` as a user command, not all internal context reduction used by `AgentSession::ensure_context_fits`.
- Existing public exports are intentional. Avoid public API churn unless the implementation proves it is necessary and covered by tests.
- Existing hardening already present in the repo should be preserved, not reverted: durable atomic writes, resource limits, redaction, private session fields, and current config diagnostics.
- Use `trash` rather than `rm` if implementation later deletes files. This plan does not require deleting whole files.

## Task 1 — Preflight and Current-State Map

### What
- Re-read relevant rules and source before edits.
- Confirm which accepted fixes are already partially implemented and avoid duplicate helpers.
- Build a local checklist of tests to add/update before production edits for each bug fix.

### References
- Rules: `AGENTS.md`, `src/AGENTS.md`, `src/providers/AGENTS.md`, `src/tools/AGENTS.md`, `src/tui/AGENTS.md`, `docs/AGENTS.md`.
- Source map: `Cargo.toml`, `Cargo.lock`, `README.md`, `src/commands/mod.rs`, `src/shell.rs`, `src/context/mod.rs`, `src/agent.rs`, `src/providers/transport.rs`, `src/config/mod.rs`, `src/tools/fs.rs`, `src/tools/args.rs`, `src/tui/mod.rs`, `src/tui/keybindings.rs`, `tests/foundation.rs`, `.github/` if present.

### Acceptance Criteria
- Implementation starts with a file/test map for all tasks below.
- Existing helpers are reused where suitable: `persistence::atomic_write*`, `output::redact_sensitive_text`, config env-lock tests, tool path helpers, and context cache validation.
- No broad refactor is introduced before focused failing tests.

### Guardrails
- Do not run formatting/build/lint during planning; implementation may run targeted tests.
- Do not add async runtime or casual dependencies.

### Verification
- Manual implementation note listing chosen test names and files before edits.

## Task 2 — Provider SSE Idle Timeout and Cancellation

### What
- Add a real bounded idle/read timeout for provider streaming while preserving long-lived valid SSE sessions.
- Keep the transport synchronous. Prefer `reqwest::blocking::ClientBuilder::read_timeout(...)` if available in the pinned `reqwest` version; otherwise add a small blocking worker/channel watchdog seam that returns a deterministic idle-timeout error when no bytes/events arrive within the configured idle window.
- Add cancellation plumbing only where it can be cooperative and bounded without unsafe thread cancellation. If the underlying blocking read cannot be forcibly stopped, report that limitation explicitly in code comments/tests and ensure the caller receives the timeout error.

### References
- `src/providers/transport.rs`: `ReqwestHttpTransport::stream_json`, `provider_client_builder`, `dispatch_utf8_bytes`, `PROVIDER_CONNECT_TIMEOUT`.
- `src/providers/openai.rs`: transport call sites and stream error propagation.
- `src/agent_runner.rs` and `src/tui/mod.rs` only if a cancellation token needs to be threaded from TUI/provider-run boundaries.
- Existing tests in `src/providers/transport.rs`.

### Acceptance Criteria
- Provider client construction sets an explicit connect timeout and either native read-idle timeout support or an implementation-owned deterministic blocking-read watchdog seam.
- No short total request timeout caps legitimate streaming sessions.
- A deterministic stalled-stream/local test seam or injectable blocking reader proves a stream that sends no chunks beyond the idle window returns before the idle window plus a small documented tolerance.
- The stalled-stream error message contains `idle timeout` or `read timeout` and does not depend on live network timing.
- A client-build-only timeout test is not sufficient for this task; it may remain as supplemental coverage only.
- Existing UTF-8 split buffering and failed-body redaction behavior remain unchanged.
- If fallback worker/channel watchdog is used, it is bounded, documented, and does not require async runtime.

### Guardrails
- Do not introduce Tokio, async reqwest, or unbounded background work.
- Do not log raw SSE chunks or credentials.
- Do not weaken non-success response redaction.

### Verification
- Add/run targeted tests during implementation:
  - `cargo test providers::transport::tests::provider_client_uses_connect_and_read_idle_timeouts -- --nocapture` (supplemental only; not the primary proof)
  - `cargo test providers::transport::tests::provider_stream_idle_timeout_returns_error_with_stalled_reader -- --nocapture`
  - `cargo test providers::transport::tests::dispatch_utf8_bytes_preserves_split_sequences -- --nocapture` (or existing equivalent)
  - `cargo test providers::transport::tests::redact_response_body_removes_failed_response_secrets -- --nocapture`

## Task 3 — Auth File Read Permission Enforcement

### What
- Enforce private permissions before reading `~/.mc/auth.json` on Unix.
- Reject group/other-readable or group/other-writable auth files with an actionable diagnostic.
- Reject symlinked auth files on Unix before following/reading them; prefer `symlink_metadata` to detect symlinks and avoid accepting symlinked credentials.
- Keep write-side `0600` behavior through `atomic_write_with_permissions`.

### References
- `src/config/mod.rs`: `read_auth`, `read_json_if_exists`, `write_auth`, config tests and env lock.
- `src/persistence.rs`: `atomic_write_with_permissions`.
- `README.md`: auth file permission documentation.
- `docs/adr/0006-separate-openai-api-key-and-codex-oauth-transports.md` only as existing rationale; source/README remain authoritative.

### Acceptance Criteria
- On Unix, `read_auth` checks `fs::symlink_metadata` before reading, rejects symlinked auth paths, then rejects regular files where `mode & 0o077 != 0`.
- Permission/symlink rejection occurs before JSON parsing; an insecure invalid-JSON auth file must fail with the permission/symlink diagnostic rather than a parse error.
- Error message names `auth.json` and says permissions must be private/owner-only, without printing secrets.
- Missing auth file still returns default empty auth.
- `write_auth` still writes `0600` on Unix.
- Non-Unix behavior remains compatible and documented/test-gated with `#[cfg(unix)]` where needed.

### Guardrails
- Do not read or parse an insecure auth file before rejecting it.
- Do not include token/account/API-key values in errors or tests.
- Do not change auth file format.

### Verification
- Add/run targeted tests:
  - `cargo test config::tests::read_auth_rejects_group_or_world_accessible_file_on_unix -- --nocapture`
  - `cargo test config::tests::read_auth_rejects_symlink_on_unix -- --nocapture`
  - `cargo test config::tests::read_auth_rejects_insecure_invalid_json_before_parse_on_unix -- --nocapture`
  - `cargo test config::tests::write_auth_uses_private_permissions_on_unix -- --nocapture`
  - `cargo test config::tests::read_auth_missing_file_returns_default -- --nocapture`

## Task 4 — Filesystem TOCTOU Decision and Minimal Hardening

### What
- Choose minimal pragmatic hardening rather than pretending to provide a full local-attacker-safe filesystem sandbox.
- Reject final symlinks for write/edit mutation paths.
- Revalidate the immediate parent directory after `create_dir_all` and immediately before atomic replacement.
- Document the residual threat model in code comments and README: cwd/root checks reduce accidental escapes and common symlink escapes, but are not a full OS sandbox against a malicious concurrent local process racing the filesystem.

### References
- `src/tools/fs.rs`: `resolve_for_write`, `resolve_existing`, `write_file`, `edit`, `nearest_existing_ancestor`, `lexical_normalize`.
- `src/tools/AGENTS.md`: final symlink and parent symlink guardrails.
- `src/tools/mod.rs`: existing filesystem tests and `ToolRuntime` setup.
- `src/tools/args.rs`: existing file limit constants.
- `README.md`: built-in tools/safety wording.

### Acceptance Criteria
- `write` rejects an existing final symlink, even if it points inside cwd.
- `edit` rejects a final symlink target rather than following it for mutation.
- New nested write paths validate any created parent directory canonical path is still inside cwd immediately before `atomic_write`.
- Existing legitimate writes/edits under cwd still work.
- README/tool docs do not claim protection from malicious local filesystem races.

### Guardrails
- Do not widen cwd/root access.
- Do not replace this with broad OS sandboxing.
- Do not break read-only `read` behavior unless a test proves it must change; the hardening target is mutation.
- Keep exact edit semantics and mutation locking.

### Verification
- Add/run targeted tests:
  - `cargo test tools::tests::write_rejects_final_symlink -- --nocapture`
  - `cargo test tools::tests::edit_rejects_final_symlink -- --nocapture`
  - `cargo test tools::tests::write_revalidates_created_parent_inside_cwd -- --nocapture`
  - `cargo test tools::tests::write_and_edit_preserve_normal_files -- --nocapture`
- Manual grep after docs edits:
  - `rg -n "sandbox|symlink|TOCTOU|race|cwd" README.md src/tools`

## Task 5 — Stronger Longer Context Cache Key

### What
- Replace the current 16-hex `u64` FNV-style cache key with a stronger longer deterministic key.
- Prefer a maintained digest crate (`sha2 = "0.10"`) and use SHA-256 hex (64 lowercase hex chars) for `ContextCache::key` and cache-key validation.
- Update tests and any fixtures from 16 to 64 hex characters.

### References
- `Cargo.toml`, `Cargo.lock`: dependency addition if SHA-256 crate is used.
- `src/context/mod.rs`: `ContextCache::key`, `validate_cache_key`, `stable_hash`, `FileFingerprint::from_path`, context cache tests.
- `src/agent.rs`: `ContextCache::key` call site in context cache recording.
- `README.md`: cache behavior, if it documents key shape.

### Acceptance Criteria
- `ContextCache::key(...)` returns 64 lowercase hex characters.
- `validate_cache_key` accepts only the new generated key shape and still rejects traversal, path separators, absolute/prefixed paths, empty strings, and non-hex input.
- Cache keys remain provider/model/system/message/file-fingerprint aware.
- Existing cache read/write round trip passes with the new key length.
- If a new digest dependency is added, it is justified in implementation notes and covered by the dependency audit policy task.

### Guardrails
- Do not use `DefaultHasher` or process-randomized hashing.
- Do not include secrets/tokens in cache keys/events.
- Avoid changing public `FileFingerprint` fields unless necessary; the accepted requirement is the cache key strength/length.

### Verification
- Add/update and run targeted tests:
  - `cargo test context::tests::context_cache_key_is_provider_aware -- --nocapture`
  - `cargo test context::tests::context_cache_key_is_sha256_hex -- --nocapture`
  - `cargo test context::tests::cache_accepts_valid_generated_key_round_trip -- --nocapture`
  - `cargo test context::tests::cache_rejects_traversal_keys -- --nocapture`
  - `cargo test context::tests::cache_rejects_absolute_or_prefixed_keys -- --nocapture`

## Task 6 — Remove `/compact` Entirely From User-Facing Command Surfaces

### What
- Remove the `/compact` built-in command from the registry, shell handler, autocomplete/help references, tests, and README.
- Keep automatic context compaction/summarization used by context-budget enforcement unless a test proves it is exclusively user-command code.
- Remove or rename tests that describe manual `/compact`; keep or adapt tests that prove automatic budget compaction and context summary behavior.

### References
- `src/commands/mod.rs`: `BuiltInCommand::Compact`, `BuiltInCommand::ALL`, `name`, `description`, registry tests.
- `src/shell.rs`: `handle_builtin` arm for `BuiltInCommand::Compact`, shell tests around `/compact requires an active session` and successful compaction.
- `src/context/mod.rs`: `compact_session`, `latest_compaction_summary`, `session_context_block`, tests named `manual_compaction_*`.
- `src/agent.rs`: automatic compaction via `ensure_context_fits`; keep this path if still used.
- `src/tui/mod.rs`, `src/tui/keybindings.rs`, `src/tui/autocomplete.rs`: TUI supported/future command text and candidate filtering.
- `README.md`: features, slash-command table, context-management section, manual compaction example, troubleshooting.
- Historical docs under `docs/prd/` and `docs/adr/`: do not edit in this implementation mode unless separately requested; source/README should become the shipped contract.

### Acceptance Criteria
- `/compact` is not returned by `CommandRegistry::mvp` and `handle_line("/compact", ...)` returns `UnknownCommand("/compact")`.
- No `BuiltInCommand::Compact` variant remains.
- No shell handler invokes context compaction directly from a slash command.
- TUI help no longer says `/compact` is future TUI work.
- README has no user instruction or troubleshooting entry for `/compact`.
- Automatic context budget compaction tests in `src/agent.rs` continue to pass.
- Internal `compact_session` remains only if used by automatic budget behavior; if kept public because `context` is a public module, add a comment or rename tests so it is not documented as a user command API.

### Guardrails
- Do not remove automatic context budget enforcement, `session_context_block`, or `context_compaction` session events if they are still used by automatic behavior.
- Do not edit PRD/ADR status in this implementation task.
- Do not leave dead imports in `src/shell.rs`, `src/context/mod.rs`, `src/agent.rs`, or TUI modules.

### Verification
- Add/update and run targeted tests. Use actual existing registry test names after inspecting `src/commands/mod.rs`; if the current registry test is named differently than below, update this plan's implementation checklist to the real name before editing source:
  - `cargo test commands::tests::registry_contains_expected_builtin_commands -- --nocapture` (or the actual command registry test name in `src/commands/mod.rs`)
  - `cargo test shell::tests::compact_is_not_a_builtin_command -- --nocapture`
  - `cargo test agent::tests::auto_compaction_runs_before_provider_when_threshold_exceeded -- --nocapture`
  - `cargo test agent::tests::auto_compaction_hard_fails_when_reduction_is_impossible -- --nocapture`
- Manual grep with narrow expectations:
  - `rg -n "/compact|BuiltInCommand::Compact|CommandRegistry::.*compact|compact active context|manual compaction|manual /compact|/compact requires|future.*compact|compact command" src README.md tests`
  - Expected: no user-facing `/compact`, no `BuiltInCommand::Compact`, no shell handler/tests for manual compact, no README command docs/troubleshooting/manual compaction wording.
  - Allowed: unrelated lowercase `compact`/`compaction` references for automatic context-budget internals, TUI metadata/data compaction, summaries, or implementation details not exposed as a slash command.

## Task 7 — CI and Dependency Audit Policy

### What
- Add a minimal CI workflow and dependency audit policy for the Rust crate.
- If `.github/` does not exist, create it.
- Add CI jobs for formatting, checking, tests, clippy warnings-as-errors, and dependency vulnerability audit.
- Document the local dependency audit expectation in README.

### References
- `.github/workflows/ci.yml` (new if absent).
- Optional `.github/dependabot.yml` if using Dependabot for Cargo updates.
- `Cargo.toml`, `Cargo.lock`.
- `README.md`: development/verification section.

### Acceptance Criteria
- CI workflow runs on pull requests and pushes to `main`.
- CI includes:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`
  - dependency audit via `cargo audit` or a pinned RustSec audit action.
- README documents local verification and says dependency audit should be run with `cargo audit` (or `cargo deny check` if the repo chooses cargo-deny later).
- If `sha2` or any other dependency is added for cache keys, it is covered by the audit workflow.

### Guardrails
- Do not add secret-bearing env vars to CI.
- Do not require provider credentials or network live provider tests in CI.
- Do not add a large policy framework unless necessary; keep it minimal and maintainable.

### Verification
- Local implementation verification:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`
  - `cargo audit` if installed, otherwise report `cargo audit` unavailable and rely on CI action syntax review.
- Manual workflow review:
  - `rg -n "cargo fmt|cargo check|cargo test|cargo clippy|cargo audit|audit-check" .github README.md`

## Task 8 — README/User Contract Alignment

### What
- Update README to match all implemented behavior.
- Remove all `/compact` user-command documentation.
- Add/adjust docs for auth permission enforcement, provider idle timeout behavior, filesystem TOCTOU/symlink scope, stronger cache keys if user-visible, and CI/dependency audit policy.

### References
- `README.md` sections currently mentioning features, auth, shell slash commands, TUI slash commands, context management, troubleshooting, security hygiene, and verification.
- `src/tools/capability.rs` only if tool descriptions also need race/symlink wording alignment.

### Acceptance Criteria
- README no longer advertises `/compact`, manual compaction, or `/compact` troubleshooting.
- README still documents automatic context budget handling if preserved.
- Auth docs state `~/.mc/auth.json` must be private on Unix and CLI writes use `0600`.
- Tool safety docs state cwd/root confinement and symlink/race limitations honestly without claiming OS sandboxing.
- Development docs include CI/local verification and dependency audit command.

### Guardrails
- Do not document unimplemented behavior.
- Do not paste real credentials or account ids.
- Do not edit PRD/ADR governance docs in this code implementation plan.

### Verification
- Manual grep checks:
  - `rg -n "/compact|manual compaction|auth.json|0600|sandbox|TOCTOU|race|cargo audit|cargo deny" README.md`

## Task 9 — Final Verification and Scope Audit

### What
- Run targeted tests first, then broad Rust verification.
- Review diff for scope: only accepted fixes and `/compact` removal.

### References
- Entire crate.

### Acceptance Criteria
- All targeted tests added/updated for the above tasks pass.
- Full Rust verification passes.
- No dead `/compact` imports, variants, handlers, docs, or autocomplete references remain.
- No async runtime dependency is introduced.
- Any new dependency is justified and covered by audit policy.

### Guardrails
- Do not suppress type errors or clippy warnings with `as any`-style equivalents, broad `allow`, `#[ignore]`, or test weakening.
- Do not commit, branch, stash, or run destructive cleanup.

### Verification Commands
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo audit # if installed; otherwise report unavailable, or use cargo deny check if a deny policy was added
```

Additional manual checks:
```bash
rg -n "/compact|BuiltInCommand::Compact|CommandRegistry::.*compact|compact active context|manual compaction|manual /compact|/compact requires|future.*compact|compact command" src README.md tests
rg -n "read_timeout|idle timeout|connect_timeout|auth.json|0600|symlink|TOCTOU|cargo audit|cargo deny" src README.md .github Cargo.toml
```

## Open Risks / Unknowns

- **Observed:** `src/providers/transport.rs` currently has a connect timeout and `timeout(None)`; it comments that blocking reqwest lacks a true read-idle timeout. Implementation must verify the actual pinned API before choosing `read_timeout` or a watchdog seam.
- **Observed:** `src/context/mod.rs` currently validates 16-character hex cache keys. SHA-256 will require tests/fixtures to move to 64-character hex keys.
- **Observed:** `/compact` appears in command registry, shell handler/tests, TUI help text, README, and PRD/ADR historical docs. This implementation should remove shipped source/README references only; governance docs need separate document-authoring work if desired.
- **Inferred:** Rejecting final symlinks for write/edit may change behavior for users who intentionally edited symlinked files inside cwd. This is acceptable for safer mutation semantics but should be called out in README.
- **Unknown:** Whether CI should use `cargo audit` action or `cargo install cargo-audit` depends on preferred CI speed/pinning. Pick the simpler maintained RustSec action unless repository policy says otherwise.
