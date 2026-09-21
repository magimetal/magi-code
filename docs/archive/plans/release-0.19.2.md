# Release 0.19.2 Execution Plan

## Objective
Prepare, commit, push, tag, and publish `v0.19.2` for `magi-code` from the current `main` working tree. Include the existing models.dev custom-provider fallback changes, the two existing implementation plan files, this release plan, release metadata, changelog notes, and GitHub Release notes. Planning only: do not edit production files, run release verification, commit, tag, push, or publish while creating this plan.

## Evidence Baseline
- Observed: `docs/release.md` defines a Git-first release flow: update `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`, `README.md`, run `cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy -- -D warnings`, commit, create annotated `vX.Y.Z` tag, push `main`, push tag, publish GitHub Release notes.
- Observed: current branch is `main`, tracking `origin/main`; `HEAD` and `origin/main` are `b63fba7 release: v0.19.1`.
- Observed: current package version is `0.19.1` in `Cargo.toml`, `Cargo.lock`, and README badge.
- Observed: local tags and remote tags include `v0.19.0` and `v0.19.1`; `v0.19.2` is absent locally and absent on `origin`.
- Observed: `.github/workflows` is absent, so local cargo verification is the release gate unless GitHub configuration changes before execution.
- Observed: GitHub CLI is installed and authenticated; tool output masked token material. Do not copy token values into artifacts.
- Observed: working tree contains tracked changes in `src/model_catalog.rs`, `README.md`, `docs/features/configuration.md`, and `docs/features/provider-authentication.md`.
- Observed: untracked plan files to include are `docs/plans/models-dev-custom-provider-alignment.md` and `docs/plans/models-dev-custom-provider-name-fallback.md`; this plan will add `docs/plans/release-0.19.2.md`.
- Observed: source diff implements custom provider `models.dev` namespace fallback from provider id, explicit `models_dev_provider` override, cache fingerprint updates, and focused tests; docs describe provider-id fallback and migration behavior.
- Inferred: `0.19.2` is a patch release because current changes are a conservative metadata/enrichment behavior correction plus docs/tests, with no new release channel or breaking CLI/config format change.

## Non-Goals
- Do not create release automation or another release channel.
- Do not publish to crates.io or any package registry.
- Do not add a mutable `latest` tag.
- Do not move, delete, overwrite, or retag any published tag.
- Do not expose provider credentials, GitHub tokens, SSH material, auth file contents, bearer headers, account IDs, or local credential paths in changelog, commits, logs, or release notes.
- Do not describe `mc` as an in-repo binary; shipped binary remains `magi-code`.

## Task 1 — Preflight repository and release state

### What
Confirm repo state, release tag availability, expected dirty paths, and release tooling before editing release metadata.

### References
- `docs/release.md`
- `CHANGELOG.md`
- `Cargo.toml`
- `Cargo.lock`
- `README.md`
- `src/model_catalog.rs`
- `docs/features/configuration.md`
- `docs/features/provider-authentication.md`
- `docs/plans/models-dev-custom-provider-alignment.md`
- `docs/plans/models-dev-custom-provider-name-fallback.md`
- `docs/plans/release-0.19.2.md`

### Acceptance Criteria
- Current branch is `main` and tracks `origin/main`.
- `HEAD` equals `origin/main` before release metadata edits.
- `v0.19.2` does not exist locally or remotely.
- Dirty tracked files are exactly:
  - `README.md`
  - `docs/features/configuration.md`
  - `docs/features/provider-authentication.md`
  - `src/model_catalog.rs`
- Untracked files to include are exactly:
  - `docs/plans/models-dev-custom-provider-alignment.md`
  - `docs/plans/models-dev-custom-provider-name-fallback.md`
  - `docs/plans/release-0.19.2.md`
- No `.env`, auth, session, cache, target release-note scratch, or credential-like files are dirty.
- GitHub CLI release publishing is available, or release publication is blocked before tagging.

