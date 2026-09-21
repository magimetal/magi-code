# Reliability Audit Fixes: Execution Plan

## Objective

Repair three audited reliability defects, update `CHANGELOG.md`, verify, commit scoped changes, and push `main` to `origin` without overwriting unrelated work.

## Evidence and Scope

- **Observed:** `main` is clean at `2a899fcbe4da3c3499f4e5fe33fd785f12bd9115`, tracks `origin/main`, and is neither ahead nor behind. `origin/HEAD` is `origin/main`.
- **Observed:** `src/persistence.rs::StaleLockRecoveryGuard::try_acquire` returns `None` for an existing recovery guard and never reclaims one left by a crashed recovery process.
- **Observed:** `src/lsp/stdio.rs::LspStdioTransport::request` inserts a pending sender before its cancellation check; cancellation returns through `?` without removing that sender.
- **Observed:** `src/checkpoints.rs::execute_plan` converts `file_hash`, blob-read, atomic-write, and trash failures to `SkipConflict` or `SkipUnavailable` without retaining operation-specific diagnostics. `src/shell/mod.rs::format_rewind_execution_for_tui` displays status only.
- **Observed:** `CHANGELOG.md` uses an `[Unreleased]` / `### Fixed` section. Recent commits use Conventional Commit-style subjects, including `fix:`.
- **Inferred:** No PRD, RFC, or ADR is warranted: all work restores expected behavior within existing persistence, blocking LSP, and rewind contracts.

## Constraints

- Preserve synchronous/blocking architecture. No dependencies.
- Keep lock ownership and replacement protections; never delete a live recovery guard or replacement lock.
- Preserve LSP response dispatch and timeout behavior; remove only abandoned pending entries.
- Preserve rewind path containment, hash conflict checks, atomic-write usage, trash-only deletion, and redaction.
- Add one focused regression test per audited defect. Do not modify generated `AGENTS.md` files.
- Stage only files named by this plan. Re-check repository state before staging, commit, and push.

## Tasks

### Task 1 — Recover orphaned stale-lock recovery guards

- **What:** Extend `src/persistence.rs::StaleLockRecoveryGuard::try_acquire` so an existing recovery-guard file is safely reclaimed only when its owner is no longer live (Unix PID check), with lease-age fallback where PID liveness is unavailable. Re-read/compare its snapshot before unlinking, then retry atomic guard creation. Keep a live guard as a contention signal.
- **Where:** `src/persistence.rs`; existing inline `tests` module.
- **Why:** A process crash during stale-lock cleanup currently leaves `.state.lock.recovery`, causing all later contenders to abandon stale-lock recovery permanently.
- **Acceptance criteria:** A dead-PID stale target lock guarded by an orphaned recovery guard is recovered; a live recovery guard still blocks concurrent cleanup; replacement lock/guard files are never removed based on a stale snapshot; recovery guard still removes itself on normal drop.
- **Guardrails:** Reuse `LockSnapshot`, `LockPid`, and ownership comparison rather than adding a second lock protocol. Never delete a guard merely because it exists. Do not weaken live-lock PID checks or lease-renewal behavior.
- **Verification:** Add `recover_stale_lock_reclaims_orphaned_recovery_guard` (dead child PID fixture) and retain/extend live-guard and replacement-lock tests. Run `cargo test --quiet persistence::tests`.

### Task 2 — Remove pending LSP request on cancellation

- **What:** Make `LspStdioTransport::request` remove its request ID from `pending` on every local terminal path after insertion: write failure, cancellation, timeout, and disconnected receiver. Use one narrowly scoped cleanup path/guard so cancellation cannot leak a sender while a late server response remains harmless.
- **Where:** `src/lsp/stdio.rs::LspStdioTransport::request`; inline `tests` module. Reuse `tests/support/fake_lsp_server.py` mode `slow_references`; do not change it unless test setup proves insufficient.
- **Why:** Cancellation currently returns `prompt canceled` but leaves an unreachable pending request until a response, reader failure, or process shutdown.
- **Acceptance criteria:** A canceled request against a deliberately slow LSP response returns the typed cancellation error promptly; `pending` no longer contains its request ID before the delayed response arrives; normal response, timeout, write-error, reader-error, and shutdown behavior remain unchanged.
- **Guardrails:** Do not hold `pending` mutex while waiting, writing, or sending. Do not terminate the shared LSP server merely because one caller cancels. Late responses must continue to be ignored safely after removal.
- **Verification:** Add `canceled_request_removes_pending_entry` using fake server `slow_references` and direct unit-test access to the private pending map; run `cargo test --quiet lsp::stdio::tests`.

### Task 3 — Preserve checkpoint rewind filesystem failures

