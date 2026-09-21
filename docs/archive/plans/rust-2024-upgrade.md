# Rust 2024 Edition Upgrade Plan

## Objective

Migrate `magi-code` from Rust 2021 to Rust 2024 with explicit MSRV, scoped documentation updates, and full Rust verification.

## Scope

- In scope:
  - `Cargo.toml` package edition and MSRV metadata.
  - Mechanical Rust source changes required by Rust 2024 edition migration.
  - README/docs references to Rust edition and minimum Rust version.
  - Verification with project-standard Rust commands plus explicit MSRV verification.
- Out of scope:
  - Dependency upgrades unrelated to Rust 2024 compatibility.
  - CLI behavior, provider behavior, auth/session/tool semantics, TUI behavior, or release process redesign.
  - Manual edits to generated `AGENTS.md` files.
  - Historical plan-file edits outside this plan.
  - Fixing existing README package version badge drift (`0.13.0`) versus `Cargo.toml` package version (`0.14.0`); note it in the implementation report as pre-existing and outside Rust-edition scope.
  - PRD/ADR creation.

## Evidence

### Observed

- `Cargo.toml` declares one package, one library (`magi_code`), and one binary (`magi-code`).
- `Cargo.toml` currently has `edition = "2021"` and no `rust-version`.
- `Cargo.toml` package version is `0.14.0`.
- No `rust-toolchain` or `rust-toolchain.toml` file exists at repo root.
- `README.md` has a Rust 2021 badge and repository layout text: `Cargo.toml # Rust 2021 crate; lib ...`.
- `README.md` currently has an existing package version badge showing `0.13.0`, which does not match `Cargo.toml` package version `0.14.0`.
- `docs/release.md` uses Cargo install/update commands with `--locked` but has no observed Rust edition requirement text.
- Repository instructions list verification commands: `cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy -- -D warnings`, and `cargo run --bin magi-code -- --help`.
- `src/AGENTS.md` says read matching child docs before source-area changes and keep the shipped Cargo binary as `magi-code`.
- `docs/AGENTS.md` says `docs/plans` are historical execution aids and source/README/tests win.

### Inferred

- Rust 2024 edition requires Rust 1.85.0 or newer, so the upgrade should set `rust-version = "1.85.0"` to make the MSRV explicit for Cargo users and release installs.
- Source compatibility risk appears low, but Rust 2024 migration lints should still be applied through `cargo fix --edition` before switching the edition.

## Ordered Tasks

### Task 1 — Preflight instructions, current tree, and toolchain

**What**

Confirm implementation starts from current repository instructions, known worktree state, and compatible Rust toolchain.

**References**

- `AGENTS.md`
- `AGENTS_CUSTOM.MD`
- `src/AGENTS.md`
- `docs/AGENTS.md`
- `Cargo.toml`
- `README.md`
- `docs/release.md`
- Root working tree

**Steps**

1. Read current repository instructions before implementation work:
   ```sh
   sed -n '1,220p' AGENTS.md
   test ! -f AGENTS_CUSTOM.MD || sed -n '1,220p' AGENTS_CUSTOM.MD
   sed -n '1,220p' src/AGENTS.md
   sed -n '1,220p' docs/AGENTS.md
   ```
2. Run:
   ```sh
   git status --short
   rustc --version
   cargo --version
   ```
3. Confirm `rustc` is `1.85.0` or newer for Rust 2024 work.
4. Read current `Cargo.toml`, README Rust references, and non-historical, non-generated docs Rust edition/MSRV references:
   ```sh
   rg 'Rust 2021|edition\s*=\s*"2021"|Rust 2024|rust-version|MSRV|Rust 1\.' \
     Cargo.toml README.md docs \
     -g '!docs/plans/**' \
     -g '!**/AGENTS.md'
   ```
5. Confirm README version badge drift (`0.13.0` badge vs `Cargo.toml` `0.14.0`) is pre-existing and record it as out of scope, not bundled into this Rust-edition change.

**Acceptance criteria**

- Required repository, source, and docs instructions are read before edits.
- Toolchain is confirmed as Rust 1.85.0+ before editing, or implementation stops and reports blocker.
- Existing uncommitted user changes are identified and not overwritten.
- All Rust edition/MSRV references needing updates are listed, excluding `docs/plans/**` and `**/AGENTS.md` historical/generated matches.
- README package version badge drift is acknowledged as pre-existing and not changed by this plan.