### Guardrails
- Stop if branch is not `main`.
- Stop if `main` diverged from `origin/main`; resolve merge/rebase policy explicitly before release work.
- Stop if `v0.19.2` exists locally or remotely; never retag.
- Stop if unexpected dirty files appear; do not use `git add .`.
- Do not run destructive Git commands: no `reset --hard`, `clean`, force push, tag delete, or retag.

### Verification
```bash
git fetch --tags origin
git status -sb
git status --short
git branch -vv
git rev-parse HEAD origin/main
git tag --list 'v0.19.2'
git ls-remote --tags origin 'refs/tags/v0.19.2'
git diff --name-only
git ls-files --others --exclude-standard docs/plans
gh auth status
```

## Task 2 — Review current changes before release metadata

### What
Review current code/docs/plan changes so changelog and release notes describe shipped behavior only.

### References
- `src/model_catalog.rs`
- `README.md`
- `docs/features/configuration.md`
- `docs/features/provider-authentication.md`
- `docs/plans/models-dev-custom-provider-alignment.md`
- `docs/plans/models-dev-custom-provider-name-fallback.md`

### Acceptance Criteria
- `src/model_catalog.rs` uses explicit `models_dev_provider` first, then custom provider id as effective `models.dev` namespace.
- Enrichment still requires exact namespace and exact model id match.
- Provider identity remains the custom provider id; enrichment does not rewrite provider/model ids.
- Cache fingerprint stores effective namespace and rejects legacy stale custom-provider cache fingerprints.
- Docs state omitted `models_dev_provider` falls back to `custom_providers.<id>` namespace, and explicit `models_dev_provider` overrides fallback.
- Docs state no label, host, model-prefix, or base-URL inference occurs.
- Plan files are historical/planning artifacts and contain no secrets.

### Guardrails
- Do not broaden behavior during release execution unless verification exposes release-blocking bug.
- Do not include unverified claims in changelog or release notes.
- Do not expose env var values or credential output while inspecting.
- If source/doc diff does not match intended behavior, stop and switch to code execution/fix mode before release steps.

### Verification
```bash
git diff --stat
git diff -- src/model_catalog.rs README.md docs/features/configuration.md docs/features/provider-authentication.md
rg -n "models_dev_provider|models.dev|custom_providers\.|provider-id|base URL" README.md docs/features/configuration.md docs/features/provider-authentication.md src/model_catalog.rs
rg -n "api_key|token|bearer|secret|auth.json|OPENAI_API_KEY|MC_API_KEY" docs/plans/models-dev-custom-provider-alignment.md docs/plans/models-dev-custom-provider-name-fallback.md docs/plans/release-0.19.2.md
```

## Task 3 — Update release metadata for 0.19.2

### What
Bump package metadata and changelog for `0.19.2`, grounded in reviewed current changes.

### References
- `Cargo.toml`
- `Cargo.lock`
- `CHANGELOG.md`
- `README.md`
- `docs/release.md`

### Acceptance Criteria
- `Cargo.toml` package version is `0.19.2`.
- `Cargo.lock` `magi-code` package version is `0.19.2` after `cargo metadata --format-version=1` or equivalent lock refresh.
- README badge alt text and badge URL use `0.19.2`.
- `CHANGELOG.md` contains `## [0.19.2] - 2026-05-27` immediately below `[Unreleased]`.
- `[Unreleased]` remains present and empty for future work.
- Changelog entry describes only current shipped changes, with suggested content:
  - `Changed`: Custom providers without `models_dev_provider` now use their provider id as the exact `models.dev` namespace for catalog enrichment, while explicit `models_dev_provider` still overrides fallback.
  - `Fixed`: Custom-provider catalog cache fingerprints now include the effective namespace so legacy or old fallback caches do not mask metadata behavior changes.
  - `Documentation`: README and feature docs now describe provider-id fallback, exact-match requirements, no host/base-URL inference, and the `custom-openai` migration case.
- `docs/release.md` remains unchanged unless release-process text is actually stale.

