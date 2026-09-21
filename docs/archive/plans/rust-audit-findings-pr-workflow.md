# Fix Rust audit findings and PR workflow plan

## Objective

Fix confirmed Rust audit findings with minimal code changes, update changelog, verify, commit, push, and open PR.

## Documentation decision

- PRD: skipped. Work fixes confirmed reliability/security/performance findings, no new product surface.
- ADR: skipped. Work stays inside established persistence, updater, and supply-chain policy boundaries.
- RFC: skipped. Repair direction is direct and already confirmed.

## Branch and git safety

1. What: inspect branch and working tree before edits.
   Where: repo root.
   Why: PR cannot originate from default branch safely, and unrelated local edits must be preserved.
   Acceptance criteria: implementation records `git status --short`, current branch, default branch.
   Guardrails: no force push; do not stage unrelated files; no secrets.
   Verification: `git status --short`, `git rev-parse --abbrev-ref HEAD`, `git symbolic-ref refs/remotes/origin/HEAD`.
2. What: if current branch is default (`main` or resolved origin HEAD), create feature branch before edits.
   Where: git branch, e.g. `fix/rust-audit-findings-pr-workflow`.
   Why: enables push + PR without committing to default branch.
   Acceptance criteria: final commits are on non-default branch.
   Guardrails: preserve local changes; no force push.
   Verification: `git branch --show-current` differs from resolved default branch.

## Implementation tasks

### 1. Close stale-lock unlink race

- What: make stale lock recovery avoid deleting a newly-created lock after observing a stale/dead lock.
- Where: `src/persistence.rs`; focus `recover_stale_lock`, `remove_lock_file`, `steal_lock_if_old_enough`, lock metadata helpers/tests.
- Why: current `remove_file(path)` can unlink a fresh lock if another process acquires between stale detection and deletion.
- Repair direction: replace direct stale removal with identity-checked removal. Capture metadata/content used for stale decision, then before unlink verify same inode/file identity on Unix if available (`std::os::unix::fs::MetadataExt` dev+ino) and/or same contents. Prefer stdlib; no dependency. If identity differs, return `Ok(false)` so acquire loop retries.
- Acceptance criteria:
  - Dead PID lock still recovers.
  - Live PID lock still stays.
  - Corrupt old lock still can be stolen.
  - Changed/replaced lock is not removed.
- Guardrails:
  - Keep non-Unix behavior unchanged.
  - Keep bounded 30s timeout behavior.
  - Do not widen lock path or directory access.
- Verification:
  - Add Unix unit test that simulates stale decision then replacement and asserts new lock remains. If helper needs extraction, keep helper private and test-only accessible via module tests.
  - Run targeted: `cargo test --quiet persistence`.

### 2. Preserve existing file permissions in atomic writes

- What: prevent `atomic_write(path, bytes)` from changing existing file modes to temp-file defaults.
- Where: `src/persistence.rs`; `atomic_write`, `atomic_write_with_permissions`, tests.
- Why: replacing an existing file with a temp file created at `0o666 & umask` can drift permissions, including protected config/auth-like files when callers rely on default atomic write.
- Repair direction: when `unix_mode` is `None`, read existing target metadata on Unix and apply its mode to temp before rename; if target is missing, keep current default behavior. Explicit `unix_mode` still wins.
- Acceptance criteria:
  - Existing executable/private/custom mode is preserved by `atomic_write` on Unix.
  - Explicit `atomic_write_with_permissions(..., Some(mode))` still sets requested mode.
  - New-file behavior unchanged except existing umask semantics.
- Guardrails:
  - Do not follow or relax symlink safety beyond existing caller contracts.
  - Do not change Windows behavior.
  - Do not add dependencies.
- Verification:
  - Add Unix unit test using `PermissionsExt` that writes file with non-default mode, calls `atomic_write`, asserts mode unchanged.
  - Add/keep test for explicit mode if missing.
  - Run targeted: `cargo test --quiet persistence`.

### 3. Surface Windows detached updater spawn failures clearly

- What: make Windows `--update` detached-child launch failures observable instead of collapsing into generic success path assumptions.
- Where: `src/self_update.rs`; Windows `run_cargo_install`, `run_with` detached branch, tests where cross-platform feasible.
- Why: current detached mode reports success when spawn succeeds but cannot show child install result; confirmed finding targets invisible launch failure. Spawn failure context must be actionable and sanitized.
- Repair direction: keep detached design, but strengthen `cmd.spawn()` error context with sanitized command guidance and ensure `run_with` reports launch failure as error. Consider returning a distinct stderr/status only if easier to test; smallest path is context-bearing `Result` from spawn. Preserve successful detached marker behavior.
- Acceptance criteria:
  - Spawn failure returns `Err` with sanitized `Cannot update: failed to run ... Confirm Cargo is installed...`-style guidance.
  - Successful detached launch still prints background message and version confirmation guidance.
  - CLI contract unchanged except better diagnostics.
- Guardrails:
  - Do not wait for detached Windows child; parent must exit to release executable lock.
  - Do not leak credentials from command/output/errors.
  - Do not alter non-Windows install flow.
- Verification:
  - Add test around `run_with` fake runner returning an `Err` and assert user-facing message contains update-run guidance and no secret-like content.
  - Existing `detached_update_prints_background_message` must still pass.
  - Run targeted: `cargo test --quiet self_update`.

