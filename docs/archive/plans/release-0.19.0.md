# Release 0.19.0 Execution Plan

## Objective
Prepare and execute `v0.19.0` for `magi-code` using the repository Git-first release flow: update release metadata, verify the release candidate, commit scoped release files, create immutable annotated tag, push `main` before the tag, and publish GitHub Release notes. Planning only: do not commit, tag, push, publish, or run release verification while creating this plan.

## Evidence Baseline
- Observed: `docs/release.md` defines single-channel Git-first releases using immutable `vMAJOR.MINOR.PATCH` tags, matching `CHANGELOG.md` entry, local cargo verification, release metadata commit, annotated tag, `git push origin main`, `git push origin vX.Y.Z`, and GitHub Release notes.
- Observed: current branch is `main` tracking `origin/main`; `HEAD`, `origin/main`, and `origin/HEAD` are `b8fb0ea feat: add session compaction checkpoints`.
- Observed: working tree is dirty only because `docs/plans/release-0.19.0.md` is untracked; no release metadata has been edited yet.
- Observed: `v0.18.1..HEAD` contains one commit: `b8fb0ea feat: add session compaction checkpoints`.
- Observed: `v0.19.0` is absent locally and absent from `origin` tag lookup.
- Observed: current package/release metadata is still `0.18.1` in `Cargo.toml`, `Cargo.lock`, and README badge text.
- Observed: `CHANGELOG.md` has an empty `[Unreleased]` section and no `0.19.0` section yet.
- Inferred: `0.19.0` is correct minor release version because `/compact` is user-visible slash-command functionality with new configuration, prompt, session event, replay, docs, PRD, and ADR surface.

## Non-Goals
- Do not execute release steps while following this plan creation task.
- Do not change production behavior unless release verification later exposes a release-blocking issue.
- Do not add release automation, new binaries, new release channels, mutable `latest` tags, or Cargo registry publishing.
- Do not move, delete, overwrite, or retag any published release tag.
- Do not expose API keys, OAuth tokens, bearer headers, auth codes, account IDs, provider credentials, GitHub tokens, SSH material, or local credential paths in logs, notes, examples, or release artifacts.

## Task 1 — Preflight release state and dirty tree

### What
Confirm branch/remote alignment, expected dirty tree, tag availability, release-flow source, and releaser GitHub CLI readiness before editing release metadata.

### References
- `docs/release.md`
- `docs/plans/release-0.19.0.md`
- `Cargo.toml`
- `Cargo.lock`
- `CHANGELOG.md`
- `README.md`
- Git state for `main`, `origin/main`, `v0.18.1`, and `v0.19.0`

### Acceptance Criteria
- Current branch is `main` and tracks `origin/main`.
- `HEAD` matches `origin/main` before release metadata edits.
- `git status --short` shows only expected release-plan dirt at start: `?? docs/plans/release-0.19.0.md`.
- `v0.19.0` does not exist locally or on `origin`.
- `v0.18.1..HEAD` contains the intended session compaction commit and no unexpected commits.
- GitHub CLI auth is available for release publication; token values remain masked and are not copied into artifacts.
- Release owner confirms proceeding with `0.19.0` rather than a patch because shipped work is user-visible.

### Guardrails
- Stop if branch is not `main`.
- Stop if `main` diverged from `origin/main`; get explicit merge/rebase policy before proceeding.
- Stop if `v0.19.0` exists locally or remotely; never move or replace a release tag.
- Stop if `git status --short` contains unexpected files beyond `docs/plans/release-0.19.0.md` before metadata edits.
- Do not use destructive Git commands: no `reset --hard`, `clean`, force push, tag delete, or retag.

### Verification
```bash
git fetch --tags origin
git status -sb
git status --short
git log --oneline --decorate -8
git log --oneline --decorate v0.18.1..HEAD
git diff --stat v0.18.1..HEAD
git diff --name-only v0.18.1..HEAD
git tag --list 'v0.19.0'
git ls-remote --tags origin 'refs/tags/v0.19.0'
gh auth status
```

