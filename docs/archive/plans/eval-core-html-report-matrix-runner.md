# Eval-Core HTML Report Matrix Runner Implementation Plan

## Objective

Wire eval-core 0.2 HTML/JSON persistence into `evals/magi-code-evals` matrix and single runners, while preserving existing text reports, fixing stale Foundry matrix config, and documenting safe live-run steps for `openai-codex/gpt-5.5` plus `foundry/Qwen3.6-35B-A3B-FP8`.

## Evidence Read

- Observed: `evals/magi-code-evals/src/matrix.rs` currently calls `run_suite_with_meta` once per tool dir per model and never calls `RunMeta::persist_to`.
- Observed: `MatrixRunnerConfig` only has `config_path`, `cases_root`, `report_path`, `temperature`.
- Observed: `evals/magi-code-evals/src/main.rs` supports `--matrix`, `--matrix-config`, `--matrix-cases`, `--matrix-report`; no `--matrix-results` or `--results` flag exists.
- Observed: `evals/magi-code-evals/src/runner.rs` single runner also calls bare `RunMeta::new(...)` and writes only text report.
- Observed: `evals/magi-code-evals/matrix.toml` uses stale Foundry `base_url = "http://localhost:8080/v1"` and `model = "qwen/qwen35b"`.
- Observed: `matrix.rs` tests use synthetic agents through `run_matrix_with_agent_factory`; text report assertions expect per-tool model comparison output.
- Inferred from provided recon: eval-core `RunMeta::persist_to(results_dir, model)` writes one JSON `RunRecord` and regenerates offline `report.html` after each `run_suite_with_meta` call.

## Scope

In scope:

- `evals/magi-code-evals/src/matrix.rs`
- `evals/magi-code-evals/src/main.rs`
- `evals/magi-code-evals/src/runner.rs`
- `evals/magi-code-evals/matrix.toml`
- Existing tests under `evals/magi-code-evals/src/matrix.rs` and `evals/magi-code-evals/tests/**`

Out of scope:

- No changes to `/Users/magimetal/Dev/_third-party/eval-core`.
- No provider/auth behavior changes in main `src/providers/**`.
- No new eval case semantics.
- No changes to Codex OAuth storage or Foundry env-var support; live run uses runtime env mapping.

## Assumptions To Verify

- Case names are unique across all tool dirs. Needed because text `MatrixReport` rebuild maps `CaseOutcome.name -> tool_name` after combined suite run.
- `load_eval_cases(dir)` preserves enough case name data in loaded cases for lookup before flattening.
- `RunMeta::persist_to(..., label)` should use `model.report_label()` so HTML rows match existing text labels (`openai-codex/gpt-5.5`, `foundry/Qwen3.6-35B-A3B-FP8`).
- Tests can use temp dirs for `results_dir` to avoid writing repo-local report artifacts.

## Implementation Tasks

### Task 1 — Add results directories to runner configs

**What**

Add optional results directory fields:

- `MatrixRunnerConfig { results_dir: Option<PathBuf>, ... }`
- `RunnerConfig { results_dir: Option<PathBuf>, ... }`

Keep `new(...)` constructors compatible by setting `results_dir: None`. Add builder-style helpers if useful, e.g. `with_results_dir(...)`, or set fields directly where tests already construct configs.

**Where**

- `evals/magi-code-evals/src/matrix.rs`
- `evals/magi-code-evals/src/runner.rs`

**Why**

`persist_to` needs user-selectable output dir without breaking existing callers/tests that only want text reports.

**Acceptance criteria**

- Existing `MatrixRunnerConfig::new(...)` and `RunnerConfig::new(...)` call sites compile.
- New config fields are available to CLI parsing and tests.
- Default behavior without results flag remains text-report-only.

**Guardrails**

- Do not make persistence mandatory in tests that do not need it.
- Do not change existing text report default paths.
- Do not add global env/config lookup for results dirs.

**Verification**

```bash
cargo test --manifest-path evals/magi-code-evals/Cargo.toml matrix::tests::report_cell_formatting_is_deterministic
cargo check --manifest-path evals/magi-code-evals/Cargo.toml
```

### Task 2 — Add CLI flags `--matrix-results DIR` and `--results DIR`

**What**

Extend manual CLI parser:

- Add `matrix_results: Option<PathBuf>` local in `parse_args()`.
- Add `results: Option<PathBuf>` local for single runner.
- Parse:
  - `--matrix-results <DIR>` for matrix HTML/JSON output.
  - `--results <DIR>` for single-run HTML/JSON output.
- Thread values into config structs.
- Update `print_help()` with both flags.
- Keep `--matrix-report` and `--report` for text files.

**Where**

- `evals/magi-code-evals/src/main.rs`

