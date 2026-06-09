# FFF benchmarks

Maintainer harnesses for credential-free, network-free FFF performance checks. FFF-backed `ffgrep` is now production default after contract, fallback, docs, deterministic fixture, scoped stress, and fair target-corpus gates passed. `ffgrep` keeps `rg`/Rust fallback; `fffind` path search remains separate from content search.

## Current status

| Area | Status | Evidence | Gate |
| --- | --- | --- | --- |
| `fffind` path search | Promising for large focused corpora | Third-party focused path run: `fffind` beat substring-walk baseline in cold, warm, filtered, and repeated scenarios. | Step 4 may use path results as discovery evidence; not a `ffgrep` replacement. |
| FFF content search | Production default for `ffgrep` with fallback | Plain: 50/50 wins, median p95 speedup `3.544x`. Regex: 30/30 wins, median p95 speedup `5.306x`. Fair target-corpus adapter gate: 28/28 wins, median speedup `8.978x`. Failures: `0`. | Default switch completed; keep fallback and contract tests. |
| Compatibility | Contract change accepted and shipped for FFF backend | FFF preserves `ffgrep` schema/safety without exact `rg` traversal ordering or exact `rg` context+small-limit visible-line identity. See [ADR-0034](../adr/0034-accept-deterministic-ffgrep-contract-for-future-fff-backend.md). | Ordering/context differences are documented behavior. |
| Resources | No growth observed in recorded runs | Path benchmark resource deltas stayed stable; content focused rerun reported no failure/resource gate blocker. | Re-check during prototype and longer runs. |

## Accepted `ffgrep` contract

ADR-0034 accepts the shipped FFF-backed `ffgrep` contract change. Production `ffgrep` uses FFF first, then falls back to `rg`, then to the Rust regex walker when `rg` cannot spawn.

FFF-backed `ffgrep` keeps the same tool name/schema and safety guarantees without matching incidental `rg` traversal order or exact `rg` context+small-limit visible-line identity.

Required visible contract:

- Output lines stay `path:line:content`.
- Paths stay cwd-relative and slash-normalized for FFF-backed searches under runtime cwd; absolute-path fallback behavior remains governed by `tools.ffgrep.absolute_paths`.
- `limit` remains a hard visible-line cap after backend ordering and context flattening.
- `context` may include a different visible subset when backend order/ranking or small limits differ.
- Ordering must be deterministic for the same cwd/index/query/path/context/limit, but need not match `rg` traversal order.
- Metadata and truncation/readiness/engine fields remain safe and bounded.
- `fffind` remains separate path discovery; `ffgrep` remains content search.

Default-switch documentation is now in README, tool docs, ADR-0034, and changelog.

## `fffind` path benchmark

### Default repo run

```sh
FFFIND_BENCH_QUERIES='lib,tools,profile,readme,fff' \
FFFIND_BENCH_PATHS='src,docs' \
FFFIND_BENCH_REPETITIONS=30 \
cargo test fffind_benchmark -- --ignored --nocapture
```

### Focused third-party run

```sh
FFFIND_BENCH_ROOT=/path/to/third-party-corpus \
FFFIND_BENCH_PATHS='Lumen,ai-sdk,opencode,zed' \
FFFIND_BENCH_REPETITIONS=50 \
cargo test fffind_benchmark -- --ignored --nocapture
```

### Longer stability run

```sh
FFFIND_BENCH_ROOT=/path/to/large/repo \
FFFIND_BENCH_REPETITIONS=200 \
FFFIND_BENCH_CWD_CHURN=10 \
cargo test fffind_benchmark -- --ignored --nocapture
```

### Latest path results

| Scenario | `fffind` avg p95 | Baseline avg p95 | Result |
| --- | ---: | ---: | --- |
| Cold unfiltered | `160.166ms` | `293.787ms` | `fffind` faster |
| Warm unfiltered | `2.312ms` | `249.743ms` | `fffind` much faster |
| Warm filtered | `10.406ms` | `20.088ms` | `fffind` faster |
| Repeated query | `1.670ms` | `230.580ms` | `fffind` much faster |

Local small-repo path run: baseline won overall, but `fffind` won warm unfiltered. Interpretation: large/focused corpora show stronger `fffind` value; small repos can favor current simple walk baseline.

## FFF content-search benchmark

### Local repo run

```sh
FFF_CONTENT_BENCH_PATTERNS_PLAIN='ToolRuntime,ffgrep,serde_json,ProfileResult,content_search' \
FFF_CONTENT_BENCH_PATTERNS_REGEX='fn [a-zA-Z0-9_]+,pub\(crate\) struct,impl ToolRuntime' \
FFF_CONTENT_BENCH_PATHS='src,docs' \
FFF_CONTENT_BENCH_REPETITIONS=25 \
FFF_CONTENT_BENCH_LIMITS='20,100' \
FFF_CONTENT_BENCH_CONTEXTS='0,2' \
cargo test content_search_benchmark -- --ignored --nocapture
```

### Focused third-party rerun used for current gate

```sh
FFF_CONTENT_BENCH_ROOT=/path/to/third-party-corpus \
FFF_CONTENT_BENCH_PATHS='Lumen,ai-sdk,opencode,zed' \
FFF_CONTENT_BENCH_REPETITIONS=2 \
FFF_CONTENT_BENCH_CONTEXTS='0' \
FFF_CONTENT_BENCH_BASELINE=both \
cargo test content_search_benchmark -- --ignored --nocapture
```

### Latest content results

| Mode | Wins | Median p95 speedup vs current `ffgrep`/`rg` | Failures |
| --- | ---: | ---: | ---: |
| Plain | `50/50` | `3.544x` | `0` |
| Regex | `30/30` | `5.306x` | `0` |

