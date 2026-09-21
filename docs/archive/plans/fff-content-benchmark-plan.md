# FFF content-search benchmark plan

## Objective

Create credential-free benchmark harness for `ffgrep` content search before any backend replacement. Compare current `ffgrep` dispatch/`rg` behavior against direct `fff-search` grep API using same roots, patterns, path scopes, limits, and context settings.

## Observed facts

- Observed: current `ffgrep` lives in `src/tools/grep.rs`; it resolves `path` with `tools.ffgrep.absolute_paths`, runs `rg --line-number --color never --context <n> -- <pattern> <path>`, bounds stdout/stderr, enforces 5s timeout, and falls back to Rust regex scan when `rg` cannot spawn.
- Observed: `FfgrepArgs` in `src/tools/args.rs` has `pattern`, optional `path`, optional `limit`, optional `context`; only limit `0` is rejected.
- Observed: `src/profile_harness.rs` already contains ignored benchmark harness pattern plus JSONL-style output for `fffind_benchmark`.
- Observed: `src/tools/fff.rs` creates FFF path indexes with `enable_content_indexing: false`; current service is path-only.
- Observed: `fff-search = "0.9.3"` is already in `Cargo.toml`; its public API exposes `FilePicker::grep`, `GrepSearchOptions`, `GrepMode::{PlainText, Regex, Fuzzy}`, `GrepResult`, and context fields on `GrepMatch`.
- Inferred: content benchmark can use direct `fff_search` API inside `src/profile_harness.rs` without changing provider-visible `ffgrep` behavior.

## Documentation decision

- PRD: skipped. Benchmark-only artifact, no product behavior.
- ADR: skipped. No committed backend decision.
- RFC: skipped. Benchmark gathers data before proposal/decision.

## Non-goals

- Do not replace or augment `ffgrep`.
- Do not change `ffgrep` schema, metadata, display, docs, hook mapping, or provider-visible behavior.
- Do not wire TUI autocomplete or Mission Control.
- Do not add a new binary, `benches/`, Criterion, async runtime, or new dependency.
- Do not print matched content, full absolute paths, stderr payloads, environment values, or credential-shaped data.

## Recommended artifact type

Add one ignored test harness in `src/profile_harness.rs`:

```rust
#[test]
#[ignore = "diagnostic-only content-search benchmark; run explicitly with --ignored --nocapture"]
fn content_search_benchmark_compares_ffgrep_rg_and_fff_grep() { ... }
```

Why: existing file owns diagnostic-only performance harnesses, can call crate-private `ToolRuntime`, can use direct `fff_search` crate API, and avoids new binary/bench topology.

## Benchmark command contract

### Local repo run

```bash
FFF_CONTENT_BENCH_PATTERNS_PLAIN='ToolRuntime,ffgrep,serde_json,ProfileResult,content_search' \
FFF_CONTENT_BENCH_PATTERNS_REGEX='fn [a-zA-Z0-9_]+,pub\(crate\) struct,impl ToolRuntime' \
FFF_CONTENT_BENCH_PATHS='src,docs' \
FFF_CONTENT_BENCH_REPETITIONS=25 \
FFF_CONTENT_BENCH_LIMITS='20,100' \
FFF_CONTENT_BENCH_CONTEXTS='0,2' \
cargo test content_search_benchmark -- --ignored --nocapture
```

### Production focused corpus run

```bash
FFF_CONTENT_BENCH_ROOT=/Users/magimetal/Dev/_third-party \
FFF_CONTENT_BENCH_PATHS='pi-mono/packages/coding-agent,pi-mono/packages/ai,pi-mono/packages' \
FFF_CONTENT_BENCH_PATTERNS_PLAIN='auth,config,provider,session,ToolRuntime,openai' \
FFF_CONTENT_BENCH_PATTERNS_REGEX='class [A-Za-z0-9_]+,function [A-Za-z0-9_]+,export (async )?function,import .* from' \
FFF_CONTENT_BENCH_REPETITIONS=40 \
FFF_CONTENT_BENCH_LIMITS='20,100,500' \
FFF_CONTENT_BENCH_CONTEXTS='0,2' \
cargo test content_search_benchmark -- --ignored --nocapture
```

### Cold/warm stability run

```bash
FFF_CONTENT_BENCH_ROOT=/Users/magimetal/Dev/_third-party \
FFF_CONTENT_BENCH_PATHS='pi-mono/packages/coding-agent,pi-mono/packages/ai' \
FFF_CONTENT_BENCH_REPETITIONS=100 \
FFF_CONTENT_BENCH_CWD_CHURN=10 \
FFF_CONTENT_BENCH_BASELINE=both \
cargo test content_search_benchmark -- --ignored --nocapture
```