**Why**

Users need explicit dirs for eval-core `*.json` RunRecords and generated `report.html`, separate from text report paths.

**Acceptance criteria**

- `magi-code-evals --matrix --matrix-results /tmp/eval-results` parses and runs.
- `magi-code-evals --results /tmp/eval-results --cases ...` parses and runs single suite.
- Help text documents both flags and distinguishes HTML/JSON results from text reports.
- Missing value errors use existing `next_value` path.

**Guardrails**

- Do not rename existing flags.
- Do not make single-run `--results` imply matrix mode.
- Do not create custom argument parser dependency.

**Verification**

```bash
cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- --help
cargo check --manifest-path evals/magi-code-evals/Cargo.toml
```

Implementation should also add CLI parse/unit coverage if existing test topology allows invoking parser paths without spawning live providers. Do not run real matrix providers in this task; live command belongs to Task 8 after local verification.

### Task 3 — Restructure matrix runner to one combined eval-core run per model

**What**

Change `run_matrix_with_agent_factory` flow:

1. Discover ordered `tools` from `case_dirs` as today.
2. Before model loop, load all cases once by dir:
   - For each `dir`, call `load_eval_cases(dir)?`.
   - Derive `tool = suite_name(dir)`.
   - Build `case_name_to_tool: HashMap<String, String>`.
   - Push all cases into one `Vec<MagiCodeEvalCase>` preserving tool-dir order.
3. Fail early on duplicate case names with a new `MatrixError` variant, e.g. `DuplicateCaseName { name, first_tool, second_tool }`.
4. For each model, create one agent and call `run_suite_with_meta(&agent, &combined_cases, meta)` exactly once.
5. If `config.results_dir` is `Some(dir)`, build meta as:
   - `RunMeta::new(config.temperature, label.clone(), "system prompt omitted from magi-code-evals matrix report")`
   - `.persist_to(dir, label.clone())`
6. Rebuild per-tool `ToolScore` from `report.outcomes`:
   - Initialize ordered per-tool totals/pass counts for all tools.
   - For each `CaseOutcome`, look up `outcome.name` in `case_name_to_tool`.
   - Increment total and passed for that tool.
7. Preserve skipped model behavior when `agent_for(model)` fails.

**Where**

- `evals/magi-code-evals/src/matrix.rs`
- Likely imports: `std::collections::HashMap` or `BTreeMap` plus `crate::cases::MagiCodeEvalCase` if type annotation needed.

**Why**

eval-core HTML collapses to latest per model. Current per-tool loop would persist 11 RunRecords per model and default HTML would show only final tool. One combined run per model yields exactly one complete RunRecord per model, so HTML heatmap contains all 44 cases for each model.

**Acceptance criteria**

- With 11 tool dirs and 2 models, persistence writes 2 RunRecords total for matrix run, not 22.
- Generated `report.html` has two model rows and all case columns.
- Existing `MatrixReport` text table still has model × tool columns and correct totals.
- Duplicate case names fail before running agents.
- Skipped model still renders `SKIPPED` in text report and does not block other models.

**Guardrails**

- Do not call `run_suite_with_meta` inside per-tool loop.
- Do not infer tool from case-name prefixes; use explicit lookup built from load path.
- Do not sort outcomes; preserve report semantics and use ordered `tools` list for display.
- Do not persist when `results_dir` is `None`.

**Verification**

```bash
cargo test --manifest-path evals/magi-code-evals/Cargo.toml matrix::tests::mocked_matrix_run_generates_per_tool_comparison_report
cargo test --manifest-path evals/magi-code-evals/Cargo.toml matrix::tests::model_totals_sum_tool_scores
```

### Task 4 — Add matrix tests for combined persistence and uniqueness

**What**

Update/add tests in `matrix.rs`:

- Update `mocked_matrix_run_generates_per_tool_comparison_report` expected Foundry label to `foundry/Qwen3.6-35B-A3B-FP8` after config/model fixture change.
- Add test using temp `results_dir` proving combined matrix persistence writes one HTML report and one JSON record per successful model. Count `*.json` in temp dir and assert `report.html` exists.
- Add duplicate-case-name test with temp case dirs using minimal RON fixtures, or extract a pure helper `load_combined_cases_by_tool` and unit-test duplicate detection if writing valid cases is cumbersome.
- Add/adjust test proving synthetic agent run count equals one per successful model, not one per tool. Use `Arc<AtomicUsize>` or `Mutex<Vec<String>>` inside synthetic agent if needed.
- Update `parses_matrix_toml_with_base_url` fixture to verified Foundry base URL/model and expected label.

**Where**

- `evals/magi-code-evals/src/matrix.rs` test module

**Why**

