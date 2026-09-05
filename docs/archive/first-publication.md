# Historical first-publication runbook

Archived first-publication plan, not the current release procedure. Statements below about an unpublished crate, suggested versions, and migration approval refer to that original plan, not current publication state. Commands assume the repository root as the working directory.

Use the [current release procedure](../release.md) for normal releases. If observed crates.io state genuinely requires first publication, review this historical runbook and its separate checkpoints before proceeding; this archive grants no release authorization.

---

# First crates.io publication runbook

Manual operator guide for first `magi-code` publication. This document does not authorize publication before merge.

## Hard stop

Do not run `cargo publish` while this PR is open, before merge, from a feature branch, or before legal/business approval. No crate has been published by this migration.

Publication is irreversible at version level. A failed or incorrect release must be fixed forward. Never reuse, move, delete, force-push, or republish a published version or tag.

## Version and release model

`v0.60.0` already exists on an older commit. Do not reuse `0.60.0` or `v0.60.0` for crates.io. Choose a new SemVer version after reviewing merged changes; `0.61.0` is the recommended first crates.io version, not a mandatory decision.

Use one exact value throughout this runbook:

```sh
VERSION=0.61.0
TAG="v${VERSION}"
CRATE=magi-code
```

Replace `VERSION` only after deliberate operator review. `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`, README version references, package archive, published crates.io version, Git tag, and GitHub Release must agree.

The package uses `license-file = "LICENSE"`. Describe terms as **Apache License 2.0 plus Commons Clause License Condition v1.0**, source-available and non-OSI. Do not label package plain Apache-2.0 or open source. See [ADR-0054](../adr/0054-apache-2-with-commons-clause-for-magi-code.md).

## 1. Post-merge preflight

Run from a fresh checkout of merged `main`, not from this PR worktree:

```sh
git fetch origin --prune
git switch main
git pull --ff-only origin main
git status --short
git branch --show-current
git log -1 --oneline
```

Expected:

- branch is `main`;
- `main` contains merged publication migration and this runbook;
- working tree is clean;
- no local release edits or unrelated files exist.

If any check fails, stop. Do not use `--allow-dirty` in this process.

Confirm package name and first-publication ownership without exposing credentials:

```sh
cargo search magi-code --limit 5
```

For first publication, `cargo owner --list magi-code` is expected to fail if crates.io reports that crate does not exist. Continue only when a sanitized, non-secret error clearly means crate-not-found; never print the captured Cargo output.

```sh
if OWNER_CHECK="$(cargo owner --list "$CRATE" 2>&1)"; then
  echo "owner preflight found existing crate; stop and investigate ownership/name collision" >&2
  exit 1
fi

OWNER_ERROR="$(printf '%s' "$OWNER_CHECK" | tr '[:upper:]' '[:lower:]')"
if ! printf '%s' "$OWNER_ERROR" | grep -Eq 'crate[^[:cntrl:]]*(does not exist|not found)|could not find[^[:cntrl:]]*crate'; then
  echo "owner preflight failed for a reason other than unpublished crate" >&2
  exit 1
fi
```

The captured error is used only for matching and is never displayed, preventing credential or token output.

If the owner query succeeds, the crate already exists: stop and investigate ownership/name collision before selecting a version. Do not treat an existing crate as an expected first-publish state.

Confirm intended Cargo account has publication ownership in crates.io UI or through an authenticated Cargo command. Do not print, read, copy, log, or paste Cargo tokens. Do not put credentials in shell history, issue comments, release notes, or files.

Confirm Cargo authentication is ready without revealing its contents:

```sh
cargo login --help >/dev/null
cargo publish --help >/dev/null
```

Use existing secure Cargo authentication mechanism. Never inspect `$CARGO_HOME/credentials*`.

Confirm tag and release do not already exist:

```sh
git tag --list "$TAG"
git ls-remote --tags origin "$TAG"
gh release view "$TAG" --json tagName,url,isDraft,isPrerelease 2>/dev/null || true
```

Any existing version/tag/release collision requires a new version decision. Never move or overwrite it.

## 2. Select and prepare version

Review merged release contents and classify SemVer. `0.61.0` is recommended because `0.60.0` exists; choose another new version only with explicit operator rationale.

Update package and release metadata in one reviewed change:

```sh
$EDITOR Cargo.toml Cargo.lock CHANGELOG.md README.md docs/release.md
```

Required state:

- `Cargo.toml` package version is exactly `$VERSION` and retains `license-file = "LICENSE"`.
- `Cargo.lock` `magi-code` package version is exactly `$VERSION`; unrelated dependency changes are explained or reverted.
- `CHANGELOG.md` moves applicable `Unreleased` entries into `## [$VERSION] - YYYY-MM-DD` and leaves an empty `Unreleased` heading above it.
- README and release notes describe crates.io installation and manual version-pinned updates; no removed `--update` workflow is documented.
- License wording remains Apache License 2.0 plus Commons Clause, source-available, non-OSI, with required notices and no plain Apache/open-source claim.
- `docs/release.md` remains consistent with this runbook.

Review the metadata diff and clean tree:

```sh
git diff -- Cargo.toml Cargo.lock CHANGELOG.md README.md docs/release.md
git diff --check
git status --short
```

Commit metadata only after review:

```sh
git add Cargo.toml Cargo.lock CHANGELOG.md README.md docs/release.md PUBLISH.md
git commit -m "release: $TAG"
git status --short
git rev-parse HEAD
```

The commit must be clean. Do not publish from an uncommitted or dirty tree.

## 3. Full release gate

Run all checks from the exact clean commit intended for publication:

```sh
cargo fmt --check
cargo check --locked
cargo test --quiet --locked
cargo clippy --locked -- -D warnings
cargo run --locked --bin magi-code -- --help
cargo run --locked --bin magi-code -- --version
```

Confirm help does not contain `--update`, and version output is:

```text
magi-code $VERSION
```

If any command fails, stop. Fix, commit a new release metadata version/commit as needed, then rerun the complete gate. Never publish a failed gate.

## 4. Inspect package archive

Inspect package file list and generated archive before publication:

```sh
cargo package --list
cargo package --locked
ARCHIVE="target/package/${CRATE}-${VERSION}.crate"
test -f "$ARCHIVE"
tar -tzf "$ARCHIVE"
```

Confirm archive contains required source and runtime inputs, including `LICENSE`, `README.md`, `Cargo.toml`, `Cargo.lock`, `src/**`, `prompts/**`, `docs/features/**`, and `logo.png` where present in the package include set. Confirm no credentials, tokens, private fixtures, ignored workspace files, or unrelated artifacts are present.

Inspect archive contents without extracting into repository:

```sh
TMP_DIR="$(mktemp -d)"
tar -xzf "$ARCHIVE" -C "$TMP_DIR"
find "$TMP_DIR" -type f -print | sort
rg -n --hidden --glob '!target/**' '(Bearer[[:space:]]+[A-Za-z0-9._-]{20,}|sk-[A-Za-z0-9]{20,}|(api[_-]?key|token|secret|password|private[_-]?key)[[:space:]]*[:=][[:space:]]*["'"'"']?[A-Za-z0-9_./+=-]{16,})' "$TMP_DIR" || true
trash "$TMP_DIR" 2>/dev/null || true
```

A match containing an assigned secret-shaped value is a stop condition. Documented environment variable names, placeholders such as `<REDACTED>`, and empty/example assignments are allowed; classify matches manually before continuing.

Run non-publishing Cargo verification from the same clean commit:

```sh
cargo publish --dry-run --locked
```

`--dry-run` must succeed. It does not publish. Do not add `--allow-dirty`.

## 5. Irreversible publication checkpoint

Stop and obtain explicit human confirmation immediately before publication. Reconfirm all items:

- merged clean `main` commit: `$(git rev-parse HEAD)`;
- selected version: `$VERSION`;
- crates.io name and owner are correct;
- Cargo auth is available without token exposure;
- package archive and dry-run passed;
- license/legal/business approval is complete;
- this exact version has never been published.

Record confirmation outside repository according to team practice. Do not automate this checkpoint.

Only after confirmation, run this one-time command exactly:

```sh
cargo publish --locked
```

Do not retry blindly. First determine whether crates.io accepted the version. A network timeout can occur after successful publication.

Record published URL and timestamp without recording credentials:

```text
https://crates.io/crates/magi-code
https://crates.io/crates/magi-code/$VERSION
```