## Task 2 — Update release metadata

### What
Update version metadata and write `0.19.0` release notes grounded in `v0.18.1..HEAD`.

### References
- `Cargo.toml`
- `Cargo.lock`
- `CHANGELOG.md`
- `README.md`
- `docs/release.md` only if inspection proves release-process text is stale
- `prompts/compact.md`
- `docs/prd/0050-session-compaction-slash-command.md`
- `docs/adr/0030-session-compaction-checkpoints.md`
- `docs/features/commands-and-interfaces.md`
- `docs/features/configuration.md`
- `docs/features/sessions-context-cache.md`
- `docs/features/instructions-prompts-skills-and-agents.md`

### Acceptance Criteria
- `Cargo.toml` package version is `0.19.0`.
- `Cargo.lock` `magi-code` package version is `0.19.0` after Cargo metadata refresh.
- README badge alt text and badge URL use `0.19.0`.
- `CHANGELOG.md` contains `## [0.19.0] - 2026-05-27` immediately below `[Unreleased]`.
- `[Unreleased]` remains present and empty for future work.
- `0.19.0` changelog notes describe only shipped release surface from `b8fb0ea`:
  - Added manual `/compact [custom instructions]` slash command in classic shell and Mission Control.
  - Added append-only compaction checkpoint session events, replay hard-cutoff semantics, and latest-checkpoint resume behavior.
  - Added non-secret `compaction.provider` and `compaction.model` settings with complete-or-absent validation.
  - Added bundled/user-overridable `prompts/compact.md` summary instructions.
  - Documented PRD-0050, ADR-0030, feature docs, settings examples, and session replay behavior.
- `docs/release.md` remains unchanged unless actual stale release-flow text is found.

### Guardrails
- Do not invent unshipped functionality in changelog or GitHub Release notes.
- Do not remove or rewrite historical changelog entries.
- Preserve changelog grouping convention: `Added`, `Changed`, `Fixed`, and `Documentation` sections only as needed.
- Preserve `magi-code` as the only in-repo binary; do not describe `mc` as shipped binary.
- Keep secrets and auth material out of release notes.

### Verification
```bash
# Refresh Cargo.lock after Cargo.toml version edit if needed.
cargo metadata --format-version=1 >/dev/null

rg -n '^version = "0\.19\.0"|^name = "magi-code"' Cargo.toml Cargo.lock
rg -n '^## \[Unreleased\]|^## \[0\.19\.0\] - 2026-05-27' CHANGELOG.md
rg -n '0\.18\.1|0\.19\.0|v0\.19\.0|version-' README.md CHANGELOG.md Cargo.toml Cargo.lock docs/release.md
```

## Task 3 — Run release verification before commit

### What
Run the release verification commands required by `docs/release.md` on the final release candidate tree.

### References
- `docs/release.md`
- `Cargo.toml`
- `Cargo.lock`
- `src/`
- `tests/`
- Existing module tests

### Acceptance Criteria
- Formatting check passes.
- Build/type check passes.
- Full test suite passes.
- Clippy passes with warnings denied.
- Any failure is fixed in a scoped release-blocking follow-up change or release is stopped with exact non-secret failure output.

### Guardrails
- Do not skip verification because the feature commit already reached `main`.
- Do not hide, suppress, or weaken compiler/test/lint failures.
- Do not broaden fixes into unrelated refactors.
- If verification modifies `Cargo.lock`, re-check metadata and include lockfile in release commit.

### Verification
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

## Task 4 — Stage and commit scoped release files

### What
Stage only release-scoped files, including this plan artifact because it is the known dirty tree item, then create the release commit.

### References
- `Cargo.toml`
- `Cargo.lock`
- `CHANGELOG.md`
- `README.md`
- `docs/plans/release-0.19.0.md`
- `docs/release.md` only if intentionally changed in Task 2

