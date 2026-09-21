# fffind benchmark plan

## Objective

Create credential-free benchmark artifacts for the implemented crate-private FFF service and `fffind` tool. Use results to decide whether steps 4/5 in `docs/plans/fff-integration-plan.md` should proceed.

## Observed facts

- Observed: steps 1-2 exist in working tree: `fff-search = "0.9.3"`, `src/tools/fff.rs`, `ToolRuntime.fff_search`, `ToolCapability::Fffind`, dispatch, docs, display, hooks.
- Observed: current test topology has `tests/cli_smoke.rs`, `tests/foundation.rs`, many module tests, and ignored diagnostic harnesses in `src/profile_harness.rs`.
- Observed: no `benches/` directory and no benchmark dev dependency such as Criterion.
- Observed: repository ships one Cargo binary, `magi-code`; new benchmark binary target would violate repo guidance.
- Inferred: benchmark should exercise real `ToolRuntime.dispatch("fffind", ...)` so metrics include validation, path policy, service cache reuse, FFF query parsing, output construction, and metadata.

## Documentation decision

- PRD: skipped. Benchmark harness only, no product behavior.
- ADR: skipped. No architecture decision; harness uses existing ignored-test pattern.
- RFC: skipped. Artifact type is clear and reversible.

## Recommended artifact type

Add an ignored crate test in `src/profile_harness.rs`, not `benches/`, not new binary, not docs-only.

Rationale:

- `src/profile_harness.rs` already owns ignored, diagnostic-only performance harnesses.
- Ignored test runs with stable Rust and existing dependencies; no Criterion/heavy dependency.
- It can call crate-private `crate::tools::ToolRuntime` and dispatch real `fffind` calls.
- It avoids adding another Cargo binary target.
- It runs locally/production with `cargo test ... -- --ignored --nocapture`, no credentials/network.

Add one maintainer runbook at `docs/features/fff-benchmarks.md` only if implementation wants committed run instructions outside this plan.

## Benchmark contract

### Command

Default repo run:

```bash
FFFIND_BENCH_QUERIES='lib,tools,profile,readme,fff' \
FFFIND_BENCH_PATHS='src,docs' \
FFFIND_BENCH_REPETITIONS=30 \
cargo test fffind_benchmark -- --ignored --nocapture
```

Production repo run:

```bash
FFFIND_BENCH_ROOT=/path/to/large/repo \
FFFIND_BENCH_QUERIES='auth,config,provider,session,tui' \
FFFIND_BENCH_PATHS='src,docs,tests' \
FFFIND_BENCH_REPETITIONS=50 \
cargo test fffind_benchmark -- --ignored --nocapture
```

Optional longer stability run:

```bash
FFFIND_BENCH_ROOT=/path/to/large/repo \
FFFIND_BENCH_REPETITIONS=200 \
FFFIND_BENCH_CWD_CHURN=10 \
cargo test fffind_benchmark -- --ignored --nocapture
```

### Environment knobs

- `FFFIND_BENCH_ROOT`: repo root to benchmark. Default: `CARGO_MANIFEST_DIR`.
- `FFFIND_BENCH_QUERIES`: comma-separated fuzzy queries. Default: small repo-safe list.
- `FFFIND_BENCH_PATHS`: comma-separated directory filters relative to root. Missing paths skipped with warning line.
- `FFFIND_BENCH_REPETITIONS`: warm repetitions per scenario. Default: `25`; minimum accepted: `1`.
- `FFFIND_BENCH_LIMIT`: `fffind` limit. Default: `50`; max follows tool max `200`.
- `FFFIND_BENCH_CWD_CHURN`: optional number of child cwd clones/directories to touch for index-growth measurement. Default: `0`.
- `FFFIND_BENCH_BASELINE`: `ignore_walk` or `none`. Default: `ignore_walk`.

### Output format

Print newline-delimited JSON prefixed by `fffind_benchmark ` so logs can be filtered:

```text
fffind_benchmark {"schema":1,"scenario":"warm_unfiltered","root_label":"magi-code","query":"tools","kind":"files","path":null,"iterations":30,"elapsed_ms":{"min":4,"p50":6,"p95":11,"max":14},"matches_returned":50,"total_matched":134,"index_ready":true,"rss_kb_delta":18432,"fd_delta":4,"thread_delta":3,"baseline":{"engine":"ignore_walk","p50_ms":41,"p95_ms":62}}
```