- **What:** Refactor `src/checkpoints.rs::execute_plan` to distinguish expected hash conflicts from filesystem failures and preserve a bounded, redacted operation reason with each execution result. Propagate that reason through `rewind_event_payload` and render it in `src/shell/mod.rs::format_rewind_execution_for_tui` without exposing secret paths or file bytes.
- **Where:** `src/checkpoints.rs::{RestoreOperationResult,execute_plan,rewind_event_payload}` and inline tests; `src/shell/mod.rs::{format_rewind_execution_for_tui,tests}`.
- **Why:** Failed file hashes, blob reads, atomic writes, and trash operations are currently flattened into generic `skip-conflict`/`skip-unavailable` statuses, preventing users and replay diagnostics from identifying failed filesystem operation class.
- **Acceptance criteria:** Hash mismatch remains `SkipConflict`; filesystem errors produce `SkipUnavailable` plus sanitized, bounded reason identifying failed phase (`hash`, blob read, write, or trash); rendered result and session payload carry that reason; reasons redact secret-like paths and contain no snapshot bytes/diffs; successful paths remain status-only.
- **Guardrails:** Do not turn expected conflict into an error. Do not reveal absolute paths, secret filenames, blob data, hashes, or raw OS error bodies unredacted. Do not change safe target validation, trash-only deletion, or atomic-write semantics.
- **Verification:** Add deterministic test seam for a failing filesystem operation (no permission- or platform-dependent fixture), then add `executor_reports_sanitized_filesystem_failure` and formatter/payload redaction assertions. Run `cargo test --quiet checkpoints::tests` and `cargo test --quiet shell::tests::rewind_formatters_redact_secret_paths`.

### Task 4 — Record changelog

- **What:** Add one concise bullet under `CHANGELOG.md` → `[Unreleased]` → `### Fixed` covering stale-lock guard recovery, LSP cancellation pending-entry cleanup, and rewind filesystem diagnostic preservation.
- **Where:** `CHANGELOG.md`.
- **Why:** Repository convention records user-impacting reliability fixes in the Unreleased Fixed section.
- **Acceptance criteria:** Existing headings/order remain intact; wording names behavior, not internals; no version bump, release section, or unrelated edit.
- **Guardrails:** Do not invent release date/version. Do not duplicate prior changelog bullets.
- **Verification:** Re-read Unreleased section and `git diff --check`.

### Task 5 — Verify, commit, and push direct to main

- **What:** Verify focused regressions first, then full required Rust gates; inspect diff and stage only implementation/test/changelog files; commit with repository-style `fix:` subject; push current `main` to `origin/main` without force.
- **Where:** Git worktree, `main`, `origin`.
- **Why:** User explicitly authorized direct main commit/push; safety checks prevent unrelated working-tree changes or remote divergence from being included/overwritten.
- **Acceptance criteria:** All focused tests and required checks pass; staged diff contains only `docs/plans/reliability-audit-fixes.md`, `src/persistence.rs`, `src/lsp/stdio.rs`, `src/checkpoints.rs`, `src/shell/mod.rs` if required by error rendering, and `CHANGELOG.md`; commit exists on `main`; normal push succeeds; post-push `main` equals `origin/main` and worktree is clean.
- **Guardrails:** Before edits, before staging, and before push run `git status --short`, `git diff --check`, `git diff`, and `git rev-list --left-right --count main...origin/main`. If unrelated changes, merge/rebase state, staged files outside scope, verification failure, or remote divergence appears, stop and report rather than resetting, stashing, force-pushing, or committing unrelated work. Never force push. Do not amend another author’s commit.
- **Verification:**
  1. `cargo test --quiet persistence::tests`
  2. `cargo test --quiet lsp::stdio::tests`
  3. `cargo test --quiet checkpoints::tests`
  4. `cargo test --quiet shell::tests::rewind_formatters_redact_secret_paths`
  5. `cargo fmt --check`
  6. `cargo check`
  7. `cargo test --quiet`
  8. `cargo clippy -- -D warnings`
  9. `git diff --check`
  10. `git status --short && git log -1 --oneline && git rev-list --left-right --count main...origin/main`
  11. `git push origin main` only after the preceding gates and final divergence check succeed.

## Risks and Controls

- **Risk:** Concurrent stale-lock contenders remove a newer guard or lock. **Control:** Snapshot/ownership comparisons immediately before unlink; live PID/lease checks; keep replacement test coverage.
- **Risk:** LSP late response races local cancellation. **Control:** Remove entry atomically under map mutex; reader already treats missing entry as ignorable.
- **Risk:** Error diagnostics expose paths/secrets. **Control:** Reuse bounded redaction at result construction and test payload/TUI/replay-facing text.
- **Risk:** Permission-based tests are nondeterministic across macOS/CI. **Control:** Inject narrow fallible filesystem operation seam only in testable internal execution path; production continues using real helpers.
- **Risk:** Remote `main` changes during work. **Control:** Re-fetch/check divergence immediately before normal push; do not force or overwrite.

## Documentation Decision

- PRD: skipped — reliability bug fixes restoring existing behavior.
- RFC: skipped — one established implementation path per defect; no unresolved contract proposal.
- ADR: skipped — no architecture, dependency, persistence schema, or blocking-runtime change.

## Implementation Handoff

Implementation is ready after rechecking current worktree state. Planning performed no production edits, no test/lint/build execution, no commit, and no push.