**Guardrails**

- Do not stash, reset, clean, or discard user changes.
- Do not edit generated `AGENTS.md` files directly.
- Do not upgrade dependencies in this task.
- Do not correct README package version badge drift as part of this Rust-edition upgrade.

**Verification**

- Command output from `git status --short`, `rustc --version`, `cargo --version`, and targeted `rg ...` is captured in final implementation report.
- Implementation report explicitly states whether `src/AGENTS.md` and `docs/AGENTS.md` were read before related source/docs edits.

### Task 2 — Gate target files, then run Rust edition migration fix pass while crate is still Rust 2021

**What**

Protect user changes in migration target files, then apply compiler-provided Rust 2024 compatibility rewrites before changing `Cargo.toml` edition.

**References**

- `src/AGENTS.md`
- Rust source files under `src/`
- Tests under `tests/`
- `Cargo.toml`

**Steps**

1. Confirm `src/AGENTS.md` was read in Task 1 before any source edit.
2. Check dirty state only for files that `cargo fix --edition` may modify:
   ```sh
   git status --short -- Cargo.toml src tests
   ```
3. If `Cargo.toml`, `src/`, or `tests/` has uncommitted user changes, stop before `cargo fix`; report exact dirty paths and request a clean target-file state or explicit next instruction.
4. With `Cargo.toml` still at `edition = "2021"`, run:
   ```sh
   cargo fix --edition --allow-dirty --allow-staged
   ```
5. Inspect the resulting diff:
   ```sh
   git diff -- Cargo.toml src tests
   ```
6. Keep only mechanical edition-compatibility changes produced by Cargo/Rust lints.

**Acceptance criteria**

- Dirty-tree gate for `Cargo.toml`, `src/`, and `tests/` runs before `cargo fix --edition`.
- `cargo fix --edition` is not run when target files have uncommitted user changes unless user explicitly allows it after blocker report.
- `cargo fix --edition` completes successfully, or any failure is captured with exact output and resolved before proceeding.
- Diff contains only Rust 2024 compatibility changes.
- No behavior-oriented refactors or unrelated cleanup are introduced.

**Guardrails**

- Do not use broad `allow` attributes to silence edition warnings.
- Do not change public APIs unless compiler migration requires it.
- Do not modify dependency versions or feature flags.
- Do not rely on `--allow-dirty` as permission to overwrite target-file user changes; the target-file gate controls that.

**Verification**

- `git status --short -- Cargo.toml src tests`
- `cargo fix --edition --allow-dirty --allow-staged`
- `git diff -- Cargo.toml src tests`

### Task 3 — Update package edition and MSRV metadata

**What**

Switch package to Rust 2024 and declare minimum supported Rust version.

**References**

- `Cargo.toml`

**Steps**

1. Change package metadata:
   ```toml
   edition = "2024"
   rust-version = "1.85.0"
   ```
2. Keep existing package name, version, library target, binary target, dependencies, and dev-dependencies unchanged.
3. Re-read `Cargo.toml` after edit.

**Acceptance criteria**

- `Cargo.toml` has `edition = "2024"`.
- `Cargo.toml` has `rust-version = "1.85.0"` in `[package]`.
- No dependency or target metadata changed unless required by a verified Rust 2024 compiler error.

**Guardrails**

- Do not add `rust-toolchain` unless user explicitly requests pinned local toolchain behavior.
- Do not add another Cargo binary target.
- Do not route any provider/auth settings into Cargo metadata.
- Do not change `version = "0.14.0"` in this Rust-edition task.

**Verification**

- `rg 'edition\s*=\s*"2024"|rust-version\s*=\s*"1\.85\.0"' Cargo.toml`
- Re-read `Cargo.toml` and confirm only intended package metadata changed.

### Task 4 — Update user-facing Rust edition/MSRV documentation

**What**

Make README/docs match the new edition and minimum Rust version.

**References**

- `docs/AGENTS.md`
- `README.md`
- `docs/release.md` if Rust version/edition references are found
- Other files under `docs/` only if search finds non-historical, non-generated Rust edition/MSRV references

**Steps**

