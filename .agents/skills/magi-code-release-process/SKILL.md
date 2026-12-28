---
name: magi-code-release-process
description: Use when executing or planning a normal magi-code crates.io release, version bump, immutable tag, or reviewed GitHub Release. Uses a short release path with reusable verification and targeted checks.
---

# magi-code release process

Release to crates.io, then publish the matching immutable tag and GitHub Release. Use this skill for releases and released-version installation guidance, not ordinary changelog edits or unrelated GitHub-only releases. Editing or discussing this process does not authorize a release.

## Boundaries

- For execution, confirm exact `VERSION=X.Y.Z`, `CRATE=magi-code`, `TAG=v${VERSION}`, and the user's requested actions. One explicit end-to-end release instruction covers the release commit, pushes, crates.io publication, and stable GitHub Release. Respect narrower requests; preparation alone authorizes none of those actions.
- Get agreement on the complete official notes once. The same reply can authorize publication. Do not ask again unless the user revokes permission or the version, action scope, shipped behavior, or note substance materially changes. Harmless fixes need only affected checks rerun.
- Publish from clean, merged `main`. Never use `--allow-dirty`, force-push, or replace a published version/tag. Never read or expose credentials.
- Preserve the **AGPL-3.0-or-later** license, with `license = "AGPL-3.0-or-later"` in `Cargo.toml` and a verbatim `LICENSE`. Consult [ADR-0064](../../../docs/archive/adr/0064-agpl-3-or-later-for-magi-code.md) only when license questions arise.

## 1. Prepare

Follow [docs/release.md](../../../docs/release.md), the authoritative procedure. Fetch and fast-forward `main`; check the exact crates.io version, local/remote tag, and GitHub Release for collisions. A failed lookup is not proof of absence. If the crate itself is unpublished, use the separate [first-publication runbook](../../../docs/archive/first-publication.md).

Review changes since the last release and the SemVer choice. Update `Cargo.toml`, the root package version in `Cargo.lock`, `CHANGELOG.md`, and README installation references. Do not edit the release procedure for every version.

Use the [notes guide](../../../docs/features/release-notes.md) and [template](../../../docs/features/release-notes/TEMPLATE.md). Propose new features with usage instructions, followed by brief fixes and other changes. After agreement, save `NOTES_FILE="docs/features/release-notes/${VERSION}.md"`. Keep proposals outside that path. The conversation is sufficient approval evidence; no separate release dossier is needed.

Review `git diff --check`, commit when authorized, and record the clean candidate `COMMIT`.

## 2. Verify once

Reuse passing CI or local checks for the candidate. Results from an earlier commit are reusable only after reviewing the diff: source, dependency versions, build configuration, and test inputs must be unchanged. A package-version/changelog/notes-only change needs a new package dry-run, not another full test suite. Never ignore a known failure.

If equivalent results are unavailable, run the missing checks:

```sh
cargo fmt --check
cargo check --locked
scripts/check_boundaries.sh
scripts/check_settings_schema.sh
python3 scripts/build_site_docs.py --check
cargo clippy --locked --all-targets --all-features -- -D warnings
```

Then, from the clean candidate:

```sh
# A separate target directory keeps later `cargo build` runs from reusing the packaged copy.
cargo publish --dry-run --locked --target-dir target/publish
# Cargo 1.98+ writes target/publish/package/tmp-crate/; older Cargo writes target/publish/package/.
ARCHIVE="$(find target/publish/package -name "${CRATE}-${VERSION}.crate" -print -quit)"
test -s "$ARCHIVE"
tar -tzf "$ARCHIVE"
tar -xOf "$ARCHIVE" "${CRATE}-${VERSION}/${NOTES_FILE}" | cmp - "$NOTES_FILE"
```

Confirm the package version and nonempty approved notes match `VERSION`; check the file list for required runtime inputs, license, and unexpected files. The dry-run performs packaging verification. Do not add a separate `cargo package` build, archive hash dossier, or routine source/registry install.

Run deeper checks only for a concrete risk: an isolated release-profile install for packaging/build/startup/update changes; a secret scan for changed package inclusion or suspect files; ownership/license investigation for related changes or authentication trouble. See the conditional checks in the release procedure. Stop on failures and rerun only checks whose inputs changed, always rebuilding the dry-run archive after candidate changes.

## 3. Publish

Recheck the clean candidate and version/tag availability, then run the authorized publication:

```sh
cargo publish --locked --target-dir target/publish
```

Verify that crates.io accepted the exact version and serves its archive. After rejection or timeout, establish exact-version acceptance before doing anything else. If accepted, verify the archive's commit and notes match the candidate, then continue without republishing. Retry only after confirmed non-acceptance and fixing the cause, within the authorized scope; uncertainty stops the release.

## 4. Tag and announce

After acceptance, confirm clean `HEAD` still equals `COMMIT`. Create the annotated tag on that commit, push `main` then the tag, and publish GitHub directly from the approved bundled notes using the commands in [docs/release.md](../../../docs/release.md). A draft is optional, not a required extra cycle. Never use `--generate-notes`.

Verify the remote tag target, stable GitHub status, and body equality with `NOTES_FILE`. Published notes stay unchanged; restore a divergent GitHub body from the bundled file. If GitHub work fails, resume only those remaining actions without republishing or moving tags. Incorrect accepted packages require a new version; yanking requires separate authorization.

Report the version, commit, crates.io and GitHub URLs, checks run or reused, and any blocker or unverified result. Owner changes are separate work, only with an explicitly supplied identity. Stable installs use exact crate versions or immutable tags, never `main`; see the installation commands in the release procedure.
