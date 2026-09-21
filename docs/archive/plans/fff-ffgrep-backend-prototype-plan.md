# FFF-backed ffgrep backend prototype plan

## Objective

Build an internal, test-gated FFF content-search adapter for `ffgrep` replacement exploration. Keep production `ffgrep` default behavior unchanged until accepted contract, safety, fallback, documentation, and benchmark gates pass.

## Status update — 2026-06-09

Completed: FFF-backed `ffgrep` is now production default after gates passed. `ToolRuntime::ffgrep` tries FFF first and falls back to the existing `rg` path, then Rust regex walker when `rg` cannot spawn. Shipped docs now describe deterministic FFF ordering, accepted context/small-limit divergence from exact `rg`, unchanged schema, cwd-relative `path:line:content`, hard visible limits, and fallback metadata.

## Observed facts

- Observed: production `ffgrep` lives in `src/tools/grep.rs`; `ToolRuntime::ffgrep` resolves `path`, calls `ffgrep_rg`, then falls back to `ffgrep_fallback` only when `rg` cannot spawn.
- Observed: `ffgrep_rg_with_bin` runs `rg --line-number --color never [--context N] -- <pattern> <path>`, enforces 5s timeout, bounds stdout/stderr, applies visible line `limit`, and reports `engine = "rg"` metadata.
- Observed: Rust fallback uses `regex::Regex`, skips unreadable/binary-ish files, excludes `.git` and `target`, strips cwd from output paths, enforces file/byte/time/match limits, and reports `engine = "rust"` metadata.
- Observed: FFF path service exists in `src/tools/fff.rs`; its current index uses `enable_content_indexing: false` and serves only `fffind`.
- Observed: `src/profile_harness.rs` already uses `fff_search::{FilePicker, GrepMode, GrepSearchOptions}` plus `parse_grep_query` for benchmark-only content comparisons.
- Observed: benchmark plan gate says passing content benchmark only approves prototype exploration, not replacement.
- Inferred: FFF content adapter needs a separate content-enabled picker/index so `fffind` path behavior and startup cost stay unchanged.
- Unknown: FFF output ordering, regex fallback behavior, context overlap handling, binary filtering, and path ignore semantics may not exactly match `rg`.

## Documentation decision

- PRD: skipped. Internal prototype/default-backend gate only; no new product surface.
- ADR: created [ADR-0034](../adr/0034-accept-deterministic-ffgrep-contract-for-future-fff-backend.md) to accept future `ffgrep` contract drift from exact `rg` traversal ordering and exact context+small-limit visible-line identity.
- RFC: skipped. Strategy remains prototype behind contract/safety guardrails, not replacement.
- README/release docs: deferred until a default backend switch ships; no production replacement happened.

## Scope

- Add crate-internal FFF content-search adapter/prototype.
- Add compatibility fixtures and tests comparing current `ffgrep`/`rg` behavior to FFF adapter output.
- Add metadata and decision gates for future default-backend replacement.
- Add benchmark follow-up hook using existing `profile_harness` pattern if useful for adapter-vs-current checks.

## Non-goals

- Do not replace production `ffgrep` default.
- Do not remove `rg` backend or Rust fallback.
- Do not add public CLI flags, provider schema fields, settings, README docs, or release toggle.
- Do not wire TUI or Mission Control.
- Do not add frecency, persistence, cache files, durable FFF DB writes, or MC_HOME state.
- Do not add async runtime, new binary, `benches/`, or public crate exports.
- Do not change `fffind` output, settings, docs, or path service behavior.

## Prototype design

### Backend boundary

Add FFF content search as crate-private adapter, not dispatch default.

Preferred shape:

- `src/tools/fff.rs`
  - Add separate content index cache inside `FffSearchService`, keyed by canonical cwd, independent from existing path-only index.
  - Use `FilePickerOptions { base_path: cwd.display().to_string(), mode: FFFMode::Ai, enable_mmap_cache: false, enable_content_indexing: true, ..Default::default() }` for content index only.
  - Add `FffContentSearchRequest { cwd, path_filter, pattern, mode, limit, context, wait }`.
  - Add `FffContentSearchMode::{Regex, PlainText}`.
  - Add `FffContentSearchResult { lines, matches_returned, total_matches_seen, truncated, timed_out, index_ready, files_searched, total_files, filtered_file_count, files_with_matches, regex_fallback_error_present, next_file_offset_nonzero }`.
