# Code Mode runtime spike (issue #961)

Research harness that compares the production Code Mode engine (QuickJS through `rquickjs =0.14.0`) with
Psychoscript (`psychoscript =0.2.1`, Rust crate). Findings: `docs/archive/code-mode-psychoscript-spike-961.md`.

This crate is standalone. It has its own `[workspace]`, it is not in magi-code's published `include` list, and
magi-code never compiles it. It does not change production Code Mode.

## Safety

- Workloads use only pure computation, literal data and a deterministic mock bridge (`src/mock.rs`, seed 961).
- No live tools, file reads, network access or credentials. The only process it starts is a copy of itself, used to
  isolate peak RSS for each measurement.

## Run

```bash
cd scripts/code_mode_runtime_spike
cargo build --release --locked
./target/release/code-mode-runtime-spike all --samples 30 --warmup 5 --out results
```

Sections: `bench`, `cold`, `compat`, `resources`, `snapshot`, or `all`. Each run writes `results/<section>.json`
(raw measurements and environment) and `results/<section>.md` (tables). `results/` is git-ignored.

Optional builds:

- `--features psychoscript-locale` adds ICU4X locale data (about 5 MB) to Psychoscript.
- `--no-default-features --features quickjs` or `--features psychoscript` builds a single-engine binary, which is
  useful to compare binary size.

## What it measures

- `bench`: fresh runtime per run, as in production. Records median and p95 of total time, interpreter time, simulated
  host time, Rust-side JSON marshalling, result conversion and process CPU time, plus peak RSS and first-run time.
  Each engine and workload pair runs in its own child process.
- `cold`: new process per sample running `return 1 + 1;` once. The `none` row is the same binary with no engine.
- `compat`: the same script on both engines, through the production prelude and function wrapper. Psychoscript uses
  an adapted prelude because it has no `globalThis`; see `engines::psycho::adapted_prelude`.
- `resources`: timeout, memory growth, single large allocation, deep recursion, regex backtracking, and cancellation
  latency during pure compute and during host calls.
- `snapshot`: Psychoscript suspend, serialize, restore and resume, plus tamper and cross-build checks. QuickJS has
  no equivalent.

Interpreter time is total time minus host time, marshalling and result conversion. It still includes runtime setup,
prelude evaluation, parsing, execution and in-engine JSON work.
