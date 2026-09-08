# Release Process

This is the authoritative, reusable procedure for normal `magi-code` releases. crates.io is normal distribution; matching GitHub tags and releases are immutable references. `main` is development-only.

Version-specific plans, incidents, and superseded checklists live in the [release archive](archive/index.md), not here. Record shipped changes in [CHANGELOG.md](../CHANGELOG.md); update this procedure only when the process changes. Historical records are not proof of publication.

## Release policy and authorization

- Require an exact `VERSION=X.Y.Z`, `CRATE=magi-code`, and `TAG=v${VERSION}`. Verify actual crates.io and repository state; do not infer it from old records. If the crate is genuinely unpublished, review the [historical first-publication runbook](archive/first-publication.md) and its separate checkpoints before proceeding.
- Release only from clean, merged `main`. Never use `--allow-dirty`, force-push, or move, delete, reuse, or retag a published version/tag.
- Before irreversible work, retain the explicit user instruction naming the exact version and requested actions. Preparation alone authorizes no publication, push, tag, or GitHub draft. Cargo-only and GitHub-only instructions do not authorize each other.
- One exact end-to-end instruction can cover one Cargo publication attempt and the matching GitHub flow, including draft review and stable publication. Official notes also require explicit agreement on the proposed text in step 1; a general release instruction does not approve unwritten notes. Once both are recorded, no repeated confirmation is needed while scope and note substance remain unchanged. Neither approval waives a failed gate.
- Record the intended shipped scope and release-note basis separately from candidate commit/archive evidence. Harmless fixes may replace the candidate under the same instruction: invalidate old evidence and rerun affected checks. Stop for revocation or material changes to version, action scope, shipped scope, notes, license, security, or compatibility; require an updated explicit instruction before continuing. Ask a separate legal/business checkpoint only when explicitly requested.
- Never inspect or expose Cargo credentials, tokens, account identifiers, or provider secrets. Verify ownership and secure authentication without reading credential files.

## 1. Preflight and metadata

Run commands from the repository root. Stop on any failed check; do not paste the whole procedure as an unattended script.

```sh
VERSION=X.Y.Z # replace with the exact requested version
CRATE=magi-code
TAG="v${VERSION}"
git fetch origin --prune
git switch main
git pull --ff-only origin main
git status --short
git branch --show-current
git rev-parse HEAD
```

Confirm the crate exists, its current owner is correct, authentication is ready, and the exact crates.io version, local/remote tag, and GitHub Release are unused. A failed lookup is not proof of absence; resolve network/authentication errors. An existing crate is expected; an existing version/tag/release is a collision.

Review merged changes and SemVer classification. Update `Cargo.toml`, the package version in `Cargo.lock`, the dated non-empty changelog section below an empty `Unreleased` heading, and README exact-version installation references. Explain unrelated lockfile changes.

### Propose and agree on official notes

Before the release gates or packaging, draft the exact-version notes using the [release-notes guide](features/release-notes.md) and [template](features/release-notes/TEMPLATE.md). Base claims on reviewed shipped changes. Put new features first, explaining exactly how to access and use each one: commands, settings, or workflow steps and any prerequisites. Follow with brief fixes and other changes. Omit empty sections and unsupported claims.

Present the complete proposal to the user and ask for explicit agreement on that text for `VERSION`. Record the proposal and the user's approval in the active release record. A generated summary, changelog review, silence, or general instruction to release is not approval of the notes. The same user reply may approve the presented text and authorize exact release actions; approval of notes alone authorizes no publication.

Only after agreement, save the official text as `docs/features/release-notes/${VERSION}.md` (no `v` prefix; exact Cargo package version). Keep unapproved proposals outside that versioned bundle path. Do not fabricate a current-version file or bump a version just to make notes appear. Missing notes are acceptable during development and produce no welcome display, but block a release.

Review the diff, run `git diff --check`, and commit the metadata and approved notes only when authorized. Record the clean candidate `COMMIT` from `git rev-parse HEAD`. Formatting/grammar-only corrections before publication may remain under the same approval; record the final file and rerun affected gates. Substantive changes require renewed agreement on the text and an updated execution instruction where scope changes.