- `src/tools/grep.rs`
  - Add adapter wrapper that converts `FfgrepArgs` + resolved path into `FffContentSearchRequest` and then `ToolResult` with `tool_name = "ffgrep"`, `engine = "fff"`.
  - Keep wrapper uncalled by production `ToolRuntime::ffgrep` until replacement gate passes.

If production dead-code warnings appear, put adapter entrypoints under `#[cfg(test)]` and use them from contract comparison tests/profile harness. Do not add `#[allow(dead_code)]` unless no cleaner test-gated structure exists.

### Output contract

Adapter output must preserve the accepted `ffgrep` contract before it can ever become default:

- One visible result per output line in `path:line:content` form.
- Hard visible `limit`: final `content.lines().count() <= limit` for all modes and context values, applied after backend ordering and context flattening.
- No absolute path leaks. Paths must be cwd-relative, slash-normalized, and safe under runtime cwd.
- Backend ordering must be deterministic for the same cwd/index/query/path/context/limit, but does not need to match exact `rg` traversal order per [ADR-0034](../adr/0034-accept-deterministic-ffgrep-contract-for-future-fff-backend.md).
- Context `N` emits before/after lines around matches where available and avoids duplicate overlap lines when FFF returns overlapping context windows. For context plus small limits, the exact visible subset may differ from current `rg`; this is accepted contract drift, not a blocker, if deterministic and bounded.
- Regex mode is default prototype comparison mode because current `ffgrep` treats `pattern` as regex through `rg` and Rust fallback.
- Plain mode is prototype-only for measurement; no user-facing plain/regex argument is added.
- Metadata and truncation/readiness/engine fields remain safe and bounded; do not include matched content or absolute paths.

### FFF grep options

Use same baseline as benchmark harness unless contract tests prove adjustment needed:

```rust
let parsed = parse_grep_query(&request.pattern);
let options = GrepSearchOptions {
    max_matches_per_file: request.limit,
    page_limit: request.limit,
    before_context: request.context,
    after_context: request.context,
    mode: match request.mode {
        FffContentSearchMode::Regex => GrepMode::Regex,
        FffContentSearchMode::PlainText => GrepMode::PlainText,
    },
    time_budget_ms: 5000,
    smart_case: false,
    trim_whitespace: false,
    classify_definitions: false,
    ..Default::default()
};
```

After FFF returns matches, flatten context and match lines, normalize paths, then apply final visible line cap. FFF `page_limit` is not sufficient because context can expand visible lines beyond match count.

## Implementation tasks

### Task 1 — Freeze current ffgrep contract with fixtures

- What: add focused fixture helpers that create temp roots with deterministic text files, binary-like file, unreadable-file case where feasible on platform, nested path scopes, and context overlap cases.
- Where: `src/tools/mod.rs` tests or new `#[cfg(test)]` module near existing `ffgrep_*` tests; helper code can live in `src/tools/grep.rs` tests if kept private.
- Why: replacement gate needs concrete current behavior, not assumptions.
- Acceptance criteria:
  - Fixture covers context `0` and `2`.
  - Fixture covers regex pattern (`fn sentinel_[a-z]+`) and plain-safe pattern (`needle_plain`) that is valid in both regex and plain modes.
  - Fixture covers `limit = 1`, `limit = 3`, and limit smaller than context-expanded output.
  - Fixture asserts no provider-visible output line exceeds requested visible limit.
  - Fixture records current `rg` output order, context separators, small-limit visible subset, and absolute-path behavior. Safety leaks remain replacement blockers; exact `rg` order/context+limit identity is diagnostic only under ADR-0034.
- Guardrails:
  - No production behavior change.
  - Do not snapshot machine-specific absolute temp paths.
  - Skip unreadable-file assertion on platforms/filesystems where permissions do not behave consistently.
- Verification:
  - `cargo test ffgrep_contract_fixture`
  - `cargo test ffgrep`

### Task 2 — Add content-enabled FFF index service

