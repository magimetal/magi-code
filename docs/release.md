# Release process

This is the authoritative procedure for normal `magi-code` releases: crates.io first, then an immutable tag and GitHub Release. `main` is development-only. Version-specific plans and incidents belong in the [release archive](archive/index.md); update this procedure only when the process changes.

## Scope and safeguards

- Use an exact `VERSION=X.Y.Z`, `CRATE=magi-code`, and `TAG=v${VERSION}`. Check live registry and repository state, not historical records. If the crate itself is unpublished, follow the separate [first-publication runbook](archive/first-publication.md).
- An explicit end-to-end release instruction covers the release commit, pushes, crates.io publication, and stable GitHub Release. Respect narrower requests: preparation, Cargo-only, and GitHub-only instructions do not authorize other actions.
- Agree on the complete official notes once. That reply may also authorize publication. Continue without repeated confirmation unless permission is revoked or the version, requested actions, shipped behavior (including license, security, or compatibility), or note substance materially changes.
- Release from clean, merged `main`. Never use `--allow-dirty`, force-push, or move, delete, reuse, or retag a published version/tag. Never inspect or expose credential files or tokens.
- Preserve the **AGPL-3.0-or-later** license. Cargo uses `license = "AGPL-3.0-or-later"`; keep [LICENSE](../LICENSE) verbatim. [ADR-0064](archive/adr/0064-agpl-3-or-later-for-magi-code.md) covers the decision; no routine legal/business checkpoint is required.

## 1. Prepare

Run from the repository root. Check for existing work before switching branches; do not stash, discard, or commit unrelated changes. Stop on failed commands.

```sh
VERSION=X.Y.Z # exact requested version
CRATE=magi-code
TAG="v${VERSION}"
NOTES_FILE="docs/features/release-notes/${VERSION}.md"
git status --short
git fetch origin --prune
git switch main
git pull --ff-only origin main
```

Confirm the exact crates.io version, local/remote tag, and GitHub Release are unused. A lookup failure is not evidence of absence; resolve network/authentication errors. When resuming a partial release, verify existing artifacts against the published commit and perform only the missing authorized steps.

Review merged changes and SemVer. Update `Cargo.toml`, the root package version in `Cargo.lock`, the dated nonempty `CHANGELOG.md` section below an empty `Unreleased` heading, and README exact-version installation references. Explain unrelated lockfile changes.

Draft official notes using the [guide](features/release-notes.md) and [template](features/release-notes/TEMPLATE.md). Put features and how to use them first, then brief fixes and other changes. Present the complete text for agreement; a general release request does not approve unwritten notes. Keep proposals outside the versioned bundle path. After agreement, save `NOTES_FILE` with the exact Cargo version and no `v` prefix. Missing, placeholder, or whitespace-only notes block release. The conversation is sufficient approval evidence; a separate release record is not required.

Review the diff, run `git diff --check`, and commit the release changes when authorized. Record `COMMIT="$(git rev-parse HEAD)"` and confirm the tree is clean. Formatting-only fixes need no new approval; substantive notes or release-scope changes do.

## 2. Verify once

No CI workflows run. Reuse earlier local results only after confirming unchanged source, dependency versions and build configuration. Package-version, changelog or approved-note changes require fresh package dry-run, not repeated compilation checks. Run missing checks locally:

```sh
cargo fmt --check
cargo check --locked
cargo check --release --locked
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo deny check --hide-inclusion-graph
sh scripts/build-deps-inventory.sh
PREVIOUS_TAG="$(git describe --tags --abbrev=0 --match 'v*')"
cargo semver-checks check-release --baseline-rev "$PREVIOUS_TAG"
```

Install pinned tools once when missing: `cargo install cargo-deny --version 0.19.8 --locked` and `cargo install cargo-semver-checks --version 0.50.0 --locked`. A missing tool is an unrun check, not a pass. Review inventory output for new build-time code (see [inventory](build-proc-macro-inventory.md)). Public API breaks require a matching SemVer version bump or removal of the break.

Known failures must be fixed, not bypassed by older results.

From the clean candidate, confirm `VERSION` equals the Cargo package version and `NOTES_FILE` contains the agreed text, then run:

```sh
test -s "$NOTES_FILE"
# A separate target directory keeps later `cargo build` runs from reusing the packaged copy.
cargo publish --dry-run --locked --target-dir target/publish
# Cargo 1.98+ writes target/publish/package/tmp-crate/; older Cargo writes target/publish/package/.
ARCHIVE="$(find target/publish/package -name "${CRATE}-${VERSION}.crate" -print -quit)"
test -s "$ARCHIVE"
tar -tzf "$ARCHIVE"
tar -xOf "$ARCHIVE" "${CRATE}-${VERSION}/${NOTES_FILE}" | cmp - "$NOTES_FILE"
```

