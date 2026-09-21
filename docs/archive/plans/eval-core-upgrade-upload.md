# Plan: eval-core 0.4 upgrade + EvalForge upload wiring

## Objective
Upgrade `magi-code-evals` from `eval-core` 0.2 to latest local API shape observed in `/Users/magimetal/Dev/_third-party/eval-core` (`0.4.0`) and expose report upload to EvalForge server from single-run and matrix modes.

## Observed API findings
- Current eval crate pins `eval-core = "0.2"` in `evals/magi-code-evals/Cargo.toml`; `evals/magi-code-evals/Cargo.lock` resolves `eval-core 0.2.0`.
- Local latest `eval-core` is `0.4.0` and adds `upload` module plus `RunMeta::{upload_to, upload_from_env, upload_model, upload_cases_dir}`.
- Upload target is fixed: `https://evalforge.ai/api/projects/{project_id}/runs`.
- Upload auth uses EvalForge API key through eval-core upload API; key must never be logged or passed as CLI text.
- Upload failures warn to stderr and do not fail eval result. This preserves local report signal.
- Persistence and upload share same `RunRecord` when both configured, giving same model/timestamp dedup key.

## Documentation decisions
- PRD: skipped. Narrow internal eval harness enhancement, not shipped `magi-code` user feature.
- ADR: skipped. Uses existing `eval-core` API; no new magi-code runtime architecture or persistence model.
- RFC: skipped. One clear path: `RunMeta` upload builder already exists upstream.

## Implementation tasks

### 1. Upgrade eval-core dependency
- What: change `evals/magi-code-evals/Cargo.toml` dependency from `eval-core = "0.2"` to latest released-compatible version matching local source, expected `"0.4"`.
- Where: `evals/magi-code-evals/Cargo.toml`, `evals/magi-code-evals/Cargo.lock`.
- Why: unlock `RunMeta` upload API and new persistence/upload behavior.
- Acceptance criteria: lockfile resolves `eval-core 0.4.x`; compile pulls new transitive dependency `ureq` from eval-core, no direct new dependency in magi-code-evals.
- Guardrails: do not vendor local third-party source; do not add duplicate HTTP upload code in magi-code-evals.
- Verification: `cargo update --manifest-path evals/magi-code-evals/Cargo.toml -p eval-core`; then `cargo check --manifest-path evals/magi-code-evals/Cargo.toml`.

### 2. Add upload config to single-run path
- What: extend `RunnerConfig` with optional EvalForge project id, and apply upload to `RunMeta` before `run_suite_with_meta`.
- Where: `evals/magi-code-evals/src/runner.rs`, symbols `RunnerConfig`, `run_cases_with_agent_and_prompt`.
- Why: single eval runs can submit same record they already persist/report.
- Acceptance criteria: when project id configured, `RunMeta` includes upload target; when unset, no network upload occurs.
- Guardrails: do not make upload required; do not fail run if upload fails; rely on eval-core warn-not-fail behavior.
- Verification: add focused unit coverage that metadata construction includes upload when project id is configured and excludes upload when unset, without performing network calls.

### 3. Add upload config to matrix path
- What: extend `MatrixRunnerConfig` with optional EvalForge project id and apply upload in `matrix_run_meta`.
- Where: `evals/magi-code-evals/src/matrix.rs`, symbols `MatrixRunnerConfig`, `matrix_run_meta`.
- Why: model comparison reports are main multi-run artifact and should upload one run per successful model.
- Acceptance criteria: matrix upload uses same `label` as persisted model identity; skipped models still do not upload because no run record exists.
- Guardrails: keep skipped model behavior unchanged; do not upload partial config parse failures.
- Verification: extend synthetic matrix test with upload option disabled to prove existing behavior unchanged; add helper/unit coverage for metadata construction if practical without network.

### 4. Add CLI flags without leaking secrets
- What: add one shared opt-in project flag that applies to active mode:
  - `--upload-project-id <UUID>` for single-run mode.
  - same `--upload-project-id <UUID>` for matrix mode when `--matrix` is present.
