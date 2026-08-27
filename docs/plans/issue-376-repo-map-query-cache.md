# Issue 376: `repo_map` query-cache measurements

## Decision

`repo_map` now keeps at most one compiled tree-sitter query for each of its five supported language grammars for the process lifetime. Parsers are also reused by language within one invocation, with at most five parser instances.

A file-summary cache was not added. After query caching, a warm 1,000-file run took about 26–30 ms on the measured small-file corpora. A summary cache would add content identity, invalidation, memory bounds, and workspace-policy scope that are not justified by this remaining measured cost. This can be revisited using the retained benchmark if larger-file measurements show a material benefit.

The query cache contains no paths or file content. Path authorization, ignore evaluation, symlink handling, traversal limits, reads, ranking, and rendering still run before or independently of query lookup.

## Method

Command:

```bash
cargo test --release --locked --lib repo_map_query_cache_release_benchmark -- --ignored --nocapture
```

Environment:

- Apple M5 Pro, macOS 27.0, arm64
- `rustc 1.98.0 (88d9e12ae 2026-08-18)`
- Release profile
- Deterministic corpus seed: 376
- 1 warmup and 5 measured samples per row
- Median and p95 are wall-clock times

The Rust corpus has 1,000 small eligible files, 73,670 source bytes, 2,000 definitions, and 2,000 unique per-file references. The mixed corpus has 200 files for each supported grammar (Rust, Python, TypeScript, TSX, and Go), 50,602 source bytes, 1,400 definitions, and 800 references.

`legacy` recreates a parser and compiles a query for every file. `query cache` keeps the parser-per-file behavior but caches queries. `query + parser` is the implemented behavior. The benchmark structurally compares rendered legacy and cached output before measurement.

## Results

### Rust, 1,000 files

| max tokens | mode | cache | median | p95 | query compilations | parser creations |
|---:|---|---|---:|---:|---:|---:|
| 512 | legacy | cold | 2728.641 ms | 2740.697 ms | 1000 | 1000 |
| 512 | query cache | cold | 30.826 ms | 33.372 ms | 1 | 1000 |
| 512 | query + parser | cold | 30.382 ms | 30.988 ms | 1 | 1 |
| 512 | query cache | warm | 28.908 ms | 29.841 ms | 0 | 1000 |
| 512 | query + parser | warm | 27.287 ms | 27.688 ms | 0 | 1 |
| 4096 | legacy | cold | 2709.946 ms | 2713.759 ms | 1000 | 1000 |
| 4096 | query cache | cold | 33.033 ms | 37.861 ms | 1 | 1000 |
| 4096 | query + parser | cold | 31.963 ms | 32.557 ms | 1 | 1 |
| 4096 | query cache | warm | 29.883 ms | 30.219 ms | 0 | 1000 |
| 4096 | query + parser | warm | 29.751 ms | 31.187 ms | 0 | 1 |

For the representative optimized 4,096-token cold run: walk 3.107 ms, reads 15.811 ms, parse 5.219 ms, query setup 3.159 ms, captures 3.613 ms, ranking 0.779 ms, and rendering 0.400 ms. Output was 16,384 bytes and truncated as expected. The 512-token output was 2,048 bytes and truncated as expected.

### Mixed languages, 1,000 files, implemented mode

| max tokens | cache | median | p95 | query compilations | cache hits/misses | parser creations/reuses |
|---:|---|---:|---:|---:|---:|---:|
| 512 | cold | 39.646 ms | 43.555 ms | 5 | 995 / 5 | 5 / 995 |
| 512 | warm | 26.204 ms | 28.030 ms | 0 | 1000 / 0 | 5 / 995 |
| 4096 | cold | 40.456 ms | 40.894 ms | 5 | 995 / 5 | 5 / 995 |
| 4096 | warm | 26.198 ms | 26.329 ms | 0 | 1000 / 0 | 5 / 995 |

These results show query compilation scales with represented languages, not files. Parser reuse gives a smaller but repeatable improvement and was adopted because its ownership is invocation-local.

## Cancellation and correctness

Deterministic checkpoint tests cancel during capture extraction and ranking aggregation. The capture test compares a cold query lookup with a warm-cache hit; observed cancel-to-return latency was 6 µs cold and 4 µs warm. Ranking observed 2,494 µs. Tests enforce a 50 ms upper bound. Individual tree-sitter parses remain non-interruptible.

Focused tests also cover all supported grammars, one-language and mixed-language compile counts, deterministic cold/warm content and metadata, changed ignore rules after a warm cache hit, path authorization, and existing ranking/rendering behavior.
