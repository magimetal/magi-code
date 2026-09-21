# Release v0.19.4 Execution Plan

## Objective
Prepare, verify, commit, push, tag, and publish `v0.19.4` for `magi-code` from the current `main` working tree. Include the completed custom-provider Responses endpoint mode feature, current unreleased documentation commits since `v0.19.3`, release metadata, changelog notes, and GitHub Release notes.

Planning only: this plan creation step does not update production files, run release verification, commit, tag, push, or publish.

## Evidence Baseline

- **Observed:** `docs/release.md` defines a single-channel Git-first release flow: update `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`, README version badge when needed, run `cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy -- -D warnings`, commit release metadata, create immutable annotated tag, push `main` before tag, push tag, publish GitHub Release notes from changelog.
- **Observed:** `CHANGELOG.md` uses Keep-a-Changelog-style grouped sections (`Added`, `Changed`, `Fixed`, `Documentation`) and currently has empty `[Unreleased]` followed by `0.19.3` dated `2026-05-27`.
- **Observed:** current branch is `main` tracking `origin/main`; `HEAD` equals `origin/main` at `7a6e2ee docs: fix configuration precedence formatting`.
- **Observed:** latest local release tag is `v0.19.3`; local tag list does not show `v0.19.4`; remote tag and peeled-tag lookup for `refs/tags/v0.19.4` returned no output; `gh release view v0.19.4` returned `release not found`.
- **Observed:** no `.github/` directory exists, so local Cargo verification is the discovered release gate unless GitHub workflows are added before execution.
- **Observed:** GitHub CLI is installed and authenticated for account `magimetal`; do not copy token output into artifacts.
- **Observed:** package version is `0.19.3` in `Cargo.toml`, `Cargo.lock`, and README version badge.
- **Observed:** `v0.19.3..HEAD` contains docs-only commits `28bff26 docs: restructure README quick start` and `7a6e2ee docs: fix configuration precedence formatting`; `git diff --name-only v0.19.3..HEAD` reports `README.md`.
- **Observed:** current dirty tree contains tracked changes in `README.md`, `config/example.settings.json`, `docs/adr/README.md`, `docs/features/configuration.md`, `docs/features/provider-authentication.md`, `docs/prd/README.md`, `src/agent_runner.rs`, `src/config/custom_provider_config.rs`, `src/config/mod.rs`, `src/model_catalog.rs`, `src/providers/mod.rs`, `src/providers/openai.rs`, `src/providers/request.rs`, and `src/tui/mod.rs`.
- **Observed:** current untracked release/feature artifacts are `docs/adr/0031-custom-provider-endpoint-selection-config.md`, `docs/plans/custom-provider-endpoint-mode-plan.md`, `docs/prd/0051-configurable-custom-provider-endpoint-mode.md`, and `src/providers/AGENTS_CUSTOM.MD`; this plan adds `docs/plans/release-v0.19.4-plan.md`.
- **Observed:** PRD-0051 is Completed and ADR-0031 is Accepted for provider-local `custom_providers.<id>.use_responses_endpoint`; omitted/false keeps `{base_url}/chat/completions`, true uses `{base_url}/responses`, custom-provider model discovery stays `{base_url}/models`, and `openai-codex` remains unaffected.
- **Inferred:** `docs/release.md` says config additions normally fit a minor release; user explicitly requested `v0.19.4`. Treat `v0.19.4` as release-owner-selected version. Stop before metadata edits if maintainer wants strict policy and a `v0.20.0` re-plan instead.

## Non-Goals

- Do not publish to crates.io or any package registry.
- Do not add release automation, another binary target, another release channel, or a mutable `latest` tag.
- Do not move, delete, overwrite, or retag any published release tag.
- Do not change production behavior during release execution unless verification exposes a release-blocking defect; if that happens, switch to implementation/fix work before resuming release.
- Do not expose provider credentials, GitHub tokens, SSH material, auth files, bearer headers, account IDs, env var values, or local credential paths in changelog, commits, logs, release notes, or plan artifacts.
- Do not describe `mc` as an in-repo binary; shipped binary remains `magi-code`.

## Task 1 — Preflight release state