- What: extend `FffSearchService` with a content-search index path separate from existing `fffind` path index.
- Where: `src/tools/fff.rs`.
- Why: FFF content search needs `enable_content_indexing: true`; changing existing path index would alter `fffind` cost and behavior.
- Acceptance criteria:
  - Existing `fffind` tests pass unchanged.
  - Content index cache key is canonical cwd.
  - Path index still uses `enable_content_indexing: false`.
  - Content search waits for scan up to request wait duration and reports `index_ready`.
  - FFF initialization/search errors return `anyhow::Result` errors; no panic.
- Guardrails:
  - No durable FFF writes.
  - No global static cache.
  - No async runtime.
  - No public exports.
- Verification:
  - `cargo test fffind`
  - `cargo test ffgrep_fff_content_index`

### Task 3 — Implement FFF result-to-ffgrep adapter

- What: convert FFF `GrepResult` into `ffgrep`-style `ToolResult` content and metadata.
- Where: `src/tools/fff.rs` for raw FFF result conversion; `src/tools/grep.rs` for `ToolRuntime` adapter wrapper.
- Why: adapter isolates hard contract conversion logic from current `rg`/Rust fallback code.
- Acceptance criteria:
  - Adapter emits cwd-relative slash-normalized paths only.
  - Adapter infers line numbers for `context_before` and `context_after` from `GrepMatch.line_number`.
  - Adapter preserves deterministic backend ordering for the same cwd/index/query/path/context/limit. It may use FFF-native order/ranking or sorted relative path + line number; exact `rg` traversal order is not required.
  - Adapter deduplicates overlapping context lines within same file.
  - Adapter applies final visible line cap after flattening context.
  - Metadata includes `engine = "fff"`, `matches_returned`, `truncated`, `timed_out`, `index_ready`, `files_searched`, `total_files`, `filtered_file_count`, `files_with_matches`, `regex_fallback_error_present`, and `next_file_offset_nonzero` where available.
- Guardrails:
  - Do not change existing `ffgrep_rg`, `ffgrep_fallback`, or `ToolRuntime::ffgrep` control flow.
  - Do not include raw FFF errors containing absolute paths in provider-visible metadata/content.
  - Do not expose matched content in metadata.
- Verification:
  - `cargo test ffgrep_fff_adapter`
  - `cargo test ffgrep`

### Task 4 — Add contract comparison tests against current rg-backed dispatch

- What: compare current `ToolRuntime.dispatch("ffgrep", ...)` output with FFF adapter output on deterministic fixtures, separating accepted contract drift from safety/contract failures.
- Where: `src/tools/mod.rs` tests or `src/tools/grep.rs` test module.
- Why: default replacement must be gated until accepted divergences and non-accepted blockers are explicit.
- Acceptance criteria:
  - Test names start with `ffgrep_fff_` so `cargo test ffgrep_fff` runs full prototype suite.
  - Cases include:
    - regex pattern, context `0`.
    - regex pattern, context `2`.
    - plain-safe pattern through FFF `PlainText` mode, context `0`.
    - plain-safe pattern through FFF `PlainText` mode, context `2`.
    - `limit = 1` hard visible cap.
    - scoped `path` under cwd.
    - binary-like file skipped.
    - unreadable file skipped if feasible.
  - Comparison normalizes only machine-specific temp-root prefixes. Semantic differences in ordering or context+small-limit visible subset are recorded as ADR-0034-accepted drift if deterministic and bounded; schema, path safety, hard-limit, metadata, regex error, or fallback differences remain blockers.
  - Separate safety assertion confirms FFF adapter output contains no temp-root absolute path.
- Guardrails:
  - Do not require system `rg` for adapter-only tests; only current-dispatch comparison tests may require `rg`, and must skip with clear message if `rg` unavailable.
  - Do not make tests flaky on FFF index warmup; use wait duration long enough for temp fixtures.
  - Do not compare production corpus contents.
- Verification:
  - `cargo test ffgrep_fff -- --nocapture`
  - `cargo test ffgrep`

### Task 5 — Keep production dispatch unchanged