### Acceptance Criteria
- Staged files match release scope exactly: version metadata, changelog, README badge, this release plan, and `docs/release.md` only if deliberately changed.
- No source files are staged unless Task 3 exposed a release-blocking fix and that fix was reviewed separately.
- No local config, credentials, build outputs, session files, auth files, scratch notes, or token-bearing logs are staged.
- Commit message is `release: v0.19.0`.
- Working tree is clean after commit and before tagging.

### Guardrails
- Do not use `git add .` when status contains any unexpected file.
- Do not commit `target/`, release-note scratch files, local settings, auth stores, sessions, or credential output.
- Do not create empty commit.
- Stop if `git diff --check` reports whitespace errors.
- Stop if `docs/plans/release-0.19.0.md` is not intended to ship; resolve by committing it separately or removing it with `trash` before tagging, but do not tag dirty tree.

### Verification
```bash
git status --short
git diff --stat
git diff --check
git add -- Cargo.toml Cargo.lock CHANGELOG.md README.md docs/plans/release-0.19.0.md
# If Task 2 intentionally changed release docs, also stage:
# git add -- docs/release.md
git diff --cached --stat
git diff --cached --name-only
git commit -m "release: v0.19.0"
git status --short
git log -1 --oneline --decorate
```

## Task 5 — Create immutable annotated tag

### What
Create local annotated tag `v0.19.0` from the clean release commit.

### References
- `docs/release.md`
- `CHANGELOG.md`
- Release commit from Task 4

### Acceptance Criteria
- Working tree is clean before tagging.
- `v0.19.0` points to the release commit.
- Tag is annotated with message `magi-code v0.19.0`.
- Local tag inspection shows release commit and tag metadata.

### Guardrails
- Stop if `v0.19.0` exists before creation.
- Never move, delete, overwrite, or retag existing tags.
- Do not tag a dirty tree.

### Verification
```bash
git status --short
git tag --list 'v0.19.0'
git tag -a v0.19.0 -m "magi-code v0.19.0"
git show --no-patch --decorate v0.19.0
```

## Task 6 — Push main before tag

### What
Push release commit to `origin/main`, inspect configured CI if present, then push immutable tag.

### References
- `docs/release.md`
- Remote `origin`
- Branch `main`
- Tag `v0.19.0`
- `.github/workflows/` if present

### Acceptance Criteria
- `git push origin main` succeeds before tag push.
- If `.github/workflows/` exists, relevant latest runs for pushed commit are checked; failures block tag publication unless release owner explicitly accepts local verification as sufficient gate.
- `git push origin v0.19.0` succeeds after `main` push.
- Remote `refs/tags/v0.19.0` exists and points to the intended tag.

### Guardrails
- Never use `--force`, `--force-with-lease`, or tag overwrite flags.
- Stop on push rejection and report exact non-secret failure.
- Do not push tag before release commit is on `origin/main`.

### Verification
```bash
git push origin main
if [ -d .github/workflows ]; then
  gh run list --branch main --limit 5 --json databaseId,status,conclusion,workflowName,headSha
else
  echo "No .github/workflows configured; local cargo verification is release gate"
fi
git push origin v0.19.0
git ls-remote --tags origin 'refs/tags/v0.19.0'
git status -sb
```

## Task 7 — Publish GitHub Release notes

### What
Publish GitHub Release `v0.19.0` using notes derived from `CHANGELOG.md` `0.19.0` section.

### References
- `CHANGELOG.md`
- `docs/release.md`
- GitHub tag `v0.19.0`
- Temporary notes file `target/release-notes-v0.19.0.md` or another untracked scratch path

### Acceptance Criteria
- Release notes match `CHANGELOG.md` `0.19.0` content and do not mention unshipped changes.
- GitHub Release title is `magi-code v0.19.0`.
- Release targets tag `v0.19.0`.
- Release is not marked prerelease unless release owner explicitly changes policy.
- Published release is viewable through `gh release view`.