### Guardrails
- Do not rewrite historical changelog entries.
- Do not invent user-visible functionality beyond current diff.
- Preserve changelog grouping convention: `Added`, `Changed`, `Fixed`, `Documentation` as needed.
- Do not include plan-only details as product behavior.
- Do not include credentials, token fragments, or local environment details.

### Verification
```bash
cargo metadata --format-version=1 >/dev/null
rg -n '^version = "0\.19\.2"|^name = "magi-code"' Cargo.toml Cargo.lock
rg -n '^## \[Unreleased\]|^## \[0\.19\.2\] - 2026-05-27|^## \[0\.19\.1\]' CHANGELOG.md
rg -n '0\.19\.1|0\.19\.2|v0\.19\.2|version-' README.md CHANGELOG.md Cargo.toml Cargo.lock docs/release.md
```

## Task 4 — Run focused verification for current behavior

### What
Run targeted model-catalog tests that prove provider-id fallback, explicit override, cache invalidation, exact matching, and provider parser behavior.

### References
- `src/model_catalog.rs`
- `src/config/custom_provider_config.rs`
- `src/providers/openai.rs`
- `README.md`
- `docs/features/configuration.md`
- `docs/features/provider-authentication.md`

### Acceptance Criteria
- Provider-id fallback tests pass.
- Explicit namespace override tests pass.
- Base URL does not override provider-id fallback.
- Cache fingerprint migration tests pass.
- Unknown namespace/model exact-match behavior remains conservative.
- Output-token metadata stays separate from context-window metadata.
- Provider-native slash model IDs remain preserved.

### Guardrails
- Use unit tests only; no live provider credentials or network smoke required.
- Do not print environment variable values, auth file contents, request headers, or cached user catalog contents.
- If any targeted test fails, stop release and fix in code execution mode before continuing.

### Verification
```bash
cargo test model_catalog::tests::custom_provider_missing_models_dev_provider_falls_back_to_provider_id
cargo test model_catalog::tests::custom_provider_openai_base_does_not_override_provider_id_fallback
cargo test model_catalog::tests::custom_provider_id_openai_falls_back_to_openai_namespace
cargo test model_catalog::tests::custom_provider_explicit_models_dev_provider_overrides_provider_id_fallback
cargo test model_catalog::tests::custom_provider_invalid_base_url_falls_back_to_provider_id_namespace
cargo test model_catalog::tests::custom_provider_cache_rejects_legacy_none_fingerprint_for_provider_id_fallback
cargo test model_catalog::tests::custom_provider_cache_rejects_old_openai_base_namespace_when_provider_id_differs
cargo test model_catalog::tests::custom_provider_cache_invalidates_when_models_dev_provider_added
cargo test model_catalog::tests::custom_provider_cache_invalidates_when_models_dev_provider_removed_or_changed
cargo test model_catalog::tests::custom_provider_catalog_skips_unknown_models_dev_namespace
cargo test model_catalog::tests::models_dev_output_limit_does_not_become_context_window
cargo test providers::openai::tests::parse_openai_compatible_model_catalog_response_preserves_provider_native_slash_ids
cargo test model_catalog
```

## Task 5 — Run release verification gate

### What
Run the standard local release verification required by `docs/release.md` against the final release candidate tree.

### References
- `docs/release.md`
- `Cargo.toml`
- `Cargo.lock`
- `src/`
- `tests/`
- `README.md`
- `docs/features/`

### Acceptance Criteria
- Formatting check passes.
- Build/type check passes.
- Full test suite passes.
- Clippy passes with warnings denied.
- Any failure is fixed in a scoped follow-up change before commit, or release stops with exact non-secret failure output.

### Guardrails
- Do not skip full release verification because targeted tests passed.
- Do not hide, suppress, or weaken compiler/test/lint failures.
- Do not broaden fixes into unrelated refactors.
- If verification modifies `Cargo.lock`, re-run metadata/readback checks and include lockfile in commit.

### Verification
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

## Task 6 — Stage and commit scoped release changes including plan files

### What
Stage only reviewed release payload and release metadata, including both existing plan files and this release plan, then create the commit.

