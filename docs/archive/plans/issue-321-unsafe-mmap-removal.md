# Issue 321: Remove unsafe mmap reads from grep

## Objective

Replace unsafe memory-mapped reads in native grep with bounded safe file reads. Preserve grep byte limits, truncation metadata, ordinary special-file handling, and stable output. Remove direct `memmap2` use and dependency while documenting its transitive retention through `grep-searcher`.

## Scope and evidence

- **Observed:** Before implementation, `src/tools/grep/reader.rs` imported `memmap2`, mapped files in full-file and prefix branches, and indexed mapped slices. The local `SAFETY` note could not account for external truncate/replace mutation.
- **Observed:** `ReadKind::Mmap` was used only by reader tests; `src/tools/grep/engine.rs:349-362` ignores kind. No public API or output metadata exposes it.
- **Observed:** `MAX_FILE_BYTES` is 4 MiB and `SMALL_FILE_READ_BYTES` is 128 KiB. Full reads currently use the metadata size; oversized reads return exactly a 4 MiB prefix and mark `truncated`.
- **Observed:** `Cargo.toml:32` directly declares `memmap2`; after cleanup, `Cargo.lock` retains `memmap2` transitively through `grep-searcher`, so lockfile absence is not an acceptance criterion. Historical documentation references are not dependency/source truth.
- **Inferred:** `ReadKind` can safely change from the misleading `Mmap` name to a buffered full-read variant because it is crate-private and test-only observable. Keep `Empty`, `Small`, and `Prefix` semantics.
- **Unknown:** Exact mutation timing is OS/filesystem dependent. Tests must assert safety and bounded outcomes, not one deterministic byte snapshot.

## Ordered implementation plan

### 1. Establish regression coverage before changing reader

- **What:** Add focused deterministic tests in `src/tools/grep/reader.rs` for safe full reads, bounded growth, opened-file truncation, and opened-file replacement. Update existing large-file policy test to assert buffered `ReadKind`, not `Mmap`.
- **Where:** `src/tools/grep/reader.rs`, existing `#[cfg(test)] mod tests`.
- **Why:** Lock down current byte/truncation behavior and reproduce the unsafe mutation boundary before implementation.
- **Acceptance criteria:** Tests cover empty, small, >small and <=max, >max prefix, small-metadata growth below and beyond the cap, opened-file truncation/replacement, and synchronized concurrent mutation. Each read asserts bounded bytes and `bytes_scanned == bytes.len()`; growth beyond the cap reports `truncated == true`.
- **Guardrails:** Use `tempfile`; synchronize writer/reader overlap with channels/barriers rather than sleeps; do not use real workspace paths, APIs requiring credentials/network, or assertions on race-dependent exact bytes outside synchronized mutation steps. Keep coverage deterministic and bounded for the default test suite.
- **Verification:** Run focused reader tests repeatedly. Concurrent test must prove writer activity during every reader call and assert each synchronized normal outcome plus byte/truncation invariants.

### 2. Replace mmap with bounded buffered reads

- **What:** Remove `memmap2::Mmap`, `mmap_file`, unsafe code, and mapping branches. Implement safe buffered/file reads with explicit byte caps derived from `SMALL_FILE_READ_BYTES` and `MAX_FILE_BYTES`.
- **Where:** `src/tools/grep/reader.rs:1-123`.
- **Why:** A normal `File` read cannot fault from a concurrently truncated mapping; explicit caps prevent growth from bypassing grep's byte budget.
- **Implementation contract:**
  - Retain metadata/type checks and skip `NotFound`/`PermissionDenied` behavior.
  - Open after metadata validation as today; operate on the opened file, so replacement at the path cannot redirect an already-open read.
  - For every non-empty file at or below `MAX_FILE_BYTES`, read through the same bounded reader with `MAX_FILE_BYTES + 1` probe capacity; use observed metadata size only as a capacity hint, report actual bytes obtained, and classify `ReadKind::Small` or `ReadKind::Buffered` by the observed threshold. Growth beyond the cap reports `truncated == true` without exceeding the cap.
  - For files above `MAX_FILE_BYTES`, read at most the prefix cap, preserve `ReadKind::Prefix`, report actual `bytes_scanned`, and set `truncated` according to the existing size-based contract while handling short reads as ordinary results/errors rather than unsafe access.
  - Preserve `ReadOutcome::Skipped`, `ReadKind::Empty`, owned `Vec<u8>` output, and downstream `engine.rs` behavior.
- **Acceptance criteria:** No `unsafe` or mmap symbol remains in grep reader; every read is bounded by the configured cap; existing output, byte accounting, and truncation tests remain valid; mutation causes content or a normal I/O error, never a crash.
- **Guardrails:** Do not change grep matching, walker behavior, parallel strategy, output format, cancellation, limits, or unrelated dependency versions. Do not add a replacement dependency.
- **Verification:** Run `cargo test reader` (or the narrow module filter used by repository conventions), then inspect the diff and source search for `unsafe`, `Mmap`, `mmap`, and `memmap2`.