### Guardrails
- Do not commit `target/release-notes-v0.19.0.md`.
- Do not include secrets, masked token fragments, local filesystem credentials, or provider auth material in notes.
- Stop if remote tag is missing; release must come from pushed immutable tag.

### Verification
```bash
mkdir -p target
python3 - <<'PY' > target/release-notes-v0.19.0.md
from pathlib import Path
text = Path('CHANGELOG.md').read_text()
start = text.index('## [0.19.0]')
try:
    end = text.index('\n## [0.18.1]', start)
except ValueError:
    raise SystemExit('Could not find next changelog section after 0.19.0')
print(text[start:end].strip())
PY
cat target/release-notes-v0.19.0.md
gh release create v0.19.0 --title "magi-code v0.19.0" --notes-file target/release-notes-v0.19.0.md
gh release view v0.19.0 --json tagName,name,isPrerelease,isDraft,url
```

## Task 8 — Post-release sanity checks

### What
Confirm published release and install/update documentation paths point at immutable tag.

### References
- `docs/release.md`
- `docs/features/installation-and-updates.md`
- GitHub Release `v0.19.0`
- `magi-code --update` documented behavior

### Acceptance Criteria
- `gh release view v0.19.0` shows non-draft release on tag `v0.19.0`.
- `git ls-remote --tags origin 'refs/tags/v0.19.0'` returns tag output.
- Optional install smoke succeeds from authenticated SSH tag in an isolated temporary Cargo home, or is explicitly skipped with reason.
- Local repo remains clean after release work, ignoring untracked scratch notes under `target/`.

### Guardrails
- Do not test with provider credentials or live assistant calls.
- Do not paste SSH/GitHub credential output.
- If running install smoke, use temporary install root to avoid replacing operator's normal binary unless explicitly desired.
- Do not move tag if install smoke fails; use follow-up patch release if needed.

### Verification
```bash
gh release view v0.19.0 --json tagName,name,isPrerelease,isDraft,url
git ls-remote --tags origin 'refs/tags/v0.19.0'
TMP_CARGO_HOME="$(mktemp -d)"
CARGO_HOME="$TMP_CARGO_HOME" cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag v0.19.0 --locked
"$TMP_CARGO_HOME/bin/magi-code" --help
trash "$TMP_CARGO_HOME"
git status -sb
```

## Stop Points
- Stop before metadata edits if branch is not `main`, `main` diverged from `origin/main`, `v0.19.0` exists, or dirty tree contains anything beyond this plan.
- Stop before commit if release notes cannot be grounded in `v0.18.1..HEAD` or unrelated files are present.
- Stop before tag if `cargo fmt --check`, `cargo check`, `cargo test`, or `cargo clippy -- -D warnings` fails.
- Stop before pushing tag if `git push origin main` fails or required CI fails.
- Stop before GitHub Release publication if remote tag is absent or points to wrong object.
- Stop after publication if install smoke fails; do not move tag. Treat failure as follow-up patch release candidate.

## Self-Review Checklist
- Every task includes What, References, Acceptance Criteria, Guardrails, and Verification.
- Plan writes only `docs/plans/release-0.19.0.md`; production code changes are execution-mode work.
- Commands align with `docs/release.md`: verify, commit, annotated tag, push main, push tag, publish GitHub Release notes.
- Dirty tree is explicitly accounted for: only untracked `docs/plans/release-0.19.0.md` is expected before execution.
- Version-specific files discovered by `rg` are covered: `Cargo.toml`, `Cargo.lock`, `README.md`, and `CHANGELOG.md`.
- Changelog/GitHub notes are tied to `b8fb0ea feat: add session compaction checkpoints` and do not invent unshipped functionality.
- Secrets and provider credentials are explicitly excluded from release artifacts.