### References
- `src/model_catalog.rs`
- `README.md`
- `docs/features/configuration.md`
- `docs/features/provider-authentication.md`
- `Cargo.toml`
- `Cargo.lock`
- `CHANGELOG.md`
- `docs/plans/models-dev-custom-provider-alignment.md`
- `docs/plans/models-dev-custom-provider-name-fallback.md`
- `docs/plans/release-0.19.2.md`

### Acceptance Criteria
- Staged files match release scope exactly:
  - `src/model_catalog.rs`
  - `README.md`
  - `docs/features/configuration.md`
  - `docs/features/provider-authentication.md`
  - `Cargo.toml`
  - `Cargo.lock`
  - `CHANGELOG.md`
  - `docs/plans/models-dev-custom-provider-alignment.md`
  - `docs/plans/models-dev-custom-provider-name-fallback.md`
  - `docs/plans/release-0.19.2.md`
  - `docs/release.md` only if intentionally changed
- No local config, credentials, build outputs, sessions, auth files, scratch notes, target release notes, or token-bearing logs are staged.
- `git diff --check` passes.
- Commit message matches recent release style: `release: v0.19.2`.
- Working tree is clean after commit, ignoring only untracked scratch files created later under `target/`.

### Guardrails
- Do not use `git add .`.
- Do not create an empty commit.
- Do not commit `target/`, `.env`, `~/.mc` artifacts, auth stores, session JSONL, or credential output.
- Stop if staged file list differs from acceptance criteria.

### Verification
```bash
git status --short
git diff --stat
git diff --check
git add -- src/model_catalog.rs README.md docs/features/configuration.md docs/features/provider-authentication.md Cargo.toml Cargo.lock CHANGELOG.md docs/plans/models-dev-custom-provider-alignment.md docs/plans/models-dev-custom-provider-name-fallback.md docs/plans/release-0.19.2.md
# If Task 3 intentionally changed release docs, also stage:
# git add -- docs/release.md
git diff --cached --stat
git diff --cached --name-only
git commit -m "release: v0.19.2"
git status --short
git log -1 --oneline --decorate
```

## Task 7 — Push main before tagging

### What
Push release commit to `origin/main` and verify remote branch state before creating/pushing tag.

### References
- Remote `origin`
- Branch `main`
- Release commit from Task 6
- `docs/release.md`

### Acceptance Criteria
- `git push origin main` succeeds.
- `origin/main` points to the release commit.
- If workflows appear before execution, latest relevant CI runs are checked and must pass or release stops.
- Working tree remains clean.

### Guardrails
- Never use `--force` or `--force-with-lease`.
- Stop on push rejection and report exact non-secret failure.
- Do not create or push tag until `main` push succeeds.

### Verification
```bash
git push origin main
git rev-parse HEAD origin/main
git status -sb
if [ -d .github/workflows ]; then
  gh run list --branch main --limit 5 --json databaseId,status,conclusion,workflowName,headSha
else
  echo "No .github/workflows configured; local cargo verification is release gate"
fi
```

## Task 8 — Create and push immutable annotated tag

### What
Create annotated tag `v0.19.2` from the clean pushed release commit, then push that tag.

### References
- `docs/release.md`
- `CHANGELOG.md`
- Release commit from Task 6
- Remote `origin`

### Acceptance Criteria
- Working tree is clean before tagging.
- Local `v0.19.2` did not exist before creation.
- `v0.19.2` is annotated with message `magi-code v0.19.2`.
- Tag points to the release commit.
- `git push origin v0.19.2` succeeds.
- Remote tag exists after push.

### Guardrails
- Never move, delete, overwrite, or retag existing tags.
- Do not tag dirty tree.
- Do not push tag before release commit is on `origin/main`.
- Stop if local or remote `v0.19.2` exists at any point before creation.

### Verification
```bash
git status --short
git tag --list 'v0.19.2'
git ls-remote --tags origin 'refs/tags/v0.19.2'
git tag -a v0.19.2 -m "magi-code v0.19.2"
git show --no-patch --decorate v0.19.2
git push origin v0.19.2
git ls-remote --tags origin 'refs/tags/v0.19.2'
```