- Where: `evals/magi-code-evals/src/main.rs`, `parse_args`, `print_help`.
- Why: user needs explicit opt-in to server submission; project id is non-secret but should still avoid noisy logging.
- Acceptance criteria: help shows upload flag and `EVALFORGE_API_KEY` requirement; unknown/missing-value behavior stays existing; no token value printed.
- Guardrails: do not read or print `/Users/magimetal/.mc/.env` contents; do not put key in CLI args; stdout remains report path summary only.
- Verification: run `cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- --help` and confirm upload flag text, no secrets.

### 5. Secret source handling
- What: prefer `EVALFORGE_API_KEY` from process environment via `RunMeta::upload_from_env(project_id)`. If user wants `/Users/magimetal/.mc/.env`, document sourcing it before run, or implement a tiny parser for only `EVALFORGE_API_KEY` from `$MC_HOME/.env` / `~/.mc/.env` without mutating process env.
- Where: primary path in `evals/magi-code-evals/src/runner.rs` and `matrix.rs`; optional helper in minimal new module only if env sourcing is required.
- Why: Rust 2024 makes process env mutation unsafe after threads; direct config values avoid global mutation and secret logging.
- Acceptance criteria: implementation never logs API key; missing key disables upload with eval-core warning; project id comes from CLI/config not secret logs.
- Guardrails: no dotenv dependency unless absolutely necessary; if parsing `.env`, accept only simple `KEY=VALUE` lines and never echo values.
- Verification: unit test missing env path leaves upload disabled and run succeeds; manual live verification uses shell `set -a; source /Users/magimetal/.mc/.env; set +a` or redacted equivalent, not committed scripts.

### 6. Update docs for eval harness usage
- What: document upload flags and env vars.
- Where: `evals/magi-code-evals/README.md`.
- Why: CLI contract changes need docs; future users need safe credential setup.
- Acceptance criteria: README includes example with placeholders only:
  - `EVALFORGE_API_KEY=sk-eval-...`
  - `--upload-project-id 00000000-0000-0000-0000-000000000000`
  - matrix equivalent.
- Guardrails: no real token, bearer header, account id, or `.env` contents in docs.
- Verification: read README diff and grep for `sk-eval-` placeholder only; no live secret strings.

### 7. Remove dead code and keep compile clean
- What: remove unused imports/fields/helpers created during wiring; avoid duplicating meta-building logic if one small helper covers runner + matrix.
- Where: touched files only.
- Why: dependency upgrade may change imports and clippy surface.
- Acceptance criteria: no unused imports; no dead helper functions; no direct upload transport code remains.
- Guardrails: do not broaden eval harness architecture or convert CLI parser to clap for this task.
- Verification: `cargo check --manifest-path evals/magi-code-evals/Cargo.toml`; targeted tests below.

## Verification plan
1. `cargo fmt --check --manifest-path evals/magi-code-evals/Cargo.toml`
2. `cargo check --manifest-path evals/magi-code-evals/Cargo.toml`
3. `cargo test --manifest-path evals/magi-code-evals/Cargo.toml runner`
4. `cargo test --manifest-path evals/magi-code-evals/Cargo.toml matrix`
5. `cargo test --manifest-path evals/magi-code-evals/Cargo.toml`
6. `cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- --help`
7. Optional live upload after code passes, with secrets kept out of logs:
   - source env locally from `/Users/magimetal/.mc/.env` without printing it
   - run a tiny synthetic or low-cost eval with `--upload-project-id <project-id>` and `--results /tmp/magi-code-eval-results-upload-smoke`
   - confirm stderr reports `uploaded run to evalforge: id=... deduped=...` and no key appears

## Risks / unknowns
- Unknown: exact variable names in `/Users/magimetal/.mc/.env`; implementation should not inspect values in logs. If project id is only stored there, read only variable names or ask user for project id.
- Risk: `eval-core 0.4.0` may not be published yet. If `cargo update` cannot resolve 0.4, use a temporary local path dependency only for validation, then decide whether to wait for publish or use git/path explicitly.
- Risk: upload tests in magi-code-evals should avoid real network. Rely on eval-core upload tests for transport; magi-code-evals tests only verify metadata/CLI plumbing.

## Ready for implementation
YES