### What
Confirm branch alignment, tag/release availability, release tooling, version-policy acceptance, and expected dirty tree before editing release metadata.

### References
- `docs/release.md`
- `CHANGELOG.md`
- `Cargo.toml`
- `Cargo.lock`
- `README.md`
- `docs/prd/0051-configurable-custom-provider-endpoint-mode.md`
- `docs/adr/0031-custom-provider-endpoint-selection-config.md`
- Git state for `main`, `origin/main`, `v0.19.3`, and `v0.19.4`

### Acceptance Criteria
- Current branch is `main` and tracks `origin/main`.
- `HEAD` equals `origin/main` before release metadata edits.
- Local `v0.19.4` tag is absent, and remote lookup for both `refs/tags/v0.19.4` and peeled `refs/tags/v0.19.4^{}` returns no output.
- GitHub Release `v0.19.4` is absent.
- GitHub CLI auth is available for release publication; token values are not copied.
- Dirty tracked files and untracked files match the release payload listed in Evidence Baseline plus this plan file after creation.
- Release owner accepts `v0.19.4` despite `docs/release.md` minor-release guidance for config additions, or execution stops for a version re-plan.

### Guardrails
- Stop if branch is not `main`.
- Stop if `main` diverged from `origin/main`; resolve merge/rebase policy explicitly before release work.
- Stop if `v0.19.4` exists locally, remotely, or as a GitHub Release; never retag.
- Stop if unexpected dirty files appear; do not use `git add .`.
- No destructive Git commands: no `reset --hard`, `clean`, force push, tag delete, or retag.

### Verification
```bash
git fetch --tags origin
git status -sb
git status --short
git branch -vv
git rev-parse HEAD origin/main
git tag --list 'v0.19.4'
git ls-remote --tags origin 'refs/tags/v0.19.4' 'refs/tags/v0.19.4^{}'
gh release view v0.19.4 --json tagName,name,isPrerelease,isDraft,url 2>&1 || true
gh auth status
if [ -d .github/workflows ]; then find .github/workflows -maxdepth 1 -type f -print | sort; else echo "No .github/workflows configured"; fi
```

## Task 2 — Review release payload and changelog source material

### What
Review current source/docs changes and post-`v0.19.3` commits so changelog and release notes describe shipped behavior only.

### References
- `v0.19.3..HEAD`
- `README.md`
- `config/example.settings.json`
- `docs/adr/README.md`
- `docs/adr/0031-custom-provider-endpoint-selection-config.md`
- `docs/features/configuration.md`
- `docs/features/provider-authentication.md`
- `docs/prd/README.md`
- `docs/prd/0051-configurable-custom-provider-endpoint-mode.md`
- `docs/plans/custom-provider-endpoint-mode-plan.md`
- `docs/plans/release-v0.19.4-plan.md`
- `src/agent_runner.rs`
- `src/config/custom_provider_config.rs`
- `src/config/mod.rs`
- `src/model_catalog.rs`
- `src/providers/AGENTS_CUSTOM.MD`
- `src/providers/mod.rs`
- `src/providers/openai.rs`
- `src/providers/request.rs`
- `src/tui/mod.rs`

### Acceptance Criteria
- Reviewed diff confirms optional non-secret `use_responses_endpoint: bool` defaults missing/false to Chat Completions.
- Reviewed diff confirms `true` custom providers target `{base_url}/responses` with Responses request body and streaming parser coverage.
- Reviewed diff confirms `openai-codex` request/auth behavior is unchanged by custom-provider endpoint mode.
- Reviewed diff confirms custom-provider model catalog discovery remains `{base_url}/models` and catalog cache identity ignores endpoint mode.
- Reviewed diff confirms docs/examples document `/v1` API-root rule, no endpoint URLs in `base_url`, no auto-detection, no-secret setting, `/login custom-provider` limitation, and `openai-codex` boundary.
- Reviewed diff confirms PRD/ADR index rows match PRD-0051 Completed and ADR-0031 Accepted status.
- Reviewed diff confirms `src/providers/AGENTS_CUSTOM.MD` contains guidance aligned with feature and generated `src/providers/AGENTS.md` remains untouched unless a generator workflow is explicitly run.
- Reviewed `v0.19.3..HEAD` docs commits are represented in changelog Documentation notes.
- No secret-like values are present in new docs, tests, plans, or release notes.