1. Confirm `docs/AGENTS.md` was read in Task 1 before any `docs/` edit.
2. Update README badge from Rust 2021 to Rust 2024.
3. Update README requirements to state Rust 1.85.0+ with Cargo.
4. Update README repository layout line from `Rust 2021 crate` to `Rust 2024 crate`.
5. Search non-historical, non-generated docs and update only concrete stale edition/MSRV references:
   ```sh
   rg 'Rust 2021|edition\s*=\s*"2021"|MSRV|Rust 1\.' \
     README.md docs \
     -g '!docs/plans/**' \
     -g '!**/AGENTS.md'
   ```

**Acceptance criteria**

- README visible badge and repository layout text say Rust 2024.
- README requirements identify Rust 1.85.0+.
- No stale Rust 2021 edition references remain in non-generated, non-historical user-facing docs.
- `docs/release.md` remains unchanged unless it contains a concrete Rust version/edition reference needing correction.
- README package version badge drift remains untouched and is reported as existing out-of-scope drift.

**Guardrails**

- Do not describe `mc` as an in-repo binary.
- Do not alter install/update command semantics.
- Do not edit generated `AGENTS.md` files directly, even though generated guidance may still mention Rust 2021 until regenerated.
- Do not edit `docs/plans/**` for stale-reference cleanup; historical plan text may mention previous editions.
- Do not bundle README package version badge correction with this Rust-edition update.

**Verification**

- `rg 'Rust 2021|edition\s*=\s*"2021"' README.md docs Cargo.toml -g '!docs/plans/**' -g '!**/AGENTS.md'`
- `rg 'Rust 2024|rust-version|1\.85\.0' README.md Cargo.toml`

### Task 5 — Build and test under Rust 2024 and declared MSRV

**What**

Verify compile, tests, lints, formatting, CLI entrypoint, and explicit MSRV compatibility after migration.

**References**

- Entire crate
- `tests/foundation.rs`
- `src/bin/magi-code.rs`
- `Cargo.lock`

**Steps**

1. Format if needed:
   ```sh
   cargo fmt
   ```
2. Run project verification:
   ```sh
   cargo fmt --check
   cargo check
   cargo test
   cargo clippy -- -D warnings
   cargo run --bin magi-code -- --help
   ```
3. Run exact declared-MSRV verification against locked dependencies:
   ```sh
   cargo +1.85.0 check --locked
   ```
4. If `cargo +1.85.0 check --locked` cannot run because the `1.85.0` toolchain is unavailable, report MSRV verification as unverified with exact rustup/toolchain error and do not claim MSRV pass.
5. If a command fails, fix only Rust 2024 migration fallout and re-run the failed command plus any later commands.

**Acceptance criteria**

- All listed project verification commands pass.
- `cargo +1.85.0 check --locked` passes, or final report explicitly marks MSRV verification unverified with exact blocker output.
- Any source changes after failures are tied to concrete compiler/clippy/test output.
- `magi-code` binary target remains `magi-code`; no `mc` binary target is introduced.

**Guardrails**

- Do not suppress clippy warnings with broad crate/module allowances.
- Do not change CLI behavior or provider/session/tool behavior to satisfy unrelated tests.
- Do not add dependencies unless a verified Rust 2024 compatibility issue has no standard-library or existing-crate fix.
- Do not claim MSRV support unless the exact `cargo +1.85.0 check --locked` command succeeds.

**Verification**

- `cargo fmt --check`
- `cargo check`
- `cargo test`
- `cargo clippy -- -D warnings`
- `cargo run --bin magi-code -- --help`
- `cargo +1.85.0 check --locked` or explicit unverified MSRV report with exact blocker output

### Task 6 — Final consistency and dead-code check

**What**

Ensure edition upgrade is complete, scoped, and free of stale active references or unused migration artifacts.

**References**

- `Cargo.toml`
- `README.md`
- `docs/`
- `src/`
- `tests/`

**Steps**

1. Search for stale active Rust 2021 references while excluding historical plans and generated agent guidance:
   ```sh
   rg 'Rust 2021|edition\s*=\s*"2021"' \
     Cargo.toml README.md docs src tests \
     -g '!docs/plans/**' \
     -g '!**/AGENTS.md'
   ```
2. If matches remain only in excluded historical/generated files, report them as allowed historical/generated matches rather than editing them.
3. Review final diff:
   ```sh
   git diff -- Cargo.toml README.md docs src tests
   git status --short
   ```
4. Remove unused imports/exports introduced by migration, if any.

**Acceptance criteria**