## Environment knobs

- `FFF_CONTENT_BENCH_ROOT`: benchmark root. Default: `CARGO_MANIFEST_DIR`.
- `FFF_CONTENT_BENCH_PATHS`: comma-separated path scopes relative to root. Default: `src,docs`; missing paths skipped with stderr warning.
- `FFF_CONTENT_BENCH_PATTERNS_PLAIN`: comma-separated literal-safe patterns. Default: repo-safe code tokens.
- `FFF_CONTENT_BENCH_PATTERNS_REGEX`: comma-separated regex patterns. Default: repo-safe Rust patterns.
- `FFF_CONTENT_BENCH_REPETITIONS`: warm iterations per scenario. Default `25`, minimum `1`.
- `FFF_CONTENT_BENCH_LIMITS`: comma-separated `ffgrep`/FFF page limits. Default `20,100`.
- `FFF_CONTENT_BENCH_CONTEXTS`: comma-separated context counts. Default `0,2`.
- `FFF_CONTENT_BENCH_BASELINE`: `ffgrep`, `fff`, or `both`. Default `both`.
- `FFF_CONTENT_BENCH_CONTENT_INDEXING`: `0` or `1` for FFF picker option. Default `1`; emit field in JSONL.
- `FFF_CONTENT_BENCH_CWD_CHURN`: optional count of child path scopes to index/search for resource-growth measurement. Default `0`.
- `FFF_CONTENT_BENCH_SHOW_PATTERNS`: optional `1` to print pattern text. Default off; output uses `pattern_hash` and `pattern_label` only.

## Output format

Print newline-delimited JSON prefixed by `content_search_benchmark `:

```text
content_search_benchmark {"schema":1,"scenario":"warm_scoped_plain","root_label":"_third-party","root_hash":"e3b0c44298fc1c14","path_label":"pi-mono/packages/coding-agent","pattern_label":"plain_03","pattern_hash":"8f14e45fceea167a","mode":"plain","engine":"fff","iterations":40,"limit":100,"context":2,"elapsed_ms":{"min":3.2,"p50":5.8,"p95":11.4,"max":18.1},"successes":40,"failures":0,"matches_returned":100,"truncated":true,"timed_out":false,"index_ready":true,"files_searched":14822,"files_with_matches":124,"rss_kb_delta":32768,"fd_delta":3,"thread_delta":4}
```

Rules:

- stdout only contains prefixed JSONL lines.
- stderr may contain skip warnings, never matched content.
- No matched lines, context lines, `rg` stderr, or absolute root path in output.
- `root_label` is basename; `root_hash` hashes canonical root for comparison without leaking path.
- `path_label` is configured relative path or `null`; skip absolute path display.
- Pattern text hidden by default. `pattern_hash` always emitted; `pattern_label` is stable ordinal like `plain_01` or `regex_02`.
- Include one line per engine/scenario/pattern/path/limit/context plus final `summary` line.

## Metrics

Required per scenario:

- elapsed duration: min/p50/p95/max ms.
- success/failure count.
- `matches_returned` and output byte length, not output content.
- `truncated`, `timed_out`, and `exit_code` for `ffgrep` when available.
- `files_searched`, `total_files`, `filtered_file_count`, `files_with_matches`, `regex_fallback_error_present`, and `next_file_offset_nonzero` for FFF when available.
- FFF `index_ready`, cold index wait ms, and `enable_content_indexing` value.
- RSS, FD, thread deltas where available; `null` when unavailable.

Summary line fields:

- fastest warm p50/p95 engine by mode.
- `fff_plain_speedup_vs_ffgrep_rg_p95` and `fff_regex_speedup_vs_ffgrep_rg_p95` where both sides succeeded.
- `compatibility_risk_observed`: true when FFF returns zero matches while `ffgrep` returns matches for same pattern/path/mode, regex fallback occurs, or context/limit support is missing.
- `resource_growth_observed`: true when FD/thread deltas exceed threshold.
- `step4_exploration.recommended` plus caveat.

## Benchmark scenarios

1. `cold_root_plain`
   - New `ToolRuntime` for `ffgrep`; new FFF picker for root with content indexing enabled.
   - One plain pattern, no path filter, each configured limit/context.
   - Measures FFF first scan/index cost vs first `ffgrep` dispatch/`rg` spawn.

