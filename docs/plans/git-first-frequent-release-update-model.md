# Git-First Frequent Release and Update Model Plan

## Objective

Define and implement a small, durable release/update model for frequent `magi-code` releases that keeps Git as the primary distribution channel, avoids package registries as the default path, and preserves room for later binary distribution.

## Current Evidence

- `Cargo.toml` declares crate `magi-code` at version `0.1.0` and builds one binary named `magi-code`.
- `README.md` documents local clone/build/install through `cargo install --path .`, but not stable Git install/update commands.
- `CHANGELOG.md` has an `Unreleased` section and explicitly notes no release tags were found.
- `src/cli/mod.rs` uses Clap without an explicit `version`, so `magi-code --version` is not currently planned/documented as a release-verification surface.
- Prior context: GitHub remote is `git@github.com:magimetal/magi-code.git`; user prefers Git over crates.io/Homebrew; Cargo embeds package version through `CARGO_PKG_VERSION`.

## Recommendation

Use a tag-first Git release model for users, with `main` reserved for fast development snapshots.

- Stable install command: `cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag v0.1.0 --locked`.
- Stable update command: `cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force`.
- Fast-track developer update command: `cargo install --git ssh://git@github.com/magimetal/magi-code.git --branch main --locked --force`.
- Release tags: signed or annotated SemVer tags named `vMAJOR.MINOR.PATCH`; never move tags.
- Frequent-release cadence: patch releases for safe fixes/docs, minor releases for user-visible features, major releases only for breaking CLI/config/session behavior.
- Update notification: add an opt-in/lightweight GitHub Releases tag check that compares `CARGO_PKG_VERSION` with the latest stable `v*` tag, rate-limited in local state.

Why: Git tags give the user a stable, reproducible anchor while still allowing frequent releases. Installing from `main` is useful, but it should be documented as a moving preview channel, not the default stable path. Entropy does not need a marketing department.

## Phase 1 — Release Ground Rules and Documentation

### Task 1.1 — Define stable vs preview channels in README

**What**

Add a README section for Git-first install/update commands with two channels:

1. Stable tagged channel for normal users.
2. `main` preview channel for users who explicitly accept breakage.

**References**

- `README.md`
- `Cargo.toml`

**Acceptance criteria**

- README contains a stable install command using the GitHub remote and a concrete tag placeholder such as `v0.1.0`.
- README contains a stable update command using `--force` and a new tag placeholder.
- README clearly labels `main` installs as preview/development snapshots.
- README explains `--locked` should be used so installs respect `Cargo.lock`.

**Guardrails**

- Do not present crates.io, Homebrew, or curl installers as the primary path.
- Do not recommend installing from `main` as the stable/default user path.
- Do not use mutable tags such as `latest` for installation.

**Verification**

Manual README review. Suggested command after implementation:

```sh
rg -n "cargo install --git|--tag|--branch main|--locked|--force" README.md
```

### Task 1.2 — Establish release checklist in changelog or docs

**What**

Document the exact manual release flow for frequent small releases.

Recommended checklist:

```sh
# 1. choose version
# patch: fixes/docs; minor: user-visible features; major: breaking changes

# 2. update Cargo.toml version and CHANGELOG.md
$EDITOR Cargo.toml CHANGELOG.md

# 3. verify locally
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings

# 4. commit release metadata
git add Cargo.toml Cargo.lock CHANGELOG.md README.md
git commit -m "release: vX.Y.Z"

# 5. create an immutable release tag
git tag -a vX.Y.Z -m "magi-code vX.Y.Z"
git push origin main
git push origin vX.Y.Z

# 6. publish GitHub Release from tag with changelog notes
```

**References**

- `CHANGELOG.md`
- `README.md`
- Optional: `docs/release.md` if a separate release checklist is preferred later

**Acceptance criteria**

- Release checklist names all mutable files expected during a release.
- Checklist includes verification before tagging.
- Checklist requires tag push after `main` push.
- Checklist says tags are immutable and must not be retagged.

**Guardrails**

- Do not automate release tagging before the manual process is proven.
- Do not create release tags without updating `CHANGELOG.md` out of `Unreleased`.
- Do not tag from a dirty working tree.

**Verification**

Manual doc review plus:

```sh
rg -n "git tag -a|git push origin v|Cargo.toml|CHANGELOG|clippy" README.md CHANGELOG.md docs || true
```

## Phase 2 — Version Surface and Update Check Design

### Task 2.1 — Expose package version through the CLI

**What**

Add Clap version metadata so users and scripts can run:

```sh
magi-code --version
```

Expected output should include `magi-code` and the package version from `Cargo.toml`.

**References**

- `src/cli/mod.rs`
- `Cargo.toml`
- CLI tests near existing `src/cli/mod.rs` test module, if suitable

**Acceptance criteria**

- `magi-code --version` works.
- Version source is Cargo package metadata, not a duplicated string.
- README update instructions tell users to check installed version with `magi-code --version`.

**Guardrails**

- Do not hard-code version strings outside Cargo metadata.
- Do not alter existing CLI flags or prompt behavior.

**Verification**

```sh
cargo run --bin magi-code -- --version
cargo test cli
```

### Task 2.2 — Add a manual update-check command first, not automatic nagging

**What**

Add a small update-check surface that queries GitHub release/tag metadata and compares it with `CARGO_PKG_VERSION`.

Recommended first command:

```sh
magi-code update-check
```

or, if subcommands are intentionally avoided for now:

```sh
magi-code --check-update
```

Preferred design for long-term CLI clarity: add a subcommand enum with `update-check`, while preserving existing prompt mode behavior.

**References**