Tests must lock the critical invariant: one RunRecord per model and preserved text table output.

**Acceptance criteria**

- Tests fail on old per-tool-loop implementation.
- Tests pass with combined run implementation.
- Test fixtures do not require live credentials or network.
- Temp dirs isolate generated `report.html` and JSON artifacts.

**Guardrails**

- Do not make normal unit tests depend on `OPENAI_API_KEY`, `FOUNDRY_API_KEY`, Codex OAuth, or network.
- Do not assert exact eval-core JSON filename if generated names are timestamp/hash based; count files and inspect parsed `model` only if stable.
- Do not make tests order-dependent beyond existing `MATRIX_RUN_LOCK` need for shared eval reporter output.

**Verification**

```bash
cargo test --manifest-path evals/magi-code-evals/Cargo.toml matrix::tests -- --test-threads=1
```

### Task 5 — Wire single runner `RunMeta::persist_to` with `--results`

**What**

In `run_cases_with_agent`, build `RunMeta` exactly as today, then conditionally chain `.persist_to(results_dir, label)` when `config.results_dir` is set. Use same label as `backend`: `format!("{}/{}", config.provider, config.model)`.

Add a targeted temp-dir persistence test for the single runner:

- Construct `RunnerConfig::new(...)` with synthetic agent and set `results_dir`.
- Call `run_cases_with_agent` on a small loaded case suite.
- Assert text report still exists.
- Assert exactly one `*.json` RunRecord exists in `results_dir`.
- Assert `results_dir/report.html` exists.

**Where**

- `evals/magi-code-evals/src/runner.rs`
- `evals/magi-code-evals/src/main.rs`
- Tests under `evals/magi-code-evals/tests/read_cases.rs`, `bash_cases.rs`, `web_search_cases.rs` if constructor assertions need update.

**Why**

Single-run users should get same eval-core offline HTML/JSON artifacts when they request results dir.

**Acceptance criteria**

- Without `--results`, single runner behavior remains text-report-only.
- With `--results DIR`, single runner writes JSON RunRecord and `report.html` to `DIR`.
- Existing integration tests using `RunnerConfig::new(...)` still pass.
- New single-run persistence test fails on old implementation and passes only when `RunMeta::persist_to` is wired.

**Guardrails**

- Do not change `RunnerSummary` unless needed; summary can continue reporting text report path/pass/total only.
- Do not persist system prompt content beyond existing placeholder string.
- Do not alter agent/provider selection.

**Verification**

```bash
cargo test --manifest-path evals/magi-code-evals/Cargo.toml --test read_cases
cargo test --manifest-path evals/magi-code-evals/Cargo.toml --test bash_cases
cargo test --manifest-path evals/magi-code-evals/Cargo.toml --test web_search_cases
cargo test --manifest-path evals/magi-code-evals/Cargo.toml runner_persists_results_when_configured
```

If the single-run persistence test lives inside an existing integration test file instead of a `runner_*` named test, run that exact test name.

### Task 6 — Fix Foundry matrix config

**What**

Update `evals/magi-code-evals/matrix.toml` to:

```toml
[[models]]
provider = "openai-codex"
model = "gpt-5.5"

[[models]]
provider = "openai-compatible"
model = "Qwen/Qwen3.6-35B-A3B-FP8"
base_url = "https://foundry.teragontechnologies.com/api/v1"
```

Update tests using old `qwen/qwen35b` and `http://localhost:8080/v1` fixtures.

**Where**

- `evals/magi-code-evals/matrix.toml`
- `evals/magi-code-evals/src/matrix.rs` tests

**Why**

Current config points to dead local Foundry URL and wrong model name. Live matrix command would fail or hit wrong endpoint.

**Acceptance criteria**

- `parses_matrix_toml_with_base_url` expects `foundry/Qwen3.6-35B-A3B-FP8`.
- Repo matrix config uses verified live Foundry URL and model name.
- `report_label()` behavior stays unchanged.

**Guardrails**

- Do not hard-code `FOUNDRY_API_KEY` anywhere.
- Do not change `report_label()` unless tests prove required.
- Do not alter Codex model entry.

**Verification**

```bash
cargo test --manifest-path evals/magi-code-evals/Cargo.toml matrix::tests::parses_matrix_toml_with_base_url
```

### Task 7 — Run local verification suite

**What**

Run formatting, targeted eval crate tests, then broader repo checks if time/output allows.

**Where**

- Repository root working directory.

**Why**

Changes cross CLI, runner config, matrix logic, tests, and fixtures. Need compile + behavioral proof.

**Acceptance criteria**

- Formatting passes.
- Eval crate tests pass.
- Root `cargo check` passes.
- Root `cargo clippy -- -D warnings` passes or exact blocker is captured.