### Guardrails
- Do not broaden release scope during review.
- Do not include plan-only implementation details as user-visible product behavior.
- Do not include local auth output, masked token fragments, or env var values in changelog/release notes.
- If source/docs do not match PRD-0051/ADR-0031, stop release and fix in code execution mode before continuing.

### Verification
```bash
git log --oneline --decorate v0.19.3..HEAD
git diff --name-status v0.19.3..HEAD
git diff --stat
git diff -- README.md config/example.settings.json docs/adr/README.md docs/features/configuration.md docs/features/provider-authentication.md docs/prd/README.md src/agent_runner.rs src/config/custom_provider_config.rs src/config/mod.rs src/model_catalog.rs src/providers/mod.rs src/providers/openai.rs src/providers/request.rs src/tui/mod.rs
sed -n '1,220p' docs/adr/0031-custom-provider-endpoint-selection-config.md docs/prd/0051-configurable-custom-provider-endpoint-mode.md docs/plans/custom-provider-endpoint-mode-plan.md docs/plans/release-v0.19.4-plan.md src/providers/AGENTS_CUSTOM.MD
rg -n 'use_responses_endpoint|chat/completions|/responses|/models|openai-codex|base_url|models_dev_provider' README.md config/example.settings.json docs src
git diff -U0 -- README.md config/example.settings.json docs/adr/README.md docs/features/configuration.md docs/features/provider-authentication.md docs/prd/README.md src/agent_runner.rs src/config/custom_provider_config.rs src/config/mod.rs src/model_catalog.rs src/providers/mod.rs src/providers/openai.rs src/providers/request.rs src/tui/mod.rs | rg -n 'gh''o_|sk-[A-Za-z0-9]|Bearer [A-Za-z0-9._-]+|"authorization"\s*:|"token"\s*:|"accountId"\s*:' || true
rg -n 'gh''o_|sk-[A-Za-z0-9]|Bearer [A-Za-z0-9._-]+|"authorization"\s*:|"token"\s*:|"accountId"\s*:' docs/adr/0031-custom-provider-endpoint-selection-config.md docs/prd/0051-configurable-custom-provider-endpoint-mode.md docs/plans/custom-provider-endpoint-mode-plan.md docs/plans/release-v0.19.4-plan.md src/providers/AGENTS_CUSTOM.MD || true
```

## Task 3 — Update release metadata for v0.19.4

### What
Bump version metadata and create the `0.19.4` changelog section from reviewed release payload.

### References
- `Cargo.toml`
- `Cargo.lock`
- `CHANGELOG.md`
- `README.md`
- `docs/release.md`

### Acceptance Criteria
- `Cargo.toml` package version is `0.19.4`.
- `Cargo.lock` `magi-code` package version is `0.19.4` after Cargo metadata refresh.
- README version badge alt text and badge URL use `0.19.4`.
- `CHANGELOG.md` contains `## [0.19.4] - 2026-05-29` immediately below `[Unreleased]`.
- `[Unreleased]` remains present and empty for future work.
- Changelog section describes only shipped changes, with content equivalent to:
  - `Added`: Provider-local `custom_providers.<id>.use_responses_endpoint` so custom OpenAI-compatible providers can opt into `{base_url}/responses`; omitted/false providers continue using `{base_url}/chat/completions`.
  - `Documentation`: Documented endpoint-mode placement, `/v1` API-root rule, unchanged `{base_url}/models` discovery, no auto-detection, `openai-codex` separation, PRD-0051/ADR-0031 status, example settings, and README quick-start/configuration documentation refreshes since `v0.19.3`.
- `docs/release.md` remains unchanged unless execution finds stale release-process text.

### Guardrails
- Do not rewrite historical changelog entries.
- Do not invent behavior beyond current diff.
- Preserve changelog grouping convention.
- Do not include local environment, credential, or GitHub auth details.
- If strict release policy is enforced, stop here and re-plan `v0.20.0` instead of editing `0.19.4` metadata.