- `src/cli/mod.rs`
- `src/config/` or `src/paths` equivalents for rate-limit state placement, if reused
- `README.md`
- `Cargo.toml` dependency set already includes blocking `reqwest` and `serde_json`

**Acceptance criteria**

- Command reports one of: up to date, update available, unable to check.
- Comparison ignores prerelease tags unless a future preview flag is explicitly added.
- Output includes exact update command for the latest stable tag:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force
```

- Network failures are non-fatal and return a clear diagnostic.

**Guardrails**

- Do not block normal CLI startup on update network calls.
- Do not require GitHub authentication.
- Do not treat `main` as newer than a stable tag.
- Do not scrape HTML; use GitHub Releases API or tags API.
- Do not add a self-updater that overwrites the running executable in the first pass.

**Verification**

```sh
cargo test update
cargo run --bin magi-code -- update-check
```

Manual negative-path check with network disabled or mocked tests should verify graceful failure.

## Phase 3 — Optional Passive Notification

### Task 3.1 — Add rate-limited passive update notice after manual check exists

**What**

After `update-check` is implemented and tested, optionally run a passive check at CLI startup for interactive modes only. Store last-check timestamp and last-seen version under `~/.mc/state` or existing runtime state conventions.

Recommended defaults:

- Disabled by default for the first release containing update-check, or enabled only for interactive modes if user preference is clear.
- If enabled, check at most once per 24 hours.
- Never run during `--print`, scripted one-shot prompt mode, `--version`, or CI-like noninteractive mode.
- Timeout quickly, e.g. 750-1500 ms.

**References**

- `src/cli/mod.rs`
- `src/config/` settings handling if adding `update_check` preference
- Runtime paths under `~/.mc/state`
- `README.md`

**Acceptance criteria**

- Passive checks never delay scripted output materially.
- User can disable passive checks if they exist.
- Passive notice prints a concise command to update and then gets out of the way.
- State file write uses existing atomic persistence conventions if available.

**Guardrails**

- Do not print update notices into plain script-safe `--print` output.
- Do not send provider/model/auth/session data to GitHub.
- Do not fail startup because update checking failed.
- Do not check more often than the documented rate limit.

**Verification**

```sh
cargo test update
MC_HOME=$(mktemp -d) cargo run --bin magi-code -- --no-session
MC_HOME=$(mktemp -d) cargo run --bin magi-code -- --print "ok"
```

Manual acceptance: no update notice appears in `--print` stdout.

## Phase 4 — Frequent Release Operations

### Task 4.1 — Adopt small-release semantics

**What**

Use a predictable release cadence that supports frequent updates without making every commit a stable release.

Recommended semantics:

- `main`: always mergeable, may be ahead of latest stable release, acceptable for preview installs.
- `vX.Y.Z`: stable user install/update anchor.
- Patch release: bug fix, docs correction, small non-breaking polish.
- Minor release: new command, new visible capability, config addition, notable UX change.
- Major release: breaking CLI flags, config format, session compatibility, or behavior contract.

**References**

- `CHANGELOG.md`
- `README.md`
- GitHub Releases page for `magimetal/magi-code`

**Acceptance criteria**

- Every stable release has a tag and changelog entry.
- Release notes can be copied from `CHANGELOG.md`.
- Users never need to know a commit SHA for normal stable updates.

**Guardrails**

- Do not release directly from unreviewed local work.
- Do not skip changelog updates for frequent patch releases; small does not mean invisible.
- Do not move or delete published release tags.

**Verification**

For each release:

```sh
git status --short
git tag --list 'v*' --sort=-v:refname | head
git show --stat vX.Y.Z
```

### Task 4.2 — Keep binary distribution as a later enhancement

**What**

Defer GitHub Actions-built release binaries until the Git install/update path is proven. When added, attach checksummed binaries to GitHub Releases but keep Git install as the documented primary path unless user preference changes.

**References**

- `.github/workflows/` if release workflow is added later
- `README.md`

**Acceptance criteria**

- No first-pass dependency on Homebrew, crates.io, curl installers, or OS package managers.
- Future binary artifacts are tied to immutable tags and checksums.

**Guardrails**

- Do not add an unauthenticated shell pipe installer as the primary path.
- Do not distribute binaries without checksums.

**Verification**

Manual release artifact review if/when this phase is implemented.

## Tradeoffs

- Tagged Git installs are slightly more manual than `cargo install magi-code`, but they match the user's Git-first preference and avoid registry publishing work.
- Installing from `main` is fastest for frequent updates, but it is mutable and can break users. Keep it as preview.
- A manual `update-check` command is less aggressive than automatic checks, but it avoids surprising network calls and protects script-safe output.
- GitHub Releases API adds a network dependency for update checks. Failure must be informational, never fatal.
- No self-updater keeps first implementation small and safe. Users already have a reliable update mechanism through `cargo install --git --tag ... --force`.

## First Implementation Order

1. README Git install/update docs and release checklist.
2. Clap/Cargo-backed `magi-code --version` support.
3. First `v0.1.0` annotated tag and GitHub Release notes from `CHANGELOG.md` after verification.
4. Manual `update-check` command with tests and clear no-network behavior.
5. Optional passive, rate-limited interactive notification.
6. Later: GitHub Actions release binaries with checksums, if source builds become inconvenient.

## Open Risks / Unknowns

- **Unknown:** Whether the user wants SSH-only install commands or both SSH and HTTPS examples. SSH matches the known remote; HTTPS may be easier for users without GitHub SSH keys.
- **Unknown:** Whether passive update checks should be enabled by default. Safer first move: manual command only.
- **Inferred:** Frequent releases will benefit more from immutable tags plus clear changelog discipline than from publishing to a package registry.
- **Observed:** `CHANGELOG.md` is already structured for releases but currently has only `Unreleased` and no tags.