- No stale active Rust 2021 references remain outside `docs/plans/**` or `**/AGENTS.md`.
- Any generated `AGENTS.md` or historical `docs/plans/**` stale matches are called out instead of manually edited.
- Final diff is limited to Cargo metadata, mechanical edition changes, and matching Rust edition/MSRV docs updates.
- No unused imports/exports remain from migration changes.
- README package version badge drift is still excluded from this diff unless user separately requested it.

**Guardrails**

- Do not delete files unless references are checked first.
- Do not edit unrelated docs or implementation details.
- Do not regenerate broad generated docs unless user explicitly requests that follow-up.
- Do not treat `docs/plans/**` as shipped truth when source, README, PRD/ADR indexes, or tests disagree.

**Verification**

- `rg 'Rust 2021|edition\s*=\s*"2021"' Cargo.toml README.md docs src tests -g '!docs/plans/**' -g '!**/AGENTS.md'`
- `git diff -- Cargo.toml README.md docs src tests`
- `git status --short`

## Risks and Mitigations

| Risk | Type | Impact | Mitigation |
| --- | --- | --- | --- |
| Rust 1.85.0+ not installed locally | Observed during implementation if toolchain check fails | Cannot verify Rust 2024 crate | Stop before edits or install/update toolchain outside repo, then restart verification. |
| Exact `cargo +1.85.0 check --locked` toolchain unavailable | Observed during implementation if rustup lacks 1.85.0 | MSRV claim cannot be verified | Report MSRV verification as unverified with exact output; do not claim pass until command succeeds. |
| Generated `AGENTS.md` still says Rust 2021 | Inferred | Internal guidance may be stale after upgrade | Do not edit generated file directly; report follow-up to regenerate agent docs if generator is available/requested. |
| Historical `docs/plans/**` still says Rust 2021 | Inferred | Stale search may produce expected historical matches | Exclude `docs/plans/**` from active stale-reference checks and report historical matches only if relevant. |
| Dirty target files before `cargo fix --edition` | Observed during implementation if status shows paths | Cargo fix may overwrite user work or mix changes | Gate with `git status --short -- Cargo.toml src tests`; stop if target files are dirty without explicit user instruction. |
| `cargo fix --edition` modifies source unexpectedly | Inferred | Behavior drift risk | Inspect diff immediately; keep only mechanical compiler-suggested migration changes. |
| Rust 2024 introduces new compiler/clippy findings | Inferred | Build/lint failure | Fix smallest migration-specific issue, avoid broad suppressions, re-run verification. |
| Declared MSRV conflicts with dependency effective MSRV | Inferred | Users with Rust 1.85.0 may fail to build if dependencies require newer Rust | Verify with `cargo +1.85.0 check --locked`; if conflict appears, report exact crate/version and decide whether to raise MSRV or adjust dependency only with evidence. |
| README package version badge drift remains | Observed | Separate docs inconsistency persists | Keep out of Rust-edition scope; report as existing drift for separate follow-up. |

## Rollback Plan

If migration cannot be completed cleanly:

1. Preserve command outputs and failure logs.
2. Revert only files changed by implementation:
   - `Cargo.toml`
   - Rust source/test files changed by `cargo fix --edition`
   - README/docs files changed for Rust 2024 wording
3. Confirm rollback:
   ```sh
   git diff -- Cargo.toml README.md docs src tests
   git status --short
   ```
4. Report blocker with exact failing command and output.

## Implementation Completion Criteria

Implementation is complete only when:

- `Cargo.toml` declares `edition = "2024"` and `rust-version = "1.85.0"`.
- README/docs user-facing Rust references match Rust 2024 and Rust 1.85.0+.
- Rust 2024 compatibility changes are mechanical and scoped.
- Active stale-reference checks exclude `docs/plans/**` and `**/AGENTS.md`, and no stale active Rust 2021 references remain.
- Dirty target-file gate runs before `cargo fix --edition`.
- Implementation confirms `src/AGENTS.md` was read before source edits and `docs/AGENTS.md` was read before docs edits.
- All project verification commands pass:
  ```sh
  cargo fmt --check
  cargo check
  cargo test
  cargo clippy -- -D warnings
  cargo run --bin magi-code -- --help
  ```
- Exact MSRV verification passes, or final report explicitly says MSRV verification is unverified with exact blocker output:
  ```sh
  cargo +1.85.0 check --locked
  ```
- Final implementation report includes changed files, command results, README package version badge drift as out of scope, and any remaining generated-doc follow-up.