2. `warm_root_plain`
   - Same runtime/picker; all plain patterns repeated.
   - Measures steady-state literal content search.

3. `warm_root_regex`
   - Same runtime/picker; regex patterns repeated.
   - Measures regex behavior against current `rg` regex behavior.

4. `warm_scoped_plain`
   - For each existing `FFF_CONTENT_BENCH_PATHS` entry, run current `ffgrep` with `path` and FFF picker rooted at same scoped directory.
   - Measures focused corpus paths without post-filtering content results.

5. `warm_scoped_regex`
   - Same path scopes; regex patterns.
   - Measures scoped regex viability.

6. `warm_context`
   - Repeat scenarios with `context > 0`.
   - Measures context collection overhead and confirms FFF can represent before/after context without printing it.

7. `high_limit_tail`
   - Use largest configured limit, usually `500`.
   - Measures pagination/limit behavior and output construction cost while still hiding content.

8. `cwd_churn`
   - Optional. Build/search FFF pickers for up to `FFF_CONTENT_BENCH_CWD_CHURN` existing child directories and clone `ToolRuntime` cwd for matching `ffgrep` scoped calls.
   - Measures resource growth before any long-lived backend integration.

## Implementation tasks

### Task 1 — Add ignored content benchmark harness

- What: add `content_search_benchmark_compares_ffgrep_rg_and_fff_grep` plus env parsing and scenario list.
- Where: `src/profile_harness.rs` near existing `fffind_benchmark` code.
- Why: provides repeatable credential-free benchmark using established diagnostic harness pattern.
- Acceptance criteria:
  - `cargo test content_search_benchmark -- --ignored --nocapture` runs locally by default.
  - Missing configured paths skip with stderr warning.
  - No provider/network/auth code is called.
- Guardrails:
  - No `benches/`, new binary target, new dependency, public export, or production tool behavior change.
  - Do not mutate benchmark root.
  - Do not print matched content.
- Verification:
  - `cargo test content_search_benchmark -- --ignored --nocapture`.

### Task 2 — Implement current `ffgrep` baseline runner

- What: call `ToolRuntime::dispatch("ffgrep", json!({"pattern": ..., "path": ..., "limit": ..., "context": ...}))` and measure elapsed time.
- Where: `src/profile_harness.rs` helper functions.
- Why: baseline includes current arg validation, cwd/path policy, `rg` spawn, timeout, output bounding, metadata, and fallback if `rg` cannot spawn.
- Acceptance criteria:
  - Runner records success, failure, elapsed, metadata-only counts, truncation, timeout, exit code, output byte length.
  - Runner discards `ToolResult.content` after counting lines/bytes; no line text printed.
  - Path argument remains relative to benchmark root unless root itself is selected.
- Guardrails:
  - Do not call `ffgrep_rg_with_bin` directly for main baseline; dispatch is current behavior.
  - Do not expose `stderr` metadata in JSONL.
- Verification:
  - JSONL contains `engine:"ffgrep_rg"` or `engine:"ffgrep_rust_fallback"` based on metadata `engine`.

### Task 3 — Implement direct FFF grep runner

- What: create benchmark-only FFF picker per canonical scope and call `FilePicker::grep` with `GrepSearchOptions`.
- Where: `src/profile_harness.rs`; if code gets too large, add private helper structs in same file only.
- Why: compares candidate backend API without modifying `src/tools/grep.rs` or `src/tools/fff.rs` production service.
- Acceptance criteria:
  - Uses `FilePickerOptions { base_path: scope, mode: FFFMode::Ai, enable_content_indexing: env, enable_mmap_cache: false, ..Default::default() }`.
  - Waits for scan using shared picker wait path before first measured warm query; cold scenario includes first wait/search.
  - Uses `GrepMode::PlainText` for plain patterns and `GrepMode::Regex` for regex patterns.
  - Sets `page_limit = limit`, `before_context = context`, `after_context = context`, `time_budget_ms = 5000`, `trim_whitespace = false`, `classify_definitions = false`.
  - Records result counts/resource metrics only.
- Guardrails:
  - Do not enable persistent FFF DB/frecency writes.
  - Do not add service state to `ToolRuntime` for content search yet.
  - Do not treat FFF fuzzy grep as replacement candidate for `ffgrep` regex/plain behavior.
- Verification:
  - Local run emits both `engine:"fff_plain"` and `engine:"fff_regex"` lines when corresponding patterns exist.

### Task 4 — Add JSONL/resource metric helpers

