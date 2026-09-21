# v0.14.0 Release Plan

## Objective
Prepare and execute the `v0.14.0` release after completed reliability fixes: update release metadata, commit scoped files, push `main`, create immutable annotated tag, and publish GitHub Release notes from `CHANGELOG.md`.

## Evidence Baseline
- Observed: current branch is `main` tracking `origin/main` at `0e010f0`.
- Observed: working tree contains reliability-fix source changes plus untracked plan artifacts `docs/plans/reliability-audit-remaining-risks-plan.md` and `docs/plans/v0-14-0-release-plan.md`.
- Observed: `docs/plans/*.md` files are repository-tracked historical execution artifacts, so this release plan treats both untracked plan files as intentional commit inputs rather than local-only scratch files.
- Observed: `Cargo.toml` and `Cargo.lock` currently declare `magi-code` version `0.13.0`.
- Observed: `CHANGELOG.md` has an `[Unreleased]` section with optimization/full-history replay entries, but no `0.14.0` section yet.
- Observed: local and remote `v0.14.0` tag checks returned no tag output.
- Observed: `gh auth status` reports authenticated GitHub CLI access for repo operations.
- Observed: `docs/release.md` requires matching changelog entry, clean reviewed tree before tagging, annotated tag, pushing `main` before tag, and GitHub Release notes.
- Inferred: `v0.14.0` is appropriate because reliability fixes and existing unreleased entries include user-visible reliability/session/provider behavior changes.

## Non-Goals
- Do not modify reliability source behavior during release work unless verification exposes a release-blocking issue.
- Do not implement excluded reliability risks: agent tool-continuation cap changes or subagent timeout/output cap changes.
- Do not create PRD/ADR artifacts for this release-admin task.
- Do not force-push, move tags, delete tags, or rewrite published release history.

## Task 1 — Preflight release state and blockers

### What
Confirm repo, branch, tag, auth, and working-tree state before editing release metadata.

### References
- `docs/release.md`
- `Cargo.toml`
- `Cargo.lock`
- `CHANGELOG.md`
- `docs/plans/reliability-audit-remaining-risks-plan.md`
- `docs/plans/v0-14-0-release-plan.md`
- Git state for `main`, `origin/main`, and tag `v0.14.0`

### Acceptance Criteria
- Current branch is `main` and tracks `origin/main`.
- `git status --short` shows only expected reliability-fix files, release metadata, and plan files.
- Untracked `docs/plans/reliability-audit-remaining-risks-plan.md` and `docs/plans/v0-14-0-release-plan.md` are explicitly classified as intentional repository plan artifacts to commit; if execution owner disagrees, stop before staging and choose to move/remove both from the worktree so the clean tag gate can pass.
- Local and remote checks show `v0.14.0` does not already exist.
- `gh auth status` succeeds before GitHub Release creation is attempted.
- No likely secret files are staged or committed.

### Guardrails
- Stop if `v0.14.0` exists locally or remotely.
- Stop if branch diverged from `origin/main` in a way requiring merge/rebase decision.
- Stop if unexpected unrelated files appear in `git status --short`.
- Never expose token values from `gh auth status`; masked output only.

### Verification
```bash
git status -sb
git status --short
git diff --stat
git log -5 --oneline
git tag --list 'v0.14.0'
git ls-remote --tags origin 'refs/tags/v0.14.0'
gh auth status
```

## Task 2 — Update release metadata

### What
Update package and changelog metadata for `v0.14.0`.

### References
- `Cargo.toml`
- `Cargo.lock`
- `CHANGELOG.md`
- `README.md` only if it contains hard-coded current-version text that must change
- `docs/release.md` only if release process text is stale or version-specific content requires update

### Acceptance Criteria
- `Cargo.toml` package version is `0.14.0`.
- `Cargo.lock` `magi-code` package version is `0.14.0` after metadata refresh.
- `CHANGELOG.md` contains `## [0.14.0] - 2026-05-24` below `[Unreleased]`.
- `[Unreleased]` remains present for future work and no shipped `v0.14.0` notes remain only under `[Unreleased]`.
- Release notes summarize reliability fixes, session replay/persistence behavior, provider/OAuth hardening, TUI completion/preview robustness, tool/process bounds, and documentation/plan updates using existing `Added`/`Changed`/`Fixed`/`Documentation` conventions.
- README/docs release files are unchanged unless inspection finds version-specific stale text.

### Guardrails
- Do not invent changelog categories outside repository convention unless needed.
- Do not remove historical changelog entries.
- Do not mention secrets, account ids, OAuth codes, bearer headers, or token bodies.
- Preserve `magi-code` as only in-repo binary name; do not document `mc` as Cargo binary.

### Verification
```bash
rg -n '^version = "0\.14\.0"|^name = "magi-code"' Cargo.toml Cargo.lock
rg -n '^## \[Unreleased\]|^## \[0\.14\.0\] - 2026-05-24' CHANGELOG.md
rg -n 'v0\.14\.0|0\.14\.0' README.md docs/release.md CHANGELOG.md Cargo.toml Cargo.lock
```