- What: prove `ToolRuntime::ffgrep` still routes `rg` first and Rust fallback second.
- Where: `src/tools/grep.rs`; existing fake-`rg` tests in `src/tools/mod.rs`.
- Why: prototype must not become hidden production replacement.
- Acceptance criteria:
  - Existing `ffgrep_rg_with_fake_binary_*` tests still pass.
  - Existing `ffgrep_fallback_*` tests still pass.
  - Dispatch metadata for normal `ffgrep` still reports `engine = "rg"` when `rg` runs and `engine = "rust"` when fallback runs.
  - No new CLI/provider args or settings mention FFF backend.
- Guardrails:
  - No public release toggle.
  - No README or tool schema update.
  - No TUI wiring.
- Verification:
  - `cargo test ffgrep_rg_with_fake_binary`
  - `cargo test ffgrep_fallback`
  - `cargo test ffgrep`

### Task 6 — Add adapter benchmark follow-up only after contract tests compile

- What: extend ignored content benchmark or add ignored adapter-specific benchmark comparing current dispatch vs FFF adapter on same request set.
- Where: `src/profile_harness.rs` near `content_search_benchmark_compares_ffgrep_rg_and_fff_grep`.
- Why: existing benchmark compared direct FFF API; adapter benchmark measures output construction, path normalization, context flattening, and hard-limit behavior.
- Acceptance criteria:
  - Ignored test name includes `ffgrep_fff_adapter_benchmark`.
  - Output prefix is distinct, e.g. `ffgrep_fff_adapter_benchmark `.
  - Output contains counts/timing/metadata only; no matched content, absolute root path, stderr payload, or credential-shaped text.
  - Benchmark has sentinel temp-root check before production corpus runs.
- Guardrails:
  - Optional for prototype if contract comparison tests already expose non-accepted blockers.
  - No new binary/criterion/dependency.
  - No README update unless user requests committed runbook.
- Verification:
  - `cargo test ffgrep_fff_adapter_benchmark -- --ignored --nocapture | rg '^ffgrep_fff_adapter_benchmark '`

## Replacement decision gates

FFF may replace default `ffgrep` backend only after all gates pass:

1. `cargo test ffgrep_fff` passes accepted contract invariants without safety/schema/limit/metadata/fallback blockers.
2. Existing `cargo test ffgrep` and `cargo test tools` pass unchanged or with intentional, documented engine metadata update.
3. Adapter output has no absolute path leaks in all fixture cases.
4. Adapter preserves hard visible limit after context expansion.
5. Ordering is deterministic for the same cwd/index/query/path/context/limit; exact `rg` traversal order is not required.
6. Context output is deterministic and bounded; exact `rg` context+small-limit visible-line identity is not required.
7. Regex behavior differences are either zero for covered cases or documented as unacceptable blockers.
8. Binary/unreadable skip behavior matches current safe behavior or is stricter without leaking errors.
9. FFF init/search failure path falls back to current `rg`/Rust behavior if wired into production later.
10. Adapter benchmark shows no material regression vs current `rg` path on target corpus, and content benchmark gates from `docs/plans/fff-content-benchmark-plan.md` remain satisfied.
11. README/tool docs and release notes document any shipped backend ordering/context-window differences.
12. User explicitly approves replacement/default change after seeing accepted divergence and benchmark summary.

If any non-accepted gate fails, keep prototype internal and leave production `ffgrep` as `rg` first.

## Required verification commands

```bash
cargo fmt --check
cargo check
cargo test ffgrep_fff
cargo test ffgrep
cargo test tools
```

Optional benchmark verification after Task 6:

```bash
cargo test ffgrep_fff_adapter_benchmark -- --ignored --nocapture | rg '^ffgrep_fff_adapter_benchmark '
```

## Risks / unknowns

- Unknown: FFF regex fallback may convert invalid regex to literal search; current `rg` reports failure. Treat mismatch as replacement blocker.
- Unknown: FFF ignore/binary filtering may differ from `rg`. Fixture and benchmark must expose difference before default switch.
- Risk: future FFF default changes first visible results for broad queries or context-heavy small limits. Accepted by ADR-0034 if output stays deterministic, bounded, cwd-relative, schema-stable, and documented before release.
- Risk: content-enabled FFF index may increase memory/thread/FD cost. Benchmark resource metrics gate replacement.
- Risk: sorting FFF results for exact `rg` parity can hide relevance/performance benefit. Sorting is not required for accepted ordering drift; use only if deterministic contract tests require it.

## Ready for implementation

YES