### 3. Resolve dependency and lockfile cleanup

- **What:** Remove direct `memmap2` declaration and regenerate the lockfile through Cargo after source cleanup.
- **Where:** `Cargo.toml:20-35`, `Cargo.lock` package/dependency entries.
- **Why:** Prevent dead unsafe-I/O dependency from remaining in the application graph.
- **Acceptance criteria:** `memmap2` is absent from `Cargo.toml` and Rust source references; `Cargo.lock` retains only the transitive package/edge required by `grep-searcher`; no unrelated lockfile upgrades or dependency churn are introduced.
- **Guardrails:** Do not remove `memchr` or other grep dependencies unless Cargo proves they are unused; historical changelog/ADR text is not edited merely because it mentions prior grep architecture.
- **Verification:** Run literal repository search for direct `memmap2` use in `Cargo.toml` and Rust source; run `cargo tree -i memmap2` to confirm the transitive `grep-searcher` path; run `cargo check --all-targets --all-features` to validate lockfile resolution.

### 4. Update changelog

- **What:** Add one concise `Unreleased > Fixed` entry for issue 321.
- **Where:** `CHANGELOG.md:7-14`.
- **Why:** Record removal of unsafe mmap reads and safe bounded behavior for mutable workspace files as required by issue workflow.
- **Acceptance criteria:** Entry names issue 321 and accurately states safe bounded reads plus preserved grep limits/mutation handling.
- **Guardrails:** Do not rewrite historical entries or claim stronger consistency than tests establish.
- **Verification:** Re-read `CHANGELOG.md`; confirm formatting matches nearby entries.

### 5. Full credential-free verification and review gate

- **What:** Re-read all changed files, inspect diff, run focused mutation/reader tests first, then repository checks.
- **Where:** Worktree root and changed files.
- **Why:** Prove safety, behavior preservation, dependency cleanup, and build health before commit.
- **Acceptance criteria:** All available checks pass: `cargo fmt --check`; focused grep reader and mutation tests; `cargo check --all-targets --all-features`; `cargo test --quiet`; `cargo clippy --all-targets --all-features -- -D warnings` (also acceptable to run repository-prescribed `cargo clippy -- -D warnings` if all-targets/all-features is unavailable). No credentials or network-dependent tests are required.
- **Guardrails:** Do not suppress warnings, skip failed tests, run destructive commands, or include secret material in output/artifacts. If platform-specific stress behavior is unavailable, report exact command and limitation rather than changing safety assertions.
- **Verification:** Save command results in handoff/PR notes; final source search must prove no unsafe mmap remains in grep reader and dependency search is clean.

### 6. Commit, push, and linked PR

- **What:** Commit only scoped implementation, tests, manifest/lock cleanup, changelog, and this plan artifact; later push current `issue-321` branch and create linked PR.
- **Where:** Git worktree and GitHub repository.
- **Why:** Complete `$git-issue-fix --issue=321` end-to-end workflow without contradicting the plan artifact's inclusion in the implementation scope.
- **Acceptance criteria:** Commit contains reader/tests, manifest/lock cleanup, changelog, and factual plan update only; branch push succeeds; PR title identifies issue 321; PR body summarizes unsafe mmap removal, bounded read semantics, mutation tests, verification commands, and includes `Closes #321`.
- **Guardrails:** Confirm clean diff contains no unrelated edits; do not force-push, expose credentials, or claim checks that did not run. Use repository commit-message conventions after inspecting recent history.
- **Verification:** Run `git status --short`, `git diff --check`, inspect `git diff`, then commit/push and verify PR URL/status with `gh pr view`.

## Acceptance checklist

- [ ] Grep reader uses only safe bounded file/buffer reads; no unsafe mapping or direct mmap dependency.
- [ ] Empty/small/full/prefix read behavior preserves byte limits, `bytes_scanned`, truncation, skipped files, and downstream grep output.
- [ ] Opened-file truncate/replace/growth tests assert reads, `bytes_scanned == bytes.len()`, `bytes <= MAX_FILE_BYTES`, and growth `truncated=true` without crash/panic.
- [ ] `memmap2` removed from manifest and Rust source; Cargo lockfile retains only transitive `grep-searcher` path; no unrelated dependency churn.
- [ ] `CHANGELOG.md` records issue 321 under Unreleased/Fixed.
- [ ] Focused tests pass before full credential-free Cargo verification.
- [ ] Scoped commit pushed and PR includes `Closes #321`.

## Documentation decision

No PRD, ADR, or RFC. This is a narrowly scoped bug fix restoring safe behavior inside established grep architecture; no new user-facing feature, subsystem, persistence/config format, public contract, or architectural convention is introduced.