### Verification
```bash
cargo metadata --format-version=1 >/dev/null
rg -n '^version = "0\.19\.4"|^name = "magi-code"' Cargo.toml Cargo.lock
rg -n '^## \[Unreleased\]|^## \[0\.19\.4\] - 2026-05-29|^## \[0\.19\.3\]' CHANGELOG.md
rg -n '0\.19\.3|0\.19\.4|v0\.19\.4|version-' README.md CHANGELOG.md Cargo.toml Cargo.lock docs/release.md
```

## Task 4 — Run focused feature verification

### What
Run targeted tests proving config parsing/defaults, provider endpoint selection, Responses request/stream behavior, auth boundary, failed-body redaction, and model catalog stability.

### References
- `src/config/custom_provider_config.rs`
- `src/config/mod.rs`
- `src/agent_runner.rs`
- `src/model_catalog.rs`
- `src/providers/mod.rs`
- `src/providers/openai.rs`
- `src/providers/request.rs`

### Acceptance Criteria
- Missing `use_responses_endpoint` defaults to `false`; explicit false remains Chat Completions; explicit true is accepted; non-boolean values fail parsing.
- Runtime provider construction passes selected custom-provider endpoint mode.
- Chat mode builds `{base_url}/chat/completions` with `messages`; Responses mode builds `{base_url}/responses` with `input`, `store: false`, streaming enabled, tool settings, and supported reasoning shape.
- Custom-provider Responses auth uses only configured custom-provider bearer key and does not add Codex headers.
- Custom-provider Responses failed-body diagnostics include endpoint/status context and redact secrets.
- Responses-mode parser emits text, tool-call, usage, and done events without duplicate final text.
- Model catalog requests still target `{base_url}/models`; catalog cache identity ignores endpoint mode.

### Guardrails
- Use tests only; no live provider calls or credential-dependent smoke tests.
- Do not print env var values, auth files, request headers containing real credentials, or cached user catalog content.
- If targeted tests fail, stop release and fix in code execution mode before continuing.

### Verification
```bash
cargo test custom_provider_optional_auth_serde_compatibility
cargo test custom_provider_from_config_uses_selected_endpoint_mode
cargo test request_construction_selects_custom_chat_or_responses_endpoint_mode
cargo test custom_responses_headers_stay_custom_provider_only
cargo test custom_responses_catalog_request_still_targets_models
cargo test custom_responses_body_preserves_tool_continuation_and_reasoning_shape
cargo test custom_responses_failure_diagnostic_redacts_secrets
cargo test responses_endpoint_provider_streams
cargo test model_catalog_cache_ignores_custom_provider_endpoint_mode
cargo test model_catalog
```

## Task 5 — Run release verification gate

### What
Run standard local release verification required by `docs/release.md` against the final release candidate tree.

### References
- `docs/release.md`
- `Cargo.toml`
- `Cargo.lock`
- `src/`
- `tests/`
- `README.md`
- `config/example.settings.json`
- `docs/`

### Acceptance Criteria
- Formatting check passes.
- Build/type check passes.
- Full test suite passes.
- Clippy passes with warnings denied.
- Any failure is fixed in a scoped follow-up change before commit, or release stops with exact non-secret failure output.

### Guardrails
- Do not skip full release verification because targeted tests passed.
- Do not suppress, hide, or weaken compiler/test/lint failures.
- Do not broaden fixes into unrelated refactors.
- If verification modifies `Cargo.lock`, re-run metadata/readback checks and include lockfile in commit.

### Verification
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

## Task 6 — Stage and commit scoped release payload

### What
Stage only reviewed feature files, documentation/governance artifacts, release metadata, and this plan, then create the release commit.

### References
- `Cargo.toml`
- `Cargo.lock`
- `CHANGELOG.md`
- `README.md`
- `config/example.settings.json`
- `docs/adr/README.md`
- `docs/adr/0031-custom-provider-endpoint-selection-config.md`
- `docs/features/configuration.md`
- `docs/features/provider-authentication.md`
- `docs/prd/README.md`
- `docs/prd/0051-configurable-custom-provider-endpoint-mode.md`
- `docs/plans/custom-provider-endpoint-mode-plan.md`
- `docs/plans/release-v0.19.4-plan.md`
- `src/agent_runner.rs`
- `src/config/custom_provider_config.rs`
- `src/config/mod.rs`
- `src/model_catalog.rs`
- `src/providers/AGENTS_CUSTOM.MD`
- `src/providers/mod.rs`
- `src/providers/openai.rs`
- `src/providers/request.rs`
- `src/tui/mod.rs`