**Guardrails**

- Do not claim success without command evidence.
- If `cargo test` output hits harness broken pipe, rerun same command with stdout/stderr redirected to `/tmp/...log` and inspect tail.
- Do not run live matrix until code/tests pass locally.

**Verification commands**

```bash
cargo fmt --check
cargo check --manifest-path evals/magi-code-evals/Cargo.toml
cargo test --manifest-path evals/magi-code-evals/Cargo.toml
cargo check
cargo clippy -- -D warnings
```

### Task 8 — Live matrix run procedure

**What**

After local verification, run live matrix with Codex OAuth from `~/.mc/auth.json` and Foundry via OpenAI-compatible env mapping:

```bash
mkdir -p /tmp/magi-code-eval-results
OPENAI_API_KEY="$FOUNDRY_API_KEY" \
  cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- \
  --matrix \
  --matrix-results /tmp/magi-code-eval-results \
  --matrix-report /tmp/magi-code-model-comparison.txt
```

Then inspect outputs:

```bash
ls -la /tmp/magi-code-eval-results
find /tmp/magi-code-eval-results -maxdepth 1 -name '*.json' -print | wc -l
open /tmp/magi-code-eval-results/report.html
cat /tmp/magi-code-model-comparison.txt
```

**Where**

- Runtime shell environment only.
- No code changes for API key routing.

**Why**

`openai-compatible` adapter reads `OPENAI_API_KEY`/`MC_API_KEY`, not `FOUNDRY_API_KEY`; env mapping is required for Foundry live run. Codex provider uses existing auth store.

**Acceptance criteria**

- Live command produces `/tmp/magi-code-model-comparison.txt`.
- `/tmp/magi-code-eval-results/report.html` exists.
- Results dir contains exactly 2 JSON RunRecords for successful models, or exact skipped/failure reason is recorded.
- HTML report shows full heatmap for both `openai-codex/gpt-5.5` and `foundry/Qwen3.6-35B-A3B-FP8`.

**Guardrails**

- Do not print or commit API keys.
- Use `OPENAI_API_KEY="$FOUNDRY_API_KEY"` only for command environment.
- Do not overwrite important user files; use `/tmp/...` unless user supplies another path.
- If one provider fails credential/auth, keep text report skipped/error output and record exact error.

**Verification**

Manual HTML check plus file checks above. Optional parse JSON records to confirm model names:

```bash
python3 - <<'PY'
import json, pathlib
for path in pathlib.Path('/tmp/magi-code-eval-results').glob('*.json'):
    data=json.loads(path.read_text())
    print(path.name, data.get('model'))
PY
```

## Acceptance Mapping

| Requirement | Plan coverage |
| --- | --- |
| One combined `run_suite_with_meta` per model with `.persist_to` | Tasks 1, 3, 4 |
| Rebuild text `MatrixReport` from case_name -> tool lookup | Task 3 |
| Add `--matrix-results DIR` CLI flag | Task 2 |
| Fix Foundry base URL + model | Task 6 |
| Wire single `runner.rs` with `--results` | Tasks 2, 5 |
| Update existing tests | Tasks 4, 5, 6 |
| Verification commands | Task 7 |
| Live run with `OPENAI_API_KEY=$FOUNDRY_API_KEY` | Task 8 |
| Assumptions, risks, acceptance criteria | Assumptions, Risks, per-task criteria |

## Risks / Unknowns

- **Risk:** Duplicate case names break per-tool text scoring.  
  **Mitigation:** Add explicit duplicate detection before any model run.

- **Risk:** eval-core JSON filenames are not stable for tests.  
  **Mitigation:** Assert count/existence and parse content only for stable fields.

- **Risk:** Combined run changes synthetic test behavior because synthetic agent may see full case suite instead of per-tool slices.  
  **Mitigation:** Keep synthetic agent instruction-based; update assertions to count one run per model and preserve same pass totals.

- **Risk:** HTML report default view hides older rows when multiple runs share same model label in reused results dir.  
  **Mitigation:** Live instructions use fresh `/tmp/magi-code-eval-results`; tests use temp dirs.

- **Risk:** Foundry credentials are not read from `FOUNDRY_API_KEY` by adapter.  
  **Mitigation:** Live command maps `OPENAI_API_KEY="$FOUNDRY_API_KEY"` for that process only.

- **Unknown:** Exact serialized JSON shape for eval-core `RunRecord`.  
  **Handling:** Prefer black-box file/report existence tests; inspect stable `model` only if confirmed in implementation.

## Implementation Readiness

Ready after plan review. No PRD/RFC/ADR needed: change is harness behavior restoration/integration inside existing eval architecture, not new user-facing product surface or architectural boundary.