Preserve **Apache License 2.0 plus Commons Clause License Condition v1.0**, source-available and non-OSI wording. Modification, free redistribution, and free sublicensing remain allowed with required notices; internal commercial use remains allowed. Selling magi-code or a paid product/service whose value derives entirely or substantially from its functionality is prohibited under the condition. Cargo must use `license-file = "LICENSE"`, not a combined SPDX expression. See [LICENSE](../LICENSE) and [ADR-0054](adr/0054-apache-2-with-commons-clause-for-magi-code.md).

## 2. Release verification commands

Run every gate from the same clean candidate commit:

```sh
NOTES_FILE="docs/features/release-notes/${VERSION}.md"
test -s "$NOTES_FILE"
cargo fmt --check
cargo check --locked
cargo check --release --locked
cargo test --quiet --locked
cargo clippy --locked -- -D warnings
cargo run --locked --bin magi-code -- --help
cargo run --locked --bin magi-code -- --version
cargo package --list
cargo package --locked
```

Require exact `magi-code VERSION`, `--update` in help, a clean tree, and no unexplained lockfile changes. Do not run an actual update during release verification. If the candidate changes, rerun the complete gate and replace downstream package evidence.

Verify `VERSION` exactly matches the Cargo package version and `NOTES_FILE` contains the agreed text, not whitespace, placeholders, or a proposal. File existence alone does not establish approval. The bundled welcome notes and GitHub release must use this same file.

## 3. Archive inspection and dry-run

Use the archive built from that candidate:

```sh
ARCHIVE="target/package/${CRATE}-${VERSION}.crate"
test -f "$ARCHIVE"
tar -tzf "$ARCHIVE"
# Record SHA-256 using either available command:
shasum -a 256 "$ARCHIVE" # or: sha256sum "$ARCHIVE"
```

Record the archive path and 64-character SHA-256 digest alongside `COMMIT`. Extract into a newly created temporary directory **outside the repository**. Create separate temporary install-root and target directories. Arrange cleanup on success and failure before extraction; safely remove only those exact temporary directories and report cleanup failures. The release skill provides guarded shell examples; the requirements here control the procedure.

Inspect the extracted files before installation. Require the intended source/runtime inputs, `LICENSE`, README, prompts, `docs/features`, and applicable packaged assets. Exclude credentials, private fixtures, ignored workspace files, and unrelated artifacts. Scan for secrets and manually classify every match without exposing secret-bearing output. Assigned secret-shaped values stop the release unless they satisfy the synthetic-fixture exception below; documented names, redacted placeholders, empty assignments, and examples are allowed only after classification. Scanner failure is not a clean result.

Require the extracted `docs/features/release-notes/${VERSION}.md` to be nonempty and byte-for-byte equal to the approved candidate file. Confirm it is bundled for that exact package version; a template, another version, or a newly generated summary is not a substitute.

### Synthetic test-fixture exception

A credential-shaped literal may be classified as a documented example only when review establishes all of the following:

- Its construction is demonstrably synthetic (for example, an explicit non-real label, a descriptive sentinel, or an ordered/repeated sequence). A test filename alone is not evidence.
- Its use is confined to test code and serves a specific assertion, such as redaction, display masking, parsing, or mock authentication. It is not a credential copied from an account, session, environment, or private fixture.
- Any request using it stays on a verified local mock; it cannot authenticate against a live service. Do not probe a service to test whether a suspected credential works.
- The review record identifies the archive SHA-256, candidate commit, scanner and scope, every matched file/line, and the evidence for its classification, without recording literal values.

This is a per-occurrence classification, not a scanner suppression or test-directory allowlist. Unknown provenance, realistic unexplained values, or live-service use still stop release. Changed archives must be rescanned; changed occurrences or uses require fresh review. Unchanged occurrences may reuse documented evidence only after byte and containment checks. All other release gates remain required.

See the [0.78.0 candidate classification](archive/0.78.0-synthetic-fixture-review.md) for an applied review. The record is not proof of publication.

### Isolated installation

With `TMP_DIR`, `INSTALL_ROOT`, and `INSTALL_TARGET` set to those isolated directories:

```sh
PACKAGE_ROOT="$TMP_DIR/${CRATE}-${VERSION}"
cargo install --path "$PACKAGE_ROOT" --locked \
  --root "$INSTALL_ROOT" --target-dir "$INSTALL_TARGET"
"$INSTALL_ROOT/bin/magi-code" --help
"$INSTALL_ROOT/bin/magi-code" --version
```