Rules:

- Do not print absolute root path by default. Use basename as `root_label`; add `root_hash` if stable comparison needs identity without leaking path.
- Include one JSON line per scenario and one final `summary` line with gate fields.
- Use `null` when RSS/FD/thread metric is unavailable on platform.
- Keep output machine-readable; diagnostics go to `stderr` only if a configured path/query is skipped.

### Metrics

Required per scenario:

- elapsed duration: min/p50/p95/max milliseconds.
- `matches_returned`, `total_matched`, `truncated`, `index_ready` from `fffind` metadata.
- RSS delta for current process where available (`ps -o rss= -p <pid>` on macOS/Linux is acceptable).
- FD delta where available (`/dev/fd` count on macOS/Linux is acceptable).
- Thread delta where available (`ps -M -p <pid>` on macOS or `/proc/self/task` on Linux is acceptable).
- Baseline p50/p95 when `FFFIND_BENCH_BASELINE=ignore_walk`.

Optional human check:

- Print top 10 paths for first cold query only when `FFFIND_BENCH_SHOW_RESULTS=1`; default off to keep output stable.

## Benchmark scenarios

1. `cold_unfiltered_files`
   - New `ToolRuntime`, first `fffind` call, `kind=files`, no `path`.
   - Measures first scan/index wait and first output construction.

2. `warm_unfiltered_files`
   - Same `ToolRuntime`, repeated `kind=files` calls for all queries.
   - Measures service cache reuse and steady-state query latency.

3. `warm_filtered_files`
   - Same `ToolRuntime`, repeated `kind=files` calls with each `FFFIND_BENCH_PATHS` entry.
   - Measures scoped path filter cost and large-result filtering.

4. `warm_directories`
   - Same runtime, `kind=directories`, no filter.
   - Measures directory query needed by future autocomplete/path selection.

5. `warm_mixed`
   - Same runtime, `kind=mixed`, no filter.
   - Measures mixed file+directory ranking/output cost.

6. `repeated_same_query`
   - Same runtime, one query repeated `FFFIND_BENCH_REPETITIONS` times.
   - Detects allocation/cache instability and p95 spikes.

7. `cwd_churn`
   - Optional. Clone/runtime calls across `FFFIND_BENCH_CWD_CHURN` existing child directories.
   - Measures index count/resource growth risk across cwd changes.

8. `baseline_ignore_walk`
   - Harness-only baseline using existing `ignore` crate: walk files under root, slash-normalize, case-insensitive substring filter, same limit/offset.
   - Practical baseline for current eager file enumeration/path discovery, not a content-search replacement.

## Tasks

### Task 1 — Add ignored fffind benchmark harness

- What: add `#[test] #[ignore = "diagnostic-only fffind benchmark; run explicitly with --ignored --nocapture"] fn fffind_benchmark_measures_cold_warm_filtered_and_baseline()`.
- Where: `src/profile_harness.rs`.
- Why: uses existing diagnostic harness topology and real tool dispatch without public API changes.
- Acceptance criteria:
  - `cargo test fffind_benchmark -- --ignored --nocapture` runs benchmark when explicitly requested.
  - Default run benchmarks repository root without credentials/network.
  - Missing configured filter paths skip with warning, not panic.
- Guardrails:
  - Do not add `benches/`, Criterion, new binary target, or public `src/lib.rs` exports.
  - Do not mutate benchmark root.
  - Do not call providers/network.
- Verification:
  - `cargo test fffind_benchmark -- --ignored --nocapture`.

### Task 2 — Implement scenario runner and JSONL output

- What: add small structs/functions for env parsing, timing repetitions, percentile calculation, metadata extraction, and prefixed JSON output.
- Where: helper code beside ignored test in `src/profile_harness.rs`.
- Why: reproducible output lets user compare cold/warm runs between branches and machines.
- Acceptance criteria:
  - Output lines start with `fffind_benchmark ` and parse as JSON after prefix removal.
  - Each scenario includes `schema`, `scenario`, `root_label`, `query`/`kind`/`path`, `iterations`, elapsed summary, returned/total counts, `index_ready`, resource deltas, and optional baseline.
  - Summary line includes pass/fail recommendations for step 4 exploration and step 5 exploration.
- Guardrails:
  - No decorative ANSI/progress in stdout.
  - No absolute root path unless explicit env opt-in is added and documented.
  - No panics for unavailable OS resource metrics.