## Task 3 — Run release verification before commit

### What
Run repository release checks on the final release candidate tree.

### References
- `docs/release.md`
- `Cargo.toml`
- `Cargo.lock`
- `src/`
- tests under existing module-local and integration locations

### Acceptance Criteria
- Format, check, test, and clippy pass on release candidate.
- Previous passing verification is re-run after metadata/changelog changes.
- Any failure is fixed only if scoped to release-blocking reliability or metadata issue; otherwise stop and report blocker.

### Guardrails
- Do not skip verification because prior run passed before release metadata edits.
- Do not hide type/lint/test failures.
- Do not broaden release work into unrelated refactors.

### Verification
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

## Task 4 — Stage and commit scoped release files

### What
Stage expected reliability fixes, release metadata, and plan documentation only. Commit with repository-style message.

### References
- All modified source files shown by `git status --short`
- `Cargo.toml`
- `Cargo.lock`
- `CHANGELOG.md`
- `docs/plans/reliability-audit-remaining-risks-plan.md`
- `docs/plans/v0-14-0-release-plan.md`
- Recent commits from `git log -5 --oneline`

### Acceptance Criteria
- Staged files match release scope: reliability fixes, tests embedded in touched source modules, release version/changelog, and both plan artifacts.
- `docs/plans/reliability-audit-remaining-risks-plan.md` and `docs/plans/v0-14-0-release-plan.md` are staged and committed together as repository-consistent historical execution artifacts; neither remains untracked before tagging.
- No likely secret/local config files are staged.
- Commit message follows repository style, recommended: `release: v0.14.0`.
- After commit, `git status --short` is empty before tagging.

### Guardrails
- Do not use `git add .` blindly if status contains unexpected files.
- Do not create empty commit.
- Do not commit generated or local-only artifacts unless intentionally part of release metadata or plan history.
- Do not leave untracked plan files in place for the clean tag gate; either commit both plan artifacts or move/remove both before tagging. This plan chooses commit.
- Never force-push.

### Verification
```bash
git status --short
git diff --stat
git diff --check
git add -- \
  Cargo.toml \
  Cargo.lock \
  CHANGELOG.md \
  src/agent.rs \
  src/agent/util.rs \
  src/agent_runner.rs \
  src/config/auth.rs \
  src/config/custom_provider_config.rs \
  src/config/mod.rs \
  src/context/mod.rs \
  src/hooks.rs \
  src/login.rs \
  src/providers/openai.rs \
  src/providers/stream.rs \
  src/providers/transport.rs \
  src/sessions/mod.rs \
  src/skills/mod.rs \
  src/tool_display.rs \
  src/tools/bash.rs \
  src/tools/contract.rs \
  src/tools/grep.rs \
  src/tools/process.rs \
  src/tools/skill.rs \
  src/tui/activity.rs \
  src/tui/event_delivery.rs \
  src/tui/mod.rs \
  src/tui/render_transcript.rs \
  src/tui/state.rs \
  src/tui/transcript.rs \
  docs/plans/reliability-audit-remaining-risks-plan.md \
  docs/plans/v0-14-0-release-plan.md
# If Task 2 intentionally changes version-specific docs, also run:
# git add -- README.md docs/release.md
git diff --cached --stat
git diff --cached --name-only
git commit -m "release: v0.14.0"
git status --short
git log -1 --oneline
```

## Task 5 — Create immutable annotated tag

### What
Create local annotated tag `v0.14.0` from the clean release commit.

### References
- `docs/release.md`
- `git log -1 --oneline`
- `CHANGELOG.md` `0.14.0` notes

### Acceptance Criteria
- Working tree is clean before tagging.
- `v0.14.0` points to the release commit.
- Tag is annotated with message `magi-code v0.14.0`.

### Guardrails
- Stop if tag exists.
- Do not move, delete, or retag any existing release tag.
- Do not tag a dirty tree.

### Verification
```bash
git status --short
git tag --list 'v0.14.0'
git tag -a v0.14.0 -m "magi-code v0.14.0"
git show --no-patch --decorate v0.14.0
```

## Task 6 — Push main, then tag

### What
Push release commit on `main`, then push immutable release tag.

### References
- `docs/release.md`
- remote `origin` (`git@github.com:magimetal/magi-code.git`)
- branch `main`
- tag `v0.14.0`

### Acceptance Criteria
- `git push origin main` succeeds before tag push.
- `git push origin v0.14.0` succeeds after main push.
- Remote tag exists after push.
- If branch protection/CI blocks release confidence, stop before GitHub Release publication or wait for required checks.
- If GitHub Actions workflows are configured, latest `main` workflow runs for the pushed commit are inspected before GitHub Release publication; if no workflows exist, local cargo verification remains the release gate.

### Guardrails
- Never use `--force`, `--force-with-lease`, or tag overwrite flags.
- Stop on push rejection; report exact non-secret failure.
- Do not push tag before release commit is on `origin/main`.