### Acceptance Criteria
- `git diff --check` passes.
- Staged file list matches release payload exactly:
  - `Cargo.toml`
  - `Cargo.lock`
  - `CHANGELOG.md`
  - `README.md`
  - `config/example.settings.json`
  - `docs/adr/README.md`
  - `docs/adr/0031-custom-provider-endpoint-selection-config.md`
  - `docs/features/configuration.md`
  - `docs/features/provider-authentication.md`
  - `docs/prd/README.md`
  - `docs/prd/0051-configurable-custom-provider-endpoint-mode.md`
  - `docs/plans/custom-provider-endpoint-mode-plan.md`
  - `docs/plans/release-v0.19.4-plan.md`
  - `src/agent_runner.rs`
  - `src/config/custom_provider_config.rs`
  - `src/config/mod.rs`
  - `src/model_catalog.rs`
  - `src/providers/AGENTS_CUSTOM.MD`
  - `src/providers/mod.rs`
  - `src/providers/openai.rs`
  - `src/providers/request.rs`
  - `src/tui/mod.rs`
  - `docs/release.md` only if intentionally changed
- Cached staged diff secret scan returns no matches, or any potential false positive is inspected and resolved before commit.
- No local config, credentials, build outputs, sessions, auth files, target scratch notes, or token-bearing logs are staged.
- Commit message matches recent release style: `release: v0.19.4`.
- Working tree is clean after commit, ignoring only later untracked `target/release-notes-v0.19.4.md` scratch file.

### Guardrails
- Do not use `git add .`.
- Do not create an empty commit.
- Do not commit `.env`, `~/.mc` artifacts, `target/`, session JSONL, auth stores, cache files, or credential output.
- Stop if staged file list differs from acceptance criteria.

### Verification
```bash
git status --short
git diff --stat
git diff --check
git add -- Cargo.toml Cargo.lock CHANGELOG.md README.md config/example.settings.json docs/adr/README.md docs/adr/0031-custom-provider-endpoint-selection-config.md docs/features/configuration.md docs/features/provider-authentication.md docs/prd/README.md docs/prd/0051-configurable-custom-provider-endpoint-mode.md docs/plans/custom-provider-endpoint-mode-plan.md docs/plans/release-v0.19.4-plan.md src/agent_runner.rs src/config/custom_provider_config.rs src/config/mod.rs src/model_catalog.rs src/providers/AGENTS_CUSTOM.MD src/providers/mod.rs src/providers/openai.rs src/providers/request.rs src/tui/mod.rs
# If Task 3 intentionally changed release docs, also stage:
# git add -- docs/release.md
git diff --cached --stat
git diff --cached --name-only
if git diff --cached -U0 | rg -n 'gh''o_|sk-[A-Za-z0-9]|Bearer [A-Za-z0-9._-]+|"authorization"\s*:|"token"\s*:|"accountId"\s*:'; then
  echo "Potential secret-like staged content detected; stop before commit"
  exit 1
else
  echo "No secret-like staged content detected"
fi
git commit -m "release: v0.19.4"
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
- `.github/workflows/` if added before execution

### Acceptance Criteria
- `git push origin main` succeeds.
- `origin/main` points to release commit.
- Remote branch lookup with `git ls-remote --heads origin main` resolves to the release commit before tagging.
- If workflows appear before execution, latest relevant CI runs for the release commit are checked and must pass or release stops.
- Working tree remains clean except optional later release-note scratch.

### Guardrails
- Never use `--force` or `--force-with-lease`.
- Stop on push rejection and report exact non-secret failure.
- Do not create or push tag until `main` push succeeds.

### Verification
```bash
git push origin main
git fetch origin main
git rev-parse HEAD origin/main
test "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)"
git ls-remote --heads origin main
test "$(git rev-parse HEAD)" = "$(git ls-remote --heads origin main | awk '{print $1}')"
git status -sb
if [ -d .github/workflows ]; then
  gh run list --branch main --limit 5 --json databaseId,status,conclusion,workflowName,headSha