- Verification:
  - `cargo test fffind_benchmark -- --ignored --nocapture | rg '^fffind_benchmark '`.

### Task 3 — Add practical baseline

- What: add `ignore_walk` baseline inside harness: `ignore::WalkBuilder` over root/filter, collect file paths, slash-normalize, case-insensitive substring match query, apply limit.
- Where: `src/profile_harness.rs`.
- Why: compares FFF path discovery against current low-dependency path enumeration behavior without touching `ffgrep`.
- Acceptance criteria:
  - Baseline can be disabled with `FFFIND_BENCH_BASELINE=none`.
  - Baseline p50/p95 appears on file scenarios when enabled.
  - Baseline never invokes `ffgrep` content search and never shells out to `rg`.
- Guardrails:
  - Do not claim baseline is equivalent ranking to FFF.
  - Do not use baseline to approve content-search backend replacement.
- Verification:
  - Run once with default baseline and once with `FFFIND_BENCH_BASELINE=none`.

### Task 4 — Add resource snapshots

- What: capture before/after RSS, FD count, and thread count around cold, warm, and cwd-churn scenarios.
- Where: `src/profile_harness.rs` helper functions.
- Why: FFF may spawn watcher/index threads and hold indexes; resource growth gates deeper integration.
- Acceptance criteria:
  - Metrics are numeric deltas on macOS.
  - Metrics are `null` where unavailable.
  - Cwd churn summary reports configured churn count and resource deltas.
- Guardrails:
  - Do not add OS-specific dependencies.
  - Do not fail benchmark solely because `ps` or `/dev/fd` is unavailable.
- Verification:
  - macOS local run prints at least RSS and FD deltas.

### Task 5 — Document production run and interpretation

- What: add or update maintainer docs with command examples, env knobs, output schema, and gate interpretation.
- Where: preferred `docs/features/fff-benchmarks.md`; optionally link from `docs/features/tools-and-safety.md` if maintainers want discoverability.
- Why: user needs repeatable production instructions before deciding on ffgrep backend or TUI autocomplete.
- Acceptance criteria:
  - Docs include default, production, and long stability commands.
  - Docs state no credentials/network required.
  - Docs state `fffind` benchmarks do not prove FFF content search correctness.
- Guardrails:
  - Do not update README unless implementation makes benchmark command user-facing release feature.
  - Do not document any real absolute private paths or credentials.
- Verification:
  - Manual read plus `rg -n "FFFIND_BENCH|fffind_benchmark" docs/features src/profile_harness.rs`.

## Decision gates

### Gate for step 4 — `ffgrep` FFF backend exploration

Proceed only to a separate content-search benchmark/prototype when all are true:

- Warm `fffind` path p95 is materially better than `ignore_walk` baseline on target production repo, or result relevance clearly reduces failed path discovery.
- Cold scan/index cost is acceptable to user for normal CLI sessions.
- RSS/thread/FD deltas remain stable across repeated queries and cwd churn.
- User explicitly confirms content-search behavior should be measured next.

Do not replace or augment `ffgrep` from this benchmark alone. `ffgrep` needs line/content/context compatibility benchmarks before backend change.

### Gate for step 5 — TUI autocomplete exploration

Proceed only when all are true:

- Warm filtered/mixed p95 is low enough for interactive completion on production repo.
- Repeated same-query scenario shows no p95 spikes large enough to cause keypress lag.
- Resource deltas stay acceptable while Mission Control remains open.
- User confirms replacing eager startup enumeration is desired.

## Verification commands

Implementation must run:

```bash
cargo fmt --check
cargo check
cargo test fffind_benchmark -- --ignored --nocapture
```

If docs are added:

```bash
rg -n "FFFIND_BENCH|fffind_benchmark" docs/features src/profile_harness.rs
```

## Risks / unknowns

- Unknown: FFF watcher/thread behavior may vary by OS/filesystem.
- Unknown: absolute latency thresholds depend on production repo size and storage.
- Risk: path-filter benchmark may overstate cost because current `fffind` filters after FFF result normalization.
- Risk: `ignore_walk` baseline is not fuzzy ranking; compare latency and rough utility, not exact relevance.
- Risk: long-lived `ToolRuntime` indexes have no eviction yet; cwd churn scenario must inform whether eviction becomes necessary before TUI work.

## Ready for implementation

YES