### Verification
```bash
git push origin main
if [ -d .github/workflows ]; then
  gh run list --branch main --limit 5 --json databaseId,status,conclusion,workflowName,headSha
else
  echo "No .github/workflows configured; local cargo verification is release gate"
fi
git push origin v0.14.0
git ls-remote --tags origin 'refs/tags/v0.14.0'
git status -sb
```

## Task 7 — Publish GitHub Release

### What
Create GitHub Release `v0.14.0` from the pushed tag using the `CHANGELOG.md` `0.14.0` notes as release body.

### References
- `CHANGELOG.md` `## [0.14.0] - 2026-05-24`
- `docs/release.md`
- `gh release create` via authenticated `gh`

### Acceptance Criteria
- Existing GitHub Release absence is proven by fail-closed API status check before creation: only HTTP `404` permits continuing; HTTP `200` and all other failures stop release publication.
- GitHub Release title is `magi-code v0.14.0`.
- Release body matches or faithfully condenses `CHANGELOG.md` `0.14.0` notes.
- Release is not marked prerelease unless explicitly requested; this plan treats it as stable.
- Release URL is captured in final implementation summary.

### Guardrails
- Stop if `gh auth status` fails.
- Prove absence of an existing GitHub Release with a fail-closed check before `gh release create`: HTTP `404` for `releases/tags/v0.14.0` is the only acceptable "not found" result; HTTP `200` means stop because the release exists; any other status, CLI failure, auth failure, or network failure means stop.
- Do not use `gh release view v0.14.0 || true` because it can convert auth/network/API failures into apparent success.
- Do not include raw tool output containing secrets in release notes.

### Verification
```bash
gh auth status
python3 - <<'PY'
import re
import subprocess
import sys

cmd = ["gh", "api", "-i", "repos/{owner}/{repo}/releases/tags/v0.14.0"]
result = subprocess.run(cmd, text=True, capture_output=True)
combined = result.stdout + "\n" + result.stderr
match = re.search(r"^HTTP/\S+\s+(\d{3})", combined, re.MULTILINE)
if not match:
    print("Unable to prove GitHub Release absence for v0.14.0; stopping fail-closed", file=sys.stderr)
    sys.exit(1)
status = int(match.group(1))
if status == 404:
    print("No existing GitHub Release for v0.14.0")
    sys.exit(0)
if status == 200:
    print("GitHub Release v0.14.0 already exists; stopping", file=sys.stderr)
    sys.exit(1)
print(f"Unexpected GitHub API status {status}; stopping fail-closed", file=sys.stderr)
sys.exit(1)
PY
python3 - <<'PY'
from pathlib import Path
text = Path('CHANGELOG.md').read_text()
start = text.index('## [0.14.0]')
end = text.index('\n## [0.13.0]', start)
Path('/tmp/magi-code-v0.14.0-release-notes.md').write_text(text[start:end].strip() + '\n')
PY
gh release create v0.14.0 --title "magi-code v0.14.0" --notes-file /tmp/magi-code-v0.14.0-release-notes.md
gh release view v0.14.0 --json tagName,name,isPrerelease,url
```

## Final Release Summary Template
After execution, report:
- Version: `v0.14.0`
- Commit: `<hash> release: v0.14.0`
- Tag: `v0.14.0` annotated and pushed
- GitHub Release: `<url>`
- Verification run: exact command list and pass/fail results
- Files changed: release metadata plus scoped reliability files and committed plan artifacts
- Blockers or unverified items: explicit `None` only if all gates passed

## Blocker Matrix
- `v0.14.0` exists locally or remotely: stop; ask whether to choose a new version. Do not retag.
- `main` diverged from `origin/main`: stop; request merge/rebase direction.
- Unexpected files in working tree: stop; ask whether to include or exclude.
- Untracked release-plan artifacts still present before tag: stop; either commit both `docs/plans/reliability-audit-remaining-risks-plan.md` and `docs/plans/v0-14-0-release-plan.md` as planned, or move/remove both from the worktree before tagging.
- Verification failure: fix only scoped release-blocking issues or stop with failing command output.
- Push rejection: stop; do not force-push.
- `gh auth status` fails: complete local tag only if already created and report GitHub Release blocked; otherwise stop before release publication.
- GitHub Release already exists: stop; do not edit/overwrite without explicit user instruction.

## Key Assumptions
- Inferred: Date for changelog section is `2026-05-24`, based on current execution date.
- Inferred: Existing reliability source changes are complete and should be included in the release commit after verification.
- Inferred: `0.14.0` is a stable minor release, not prerelease.

## Open Risks / Unknowns
- Unknown: Whether remote branch protections or CI gates require waiting after push before release publication.
- Unknown: Exact final changelog wording until reliability diff is reviewed during execution.
- Unknown: Whether README or `docs/release.md` contain version-specific stale text requiring metadata edits; inspect before deciding.