else
  echo "No .github/workflows configured; local cargo verification is release gate"
fi
```

## Task 8 — Create and push immutable annotated tag

### What
Create annotated tag `v0.19.4` from the clean pushed release commit, then push that tag.

### References
- `docs/release.md`
- `CHANGELOG.md`
- Release commit from Task 6
- Remote `origin`

### Acceptance Criteria
- Working tree is clean before tagging.
- Local `v0.19.4` is absent, and remote lookup for both `refs/tags/v0.19.4` and peeled `refs/tags/v0.19.4^{}` returns no output immediately before creation.
- `v0.19.4` is annotated with message `magi-code v0.19.4`.
- Local tag object is annotated (`git cat-file -t v0.19.4` returns `tag`).
- Local peeled tag target (`v0.19.4^{}`) equals the release commit.
- `git push origin v0.19.4` succeeds.
- Remote tag ref exists after push, peeled ref exists, and peeled target equals the release commit.

### Guardrails
- Never move, delete, overwrite, or retag existing published tags.
- Do not tag dirty tree.
- Do not push tag before release commit is on `origin/main` and remote branch lookup confirms `origin/main` resolves to the release commit.
- Stop if local or remote `v0.19.4` exists before creation.

### Verification
```bash
RELEASE_COMMIT="$(git rev-parse HEAD)"
git status --short
git tag --list 'v0.19.4'
REMOTE_PRECHECK="$(git ls-remote --tags origin 'refs/tags/v0.19.4' 'refs/tags/v0.19.4^{}')"
test -z "$REMOTE_PRECHECK"
git ls-remote --heads origin main
test "$RELEASE_COMMIT" = "$(git ls-remote --heads origin main | awk '{print $1}')"
git tag -a v0.19.4 -m "magi-code v0.19.4"
test "$(git cat-file -t v0.19.4)" = "tag"
test "$(git rev-parse v0.19.4^{})" = "$RELEASE_COMMIT"
git show --no-patch --decorate v0.19.4
git push origin v0.19.4
REMOTE_TAG_REFS="$(git ls-remote --tags origin 'refs/tags/v0.19.4' 'refs/tags/v0.19.4^{}')"
printf '%s\n' "$REMOTE_TAG_REFS"
test "$(printf '%s\n' "$REMOTE_TAG_REFS" | awk '$2=="refs/tags/v0.19.4^{}"{print $1}')" = "$RELEASE_COMMIT"
```

## Task 9 — Publish GitHub Release notes

### What
Publish GitHub Release `v0.19.4` using notes derived from `CHANGELOG.md` `0.19.4` section.

### References
- `CHANGELOG.md`
- `docs/release.md`
- GitHub tag `v0.19.4`
- Temporary notes file `target/release-notes-v0.19.4.md`

### Acceptance Criteria
- Release notes match `CHANGELOG.md` `0.19.4` body.
- Release title is `magi-code v0.19.4`.
- Release targets pre-existing remote tag `v0.19.4`; `gh release create` uses `--verify-tag` so GitHub CLI must not create or infer a missing tag.
- Remote peeled tag target equals the release commit before release creation.
- Release is not marked prerelease.
- Published release is visible through `gh release view`.

### Guardrails
- Do not commit `target/release-notes-v0.19.4.md`.
- Do not include token material, auth output, local credential paths, provider secrets, or masked token fragments in notes.
- Stop if remote tag is missing or verified peeled target does not equal the release commit.
- If `gh release create` fails because of auth/network after tag push, do not move tag; fix auth/network and retry release creation for same immutable tag.

### Verification
```bash
mkdir -p target
python3 - <<'PY' > target/release-notes-v0.19.4.md
from pathlib import Path
text = Path('CHANGELOG.md').read_text()
heading = '## [0.19.4]'
start = text.index(heading)
body_start = text.index('\n', start) + 1
end = text.index('\n## [0.19.3]', body_start)
print(text[body_start:end].strip())
PY
cat target/release-notes-v0.19.4.md
RELEASE_COMMIT="$(git rev-parse HEAD)"
REMOTE_TAG_TARGET="$(git ls-remote --tags origin 'refs/tags/v0.19.4^{}' | awk '{print $1}')"
test "$REMOTE_TAG_TARGET" = "$RELEASE_COMMIT"
gh release create v0.19.4 --verify-tag --title "magi-code v0.19.4" --notes-file target/release-notes-v0.19.4.md
gh release view v0.19.4 --json tagName,name,isPrerelease,isDraft,url
```

## Task 10 — Post-release sanity checks

### What
Confirm repo, tag, GitHub Release, and install/update path are coherent after publication.

### References
- `docs/release.md`
- GitHub Release `v0.19.4`
- Tag `v0.19.4`
- `magi-code` release install command

### Acceptance Criteria
- `gh release view v0.19.4` shows non-draft, non-prerelease release for tag `v0.19.4`.
- Remote tag exists.
- Local repo is clean except optional untracked `target/release-notes-v0.19.4.md` scratch file.
- Optional isolated install smoke passes, or is explicitly skipped with reason.

### Guardrails
- Do not use provider credentials or live assistant calls for release sanity.
- Do not paste SSH/GitHub credential output.
- Use temporary Cargo home for install smoke to avoid replacing operator's normal binary.
- If install smoke fails after publication, do not move tag; use a follow-up patch release if needed.

### Verification
```bash
gh release view v0.19.4 --json tagName,name,isPrerelease,isDraft,url
git ls-remote --tags origin 'refs/tags/v0.19.4'
git status -sb
TMP_CARGO_HOME="$(mktemp -d)"
CARGO_HOME="$TMP_CARGO_HOME" cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag v0.19.4 --locked
"$TMP_CARGO_HOME/bin/magi-code" --help
trash "$TMP_CARGO_HOME"
```

## Stop Points

- Stop before metadata edits if branch is not `main`, `main` diverged from `origin/main`, `v0.19.4` exists, GitHub Release `v0.19.4` exists, dirty files differ from expected release scope, or maintainer rejects patch-version override.
- Stop before commit if changelog cannot be grounded in current diff, docs/source disagree with PRD-0051/ADR-0031, or verification fails.
- Stop before push if staged files include secrets, build outputs, sessions, target scratch files, or unrelated changes.
- Stop before tag if `git push origin main` fails or `origin/main` does not point to the release commit.
- Stop before GitHub Release publication if remote tag is absent or its verified peeled target does not equal the release commit.
- Stop after publication if install smoke fails; do not retag.

## Rollback / Recovery Boundaries

- Before commit: restore release metadata edits normally or keep them unstaged; no remote impact.
- After local commit but before push: amend or create a follow-up local commit as needed; no remote impact.
- After `git push origin main` but before tag: fix with a new commit on `main`; do not rewrite published branch history.
- After local tag but before tag push: do not push if wrong; stop and request explicit handling for the local-only tag.
- After tag push: tag is immutable. Do not delete, move, or replace it. Publish missing GitHub Release notes for same tag if needed, or ship a follow-up release.
- After GitHub Release publication: fix defects with a new patch release; do not mutate tag history.

## Self-Review Checklist

- Every task includes What, References, Acceptance Criteria, Guardrails, and Verification.
- Plan writes only `docs/plans/release-v0.19.4-plan.md`; production changes are deferred to execution mode.
- User request is covered: changelog update, commit, push, tag, and GitHub Release for `v0.19.4`.
- Release process aligns with `docs/release.md`: verify, commit, push main before tag, verify remote branch, annotated tag, remote tag precheck, peeled tag verification, push tag, publish GitHub Release notes with `gh release create --verify-tag`.
- Version files discovered by inspection are covered: `Cargo.toml`, `Cargo.lock`, README badge, and `CHANGELOG.md`.
- Current feature files, governance artifacts, custom provider guidance, and this plan are included in scoped staging.
- Secrets and credentials are excluded from release artifacts, including a cached staged diff scan before commit.