- What: reuse or share local helper logic for duration stats, RSS/FD/thread snapshots, root hash, path labels, and prefixed JSON printing.
- Where: `src/profile_harness.rs`; refactor existing duplicated fffind helpers only if needed to avoid dead code.
- Why: machine-readable output lets production runs compare branches without exposing content.
- Acceptance criteria:
  - Lines parse as JSON after stripping prefix.
  - Resource metrics are numeric on macOS where available and `null` otherwise.
  - Final summary line includes recommendation booleans and caveat.
- Guardrails:
  - No ANSI/progress in stdout.
  - No absolute paths or matched content in JSONL.
  - No panics for unavailable `ps`, `/dev/fd`, or thread count APIs.
- Verification:
  - `cargo test content_search_benchmark -- --ignored --nocapture | rg '^content_search_benchmark '`

### Task 5 — Add benchmark-only correctness sentinels

- What: add synthetic temp-root sub-scenario with known files and safe content to verify both engines find expected counts for plain, regex, limit, and context cases before production scenarios run.
- Where: `src/profile_harness.rs` inside ignored benchmark or helper invoked first.
- Why: avoids comparing engines when harness wiring is broken.
- Acceptance criteria:
  - Plain pattern finds known literal in both engines.
  - Regex pattern finds known function line in both engines.
  - Limit `1` reports one returned match and truncation/page continuation signal where available.
  - Context `1` runs successfully for both engines.
- Guardrails:
  - Synthetic content only; no snapshots of production files.
  - Sentinel failure should panic before production benchmark output so bad data is obvious.
- Verification:
  - Default benchmark run passes sentinel before printing production summary.

### Task 6 — Add optional maintainer docs only if implementation wants external runbook

- What: document env knobs, local command, production command, output schema, and interpretation.
- Where: `docs/features/fff-benchmarks.md` appended section or new `docs/features/content-search-benchmarks.md`.
- Why: user can rerun benchmark after branch changes without reading harness code.
- Acceptance criteria:
  - Docs say benchmark is credential-free/network-free.
  - Docs say output omits matched content by design.
  - Docs say passing benchmark only approves step 4 prototype, not replacement.
- Guardrails:
  - Do not update README unless benchmark becomes user-facing release feature.
  - Do not document private absolute paths except explicit requested `/Users/magimetal/Dev/_third-party` production command in this plan/runbook.
- Verification:
  - `rg -n "FFF_CONTENT_BENCH|content_search_benchmark" docs/features src/profile_harness.rs`.

## Decision gates for step 4 exploration

Proceed to separate FFF-backed `ffgrep` prototype only if all are true on `/Users/magimetal/Dev/_third-party` focused corpus:

- Warm FFF plain p95 is at least 20% faster than current `ffgrep`/`rg` p95 for scoped searches, or FFF high-limit scenarios show materially lower tail latency.
- Warm FFF regex p95 is not materially worse than current `ffgrep`/`rg` for common regex cases, or regex limitations are explicit and acceptable for hybrid design.
- Cold FFF scan/index cost is acceptable for normal CLI sessions as judged from cold scenario and resource deltas.
- No compatibility sentinel fails.
- No scenario shows FFF zero matches while current `ffgrep` returns matches for same safe pattern/path unless cause is documented.
- FD/thread deltas stay <= 16 per benchmark process after warm and cwd-churn scenarios, or user explicitly accepts resource cost.
- RSS delta remains acceptable for target corpus; if unknown, summary marks step 4 `recommended:false`.

Do not replace `ffgrep` yet even if gates pass. Passing means build prototype/compat tests next.

## Required verification commands

```bash
cargo fmt --check
cargo check
cargo test content_search_benchmark -- --ignored --nocapture
```

If docs are added:

```bash
rg -n "FFF_CONTENT_BENCH|content_search_benchmark" docs/features src/profile_harness.rs
```

## Risks / unknowns

- Unknown: FFF content indexing cost on `/Users/magimetal/Dev/_third-party` may dominate cold runs.
- Unknown: FFF regex semantics may differ from `rg` on multiline, Unicode, lookaround/backrefs, or invalid regex. Benchmark should use common supported regexes only; compatibility suite comes later.
- Risk: current `ffgrep` output construction includes matched content in memory; benchmark must not print it.
- Risk: scoped FFF picker per path may understate reuse benefit from one root index but gives fair path-scope comparison without backend changes.
- Risk: `rg` subprocess startup cost may make warm `ffgrep` slower than an in-process backend; that is valid for tool UX but replacement still needs exact output compatibility work.

## Ready for implementation

YES