## Task 9 — Publish GitHub Release notes

### What
Publish GitHub Release `v0.19.2` using notes derived from `CHANGELOG.md` `0.19.2` section.

### References
- `CHANGELOG.md`
- `docs/release.md`
- GitHub tag `v0.19.2`
- Temporary notes file `target/release-notes-v0.19.2.md`

### Acceptance Criteria
- Release notes match `CHANGELOG.md` `0.19.2` section.
- Release title is `magi-code v0.19.2`.
- Release targets tag `v0.19.2`.
- Release is not marked prerelease.
- Published release is visible through `gh release view`.

### Guardrails
- Do not commit `target/release-notes-v0.19.2.md`.
- Do not include token material, auth output, local credential paths, or provider secrets in notes.
- Stop if remote tag is missing or points to wrong release.

### Verification
```bash
mkdir -p target
python3 - <<'PY' > target/release-notes-v0.19.2.md
from pathlib import Path
text = Path('CHANGELOG.md').read_text()
start = text.index('## [0.19.2]')
end = text.index('\n## [0.19.1]', start)
print(text[start:end].strip())
PY
cat target/release-notes-v0.19.2.md
gh release create v0.19.2 --title "magi-code v0.19.2" --notes-file target/release-notes-v0.19.2.md
gh release view v0.19.2 --json tagName,name,isPrerelease,isDraft,url
```

## Task 10 — Post-release sanity checks

### What
Confirm repo, tag, release, and install/update path are coherent after publication.

### References
- `docs/release.md`
- GitHub Release `v0.19.2`
- Tag `v0.19.2`
- `magi-code` release install command

### Acceptance Criteria
- `gh release view v0.19.2` shows non-draft, non-prerelease release for tag `v0.19.2`.
- Remote tag exists.
- Local repo is clean except optional untracked `target/release-notes-v0.19.2.md` scratch file.
- Optional isolated install smoke either passes or is explicitly skipped with reason.

### Guardrails
- Do not use provider credentials or live assistant calls for release sanity.
- Do not paste SSH/GitHub credential output.
- Use temporary Cargo home for install smoke to avoid replacing operator's normal binary unless explicitly requested.
- If install smoke fails after publication, do not move tag; use follow-up patch release if needed.

### Verification
```bash
gh release view v0.19.2 --json tagName,name,isPrerelease,isDraft,url
git ls-remote --tags origin 'refs/tags/v0.19.2'
git status -sb
TMP_CARGO_HOME="$(mktemp -d)"
CARGO_HOME="$TMP_CARGO_HOME" cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag v0.19.2 --locked
"$TMP_CARGO_HOME/bin/magi-code" --help
trash "$TMP_CARGO_HOME"
```

## Stop Points
- Stop before metadata edits if branch is not `main`, `main` diverged from `origin/main`, `v0.19.2` exists, or dirty files differ from expected release scope.
- Stop before commit if changelog cannot be grounded in current diff or verification fails.
- Stop before push if staged files include secrets, build outputs, sessions, target scratch files, or unrelated changes.
- Stop before tag if `git push origin main` fails or `origin/main` does not point to release commit.
- Stop before GitHub Release publication if remote tag is absent or wrong.
- Stop after publication if install smoke fails; do not retag.

## Self-Review Checklist
- Every task includes What, References, Acceptance Criteria, Guardrails, and Verification.
- Plan writes only `docs/plans/release-0.19.2.md`; production edits are deferred to execution mode.
- User request is covered: changelog update, commit, include plan files, push, and release `0.19.2`.
- Release process aligns with `docs/release.md`: verify, commit, push main, annotated tag, push tag, publish GitHub Release.
- Version files discovered by `rg` are covered: `Cargo.toml`, `Cargo.lock`, README badge, and `CHANGELOG.md`.
- Existing plan files plus this release plan are included in the commit.
- Secrets and credentials are excluded from release artifacts.