Interpretation: FFF content search passed the performance gate and was promoted to production `ffgrep` default after focused contract/fallback verification. The shipped behavior keeps `rg`/Rust fallback and documents accepted context/order differences under ADR-0034.

## Environment knobs

### Path benchmark

| Variable | Default | Purpose |
| --- | --- | --- |
| `FFFIND_BENCH_ROOT` | `CARGO_MANIFEST_DIR` | Repo root to benchmark. Output uses basename plus root hash, not absolute path. |
| `FFFIND_BENCH_QUERIES` | `lib,tools,profile,readme,fff` | Comma-separated fuzzy path queries. |
| `FFFIND_BENCH_PATHS` | `src,docs` | Comma-separated directory filters relative to root. Missing paths warn to stderr and skip. |
| `FFFIND_BENCH_REPETITIONS` | `25` | Warm repetitions per scenario; minimum `1`. |
| `FFFIND_BENCH_LIMIT` | `50` | `fffind` result limit; clamped to tool max `200`. |
| `FFFIND_BENCH_CWD_CHURN` | `0` | Optional child-cwd runtime churn count for resource growth checks. |
| `FFFIND_BENCH_BASELINE` | `ignore_walk` | `ignore_walk` or `none`. Baseline is substring file-path walk, not fuzzy ranking. |
| `FFFIND_BENCH_SHOW_RESULTS` | unset | Set `1` to include top 10 cold result paths in JSON output. |

### Content benchmark

| Variable | Default | Purpose |
| --- | --- | --- |
| `FFF_CONTENT_BENCH_ROOT` | `CARGO_MANIFEST_DIR` | Repo root to benchmark. Output uses basename plus root hash. |
| `FFF_CONTENT_BENCH_PATHS` | `src,docs` | Comma-separated relative path scopes. Absolute and parent paths are rejected. |
| `FFF_CONTENT_BENCH_PATTERNS_PLAIN` | repo-safe code tokens | Comma-separated literal patterns. Hidden from output unless explicitly shown. |
| `FFF_CONTENT_BENCH_PATTERNS_REGEX` | repo-safe Rust regexes | Comma-separated regex patterns. Hidden from output unless explicitly shown. |
| `FFF_CONTENT_BENCH_REPETITIONS` | `25` | Warm iterations per scenario; minimum `1`. |
| `FFF_CONTENT_BENCH_LIMITS` | `20,100` | Comma-separated page limits. |
| `FFF_CONTENT_BENCH_CONTEXTS` | `0,2` | Comma-separated before/after context counts. |
| `FFF_CONTENT_BENCH_BASELINE` | `both` | `ffgrep`, `fff`, or `both`. |
| `FFF_CONTENT_BENCH_CONTENT_INDEXING` | `1` | FFF picker content indexing flag. |
| `FFF_CONTENT_BENCH_CWD_CHURN` | `0` | Optional child-scope churn count for resource growth checks. |
| `FFF_CONTENT_BENCH_SHOW_PATTERNS` | unset | Set `1` to print pattern text; default output uses hashes/labels only. |

## Output schema

Stdout lines start with a prefix followed by JSON:

```text
fffind_benchmark {"schema":1,"scenario":"warm_unfiltered_files","root_label":"magi-code","root_hash":"...","query":"tools","kind":"files","path":null,"iterations":30,"elapsed_ms":{"min":4.1,"p50":6.2,"p95":11.8,"max":14.0},"matches_returned":50,"total_matched":134,"truncated":true,"index_ready":true,"rss_kb_delta":18432,"fd_delta":4,"thread_delta":3,"baseline":{"engine":"ignore_walk","p50_ms":41.0,"p95_ms":62.0,"matches_returned":50,"total_matched":134}}
content_search_benchmark {"schema":1,"scenario":"warm_scoped_plain","root_label":"_third-party","root_hash":"...","path_label":"Lumen","pattern_label":"plain_01","pattern_hash":"...","mode":"plain","engine":"fff_plain","iterations":2,"limit":100,"context":0,"elapsed_ms":{"min":3.2,"p50":5.8,"p95":11.4,"max":18.1},"successes":2,"failures":0,"matches_returned":100,"truncated":true,"timed_out":false,"index_ready":true,"rss_kb_delta":32768,"fd_delta":3,"thread_delta":4}
```

Rules:

- Output omits matched content by design.
- `root_label` is basename; `root_hash` hashes canonical root.
- Content benchmark pattern text is hidden by default; use `pattern_label` and `pattern_hash` for comparisons.
- Diagnostics such as skipped paths go to stderr and are not benchmark data.
- Final `summary` line includes speedups, failure counts, compatibility/resource booleans, and `step4_exploration.recommended`.

## Interpretation gates

- Step 4 (`ffgrep` FFF backend exploration): completed. Warm content/path p95 improved materially, failures stayed `0`, contract risk was accepted in ADR-0034, and focused fixture/stress tests covered hard limit, cwd-relative output, deterministic ordering, and fallback.
- Production `ffgrep` replacement: completed as an FFF-first default with `rg`/Rust fallback. Required maintenance evidence: keep focused `ffgrep_fff` contract tests, `cargo test ffgrep`, `cargo test tools`, and benchmark harnesses passing before release. Exact `rg` traversal/context+small-limit visible-line identity remains diagnostic evidence, not a blocker by itself.
- Step 5 (TUI autocomplete exploration): use path-search results only. Continue only if warm filtered/mixed p95 and repeated same-query p95 remain low enough for interactive use and cwd-churn resources stay stable.