Use Cargo's default release profile, not `--debug`. Require exact `magi-code VERSION` and the documented `--update` option in help; do not execute it against the source-installed verification binary. Safely clean the temporary directories, then run:

```sh
cargo publish --dry-run --locked
```

Record inspection, secret-scan classification, extracted-package install, cleanup, and dry-run results. A failed check stops publication. A changed candidate requires rebuilding and repeating this phase; old archive/hash evidence is invalid.

## 4. Publish once and verify acceptance

Under the exact publication instruction, revalidate the clean merged-main `COMMIT`, version, owner, unused version, secure authentication, license presentation, archive/hash, and all gates. Metadata preparation must not run real publication.

Make exactly one real attempt under the initial instruction:

```sh
cargo publish --locked
```

After success or ambiguity, verify the exact crates.io version, owner/status, downloadable archive, rendered README, and license presentation. Never treat a timeout as non-acceptance. If accepted, never republish that version.

Install the accepted exact version into a fresh isolated root:

```sh
INSTALL_ROOT="$(mktemp -d)"
cargo install "$CRATE" --version "$VERSION" --locked --root "$INSTALL_ROOT"
"$INSTALL_ROOT/bin/magi-code" --help
"$INSTALL_ROOT/bin/magi-code" --version
```

Require exact `magi-code VERSION` and correct help including `--update`; do not execute an update during this check. Safely clean the isolated root on success or failure. Wrong archive, license presentation, or install results stop tagging. Preserve accepted history and fix forward.

## 5. Immutable tag and reviewed GitHub Release

Proceed only when the instruction includes these GitHub actions and crates.io acceptance/install checks passed. Revalidate a clean tree and `HEAD` equal to the published `COMMIT`. Create the annotated tag once, verify its target, then push `main` before the tag:

```sh
git tag -a "$TAG" -m "magi-code $TAG"
git show --no-patch --format=fuller "$TAG"
git rev-list -n 1 "$TAG"
git push origin main
git push origin "$TAG"
```

Reuse the exact approved file shipped in the accepted archive; do not compose another summary after publication. Set `NOTES_FILE="docs/features/release-notes/${VERSION}.md"`, verify it still matches the archive, then:

```sh
gh release create "$TAG" --draft --title "magi-code $TAG" --notes-file "$NOTES_FILE"
gh release view "$TAG" --json tagName,name,body,isDraft,isPrerelease,url
```

Inspect title, tag, body, draft status, and stable-release intent against the approved scope and exact bundled notes. Never use `--generate-notes`. Repair a mismatched draft body by restoring it from `--notes-file "$NOTES_FILE"`, not by editing the official text. Published notes are immutable, including formatting: corrections belong in a later release, not a rewritten file or a divergent GitHub body. Material scope changes require an updated instruction. Once aligned:

```sh
gh release edit "$TAG" --draft=false
gh release view "$TAG" --json tagName,name,body,isDraft,isPrerelease,url
```

Verify stable status, remote tag, clean tree, and equality of HEAD, tag target, and published commit. Report the version, crate URL/status, commit/archive hash, pushed refs, GitHub URL/status, gate results, and any skipped or unverified steps. Distinguish observed facts from supplied information or inference.

Add a backup crates.io owner only when the user supplies an exact identity for that action. Verify identity before `cargo owner --add OWNER "$CRATE"`, then verify ownership without exposing credentials. Without an identity, report this follow-up as deferred; it does not block release.

## Incident handling

- **Rejected before acceptance:** observe exact-version non-acceptance, fix the cause, obtain a new explicit retry instruction naming the exact version and retry action, and rerun the full locked gate, archive inspection/install, and dry-run before another attempt. Never retry blindly.
- **Timeout or uncertain acceptance:** query exact crates.io version and owner/status first. If accepted, continue alignment without republishing. Otherwise use the retry rule only after non-acceptance is established.
- **Incorrect accepted package:** preserve history, assess yank/support needs, and fix forward with a new version. This procedure does not authorize a yank. Never represent a replacement as the original.
- **Tag, push, or GitHub failure after publication:** leave the crate unchanged; resume only the authorized remaining steps against the published commit. Never move a tag or force-push.
- **Unresolved gate:** gather evidence or remediate; if it remains unsatisfied, stop and report the exact blocker. Approval cannot substitute for verification.

## User install and source fallback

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
