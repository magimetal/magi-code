# Release Process

`magi-code` uses a single-channel, Git-first release model. Stable user installs target immutable SemVer Git tags. `main` stays available for development snapshots, but it is not the default user install target.

## User install and update commands

After the first public release is tagged, install the latest release from GitHub over HTTPS by replacing `vX.Y.Z` with an existing release tag:

```sh
cargo install --git https://github.com/magimetal/magi-code.git --tag vX.Y.Z --locked
```

Update to a newer stable release by replacing `vX.Y.Z` with the latest release tag:

```sh
cargo install --git https://github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force
```

`--locked` tells Cargo to use the repository `Cargo.lock` for reproducible dependency resolution. `--force` replaces the currently installed `magi-code` binary.

If HTTPS is not suitable and the user has GitHub SSH access configured, the equivalent remote form is:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force
```

Do not document `main` as the normal install or update target. Users who explicitly accept development snapshots can install it with:

```sh
cargo install --git https://github.com/magimetal/magi-code.git --branch main --locked --force
```

## Release policy

- One public channel: the latest immutable `vMAJOR.MINOR.PATCH` release tag.
- No separate development-snapshot release channel and no mutable `latest` tag.
- Never move, delete, or retag a published release tag.
- Patch releases are for fixes, documentation corrections, and small non-breaking polish.
- Minor releases are for user-visible capabilities, commands, configuration additions, or notable UX changes.
- Major releases are for breaking CLI flags, configuration formats, session compatibility, or behavior contracts.
- Every stable release must have a matching `CHANGELOG.md` entry and GitHub Release notes.

## First release: `v0.1.0`

Before tagging `v0.1.0`:

1. Confirm `Cargo.toml` has `version = "0.1.0"`.
2. Move the relevant `CHANGELOG.md` entries from `Unreleased` into a `## [0.1.0] - YYYY-MM-DD` section.
3. Run the release verification commands from the checklist below.
4. Commit the release metadata.
5. Create and push the immutable annotated tag `v0.1.0`.
6. Publish a GitHub Release for `v0.1.0` using the changelog notes.

## Standard release checklist

Replace `vX.Y.Z` with the chosen version.

```sh
# 1. choose version
# patch: fixes/docs; minor: user-visible features; major: breaking changes

# 2. update release metadata
$EDITOR Cargo.toml CHANGELOG.md README.md docs/release.md

# 3. verify locally
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings

# 4. commit release metadata from a clean, reviewed tree
git status --short
git add Cargo.toml Cargo.lock CHANGELOG.md README.md docs/release.md
git commit -m "release: vX.Y.Z"

# 5. create an immutable annotated release tag
git tag -a vX.Y.Z -m "magi-code vX.Y.Z"

# 6. push main before the tag
git push origin main
git push origin vX.Y.Z

# 7. publish a GitHub Release from the tag with changelog notes
```

Do not tag from a dirty working tree. Do not create a release tag while `CHANGELOG.md` still leaves that release's shipped changes only under `Unreleased`.

## Update-check behavior

The intended update-check behavior is to discover the latest immutable public release tag from GitHub Releases or Git tags, compare it with the version embedded by Cargo, and print the exact Git install command for the newer tag:

```sh
cargo install --git https://github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force
```

Update checks must treat `main` as irrelevant for stable user updates, ignore prerelease tags, avoid GitHub authentication, and fail non-fatally with a clear diagnostic when the network or GitHub is unavailable. The update-check command is not implemented yet; until it exists, users update by checking the latest GitHub Release tag and running the command above.