Always pass `--target-dir target/publish` to `cargo publish` and `cargo package`. In the default target directory, Cargo's verification build shares build records with normal builds. Later `cargo build` runs can then report success, ignore source changes, and leave an old binary. To recover, run `cargo clean -p magi-code`.

The dry-run packages and verifies the crate. Check its file list for required source/runtime inputs, `LICENSE`, README, prompts, feature docs, and applicable assets, with no unexpected private files or artifacts. The comparison confirms that the approved exact-version notes are bundled. Do not separately rebuild with `cargo package`, extract every file, calculate an archive hash, or install twice by default.

After a candidate change, rerun the dry-run and archive checks. Reuse other passing checks only when their inputs remain unchanged; a harmless correction does not restart the entire release or require another confirmation.

<a id="synthetic-test-fixture-exception"></a>

### Conditional checks

Add checks for a specific changed behavior or risk, not as a standing release checklist:

- For packaging, build scripts, release-profile configuration, startup, or install/update changes, install once from the dry-run archive in an isolated temporary root and target directory using `cargo install --path ... --locked`. Use the default release profile, verify `--help` and exact `magi-code VERSION`, and clean the temporary directories on success or failure. Current help includes `--update`; do not execute an update during this smoke check. Use a registry install after acceptance only when the changed behavior specifically needs registry verification, rather than routinely doing both.
- For changed package inclusion rules, suspect files, or credential-handling changes, inspect and scan affected packaged content before publication. Do not print secret values. Unexplained credential-shaped values stop release; synthetic fixtures need clear provenance and local profiling/mock use, not merely a filename. Scanner failure is not a clean result.
- For ownership, authentication, or license-related changes or errors, verify the relevant registry state and license presentation without reading credentials. Add an owner only when explicitly requested with an exact identity; verify that identity and the resulting ownership. Backup-owner work is not a release blocker.

## 3. Publish and confirm acceptance

Recheck clean `HEAD == COMMIT` and version/tag availability. With publication authorized and verification passed:

```sh
cargo publish --locked --target-dir target/publish
```

Confirm crates.io reports the exact version and provides its downloadable archive. A successful upload message alone is not the final acceptance check. A routine second install and repeated ownership/license-page audit are not required.

After rejection or timeout, query the exact version first. If accepted, verify the archive's `.cargo_vcs_info.json` commit and bundled notes match the candidate, then continue without republishing. If confirmed unaccepted, fix the cause, rerun affected checks, and retry within the authorized scope. If acceptance cannot be established, stop rather than retry blindly. An incorrect accepted package needs a new version; assess support/yank needs separately, and obtain authorization before yanking.

## 4. Tag and announce

Proceed only for authorized GitHub actions after crates.io acceptance. Confirm clean `HEAD` still equals `COMMIT`, then create the annotated tag once and push `main` before it:

```sh
git tag -a "$TAG" "$COMMIT" -m "magi-code $TAG"
git push origin main
git push origin "$TAG"
gh release create "$TAG" --verify-tag --title "magi-code $TAG" --notes-file "$NOTES_FILE"
gh release view "$TAG" --json tagName,name,body,isDraft,isPrerelease,url
```

Use the approved file shipped in the archive, never `--generate-notes` or a new summary. A draft is optional when requested, not a mandatory review cycle. Verify the title/tag, stable status, and exact body against `NOTES_FILE`. Published notes are immutable; restore a mismatched GitHub body from the bundled file and put corrections to the official text in a later release.

Verify the remote tag resolves to the published commit and the tree is clean. If tagging, pushing, or GitHub publication fails, leave the crate unchanged and resume only the missing authorized actions. Never republish to repair GitHub state or move an existing tag.

Report the version, published commit, crates.io and GitHub URLs/status, checks run or reused, final tree state, and any blocker or unverified result. No instruction fingerprint, archive dossier, or separate deferred-ownership report is needed.

## User installation

Replace `X.Y.Z` with an exact released version:

```sh
cargo install magi-code --version X.Y.Z --locked
cargo install magi-code --version X.Y.Z --locked --force
```

Immutable-tag source fallback:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked magi-code
```

Cargo registry installations support `magi-code --update` and idle Mission Control `/update`; source/Git installations require manual reinstall. Do not present `main` as a normal install target.
