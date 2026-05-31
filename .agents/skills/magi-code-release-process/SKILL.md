---
name: magi-code-release-process
description: Use when creating a magi-code GitHub release, bumping version metadata, tagging, pushing, or publishing release notes. Step-by-step release workflow for immutable SemVer tags.
---

<Magi-Code-Release-Process>
  <Overview>
    Release magi-code through one stable channel: immutable SemVer Git tags named vMAJOR.MINOR.PATCH.
    User installs and updates must target release tags, not main.
    Complete metadata, verification, commit, annotated tag, push, and GitHub Release publishing in one pass.
  </Overview>

  <Trigger-Conditions>
    - User asks to do a GitHub release, e.g. "release 0.23.0" or "tag v0.23.0".
    - User asks to bump magi-code version for release.
    - User asks to publish release notes for a magi-code tag.
    - User asks why `magi-code --update` or install docs point at a release tag.
  </Trigger-Conditions>

  <Inputs>
    - Version string from user, normally `0.X.Y` or `v0.X.Y`.
    - Normalize to `VERSION=X.Y.Z` and `TAG=vX.Y.Z`.
    - If no version is provided, ask one targeted question for the exact version.
  </Inputs>

  <Hard-Rules>
    - Never move, delete, or retag a published release tag.
    - Never force-push.
    - Never tag from a dirty working tree.
    - Never create GitHub Release while shipped changes remain only under `CHANGELOG.md` `Unreleased`.
    - Never document `main` as normal stable install or update target.
    - Do not use provider credentials, Codex OAuth, `OPENAI_API_KEY`, `MC_API_KEY`, custom-provider keys, or `--api-key` for release/install/update credentials.
    - If verification fails, fix failure before commit/tag/push/release. Do not publish failed release.
    - Use `cargo test --quiet` for full test verification to avoid excessive test output and broken-pipe noise.
  </Hard-Rules>

  <Files-To-Update>
    - `Cargo.toml`: package `version = "X.Y.Z"`.
    - `Cargo.lock`: `[[package]] name = "magi-code"` version matches `X.Y.Z`.
    - `README.md`: version badge and stable install example use `TAG`.
    - `CHANGELOG.md`: move current `Unreleased` entries into `## [X.Y.Z] - YYYY-MM-DD`; leave empty `## [Unreleased]` above it.
    - `docs/release.md`: add release-specific checklist section for `TAG`; keep standard release policy intact.
  </Files-To-Update>

  <Step-By-Step-Workflow>
    <Step-1-Preflight>
      Run:
      ```sh
      git status --short
      git branch --show-current
      git remote -v
      git tag --list 'v*' --sort=-v:refname | head -20
      git ls-remote --tags origin TAG
      gh auth status
      gh release view TAG --json tagName,url,isDraft,isPrerelease,name
      ```
      Expected:
      - branch is `main` unless user explicitly requested another release branch.
      - no existing local/remote `TAG`.
      - no existing GitHub Release for `TAG`.
      - `gh` authenticated.
      - working tree can be dirty only with intentional unreleased work that belongs in this release; inspect before editing release metadata.
    </Step-1-Preflight>

    <Step-2-Identify-Release-Contents>
      Inspect:
      ```sh
      git log --oneline -20
      CHANGELOG.md
      docs/release.md
      ```
      Use `CHANGELOG.md` `Unreleased` as primary release-note source.
      If `Unreleased` is empty, inspect commits since previous tag and decide whether release is still valid; do not invent notes without repository evidence.
      Classify version:
      - patch: fixes, docs corrections, small non-breaking polish.
      - minor: user-visible capabilities, commands, config additions, notable UX changes.
      - major: breaking CLI flags, config formats, session compatibility, or behavior contracts.
    </Step-2-Identify-Release-Contents>

    <Step-3-Edit-Release-Metadata>
      Update exact files:
      ```sh
      Cargo.toml
      Cargo.lock
      README.md
      CHANGELOG.md
      docs/release.md
      ```
      Required edits:
      - Replace previous package version with `VERSION` in `Cargo.toml`.
      - Replace only magi-code package version in `Cargo.lock`.
      - Replace README badge alt/src version and stable install tag with `TAG`.
      - In `CHANGELOG.md`, insert `## [VERSION] - YYYY-MM-DD` immediately below `## [Unreleased]`, preserving grouped headings like `Added`, `Changed`, `Fixed`, `Documentation`.
      - In `docs/release.md`, add `## Release `TAG`` section before older release sections with release-specific bullets and standard checklist.
    </Step-3-Edit-Release-Metadata>

    <Step-4-Review-Metadata>
      Run:
      ```sh
      git diff -- Cargo.toml Cargo.lock README.md CHANGELOG.md docs/release.md
      rg -n "OLD_VERSION|OLD_TAG|VERSION|TAG" Cargo.toml Cargo.lock README.md CHANGELOG.md docs/release.md
      git diff --check
      ```
      Confirm:
      - `Cargo.toml`, `Cargo.lock`, README badge/install example use new version.
      - `CHANGELOG.md` has non-empty `VERSION` section.
      - Old version references remain only in historical release sections.
      - install/update docs still use immutable SemVer tags.
    </Step-4-Review-Metadata>

    <Step-5-Verify-Locally>
      Run all:
      ```sh
      cargo fmt --check
      cargo check
      cargo test --quiet
      cargo clippy -- -D warnings
      cargo run --bin magi-code -- --help
      cargo run --bin magi-code -- --version
      ```
      Expected `--version` output:
      ```text
      magi-code VERSION
      ```
      If any command fails, stop release flow, fix, re-run failing command, then re-run full release verification as needed.
    </Step-5-Verify-Locally>

    <Step-6-Commit-Release-Metadata>
      Run:
      ```sh
      git status --short
      git add Cargo.toml Cargo.lock CHANGELOG.md README.md docs/release.md
      git commit -m "release: TAG"
      git status --short
      git log -1 --oneline
      ```
      Expected:
      - commit subject exactly `release: TAG`.
      - working tree clean after commit.
    </Step-6-Commit-Release-Metadata>

    <Step-7-Create-Annotated-Tag>
      Run only after clean committed metadata:
      ```sh
      git tag -a TAG -m "magi-code TAG"
      git show --no-patch --format=fuller TAG
      git rev-list -n 1 TAG
      ```
      Expected:
      - annotated tag exists locally.
      - tag resolves to release metadata commit.
    </Step-7-Create-Annotated-Tag>

    <Step-8-Push-Main-Then-Tag>
      Run:
      ```sh
      git push origin main
      git push origin TAG
      ```
      Expected:
      - `main` pushed before tag.
      - new tag pushed once.
      - no force flags.
    </Step-8-Push-Main-Then-Tag>

    <Step-9-Publish-GitHub-Release>
      Build notes from the new `CHANGELOG.md` release section. Keep concise grouped sections.
      Write temp notes file outside repo or under ignored temp path, then publish:
      ```sh
      gh release create TAG --title "magi-code TAG" --notes-file /tmp/magi-code-TAG-release-notes.md
      ```
      Cleanup temp notes with `trash` when available:
      ```sh
      trash /tmp/magi-code-TAG-release-notes.md
      ```
      If `trash` is unavailable, delete only the temp notes file with a safe fallback.
    </Step-9-Publish-GitHub-Release>

    <Step-10-Final-Verification>
      Run:
      ```sh
      git status --short
      git rev-parse HEAD
      git rev-list -n 1 TAG
      git ls-remote --tags origin TAG
      gh release view TAG --json tagName,name,url,isDraft,isPrerelease,publishedAt
      ```
      Confirm:
      - working tree clean.
      - `HEAD` equals `git rev-list -n 1 TAG`.
      - remote tag exists.
      - GitHub Release is not draft, not prerelease, and URL is present.
    </Step-10-Final-Verification>
  </Step-By-Step-Workflow>

  <Release-Notes-Template>
    Use grouped markdown copied from changelog content:
    ```markdown
    ## Added

    - ...

    ## Changed

    - ...

    ## Fixed

    - ...

    ## Documentation

    - ...
    ```
    Omit empty groups.
    Prefer user-impact wording over internal commit hashes.
  </Release-Notes-Template>

  <Common-Checks-And-Examples>
    <Version-Search>
      ```sh
      rg -n "0\.22\.0|v0\.22\.0|0\.23\.0|v0\.23\.0" Cargo.toml Cargo.lock README.md CHANGELOG.md docs/release.md
      ```
      Replace versions with old/new release values.
    </Version-Search>

    <Cargo-Lock-Rule>
      Only `magi-code` package version should change for a normal release metadata bump.
      Unexpected dependency diffs require explanation before release.
    </Cargo-Lock-Rule>

    <GitHub-Release-Notes>
      Good title: `magi-code v0.23.0`.
      Good tag: `v0.23.0`.
      Good commit: `release: v0.23.0`.
    </GitHub-Release-Notes>
  </Common-Checks-And-Examples>

  <Output-Contract>
    Final user response must include:
    - release tag and GitHub Release URL.
    - release metadata commit hash and subject.
    - pushed refs: `main` and `TAG`.
    - verification commands run and pass/fail evidence.
    - final working-tree state.
    - any skipped or unverified release step with reason.
  </Output-Contract>
</Magi-Code-Release-Process>