## 6. Post-publish verification

Verify crates.io shows exact `$VERSION`, expected owner, archive, README, and license-file presentation. Confirm it does not present package as plain Apache-2.0 or open source.

Install exact version in an isolated temporary Cargo root:

```sh
INSTALL_ROOT="$(mktemp -d)"
cargo install "$CRATE" --version "$VERSION" --locked --root "$INSTALL_ROOT"
"$INSTALL_ROOT/bin/magi-code" --help
"$INSTALL_ROOT/bin/magi-code" --version
trash "$INSTALL_ROOT" 2>/dev/null || true
```

Expected version output:

```text
magi-code $VERSION
```

If crates.io page, archive, license, install, help, or version check is wrong, stop before tagging or releasing. Do not publish the same version again.

## 7. Immutable tag and GitHub Release

Tag only the exact commit whose package was published. Confirm no source or metadata changed after publication:

```sh
git status --short
git rev-parse HEAD
```

Create annotated tag once:

```sh
git tag -a "$TAG" -m "magi-code $TAG"
git show --no-patch --format=fuller "$TAG"
git rev-list -n 1 "$TAG"
```

The tag target must equal published commit. Push main first, then tag, without force:

```sh
git push origin main
git push origin "$TAG"
```

Create matching GitHub Release from the reviewed, non-empty changelog section. Do not leave release notes under `Unreleased`:

```sh
NOTES_FILE="$(mktemp -t magi-code-release-notes).md"
awk -v heading="## [$VERSION]" '
  index($0, heading) == 1 { in_release=1; next }
  in_release && /^## / { exit }
  in_release { print }
' CHANGELOG.md > "$NOTES_FILE"
test -s "$NOTES_FILE"
"${EDITOR:-vi}" "$NOTES_FILE"
test -s "$NOTES_FILE"
gh release create "$TAG" --title "magi-code $TAG" --draft --notes-file "$NOTES_FILE"
gh release view "$TAG" --json tagName,name,body,isDraft,isPrerelease
```

Inspect draft title, tag, and body against reviewed changelog content. If incorrect, edit `NOTES_FILE`, then update the draft:

```sh
gh release edit "$TAG" --title "magi-code $TAG" --notes-file "$NOTES_FILE"
gh release view "$TAG" --json tagName,name,body,isDraft,isPrerelease
```

After explicit human approval of inspected draft, publish it:

```sh
gh release edit "$TAG" --draft=false
trash "$NOTES_FILE" 2>/dev/null || true
```

Do not use `--generate-notes`; generated notes were not reviewed.

Final alignment check:

```sh
git status --short
git rev-parse HEAD
git rev-list -n 1 "$TAG"
git ls-remote --tags origin "$TAG"
gh release view "$TAG" --json tagName,name,url,isDraft,isPrerelease,publishedAt
```

Expected: clean tree, `HEAD` equals tag target, remote tag exists, and GitHub Release is published and stable.

## 8. Ownership and incident procedure

After successful publication, add a trusted backup crates.io owner:

```sh
cargo owner --add OWNER "$CRATE"
```

Replace `OWNER` only after verifying account identity. Confirm owner list without exposing tokens:

```sh
cargo owner --list "$CRATE"
```

If publication fails before crates.io accepts the version: fix cause, rerun package/archive/dry-run/full gate, and use the same unpublished version only after confirming no accepted publication exists.

If publication may have succeeded: query crates.io and Cargo owner state first. Do not retry `cargo publish` until acceptance status is known.

If published package has a correctable metadata or content issue: do not republish same version. Decide whether a yank is required, document impact, fix forward with a new SemVer version, rerun this runbook, and issue a new immutable tag/release. A yank prevents new dependency resolution but does not erase existing downloads.

If published package is materially wrong: contact crates.io support when needed, preserve published tag/release history, and never move or delete release tags. Do not force-push. Do not claim a replacement version is the original.

If tag or GitHub Release creation fails after publication: leave published version unchanged, restore clean state, create the tag only on the exact published commit, then create the matching release. Never retag another commit.

## References

- [Release policy and merge handoff](../release.md)
- [ADR-0054: Apache 2.0 plus Commons Clause](../adr/0054-apache-2-with-commons-clause-for-magi-code.md)
- [LICENSE](../../LICENSE)