### 4. Keep accepted `syntect -> bincode` advisory policy narrow and verified

- What: verify current advisory ignore remains exact and documented; change only if audit command now needs policy tightening.
- Where: `deny.toml`; optional changelog note if policy remains accepted.
- Why: finding is accepted advisory policy, not dependency churn request. Plan should confirm policy stays narrow to avoid hiding unrelated advisories.
- Repair direction: run dependency/audit commands. Prefer no code/config change if `deny.toml` already ignores only `RUSTSEC-2025-0141` with `syntect` reason. If current cargo-deny reports mismatch/new advisory, update only exact ignore/comment required.
- Acceptance criteria:
  - `deny.toml` ignore remains tied to `RUSTSEC-2025-0141` and `syntect -> bincode` path.
  - No broad advisory ignores added.
  - Dependency tree evidence captured.
- Guardrails:
  - Do not replace `syntect` or churn dependencies for this PR.
  - Do not loosen sources/licenses/bans.
- Verification:
  - `cargo tree -i bincode --locked`.
  - If installed: `cargo deny check advisories`; otherwise record unavailable and run available cargo tree evidence.

### 5. Avoid recompiling updater redaction regexes per call

- What: compile updater sanitizer regexes once.
- Where: `src/self_update.rs`; `sanitize_updater_text`.
- Why: repeated sanitizer calls currently compile same regex set each time, avoidable overhead in diagnostics paths.
- Repair direction: use `std::sync::LazyLock` with static compiled `Regex` list/array/vector. Keep same patterns and replacement order. No new dependency.
- Acceptance criteria:
  - Sanitization output unchanged for existing tests.
  - Regexes compile once per process.
- Guardrails:
  - Preserve redaction coverage and replacement ordering.
  - Do not expose regex patterns to user output.
- Verification:
  - Existing sanitizer tests pass.
  - Add a focused idempotence/order test only if current tests do not cover unchanged output.
  - Run targeted: `cargo test --quiet self_update`.

### 6. Changelog update

- What: add Unreleased `Fixed` bullets for repaired findings.
- Where: `CHANGELOG.md` under `## [Unreleased]`.
- Why: user requested changelog; project uses Keep-a-Changelog groups.
- Acceptance criteria:
  - `### Fixed` exists under Unreleased.
  - Bullets mention stale lock race, atomic write permission preservation, Windows updater launch diagnostics, sanitizer regex caching if user-visible/perf worthy, and advisory policy verification if config changed.
- Guardrails:
  - Follow existing concise style.
  - Do not invent release version/date.
- Verification:
  - Manual read of Unreleased section.

## Verification sequence

Run in order after implementation:

1. Targeted tests:
   - `cargo test --quiet persistence`
   - `cargo test --quiet self_update`
2. Formatting:
   - `cargo fmt --check`
3. Full tests:
   - `cargo test --quiet`
4. Lints:
   - `cargo clippy --all-targets --all-features -- -D warnings`
5. Optional/build sanity if needed after clippy/test failures or feature fallout:
   - `cargo check`
6. Supply-chain evidence:
   - `cargo tree -i bincode --locked`
   - `cargo deny check advisories` if `cargo-deny` is installed; otherwise report unavailable.

## Commit, push, PR steps

1. What: inspect final diff and stage only relevant files.
   Where: `src/persistence.rs`, `src/self_update.rs`, `deny.toml` only if changed, `CHANGELOG.md`, tests embedded in modules.
   Why: avoid unrelated noise.
   Acceptance criteria: staged diff only contains planned repairs.
   Guardrails: no secrets; no unrelated docs/plans unless explicitly committing plan artifact.
   Verification: `git diff --stat`, `git diff --cached --stat`, `git diff --cached`.
2. What: commit with repository style.
   Where: git.
   Why: preserve atomic reviewable change.
   Acceptance criteria: one commit with concise subject, e.g. `Fix Rust audit follow-ups`.
   Guardrails: do not create empty commit.
   Verification: `git log -1 --oneline`.
3. What: push branch without force.
   Where: origin remote.
   Why: required for PR.
   Acceptance criteria: branch has upstream.
   Guardrails: `git push -u origin <branch>` only when no upstream; never force.
   Verification: push output and `git status --short --branch`.
4. What: create PR with summary and verification evidence.
   Where: GitHub via `gh pr create`.
   Why: user requested PR.
   Acceptance criteria: PR URL returned.
   Guardrails: verify `gh auth status`; if unavailable, return compare URL fallback.
   Verification: `gh pr create --base <default> --title "Fix Rust audit follow-ups" --body-file -`.

## Risks / unknowns

- Observed: `src/persistence.rs` already has Unix PID liveness tests; safest additions stay in same test module.
- Observed: `CHANGELOG.md` has empty Unreleased section and grouped headings convention.
- Observed: `deny.toml` already has narrow `RUSTSEC-2025-0141` ignore for `syntect` packdump path.
- Unknown: Windows detached updater behavior cannot be fully integration-tested on macOS. Use unit/fake-runner coverage and preserve cfg boundaries.
- Unknown: `cargo-deny` may not be installed in implementation environment; report explicitly if unavailable.

## Ready for implementation

YES
